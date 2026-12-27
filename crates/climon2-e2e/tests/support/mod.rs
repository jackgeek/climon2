/// The connection to a session daemon that a test loses and mends: only the
/// web monitor's suite of retained history uses it (#1372).
#[cfg(unix)]
#[allow(dead_code)]
pub mod between;
/// Only the collapsed sessions drawer's suites use it (#2012).
#[allow(dead_code)]
pub mod collapsed;
/// Only the control and display suites use it (#94).
#[allow(dead_code)]
pub mod control;
/// The large sessions drawer as a host shows it (#858).
#[allow(dead_code)]
pub mod drawer;
/// Only the suites that make a relay's stream fall behind use it (#514,
/// #2127).
#[cfg(unix)]
#[allow(dead_code)]
pub mod falling;
/// Only the suites that write or install executables use it (#1594).
#[allow(dead_code)]
pub mod forker;
/// Only the suites that read every frame the host received use it (#2070).
#[allow(dead_code)]
pub mod frames;
/// A session whose daemon is stopped: only the web monitor's suites of
/// input that a session does not take use it (#1376, #1414, #1385).
#[cfg(unix)]
#[allow(dead_code)]
pub mod frozen;
/// Only the Library-layer suites use it.
#[allow(dead_code)]
pub mod library;
/// Only the links dialog's suites use it (#2068).
#[allow(dead_code)]
pub mod links_dialog;
/// Only the web monitor's suites that move its clock with a web view that
/// is looked at, or is not, use it (#1421, #1422).
#[cfg(unix)]
#[allow(dead_code)]
pub mod looks;
/// Only the Pair-layer suites use these (#501).
#[allow(dead_code)]
pub mod pair;
/// Only the passive-connection suites use it (#93).
#[allow(dead_code)]
pub mod passive;
/// Only the web monitor's suites that receive notifications use it (#1421).
#[cfg(unix)]
#[allow(dead_code)]
pub mod push;
/// Only the suites whose sessions show their size use it (#2012).
#[allow(dead_code)]
pub mod recorder;
/// Only the Pair-layer suites that drive remote sessions use it.
#[allow(dead_code)]
pub mod remote;
/// Only the web monitor's suites of its upgrade restart use it (#1438).
#[allow(dead_code)]
pub mod restart;
/// Only the annotations editor's suites use it (#1496).
#[allow(dead_code)]
pub mod saves;
/// Only the web monitor's suites of what a browser is sent use it (#1422,
/// #1423).
#[cfg(unix)]
#[allow(dead_code)]
pub mod scene;
/// Only the text selection and Snapshot mode suites use it (#1508).
#[allow(dead_code)]
pub mod selecting;
/// The session daemon stand-in: only the web monitor's suite of
/// annotations uses it (#1403).
#[cfg(unix)]
#[allow(dead_code)]
pub mod session_daemon;
/// Only the status, viewing and acknowledgement suites use it (#95).
#[allow(dead_code)]
pub mod status;
/// Only the web monitor's suites that show a session use it (#1382).
#[allow(dead_code)]
pub mod view;
/// The Web layer: only the web monitor's suites use it (#1325).
#[allow(dead_code)]
pub mod web;

/// The on-path proxy and the link peer stand-in, which build on every
/// platform (#550). Only the Pair-layer suites use them.
#[allow(unused_imports)]
pub use climon2_link_peers::{hostile, played, proxy, replay, stand_in};

use climon2_install::{Payload, install};
use climon2_test_term::{
    Isolation, Modes, Options, Terminal, bin_path, hook_clock::StillClock, process_command,
};
use portable_pty::CommandBuilder;
use serde_json::Value;
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    sync::{Arc, Mutex, Once, Weak},
    thread,
    time::Duration,
};

/// The setting of a monitor that shares no tip (#2082), so nothing a test
/// did not ask for is on its screen; the tips themselves are proven in
/// `tests/tips.rs`. A dotted key: it goes above a file's first table.
#[allow(dead_code)]
pub const NO_TIPS: &str = "tui.show_tips = false\n";

/// The most bytes of input a host terminal holds unread on every platform
/// the suites run on. A macOS terminal's input queue takes no more than
/// `TTYHOG - 2`, 1022 bytes (Linux's takes 4096): a write of more to a
/// terminal whose reader is stopped waits for that reader, so a test that
/// stops the monitor, sends more and only then resumes it hangs there.
#[allow(dead_code)]
pub const HELD_UNREAD: usize = 1022;

/// A command a test keeps a session running until it kills it: `tail`
/// following `/dev/null`, which never ends on its own. A `/bin/sleep N`
/// could end first on a loaded machine, and the test's `c2 kill` then
/// failed with 125, no live session matching (#1745, #1760). `tail` shows
/// none of `/dev/null`'s no lines, so `-n` only tells sessions apart in
/// the drawer: each of [`UNTIMED`] has its own count, three digits long so
/// that no row of another holds its search (an ordered subsequence).
#[allow(dead_code)]
pub struct Untimed {
    /// The command and its arguments, for `c2 exec`.
    pub argv: [&'static str; 5],
    /// The start of the command line, which the sessions drawer shows
    /// however it cuts the rest.
    pub command: &'static str,
    /// Text that finds this command's row alone, typed into the drawer's
    /// search.
    pub search: &'static str,
}

/// An [`Untimed`] that shows `tail` taking the last `$lines` lines.
macro_rules! untimed {
    ($lines:literal) => {
        Untimed {
            argv: ["/usr/bin/tail", "-n", $lines, "-f", "/dev/null"],
            command: concat!("/usr/bin/tail -n ", $lines),
            search: concat!("-n ", $lines),
        }
    };
}

/// Untimed commands a test can tell apart, for as many sessions as one
/// test keeps.
#[allow(dead_code)]
pub const UNTIMED: [Untimed; 3] = [untimed!("120"), untimed!("121"), untimed!("122")];

/// Fails at once, on every platform, where `bytes` sent to a stopped
/// reader would not all be held unread on one ([`HELD_UNREAD`]).
#[allow(dead_code)]
pub fn assert_held_unread(bytes: &[u8]) {
    assert!(
        bytes.len() <= HELD_UNREAD,
        "{} bytes sent to a stopped reader, more than a macOS terminal holds ({HELD_UNREAD})",
        bytes.len()
    );
}

/// How long a test waits for an effect before it gives up. A gate runs these tests on
/// a loaded machine, where a process can get little CPU for seconds at a time, so the
/// limit only ends a hung test: a passing test goes on as soon as the effect appears.
/// It is no bound on the product, and no wait for something not to happen.
pub const TIMEOUT: Duration = Duration::from_secs(300);
/// The escape prefix, Ctrl+], then `d`.
#[allow(dead_code)]
pub const DETACH: &[u8] = b"\x1dd";
/// Whether the status bar or drawer title `top` starts with the session
/// label `label`, after the `machine: ` a remote session's label takes
/// (#855).
#[allow(dead_code)]
pub fn names(top: &str, label: &str) -> bool {
    let remote = top
        .split_once(": ")
        .is_some_and(|(machine, rest)| !machine.contains(' ') && rest.starts_with(label));
    top.starts_with(label) || remote
}

/// Waits until the monitor on `terminal` has selected one of the sessions
/// titled in `titles`, whose title then starts its top row, and returns
/// that title. Initial selection takes the first eligible row once
/// collection ends (spec #73, "Initial selection"), and which of several
/// sessions that is depends on when each one's client connects and its
/// status arrives, so on a slow host it can be any of them (#1087, #1090).
#[allow(dead_code)]
pub fn selected(terminal: &Terminal, titles: &[&str]) -> String {
    climon2_test_term::give_up::wait_for(&format!("one of {titles:?} selected"), || {
        let screen = terminal.screen();
        let first = screen.lines().next()?.split_whitespace().next()?;
        titles.contains(&first).then(|| first.to_owned())
    })
}

/// What `find` finds on `terminal`'s screen, waited for until it finds
/// something. It comes from the very screen the wait ended on: a second
/// read could show a later redraw, half painted on a slow machine (#1170).
#[allow(dead_code)]
pub fn found<T>(terminal: &mut Terminal, find: impl Fn(&str) -> Option<T>) -> std::io::Result<T> {
    let found = std::cell::RefCell::new(None);
    terminal.wait_for_screen(|screen| {
        found.replace(find(screen));
        found.borrow().is_some()
    })?;
    Ok(found
        .into_inner()
        .expect("the wait ends on a screen with something found"))
}

/// The palette's hint in Direct mode, on the right of the status bar.
#[allow(dead_code)]
pub const PALETTE_HINT: &str = "Ctrl+P: Commands";

/// The status bar `cols` wide as #855 lays it out (chrome.md, "The status
/// bar"): the label, then the status, padded one space each side, in 18
/// cells or its own width when wider (#1473), the control in 15 and
/// the key mode in 8, or its own width when wider, as the cue of a waiting
/// prefix is (#1482), three spaces apart, then any error in what is left
/// and the `hint` against the right edge. Items are dropped from the end
/// while the rest do not fit; the error never makes the row too narrow.
#[allow(dead_code)]
pub fn status_bar(
    cols: usize,
    label: &str,
    [status, control, mode]: [&str; 3],
    error: Option<&str>,
    hint: Option<&str>,
) -> String {
    let status = format!(" {status} ");
    let width = |text: &str| text.chars().count();
    let items = [
        (label.to_owned(), width(label)),
        (status.clone(), width(&status).max(18)),
        (control.to_owned(), 15),
        (mode.to_owned(), width(mode).max(8)),
    ];
    let left = |kept: usize| -> usize {
        items[..kept]
            .iter()
            .map(|(_, cells)| cells + 3)
            .sum::<usize>()
            - 3
    };
    let hint = hint.filter(|hint| left(items.len()) + 3 + width(hint) <= cols);
    let mut kept = items.len();
    while hint.is_none() && kept > 1 && left(kept) > cols {
        kept -= 1;
    }
    let mut row = String::new();
    for (index, (text, cells)) in items[..kept].iter().enumerate() {
        let gap = ["", "   "][usize::from(index > 0)];
        let text = if width(text) > *cells {
            let cut: String = text.chars().take(cells - 1).collect();
            format!("{cut}…")
        } else {
            text.clone()
        };
        row.push_str(&format!("{gap}{text:<cells$}"));
    }
    let right = hint.map_or(0, |hint| width(hint) + 3);
    let room = cols.saturating_sub(right + width(&row) + 3);
    if let Some(error) = error.filter(|_| kept == items.len() && room > 0) {
        let error: String = error.chars().take(room).collect();
        row.push_str(&format!("   {error}"));
    }
    let hint = hint.unwrap_or_default();
    let pad = cols.saturating_sub(width(&row) + width(hint));
    format!("{row}{}{hint}", " ".repeat(pad))
}

/// The client library's file name in every version folder (library embedding).
#[cfg(target_os = "macos")]
pub const LIBRARY: &str = "libclimon2_client.dylib";
#[cfg(target_os = "linux")]
pub const LIBRARY: &str = "libclimon2_client.so";
const VERSION: &str = env!("CARGO_PKG_VERSION");
static INSTALLED: Mutex<Weak<Installed>> = Mutex::new(Weak::new());

struct Installed {
    directory: tempfile::TempDir,
    archive: bool,
}

impl Installed {
    fn new() -> Self {
        let installed = Self::empty();
        if let Some(archive) = env::var_os("CLIMON2_E2E_ARCHIVE") {
            let (payload, version) = extract_payload(&archive, installed.directory.path());
            assert_eq!(version, VERSION, "archive and workspace versions differ");
            run_installer(&payload, &installed.home());
        } else {
            let binary = bin_path("c2");
            let payload = Payload::from_siblings(binary.parent().unwrap(), VERSION).unwrap();
            // The installer writes every file itself, and a child forked by
            // another test thread holds each descriptor it inherited until
            // it execs: Linux refuses to execute a file any process holds
            // open for writing (ETXTBSY). So it installs where nothing is
            // run, and only an external `cp` writes the executable home.
            let staged = installed.directory.path().join("staged");
            install(&payload, &staged).unwrap();
            let copied = Command::new("cp")
                .arg("-a")
                .arg(&staged)
                .arg(installed.home())
                .status()
                .unwrap();
            assert!(copied.success(), "cp -a {}: {copied}", staged.display());
            assert_hooked(&installed.home().join(VERSION));
        }
        assert_eq!(
            fs::read_to_string(installed.home().join("current")).unwrap(),
            format!("{VERSION}\n")
        );
        installed
    }

    /// A new folder for an installation, which is large, so on disk in
    /// Cargo's target folder, not in a temporary folder `/tmp` may hold in
    /// memory. Cargo names that folder only to tests, so the capture example
    /// that shares this module installs in the temporary folder.
    fn empty() -> Self {
        let parent = option_env!("CARGO_TARGET_TMPDIR").map_or_else(env::temp_dir, PathBuf::from);
        Self {
            directory: tempfile::Builder::new()
                .prefix("packaged-")
                .tempdir_in(parent)
                .unwrap(),
            archive: env::var_os("CLIMON2_E2E_ARCHIVE").is_some(),
        }
    }

    fn shared() -> Arc<Self> {
        let mut installed = INSTALLED.lock().unwrap();
        if let Some(installed) = installed.upgrade() {
            return installed;
        }
        let new = Arc::new(Self::new());
        *installed = Arc::downgrade(&new);
        new
    }

    fn home(&self) -> PathBuf {
        self.directory.path().join("executable home")
    }
}

/// What every test-hooks build contains, and a plain build does not.
const HOOK_MARKER: &[u8] = b"CLIMON2_TEST_HOOKS_ENABLED";

/// The files of the version folder `folder` built without their test
/// hooks.
pub fn unhooked(folder: &Path) -> Vec<PathBuf> {
    climon2_install::version_files()
        .into_iter()
        .map(|name| folder.join(name))
        .filter(|path| !hooked(&fs::read(path).unwrap()))
        .collect()
}

/// Whether `bytes` carry [`HOOK_MARKER`].
pub fn hooked(bytes: &[u8]) -> bool {
    bytes
        .windows(HOOK_MARKER.len())
        .any(|window| window == HOOK_MARKER)
}

/// Fails at once where a workspace installation holds a program built
/// without its test hooks. A per-crate build (`cargo build -p`, or a
/// crate's own `--test build`) leaves plain programs in Cargo's target
/// folder, and a scenario then waits out [`TIMEOUT`] for a fault or a hook
/// clock that never acts (#1556). The programs Cargo built do not change
/// while a test program runs, so the first installation's are checked.
fn assert_hooked(folder: &Path) {
    static CHECKED: Once = Once::new();
    CHECKED.call_once(|| {
        let plain = unhooked(folder);
        assert!(
            plain.is_empty(),
            "built without test hooks: {plain:?}; run `cargo test --workspace --no-run` before these tests"
        );
    });
}

/// The variable naming the hook file of the clock a test build's client
/// library and client executable set and check their deadlines on (#1599,
/// #1608).
const CLIENT_CLOCK: &str = "CLIMON2_CLIENT_CLOCK";

pub struct Package {
    pub isolation: Isolation,
    installed: Arc<Installed>,
    /// The clients' clock, which stands still from each client's first
    /// reading unless a test moves it: no session's start, operation or
    /// result fails because a loaded machine answered late (#1608).
    client_clock: StillClock,
}

impl Package {
    pub fn new() -> Self {
        Self::of(Isolation::new(), Installed::shared())
    }

    fn of(isolation: Isolation, installed: Arc<Installed>) -> Self {
        let client_clock = StillClock::stopped(isolation.home().join("client-clock"));
        Self {
            isolation,
            installed,
            client_clock,
        }
    }

    /// The clock every client of this package sets and checks its
    /// deadlines on, standing still until the test moves it. A release
    /// archive's clients have no such clock: a test that moves it takes
    /// an archive path.
    #[allow(dead_code)]
    pub fn client_clock(&self) -> &StillClock {
        &self.client_clock
    }

    /// Lets this package's clients keep the system's clock, for a test of
    /// a deadline that real time runs out. Called before any client
    /// starts: one that already stands still stays still.
    #[allow(dead_code)]
    pub fn run_client_clock(&self) {
        fs::write(self.client_clock.file(), "0").unwrap();
    }

    pub fn previous_archive() -> Option<Self> {
        let previous = env::var_os("CLIMON2_E2E_PREVIOUS_ARCHIVE")?;
        assert!(
            env::var_os("CLIMON2_E2E_ARCHIVE").is_some(),
            "previous-release compatibility requires the exact current release archive too"
        );
        let installed = Installed::empty();
        let (payload, version) = extract_payload(&previous, installed.directory.path());
        assert_ne!(
            version, VERSION,
            "previous archive must be a different release"
        );
        run_installer(&payload, &installed.home());
        Some(Self::of(Isolation::new(), Arc::new(installed)))
    }

    pub fn install_current_release(&self) {
        let archive = env::var_os("CLIMON2_E2E_ARCHIVE").unwrap();
        let (payload, version) = extract_payload(&archive, self.installed.directory.path());
        assert_eq!(version, VERSION);
        run_installer(&payload, &self.installed.home());
    }

    pub fn private() -> Self {
        Self::of(Isolation::new(), Arc::new(Installed::new()))
    }

    pub fn executable_home(&self) -> PathBuf {
        self.installed.home()
    }

    pub fn command(&self, executable: impl AsRef<std::ffi::OsStr>) -> CommandBuilder {
        let mut command = self.isolation.command(executable);
        command.env(
            "PATH",
            format!(
                "{}:{}:/usr/bin:/bin",
                self.installed.home().display(),
                bin_path("climon2-fixture").parent().unwrap().display()
            ),
        );
        // A release archive's clients have no test hooks.
        if env::var_os("CLIMON2_E2E_ARCHIVE").is_none() {
            command.env(CLIENT_CLOCK, self.client_clock.file());
        }
        command
    }

    pub fn metadata(&self) -> climon2_core::metadata::SessionMetadata {
        let paths: Vec<_> = fs::read_dir(self.isolation.climon2_home().join("sessions"))
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "pty"))
            .collect();
        assert_eq!(paths.len(), 1);
        climon2_core::metadata::SessionMetadata::from_json(&paths[0], &fs::read(&paths[0]).unwrap())
            .unwrap()
    }

    pub fn client_pid(&self) -> i32 {
        self.pid_of("climon2-client")
    }

    /// The process of this package's isolation that runs the executable
    /// `name`.
    pub fn pid_of(&self, name: &str) -> i32 {
        self.pids()
            .into_iter()
            .find(|pid| {
                let output = Command::new("/bin/ps")
                    .args(["-p", &pid.to_string(), "-o", "comm="])
                    .output()
                    .unwrap();
                Path::new(String::from_utf8_lossy(&output.stdout).trim())
                    .file_name()
                    .is_some_and(|comm| comm == name)
            })
            .unwrap_or_else(|| panic!("no {name} runs"))
    }

    pub fn bash(&self, bash: &Path) -> CommandBuilder {
        let mut command = self.command(bash);
        command.args(["--noprofile", "--norc", "-i"]);
        command
    }

    pub fn list(&self) -> Vec<Value> {
        self.list_with_program("c2")
    }

    pub fn list_with_version(&self, version: &str) -> Vec<Value> {
        self.list_with_program(
            self.installed
                .home()
                .join(version)
                .join("climon2-cli")
                .to_str()
                .unwrap(),
        )
    }

    /// The sessions `<program> list --json` reports, once `<program> list`
    /// right before it showed the first of them, or that there are none. In
    /// a test build both probe on the CLI's clock, which stands still
    /// (`give_up::session_limits`), so neither leaves out a session whose
    /// daemon a loaded machine lets answer late (#2248). A release archive
    /// has no such clock: there a probe ends after two seconds (ADR 0001).
    fn list_with_program(&self, program: &str) -> Vec<Value> {
        let report = self.isolation.home().join("list.json");
        let mut command = self.command("/bin/bash");
        command.args(["--noprofile", "--norc", "-c"]);
        command.arg(format!(
            "{} list && {} list --json > {}",
            quote(Path::new(program)),
            quote(Path::new(program)),
            quote(&report)
        ));
        let mut terminal = Terminal::spawn(command, 40, 240).unwrap();
        assert_eq!(terminal.wait_exit().unwrap(), 0);
        let json = fs::read_to_string(report).unwrap();
        let sessions: Vec<Value> = serde_json::from_str(&json).unwrap();
        let expected = sessions
            .first()
            .map_or("No climon2 sessions running.", |session| {
                session["session_id"].as_str().unwrap()
            });
        let table = terminal.screen();
        assert!(
            table.contains(expected),
            "`c2 list` does not show {expected:?}, though `c2 list --json` right after it reports so.\n\
             The table's screen:\n{table}\nThe JSON:\n{json}"
        );
        sessions
    }

    pub fn assert_clean(&self) {
        climon2_test_term::give_up::wait_for("every owned process to end", || {
            self.pids().is_empty().then_some(())
        });
        self.isolation.assert_clean();
    }

    pub fn assert_archive_default_levels(&self) {
        if self.installed.archive {
            for path in self.logs() {
                let log = fs::read_to_string(path).unwrap();
                for line in log.lines() {
                    assert!(
                        !line
                            .split_whitespace()
                            .any(|word| matches!(word, "TRACE" | "DEBUG")),
                        "archive default must be INFO or above: {line}"
                    );
                }
            }
        }
    }

    pub fn logs(&self) -> Vec<PathBuf> {
        let mut files = Vec::new();
        collect_logs(&self.isolation.climon2_home().join("logs"), &mut files);
        files
    }

    fn pids(&self) -> Vec<i32> {
        self.isolation.owned_pids()
    }

    /// The running `climon2-monitor` processes this package owns.
    #[allow(dead_code)]
    pub fn monitor_pids(&self) -> Vec<i32> {
        self.pids()
            .into_iter()
            .filter(|pid| executable(*pid).ends_with("/climon2-monitor"))
            .collect()
    }
}

/// The executable a process runs: the kernel's record on Linux, `ps`'s full
/// command path on macOS, which has no `/proc` (#1066). Empty once the
/// process is gone.
#[allow(dead_code)]
pub fn executable(pid: i32) -> String {
    if cfg!(target_os = "linux") {
        return fs::read_link(format!("/proc/{pid}/exe"))
            .map(|path| path.to_string_lossy().into_owned())
            .unwrap_or_default();
    }
    let output = Command::new("/bin/ps")
        .args(["-p", &pid.to_string(), "-o", "comm="])
        .output()
        .unwrap();
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

impl Drop for Package {
    /// Ends what the test left running here: everything, when it failed;
    /// when it passed, a session it never ended. The helper sessions have
    /// no time limit of their own (#1162), so without this one a test that
    /// ends without stopping them would leave them running for good.
    fn drop(&mut self) {
        if !thread::panicking() && self.pids().is_empty() {
            return;
        }
        for pid in self.pids() {
            let _ = nix::sys::signal::kill(
                nix::unistd::Pid::from_raw(pid),
                nix::sys::signal::Signal::SIGTERM,
            );
        }
        climon2_test_term::give_up::poll_for(|| self.pids().is_empty().then_some(()));
        for pid in self.pids() {
            let _ = nix::sys::signal::kill(
                nix::unistd::Pid::from_raw(pid),
                nix::sys::signal::Signal::SIGKILL,
            );
        }
        let mut command = self.command("c2");
        command.arg("list");
        if let Ok(mut terminal) = Terminal::spawn(command, 30, 120) {
            let _ = terminal.wait_exit();
        }
    }
}

fn collect_logs(directory: &Path, files: &mut Vec<PathBuf>) {
    if !directory.exists() {
        return;
    }
    for entry in fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            collect_logs(&path, files);
        } else {
            files.push(path);
        }
    }
}

pub fn quote(path: &Path) -> String {
    format!("'{}'", path.to_str().unwrap().replace('\'', "'\\''"))
}

/// An outer non-interactive `bash` on a `rows` x `cols` terminal that records
/// termios around `command`, reports its status as `OUTER-DONE=<status>`,
/// then echoes one ordinary typed line as `TYPED=<line>`. The continuity and
/// monitor scenarios run climon2 from it; packaged.rs does not.
///
/// Both reports go through a fresh `/dev/tty`: a monitor that ends without
/// restoring the host can leave the terminal the shell shares with it
/// nonblocking, and a nonblocking write to a full pty fails with EAGAIN.
#[allow(dead_code)]
pub fn outer(package: &Package, bash: &Path, command: &str, rows: u16, cols: u16) -> Terminal {
    outer_with(package, bash, command, (rows, cols), Options::default())
}

/// [`outer`] on a host that answers as `options` say.
#[allow(dead_code)]
pub fn outer_with(
    package: &Package,
    bash: &Path,
    command: &str,
    (rows, cols): (u16, u16),
    options: Options,
) -> Terminal {
    let shell = outer_shell(package, bash, command);
    Terminal::spawn_with(shell, rows, cols, options).unwrap()
}

/// The shell [`outer`] hosts, for a test to add to first.
#[allow(dead_code)]
pub fn outer_shell(package: &Package, bash: &Path, command: &str) -> CommandBuilder {
    let mut shell = package.command(bash);
    shell.args(["--noprofile", "--norc", "-c"]);
    shell.arg(format!(
        "stty -g > ~/before; {command}; s=$?; stty -g > ~/after; \
         printf 'OUTER-DONE=%s\\n' \"$s\" > /dev/tty; IFS= read -r line; printf 'TYPED=%s\\n' \"$line\" > /dev/tty"
    ));
    shell
}

/// What the host was asked besides the monitor's own start-up queries
/// (#854; TRM-02), each of which it asks once a run: its 16 palette
/// colours, foreground and background, and the default host's answers to
/// its mode 1036 and primary device attributes queries.
#[allow(dead_code)]
pub fn others_requests(terminal: &Terminal) -> Vec<String> {
    let mut own: Vec<String> = (0..16)
        .chain([256, 257])
        .map(|index| format!("ColorRequest({index})"))
        .collect();
    own.push(format!("reply {:?}", "\x1b[?1036;0$y"));
    own.push(format!("reply {:?}", "\x1b[?6c"));
    let mut requests = terminal.host_requests();
    for asked in own {
        if let Some(at) = requests.iter().position(|request| *request == asked) {
            requests.remove(at);
        }
    }
    requests
}

/// After the [`outer`] shell's `command` returned `status`: the documented
/// normal-shell baseline, exact termios and ordinary shell input.
#[allow(dead_code)]
pub fn assert_released(package: &Package, terminal: &mut Terminal, status: i32) {
    terminal
        .wait_for_text(&format!("OUTER-DONE={status}"))
        .unwrap();
    assert_eq!(terminal.modes(), Modes::BASELINE, "{}", terminal.screen());
    let home = package.isolation.home();
    assert_eq!(
        termios(&home.join("after")),
        termios(&home.join("before")),
        "termios restored"
    );
    terminal.send("plain words\n").unwrap();
    terminal.wait_for_text("TYPED=plain words").unwrap();
    assert_eq!(terminal.wait_exit().unwrap(), 0);
}

/// `stty -g` settings without macOS's transient `PENDIN`, which the kernel
/// sets whenever a terminal returns to canonical mode.
#[allow(dead_code)]
fn termios(path: &Path) -> String {
    const PENDIN: u64 = 0x2000_0000;
    fs::read_to_string(path)
        .unwrap()
        .trim_end()
        .split(':')
        .map(|field| match field.strip_prefix("lflag=") {
            Some(flags) => {
                let flags = u64::from_str_radix(flags, 16).unwrap() & !PENDIN;
                format!("lflag={flags:x}")
            }
            None => field.to_owned(),
        })
        .collect::<Vec<_>>()
        .join(":")
}

/// `<launcher> <args>` as a script runs it: stdin from /dev/null, stdout and
/// stderr into pipes, so none of them is a terminal.
#[allow(dead_code)]
pub fn scripted(package: &Package, launcher: &str, args: &[&str]) -> Output {
    scripted_to(package, launcher, args, Stdio::piped())
}

/// Like [`scripted`], with stdout going to `stdout`. A CLI still running at
/// the give-up is killed and reaped, and the test fails.
#[allow(dead_code)]
pub fn scripted_to(package: &Package, launcher: &str, args: &[&str], stdout: Stdio) -> Output {
    scripted_with(package, launcher, args, stdout, &[])
}

/// Like [`scripted_to`], with `env` set over the isolated environment for
/// the CLI and everything it starts.
#[allow(dead_code)]
pub fn scripted_with(
    package: &Package,
    launcher: &str,
    args: &[&str],
    stdout: Stdio,
    env: &[(&str, &Path)],
) -> Output {
    let isolated = package.command(launcher);
    let mut cli = process_command(package.executable_home().join(launcher))
        .args(args)
        .env_clear()
        .envs(isolated.iter_full_env_as_str())
        .envs(env.iter().copied())
        .current_dir(package.isolation.home())
        .stdin(Stdio::null())
        .stdout(stdout)
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    if climon2_test_term::give_up::poll_for(|| cli.try_wait().unwrap()).is_none() {
        cli.kill().unwrap();
        cli.wait().unwrap();
        panic!("{launcher} {args:?} was still running when its wait was given up");
    }
    cli.wait_with_output().unwrap()
}

/// The contents of `path` once it exists.
#[allow(dead_code)]
pub fn wait_file(path: &Path) -> String {
    climon2_test_term::give_up::wait_for(&format!("{} to appear", path.display()), || {
        path.exists().then_some(())
    });
    fs::read_to_string(path).unwrap()
}

/// The sizes session `title` has taken, oldest first: its script appends
/// each new `stty size` of its terminal to `$HOME/<title>.sizes`.
#[allow(dead_code)]
pub fn sizes(package: &Package, title: &str) -> Vec<String> {
    let path = package.isolation.home().join(format!("{title}.sizes"));
    let sizes = fs::read_to_string(path).unwrap_or_default();
    sizes.lines().map(str::to_owned).collect()
}

/// Waits until session `title` was last sized `rows` by `cols` ([`sizes`]).
/// A host resize reaches the monitor as a signal, outside the stream of
/// keys, and the test terminal shows its own new size at once. So the
/// session's size is the sign that the monitor has taken the resize: keys
/// sent before it may still be read at the old size (#1102, #1107).
#[allow(dead_code)]
pub fn sized(package: &Package, title: &str, rows: u16, cols: u16) {
    let size = format!("{rows} {cols}");
    climon2_test_term::give_up::wait_for(&format!("{title} sized {size}"), || {
        (sizes(package, title).last() == Some(&size)).then_some(())
    });
}

/// Types the harmless `command` until `output` appears, waiting for input
/// readiness before each try. A client discards keys typed before it confirmed
/// its restoration and nothing on the screen marks that, so only the session's
/// answer to typed input proves the client takes input; `command` must be
/// harmless to repeat, and `output` must differ from its echo and be new to the
/// session: a client that attaches shows the session's earlier output while it
/// still discards keys, so an answer an earlier client got proves nothing (#1875).
pub fn type_until(terminal: &mut Terminal, command: &str, output: &str) {
    let what = format!("{output:?} in answer to {command:?}");
    climon2_test_term::give_up::retrying(&what, |again| {
        if again {
            terminal.wait_for_input_ready().unwrap();
            terminal.send(command).unwrap();
        }
        terminal.screen().contains(output).then_some(())
    });
}

/// The command of a session that runs `script`, which is bash's here, and
/// the variables it needs. On Windows it names one of
/// `tests/windows/programs.rs`.
#[allow(dead_code)]
pub fn program(script: &str) -> (Vec<String>, Option<(&'static str, &Path)>) {
    (["/bin/bash", "-c", script].map(str::to_owned).into(), None)
}

/// Explicit detach: [`DETACH`] sent exactly once, then status 0 and the
/// reattach hint on stderr. It works while the client's screen is still
/// being restored too (#2213).
#[allow(dead_code)]
pub fn detach(terminal: &mut Terminal, id: &str) {
    terminal.wait_for_input_ready().unwrap();
    terminal.send(DETACH).unwrap();
    assert_eq!(terminal.wait_exit().unwrap(), 0, "{}", terminal.screen());
    terminal
        .wait_for_bytes(
            format!("climon2: detached from session {id}; reattach with: c2 attach {id}")
                .as_bytes(),
        )
        .unwrap();
}

/// `c2 kill <id>` from a script: silent and status 0, which it returns
/// only once the session has ended and is cleaned up.
#[allow(dead_code)]
pub fn kill_session(package: &Package, id: &str) {
    let output = scripted(package, "c2", &["kill", id]);
    assert_eq!(
        (
            output.status.code(),
            output.stdout.as_slice(),
            output.stderr.as_slice()
        ),
        (Some(0), &b""[..], &b""[..])
    );
}

fn extract_payload(archive: &std::ffi::OsStr, directory: &Path) -> (PathBuf, String) {
    let archive = PathBuf::from(archive).canonicalize().unwrap();
    assert!(
        archive.to_string_lossy().ends_with(".tar.gz"),
        "CLIMON2_E2E_ARCHIVE must name the exact .tar.gz release archive"
    );
    let listing = Command::new("/usr/bin/tar")
        .args(["-tzf"])
        .arg(&archive)
        .output()
        .unwrap();
    assert!(listing.status.success(), "{listing:?}");
    let listing = String::from_utf8(listing.stdout).unwrap();
    let root = listing.lines().next().unwrap().split('/').next().unwrap();
    let suffix = if cfg!(target_os = "linux") {
        "-linux-x86_64-gnu"
    } else {
        "-macos-universal"
    };
    let version = root
        .strip_prefix("climon2-")
        .and_then(|root| root.strip_suffix(suffix))
        .expect("release archive's versioned root");
    version.parse::<climon2_core::VersionName>().unwrap();
    let expected = [
        format!("{root}/install"),
        format!("{root}/c2"),
        format!("{root}/{version}/climon2-cli"),
        format!("{root}/{version}/climon2-daemon"),
        format!("{root}/{version}/climon2-client"),
        format!("{root}/{version}/climon2-monitor"),
        format!("{root}/{version}/climon2-relay"),
        format!("{root}/{version}/climon2-web"),
        format!("{root}/{version}/{LIBRARY}"),
        format!("{root}/LICENSE"),
        format!("{root}/THIRD-PARTY-LICENSES.txt"),
        format!("{root}/README.md"),
    ];
    let mut files: Vec<_> = listing
        .lines()
        .filter(|entry| !entry.ends_with('/'))
        .collect();
    for entry in listing.lines().filter(|entry| entry.ends_with('/')) {
        assert!(
            entry == format!("{root}/") || entry == format!("{root}/{version}/"),
            "unexpected archive directory: {entry}"
        );
    }
    files.sort_unstable();
    let mut expected: Vec<_> = expected.iter().map(String::as_str).collect();
    expected.sort_unstable();
    assert_eq!(
        files, expected,
        "release archive contains exactly the payload"
    );
    let extracted = Command::new("/usr/bin/tar")
        .args(["-xzf"])
        .arg(&archive)
        .arg("-C")
        .arg(directory)
        .output()
        .unwrap();
    assert!(extracted.status.success(), "{extracted:?}");
    (directory.join(root), version.to_owned())
}

/// Runs the installer `install` in the release folder `payload`, which
/// installs that release into `destination`.
pub fn run_installer(payload: &Path, destination: &Path) {
    run_installer_with(payload, destination, &[]);
}

/// [`run_installer`], with `arguments` after the destination.
pub fn run_installer_with(payload: &Path, destination: &Path, arguments: &[&str]) {
    let mut installer = Command::new(payload.join("install"));
    installer
        .env_clear()
        .env("HOME", payload)
        .env("PATH", "/usr/bin:/bin")
        .arg("--dir")
        .arg(destination)
        .args(arguments);
    if let Some(profile) = env::var_os("LLVM_PROFILE_FILE") {
        installer.env("LLVM_PROFILE_FILE", profile);
    }
    let output = installer.output().unwrap();
    assert!(output.status.success(), "{output:?}");
}
