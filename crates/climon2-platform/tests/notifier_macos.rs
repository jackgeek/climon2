//! The notifier on macOS: a pipe, both of whose ends it holds, each
//! close-on-exec and nonblocking. These tests count the descriptors this
//! process holds, and only the counting test opens any.
#![cfg(target_os = "macos")]

#[path = "support/descriptors.rs"]
mod descriptors;

use climon2_platform::notifier::{Notifier, Waker};

/// A notifier counts as two descriptors against the process's limit, and a
/// waker, being one more notifier, as many.
#[test]
fn a_notifier_holds_two_descriptors() {
    assert_eq!(Notifier::DESCRIPTORS, 2);
    assert_eq!(Waker::DESCRIPTORS, 2);
}

/// A notifier and a waker each hold exactly two descriptors, the pipe's
/// ends, both close-on-exec and nonblocking; the notification descriptor
/// is one of them.
#[test]
fn a_notifier_opens_exactly_two_close_on_exec_nonblocking_descriptors() {
    let before = descriptors::open();
    let notifier = Notifier::new().unwrap();
    let opened: Vec<i32> = descriptors::open().difference(&before).copied().collect();
    assert_eq!(opened.len(), 2, "{opened:?}");
    assert!(opened.contains(&notifier.descriptor()));
    for descriptor in opened {
        assert!(descriptors::close_on_exec(descriptor));
        assert!(descriptors::nonblocking(descriptor));
    }

    let before = descriptors::open();
    let waker = Notifier::waker().unwrap();
    let opened: Vec<i32> = descriptors::open().difference(&before).copied().collect();
    assert_eq!(opened.len(), 2, "{opened:?}");
    for descriptor in opened {
        assert!(descriptors::close_on_exec(descriptor));
        assert!(descriptors::nonblocking(descriptor));
    }
    drop(waker);
}
