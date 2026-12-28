//! #312: the client library's notifier on Unix, where a waker is one more
//! notifier and a wait polls a notifier's descriptor like a socket's.
#![cfg(unix)]

#[allow(dead_code, reason = "only `wait_for` is used here")]
#[path = "../../climon2-test-term/src/give_up.rs"]
mod give_up;

use climon2_platform::{
    connection,
    notifier::{Notifier, Waker, wait_raised},
    runtime::SocketStream,
    waiting::{self, Watch},
};
use std::{
    io::ErrorKind,
    os::unix::{net::UnixStream, thread::JoinHandleExt},
    sync::mpsc,
    time::Duration,
};

fn readable(watch: Watch<'_>) -> bool {
    let mut watches = [watch];
    waiting::wait(&mut watches, Duration::ZERO).unwrap();
    watches[0].readable()
}

/// #312: a notifier is readable from a raise until it is cleared, however
/// often it was raised, and its descriptor is the one waited on.
#[test]
fn issue312_a_notifier_is_readable_from_a_raise_until_cleared() {
    let notifier = Notifier::new().unwrap();
    assert!(!readable(notifier.watch()));
    notifier.set(true);
    notifier.set(true);
    assert!(readable(notifier.watch()));
    notifier.set(false);
    assert!(!readable(notifier.watch()));
    notifier.set(true);
    assert!(readable(notifier.watch()));
    notifier.set(false);
    assert!(!readable(notifier.watch()));
    assert!(notifier.descriptor() >= 0);

    let waker = Notifier::waker().unwrap();
    assert!(!readable(waker.watch()));
    waker.raise();
    waker.raise();
    assert!(readable(waker.watch()));
    waker.clear();
    assert!(!readable(waker.watch()));
}

/// #312: a waker never blocks: clearing it unraised returns at once.
#[test]
fn issue312_a_waker_never_blocks() {
    let waker = Notifier::waker().unwrap();
    waker.clear();
    for _ in 0..100_000 {
        waker.raise();
    }
    assert!(readable(waker.watch()));
}

/// A notification descriptor never blocks either: clearing it twice in a
/// row, unraised, returns at once. On macOS a blocking pipe here hung the
/// supervisor tests' fake library, which clears whenever it finds nothing.
#[test]
fn a_notification_descriptor_cleared_twice_returns_at_once() {
    let (cleared, done) = mpsc::channel();
    std::thread::spawn(move || {
        let notifier = Notifier::new().unwrap();
        notifier.set(true);
        notifier.set(false);
        notifier.set(false);
        cleared.send(()).unwrap();
    });
    give_up::wait_for("a redundant clear to return", || done.try_recv().ok());
}

/// On Unix a waker is one more notifier, so it holds as many descriptors.
#[test]
fn a_waker_holds_as_many_descriptors_as_a_notifier() {
    assert_eq!(Waker::DESCRIPTORS, Notifier::DESCRIPTORS);
}

/// Does nothing: it only lets a signal interrupt a wait.
extern "C" fn interrupt(_: libc::c_int) {}

/// On Unix a signal ends a wait on a notification descriptor early, as
/// `Interrupted`, for the caller to judge. The signal is sent until the
/// wait ends, so one that lands before the wait starts is no failure.
#[test]
fn a_signal_ends_a_wait_on_a_notification_descriptor_as_interrupted() {
    // SAFETY: a handler that does nothing, without SA_RESTART, for a signal
    // no other test of this binary sends.
    unsafe {
        let mut action: libc::sigaction = std::mem::zeroed();
        action.sa_sigaction = interrupt as extern "C" fn(libc::c_int) as libc::sighandler_t;
        assert_eq!(
            libc::sigaction(libc::SIGUSR1, &action, std::ptr::null_mut()),
            0
        );
    }
    let quiet = Notifier::new().unwrap();
    let descriptor = quiet.descriptor();
    let (ended, outcome) = mpsc::channel();
    let waiter = std::thread::spawn(move || {
        // SAFETY: `quiet` stays open until the thread is joined.
        let result = unsafe { wait_raised(descriptor, Duration::MAX) };
        ended.send(result.map_err(|error| error.kind())).unwrap();
    });
    let thread = waiter.as_pthread_t();
    let result = give_up::wait_for("a signal to end the wait", || {
        // SAFETY: the thread is not joined yet, so its handle is valid.
        unsafe { libc::pthread_kill(thread, libc::SIGUSR1) };
        outcome.try_recv().ok()
    });
    waiter.join().unwrap();
    assert_eq!(result, Err(ErrorKind::Interrupted));
    drop(quiet);
}

/// #312: a quiet socket's send to a closed peer fails with EPIPE. (Rust
/// test binaries ignore SIGPIPE, so this cannot observe the signal itself.)
#[test]
fn issue312_a_send_to_a_closed_peer_fails_with_epipe() {
    let (ours, peer) = UnixStream::pair().unwrap();
    let ours = SocketStream::from(ours);
    connection::quiet(&ours).unwrap();
    assert_eq!(connection::send(&ours, b"ab").unwrap(), 2);
    drop(peer);
    let error = connection::send(&ours, b"c").unwrap_err();
    assert_eq!(error.kind(), ErrorKind::BrokenPipe);
}
