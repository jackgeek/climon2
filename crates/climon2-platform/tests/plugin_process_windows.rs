//! The plugin process start on Windows (#2396): it has no form yet
//! (#2441), so no plugin is started there.
#![cfg(windows)]

use climon2_platform::plugin_process;
use std::io::ErrorKind;

#[test]
fn no_plugin_is_started_for_want_of_a_start() {
    let folder = tempfile::tempdir().unwrap();
    let program = folder.path().join("climon2-transport-x.exe");
    std::fs::write(&program, "never run").unwrap();
    let error = plugin_process::start(&program, folder.path())
        .err()
        .unwrap();
    assert_eq!(error.kind(), ErrorKind::Unsupported);
    let error = plugin_process::start_by_hand(&program, folder.path()).err();
    assert_eq!(error.unwrap().kind(), ErrorKind::Unsupported);
    const { assert!(!plugin_process::ENDS_WITH_HOST) };
}
