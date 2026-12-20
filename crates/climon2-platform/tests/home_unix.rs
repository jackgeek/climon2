//! #155, #313: how a climon2 executable on Unix finds its climon2 home and
//! its default executable home from `HOME` and `CLIMON2_HOME`. Each case runs
//! in a child of this test binary (`support/home_child.rs`). `seam_home.rs`
//! holds what every platform shares; `home_windows.rs` the Windows names.
#![cfg(unix)]

#[path = "support/home_child.rs"]
mod home_child;

use climon2_platform::home;
use home_child::{as_child, child, this_binary};
use std::{ffi::OsStr, fs, path::Path};

/// #155: `CLIMON2_HOME` names the climon2 home, whatever `HOME` is; without
/// it, the home is `.climon2` in `HOME`. The home must be absolute, so a
/// relative override or a missing `HOME` is refused. Nothing is created.
/// `home_windows.rs` holds the Windows contract.
#[test]
fn issue155_the_environment_names_the_climon2_home() {
    let found = || home::named().map(|layout| layout.root().to_owned());
    if as_child(found) {
        return;
    }
    let test = "issue155_the_environment_names_the_climon2_home";
    let named = |user: Option<&str>, climon2: Option<&str>| {
        child(
            &this_binary(),
            test,
            user.map(OsStr::new),
            climon2.map(OsStr::new),
        )
    };
    assert_eq!(
        named(Some("/user"), Some("/custom home")),
        r#"Ok("/custom home")"#
    );
    assert_eq!(named(Some("/user"), None), r#"Ok("/user/.climon2")"#);
    let refused = r#"Err(Custom { kind: Other, error: ContractError("path must be nonempty and absolute") })"#;
    assert_eq!(named(Some("/user"), Some("relative")), refused);
    assert_eq!(named(Some("/user"), Some("")), refused);
    assert_eq!(named(None, None), refused);
    assert!(!Path::new("/user/.climon2").exists());
}

/// #313: without `--dir`, an installer's executable home is
/// `.local/share/climon2` in `HOME`, which must be absolute. `CLIMON2_HOME`
/// does not move it. Nothing is created.
/// `home_windows.rs` holds the Windows contract.
#[test]
fn issue313_the_environment_names_the_default_executable_home() {
    if as_child(home::default_executable_home) {
        return;
    }
    let test = "issue313_the_environment_names_the_default_executable_home";
    let named = |user: Option<&str>| {
        child(
            &this_binary(),
            test,
            user.map(OsStr::new),
            Some(OsStr::new("/custom home")),
        )
    };
    assert_eq!(named(Some("/user")), r#"Ok("/user/.local/share/climon2")"#);
    let refused =
        r#"Err(Custom { kind: InvalidInput, error: "HOME must name an absolute directory" })"#;
    assert_eq!(named(Some("relative")), refused);
    assert_eq!(named(Some("")), refused);
    assert_eq!(named(None), refused);
    assert!(!Path::new("/user/.local").exists());
}

/// #155: the canonical climon2 home is created when missing, and is the real
/// path of the named home: symbolic links in it are resolved. Unix only:
/// a symlink needs a privilege on Windows.
#[test]
fn issue155_the_canonical_climon2_home_is_created_and_resolved() {
    if as_child(home::canonical) {
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let real = root.path().canonicalize().unwrap().join("real");
    fs::create_dir(&real).unwrap();
    std::os::unix::fs::symlink(&real, root.path().join("link")).unwrap();
    let found = child(
        &this_binary(),
        "issue155_the_canonical_climon2_home_is_created_and_resolved",
        Some(root.path().join("link").as_os_str()),
        None,
    );
    let expected = real.join(".climon2");
    assert_eq!(found, format!("Ok({expected:?})"));
    assert!(expected.is_dir());
}
