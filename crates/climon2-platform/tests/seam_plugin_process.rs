//! The plugin process start seam (#2396): what a start promises on every
//! platform. `plugin_process_unix.rs`, `plugin_process_linux.rs` and
//! `plugin_process_windows.rs` hold what a start is to each.
use climon2_platform::plugin_process;

/// A file that is not there is never a started plugin, whatever the
/// platform's reason.
#[test]
fn a_program_that_is_not_there_is_not_started() {
    let folder = tempfile::tempdir().unwrap();
    let folder = folder.path().canonicalize().unwrap();
    let missing = folder.join("climon2-transport-x");
    assert!(plugin_process::start(&missing, &folder).is_err());
}
