//! #322: how the daemon finds and starts a session's command on Windows
//! (docs/for-humans/windows/lifecycle.md, "Command resolution and arguments").
//! Commands resolve through `PATH` × `PATHEXT` and never the current
//! directory; `.bat` and `.cmd` run through `cmd.exe` with the standard
//! library's batch escaping, and an argument `cmd.exe` cannot represent is
//! refused.
#![cfg(windows)]
use climon2_core::exit::ExitStatus;
use climon2_platform::{
    command::{self, Refusal},
    pty::{Clock, Hosted, Start, Startup},
};
use climon2_test_term::give_up::wait_for;
use std::{
    ffi::{OsStr, OsString},
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

/// Folders `a`, `b` and `work` in a scratch folder.
struct Folders(tempfile::TempDir);

impl Folders {
    fn new() -> Self {
        let folders = Self(tempfile::tempdir().unwrap());
        for name in ["a", "b", "work"] {
            fs::create_dir(folders.at(name)).unwrap();
        }
        folders
    }

    fn at(&self, relative: &str) -> PathBuf {
        self.0.path().join(relative)
    }

    fn file(&self, relative: &str) -> PathBuf {
        let path = self.at(relative);
        fs::write(&path, b"").unwrap();
        path
    }
}

#[test]
fn a_missing_command_is_not_found_and_a_batch_argument_cmd_cannot_represent_is_refused() {
    let folders = Folders::new();
    let work = folders.at("work");
    let missing = command::launch(OsStr::new(r".\climon2-missing"), &[], &work);
    assert_eq!(missing.err(), Some(Refusal::NotFound));
    folders.file(r"work\script.cmd");
    folders.file(r"work\script.bat");
    folders.file(r"work\program.exe");
    for refused in ["line\nfeed", "carriage\rreturn", "nul\0"] {
        let arguments = [OsString::from("fine"), OsString::from(refused)];
        for script in [r".\script.cmd", r".\script.BAT"] {
            let launch = command::launch(OsStr::new(script), &arguments, &work);
            assert_eq!(launch.err(), Some(Refusal::Unrepresentable), "{refused:?}");
        }
        // A program takes any argument the C runtime can parse.
        let launch = command::launch(OsStr::new(r".\program.exe"), &arguments[..1], &work);
        assert!(launch.is_ok());
    }
    let launch = command::launch(OsStr::new(r".\program"), &[OsString::from("a\nb")], &work);
    assert!(launch.is_ok());
}

/// The CLI's check before `exec` (`WIN-07`): only a batch argument
/// `cmd.exe` cannot pass fails it; a missing command and a program's
/// argument pass, for the daemon to start or report.
#[test]
fn only_a_batch_argument_cmd_cannot_represent_is_unrepresentable() {
    let folders = Folders::new();
    let work = folders.at("work");
    folders.file(r"work\script.cmd");
    folders.file(r"work\program.exe");
    let feed = [OsString::from("line\nfeed")];
    assert!(!command::representable(
        OsStr::new(r".\script.cmd"),
        &feed,
        &work
    ));
    assert!(command::representable(
        OsStr::new(r".\script.cmd"),
        &[OsString::from("fine")],
        &work
    ));
    assert!(command::representable(
        OsStr::new(r".\program.exe"),
        &feed,
        &work
    ));
    assert!(command::representable(
        OsStr::new(r".\climon2-missing"),
        &feed,
        &work
    ));
}

/// Every character `cmd.exe` treats specially, a trailing backslash,
/// spaces, quotes and an empty argument.
const CORPUS: &[&str] = &[
    "plain",
    "%",
    "%PATH%",
    "%%",
    "^",
    "^^",
    "&",
    "a&b",
    "|",
    "!",
    "!PATH!",
    "\"",
    "\"\"",
    "a\"b",
    "<",
    ">",
    "(",
    ")",
    "(x)",
    r"trailing\",
    r"two\\",
    r"\\server\share\",
    r#"back\"quote"#,
    "with space",
    "  ",
    "",
    "tab\there",
    "#$*+-./:?@\\_",
    "雪",
    "& echo injected",
    "\" & echo injected & \"",
];

/// Run as an ordinary test it does nothing. The round-trip script runs this
/// binary as this test, with `CLIMON2_ECHO_ARGUMENTS` naming a file, which it
/// writes with every argument after `--`, one JSON string each.
#[test]
fn climon2_echo_arguments() {
    let Some(file) = std::env::var_os("CLIMON2_ECHO_ARGUMENTS") else {
        return;
    };
    let arguments: Vec<String> = std::env::args()
        .skip_while(|argument| argument != "--")
        .skip(1)
        .collect();
    fs::write(file, serde_json::to_vec(&arguments).unwrap()).unwrap();
}

/// A batch file that records the command line `cmd.exe` was given and runs
/// this test binary with its arguments, as `climon2_echo_arguments`.
fn round_trip_script(folder: &Path) -> PathBuf {
    let script = folder.join("round trip.cmd");
    let echo = std::env::current_exe().unwrap();
    let text = format!(
        "@setlocal EnableDelayedExpansion\r\n\
         @>\"%~dp0line.txt\" echo(!CMDCMDLINE!\r\n\
         @endlocal\r\n\
         @set \"CLIMON2_ECHO_ARGUMENTS=%~dp0echoed.json\"\r\n\
         @\"{}\" {} -- %*\r\n",
        echo.display(),
        climon2_test_term::fixture_args("climon2_echo_arguments").join(" ")
    );
    fs::write(&script, text).unwrap();
    script
}

/// The start waits on no clock on Windows.
struct Unused;

impl Clock for Unused {
    fn now(&self) -> Instant {
        unreachable!("Windows confirms no start")
    }

    fn look_again(&self, _period: Duration) {
        unreachable!("Windows confirms no start")
    }
}

/// Runs `command` with `arguments` in `cwd` in a pseudoconsole of the pinned
/// ConPTY, as the daemon does, until it exits.
fn run(command: &OsStr, arguments: &[OsString], cwd: &Path) -> u32 {
    let folder = climon2_test_term::ConPty::pinned().unwrap().folder();
    let start = Start {
        command,
        arguments,
        cwd,
        rows: 24,
        cols: 80,
        helper: Command::new(folder.join("climon2-daemon.exe")),
    };
    let startup = Startup::bind(Path::new("unused"), "id", climon2_platform::clock::epoch());
    let mut hosted = Hosted::start(start, startup.unwrap(), &Unused).unwrap();
    let status = wait_for("the script to end", || {
        // The pseudoconsole's output must keep flowing for the script to end.
        let _ = hosted.read(&mut [0u8; 4096]);
        hosted.try_wait().unwrap()
    });
    let ExitStatus::Command(code) = status else {
        panic!("{status:?}")
    };
    code
}

/// The command line the script recorded. `echo` writes in its console's code
/// page, which differs between this test's console and the pseudoconsole, so
/// non-ASCII characters are masked; the echoed arguments check them exactly.
fn recorded_line(folders: &Folders) -> String {
    let bytes = fs::read(folders.at(r"work\line.txt")).unwrap();
    String::from_utf8_lossy(&bytes)
        .chars()
        .map(|character| if character.is_ascii() { character } else { '?' })
        .collect::<String>()
        .replace("???", "?")
        .replace("??", "?")
}

#[test]
fn a_batch_files_arguments_round_trip_with_the_standard_librarys_escaping() {
    let folders = Folders::new();
    let script = round_trip_script(&folders.at("work"));
    let arguments: Vec<OsString> = CORPUS.iter().map(OsString::from).collect();

    // The command line the standard library gives `cmd.exe`.
    let status = Command::new(&script).args(&arguments).status().unwrap();
    assert!(status.success());
    let by_std = recorded_line(&folders);
    fs::remove_file(folders.at(r"work\echoed.json")).unwrap();

    assert!(command::launch(script.as_os_str(), &arguments, &folders.at("a")).is_ok());
    assert_eq!(run(script.as_os_str(), &arguments, &folders.at("a")), 0);
    assert_eq!(recorded_line(&folders), by_std);
    let echoed: Vec<String> =
        serde_json::from_slice(&fs::read(folders.at(r"work\echoed.json")).unwrap()).unwrap();
    assert_eq!(echoed, CORPUS);
}

#[test]
fn a_program_is_started_by_its_resolved_path_and_sees_its_first_argument_as_typed() {
    let folders = Folders::new();
    let typed = "PowerShell";
    let arguments = [
        "-NoLogo",
        "-NoProfile",
        "-Command",
        "[Environment]::CommandLine | Set-Content seen.txt",
    ]
    .map(OsString::from);
    assert!(command::launch(OsStr::new(typed), &arguments, &folders.at("work")).is_ok());
    assert_eq!(run(OsStr::new(typed), &arguments, &folders.at("work")), 0);
    let seen = fs::read_to_string(folders.at(r"work\seen.txt")).unwrap();
    assert!(
        seen.starts_with("PowerShell -NoLogo -NoProfile -Command \"["),
        "{seen}"
    );
}
