//! #25, #482 on Unix: each log is a file of mode `0600` in folders of mode
//! `0700`; no link redirects a log or its pruning; and the logs a process
//! wrote before it became another program by exec are its own.
//! `seam_logging.rs` holds what every platform shares; on Windows the
//! private descriptor of each log is checked by `private_windows.rs`.
#![cfg(unix)]

#[path = "../../climon2-test-term/src/fixture.rs"]
mod fixture;
#[path = "support/log_times.rs"]
mod log_times;

use climon2_platform::logging::{LogFile, Role, library_log, prune};
use log_times::{SEVEN_DAYS, id, quiet, tick, written};
use std::{
    fs,
    io::{BufRead, BufReader},
    os::unix::{fs::PermissionsExt, fs::symlink, process::CommandExt},
    path::Path,
    process::{Command, Stdio},
};

/// The path's permission bits are `mode`.
fn assert_mode(path: &Path, mode: u32) {
    assert_eq!(
        fs::metadata(path).unwrap().permissions().mode() & 0o777,
        mode
    );
}

/// #25, #74: every role's log is a private file, and each session's log
/// folder, where a library instance logs, a private folder.
#[test]
fn each_log_is_a_private_file_in_a_private_folder() {
    let home = tempfile::tempdir().unwrap();
    let session = |role| LogFile::session(home.path(), &id(), role, None, None).unwrap();
    for log in [
        LogFile::general(home.path()).unwrap(),
        LogFile::monitor(home.path()).unwrap(),
        LogFile::relay(home.path()).unwrap(),
        session(Role::Cli),
        session(Role::Daemon),
        session(Role::Client),
    ] {
        assert_mode(log.path(), 0o600);
    }
    let directory = library_log(home.path(), &id(), 1).unwrap();
    assert_mode(directory.parent().unwrap(), 0o700);
}

/// #482: the logs a process wrote before it became another program by exec,
/// as the CLI becomes the monitor and a relay its upgrade, are kept until
/// that process ends. Unix only: Windows has no exec.
#[test]
fn a_process_keeps_the_logs_it_wrote_before_exec_until_it_ends() {
    const CHILD: &str = "CLIMON2_LOG_EXEC_CHILD";
    if let Some(home) = std::env::var_os(CHILD) {
        LogFile::general(Path::new(&home)).unwrap();
        let error = Command::new("/bin/sh")
            .args(["-c", "echo became; read -r line"])
            .exec();
        panic!("{error}");
    }
    let home = tempfile::tempdir().unwrap();
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(fixture::fixture_args(
            "a_process_keeps_the_logs_it_wrote_before_exec_until_it_ends",
        ))
        .env(CHILD, home.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let became = BufReader::new(child.stdout.take().unwrap())
        .lines()
        .any(|line| line.unwrap().ends_with("became"));
    assert!(became, "the child never became another program");
    let general = home.path().join("logs/general");
    let log = fs::read_dir(general).unwrap().next().unwrap().unwrap();
    quiet(&log.path());
    let now = written() + SEVEN_DAYS + tick();
    prune(home.path(), now);
    let kept = log.path().exists();
    // Its input ends, so it does.
    drop(child.stdin.take());
    child.wait().unwrap();
    assert!(kept, "a running process lost the log it wrote before exec");
    prune(home.path(), now);
    assert!(!log.path().exists(), "an ended process kept its log");
}

/// #25/#26: invalid metadata entries still protect their logs from pruning.
/// Unix only: a symlink needs a privilege on Windows.
#[test]
fn dangling_metadata_entry_is_not_absence_of_metadata() {
    let home = tempfile::tempdir().unwrap();
    let log = LogFile::session(home.path(), &id(), Role::Cli, None, None).unwrap();
    filetime::set_file_mtime(log.path(), filetime::FileTime::from_unix_time(1, 0)).unwrap();
    fs::create_dir(home.path().join("sessions")).unwrap();
    let metadata = home.path().join("sessions").join(format!("{}.pty", id()));
    symlink(home.path().join("missing-metadata"), metadata).unwrap();
    prune(home.path(), written() + SEVEN_DAYS + tick());
    assert!(log.path().exists());
}

/// #25: symlinks must not redirect log writes or pruning outside climon2 home.
/// Unix only: a symlink needs a privilege on Windows.
#[test]
fn logging_refuses_symlinked_directories_and_files() {
    let home = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    symlink(outside.path(), home.path().join("logs")).unwrap();
    assert!(LogFile::general(home.path()).is_err());
    prune(home.path(), written() + SEVEN_DAYS + tick());
    assert!(outside.path().read_dir().unwrap().next().is_none());
}
