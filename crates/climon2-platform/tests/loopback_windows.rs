//! Whether climon2 serves on loopback on this system yet.
#![cfg(windows)]

use climon2_platform::loopback::served;

/// Until #1433 climon2 serves nothing on loopback on Windows.
#[test]
fn climon2_says_whether_it_serves_on_loopback() {
    assert!(!served());
}
