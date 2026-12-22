//! Whether climon2 serves on loopback on this system yet.
#![cfg(unix)]

use climon2_platform::loopback::served;

/// The web monitor runs on macOS and Linux.
#[test]
fn climon2_says_whether_it_serves_on_loopback() {
    assert!(served());
}
