//! How a Windows test hands a file to a session program that polls for it
//! (#2156): the one reader every such script uses, and what a failed test
//! says of a file its session could not read.
use climon2_test_term::{HostSettings, Options, Terminal, controlled_pwsh, outside_any_session};
use portable_pty::CommandBuilder;
use std::{
    fs::{self, File, OpenOptions},
    os::windows::fs::OpenOptionsExt,
    path::Path,
};
use windows_sys::Win32::Storage::FileSystem::{
    DELETE, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
};

/// `Read-Handed <path>`: the text of the file at `<path>`, which `-Take`
/// also removes; nothing when no file is there.
///
/// It shares the file with every other open. Windows renames a file through
/// a handle with delete access, and refuses a reader that does not share
/// deleting for as long as such a handle is open. A process that shares too
/// little itself still has the reader refused: it then gives nothing, so the
/// script's next turn tries again, and leaves why in `<path>.refused` until
/// a turn succeeds. Any other error ends the script.
const READER: &str = r#"function Read-Handed($Path, [switch]$Take) {
    if (-not (Test-Path $Path)) { return }
    try {
        $file = [IO.File]::Open($Path, 'Open', 'Read', 'ReadWrite, Delete')
        try { $text = [IO.StreamReader]::new($file).ReadToEnd() } finally { $file.Dispose() }
        if ($Take) { [IO.File]::Delete($Path) }
    } catch {
        $why = $_.Exception.GetBaseException()
        # ERROR_SHARING_VIOLATION, as an HRESULT.
        if ($why.HResult -ne -2147024864) { throw }
        [IO.File]::WriteAllText("$Path.refused", $why.Message)
        return
    }
    if (Test-Path "$Path.refused") { [IO.File]::Delete("$Path.refused") }
    $text
}
"#;

/// `script`, whose first line is its `param`, with `Read-Handed` to call.
pub fn reading(script: &str) -> String {
    let (param, rest) = script.split_once('\n').unwrap();
    assert!(param.starts_with("param("), "{param}");
    format!("{param}\n{READER}{rest}")
}

/// Why each file in `work` that a session still cannot read was refused, by
/// name, for a failed test's output. It runs while the test unwinds, so
/// nothing here panics.
pub fn refused(work: &Path) -> String {
    let files = fs::read_dir(work).into_iter().flatten().flatten();
    files
        .map(|file| file.path())
        .filter(|path| path.extension().is_some_and(|is| is == "refused"))
        .map(|path| {
            let why = fs::read_to_string(&path).unwrap_or_default();
            format!("A SESSION CANNOT READ {}: {why}\n", path.display())
        })
        .collect()
}

/// The session script `script` run with `arguments` by the controlled
/// `pwsh`, in a terminal and with no session around it; `None` where `pwsh`
/// is missing locally.
pub fn run(work: &Path, script: &str, arguments: &[&str]) -> Option<Terminal> {
    let file = work.join("script.ps1");
    fs::write(&file, script).unwrap();
    let mut command = CommandBuilder::new(controlled_pwsh()?);
    outside_any_session(&mut command);
    command.args(["-NoLogo", "-NoProfile", "-ExecutionPolicy", "Bypass"]);
    command.arg("-File");
    command.arg(file);
    command.args(arguments);
    let settings = HostSettings::default();
    Some(Terminal::spawn_hosted(command, 24, 80, Options::default(), settings).unwrap())
}

/// Hands `text` over as `name` in `work` by a rename, as the tests do, with
/// a handle still open on it that has delete access, as a rename's own has.
/// The handle is open before the file has its name, so no reader comes first.
pub fn renamed_and_held(work: &Path, name: &str, text: &str) -> File {
    let staged = work.join(format!("{name}.new"));
    fs::write(&staged, text).unwrap();
    let held = OpenOptions::new()
        .access_mode(DELETE)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
        .open(&staged)
        .unwrap();
    fs::rename(staged, work.join(name)).unwrap();
    held
}
