//! The notifier's contract (#312, #318), the same on every platform: a
//! notifier and a waker are raised from a raise until they are cleared,
//! however often they were raised, and never block; a wait on a raised
//! notification descriptor ends at once.

#[allow(dead_code, reason = "only `wait_for` is used here")]
#[path = "../../climon2-test-term/src/give_up.rs"]
mod give_up;

use climon2_platform::{
    notifier::{Notifier, wait_raised, watch_raised},
    waiting::{self, Watch},
};
use std::{sync::mpsc, time::Duration};

/// Whether a wait that takes no time finds `watch` readable.
fn readable(watch: Watch<'_>) -> bool {
    let mut watches = [watch];
    waiting::wait(&mut watches, Duration::ZERO).unwrap();
    watches[0].readable()
}

/// A notifier is raised from a raise until it is cleared, through its own
/// watch and through its notification descriptor, and a redundant raise or
/// clear changes nothing.
#[test]
fn a_notifier_is_raised_from_a_raise_until_cleared() {
    let notifier = Notifier::new().unwrap();
    // SAFETY (all): the notifier keeps its descriptor open for each wait.
    let by_descriptor = || readable(unsafe { watch_raised(notifier.descriptor()) });
    assert!(!readable(notifier.watch()));
    assert!(!by_descriptor());
    notifier.set(true);
    notifier.set(true);
    assert!(readable(notifier.watch()));
    assert!(by_descriptor());
    notifier.set(false);
    assert!(!readable(notifier.watch()));
    assert!(!by_descriptor());
    notifier.set(false);
    assert!(!readable(notifier.watch()));
}

/// Two notifiers have two notification descriptors: raising one leaves the
/// other cleared.
#[test]
fn each_notifier_has_its_own_notification_descriptor() {
    let (raised, quiet) = (Notifier::new().unwrap(), Notifier::new().unwrap());
    assert_ne!(raised.descriptor(), quiet.descriptor());
    raised.set(true);
    // SAFETY: the notifier keeps its descriptor open for the wait.
    assert!(!readable(unsafe { watch_raised(quiet.descriptor()) }));
}

/// A waker raised more often than one read clears is still cleared by one
/// clear.
#[test]
fn a_waker_is_raised_from_a_raise_until_cleared_however_often_it_was_raised() {
    let waker = Notifier::waker().unwrap();
    assert!(!readable(waker.watch()));
    for _ in 0..1_000 {
        waker.raise();
    }
    assert!(readable(waker.watch()));
    waker.clear();
    assert!(!readable(waker.watch()));
    waker.clear();
    assert!(!readable(waker.watch()));
}

/// A waker never blocks: a raise into a full waker and a clear of an empty
/// one both return, and one clear empties it.
#[test]
fn a_waker_never_blocks() {
    let waker = Notifier::waker().unwrap();
    waker.clear();
    for _ in 0..100_000 {
        waker.raise();
    }
    assert!(readable(waker.watch()));
    waker.clear();
    assert!(!readable(waker.watch()));
}

/// A wait on a raised notification descriptor ends at once, however long
/// it may wait; one with no time left ends unraised.
#[test]
fn a_wait_on_a_notification_descriptor_ends_when_it_is_raised() {
    let notifier = Notifier::new().unwrap();
    let descriptor = notifier.descriptor();
    // SAFETY (both): the notifier keeps its descriptor open for the waits.
    unsafe { wait_raised(descriptor, Duration::ZERO) }.unwrap();
    notifier.set(true);
    let (ended, outcome) = mpsc::channel();
    let waiter = std::thread::spawn(move || {
        let result = unsafe { wait_raised(descriptor, Duration::MAX) };
        ended.send(result.map_err(|error| error.kind())).unwrap();
    });
    let result = give_up::wait_for("a raised descriptor's wait to end", || {
        outcome.try_recv().ok()
    });
    waiter.join().unwrap();
    assert_eq!(result, Ok(()));
    drop(notifier);
}
