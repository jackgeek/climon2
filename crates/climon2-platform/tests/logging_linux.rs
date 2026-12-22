//! #482 on Linux: a log's header names the boot and the PID namespace its
//! process counts in, and a log from another PID namespace is kept until the
//! machine restarts. `seam_logging.rs` holds what every platform shares.
#![cfg(target_os = "linux")]

#[path = "support/log_times.rs"]
mod log_times;

use climon2_platform::logging::{LogFile, prune};
use log_times::{SEVEN_DAYS, ended, rewritten, tick, written};
use std::fs;

/// #482: on Linux a header names which process its pid was by the boot and
/// the PID namespace too.
#[test]
fn a_linux_header_names_the_boot_and_the_pid_namespace() {
    let home = tempfile::tempdir().unwrap();
    for log in [
        LogFile::general(home.path()).unwrap(),
        LogFile::monitor(home.path()).unwrap(),
        LogFile::relay(home.path()).unwrap(),
    ] {
        let header = fs::read_to_string(log.path()).unwrap();
        for linux in [" boot=", " pid_namespace="] {
            assert!(header.contains(linux), "{header}");
        }
    }
}

/// #482: a pid says nothing about a process of another PID namespace, so
/// its log is kept until the machine has restarted since, which ended it.
#[test]
fn a_log_from_another_pid_namespace_is_kept_until_the_machine_restarts() {
    let home = tempfile::tempdir().unwrap();
    let [elsewhere, restarted] = [(); 2].map(|()| LogFile::general(home.path()).unwrap());
    for log in [&elsewhere, &restarted] {
        ended(log.path());
        rewritten(log.path(), "pid_namespace", |_| "pid_namespace=1".into());
    }
    let boot = "boot=00000000-0000-4000-8000-000000000001";
    rewritten(restarted.path(), "boot", |_| boot.into());
    prune(home.path(), written() + SEVEN_DAYS + tick());
    assert!(elsewhere.path().exists());
    assert!(!restarted.path().exists());
}
