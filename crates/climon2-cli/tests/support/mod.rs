//! What the Windows end-to-end tests share (#321, #327): the installed
//! product, a home of its own, and the `pwsh` shell profile they drive it
//! from.
//!
//! The product comes from the release zip named by `CLIMON2_E2E_ARCHIVE`,
//! as the Windows Test job builds it, or else from this build's binaries in
//! the same layout. It writes the `current` file the launcher reads itself;
//! installing with `install.ps1` is the Windows Archive job's (#329).
/// The large sessions drawer as a host shows it (#858).
pub mod drawer;
/// The files a test hands to a session program (#2156).
pub mod handed;
/// A hub monitor paired with link peer stand-ins (#549).
pub mod hub;
/// A packaged relay in a home of its own, for the Pair layer (#550).
pub mod pair;
/// The processes a test's product runs, by executable (#550).
pub mod processes;
/// The second-release fixture, installed beside the release under test.
pub mod release;
/// Sessions on a relay's machine that a Pair test steers (#550).
pub mod remote;
/// HOS-01's check that the host was asked nothing, naming any sender (#814).
pub mod requests;
/// The links' clocks of a hub monitor that faces a link peer stand-in.
pub mod still;

use climon2_core::metadata::SessionMetadata;
use climon2_platform::process;
use climon2_test_term::{ConPty, Terminal, end_process, give_up, local_app_data};
use portable_pty::CommandBuilder;
use std::{
    cell::RefCell,
    env,
    ffi::OsStr,
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

/// Every step waits this long at most. It only ends a hung test: a loaded
/// machine can give a starting program no CPU for many seconds, and a test
/// must not fail for that.
pub const TIMEOUT: Duration = Duration::from_secs(300);
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The installed product: `c2.exe`, `current` and the version folder, from
/// the release zip or from this build.
pub struct Package {
    _root: tempfile::TempDir,
    pub folder: PathBuf,
}

impl Package {
    pub fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let folder = match env::var_os("CLIMON2_E2E_ARCHIVE") {
            Some(archive) => extracted(Path::new(&archive), root.path()),
            None => built(root.path()),
        };
        assert!(folder.join(VERSION).join("climon2-cli.exe").is_file());
        fs::write(folder.join("current"), format!("{VERSION}\n")).unwrap();
        Self {
            _root: root,
            folder,
        }
    }

    pub fn launcher(&self) -> PathBuf {
        self.folder.join("c2.exe")
    }

    /// The version folder.
    pub fn version(&self) -> PathBuf {
        self.folder.join(VERSION)
    }
}

/// The zip's one folder, unpacked into `root` with Windows' own `tar`.
fn extracted(archive: &Path, root: &Path) -> PathBuf {
    assert!(
        archive.is_absolute(),
        "CLIMON2_E2E_ARCHIVE must be absolute: {}",
        archive.display()
    );
    let tar = Path::new(&env::var_os("SystemRoot").unwrap()).join(r"System32\tar.exe");
    let status = Command::new(tar)
        .arg("-xf")
        .arg(archive)
        .arg("-C")
        .arg(root)
        .status()
        .unwrap();
    assert!(status.success(), "cannot unpack {}", archive.display());
    let folder = root.join(format!("climon2-{VERSION}-windows-x86_64-msvc"));
    assert!(
        folder.is_dir(),
        "{} holds no {}",
        archive.display(),
        folder.display()
    );
    folder
}

/// The release layout from this build's binaries and the pinned ConPTY.
fn built(root: &Path) -> PathBuf {
    let cli = PathBuf::from(env!("CARGO_BIN_EXE_climon2-cli"));
    let version = root.join(VERSION);
    fs::create_dir_all(&version).unwrap();
    let launcher = cli.with_file_name("c2.exe");
    let conpty = ConPty::pinned().unwrap().folder();
    // `cargo test` leaves the client library in deps.
    let shipped = [
        cli.clone(),
        cli.with_file_name("climon2-daemon.exe"),
        cli.with_file_name("climon2-client.exe"),
        cli.with_file_name("climon2-monitor.exe"),
        cli.with_file_name("climon2-relay.exe"),
        cli.with_file_name("deps").join("climon2_client.dll"),
        conpty.join("conpty.dll"),
        conpty.join("OpenConsole.exe"),
    ];
    for file in [&launcher].into_iter().chain(&shipped) {
        assert!(
            file.is_file(),
            "missing {}; build the launcher, daemon, client and monitor first \
             (cargo test -p climon2-launcher -p climon2-daemon -p climon2-client \
             -p climon2-monitor-tui)",
            file.display()
        );
    }
    place(&launcher, &root.join("c2.exe"));
    for file in shipped {
        place(&file, &version.join(file.file_name().unwrap()));
    }
    root.to_owned()
}

/// Puts a built file into a test install as a hard link, so Windows Defender
/// scans it once, not on each install's first launch, which under the coverage
/// build pushed daemon start-up past its five-second deadline. A copy where a
/// link cannot be made, such as across volumes.
fn place(from: &Path, to: &Path) {
    if fs::hard_link(from, to).is_err() {
        fs::copy(from, to).unwrap();
    }
}

/// A climon2 home of its own, and a runtime root short enough for a socket
/// path. Dropping it ends every daemon its sessions name, so a failed test
/// leaves nothing running.
pub struct Home(pub tempfile::TempDir, climon2_test_term::LocalAppData);

thread_local! {
    /// The homes alive on this test's thread, whose logs a failed wait
    /// prints ([`evidence`]).
    static LIVE: RefCell<Vec<PathBuf>> = const { RefCell::new(Vec::new()) };
}

/// The lines of each log kept at most in a failure's [`evidence`].
const EVIDENCE_LINES: usize = 40;

/// The end of every log of every home alive on this thread, for a failed
/// wait's message: a step that never came on a runner then says why, from
/// the clients, daemons, relays and monitors of both machines.
pub fn evidence() -> String {
    let homes = LIVE.with(|live| live.borrow().clone());
    let mut text = String::new();
    for home in homes {
        let mut logs = Vec::new();
        let mut folders = vec![home.join("logs")];
        while let Some(folder) = folders.pop() {
            for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    folders.push(path);
                } else {
                    logs.push(path);
                }
            }
        }
        logs.sort();
        for path in logs {
            let log = fs::read_to_string(&path).unwrap_or_default();
            let lines: Vec<&str> = log.lines().collect();
            let kept = &lines[lines.len().saturating_sub(EVIDENCE_LINES)..];
            let cut = lines.len() - kept.len();
            text.push_str(&format!("== {} ({cut} lines cut)\n", path.display()));
            for line in kept {
                text.push_str(line);
                text.push('\n');
            }
        }
    }
    text
}

impl Home {
    pub fn new() -> Self {
        Self::live(Self(tempfile::tempdir().unwrap(), local_app_data()))
    }

    /// A home in a new folder under `root`, as one outside every profile
    /// folder must be for a second account to reach as far as its
    /// descriptors (SEC-07-W).
    pub fn under(root: &Path) -> Self {
        Self::live(Self(tempfile::tempdir_in(root).unwrap(), local_app_data()))
    }

    /// Counts `home` among this thread's [`evidence`] until it drops.
    fn live(home: Self) -> Self {
        LIVE.with(|live| live.borrow_mut().push(home.home()));
        home
    }

    pub fn home(&self) -> PathBuf {
        self.0.path().join("home")
    }

    pub fn local(&self) -> PathBuf {
        self.1.path().to_owned()
    }

    /// Every log the home holds, for a failure message.
    pub fn logs(&self) -> String {
        let mut logs = String::new();
        for folder in fs::read_dir(self.home().join("logs")).into_iter().flatten() {
            for log in fs::read_dir(folder.unwrap().path()).into_iter().flatten() {
                let path = log.unwrap().path();
                let text = fs::read_to_string(&path).unwrap_or_default();
                logs.push_str(&format!("{}:\n{text}\n", path.display()));
            }
        }
        logs
    }

    pub fn sessions(&self) -> Vec<SessionMetadata> {
        let Ok(entries) = fs::read_dir(self.home().join("sessions")) else {
            return Vec::new();
        };
        entries
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.extension().is_some_and(|extension| extension == "pty"))
            .filter_map(|path| SessionMetadata::from_json(&path, &fs::read(&path).ok()?).ok())
            .collect()
    }

    /// Starts a kept session with `c2 exec --detached`, run by the product
    /// `c2` names: `pwsh` running `script` with `arguments`. Its id.
    ///
    /// In a test build the start has as long as it needs: every limit on it
    /// runs on a clock standing still ([`give_up::session_limits`]). A
    /// release archive reads no such clock, so there the product's five real
    /// seconds hold (#2113). It logs its start's steps only when asked, so
    /// it is asked, as a test build logs them unasked: the logs of a start
    /// that failed then say which step it had reached, and when.
    pub fn detached(&self, c2: &Path, pwsh: &Path, script: &Path, arguments: &[&OsStr]) -> String {
        let output = climon2_test_term::process_outside_any_session(&mut Command::new(c2))
            .args(["exec", "--detached"])
            .arg(pwsh)
            .args([
                "-NoLogo",
                "-NoProfile",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
            ])
            .arg(script)
            .args(arguments)
            .env("CLIMON2_HOME", self.home())
            .env("LOCALAPPDATA", self.local())
            .env("CLIMON2_LOG", "trace")
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}\n{}", self.logs());
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    }

    /// `pwsh` with the shell profile's start-up, prompt `prompt`, no line
    /// predictions and no saved history, with the package on `PATH`.
    pub fn pwsh(&self, package: &Package, pwsh: &Path, prompt: &str) -> CommandBuilder {
        let mut command = CommandBuilder::new(pwsh);
        climon2_test_term::outside_any_session(&mut command);
        command.args(pwsh_arguments(prompt));
        let path = env::var_os("PATH").unwrap_or_default();
        let mut paths = vec![package.folder.clone()];
        paths.extend(env::split_paths(&path));
        command.env("PATH", env::join_paths(paths).unwrap());
        command.env("CLIMON2_HOME", self.home());
        command.env("LOCALAPPDATA", self.local());
        command
    }
}

/// The most lines of each log of a failed test that are shown.
const FAILED_LINES: usize = 60;

/// The last lines of each general log in `home`, under its file's name,
/// for a failed test's output. It runs while the test unwinds, so nothing
/// here panics: a log that cannot be read shows no lines.
fn failed_logs(home: &Path) -> String {
    let logs = fs::read_dir(home.join(r"logs\general"))
        .into_iter()
        .flatten();
    let last = |log: fs::DirEntry| {
        let logged = fs::read_to_string(log.path()).unwrap_or_default();
        let lines: Vec<&str> = logged.lines().collect();
        let last = lines[lines.len().saturating_sub(FAILED_LINES)..].join("\n");
        format!("LAST LOG LINES of {}:\n{last}\n", log.path().display())
    };
    logs.flatten().map(last).collect()
}

impl Drop for Home {
    /// Makes the blanket checks of a monitor-link scenario (SEC-10) on a
    /// home with `links/`, unless the test has already failed, then ends
    /// every daemon its sessions name.
    fn drop(&mut self) {
        let home = self.home();
        let _ = LIVE.try_with(|live| live.borrow_mut().retain(|live| *live != home));
        let linked = self.home().join("links").exists();
        if !std::thread::panicking() && linked {
            climon2_test_term::blanket::check(&self.home());
        } else if linked {
            // What the home's relay and monitors logged goes with the
            // failure: a hosted runner keeps nothing else of it (#1116).
            eprintln!("{}", failed_logs(&home));
        }
        if std::thread::panicking() {
            eprint!("{}", handed::refused(&self.0.path().join("work")));
        }
        for session in self.sessions() {
            if process::is_same_daemon(&session).unwrap_or(false) {
                end_process(session.daemon_pid);
            }
        }
    }
}

/// The shell profile's start-up, with the prompt `<name>> `, no line
/// predictions (which would show earlier commands) and no saved history.
/// The prompt is put together when shown, so a typed command that names it
/// never shows it.
pub fn pwsh_arguments(name: &str) -> Vec<String> {
    vec![
        "-NoLogo".into(),
        "-NoProfile".into(),
        "-NoExit".into(),
        "-Command".into(),
        format!(
            "Set-PSReadLineOption -HistorySaveStyle SaveNothing; \
             try {{ Set-PSReadLineOption -PredictionSource None }} catch {{}}; \
             function global:prompt {{ '{name}' + '> ' }}"
        ),
    ]
}

/// `text` quoted for a `pwsh` command line: in single quotes, each doubled.
pub fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

/// Waits until `text` shows; a failure names every log of `home`, and the
/// end of every log of every home alive on this thread, so a hub
/// monitor's failed exit shows its relay's side too.
pub fn wait(terminal: &mut Terminal, home: &Home, text: &str) {
    if let Err(error) = terminal.wait_for_text(text) {
        panic!(
            "{error}\nLOGS:\n{}\nEVERY HOME:\n{}",
            home.logs(),
            evidence()
        );
    }
}

/// What `find` finds on `terminal`'s screen, waited for until it finds
/// something. It comes from the very screen the wait ended on: a second
/// read could show a later redraw, half painted on a slow machine (#1170).
pub fn found<T>(terminal: &mut Terminal, find: impl Fn(&str) -> Option<T>) -> std::io::Result<T> {
    let found = RefCell::new(None);
    terminal.wait_for_screen(|screen| {
        found.replace(find(screen));
        found.borrow().is_some()
    })?;
    Ok(found
        .into_inner()
        .expect("the wait ends on a screen with something found"))
}

/// The process of the relay that holds `home`'s lock, and the addresses it
/// listens on, as its own note on the lock says.
pub fn relay_note(home: &Home) -> (u32, String) {
    let lock = home.home().join(r"links\relay.lock");
    noted_relay(|| fs::read_to_string(&lock).unwrap())
}

/// The process and the addresses of the first whole note `read` gives. A
/// relay that takes the lock over empties the file, then writes its own
/// note, so a read in between finds none, or its start (#1867).
pub fn noted_relay(mut read: impl FnMut() -> String) -> (u32, String) {
    give_up::wait_for("the lock's note to name a relay", || {
        let note = read();
        let (pid, addresses) = note.strip_prefix("pid ")?.split_once(", listening on ")?;
        Some((pid.parse().ok()?, addresses.to_owned()))
    })
}

/// Types `line` and Enter.
pub fn enter(terminal: &mut Terminal, line: &str) {
    terminal.send(format!("{line}\r")).unwrap();
}
