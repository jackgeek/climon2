//! #25, #74, #482: logs on every platform: their names, headers and
//! links, that none is reopened, their pruning by age and by whether their
//! process still runs, and the capture of the daemon's standard error.
//! That each log and log folder is private is in `logging_unix.rs` for Unix
//! and in `private_windows.rs` for Windows; the header fields Linux alone
//! writes are in `logging_linux.rs`.

#[path = "../../climon2-test-term/src/fixture.rs"]
mod fixture;
#[path = "support/log_times.rs"]
mod log_times;

use climon2_platform::{
    logging::{LogFile, Role, client_log_name, library_log, library_log_name, prune, timestamp},
    process,
};
use log_times::{SEVEN_DAYS, ended, id, quiet, rewritten, tick, written};
use std::{
    fs,
    io::Write,
    time::{Duration, SystemTime},
};

/// #25: separate private role files, headers and links survive process handoff.
#[test]
fn diagnostic_roles_have_private_files_and_required_headers() {
    let home = tempfile::tempdir().unwrap();
    let general = LogFile::general(home.path()).unwrap();
    let cli = LogFile::session(home.path(), &id(), Role::Cli, None, Some(general.path())).unwrap();
    let daemon = LogFile::session(home.path(), &id(), Role::Daemon, Some(123), None).unwrap();
    let client = LogFile::session(home.path(), &id(), Role::Client, None, None).unwrap();
    for (log, role) in [(&cli, "cli"), (&daemon, "daemon"), (&client, "client")] {
        let text = fs::read_to_string(log.path()).unwrap();
        assert!(text.contains(&format!("role={role}")));
        assert!(text.contains(&format!("pid={}", std::process::id())));
        assert!(text.contains(concat!("version=", env!("CARGO_PKG_VERSION"))));
        assert!(text.contains(id().as_str()));
    }
    let names = [&cli, &daemon, &client].map(|log| log.path().file_name().unwrap().to_owned());
    assert_eq!(names[..2], ["cli.log", "daemon.log"]);
    let client_name = names[2].to_str().unwrap();
    assert!(client_name.starts_with("client-"), "{client_name}");
    assert!(
        client_name.ends_with(&format!("Z-{}.log", std::process::id())),
        "{client_name}"
    );
    let text = fs::read_to_string(cli.path()).unwrap();
    let named = format!("general_log={:?}", general.path().as_os_str());
    assert!(text.contains(&named), "{text}");
    assert!(
        fs::read_to_string(daemon.path())
            .unwrap()
            .contains("cli_pid=123")
    );
    let mut writer = general.writer();
    writeln!(
        writer,
        "session {} started; continuing in {}",
        id(),
        cli.path().display()
    )
    .unwrap();
    assert!(
        fs::read_to_string(general.path())
            .unwrap()
            .contains("continuing in")
    );
    let now = timestamp().unwrap();
    assert_eq!(now.as_str().len(), 24);
}

/// #25, #74: the CLI's general log is named by its UTC second and pid; the
/// monitor's, written under the pid of the CLI that exec'd it, starts with its
/// role. Both are private files headed by their role.
#[test]
fn general_logs_are_named_and_headed_by_their_roles() {
    let home = tempfile::tempdir().unwrap();
    let pid = std::process::id();
    for (log, role, prefix) in [
        (LogFile::general(home.path()).unwrap(), "cli", ""),
        (
            LogFile::monitor(home.path()).unwrap(),
            "monitor",
            "monitor-",
        ),
        // #499: the relay, exec'd by the CLI as the monitor is.
        (LogFile::relay(home.path()).unwrap(), "relay", "relay-"),
        // #1327: the web monitor, exec'd by the CLI as the relay is.
        (LogFile::web(home.path()).unwrap(), "web", "web-"),
    ] {
        let name = log.path().file_name().unwrap().to_str().unwrap();
        let stamp = name
            .strip_prefix(prefix)
            .and_then(|rest| rest.strip_suffix(&format!("Z-{pid}.log")))
            .unwrap_or_else(|| panic!("{name}"));
        let shape: String = stamp
            .chars()
            .map(|c| if c.is_ascii_digit() { 'd' } else { c })
            .collect();
        assert_eq!(shape, "ddddddddTdddddd", "{name}");
        let header = fs::read_to_string(log.path()).unwrap();
        assert!(
            header.contains(&format!(
                " INFO climon2: role={role} pid={pid} version={}",
                env!("CARGO_PKG_VERSION")
            )),
            "{header}"
        );
        // #482: which process that pid was. The last two are named where
        // the system tells processes apart by boot and PID namespace, as
        // the process seam's Linux identity does: on Linux alone
        // (`logging_linux.rs`).
        assert!(header.contains(" started="), "{header}");
        let linux = process::linux_identity(pid).unwrap().is_some();
        for linux_only in [" boot=", " pid_namespace="] {
            assert_eq!(header.contains(linux_only), linux, "{header}");
        }
    }
}

/// #25: a role log is created once per session and never reopened or overwritten.
#[test]
fn session_role_log_is_never_reopened() {
    let home = tempfile::tempdir().unwrap();
    let first = LogFile::session(home.path(), &id(), Role::Daemon, Some(7), None).unwrap();
    let before = fs::read_to_string(first.path()).unwrap();
    let error = LogFile::session(home.path(), &id(), Role::Daemon, Some(8), None)
        .err()
        .expect("second daemon log");
    assert_eq!(error.kind(), std::io::ErrorKind::AlreadyExists);
    assert_eq!(fs::read_to_string(first.path()).unwrap(), before);
}

/// #25: each client invocation's log is named by its UTC second and its pid.
#[test]
fn client_log_name_is_the_utc_second_and_pid() {
    let at = SystemTime::UNIX_EPOCH + Duration::from_millis(1_793_232_245_678);
    assert_eq!(
        client_log_name(at, 4242).unwrap(),
        "client-20261029T000405Z-4242.log"
    );
}

/// #100: the client library's own log is named like its client's, by the
/// UTC second and pid, under `library`.
#[test]
fn library_log_name_is_the_utc_second_and_pid() {
    let at = SystemTime::UNIX_EPOCH + Duration::from_millis(1_793_232_245_678);
    assert_eq!(
        library_log_name(at, 4242).unwrap(),
        "library-20261029T000405Z-4242.log"
    );
}

/// #116: each of the monitor's library instances for a session logs in
/// that session's private log directory, named by the UTC second, the pid
/// and its connection generation, so a retry within the same second never
/// collides with the attempt before it.
#[test]
fn each_monitor_library_instance_logs_apart_by_its_generation() {
    let home = tempfile::tempdir().unwrap();
    let before = SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000);
    let [first, second] =
        [1, 2].map(|generation| library_log(home.path(), &id(), generation).unwrap());
    let directory = home.path().join("logs").join(id().as_str());
    assert_eq!(first.parent(), Some(directory.as_path()));
    let names =
        [&first, &second].map(|path| path.file_name().unwrap().to_str().unwrap().to_owned());
    for (name, generation) in names.iter().zip([1, 2]) {
        let pid = std::process::id();
        let stamp = name
            .strip_prefix("library-")
            .and_then(|rest| rest.strip_suffix(&format!("-{pid}-{generation}.log")))
            .unwrap();
        let named = library_log_name(before, pid).unwrap();
        assert_eq!(
            stamp.len(),
            named.len() - format!("library--{pid}.log").len()
        );
    }
    assert_ne!(first, second);
}

/// #25: prune only old non-live session logs and old general logs, never metadata.
#[test]
fn pruning_retains_live_recent_and_unknown_artifacts() {
    let home = tempfile::tempdir().unwrap();
    let now = written() + SEVEN_DAYS + tick();
    let old = LogFile::session(home.path(), &id(), Role::Cli, None, None).unwrap();
    let general = LogFile::general(home.path()).unwrap();
    ended(old.path());
    ended(general.path());
    fs::create_dir(home.path().join("sessions")).unwrap();
    let metadata = home.path().join("sessions").join(format!("{}.pty", id()));
    fs::write(&metadata, b"preserve even invalid metadata").unwrap();
    let unknown = home.path().join("logs").join("not-a-session");
    fs::create_dir(&unknown).unwrap();
    fs::write(unknown.join("old"), b"keep").unwrap();
    prune(home.path(), now);
    assert!(old.path().exists());
    assert!(metadata.exists());
    assert!(!general.path().exists());
    assert!(unknown.exists());
    fs::remove_file(metadata).unwrap();
    let recent = LogFile::session(home.path(), &id(), Role::Client, None, None).unwrap();
    ended(recent.path());
    let later = filetime::FileTime::from_system_time(written() + tick());
    filetime::set_file_mtime(recent.path(), later).unwrap();
    prune(home.path(), now);
    assert!(
        old.path().exists(),
        "newest role file protects the entire session"
    );
    quiet(recent.path());
    prune(home.path(), now);
    assert!(!old.path().parent().unwrap().exists());
}

/// #25, #74: the general logs of ended processes, the monitor's included,
/// are kept for exactly seven days and pruned one clock tick later.
#[test]
fn general_logs_are_pruned_only_after_exactly_seven_days() {
    let home = tempfile::tempdir().unwrap();
    let logs = [
        LogFile::general(home.path()).unwrap(),
        LogFile::monitor(home.path()).unwrap(),
        LogFile::relay(home.path()).unwrap(),
    ];
    for log in &logs {
        ended(log.path());
    }
    prune(home.path(), written() + SEVEN_DAYS);
    for log in &logs {
        assert!(log.path().exists(), "{:?} pruned at the limit", log.path());
    }
    prune(home.path(), written() + SEVEN_DAYS + tick());
    for log in &logs {
        assert!(!log.path().exists(), "{:?} kept past the limit", log.path());
    }
}

/// #482: a running process keeps its general log however long it has been
/// quiet, whether it had nothing to say or its machine slept; so does a
/// session's folder one of whose logs a running process writes, such as the
/// client of a session that has ended.
#[test]
fn a_running_process_keeps_its_logs_however_long_they_are_quiet() {
    let home = tempfile::tempdir().unwrap();
    let session = |role| LogFile::session(home.path(), &id(), role, None, None).unwrap();
    let logs = [
        LogFile::general(home.path()).unwrap(),
        LogFile::monitor(home.path()).unwrap(),
        LogFile::relay(home.path()).unwrap(),
        session(Role::Cli),
        session(Role::Client),
    ];
    for log in &logs {
        quiet(log.path());
    }
    ended(logs[3].path());
    prune(home.path(), written() + 100 * SEVEN_DAYS);
    for log in &logs {
        assert!(log.path().exists(), "{:?} pruned", log.path());
    }
}

/// #482: a log whose header does not say when its process started, which
/// a process that cannot read it leaves, is kept while its pid runs. One
/// that names no process, as a client library's does not, goes by its age.
#[test]
fn a_log_is_kept_for_its_pid_alone_and_pruned_by_age_without_one() {
    let home = tempfile::tempdir().unwrap();
    let [unstarted, unnamed] = [(); 2].map(|()| LogFile::general(home.path()).unwrap());
    rewritten(unstarted.path(), "started", |_| String::new());
    fs::write(unnamed.path(), "client instance created\n").unwrap();
    quiet(unnamed.path());
    prune(home.path(), written() + SEVEN_DAYS + tick());
    assert!(unstarted.path().exists());
    assert!(!unnamed.path().exists());
}

/// #25: daemon stderr (including panic diagnostics) shares the capped role log.
#[test]
fn daemon_stderr_and_panics_are_captured() {
    const CHILD: &str = "CLIMON2_LOG_CAPTURE_CHILD";
    if let Some(home) = std::env::var_os(CHILD) {
        let log = LogFile::session(
            std::path::Path::new(&home),
            &id(),
            Role::Daemon,
            Some(123),
            None,
        )
        .unwrap();
        {
            let _capture = log.capture_stderr().unwrap();
            eprintln!("daemon stderr diagnostic");
            let _ = std::panic::catch_unwind(|| panic!("controlled daemon panic"));
        }
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(fixture::fixture_args(
            "daemon_stderr_and_panics_are_captured",
        ))
        .env(CHILD, home.path())
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let text = fs::read_to_string(
        home.path()
            .join("logs")
            .join(id().as_str())
            .join("daemon.log"),
    )
    .unwrap();
    assert!(text.contains("daemon stderr diagnostic"));
    assert!(text.contains("controlled daemon panic"));
    assert!(!String::from_utf8_lossy(&output.stderr).contains("controlled daemon panic"));
}

/// #25: ending the capture gives the process back the standard error it
/// had, and what was written while it lasted is in the log, copied before
/// the capture's end returns. Nothing is reported about the end itself.
#[test]
fn ending_the_capture_restores_stderr_after_copying_into_the_log() {
    const CHILD: &str = "CLIMON2_LOG_RESTORE_CHILD";
    if let Some(home) = std::env::var_os(CHILD) {
        let home = std::path::Path::new(&home);
        let log = LogFile::session(home, &id(), Role::Daemon, None, None).unwrap();
        let capture = log.capture_stderr().unwrap();
        eprintln!("written while captured");
        drop(capture);
        eprintln!("written after the capture");
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(fixture::fixture_args(
            "ending_the_capture_restores_stderr_after_copying_into_the_log",
        ))
        .env(CHILD, home.path())
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let log = home
        .path()
        .join("logs")
        .join(id().as_str())
        .join("daemon.log");
    let text = fs::read_to_string(log).unwrap();
    assert!(text.contains("written while captured"), "{text}");
    assert!(!text.contains("written after the capture"), "{text}");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("written after the capture"), "{stderr}");
    assert!(!stderr.contains("written while captured"), "{stderr}");
    assert!(!stderr.contains("climon2: error"), "{stderr}");
}
