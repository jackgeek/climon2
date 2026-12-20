//! The notifier on Linux: one `eventfd`, close-on-exec and nonblocking.
//! These tests count the descriptors this process holds, and only the
//! counting test opens any.
#![cfg(target_os = "linux")]

#[path = "support/descriptors.rs"]
mod descriptors;

use climon2_platform::notifier::{Notifier, Waker};

/// A notifier counts as one descriptor against the process's limit.
#[test]
fn a_notifier_holds_one_descriptor() {
    assert_eq!(Notifier::DESCRIPTORS, 1);
    assert_eq!(Waker::DESCRIPTORS, 1);
}

/// A notifier and a waker each hold exactly one descriptor, its own
/// notification descriptor, close-on-exec and nonblocking.
#[test]
fn a_notifier_opens_exactly_one_close_on_exec_nonblocking_descriptor() {
    let before = descriptors::open();
    let notifier = Notifier::new().unwrap();
    let opened: Vec<i32> = descriptors::open().difference(&before).copied().collect();
    assert_eq!(opened, [notifier.descriptor()]);
    assert!(descriptors::close_on_exec(notifier.descriptor()));
    assert!(descriptors::nonblocking(notifier.descriptor()));

    let before = descriptors::open();
    let waker = Notifier::waker().unwrap();
    let opened: Vec<i32> = descriptors::open().difference(&before).copied().collect();
    assert_eq!(opened.len(), 1);
    assert!(descriptors::close_on_exec(opened[0]));
    assert!(descriptors::nonblocking(opened[0]));
    drop(waker);
}
