//! The home seam's contract suite (#155): an executable finds its install
//! layout from its own path the same way on every platform. Each case runs in
//! a child of this test binary (`support/home_child.rs`). `home_unix.rs` and
//! `home_windows.rs` hold the environment variables each platform reads.

#[path = "support/home_child.rs"]
mod home_child;

use climon2_core::layout::VersionBinary;
use climon2_platform::home;
use home_child::{as_child, child, this_binary};
use std::fs;

/// #155: an executable in a version folder finds its install layout, the
/// executable home and version around its own real path.
#[test]
fn issue155_an_executable_finds_its_layout_from_its_own_path() {
    let found = || {
        home::executable_layout(VersionBinary::Monitor).map(|layout| {
            layout.map(|layout| (layout.root().to_owned(), layout.version().to_string()))
        })
    };
    if as_child(found) {
        return;
    }
    let root = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let executable_home = root.path().canonicalize().unwrap();
    fs::create_dir(executable_home.join("1.2.3")).unwrap();
    let monitor = executable_home.join("1.2.3/climon2-monitor");
    fs::hard_link(this_binary(), &monitor).unwrap();
    let found = child(
        &monitor,
        "issue155_an_executable_finds_its_layout_from_its_own_path",
        None,
        None,
    );
    assert_eq!(found, format!("Ok(Ok(({executable_home:?}, \"1.2.3\")))"));
}

/// #155: an executable outside a version folder, such as this test binary,
/// has no install layout, and the layout rule says why.
#[test]
fn issue155_an_executable_outside_a_version_folder_has_no_layout() {
    let refusal = home::executable_layout(VersionBinary::Cli)
        .unwrap()
        .unwrap_err();
    assert_eq!(refusal.to_string(), "expected canonical climon2-cli path");
}
