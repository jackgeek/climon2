//! #19: starting a daemon on macOS while another thread first calls
//! libnotify, whose fork handler runs in the forked child.
#![cfg(target_os = "macos")]

#[path = "../../climon2-test-term/src/fixture.rs"]
mod fixture;

use climon2_platform::daemon::{self, Readiness};
use std::{
    process::Command,
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
};

unsafe extern "C" {
    /// libSystem's libnotify; the first call in a process initialises its globals.
    fn notify_register_check(name: *const libc::c_char, token: *mut libc::c_int) -> u32;
}

/// How many daemons the burst has started.
static LAUNCHED: AtomicUsize = AtomicUsize::new(0);

/// A fresh process whose other thread makes its first libnotify call while this thread
/// launches a burst of daemons. Exits 0 only if every daemon reported ready.
#[test]
#[ignore = "owned subprocess fixture"]
fn owned_fork_race_fixture() {
    static STARTED: AtomicBool = AtomicBool::new(false);
    let initialiser = std::thread::spawn(|| {
        STARTED.store(true, Ordering::SeqCst);
        // Lands the initialisation inside the burst of launches below, once
        // the first has forked.
        while LAUNCHED.load(Ordering::SeqCst) == 0 {
            std::hint::spin_loop();
        }
        let mut token = 0;
        unsafe { notify_register_check(c"com.climon2.test.fork-race".as_ptr(), &mut token) };
    });
    while !STARTED.load(Ordering::SeqCst) {
        std::hint::spin_loop();
    }
    let pending: Vec<_> = (0..20)
        .map(|_| {
            let daemon = daemon::spawn(Command::new("/bin/sh"), |command, fd| {
                command.arg("-c").arg(format!("printf R >&{fd}"));
            })
            .unwrap();
            LAUNCHED.fetch_add(1, Ordering::SeqCst);
            daemon
        })
        .collect();
    let ready = pending
        .into_iter()
        .all(|daemon| matches!(daemon.wait_ready(&[]), Ok(Readiness::Ready)));
    initialiser.join().unwrap();
    std::process::exit(if ready { 0 } else { 1 });
}

/// #19: forking while another thread initialises libnotify must not kill the daemon before
/// exec (macOS runs libnotify's fork handler in the child, which traps on a half-initialised
/// once-gate). Each attempt is a fresh process, as the initialisation happens once.
#[test]
fn issue19_daemon_spawn_survives_concurrent_libnotify_initialisation() {
    let failed = (0..60)
        .filter(|_| {
            !Command::new(std::env::current_exe().unwrap())
                .args(fixture::fixture_args("owned_fork_race_fixture"))
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
                .unwrap()
                .success()
        })
        .count();
    assert_eq!(failed, 0, "daemon launches lost to the fork race");
}
