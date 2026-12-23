//! #317: `c2 exec --detached` on Windows. A detached daemon, outside every
//! job, runs the command in the bundled ConPTY inside a session job; `list`
//! shows the session until the command exits, whose full status the daemon
//! records. Without either bundled ConPTY file, and in a job the daemon
//! cannot leave, `exec` exits 125 and leaves nothing running.
//!
//! #318: `c2 kill` ends such a session through the session version's client
//! and its client library: the pseudoconsole closes, the full grace passes,
//! the session job ends with `0xC000013A`, and kill exits 0 once the session
//! is cleaned up.
//!
//! #321: without console handles, `exec`, `attach` and the client refuse to
//! run; Ctrl+C during `kill` interrupts its client, whose status kill exits
//! with; and an ordinary `exec` that cannot start its client stops its
//! daemon. The packaged smoke test is in `packaged_windows.rs`.
//!
//! #322: the command resolves through `PATH` and `PATHEXT`, never the
//! working directory; a missing one exits 127 and one that cannot start, or
//! a working directory over 260 characters, 126; and a batch file's argument
//! `cmd.exe` cannot represent exits 2 before anything starts.
//!
//! #323: closing the host and `c2 kill` with attached clients are in
//! `packaged_windows.rs`, and the five-second attach deadline in
//! `attach_deadline_windows.rs`.
//!
//! #393: where it is installed, the Microsoft Store build of PowerShell 7
//! runs as a session's command, in the session job, and `kill` ends it.
//!
//! cargo runs tests in a job that refuses breakaway, and so does the CI
//! runner, so each `exec` runs outside both, through the harness
//! (`climon2_test_term::Outside`, whose relay this binary declares).
#![cfg(windows)]
use climon2_core::{metadata::SessionMetadata, session::PROMPT};
use climon2_platform::process;
use climon2_test_term::{
    ConPty, Finished, JobShape, Key, Modifiers, Outside, Terminal, end_process, give_up,
    local_app_data,
};
use portable_pty::CommandBuilder;
use std::{
    fs,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle},
    panic::{AssertUnwindSafe, catch_unwind},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, SystemTime},
};
use windows_sys::Win32::{
    Foundation::{FILETIME, INVALID_HANDLE_VALUE, WAIT_OBJECT_0},
    System::{
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
            TH32CS_SNAPPROCESS,
        },
        JobObjects::IsProcessInJob,
        Threading::{
            GetExitCodeProcess, GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
            PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, QueryFullProcessImageNameW, TerminateProcess,
            WaitForSingleObject,
        },
    },
};

climon2_test_term::outside_relay!();

/// `0xC000013A`, `STATUS_CONTROL_C_EXIT`, at full width.
const CONTROL_C_EXIT: &str = "0xc000013a";

/// A version folder, `<root>/exe/<this build's version>`, outside the crate folder, holding
/// the CLI, the daemon, the client and its library and, unless left out, the
/// two bundled ConPTY files.
struct Install(tempfile::TempDir);

impl Install {
    fn new(left_out: &[&str]) -> Self {
        let install = Self(tempfile::tempdir().unwrap());
        fs::create_dir_all(install.version()).unwrap();
        let cli = PathBuf::from(env!("CARGO_BIN_EXE_climon2-cli"));
        let daemon = cli.with_file_name("climon2-daemon.exe");
        let client = cli.with_file_name("climon2-client.exe");
        // `cargo test` leaves the cdylib in deps; only `cargo build` copies
        // it beside the binaries.
        let library = cli.with_file_name("deps").join("climon2_client.dll");
        for (built, package) in [
            (&daemon, "climon2-daemon"),
            (&client, "climon2-client"),
            (&library, "climon2-client"),
        ] {
            assert!(
                built.is_file(),
                "missing {}; build {package} first (cargo test -p {package})",
                built.display()
            );
        }
        let conpty = ConPty::pinned().unwrap().folder();
        for from in [
            cli,
            daemon,
            client,
            library,
            conpty.join("conpty.dll"),
            conpty.join("OpenConsole.exe"),
        ] {
            let name = from.file_name().unwrap();
            if !left_out.iter().any(|left| name == *left) {
                place(&from, &install.version().join(name));
            }
        }
        install
    }

    fn version(&self) -> PathBuf {
        self.0.path().join("exe").join(env!("CARGO_PKG_VERSION"))
    }

    fn cli(&self) -> PathBuf {
        self.version().join("climon2-cli.exe")
    }

    /// Whether no process runs this folder's daemon: Windows refuses to
    /// delete a running executable.
    fn daemon_stopped(&self) -> bool {
        fs::remove_file(self.version().join("climon2-daemon.exe")).is_ok()
    }
}

/// A climon2 home and working directory outside the crate folder, and a
/// runtime root short enough for a socket path. Dropping it ends every daemon
/// its sessions name, so a failed test leaves nothing running.
struct Home(tempfile::TempDir, climon2_test_term::LocalAppData);

impl Home {
    fn new() -> Self {
        let home = Self(tempfile::tempdir().unwrap(), local_app_data());
        fs::create_dir_all(home.work()).unwrap();
        home
    }

    fn home(&self) -> PathBuf {
        self.0.path().join("home")
    }

    fn work(&self) -> PathBuf {
        self.0.path().join("work")
    }

    fn local(&self) -> &Path {
        self.1.path()
    }

    fn outside(&self, install: &Install) -> Outside {
        Outside::new(install.cli())
            .outside_any_session()
            .env("CLIMON2_HOME", self.home())
            .env("LOCALAPPDATA", self.local())
            .cwd(self.work())
    }

    /// `c2 exec --detached -- <command>` outside the test's job.
    fn exec(&self, install: &Install, command: &[&str]) -> Finished {
        self.exec_in(install, command, &[])
    }

    fn exec_in(&self, install: &Install, command: &[&str], jobs: &[JobShape]) -> Finished {
        let mut outside = self
            .outside(install)
            .args(["exec", "--detached", "--"])
            .args(command);
        for job in jobs {
            outside = outside.job(*job);
        }
        outside.run().unwrap()
    }

    fn list(&self, install: &Install) -> String {
        self.listed(install, &[])
    }

    /// What `list` with `options` writes.
    fn listed(&self, install: &Install, options: &[&str]) -> String {
        let output =
            climon2_test_term::process_outside_any_session(&mut Command::new(install.cli()))
                .arg("list")
                .args(options)
                .env("CLIMON2_HOME", self.home())
                .env("LOCALAPPDATA", self.local())
                .output()
                .unwrap();
        assert!(output.status.success(), "{output:?}");
        String::from_utf8(output.stdout).unwrap()
    }

    /// Waits until `list --json` shows session `id` terminating: its
    /// daemon has taken a Kill and waits out the hang-up's grace.
    fn wait_until_terminating(&self, install: &Install, id: &str) {
        let lifecycle = || {
            let listed = self.listed(install, &["--json"]);
            let sessions: Vec<serde_json::Value> = serde_json::from_str(&listed).unwrap();
            let session = sessions.iter().find(|session| session["session_id"] == id);
            session.map(|session| session["state"]["lifecycle"].clone())
        };
        explained(
            "the session terminating",
            || (lifecycle()? == "terminating").then_some(()),
            || self.listed(install, &["--json"]),
        );
    }

    fn sessions(&self) -> Vec<SessionMetadata> {
        let Ok(entries) = fs::read_dir(self.home().join("sessions")) else {
            return Vec::new();
        };
        entries
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.extension().is_some_and(|extension| extension == "pty"))
            .filter_map(|path| SessionMetadata::from_json(&path, &fs::read(&path).ok()?).ok())
            .collect()
    }

    fn daemon_log(&self, id: &str) -> String {
        fs::read_to_string(self.home().join("logs").join(id).join("daemon.log")).unwrap()
    }

    /// How many library instances the clients of session `id` have
    /// created so far, as their logs say.
    fn client_instances(&self, id: &str) -> usize {
        self.session_logs(id).matches(CLIENT_INSTANCE).count()
    }

    /// Waits until the clients of session `id` have created `count`
    /// library instances, as their logs say.
    fn wait_for_client_instances(&self, id: &str, count: usize) {
        self.wait_for_session_log(id, CLIENT_INSTANCE, count);
    }

    /// Waits until session `id` has admitted its client, as the client's
    /// log says (at the debug level, which a test build logs by default).
    /// Its command's exit then reaches that client, and no longer refuses
    /// it as a session already ending (#437).
    fn wait_for_client_attached(&self, id: &str) {
        self.wait_for_session_log(id, CLIENT_ATTACHED, 1);
    }

    /// Waits until session `id`'s client is its ready controller, as the
    /// client's log says. Keys typed before, while it restores the screen,
    /// are dropped, the escape prefix and `d` among them (#1854).
    fn wait_for_client_ready(&self, id: &str) {
        self.wait_for_session_log(id, CLIENT_READY, 1);
    }

    /// Waits until the logs of session `id` hold `text` at least `count`
    /// times.
    fn wait_for_session_log(&self, id: &str, text: &str, count: usize) {
        explained(
            text,
            || (self.session_logs(id).matches(text).count() >= count).then_some(()),
            || self.session_logs(id),
        );
    }

    /// Every log of session `id`, for a failure message.
    fn session_logs(&self, id: &str) -> String {
        let Ok(entries) = fs::read_dir(self.home().join("logs").join(id)) else {
            return String::new();
        };
        entries
            .map(|entry| entry.unwrap().path())
            .map(|path| {
                format!(
                    "{}:\n{}",
                    path.display(),
                    fs::read_to_string(&path).unwrap()
                )
            })
            .collect()
    }

    /// Waits until `list` no longer shows a session.
    fn wait_until_ended(&self, install: &Install) {
        explained(
            "no session to run",
            || {
                self.list(install)
                    .contains("No climon2 sessions running.")
                    .then_some(())
            },
            || self.list(install),
        );
    }

    /// `c2 kill <selector>`, which starts no daemon, so it runs in the
    /// test's own job.
    fn kill(&self, install: &Install, selector: &str) -> std::process::Output {
        self.kill_started(install, selector).1
    }

    /// [`Home::kill`], and when Windows created its process.
    fn kill_started(
        &self,
        install: &Install,
        selector: &str,
    ) -> (SystemTime, std::process::Output) {
        let killing =
            climon2_test_term::process_outside_any_session(&mut Command::new(install.cli()))
                .args(["kill", selector])
                .env("CLIMON2_HOME", self.home())
                .env("LOCALAPPDATA", self.local())
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();
        let [created, _] = process_times(killing.as_raw_handle());
        (created, killing.wait_with_output().unwrap())
    }

    /// The process whose PID the session's command wrote to `name` in the
    /// working directory, once it has.
    fn written_process(&self, name: &str) -> Held {
        let path = self.work().join(name);
        let pid = give_up::wait_for(&format!("a PID in {}", path.display()), || {
            fs::read_to_string(&path).ok()?.trim().parse().ok()
        });
        Held::open(pid)
    }
}

/// A handle on a process a session started, which outlives the process so
/// its exit code and exit time can be read. Dropping it ends the process if
/// it still runs, so a failed test leaves nothing running.
struct Held(OwnedHandle);

impl Held {
    fn open(pid: u32) -> Self {
        let access = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE | PROCESS_TERMINATE;
        Self(open(pid, access).expect("open the session's process"))
    }

    /// The exit code, once the process ends, waited for as give-up code
    /// waits.
    fn ended_code(&self) -> Option<u32> {
        give_up::poll_for(|| self.exit_code())
    }

    /// The exit code, if the process has ended, looked at without waiting.
    fn exit_code(&self) -> Option<u32> {
        // The handle is open with SYNCHRONIZE.
        if unsafe { WaitForSingleObject(self.0.as_raw_handle(), 0) } != WAIT_OBJECT_0 {
            return None;
        }
        let mut code = 0;
        // The handle is open with query access; the call writes one DWORD.
        assert_ne!(
            unsafe { GetExitCodeProcess(self.0.as_raw_handle(), &mut code) },
            0
        );
        Some(code)
    }

    /// When the process ended, as Windows recorded it; it must have.
    fn exit_time(&self) -> SystemTime {
        process_times(self.0.as_raw_handle())[1]
    }
}

/// When the process `handle`, open with query access, was created and, if
/// it has, ended, as Windows records them: no clock of the test's.
fn process_times(handle: RawHandle) -> [SystemTime; 2] {
    let mut times = [FILETIME::default(); 4];
    let [creation, exit, kernel, user] = &mut times;
    // The handle is open with query access; the call writes four FILETIMEs.
    assert_ne!(
        unsafe { GetProcessTimes(handle, creation, exit, kernel, user) },
        0
    );
    // FILETIME counts 100 ns intervals since 1601.
    let at = |time: &FILETIME| {
        let intervals = (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime);
        SystemTime::UNIX_EPOCH
            + Duration::from_nanos(intervals.saturating_sub(116_444_736_000_000_000) * 100)
    };
    [at(creation), at(exit)]
}

impl Drop for Held {
    fn drop(&mut self) {
        // The handle is open with PROCESS_TERMINATE; ending an ended process
        // only fails.
        unsafe { TerminateProcess(self.0.as_raw_handle(), 1) };
    }
}

/// Ends every process still running from the install's folder, such as a
/// daemon whose session's metadata a failed test never saw written, and the
/// CLI still waiting on it.
impl Drop for Install {
    fn drop(&mut self) {
        for pid in processes_under(self.0.path()) {
            end_process(pid);
        }
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        for session in self.sessions() {
            if process::is_same_daemon(&session).unwrap_or(false) {
                end_process(session.daemon_pid);
            }
        }
    }
}

fn open(pid: u32, access: u32) -> Option<OwnedHandle> {
    // Opening by PID has no preconditions.
    let raw = unsafe { OpenProcess(access, 0, pid) };
    // A new handle nothing else owns.
    (!raw.is_null()).then(|| unsafe { OwnedHandle::from_raw_handle(raw) })
}

/// The running processes whose executable is in `folder`.
fn processes_under(folder: &Path) -> Vec<u32> {
    // Canonical, so a short (8.3) temporary folder matches the long image path.
    let folder = fs::canonicalize(folder).unwrap_or_else(|_| folder.to_owned());
    let folder = comparable(&format!("{}\\", folder.display()));
    // Taking a snapshot has no preconditions.
    let raw = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if raw == INVALID_HANDLE_VALUE {
        return Vec::new();
    }
    // A new handle nothing else owns.
    let snapshot = unsafe { OwnedHandle::from_raw_handle(raw) };
    let mut entry = PROCESSENTRY32W {
        dwSize: u32::try_from(std::mem::size_of::<PROCESSENTRY32W>()).unwrap(),
        ..PROCESSENTRY32W::default()
    };
    let mut pids = Vec::new();
    // The snapshot is open and `entry` names its own size.
    let mut more = unsafe { Process32FirstW(snapshot.as_raw_handle(), &mut entry) } != 0;
    while more {
        if image(entry.th32ProcessID).is_some_and(|path| path.starts_with(&folder)) {
            pids.push(entry.th32ProcessID);
        }
        // As for the first entry.
        more = unsafe { Process32NextW(snapshot.as_raw_handle(), &mut entry) } != 0;
    }
    pids
}

/// The path of process `pid`'s executable, if it can be read.
fn image(pid: u32) -> Option<String> {
    let process = open(pid, PROCESS_QUERY_LIMITED_INFORMATION)?;
    let mut buffer = vec![0u16; 32_768];
    let mut length = u32::try_from(buffer.len()).unwrap();
    // The handle is open with query access; `length` is the buffer's size.
    let read = unsafe {
        QueryFullProcessImageNameW(process.as_raw_handle(), 0, buffer.as_mut_ptr(), &mut length)
    };
    (read != 0).then(|| comparable(&String::from_utf16_lossy(&buffer[..length as usize])))
}

/// A path as compared above: without the `\\?\` prefix, in lower case.
fn comparable(path: &str) -> String {
    path.trim_start_matches(r"\\?\").to_lowercase()
}

fn in_any_job(pid: u32) -> bool {
    let process = open(pid, PROCESS_QUERY_LIMITED_INFORMATION).expect("open the daemon");
    let mut in_job = 1;
    // The handle is open; the call writes one BOOL.
    assert_ne!(
        unsafe { IsProcessInJob(process.as_raw_handle(), std::ptr::null_mut(), &mut in_job) },
        0
    );
    in_job != 0
}

/// A command that runs until `release` exists in its working directory, then
/// exits with `0xC000013A`.
const HELD: &[&str] = &[
    "powershell",
    "-NoLogo",
    "-NoProfile",
    "-Command",
    "while (-not (Test-Path release)) { Start-Sleep -Milliseconds 50 }; exit -1073741510",
];

/// [`HELD`], which first writes its console's size to `seen.txt` as
/// `<lines>x<columns>`. PowerShell reads the size as numbers, which
/// `mode con`'s translated labels would hide on a system that is not in
/// English (#459).
const SIZED_HELD: &[&str] = &[
    "powershell",
    "-NoLogo",
    "-NoProfile",
    "-Command",
    "$size = $Host.UI.RawUI.WindowSize; \
     ('{0}x{1}' -f $size.Height, $size.Width) | Out-File -Encoding ascii seen.txt; \
     while (-not (Test-Path release)) { Start-Sleep -Milliseconds 50 }; exit -1073741510",
];

/// Puts a built file into a test install as a hard link, so Windows Defender
/// scans it once, not on each install's first launch, which under the coverage
/// build pushed daemon start-up past its five-second deadline. A copy where a
/// link cannot be made, such as across volumes.
fn place(from: &Path, to: &Path) {
    if fs::hard_link(from, to).is_err() {
        fs::copy(from, to).unwrap();
    }
}

fn session_id(finished: &Finished) -> String {
    assert_eq!(finished.status, 0, "{finished:?}");
    let id = finished.stdout.trim_end().to_owned();
    assert_eq!(finished.stdout, format!("{id}\n"), "{finished:?}");
    id
}

#[test]
fn a_kept_session_runs_detached_until_its_command_exits_with_its_full_status() {
    let (install, home) = (Install::new(&[]), Home::new());
    let id = session_id(&home.exec(&install, HELD));
    let listed = home.list(&install);
    assert!(
        listed.contains(&id) && listed.contains("detached"),
        "{listed}"
    );
    let [session] = home.sessions().try_into().unwrap();
    assert!(!in_any_job(session.daemon_pid));
    fs::write(home.work().join("release"), b"").unwrap();
    home.wait_until_ended(&install);
    let log = home.daemon_log(&id);
    assert!(
        log.contains(&format!("command exited status=\"{CONTROL_C_EXIT}\"")),
        "{log}"
    );
    assert!(home.sessions().is_empty());
}

/// #134: a session keeps the folder it started in when `runtime.directory`
/// changes, and two homes that name one folder list and clean up only their
/// own sessions there, a killed daemon's socket included.
#[test]
fn homes_that_choose_one_folder_reach_and_clean_up_only_their_own_sessions() {
    let install = Install::new(&[]);
    let (first, second) = (Home::new(), Home::new());
    let place = local_app_data();
    let shared = place.path().join("run");
    let before = session_id(&first.exec(&install, HELD));
    for home in [&first, &second] {
        fs::create_dir_all(home.home()).unwrap();
        let config = format!("runtime.directory = '{}'\n", shared.display());
        fs::write(home.home().join("config.toml"), config).unwrap();
    }
    let stale = session_id(&first.exec(&install, HELD));
    let theirs = session_id(&second.exec(&install, HELD));
    let socket = |id: &str| shared.join(format!("{id}.sock"));
    let there = |id: &str| socket(id).symlink_metadata().is_ok();
    assert!(!there(&before) && there(&stale) && there(&theirs));
    let listed = first.list(&install);
    assert!(listed.contains(&before) && listed.contains(&stale));
    assert!(!listed.contains(&theirs), "{listed}");

    let sessions = first.sessions().into_iter();
    let mut killed = sessions.filter(|session| session.session_id.as_str() == stale);
    let pid = killed.next().unwrap().daemon_pid;
    let daemon = Held::open(pid);
    end_process(pid);
    assert!(daemon.ended_code().is_some());
    let listed = second.list(&install);
    assert!(listed.contains(&theirs) && !listed.contains(&stale));
    assert!(there(&stale), "another home's stale socket is left alone");
    let listed = first.list(&install);
    assert!(listed.contains(&before) && !listed.contains(&stale));
    assert!(!there(&stale), "its own home cleans it up");
    assert!(there(&theirs));

    for home in [&first, &second] {
        fs::write(home.work().join("release"), b"").unwrap();
        home.wait_until_ended(&install);
    }
    assert!(!there(&theirs));
}

/// #134: `exec` refuses a chosen folder made by hand, which others may
/// reach, with 125 and starts nothing.
#[test]
fn exec_exits_125_when_the_chosen_folder_is_not_private() {
    let (install, home) = (Install::new(&[]), Home::new());
    let place = local_app_data();
    let shared = place.path().join("run");
    fs::create_dir(&shared).unwrap();
    fs::create_dir_all(home.home()).unwrap();
    let config = format!("runtime.directory = '{}'\n", shared.display());
    fs::write(home.home().join("config.toml"), config).unwrap();
    let finished = home.exec(&install, HELD);
    assert_eq!(finished.status, 125, "{finished:?}");
    assert!(finished.stdout.is_empty(), "{finished:?}");
    let named = format!("cannot use runtime.directory {}: unsafe", shared.display());
    assert!(finished.stderr.contains(&named), "{finished:?}");
    assert!(home.sessions().is_empty());
    assert_eq!(fs::read_dir(&shared).unwrap().count(), 0);
}

/// The tests' own clean-up: an install, once dropped, leaves nothing it
/// started running, even a daemon its home no longer knows about.
#[test]
fn dropping_an_install_ends_every_process_still_running_from_it() {
    let (install, home) = (Install::new(&[]), Home::new());
    session_id(&home.exec(&install, HELD));
    let [session] = home.sessions().try_into().unwrap();
    let daemon = Held::open(session.daemon_pid);
    drop(install);
    assert!(daemon.ended_code().is_some());
}

/// #600: a session starts with the name, colour and note `exec` is given,
/// which `list` shows and its command's environment does not hold. A value the
/// daemon would refuse is a usage error, and starts nothing.
#[test]
fn a_session_starts_with_the_annotations_exec_is_given() {
    let (install, home) = (Install::new(&[]), Home::new());
    let started = |name: &str, command: &[&str]| {
        home.outside(&install)
            .args([
                "exec",
                "--detached",
                "--color",
                "cyan",
                "--note",
                "Ask Sam.",
            ])
            .args(["--name", name, "--"])
            .args(command)
            .run()
            .unwrap()
    };
    let refused = started("a\tb", HELD);
    assert_eq!(refused.status, 2, "{refused:?}");
    let message = "climon2: error: name is not 1 to 64 characters without control characters";
    assert!(refused.stderr.starts_with(message), "{refused:?}");
    assert!(home.sessions().is_empty());

    session_id(&started("api server", HELD));
    let listed = home.list(&install);
    assert!(listed.contains("  api server  "), "{listed}");
    fs::write(home.work().join("release"), b"").unwrap();
    home.wait_until_ended(&install);

    let command = "echo [%CLIMON2_SESSION_ANNOTATIONS%]> seen.txt";
    session_id(&started("api", &["cmd", "/d", "/c", command]));
    home.wait_until_ended(&install);
    let seen = fs::read_to_string(home.work().join("seen.txt")).unwrap();
    assert!(seen.contains("[%CLIMON2_SESSION_ANNOTATIONS%]"), "{seen}");
}

#[test]
fn the_command_sees_the_terminal_identity_and_its_session_at_the_fallback_size() {
    let (install, home) = (Install::new(&[]), Home::new());
    let command = [
        "cmd",
        "/d",
        "/c",
        "(echo [%TERM%][%COLORTERM%][%CLIMON2_SESSION_ID%]& mode con)> seen.txt",
    ];
    let finished = home
        .outside(&install)
        .env("TERM", "dumb")
        .env("COLORTERM", "none")
        .args(["exec", "--detached", "--"])
        .args(command)
        .run()
        .unwrap();
    let id = session_id(&finished);
    home.wait_until_ended(&install);
    let seen = fs::read_to_string(home.work().join("seen.txt")).unwrap();
    assert!(
        seen.contains(&format!("[xterm-256color][truecolor][{id}]")),
        "{seen}"
    );
    let numbers: Vec<String> = seen
        .lines()
        .filter(|line| line.contains("Lines:") || line.contains("Columns:"))
        .map(|line| line.split_whitespace().last().unwrap().to_owned())
        .collect();
    assert_eq!(numbers, ["24", "80"], "{seen}");
}

/// `WIN-06`: with `conpty.dll` or `OpenConsole.exe` missing from the version
/// folder, `exec` exits 125 and starts no session.
#[test]
fn exec_exits_125_when_a_bundled_conpty_file_is_missing() {
    for missing in ["conpty.dll", "OpenConsole.exe"] {
        let (install, home) = (Install::new(&[missing]), Home::new());
        let finished = home.exec(&install, HELD);
        assert_eq!(finished.status, 125, "{missing}: {finished:?}");
        assert!(finished.stdout.is_empty(), "{missing}: {finished:?}");
        assert!(
            finished.stderr.contains("bundled ConPTY"),
            "{missing}: {finished:?}"
        );
        assert!(home.sessions().is_empty(), "{missing}");
        assert!(install.daemon_stopped(), "{missing}");
    }
}

/// #322: `exec --detached -- <command>` with `PATH` naming only `folders`
/// under the scratch folder and `PATHEXT` set.
fn exec_on_path(
    install: &Install,
    home: &Home,
    folders: &[&str],
    pathext: &str,
    command: &[&str],
) -> Finished {
    let path = std::env::join_paths(folders.iter().map(|folder| home.0.path().join(folder)));
    home.outside(install)
        .env("PATH", path.unwrap())
        .env("PATHEXT", pathext)
        .args(["exec", "--detached", "--"])
        .args(command)
        .run()
        .unwrap()
}

/// A folder `name` under the scratch folder holding `files`, each a batch
/// file that writes its own name to `ran.txt` in its working directory.
fn scripts(home: &Home, name: &str, files: &[&str]) {
    let folder = home.0.path().join(name);
    fs::create_dir_all(&folder).unwrap();
    for file in files {
        fs::write(
            folder.join(file),
            format!("@echo {name}\\{file}> ran.txt\r\n"),
        )
        .unwrap();
    }
}

/// #322: `PATH` folders in order and, in each, `PATHEXT` in order.
#[test]
fn a_command_resolves_through_path_and_pathext_in_order() {
    let (install, home) = (Install::new(&[]), Home::new());
    scripts(&home, "first", &["tool.bat", "tool.cmd"]);
    scripts(&home, "second", &["tool.com", "tool.cmd"]);
    let finished = exec_on_path(
        &install,
        &home,
        &["first", "second"],
        ".COM;.CMD;.BAT",
        &["tool"],
    );
    session_id(&finished);
    home.wait_until_ended(&install);
    let ran = fs::read_to_string(home.work().join("ran.txt")).unwrap();
    assert_eq!(ran.trim_end(), r"first\tool.cmd");
}

/// #322: as on Unix, with the current directory never searched.
#[test]
fn a_missing_command_is_status_127_even_in_the_working_directory() {
    let (install, home) = (Install::new(&[]), Home::new());
    scripts(&home, "work", &["here.cmd"]);
    for command in ["climon2-no-such-program", "here"] {
        let finished = exec_on_path(&install, &home, &["empty"], ".CMD", &[command]);
        assert_eq!(finished.status, 127, "{command}: {finished:?}");
        assert!(
            finished.stderr.contains("command not found"),
            "{command}: {finished:?}"
        );
        assert!(home.sessions().is_empty(), "{command}");
    }
    assert!(!home.work().join("ran.txt").exists());
}

#[test]
fn a_command_that_cannot_start_is_status_126() {
    let (install, home) = (Install::new(&[]), Home::new());
    fs::create_dir(home.0.path().join("bin")).unwrap();
    fs::write(home.0.path().join(r"bin\broken.exe"), b"not a program").unwrap();
    let finished = exec_on_path(&install, &home, &["bin"], ".EXE", &["broken"]);
    assert_eq!(finished.status, 126, "{finished:?}");
    assert!(
        finished.stderr.contains("command cannot be executed"),
        "{finished:?}"
    );
    assert!(home.sessions().is_empty());
}

/// #322: `cmd.exe` cannot pass a line break to a batch file unchanged, so
/// exec refuses it as a usage error before it creates or starts anything.
/// A program takes the same argument.
#[test]
fn a_batch_argument_cmd_cannot_represent_exits_2_before_anything_starts() {
    let (install, home) = (Install::new(&[]), Home::new());
    scripts(&home, "bin", &["tool.cmd"]);
    let finished = exec_on_path(&install, &home, &["bin"], ".CMD", &["tool", "two\nlines"]);
    assert_eq!(finished.status, 2, "{finished:?}");
    assert_eq!(
        finished.stderr,
        "climon2: error: cmd.exe cannot pass these arguments to a batch file unchanged\n"
    );
    assert!(!home.home().exists(), "the home was created");
    let program = home.exec(&install, &["cmd", "/d", "/c", "rem", "two\nlines"]);
    session_id(&program);
    home.wait_until_ended(&install);
}

/// #322, `WIN-11`: `CreateProcessW` refuses a working directory over 260
/// characters, which exec reports as Unix reports an unusable one. Windows
/// cannot start the CLI there either, so the CLI's test hook gives it the
/// working directory it would have.
#[test]
fn exec_from_a_working_directory_over_260_characters_exits_126() {
    let (install, home) = (Install::new(&[]), Home::new());
    let mut long = home.work();
    while long.as_os_str().len() <= 260 {
        long.push("a-folder-name-of-forty-characters-------");
    }
    let mut verbatim = std::ffi::OsString::from(r"\\?\");
    verbatim.push(&long);
    fs::create_dir_all(&verbatim).unwrap();
    let finished = home
        .outside(&install)
        .env("CLIMON2_CLI_CWD", &long)
        .args(["exec", "--detached", "--"])
        .args(HELD)
        .run()
        .unwrap();
    assert_eq!(finished.status, 126, "{finished:?}");
    assert!(
        finished.stderr.contains("command cannot be executed"),
        "{finished:?}"
    );
    assert!(home.sessions().is_empty());
    assert!(install.daemon_stopped());
}

#[test]
fn a_cli_in_a_job_that_allows_breakaway_starts_its_daemon_outside_every_job() {
    let (install, home) = (Install::new(&[]), Home::new());
    let id = session_id(&home.exec_in(&install, HELD, &[JobShape::AllowsBreakaway]));
    let [session] = home.sessions().try_into().unwrap();
    assert_eq!(session.session_id.as_str(), id);
    assert!(!in_any_job(session.daemon_pid));
    fs::write(home.work().join("release"), b"").unwrap();
    home.wait_until_ended(&install);
}

#[test]
fn a_daemon_that_cannot_leave_the_clis_job_is_ended_and_exec_exits_125() {
    let shapes: [&[JobShape]; 2] = [
        // Breakaway is refused outright.
        &[JobShape::RefusesBreakaway],
        // Breakaway leaves only the inner job; the outer one still holds it.
        &[JobShape::RefusesBreakaway, JobShape::AllowsBreakaway],
    ];
    for jobs in shapes {
        let (install, home) = (Install::new(&[]), Home::new());
        let finished = home.exec_in(&install, HELD, jobs);
        assert_eq!(finished.status, 125, "{jobs:?}: {finished:?}");
        assert!(
            finished.stderr.contains("cannot leave the job"),
            "{jobs:?}: {finished:?}"
        );
        assert!(home.sessions().is_empty(), "{jobs:?}");
        assert!(install.daemon_stopped(), "{jobs:?}");
    }
}

/// A command whose child, `ping`, runs with a hidden console of its own, so
/// closing the session's pseudoconsole leaves it running in the session job;
/// the command writes the child's PID to `child` and waits.
const WITH_CHILD: &[&str] = &[
    "powershell",
    "-NoLogo",
    "-NoProfile",
    "-Command",
    "$start = New-Object System.Diagnostics.ProcessStartInfo 'ping.exe', '-n 300 127.0.0.1'; \
     $start.UseShellExecute = $false; $start.CreateNoWindow = $true; \
     $child = [System.Diagnostics.Process]::Start($start); \
     Set-Content child $child.Id; while ($true) { Start-Sleep 1 }",
];

#[test]
fn kill_hangs_up_waits_the_full_grace_ends_the_job_and_exits_0_once_cleaned_up() {
    let (install, home) = (Install::new(&[]), Home::new());
    let id = session_id(&home.exec(&install, WITH_CHILD));
    let child = home.written_process("child");
    let [session] = home.sessions().try_into().unwrap();

    let (started, killed) = home.kill_started(&install, &id[..8]);

    assert_eq!(
        killed.status.code(),
        Some(0),
        "{killed:?}\n{}",
        home.session_logs(&id)
    );
    assert!(
        killed.stdout.is_empty() && killed.stderr.is_empty(),
        "{killed:?}"
    );
    assert!(home.sessions().is_empty(), "kill confirmed before cleanup");
    assert!(!Path::new(session.socket_path.as_str()).exists());
    // The pseudoconsole's close spares the child; the job's end does not.
    assert_eq!(child.exit_code(), Some(0xC000_013A));
    let grace = child.exit_time().duration_since(started).unwrap();
    assert!(
        grace >= Duration::from_secs(5),
        "the job ended after {grace:?}"
    );
    assert!(home.list(&install).contains("No climon2 sessions running."));
}

/// The Microsoft Store build of PowerShell 7's app execution alias, named by
/// its package family so that no other `pwsh` matches; `None` where the
/// Store build is not installed, such as CI's `windows-2025`.
fn store_pwsh() -> Option<PathBuf> {
    let alias = Path::new(&std::env::var_os("LOCALAPPDATA")?)
        .join(r"Microsoft\WindowsApps\Microsoft.PowerShell_8wekyb3d8bbwe\pwsh.exe");
    // An alias is a reparse point that only the activation path follows.
    fs::symlink_metadata(&alias).is_ok().then_some(alias)
}

/// #393: Windows refuses to start a Store app with the session job in its
/// attribute list, so the command starts suspended and joins the job before
/// it runs. The daemon is in no job, so the only job the command can be in
/// is the session's, which `kill` ends.
#[test]
fn the_store_build_of_pwsh_runs_in_the_session_job_and_ends_with_kill() {
    let Some(pwsh) = store_pwsh() else {
        eprintln!("SKIP: the Microsoft Store build of PowerShell 7 is not installed");
        return;
    };
    let (install, home) = (Install::new(&[]), Home::new());
    let command = [
        pwsh.to_str().unwrap(),
        "-NoLogo",
        "-NoProfile",
        "-Command",
        "Set-Content leader $PID; while ($true) { Start-Sleep 1 }",
    ];
    let id = session_id(&home.exec(&install, &command));
    let leader = home.written_process("leader");
    let pid = fs::read_to_string(home.work().join("leader")).unwrap();
    let [session] = home.sessions().try_into().unwrap();
    assert!(!in_any_job(session.daemon_pid));
    assert!(in_any_job(pid.trim().parse().unwrap()));
    let killed = home.kill(&install, &id[..8]);
    assert_eq!(killed.status.code(), Some(0), "{killed:?}");
    assert!(leader.exit_code().is_some());
}

/// #321: `exec`, `attach` and the session's own client refuse to run without
/// console handles, before starting anything or connecting.
#[test]
fn exec_attach_and_the_client_need_a_console() {
    let (install, home) = (Install::new(&[]), Home::new());
    let id = session_id(&home.exec(&install, HELD));
    let run = |program: &Path, arguments: &[&str]| {
        Command::new(program)
            .args(arguments)
            .env("CLIMON2_HOME", home.home())
            .env("LOCALAPPDATA", home.local())
            .env_remove("CLIMON2_CLIENT_STARTUP")
            .output()
            .unwrap()
    };
    let metadata = home.home().join("sessions").join(format!("{id}.pty"));
    let refusals = [
        (
            run(&install.cli(), &["exec", "cmd"]),
            "climon2: error: c2 exec needs a terminal",
        ),
        (
            run(&install.cli(), &["attach", &id[..8]]),
            "climon2: error: c2 attach needs a terminal",
        ),
        (
            run(
                &install.version().join("climon2-client.exe"),
                &["attach", "--metadata", metadata.to_str().unwrap()],
            ),
            "climon2: error: c2 exec needs a terminal",
        ),
    ];
    for (output, refusal) in refusals {
        assert_eq!(output.status.code(), Some(125), "{output:?}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.starts_with(refusal), "{stderr}");
    }
    let [session] = home.sessions().try_into().unwrap();
    assert_eq!(
        session.session_id.as_str(),
        id,
        "a refusal started a session"
    );
    fs::write(home.work().join("release"), b"").unwrap();
    home.wait_until_ended(&install);
}

/// The CLI in a pseudoconsole of its own, with this home, in its working
/// directory.
fn hosted_cli(install: &Install, home: &Home, arguments: &[&str]) -> Terminal {
    let mut command = CommandBuilder::new(install.cli());
    climon2_test_term::outside_any_session(&mut command);
    command.args(arguments);
    command.env("CLIMON2_HOME", home.home());
    command.env("LOCALAPPDATA", home.local());
    command.cwd(home.work());
    Terminal::spawn(command, 24, 100).unwrap()
}

/// #321: `kill` waits for its client as the other hand-offs do: Ctrl+C
/// interrupts the client, which exits 130 as SIGINT does on Unix, and the CLI
/// survives it to exit with the client's status.
#[test]
fn ctrl_c_during_kill_interrupts_the_client_and_kill_exits_with_its_status() {
    let (install, home) = (Install::new(&[]), Home::new());
    let id = session_id(&home.exec(&install, HELD));
    // The session killed has never had a client (#459).
    warm_the_client(&install);
    let before = home.client_instances(&id);
    let mut killing = hosted_cli(&install, &home, &["kill", &id[..8]]);
    // The client submits the Kill as soon as its library instance exists,
    // and the session terminates: the kill then waits out the hang-up's
    // five-second grace (#450). One instance more than before is kill's,
    // whatever else has logged one.
    home.wait_for_client_instances(&id, before + 1);
    home.wait_until_terminating(&install, &id);
    killing.press(Key::Char('c'), Modifiers::CTRL).unwrap();
    assert_eq!(killing.wait_exit().unwrap(), 130, "{}", killing.screen());
    home.wait_until_ended(&install);
}

/// #321: an ordinary `exec` whose session's client cannot be started stops
/// the daemon it started, and with it the session's command.
#[test]
fn an_ordinary_exec_that_cannot_start_its_client_stops_its_daemon() {
    if climon2_test_term::rerun_outside() {
        return;
    }
    let (install, home) = (Install::new(&["climon2-client.exe"]), Home::new());
    let arguments: Vec<&str> = ["exec", "--"].iter().chain(HELD).copied().collect();
    let mut execing = hosted_cli(&install, &home, &arguments);
    assert_eq!(execing.wait_exit().unwrap(), 125, "{}", execing.screen());
    assert!(
        execing.screen().replace('\n', "").contains(concat!(
            "needs climon2 ",
            env!("CARGO_PKG_VERSION"),
            ", which is not installed"
        )),
        "{}",
        execing.screen()
    );
    assert!(home.sessions().is_empty());
    assert!(install.daemon_stopped());
}

/// Attaches to a session in a home of its own, detaches again and ends that
/// session, so that the install's client and its library have been launched
/// once, and a later client's cold launch, slow under load, is not charged
/// to kill's deadline (#450). The session a test goes on to use is left
/// with no client (#459).
fn warm_the_client(install: &Install) {
    let home = Home::new();
    let id = session_id(&home.exec(install, HELD));
    let mut attaching = hosted_cli(install, &home, &["attach", &id[..8]]);
    home.wait_for_client_ready(&id);
    attaching.press(Key::Char(']'), Modifiers::CTRL).unwrap();
    attaching.type_text("d").unwrap();
    assert_eq!(attaching.wait_exit().unwrap(), 0, "{}", attaching.screen());
    fs::write(home.work().join("release"), b"").unwrap();
    home.wait_until_ended(install);
}

/// The session a test starts another inside.
const OUTER: &str = "0d5c0000-0000-4000-8000-000000000001";

/// `c2 exec <options> -- <HELD>` inside session [`OUTER`], in a pseudoconsole
/// of its own, with this home, in its working directory.
fn nested_cli(install: &Install, home: &Home, options: &[&str]) -> Terminal {
    Terminal::spawn(nested_command(install, home, options, HELD), 24, 100).unwrap()
}

/// `c2 exec <options> -- <command>` inside session [`OUTER`], with this home, in
/// its working directory.
fn nested_command(
    install: &Install,
    home: &Home,
    options: &[&str],
    held: &[&str],
) -> CommandBuilder {
    let mut command = CommandBuilder::new(install.cli());
    climon2_test_term::outside_any_session(&mut command);
    command.arg("exec");
    command.args(options);
    command.arg("--");
    command.args(held);
    command.env("CLIMON2_HOME", home.home());
    command.env("LOCALAPPDATA", home.local());
    climon2_test_term::inside_session(&mut command, OUTER, "1");
    command.cwd(home.work());
    command
}

/// What the client logs once its session has admitted it.
const CLIENT_ATTACHED: &str = "client attached";

/// What the client logs once it is the ready controller, which reads keys.
const CLIENT_READY: &str = "client ready";

/// What a client's library logs once its instance exists.
const CLIENT_INSTANCE: &str = "client instance created";

/// The ID of the one session in `home`, once it runs.
fn the_only_session(terminal: &Terminal, home: &Home) -> String {
    explained(
        "one session",
        || match home.sessions().as_slice() {
            [session] => Some(session.session_id.as_str().to_owned()),
            _ => None,
        },
        || terminal.screen(),
    )
}

/// What `poll` finds, waited for with [`give_up::wait_for`]; if the wait is
/// given up, its failure also shows `explain`'s account of where things
/// stand.
fn explained<T>(
    what: &str,
    poll: impl FnMut() -> Option<T>,
    explain: impl FnOnce() -> String,
) -> T {
    match catch_unwind(AssertUnwindSafe(|| give_up::wait_for(what, poll))) {
        Ok(found) => found,
        Err(given_up) => {
            let message = given_up
                .downcast_ref::<String>()
                .map(String::as_str)
                .or_else(|| given_up.downcast_ref::<&str>().copied())
                .unwrap_or("gave up");
            panic!("{message}\n{}", explain())
        }
    }
}

/// Waits until one session runs and its client has attached, then releases
/// its command, which ends the session; the CLI exits with the command's
/// status. Released any earlier, even once the client's library instance
/// exists, the command's exit can reach the session before the client's
/// attach does, and the session refuses the client as ending (#437).
fn release_the_only_session(terminal: &mut Terminal, home: &Home) {
    let id = the_only_session(terminal, home);
    home.wait_for_client_attached(&id);
    fs::write(home.work().join("release"), b"").unwrap();
    assert_eq!(
        terminal.wait_exit().unwrap(),
        0xC000_013A,
        "{}",
        terminal.screen()
    );
    fs::remove_file(home.work().join("release")).unwrap();
}

/// #139: a nested ordinary start keeps the nesting warning and its prompt on
/// screen and starts nothing until Enter, which starts the session; Ctrl+C
/// instead exits 130, as Ctrl+C in a client does, with no session or session
/// log. `--nested` starts the session with neither warning nor wait.
#[test]
fn a_nested_start_waits_on_screen_for_enter_and_ctrl_c_cancels_it() {
    if climon2_test_term::rerun_outside() {
        return;
    }
    let (install, home) = (Install::new(&[]), Home::new());
    let warning = "Starting climon2 session nested for the 1st time";
    let session_logs = || {
        fs::read_dir(home.home().join("logs"))
            .map(|entries| entries.count())
            .unwrap_or_default()
    };

    let mut cancelled = nested_cli(&install, &home, &[]);
    cancelled.wait_for_text(PROMPT).unwrap();
    // The prompt reads its keys in order, Ctrl+C among them as a key, so
    // Ctrl+C is answered only once it has read the text before it: had
    // that started anything, it would show.
    cancelled.type_text("typed, not Enter").unwrap();
    cancelled.press(Key::Char('c'), Modifiers::CTRL).unwrap();
    assert_eq!(
        cancelled.wait_exit().unwrap(),
        130,
        "{}",
        cancelled.screen()
    );
    let screen = cancelled.screen();
    assert!(
        screen.contains(warning) && screen.contains(PROMPT),
        "{screen}"
    );
    assert!(home.sessions().is_empty());
    // Only the general log's folder.
    assert_eq!(session_logs(), 1);

    let mut started = nested_cli(&install, &home, &[]);
    started.wait_for_text(PROMPT).unwrap();
    assert!(home.sessions().is_empty(), "{}", started.screen());
    started.press(Key::Enter, Modifiers::NONE).unwrap();
    release_the_only_session(&mut started, &home);
    home.wait_until_ended(&install);

    let mut deliberate = nested_cli(&install, &home, &["--nested"]);
    release_the_only_session(&mut deliberate, &home);
    let received = String::from_utf8_lossy(&deliberate.received()).into_owned();
    assert!(!received.contains("nested for the"), "{received}");
    assert!(!received.contains(PROMPT), "{received}");
    home.wait_until_ended(&install);
}

/// #437: a test run from inside a climon2 session starts `c2 exec` outside
/// it, so neither the detached CLI outside the job nor the one in a
/// terminal of its own warns or waits at the nested prompt. The test runs
/// again, outside every job, with the session's variables set; its own
/// marker, not those variables, which a real session also sets, tells that
/// run from the first.
#[test]
fn the_tests_start_exec_outside_the_session_they_run_in() {
    const NAME: &str = "the_tests_start_exec_outside_the_session_they_run_in";
    const MARKER: &str = "CLIMON2_TEST_IN_A_SESSION";
    if std::env::var_os(MARKER).is_none() {
        let finished = Outside::new(std::env::current_exe().unwrap())
            .args(climon2_test_term::fixture_args(NAME))
            .env(MARKER, "1")
            .env("CLIMON2_SESSION_ID", "outer")
            .env("CLIMON2_SESSION_DEPTH", "1")
            .run()
            .unwrap();
        assert!(
            finished.status == 0 && finished.stdout.contains("1 passed"),
            "{finished:?}"
        );
        return;
    }
    let (install, home) = (Install::new(&[]), Home::new());
    let finished = home.exec(&install, HELD);
    assert_eq!(finished.stderr, "", "{finished:?}");
    session_id(&finished);
    fs::write(home.work().join("release"), b"").unwrap();
    home.wait_until_ended(&install);
    fs::remove_file(home.work().join("release")).unwrap();

    let arguments: Vec<&str> = ["exec", "--"].iter().chain(HELD).copied().collect();
    let mut execing = hosted_cli(&install, &home, &arguments);
    release_the_only_session(&mut execing, &home);
    home.wait_until_ended(&install);
}

/// #437: a nested session starts at the size its terminal has when Enter
/// answers the prompt, not the size it had when the prompt showed. The CLI
/// is held before its client (`CLIMON2_CLI_HOLD`), so the command sees the
/// size the daemon gave it before any client resizes it. ConPTY applies a
/// resize apart from input, so Enter waits until the console reports the
/// new size.
///
/// The session is kept (`--keep`, which prompts as an ordinary start does
/// and reads the size at the same point): an ordinary session nobody
/// attaches to within five seconds ends (`attach_deadline_windows.rs`), so
/// a held CLI would end it before a slow PowerShell reports its size
/// (#1175).
#[test]
fn a_resize_while_the_prompt_waits_is_the_size_the_session_starts_at() {
    if climon2_test_term::rerun_outside() {
        return;
    }
    let (install, home) = (Install::new(&[]), Home::new());
    let (seen, hold) = (home.work().join("seen.txt"), home.work().join("hold"));
    let mut command = nested_command(&install, &home, &["--keep"], SIZED_HELD);
    command.env("CLIMON2_CLI_HOLD", &hold);
    command.env("CLIMON2_PROMPT_TRACE", hold.with_extension("trace"));
    let mut terminal = Terminal::spawn(command, 24, 100).unwrap();
    terminal.wait_for_text(PROMPT).unwrap();
    terminal.resize(40, 120).unwrap();
    give_up::wait_for("the console to report 120x40", || {
        (console_size(terminal.pid()) == "120x40").then_some(())
    });
    terminal.press(Key::Enter, Modifiers::NONE).unwrap();
    let size = explained(
        "the command's size in seen.txt",
        || seen_size(&fs::read_to_string(&seen).unwrap_or_default()),
        || {
            let text = fs::read_to_string(&seen).unwrap_or_default();
            format!(
                "no size seen: {text:?}\n{}",
                stalled(&mut terminal, &home, &hold)
            )
        },
    );
    assert_eq!(size, "40x120");
    fs::write(&hold, b"").unwrap();
    release_the_only_session(&mut terminal, &home);
    home.wait_until_ended(&install);
}

/// Where a session that Enter should have started stands, for a failure
/// to show: whether the CLI got past its prompt to its hold, the input
/// records its prompt took (`CLIMON2_PROMPT_TRACE`; none from a release
/// archive), the screen, the last bytes the terminal received, the home's
/// files and every log under the home.
fn stalled(terminal: &mut Terminal, home: &Home, hold: &Path) -> String {
    let held = hold.with_extension("held").exists();
    let took = fs::read_to_string(hold.with_extension("trace")).unwrap_or_default();
    let received = terminal.received();
    let tail = String::from_utf8_lossy(&received[received.len().saturating_sub(400)..])
        .escape_debug()
        .to_string();
    let mut files = String::new();
    let mut folders = vec![home.home()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(&folder).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|extension| extension == "log") {
                let text = fs::read_to_string(&path).unwrap_or_default();
                files.push_str(&format!("{}:\n{text}\n", path.display()));
            } else {
                files.push_str(&format!("{}\n", path.display()));
            }
        }
    }
    format!(
        "the CLI reached its hold after the prompt: {held}\n\
         the records its prompt took:\n{took}win32 input mode: {}\n\
         screen:\n{}\nlast bytes received: {tail}\nthe home:\n{files}",
        terminal.win32_input_mode(),
        terminal.screen(),
    )
}

/// `<lines>x<columns>` as [`SIZED_HELD`] wrote it, once its line is whole.
fn seen_size(text: &str) -> Option<String> {
    let line = text.split_inclusive('\n').next()?;
    line.ends_with('\n').then(|| line.trim().to_owned())
}

/// #437: what `CLIMON2_CLI_HOLD` gives the tests that use it. With the CLI
/// held before its client, the session runs with no client and its logs
/// show no attach; once the CLI goes on, the client attaches and the
/// command's status reaches it. It does not show that
/// `release_the_only_session` waits for the attach: a release that came
/// too early would pass here whenever the client still won the race
/// (#459). The session is kept (`--keep`), so a slow runner's hold
/// outlasting the five-second attach deadline cannot end it (#1175).
#[test]
fn a_held_cli_leaves_its_session_without_a_client_until_it_goes_on() {
    if climon2_test_term::rerun_outside() {
        return;
    }
    let (install, home) = (Install::new(&[]), Home::new());
    let hold = home.work().join("hold");
    let mut command = nested_command(&install, &home, &["--keep"], HELD);
    command.env("CLIMON2_CLI_HOLD", &hold);
    let mut terminal = Terminal::spawn(command, 24, 100).unwrap();
    terminal.wait_for_text(PROMPT).unwrap();
    terminal.press(Key::Enter, Modifiers::NONE).unwrap();
    let id = the_only_session(&terminal, &home);
    explained(
        "the CLI to reach its hold",
        || hold.with_extension("held").exists().then_some(()),
        || terminal.screen(),
    );
    assert!(
        !home.session_logs(&id).contains(CLIENT_ATTACHED),
        "{}",
        home.session_logs(&id)
    );
    fs::write(&hold, b"").unwrap();
    release_the_only_session(&mut terminal, &home);
    home.wait_until_ended(&install);
}

/// Set in the probe run [`console_size`] starts: the process whose console
/// it measures.
const CONSOLE_OF: &str = "CLIMON2_TEST_CONSOLE_OF";

/// `<cols>x<rows>` of the console window process `pid` is attached to, as
/// the CLI reads it, measured by this test binary run again as a probe.
fn console_size(pid: u32) -> String {
    use std::os::windows::process::CommandExt;
    // CREATE_NO_WINDOW: the probe leaves its own console for `pid`'s.
    let output = Command::new(std::env::current_exe().unwrap())
        .args(climon2_test_term::fixture_args(
            "climon2_console_size_probe",
        ))
        .env(CONSOLE_OF, pid.to_string())
        .creation_flags(0x0800_0000)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    stdout
        .lines()
        .find_map(|line| line.strip_prefix("CONSOLE:"))
        .unwrap_or_else(|| panic!("{output:?}"))
        .to_owned()
}

/// The probe [`console_size`] runs; run as an ordinary test it does nothing.
#[test]
fn climon2_console_size_probe() {
    use windows_sys::Win32::System::Console::{
        AttachConsole, CONSOLE_SCREEN_BUFFER_INFO, FreeConsole, GetConsoleScreenBufferInfo,
    };
    let Some(pid) = std::env::var_os(CONSOLE_OF) else {
        return;
    };
    let pid: u32 = pid.to_str().unwrap().parse().unwrap();
    // This process's own console, if any, is left; then `pid`'s is shared.
    unsafe { FreeConsole() };
    assert_ne!(
        unsafe { AttachConsole(pid) },
        0,
        "{}",
        std::io::Error::last_os_error()
    );
    let output = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open("CONOUT$")
        .unwrap();
    let mut info: CONSOLE_SCREEN_BUFFER_INFO = unsafe { std::mem::zeroed() };
    // The handle is the attached console's output; the call writes one
    // CONSOLE_SCREEN_BUFFER_INFO.
    assert_ne!(
        unsafe { GetConsoleScreenBufferInfo(output.as_raw_handle(), &mut info) },
        0
    );
    let window = info.srWindow;
    println!(
        "CONSOLE:{}x{}",
        window.Right - window.Left + 1,
        window.Bottom - window.Top + 1
    );
}
