#![cfg(any(target_os = "macos", target_os = "linux"))]

#[path = "exec/annotations.rs"]
mod annotations;

use climon2_core::{
    enclosing::{SessionTerminal, TERMINAL_VARIABLE},
    session::PROMPT,
};
use climon2_test_term::{
    TempHome, Terminal, bin_path, copy_executable, daemon_clock, give_up, hook_clock::StillClock,
    inside_session, runtime_directory,
};
use portable_pty::CommandBuilder;
use std::{
    ffi::{OsStr, OsString},
    fs,
    os::unix::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
    process::Command,
    sync::{Arc, Mutex, Weak},
};

/// The variable naming the hook file of the clock the CLI's own deadlines are set
/// and checked on: a new daemon's readiness, `c2 kill`'s wait for its client and
/// the hello of each session it probes.
const CLI_CLOCK: &str = "CLIMON2_CLI_CLOCK";
/// The variable naming the hook file of the client's clock.
const CLIENT_CLOCK: &str = "CLIMON2_CLIENT_CLOCK";

/// Everything every log under `folder` says, its folders' too.
fn logged(folder: &Path) -> String {
    let Ok(entries) = fs::read_dir(folder) else {
        return String::new();
    };
    entries
        .filter_map(Result::ok)
        .map(|entry| {
            let path = entry.path();
            match path.is_dir() {
                true => logged(&path),
                false => fs::read_to_string(&path).unwrap_or_default(),
            }
        })
        .collect()
}

struct Layout {
    directory: TempHome,
    installation: Arc<Installation>,
}

struct Installation(tempfile::TempDir);

static INSTALLATION: Mutex<Weak<Installation>> = Mutex::new(Weak::new());

impl Installation {
    fn new() -> Self {
        // On disk in Cargo's target folder: the copies are large, and the
        // temporary folder may be held in memory.
        let directory = tempfile::Builder::new()
            .prefix("binaries-")
            .tempdir_in(env!("CARGO_TARGET_TMPDIR"))
            .unwrap();
        let version = directory.path().join("exe").join(env!("CARGO_PKG_VERSION"));
        fs::create_dir_all(&version).unwrap();
        for binary in ["climon2-cli", "climon2-client", "climon2-daemon"] {
            copy_executable(&bin_path(binary), &version.join(binary));
        }
        // The client kills through its own version folder's library (#100).
        let library = climon2_test_term::client_library_path();
        copy_executable(&library, &version.join(library.file_name().unwrap()));
        Self(directory)
    }

    fn shared() -> Arc<Self> {
        let mut current = INSTALLATION.lock().unwrap();
        if let Some(installation) = current.upgrade() {
            return installation;
        }
        let installation = Arc::new(Self::new());
        *current = Arc::downgrade(&installation);
        installation
    }

    fn version(&self) -> PathBuf {
        self.0.path().join("exe").join(env!("CARGO_PKG_VERSION"))
    }
}

impl Layout {
    fn new() -> Self {
        Self::with_installation(Installation::shared())
    }

    fn private() -> Self {
        Self::with_installation(Arc::new(Installation::new()))
    }

    fn with_installation(installation: Arc<Installation>) -> Self {
        // Beside the installation: a test moves an installed client into
        // its own folder, and a move cannot cross file systems.
        let directory = tempfile::Builder::new()
            .prefix("exec-")
            .tempdir_in(env!("CARGO_TARGET_TMPDIR"))
            .unwrap();
        let home = directory.path().join("data");
        let layout = Self {
            directory: TempHome::new(directory, home),
            installation,
        };
        daemon_clock::stand_still(&layout.daemon_clock());
        layout
    }

    /// The turn clock of the layout's session daemons, which stands still
    /// ([`daemon_clock`]): a session waits for its first client until a test
    /// moves the clock.
    fn daemon_clock(&self) -> PathBuf {
        self.directory.path().join("daemon-clock")
    }

    fn home(&self) -> PathBuf {
        self.directory.path().join("data")
    }

    /// A clock for the CLI or its client, standing still from its first reading
    /// ([`CLI_CLOCK`], [`CLIENT_CLOCK`]).
    fn cli_clock(&self) -> StillClock {
        StillClock::stopped(self.directory.path().join("deadline-clock"))
    }

    /// The file the unconfirming session writes once a request has come after a hello:
    /// the Kill, which a client sends only once it has set the Kill's deadline.
    fn heard(&self) -> PathBuf {
        self.directory.path().join("heard")
    }

    /// Sets `clock` to `millis` and waits until a log in the home says that the
    /// deadline of `what` was checked at that reading and had not passed.
    fn kept(&self, clock: &StillClock, what: &str, millis: u64) {
        clock.set(millis);
        let line = format!("test hook: {what} kept at {millis} ms on a clock standing still");
        let logs = self.home().join("logs");
        give_up::wait_for(&line, || logged(&logs).contains(&line).then_some(()));
    }
    fn cli(&self) -> PathBuf {
        self.installation.version().join("climon2-cli")
    }
    fn fixture(&self) -> PathBuf {
        bin_path("climon2-cli-fixture")
    }
    fn marker(&self) -> &OsStr {
        self.directory.path().file_name().unwrap()
    }
    fn command(&self) -> CommandBuilder {
        let mut command = CommandBuilder::new(self.cli());
        self.configure(&mut command);
        command
    }

    fn configure(&self, command: &mut CommandBuilder) {
        command.env_clear();
        command.env("HOME", self.directory.path());
        command.env("CLIMON2_HOME", self.home());
        command.env("PATH", "/usr/bin:/bin");
        command.env("CLIMON2_TEST_ID", self.marker());
        command.env("CLIMON2_DAEMON_CLOCK", self.daemon_clock());
        for (variable, clock) in [give_up::daemon_startup(), give_up::cli_deadlines()] {
            command.env(variable, clock);
        }
        if let Some(profile) = std::env::var_os("LLVM_PROFILE_FILE") {
            command.env("LLVM_PROFILE_FILE", profile);
        }
        command.cwd(self.directory.path());
    }

    fn process(&self) -> Command {
        let mut command = climon2_test_term::process_command(self.cli());
        command
            .env_clear()
            .envs(give_up::session_limits())
            .env("HOME", self.directory.path())
            .env("CLIMON2_HOME", self.home());
        if let Some(profile) = std::env::var_os("LLVM_PROFILE_FILE") {
            command.env("LLVM_PROFILE_FILE", profile);
        }
        command
    }

    /// Waits until the layout's sessions have left no file and no process.
    fn clean(&self) {
        give_up::wait_for("session metadata/socket cleanup", || {
            (self.files_clean() && self.live_pids().is_empty()).then_some(())
        });
    }

    fn live_pids(&self) -> Vec<i32> {
        #[cfg(target_os = "macos")]
        const PROCESS_FLAGS: &str = "-axEww";
        #[cfg(target_os = "linux")]
        const PROCESS_FLAGS: &str = "axeww";
        let output = Command::new("/bin/ps")
            .args([PROCESS_FLAGS, "-o", "pid=,stat=,command="])
            .output()
            .unwrap();
        assert!(output.status.success());
        let marker = format!("CLIMON2_TEST_ID={}", self.marker().to_string_lossy());
        String::from_utf8_lossy(&output.stdout)
            .lines()
            .filter_map(|line| {
                let mut fields = line.split_whitespace();
                let pid = fields.next()?.parse().ok()?;
                let zombie = fields.next().is_some_and(|state| state.starts_with('Z'));
                (!zombie && fields.any(|field| field == marker)).then_some(pid)
            })
            .collect()
    }

    fn files_clean(&self) -> bool {
        let home = self.home();
        let sessions = home.join("sessions");
        if sessions.exists() && fs::read_dir(sessions).unwrap().count() != 0 {
            return false;
        }
        if home.exists() {
            let runtime = runtime_directory(&home);
            if runtime.exists() && fs::read_dir(&runtime).unwrap().count() != 0 {
                return false;
            }
        }
        true
    }
}

impl Drop for Layout {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            return;
        }
        for pid in self.live_pids() {
            unsafe { libc::kill(pid, libc::SIGTERM) };
        }
        climon2_test_term::give_up::poll_for(|| self.live_pids().is_empty().then_some(()));
        for pid in self.live_pids() {
            unsafe { libc::kill(pid, libc::SIGKILL) };
        }
    }
}

/// #17/#20: reject either redirected terminal descriptor before spawning.
#[test]
fn exec_rejects_non_tty_before_creating_a_session() {
    let layout = Layout::new();
    let output = layout
        .process()
        .arg("exec")
        .arg(layout.fixture())
        .arg("hold")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(125));
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("c2 exec needs a terminal"));
    layout.clean();
}

/// Section 1.3; CFG-01 (exec case): exec validates the whole file, including
/// the `monitor` section, and refuses any invalid setting before a session
/// exists.
#[test]
fn invalid_exec_config_is_rejected_before_session_side_effects() {
    let layout = Layout::new();
    fs::create_dir_all(layout.home()).unwrap();
    for (config, expected) in [
        ("scrollback.max_rows = 100001", "scrollback.max_rows"),
        (
            r#"monitor.limits.ui.fps = "x""#,
            r#"monitor.limits.ui.fps: invalid type: string "x", expected u32"#,
        ),
        (
            "monitor.limits.retry = { initial_ms = 30001, cap_ms = 30000 }",
            "monitor.limits.retry.initial_ms (30001) may not exceed",
        ),
    ] {
        fs::write(layout.home().join("config.toml"), config).unwrap();
        let pid_path = layout.directory.path().join("command-pid");
        let mut command = layout.command();
        command.env("FIXTURE_PID_PATH", &pid_path);
        command.args(["exec"]);
        command.arg(layout.fixture());
        command.arg("hold");
        let mut terminal = Terminal::spawn(command, 24, 120).unwrap();
        assert_eq!(terminal.wait_exit().unwrap(), 125);
        assert!(
            unwrapped(&terminal.screen()).contains(expected),
            "{config}: {}",
            terminal.screen()
        );
        assert!(!pid_path.exists());
        assert!(
            !layout.home().join("sessions").exists(),
            "invalid config must be rejected before session creation"
        );
    }
    layout.clean();
}

/// #19/#20: real installed siblings, initial dimensions, early command exit.
#[test]
fn packaged_exec_preserves_final_command_status() {
    let layout = Layout::new();
    let mut command = layout.command();
    command.args(["exec"]);
    command.arg(layout.fixture());
    command.args(["exit", "43"]);
    let mut terminal = Terminal::spawn(command, 31, 97).unwrap();
    let status = terminal.wait_exit().unwrap_or_else(|error| {
        let paths = fs::read_dir(layout.home().join("logs"))
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .flat_map(|entry| fs::read_dir(entry.path()).into_iter().flatten())
            .filter_map(Result::ok)
            .filter_map(|entry| fs::read_to_string(entry.path()).ok())
            .collect::<Vec<_>>();
        panic!("{error}\nlogs:\n{}", paths.join("\n---\n"));
    });
    assert_eq!(status, 43, "exec failed: {}", terminal.screen());
    layout.clean();
}

/// Types `command` until `output` appears, as `climon2-e2e`'s packaged tests do. A
/// client discards keys typed while it restores and nothing on the screen marks the end
/// of that, so `command` must be harmless to repeat; once its output appears the client
/// forwards input, and the input a test needs is then sent once.
fn type_until(terminal: &mut Terminal, command: &str, output: &str) {
    give_up::retrying(&format!("{output:?} in answer to {command:?}"), |again| {
        if again {
            terminal.wait_for_input_ready().unwrap();
            terminal.send(command).unwrap();
        }
        terminal.screen().contains(output).then_some(())
    });
}

#[test]
fn exec_restores_a_waiting_alternate_screen_without_application_redraw() {
    use std::os::unix::fs::PermissionsExt;

    let layout = Layout::private();
    let ready = layout.directory.path().join("tui-ready");
    let version = layout.installation.version();
    let client = version.join("climon2-client");
    // The real client attaches through its own version folder's library
    // (#101): it stays `climon2-client`, in a folder of its release beside
    // that library.
    let real_folder = layout
        .directory
        .path()
        .join("real")
        .join(version.file_name().unwrap());
    fs::create_dir_all(&real_folder).unwrap();
    let real_client = real_folder.join("climon2-client");
    fs::rename(&client, &real_client).unwrap();
    let library = climon2_core::layout::client_library_name();
    copy_executable(&version.join(&library), &real_folder.join(&library));
    fs::write(
        &client,
        "#!/bin/sh\nwhile [ ! -e \"$FIXTURE_TUI_READY\" ]; do /bin/sleep 0.01; done\nexec \"$FIXTURE_REAL_CLIENT\" \"$@\"\n",
    )
    .unwrap();
    fs::set_permissions(&client, fs::Permissions::from_mode(0o755)).unwrap();

    let mut command = layout.command();
    command.env("FIXTURE_TUI_READY", &ready);
    command.env("FIXTURE_REAL_CLIENT", &real_client);
    command.args(["exec"]);
    command.arg(layout.fixture());
    command.arg("tui");
    let mut terminal = Terminal::spawn(command, 31, 97).unwrap();
    terminal.wait_for_text("RESTORED-DISPLAY").unwrap();
    terminal.wait_for_bytes(b"\x1b[?1049h").unwrap();
    terminal.wait_for_bytes(b"\x1b[?2004h").unwrap();
    assert!(ready.exists(), "client attached before the TUI drew");
    assert_eq!(
        fs::read_to_string(layout.directory.path().join("draw-count")).unwrap(),
        "1"
    );

    type_until(&mut terminal, "probe", "probe");
    terminal.send(b"x").unwrap();
    terminal.wait_for_bytes(b"INPUT-ACCEPTED").unwrap();
    assert_eq!(
        fs::read_to_string(layout.directory.path().join("draw-count")).unwrap(),
        "1"
    );
    assert_eq!(terminal.wait_exit().unwrap(), 42);
    layout.clean();
}

/// DSC-06 (CLI part): a detached session stays live, and attach finds it again by a one-digit
/// prefix in the other case, framed by hyphens.
#[test]
fn packaged_client_can_detach_and_reattach_to_a_live_session() {
    let layout = Layout::new();
    let mut command = layout.command();
    command.args(["exec"]);
    command.arg(layout.fixture());
    command.arg("hold");
    let mut first = Terminal::spawn(command, 31, 97).unwrap();
    first.wait_for_text("FIXTURE_READY").unwrap();
    let metadata = only_metadata(&layout);

    type_until(&mut first, "probe-1\n", "probe-1");
    first.send(b"\x1dd").unwrap();
    let status = first.wait_exit().unwrap();
    assert_eq!(status, 0, "detach failed: {}", first.screen());

    let mut command = layout.command();
    command.args([
        "attach",
        &format!(
            "-{}-",
            metadata.session_id.as_str()[..1].to_ascii_uppercase()
        ),
    ]);
    let mut second = Terminal::spawn(command, 31, 97).unwrap();
    second.wait_for_text("FIXTURE_READY").unwrap();
    type_until(&mut second, "probe-2\n", "probe-2");
    second.send(b"exit\n").unwrap();
    assert_eq!(second.wait_exit().unwrap(), 0);
    layout.clean();
}

fn hex(value: &OsStr) -> String {
    value
        .as_bytes()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// The only log a role wrote in a session-log directory: `<role>.log`, or
/// `<role>-<stamp>-<pid>.log` for a per-invocation client log.
fn role_log(directory: &std::path::Path, role: &str) -> String {
    let paths = fs::read_dir(directory)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            let name = path.file_name().unwrap().to_str().unwrap();
            name == format!("{role}.log") || name.starts_with(&format!("{role}-"))
        })
        .collect::<Vec<_>>();
    assert_eq!(paths.len(), 1, "{role}: {paths:?}");
    fs::read_to_string(&paths[0]).unwrap()
}

fn only_metadata(layout: &Layout) -> climon2_core::metadata::SessionMetadata {
    let paths = fs::read_dir(layout.home().join("sessions"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect::<Vec<_>>();
    assert_eq!(paths.len(), 1);
    climon2_core::metadata::SessionMetadata::from_json(&paths[0], &fs::read(&paths[0]).unwrap())
        .unwrap()
}

fn fixture_runtime_environment(layout: &Layout) -> std::collections::BTreeMap<String, String> {
    let mut command = Command::new(layout.fixture());
    command
        .arg("environment")
        .env_clear()
        .current_dir(layout.directory.path());
    let mut expected = std::collections::BTreeMap::new();
    if let Some(profile) = std::env::var_os("LLVM_PROFILE_FILE") {
        command.env("LLVM_PROFILE_FILE", &profile);
        expected.insert(hex(OsStr::new("LLVM_PROFILE_FILE")), hex(&profile));
    }
    let output = command.output().unwrap();
    assert!(output.status.success());
    let actual: std::collections::BTreeMap<String, String> =
        serde_json::from_slice(&output.stdout).unwrap();
    // Coverage's pre-main runtime may add this marker even without climon2.
    let marker = hex(OsStr::new("__LLVM_PROFILE_RT_INIT_ONCE"));
    if actual.contains_key(&marker) {
        expected.insert(marker.clone(), marker);
    }
    assert_eq!(actual, expected);
    actual
}

/// The session's terminal, as the environment in a fixture's report names it.
fn named_terminal(report: &serde_json::Value) -> OsString {
    let hexed = report["env"][hex(OsStr::new(TERMINAL_VARIABLE))]
        .as_str()
        .unwrap();
    let bytes = (0..hexed.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&hexed[at..at + 2], 16).unwrap())
        .collect();
    OsString::from_vec(bytes)
}

/// #29/#36, plan 1.17: exact OS strings, cwd, whole inherited environment, a
/// replaced TERM/COLORTERM identity and no client startup envelope. The
/// session's own starting annotations (#600), and any inherited, reach neither
/// its command nor a log.
#[test]
fn packaged_exec_preserves_runtime_argv_cwd_environment_and_initial_size() {
    let layout = Layout::new();
    let mut command = layout.command();
    let odd = OsString::from_vec(b"non-utf8-\xff".to_vec());
    command.env("SECRET_VALUE", &odd);
    command.env("TERM", "vt100");
    command.env("COLORTERM", "");
    command.env("CLIMON2_CLIENT_STARTUP", "inherited startup input");
    command.env("CLIMON2_SESSION_ANNOTATIONS", "inherited annotations");
    command.env("SHELL", "");
    let report_path = layout.directory.path().join("runtime-report.json");
    command.env("FIXTURE_REPORT_PATH", &report_path);
    let release = layout.directory.path().join("release-report");
    command.env("FIXTURE_REPORT_RELEASE", &release);
    command.args(["exec", "--name", "named-by-its-user", "--note", "noted"]);
    command.arg(layout.fixture());
    command.args(["report", "", "--looks-like-option", "literal $ ; ' \""]);
    command.arg(&odd);
    let mut terminal = Terminal::spawn(command, 31, 97).unwrap();
    terminal.wait_for_text("FIXTURE_READY").unwrap();
    let metadata = only_metadata(&layout);
    let expected_args = serde_json::json!([
        "",
        hex(OsStr::new("--looks-like-option")),
        hex(OsStr::new("literal $ ; ' \"")),
        hex(&odd)
    ]);
    let report: serde_json::Value =
        serde_json::from_slice(&fs::read(&report_path).unwrap()).unwrap();
    let terminal_name = named_terminal(&report);
    let named: SessionTerminal = terminal_name.to_str().unwrap().parse().unwrap();
    assert_eq!(named.daemon_pid, metadata.daemon_pid);
    assert_eq!(report["argv"], expected_args);
    assert_eq!(report["cwd"], hex(layout.directory.path().as_os_str()));
    assert_eq!(report["cols"], 97);
    assert_eq!(report["rows"], 31);
    let (startup, startup_clock) = give_up::daemon_startup();
    let (cli, cli_clock) = give_up::cli_deadlines();
    let mut expected_environment: std::collections::BTreeMap<_, _> = [
        (startup, OsString::from(startup_clock)),
        (cli, OsString::from(cli_clock)),
        ("HOME", layout.directory.path().as_os_str().to_owned()),
        ("CLIMON2_HOME", layout.home().into_os_string()),
        ("PATH", "/usr/bin:/bin".into()),
        ("CLIMON2_TEST_ID", layout.marker().to_owned()),
        (
            "CLIMON2_DAEMON_CLOCK",
            layout.daemon_clock().into_os_string(),
        ),
        ("SECRET_VALUE", odd),
        ("TERM", "xterm-256color".into()),
        ("COLORTERM", "truecolor".into()),
        ("SHELL", "".into()),
        ("CLIMON2_SESSION_ID", metadata.session_id.as_str().into()),
        ("CLIMON2_SESSION_DEPTH", "1".into()),
        ("CLIMON2_SESSION_INHERITED_DEPTH", "1".into()),
        ("CLIMON2_SESSION_TERMINAL", terminal_name),
        ("FIXTURE_REPORT_PATH", report_path.as_os_str().to_owned()),
        ("FIXTURE_REPORT_RELEASE", release.as_os_str().to_owned()),
    ]
    .into_iter()
    .map(|(key, value)| (hex(OsStr::new(key)), hex(&value)))
    .collect();
    expected_environment.extend(fixture_runtime_environment(&layout));
    assert_eq!(
        report["env"],
        serde_json::to_value(expected_environment).unwrap()
    );
    fs::write(&release, b"").unwrap();
    assert_eq!(terminal.wait_exit().unwrap(), 0);
    let logs = layout
        .home()
        .join("logs")
        .join(metadata.session_id.as_str());
    for role in ["cli", "daemon", "client"] {
        let contents = role_log(&logs, role);
        assert!(contents.contains(&format!("role={role}")));
        assert!(!contents.contains("SECRET_VALUE"));
        assert!(!contents.contains("looks-like-option"));
        assert!(!contents.contains("named-by-its-user"));
        assert!(!contents.contains("noted"));
    }
    let general = fs::read_dir(layout.home().join("logs/general"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let contents = fs::read_to_string(&general).unwrap();
    assert!(contents.contains(&format!(
        "session {} started; continuing in ",
        metadata.session_id
    )));
    assert!(
        fs::read_to_string(logs.join("cli.log"))
            .unwrap()
            .contains(general.to_str().unwrap())
    );
    layout.clean();
}

/// #29: malformed enclosing depth defaults to one; ordinal exceptions are exact.
/// #139: each waits for Enter; the overflow fails before it asks.
#[test]
fn nested_warning_uses_exact_ordinal_and_overflow_never_spawns() {
    let layout = Layout::new();
    for (depth, ordinal) in [
        ("garbage", "1st"),
        ("0", "1st"),
        ("1", "1st"),
        ("2", "2nd"),
        ("3", "3rd"),
        ("11", "11th"),
        ("12", "12th"),
        ("13", "13th"),
        ("21", "21st"),
        ("112", "112th"),
    ] {
        let mut command = layout.command();
        inside_session(&mut command, OUTER, depth);
        command.arg("exec");
        command.arg(layout.fixture());
        command.args(["exit", "0"]);
        let mut terminal = Terminal::spawn(command, 24, 80).unwrap();
        terminal
            .wait_for_bytes(
                format!("Starting climon2 session nested for the {ordinal} time").as_bytes(),
            )
            .unwrap();
        terminal.wait_for_text(PROMPT).unwrap();
        terminal.send("\r").unwrap();
        assert_eq!(terminal.wait_exit().unwrap(), 0);
        layout.clean();
    }
    let mut command = layout.command();
    inside_session(&mut command, OUTER, "4294967295");
    command.arg("exec");
    command.arg(layout.fixture());
    command.arg("hold");
    let mut terminal = Terminal::spawn(command, 24, 80).unwrap();
    terminal.wait_for_text("session depth exceeds u32").unwrap();
    assert_eq!(terminal.wait_exit().unwrap(), 125);
    // #139: before any session log exists, the general log records the
    // overflow, and the error names it.
    let received = String::from_utf8_lossy(&terminal.received()).into_owned();
    let recorded: Vec<_> = fs::read_dir(layout.home().join("logs/general"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            fs::read_to_string(path)
                .unwrap()
                .contains("session depth exceeds u32")
        })
        .collect();
    let [general] = recorded.as_slice() else {
        panic!("{recorded:?}")
    };
    assert!(
        received.contains(&format!(
            "(logs: {})",
            general.canonicalize().unwrap().display()
        )),
        "{received}"
    );
    layout.clean();
}

/// #29/#36, plan 1.17: shells remain programs; real nested bash inherits depth
/// and every layer sees the fixed terminal identity.
#[test]
fn actual_nested_bash_session_increments_depth_and_sees_the_fixed_terminal_identity() {
    let layout = Layout::new();
    let mut command = layout.command();
    command.env("TERM", "dumb");
    command.env("COLORTERM", "24bit");
    let report_path = layout.directory.path().join("nested-report.json");
    command.env("FIXTURE_REPORT_PATH", &report_path);
    command.args([
        "exec",
        "/bin/bash",
        "--noprofile",
        "--norc",
        "-c",
        "\"$1\" exec --nested \"$2\" report",
        "bash",
    ]);
    command.arg(layout.cli());
    command.arg(layout.fixture());
    let mut terminal = Terminal::spawn(command, 31, 120).unwrap();
    terminal.wait_for_text("FIXTURE_READY").unwrap();
    let report: serde_json::Value =
        serde_json::from_slice(&fs::read(report_path).unwrap()).unwrap();
    assert_eq!(
        report["env"][hex(OsStr::new("CLIMON2_SESSION_DEPTH"))],
        hex(OsStr::new("2"))
    );
    assert_eq!(
        report["env"][hex(OsStr::new("TERM"))],
        hex(OsStr::new("xterm-256color"))
    );
    assert_eq!(
        report["env"][hex(OsStr::new("COLORTERM"))],
        hex(OsStr::new("truecolor"))
    );
    assert_eq!(terminal.wait_exit().unwrap(), 0);
    layout.clean();
}

/// #17/#19: command failures are not collapsed into the climon2 error code.
#[test]
fn startup_failure_codes_and_signal_exit_are_preserved() {
    let layout = Layout::new();
    let invalid = layout.directory.path().join("not-executable");
    fs::write(&invalid, "not executable").unwrap();
    for (program, args, expected) in [
        (
            PathBuf::from("certainly-no-such-climon2-command"),
            vec![],
            127,
        ),
        (invalid, vec![], 126),
        (layout.fixture(), vec!["signal", "15"], 143),
        (layout.fixture(), vec!["exit", "125"], 125),
        (layout.fixture(), vec!["exit", "127"], 127),
    ] {
        let mut command = layout.command();
        command.arg("exec");
        command.arg(program);
        command.args(args);
        let mut terminal = Terminal::spawn(command, 24, 80).unwrap();
        assert_eq!(terminal.wait_exit().unwrap(), expected);
        layout.clean();
    }
}

/// #20: actual client SIGWINCH changes the command's real PTY dimensions.
#[test]
fn resizing_outer_terminal_resizes_the_running_command() {
    let layout = Layout::new();
    let mut command = layout.command();
    command.arg("exec");
    command.arg(layout.fixture());
    command.arg("hold");
    let mut terminal = Terminal::spawn(command, 31, 97).unwrap();
    terminal.wait_for_text("FIXTURE_READY").unwrap();
    type_until(&mut terminal, "probe\n", "probe");
    terminal.resize(44, 132).unwrap();
    // A resize reaches the client as a signal, outside the stream of keys,
    // so a line typed right after it may reach the command first (#1107).
    // Each line asks the command its size again until the resize arrives.
    type_until(&mut terminal, "size\n", "SIZE:132x44");
    terminal.send(b"exit\n").unwrap();
    assert_eq!(terminal.wait_exit().unwrap(), 0);
    layout.clean();
}

/// #19/#25: after Ready, every unsuccessful exec ends daemon and command.
#[test]
fn missing_client_after_ready_cleans_command_and_names_version_with_logs() {
    let layout = Layout::private();
    fs::remove_file(layout.installation.version().join("climon2-client")).unwrap();
    let pid_path = layout.directory.path().join("command-pid");
    let mut command = layout.command();
    command.env("FIXTURE_PID_PATH", &pid_path);
    command.arg("exec");
    command.arg(layout.fixture());
    command.arg("hold");
    let mut terminal = Terminal::spawn(command, 24, 120).unwrap();
    terminal
        .wait_for_text(concat!(
            "needs climon2 ",
            env!("CARGO_PKG_VERSION"),
            ", which is not installed"
        ))
        .unwrap();
    assert_eq!(terminal.wait_exit().unwrap(), 125);
    assert!(terminal.screen().contains("(logs: "));
    if let Ok(pid) = fs::read_to_string(pid_path) {
        assert_eq!(unsafe { libc::kill(pid.parse().unwrap(), 0) }, -1);
    }
    layout.clean();
}

/// #19: startup timeout remains the product's five seconds and never launches command.
/// The CLI's clock stands still (`CLIMON2_CLI_CLOCK`), so the five seconds pass only
/// when the test moves it: 1 ms short of them the CLI has checked its deadline and still
/// waits, with no command launched, and at them it gives up. That the end came from its
/// readiness deadline, and not from something else, is shown by the error only that
/// deadline gives (#1154).
#[test]
fn never_ready_daemon_is_killed_at_its_five_second_deadline() {
    let layout = Layout::new();
    let pid_path = layout.directory.path().join("command-pid");
    let clock = layout.cli_clock();
    let mut command = layout.command();
    command.env("CLIMON2_DAEMON_FAULT", "never-ready");
    command.env(CLI_CLOCK, clock.file());
    command.env("FIXTURE_PID_PATH", &pid_path);
    command.arg("exec");
    command.arg(layout.fixture());
    command.arg("hold");
    let mut terminal = Terminal::spawn(command, 24, 120).unwrap();
    // Every reading is 0 until the clock is moved: once the deadline has been kept
    // there, it was set at 0.
    layout.kept(&clock, "daemon readiness", 0);
    layout.kept(&clock, "daemon readiness", 4999);
    assert!(
        layout.live_pids().contains(&terminal.pid()),
        "ended before its deadline:\n{}",
        terminal.screen()
    );
    assert!(!pid_path.exists());
    clock.set(5000);
    assert_eq!(terminal.wait_exit().unwrap(), 125);
    assert!(terminal.screen().contains("daemon readiness timed out"));
    assert!(!pid_path.exists());
    assert!(terminal.screen().contains("(logs: "));
    layout.clean();
}

/// #19: canonicalization succeeding does not mean the client can be executed.
#[test]
fn unexecutable_client_after_ready_cleans_daemon_and_command() {
    use std::os::unix::fs::PermissionsExt;
    let layout = Layout::private();
    let client = layout.installation.version().join("climon2-client");
    fs::set_permissions(client, fs::Permissions::from_mode(0o600)).unwrap();
    let pid_path = layout.directory.path().join("command-pid");
    let mut command = layout.command();
    command.env("FIXTURE_PID_PATH", &pid_path);
    command.arg("exec");
    command.arg(layout.fixture());
    command.arg("hold");
    let mut terminal = Terminal::spawn(command, 24, 120).unwrap();
    assert_eq!(terminal.wait_exit().unwrap(), 125);
    if let Ok(pid) = fs::read_to_string(pid_path) {
        assert_eq!(unsafe { libc::kill(pid.parse().unwrap(), 0) }, -1);
    }
    let screen = terminal.screen();
    assert!(screen.contains("Permission denied"), "{screen}");
    layout.clean();
}

/// #17: invoking through a symlink still locates canonical version companions.
#[test]
fn cli_symlink_does_not_change_companion_resolution() {
    let layout = Layout::new();
    let alias = layout.directory.path().join("cli-alias");
    std::os::unix::fs::symlink(layout.cli(), &alias).unwrap();
    let mut command = CommandBuilder::new(alias);
    layout.configure(&mut command);
    command.arg("exec");
    command.arg(layout.fixture());
    command.args(["exit", "42"]);
    let mut terminal = Terminal::spawn(command, 24, 80).unwrap();
    assert_eq!(terminal.wait_exit().unwrap(), 42);
    layout.clean();
}

/// #20: zero outer dimensions are converted before the command starts.
#[test]
fn zero_initial_terminal_size_falls_back_to_80_by_24() {
    use std::io::Read;
    let layout = Layout::new();
    let allocation = climon2_platform::pty::allocation().unwrap();
    let pair = portable_pty::native_pty_system()
        .openpty(portable_pty::PtySize {
            rows: 0,
            cols: 0,
            pixel_width: 0,
            pixel_height: 0,
        })
        .unwrap();
    drop(allocation);
    let mut command = layout.command();
    command.arg("exec");
    command.arg(layout.fixture());
    // Prints the size and exits: nothing is typed while the client may still be restoring.
    command.arg("size");
    let mut reader = pair.master.try_clone_reader().unwrap();
    let fd = pair.master.as_raw_fd().unwrap();
    let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
    assert_eq!(
        unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) },
        0
    );
    // Spawned outside Terminal, which would otherwise supply SHELL (#170).
    command.env("SHELL", climon2_test_term::harness_shell());
    climon2_platform::process::unix::before_fork();
    let mut child = pair.slave.spawn_command(command).unwrap();
    drop(pair.slave);
    let mut output = Vec::new();
    let mut bytes = [0; 4096];
    give_up::wait_for("the end of the terminal's output", || {
        match reader.read(&mut bytes) {
            Ok(0) => return Some(()),
            Ok(count) => output.extend_from_slice(&bytes[..count]),
            Err(error) if error.raw_os_error() == Some(libc::EIO) => return Some(()),
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {}
            Err(error) => panic!("{error}"),
        }
        None
    });
    let output = String::from_utf8_lossy(&output);
    assert_eq!(child.wait().unwrap().exit_code(), 0, "{output}");
    assert!(output.contains("SIZE:80x24"), "{output}");
    layout.clean();
}

/// #17: an inherited deleted cwd is an unlaunchable command, not own failure.
#[test]
fn deleted_working_directory_is_startup_status_126() {
    let layout = Layout::new();
    let cwd = layout.directory.path().join("removed");
    fs::create_dir(&cwd).unwrap();
    let mut command = CommandBuilder::new(layout.fixture());
    layout.configure(&mut command);
    command.cwd(cwd);
    command.arg("removed-cwd");
    command.arg(layout.cli());
    command.arg(layout.fixture());
    let mut terminal = Terminal::spawn(command, 24, 80).unwrap();
    assert_eq!(terminal.wait_exit().unwrap(), 126);
    layout.clean();
}

/// #20: either single redirected descriptor is sufficient to reject exec.
#[test]
fn exec_requires_both_stdin_and_stdout_ttys_but_not_stderr() {
    use std::{
        os::fd::{FromRawFd, OwnedFd},
        process::Stdio,
    };
    let layout = Layout::new();
    let mut master = -1;
    let mut slave = -1;
    let allocation = climon2_platform::pty::allocation().unwrap();
    assert_eq!(
        unsafe {
            libc::openpty(
                &mut master,
                &mut slave,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        },
        0
    );
    drop(allocation);
    let master = unsafe { OwnedFd::from_raw_fd(master) };
    let slave = unsafe { OwnedFd::from_raw_fd(slave) };
    for (input, output) in [
        (Stdio::from(slave.try_clone().unwrap()), Stdio::piped()),
        (Stdio::null(), Stdio::from(slave.try_clone().unwrap())),
    ] {
        let output = layout
            .process()
            .arg("exec")
            .arg(layout.fixture())
            .arg("hold")
            .stdin(input)
            .stdout(output)
            .stderr(Stdio::piped())
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(125));
        assert!(String::from_utf8_lossy(&output.stderr).contains("c2 exec needs a terminal"));
    }
    drop(master);
    layout.clean();
}

/// #17/#25: unresolved home never advertises logs; written general logs do.
#[test]
fn invalid_home_and_filter_fail_with_only_actual_written_log_paths() {
    let layout = Layout::new();
    for home in ["", "relative"] {
        let output = layout
            .process()
            .args(["list"])
            .env("CLIMON2_HOME", home)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(125));
        assert!(output.stdout.is_empty());
        assert!(!String::from_utf8_lossy(&output.stderr).contains("(logs: "));
    }

    let output = layout
        .process()
        .args(["list"])
        .env("CLIMON2_LOG", "[")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(125));
    let error = String::from_utf8(output.stderr).unwrap();
    assert_eq!(error.lines().count(), 1);
    assert!(
        error.contains(&format!("(logs: {}/logs/general/", layout.home().display())),
        "{error}"
    );
}

/// The report as one line: a restored display reaches the terminal cut into rows.
fn unwrapped(screen: &str) -> String {
    screen.lines().map(str::trim_end).collect()
}

/// #25/#28: one read filter reaches daemon args/client env without altering command.
#[test]
fn log_filter_is_forwarded_to_companions_without_changing_command_environment() {
    let layout = Layout::new();
    let mut command = layout.command();
    command.env("CLIMON2_LOG", "warn");
    let release = layout.directory.path().join("release-report");
    command.env("FIXTURE_REPORT_RELEASE", &release);
    command.arg("exec");
    command.arg(layout.fixture());
    command.arg("report");
    let mut terminal = Terminal::spawn(command, 31, 120).unwrap();
    terminal.wait_for_text("FIXTURE_READY").unwrap();
    let pair = format!(
        "\"{}\":\"{}\"",
        hex(OsStr::new("CLIMON2_LOG")),
        hex(OsStr::new("warn"))
    );
    let report = unwrapped(&terminal.screen());
    assert!(report.contains(&pair), "{report}");
    let metadata = only_metadata(&layout);
    fs::write(&release, b"").unwrap();
    assert_eq!(terminal.wait_exit().unwrap(), 0);
    for role in ["cli", "daemon", "client"] {
        let log = role_log(
            &layout
                .home()
                .join("logs")
                .join(metadata.session_id.as_str()),
            role,
        );
        assert!(!log.contains("DEBUG"), "{role}: {log}");
        assert!(!log.contains("TRACE"), "{role}: {log}");
    }
    layout.clean();
}

/// #17/#25: unusual absolute log paths cannot inject a second diagnostic line.
#[test]
fn log_suffix_escapes_control_characters_in_the_actual_absolute_home() {
    let layout = Layout::new();
    let home = layout.directory.path().join("data\nnext");
    let output = layout
        .process()
        .args(["exec", "/usr/bin/true"])
        .env("CLIMON2_HOME", &home)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(125));
    let error = String::from_utf8(output.stderr).unwrap();
    assert_eq!(error.lines().count(), 1);
    assert!(error.contains("data\\nnext/logs/general/"), "{error}");
    assert_eq!(fs::read_dir(home.join("logs/general")).unwrap().count(), 1);
}

/// Starts `c2 exec <fixture> <mode>` attached in a terminal and waits for the fixture.
fn held_session(
    layout: &Layout,
    mode: &str,
) -> (Terminal, climon2_core::metadata::SessionMetadata) {
    let mut command = layout.command();
    command.args(["exec"]);
    command.arg(layout.fixture());
    command.arg(mode);
    let mut terminal = Terminal::spawn(command, 31, 97).unwrap();
    terminal.wait_for_text("FIXTURE_READY").unwrap();
    (terminal, only_metadata(layout))
}

/// `c2 kill` with no terminal and an inherited attach envelope that must be
/// overwritten: (status, stdout, stderr).
fn kill_session(layout: &Layout, selector: &str) -> (i32, String, String) {
    kill_through(layout.process(), layout, selector)
}

/// [`kill_session`] with `cli` as the CLI to run.
fn kill_through(cli: Command, layout: &Layout, selector: &str) -> (i32, String, String) {
    let output = kill_spawned(cli, layout, selector)
        .wait_with_output()
        .unwrap();
    (
        output.status.code().unwrap(),
        String::from_utf8(output.stdout).unwrap(),
        String::from_utf8(output.stderr).unwrap(),
    )
}

/// [`kill_through`], started: its output is piped.
fn kill_spawned(mut cli: Command, layout: &Layout, selector: &str) -> std::process::Child {
    cli.env("CLIMON2_TEST_ID", layout.marker())
        .env(
            "CLIMON2_CLIENT_STARTUP",
            r#"{"schema":1,"operation":"attach","settings":{"escape_prefix":29,"take_control_key":20}}"#,
        )
        .args(["kill", selector])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap()
}

/// ADR 0001, #2248: `c2 list` shows a session whose daemon answers its probe just short of
/// two seconds, and says of one that has not answered at two seconds that it did not (#2292),
/// deleting nothing. The daemon is stopped, so it answers only when the test lets it, and the two
/// seconds pass only on the CLI's clock, which the test moves.
#[test]
fn list_waits_two_seconds_for_a_daemon_and_says_when_one_has_not_answered() {
    let layout = Layout::new();
    let (mut terminal, metadata) = held_session(&layout, "hold");
    let daemon = metadata.daemon_pid as i32;
    let id = metadata.session_id.as_str();

    let (listing, _) = list_of_a_stopped_daemon(&layout, daemon);
    assert_eq!(unsafe { libc::kill(daemon, libc::SIGCONT) }, 0);
    let table = listed(listing);
    assert!(table.contains(id), "{table}");
    assert!(!table.contains("unanswered"), "{table}");

    let (listing, clock) = list_of_a_stopped_daemon(&layout, daemon);
    clock.set(2_000);
    let table = listed(listing);
    assert!(table.contains(id), "{table}");
    assert!(table.contains("  unanswered  "), "{table}");
    assert_eq!(unsafe { libc::kill(daemon, libc::SIGCONT) }, 0);
    assert_eq!(only_metadata(&layout).session_id, metadata.session_id);

    assert_eq!(kill_session(&layout, id), (0, String::new(), String::new()));
    terminal.wait_exit().unwrap();
    layout.clean();
}

/// Stops the process `daemon` and starts `c2 list`, which has found its probe's deadline
/// not yet passed 1 ms short of two seconds, on the clock it runs on, and still runs.
fn list_of_a_stopped_daemon(layout: &Layout, daemon: i32) -> (std::process::Child, StillClock) {
    assert_eq!(unsafe { libc::kill(daemon, libc::SIGSTOP) }, 0);
    // The logs say what an earlier list kept, so each has its own.
    let _ = fs::remove_dir_all(layout.home().join("logs/general"));
    let clock = layout.cli_clock();
    let mut listing = layout
        .process()
        .env(CLI_CLOCK, clock.file())
        .arg("list")
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    layout.kept(&clock, "session probe", 0);
    layout.kept(&clock, "session probe", 1_999);
    assert!(listing.try_wait().unwrap().is_none(), "ended early");
    (listing, clock)
}

/// What `listing` printed, once it ended well.
fn listed(listing: std::process::Child) -> String {
    let output = listing.wait_with_output().unwrap();
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout).unwrap()
}

/// DSC-06 (CLI part): kill selects a detached live session by prefix and succeeds silently,
/// only once the session's files are cleaned up.
#[test]
fn kill_terminates_a_detached_session_silently_after_cleanup() {
    let layout = Layout::new();
    let (mut terminal, metadata) = held_session(&layout, "hold");
    type_until(&mut terminal, "probe\n", "probe");
    terminal.send(b"\x1dd").unwrap();
    assert_eq!(terminal.wait_exit().unwrap(), 0);

    let selector = &metadata.session_id.as_str()[..1];
    assert_eq!(
        kill_session(&layout, selector),
        (0, String::new(), String::new())
    );
    assert!(layout.files_clean(), "kill confirmed before cleanup");
    layout.clean();
}

/// DSC-06 (CLI part): kill of an attached live session succeeds silently, and the attached
/// client exits with the command's signal status.
#[test]
fn kill_while_attached_gives_the_client_the_signal_status() {
    let layout = Layout::new();
    // A reader can see Linux close the terminal before the leader is signalled (ADR 0003).
    let (mut terminal, metadata) = held_session(&layout, "await-signal");
    assert_eq!(
        kill_session(&layout, metadata.session_id.as_str()),
        (0, String::new(), String::new())
    );
    assert_eq!(terminal.wait_exit().unwrap(), 129);
    layout.clean();
}

/// DSC-06 (CLI part): attach to a detached live session replaces an inherited kill envelope
/// with its own, so it attaches instead of killing.
#[test]
fn attach_overwrites_an_inherited_kill_envelope() {
    let layout = Layout::new();
    let (mut first, metadata) = held_session(&layout, "hold");
    type_until(&mut first, "probe-1\n", "probe-1");
    first.send(b"\x1dd").unwrap();
    assert_eq!(first.wait_exit().unwrap(), 0);

    let mut command = layout.command();
    command.env(
        "CLIMON2_CLIENT_STARTUP",
        r#"{"schema":1,"operation":"kill"}"#,
    );
    command.args(["attach", metadata.session_id.as_str()]);
    let mut second = Terminal::spawn(command, 31, 97).unwrap();
    second.wait_for_text("FIXTURE_READY").unwrap();
    type_until(&mut second, "probe-2\n", "probe-2");
    second.send(b"exit\n").unwrap();
    assert_eq!(second.wait_exit().unwrap(), 0);
    layout.clean();
}

/// A session that answers every hello as kill-capable but never confirms.
fn unconfirming_session(layout: &Layout) -> climon2_core::metadata::SessionMetadata {
    use climon2_core::{
        hello::{Lifecycle, SessionState, advertise_revision1},
        protocol::{HelloReply, PROTOCOL_VERSION, read_frame, write_frame},
        wire::{Advertisement, Annotations, FrameLimit, FrameLimits},
    };
    let home = climon2_platform::runtime::canonical_home(&layout.home()).unwrap();
    let id: climon2_core::SessionId = "12345678-1234-4234-8234-123456789abc".parse().unwrap();
    let socket = climon2_platform::runtime::RuntimeDirectory::prepare(&home)
        .unwrap()
        .socket_path(&id)
        .unwrap();
    let pid = std::process::id();
    let metadata: climon2_core::metadata::SessionMetadata =
        serde_json::from_value(serde_json::json!({
            "format_version":1,"session_id":id.as_str(),"socket_path":socket,
            "daemon_pid":pid,
            "daemon_start_time":climon2_platform::process::start_time(pid).unwrap().unwrap(),
            "command":"bash","args":[],"cwd":home,"depth":1,
            "created_at":"2026-10-28T07:21:02.930Z","climon2_version":env!("CARGO_PKG_VERSION")
        }))
        .unwrap();
    fs::create_dir_all(home.join("sessions")).unwrap();
    fs::write(
        home.join("sessions").join(format!("{id}.pty")),
        metadata.to_json().unwrap(),
    )
    .unwrap();
    let listener = climon2_platform::runtime::bind(std::path::Path::new(&socket)).unwrap();
    let reply = HelloReply {
        session_id: id,
        climon2_version: metadata.climon2_version.clone(),
        protocol: PROTOCOL_VERSION,
    };
    let limit = FrameLimit::new(1_048_576).unwrap();
    let revision1 = Advertisement::new(
        [],
        FrameLimits {
            max_request_frame_bytes: limit,
            max_server_frame_bytes: limit,
        },
    );
    let heard = layout.heard();
    std::thread::spawn(move || {
        for socket in listener.incoming() {
            let mut socket = socket.unwrap();
            let (reply, revision1, heard) = (reply.clone(), revision1.clone(), heard.clone());
            std::thread::spawn(move || {
                if read_frame(&mut socket).is_err() {
                    return;
                }
                let state = SessionState::new(Lifecycle::Detached, 0, false).unwrap();
                let hello = advertise_revision1(&reply, state, &revision1, &Annotations::default())
                    .unwrap();
                let _ = write_frame(&mut socket, &hello);
                // Any byte after the hello is a request: the Kill.
                let mut byte = [0];
                if matches!(std::io::Read::read(&mut socket, &mut byte), Ok(1)) {
                    fs::write(&heard, b"").unwrap();
                }
                // Held open, never answered.
                let mut rest = Vec::new();
                let _ = std::io::Read::read_to_end(&mut socket, &mut rest);
            });
        }
    });
    metadata
}

/// DSC-06 (CLI part): kill of a live session that never confirms fails with 125 when the
/// client's ten-second `kill_ms` runs out on its clock, leaves no helper running and keeps
/// the metadata.
#[test]
fn an_unconfirmed_kill_fails_at_the_deadline_and_reaps_only_its_helper() {
    let layout = Layout::new();
    let metadata = unconfirming_session(&layout);
    let deadline = (CLIENT_CLOCK, "deadline", 10_000);
    assert_unconfirmed_by(metadata.session_id.as_str(), &layout, &metadata, deadline);
}

/// The client `c2 kill` starts runs on the CLI's clock when the CLI names it none of its
/// own: on the CLI's clock, standing still, the client's ten seconds end the kill before
/// the CLI's thirty, and the error names the session's log folder.
#[test]
fn a_kill_client_runs_on_the_clis_clock_unless_it_has_its_own() {
    let layout = Layout::new();
    let metadata = unconfirming_session(&layout);
    let deadline = (CLI_CLOCK, "deadline", 10_000);
    assert_unconfirmed_by(metadata.session_id.as_str(), &layout, &metadata, deadline);
}

/// #470: a client that never gets as far as submitting its Kill is stopped and reaped
/// by the CLI's backstop: its 20-second start-up bound plus the client's 10-second `kill_ms`.
/// That a client up late in those 20 seconds still has its 10 is proven on a test's clock,
/// in `src/kill.rs`.
#[test]
fn a_client_that_never_starts_is_stopped_at_the_backstop() {
    let layout = Layout::private();
    let metadata = unconfirming_session(&layout);
    // Over the installed copy, which keeps its mode.
    let client = layout.installation.version().join("climon2-client");
    fs::write(&client, "#!/bin/sh\nexec /bin/sleep 600\n").unwrap();
    assert_unconfirmed_by("general/", &layout, &metadata, (CLI_CLOCK, "kill", 30_000));
}

/// `c2 kill` of the unconfirming session fails with 125 at `deadline`'s milliseconds,
/// with no helper left running and the metadata kept. The deadline is the product's, set
/// and checked on the clock `deadline`'s variable names, which stands still: 1 ms short of
/// it, the log says the deadline of `deadline`'s name was checked and kept, and the CLI
/// still runs; at it, the CLI ends. Which of the two deadlines ended it shows in the log
/// folder its error names: the client names the session's, the CLI's own backstop
/// `general/`. Any other clock stands still (`give_up::session_limits`), so the other
/// deadline cannot run out first on a slow machine (#1260).
fn assert_unconfirmed_by(
    log_folder: &str,
    layout: &Layout,
    metadata: &climon2_core::metadata::SessionMetadata,
    (variable, what, deadline): (&str, &'static str, u64),
) {
    let clock = layout.cli_clock();
    let mut cli = layout.process();
    cli.env(variable, clock.file());
    let mut killing = kill_spawned(cli, layout, "12345678");
    // Every reading is 0 until the clock is moved: once the deadline has been kept
    // there, and the Kill, if one is sent, has come, it was set at 0.
    layout.kept(&clock, what, 0);
    if what == "deadline" {
        let heard = layout.heard();
        give_up::wait_for("the Kill", || heard.exists().then_some(()));
    }
    layout.kept(&clock, what, deadline - 1);
    assert!(
        killing.try_wait().unwrap().is_none(),
        "ended before its deadline"
    );
    clock.set(deadline);
    let output = killing.wait_with_output().unwrap();
    let (stdout, stderr) = (
        String::from_utf8(output.stdout).unwrap(),
        String::from_utf8(output.stderr).unwrap(),
    );
    assert_eq!((output.status.code().unwrap(), stdout.as_str()), (125, ""));
    assert!(
        stderr.starts_with(&format!(
            "climon2: error: termination of session {} was not confirmed",
            metadata.session_id
        )),
        "{stderr}"
    );
    let logs = format!("(logs: {}/logs/{log_folder}", layout.home().display());
    assert!(stderr.contains(&logs), "not {logs}: {stderr}");
    assert!(layout.live_pids().is_empty(), "helper was not reaped");
    let sessions = layout.home().join("sessions");
    assert_eq!(fs::read_dir(sessions).unwrap().count(), 1);
    fs::remove_file(metadata.socket_path.as_str()).unwrap();
}

/// Section 1.3 config-edit race: the configuration is read once, before the
/// daemon starts. An edit after validation but before the client starts
/// changes neither the client's settings nor the daemon's retention, its
/// notification assembly limits (LIM-01, exec-provided assembly limits) or
/// its largest clipboard copy (ADR 0023): the daemon keeps the values
/// `exec` validated for the session's lifetime.
#[test]
fn a_config_edit_before_the_client_starts_changes_neither_client_nor_daemon() {
    let layout = Layout::new();
    let config = layout.home().join("config.toml");
    fs::create_dir_all(layout.home()).unwrap();
    fs::write(
        &config,
        "scrollback.max_rows = 123\n\
         client.escape_prefix = \"Ctrl+B\"\n\
         [monitor.limits]\n\
         payload = { assembly_records = 2, assembly_bytes = 40, clipboard_kib = 7 }\n\
         deadlines.assembly_ms = 1000\n",
    )
    .unwrap();
    let hold = layout.directory.path().join("release-client");
    let mut command = layout.command();
    command.env("CLIMON2_CLI_HOLD", &hold);
    command.arg("exec");
    command.arg(layout.fixture());
    command.arg("hold");
    let mut terminal = Terminal::spawn(command, 31, 97).unwrap();
    wait_until_held(&hold);
    // A daemon slow to answer is not listed as live, so it is asked again.
    let attachments = give_up::wait_for("the held session to answer", || {
        let live = climon2_cli::list::discover_live(&layout.home()).unwrap();
        Some(live.first()?.state().unwrap().attachments())
    });
    assert_eq!(
        attachments, 0,
        "client started before the hold was released"
    );
    fs::write(&config, "scrollback.max_rows = ").unwrap();
    fs::write(&hold, b"").unwrap();
    terminal.wait_for_text("FIXTURE_READY").unwrap();
    let metadata = only_metadata(&layout);
    let daemon = Command::new("ps")
        .args(["-o", "args=", "-p"])
        .arg(metadata.daemon_pid.to_string())
        .output()
        .unwrap();
    let arguments = String::from_utf8(daemon.stdout).unwrap();
    assert!(
        arguments.contains(
            "--scrollback-max-rows 123 --assembly-records 2 --assembly-bytes 40 --assembly-ms 1000 \
             --clipboard-kib 7 "
        ),
        "{arguments}"
    );
    type_until(&mut terminal, "probe\n", "probe");
    terminal.send(b"\x02d").unwrap();
    assert_eq!(terminal.wait_exit().unwrap(), 0);
    let selector = metadata.session_id.as_str();
    assert_eq!(
        kill_session(&layout, selector),
        (0, String::new(), String::new())
    );
    layout.clean();
}

/// Waits until `exec` holds before its client, as `CLIMON2_CLI_HOLD`'s `hold`
/// tells it to: the session runs and no client has started.
fn wait_until_held(hold: &Path) {
    let held = hold.with_extension("held");
    give_up::wait_for("exec to hold before its client", || {
        held.exists().then_some(())
    });
}

/// The session a test starts another inside.
const OUTER: &str = "0d5c0000-0000-4000-8000-000000000001";

const NESTED_WARNING: &str = "Starting climon2 session nested for the 1st time";

/// `c2 exec [options] <fixture> hold` inside session [`OUTER`], in a terminal.
fn nested_exec(layout: &Layout, options: &[&str]) -> Terminal {
    let mut command = layout.command();
    inside_session(&mut command, OUTER, "1");
    command.arg("exec");
    command.args(options);
    command.arg(layout.fixture());
    command.arg("hold");
    Terminal::spawn(command, 24, 80).unwrap()
}

/// What `exec` left in the home: session metadata and session log folders.
fn session_traces(layout: &Layout) -> Vec<String> {
    let names = |folder: &str| -> Vec<String> {
        fs::read_dir(layout.home().join(folder))
            .map(|entries| {
                entries
                    .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default()
    };
    let mut traces = names("sessions");
    traces.extend(names("logs").into_iter().filter(|name| name != "general"));
    traces
}

/// Ends the fixture `hold` runs once its client takes input.
fn end_hold(terminal: &mut Terminal) {
    type_until(terminal, "probe\n", "probe");
    terminal.send("exit\n").unwrap();
    assert_eq!(terminal.wait_exit().unwrap(), 0);
}

/// #139: a nested ordinary start leaves its warning and prompt on screen and
/// starts nothing, whatever else is typed, until Enter; then the session
/// starts. Ctrl+C instead exits 130 and leaves no session, log or process.
#[test]
fn a_nested_start_keeps_its_warning_on_screen_until_enter_and_ctrl_c_cancels_it() {
    let layout = Layout::new();
    // Cancelled first: the started session's log outlives it.
    let mut terminal = nested_exec(&layout, &[]);
    terminal.wait_for_text(PROMPT).unwrap();
    // The prompt reads its keys in order, so Ctrl+C is answered only once it
    // has read the text before it: had that started anything, it would show.
    terminal.send("typed, not Enter\x03").unwrap();
    assert_eq!(terminal.wait_exit().unwrap(), 130);
    assert!(!terminal.screen().contains("FIXTURE_READY"));
    assert_eq!(session_traces(&layout), Vec::<String>::new());
    layout.clean();

    let mut terminal = nested_exec(&layout, &[]);
    terminal.wait_for_text(PROMPT).unwrap();
    terminal.send("typed, not Enter").unwrap();
    give_up::wait_for("the prompt to read what was typed", || {
        (terminal.unread_input().unwrap() == 0).then_some(())
    });
    let screen = terminal.screen();
    assert!(screen.contains(NESTED_WARNING), "{screen}");
    assert!(screen.contains(PROMPT), "{screen}");
    assert!(!screen.contains("FIXTURE_READY"), "{screen}");
    assert_eq!(session_traces(&layout), Vec::<String>::new());
    terminal.send("\r").unwrap();
    terminal.wait_for_text("FIXTURE_READY").unwrap();
    only_metadata(&layout);
    end_hold(&mut terminal);
    layout.clean();
}

/// #437: a nested session starts at the terminal's size when Enter answers
/// the prompt, not at its size when the prompt showed. The CLI is held
/// before its client (`CLIMON2_CLI_HOLD`), so the command reports the size
/// the daemon gave it before any client resizes it.
#[test]
fn a_resize_while_the_prompt_waits_is_the_size_the_session_starts_at() {
    let layout = Layout::new();
    let directory = layout.directory.path();
    let (report, release) = (directory.join("report"), directory.join("release"));
    let mut command = layout.command();
    inside_session(&mut command, OUTER, "1");
    command.env("CLIMON2_CLI_HOLD", &release);
    command.env("FIXTURE_REPORT_PATH", &report);
    command.env("FIXTURE_REPORT_RELEASE", directory.join("release-report"));
    command.arg("exec");
    command.arg(layout.fixture());
    command.arg("report");
    let mut terminal = Terminal::spawn(command, 24, 80).unwrap();
    terminal.wait_for_text(PROMPT).unwrap();
    terminal.resize(44, 132).unwrap();
    terminal.send("\r").unwrap();
    let report: serde_json::Value = written(&report, |text| serde_json::from_str(text).ok());
    assert_eq!(
        (&report["cols"], &report["rows"]),
        (&132.into(), &44.into())
    );
    fs::write(&release, b"").unwrap();
    terminal.wait_for_text("FIXTURE_READY").unwrap();
    fs::write(directory.join("release-report"), b"").unwrap();
    assert_eq!(terminal.wait_exit().unwrap(), 0);
    layout.clean();
}

/// #139: neither a top-level start nor a deliberate nested one (`--nested`,
/// `-n`) warns or waits.
#[test]
fn neither_a_top_level_nor_a_deliberate_nested_start_warns_or_waits() {
    let layout = Layout::new();
    let (top, _) = held_session(&layout, "hold");
    let mut started = vec![top];
    for option in ["--nested", "-n"] {
        let mut terminal = nested_exec(&layout, &[option]);
        terminal.wait_for_text("FIXTURE_READY").unwrap();
        started.push(terminal);
    }
    for mut terminal in started {
        let received = String::from_utf8_lossy(&terminal.received()).into_owned();
        assert!(!received.contains("nested for the"), "{received}");
        assert!(!received.contains(PROMPT), "{received}");
        end_hold(&mut terminal);
    }
    layout.clean();
}

/// #139: a nested detached start, which reads no terminal and clears no
/// screen, warns on stderr without waiting; `--nested` silences it.
#[test]
fn a_nested_detached_start_warns_without_waiting_unless_deliberate() {
    let layout = Layout::new();
    for (options, expected) in [
        (&["--detached"][..], format!("{NESTED_WARNING}\n")),
        (&["--detached", "--nested"], String::new()),
        (&["-n", "--detached"], String::new()),
        (&["--keep", "--detached"], format!("{NESTED_WARNING}\n")),
    ] {
        let errors = layout.directory.path().join("errors");
        let mut terminal = nested_shell(
            &layout,
            r#"cli=$0 fixture=$1 errors=$2; shift 2; "$cli" exec "$@" "$fixture" exit 0 </dev/null >/dev/null 2>"$errors""#,
            &[
                &[errors.as_os_str()],
                &options.iter().map(OsStr::new).collect::<Vec<_>>()[..],
            ]
            .concat(),
        );
        assert_eq!(terminal.wait_exit().unwrap(), 0, "{options:?}");
        assert_eq!(
            fs::read_to_string(&errors).unwrap(),
            expected,
            "{options:?}"
        );
        layout.clean();
    }
}

/// `/bin/sh -c <script> <cli> <fixture> [extra]` inside session [`OUTER`], in
/// a terminal, in the layout's directory.
fn nested_shell(layout: &Layout, script: &str, extra: &[&OsStr]) -> Terminal {
    let mut command = CommandBuilder::new("/bin/sh");
    layout.configure(&mut command);
    inside_session(&mut command, OUTER, "1");
    command.args(["-c", script]);
    command.arg(layout.cli());
    command.arg(layout.fixture());
    command.args(extra);
    Terminal::spawn(command, 24, 80).unwrap()
}

/// #139: with stderr redirected, the warning and prompt still show on the
/// terminal, and none of them reaches the file.
#[test]
fn the_nested_prompt_shows_on_the_terminal_when_stderr_is_redirected() {
    let layout = Layout::new();
    let errors = layout.directory.path().join("errors");
    let mut terminal = nested_shell(
        &layout,
        r#"exec "$0" exec "$1" hold 2>"$2""#,
        &[errors.as_os_str()],
    );
    terminal.wait_for_text(PROMPT).unwrap();
    assert!(terminal.screen().contains(NESTED_WARNING));
    terminal.send([0x03]).unwrap();
    assert_eq!(terminal.wait_exit().unwrap(), 130);
    assert_eq!(fs::read_to_string(&errors).unwrap(), "");
    layout.clean();
}

/// What the shell in `terminal` writes to `path` while the test runs, once
/// `complete` makes a value of it: the file can exist, empty or with part of
/// its text, before the shell has finished writing it (#437).
fn written<T>(path: &Path, complete: impl Fn(&str) -> Option<T>) -> T {
    give_up::wait_for(&format!("{} to be complete", path.display()), || {
        complete(&fs::read_to_string(path).unwrap_or_default())
    })
}

/// A whole line, as `echo` and `stty -g` write one.
fn line(text: &str) -> Option<String> {
    text.ends_with('\n').then(|| text.to_owned())
}

/// Darwin's `PENDIN` (`<sys/termios.h>`), which its kernel sets when input
/// is pending as the terminal returns to canonical mode, and clears at the
/// next read: kernel state, not configuration (see the client's README).
const DARWIN_PENDIN: u64 = 0x2000_0000;

#[cfg(target_os = "macos")]
const _: () = assert!(libc::PENDIN == DARWIN_PENDIN);

/// `stty -g` settings without Darwin's transient `PENDIN`. Only macOS's
/// `gfmt1:...:lflag=<hex>:...` format names `lflag`; Linux's positional
/// format passes through unchanged (#465).
fn settings(stty: &str) -> String {
    stty.split(':')
        .map(|field| match field.strip_prefix("lflag=") {
            Some(flags) => {
                let flags = u64::from_str_radix(flags, 16).unwrap() & !DARWIN_PENDIN;
                format!("lflag={flags:x}")
            }
            None => field.to_owned(),
        })
        .collect::<Vec<_>>()
        .join(":")
}

/// #465: the settings from macOS job 140557380514 match once `PENDIN` is
/// masked, and any other difference still shows.
#[test]
fn settings_ignore_only_darwins_pendin() {
    let format = |lflag: &str| {
        format!(
            "gfmt1:cflag=4b00:iflag=2b02:lflag={lflag}:oflag=3:discard=f:dsusp=19:eof=4:\
             eol=ff:eol2=ff:erase=7f:intr=3:kill=15:lnext=16:min=1:quit=1c:reprint=12:\
             start=11:status=14:stop=13:susp=1a:time=0:werase=17:ispeed=9600:ospeed=9600\n"
        )
    };
    assert_eq!(settings(&format("200005cb")), settings(&format("5cb")));
    assert_ne!(settings(&format("5c3")), settings(&format("5cb")));
    assert_ne!(settings(&format("600005cb")), settings(&format("5cb")));
    assert_ne!(
        settings(&format("5cb").replace("iflag=2b02", "iflag=2b03")),
        settings(&format("5cb"))
    );
    let linux =
        "500:5:bf:8a3b:3:1c:7f:15:4:0:1:0:11:13:1a:0:12:f:17:16:0:0:0:0:0:0:0:0:0:0:0:0:0:0:0:0\n";
    assert_eq!(settings(linux), linux);
}

/// The process ID on a whole line.
fn pid(text: &str) -> Option<i32> {
    text.strip_suffix('\n')?.parse().ok()
}

/// #139: SIGTERM or SIGHUP sent while the prompt waits ends exec with
/// 128 + signal, the terminal's settings restored exactly, apart from
/// Darwin's transient `PENDIN` (#465). (A background job
/// of a non-interactive shell starts with SIGINT and SIGQUIT ignored, and
/// the prompt keeps them so.)
#[test]
fn a_signal_while_the_prompt_waits_exits_with_its_status_and_restores_the_terminal() {
    let layout = Layout::new();
    let directory = layout.directory.path();
    for signal in [libc::SIGTERM, libc::SIGHUP] {
        let mut terminal = nested_shell(
            &layout,
            r#"stty -g > before; "$0" exec "$1" hold </dev/tty & echo $! > pid; wait $!; echo "STATUS=$?"; stty -g > after; read line"#,
            &[],
        );
        terminal.wait_for_text(PROMPT).unwrap();
        let pid = written(&directory.join("pid"), pid);
        assert_eq!(unsafe { libc::kill(pid, signal) }, 0);
        terminal
            .wait_for_text(&format!("STATUS={}", 128 + signal))
            .unwrap();
        assert_eq!(
            settings(&written(&directory.join("after"), line)),
            settings(&written(&directory.join("before"), line)),
            "signal {signal}"
        );
        assert_eq!(session_traces(&layout), Vec::<String>::new());
        terminal.send("\n").unwrap();
        assert_eq!(terminal.wait_exit().unwrap(), 0);
        for file in ["before", "after", "pid"] {
            fs::remove_file(directory.join(file)).unwrap();
        }
        layout.clean();
    }
}

/// #139: once Enter has answered the prompt, SIGTERM and SIGHUP end exec
/// again, as they did before the prompt, while it is still starting the
/// session (held before its client by `CLIMON2_CLI_HOLD`).
#[test]
fn after_enter_sigterm_and_sighup_end_exec_while_the_session_starts() {
    let layout = Layout::new();
    let directory = layout.directory.path();
    // A background job of a non-interactive shell starts with SIGINT and
    // SIGQUIT ignored, which the prompt leaves ignored.
    for signal in [libc::SIGTERM, libc::SIGHUP] {
        let mut terminal = nested_shell(
            &layout,
            r#"CLIMON2_CLI_HOLD="$PWD/release" "$0" exec "$1" hold </dev/tty & echo $! > pid; wait $!; echo "STATUS=$?"; read line"#,
            &[],
        );
        terminal.wait_for_text(PROMPT).unwrap();
        terminal.send("\r").unwrap();
        wait_until_held(&directory.join("release"));
        let pid = written(&directory.join("pid"), pid);
        assert_eq!(unsafe { libc::kill(pid, signal) }, 0);
        terminal
            .wait_for_text(&format!("STATUS={}", 128 + signal))
            .unwrap();
        terminal.send("\n").unwrap();
        assert_eq!(terminal.wait_exit().unwrap(), 0);
        for file in ["release.held", "pid"] {
            fs::remove_file(directory.join(file)).unwrap();
        }
        // Nothing is left to attach, so the session ends with its attach window.
        fs::write(layout.daemon_clock(), "5000").unwrap();
        layout.clean();
        fs::write(layout.daemon_clock(), "0").unwrap();
    }
}

/// #139: a nested start bound to fail is not offered: from a deleted working
/// directory, exec exits 126 before it warns or asks.
#[test]
fn a_nested_start_from_a_deleted_working_directory_fails_before_the_prompt() {
    let layout = Layout::new();
    let mut terminal = nested_shell(
        &layout,
        r#"mkdir gone && cd gone && rmdir ../gone && exec "$0" exec "$1" hold"#,
        &[],
    );
    assert_eq!(terminal.wait_exit().unwrap(), 126);
    let received = String::from_utf8_lossy(&terminal.received()).into_owned();
    assert!(!received.contains("nested for the"), "{received}");
    assert!(!received.contains(PROMPT), "{received}");
    layout.clean();
}
