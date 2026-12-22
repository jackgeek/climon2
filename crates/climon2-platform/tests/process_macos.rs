//! The macOS facts the `process` suites hold that no other system shares.
//! What macOS and Linux share is `process_unix.rs`.
#![cfg(target_os = "macos")]

use std::process::Command;

/// #133 / ADR 0005: a macOS daemon records its machine as the hardware UUID
/// that `ioreg` shows as `IOPlatformUUID`, and no PID namespace.
#[test]
fn macos_origin_is_the_hardware_uuid() {
    let output = Command::new("ioreg")
        .args(["-rd1", "-c", "IOPlatformExpertDevice"])
        .output()
        .unwrap();
    let text = String::from_utf8(output.stdout).unwrap();
    let uuid = text
        .lines()
        .find_map(|line| line.trim().strip_prefix("\"IOPlatformUUID\" = \""))
        .unwrap()
        .trim_end_matches('"')
        .replace('-', "")
        .to_lowercase();
    let origin = climon2_platform::origin::current().unwrap();
    assert_eq!(origin.machine_id.map(String::from), Some(uuid));
    assert_eq!(origin.pid_namespace, None);
}
