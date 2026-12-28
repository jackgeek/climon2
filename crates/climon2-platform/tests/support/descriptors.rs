//! The descriptors this process holds, for a Unix test that counts what an
//! item opens and how each is set. Such a test runs in a binary whose other
//! tests open no descriptor while it counts.

use std::collections::BTreeSet;

/// Every descriptor this process holds open below 4096. A new descriptor
/// takes the lowest free number, so what a test opens lands well below.
pub fn open() -> BTreeSet<i32> {
    (0..4096)
        .filter(|&descriptor| flags(descriptor).is_some())
        .collect()
}

/// Whether `descriptor` is closed when the process runs another program.
pub fn close_on_exec(descriptor: i32) -> bool {
    flags(descriptor).unwrap() & libc::FD_CLOEXEC != 0
}

/// Whether a read or write on `descriptor` fails rather than blocks.
pub fn nonblocking(descriptor: i32) -> bool {
    // SAFETY: fcntl reads an open descriptor's status flags; no pointers.
    let status = unsafe { libc::fcntl(descriptor, libc::F_GETFL) };
    assert_ne!(status, -1, "{}", std::io::Error::last_os_error());
    status & libc::O_NONBLOCK != 0
}

/// `descriptor`'s descriptor flags, or `None` when it is not open.
fn flags(descriptor: i32) -> Option<i32> {
    // SAFETY: fcntl only asks about the number; no pointers.
    let flags = unsafe { libc::fcntl(descriptor, libc::F_GETFD) };
    (flags != -1).then_some(flags)
}
