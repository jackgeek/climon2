//! Forked children inherit every descriptor of the test process, including pipe
//! ends that other tests close to provoke write failures, so this test runs in its
//! own test binary.
#![cfg(unix)]
mod support;

use std::sync::atomic::{AtomicBool, Ordering};
use support::Workspace;

/// #33: an install releases its lock on return, even while another thread's
/// forked child still shares the lock descriptor before exec.
#[test]
fn completed_install_releases_its_lock_despite_concurrent_forks() {
    let workspace = Workspace::new();
    let source = workspace.payload("payload", "1.2.3", 17);
    let payload = climon2_install::Payload::from_directory(&source, "1.2.3").unwrap();
    let destination = workspace.root.join("installed");
    let stop = AtomicBool::new(false);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let mut held = None;
            while !stop.load(Ordering::Relaxed) {
                let next = Holder::fork();
                // Each child holds what it inherited until the next is forked,
                // so some child always shares the lock descriptor.
                drop(held.replace(next));
            }
        });
        let result =
            (0..200).try_for_each(|_| climon2_install::install(&payload, &destination).map(|_| ()));
        stop.store(true, Ordering::Relaxed);
        result.unwrap();
    });
}

/// A forked child that holds every descriptor it inherited until it is
/// dropped: it waits for a byte on a pipe of its own, then exits.
struct Holder {
    pid: libc::pid_t,
    release: libc::c_int,
}

impl Holder {
    fn fork() -> Self {
        let mut pipe = [0; 2];
        assert_eq!(unsafe { libc::pipe(pipe.as_mut_ptr()) }, 0, "pipe");
        let [wait, release] = pipe;
        climon2_platform::process::unix::before_fork();
        // The child only reads a byte and exits: both are async-signal-safe.
        let pid = unsafe { libc::fork() };
        if pid == 0 {
            unsafe {
                libc::read(wait, [0u8].as_mut_ptr().cast(), 1);
                libc::_exit(0);
            }
        }
        assert!(pid > 0, "fork: {}", std::io::Error::last_os_error());
        unsafe { libc::close(wait) };
        Self { pid, release }
    }
}

impl Drop for Holder {
    fn drop(&mut self) {
        // A later child holds a copy of this pipe too, so a byte ends the
        // wait where closing would not.
        unsafe {
            libc::write(self.release, [1u8].as_ptr().cast(), 1);
            libc::close(self.release);
            let mut status = 0;
            libc::waitpid(self.pid, &mut status, 0);
        }
    }
}
