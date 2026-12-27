//! The private seam's contract suite (ADR 0003, "Private files and
//! folders"): what a caller is promised on every platform. A new file is
//! created only where nothing is, never through a link; a managed folder is
//! created private or else must already be private, and is never repaired;
//! a file is read only when the name itself is a plain file.
//! `private_unix.rs` and `private_windows.rs` hold what "private" is on
//! each platform, and every refusal only one of them can set up.

#[path = "support/key_files.rs"]
mod key_files;

use climon2_platform::private;
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::Path,
};

/// A way to create a file.
type Creation = fn(&Path) -> io::Result<File>;

/// Both ways to create a file, by name.
const CREATIONS: [(&str, Creation); 2] = [
    ("create_new_file", private::create_new_file),
    ("create_private_file", private::create_private_file),
];

#[test]
fn a_new_file_is_created_empty_for_writing_where_nothing_was() {
    for (name, create) in CREATIONS {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("new");

        let mut file = create(&path).unwrap();
        file.write_all(b"written").unwrap();
        drop(file);

        assert_eq!(fs::read(&path).unwrap(), b"written", "{name}");
    }
}

#[test]
fn a_private_file_is_owner_only() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("new");

    drop(private::create_private_file(&path).unwrap());

    key_files::assert_owner_only_file(&path);
}

#[test]
fn an_existing_file_is_never_replaced_or_opened_by_a_creation() {
    for (name, create) in CREATIONS {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("existing");
        fs::write(&path, b"earlier").unwrap();

        let error = create(&path).unwrap_err();

        assert_eq!(error.kind(), io::ErrorKind::AlreadyExists, "{name}");
        assert_eq!(fs::read(&path).unwrap(), b"earlier", "{name}");
    }
}

#[test]
fn a_dangling_link_at_a_new_files_name_is_refused_and_nothing_appears_at_its_target() {
    for (name, create) in CREATIONS {
        let folder = tempfile::tempdir().unwrap();
        let elsewhere = tempfile::tempdir().unwrap();
        let target = elsewhere.path().join("planted");
        let link = folder.path().join("new");
        key_files::file_link(&target, &link);

        let error = create(&link).unwrap_err();

        assert_eq!(error.kind(), io::ErrorKind::AlreadyExists, "{name}");
        assert!(!target.exists(), "{name}: the link's target was created");
        assert!(fs::symlink_metadata(&link).unwrap().is_symlink(), "{name}");
    }
}

#[test]
fn a_file_in_a_missing_folder_is_not_created_and_neither_is_the_folder() {
    for (name, create) in CREATIONS {
        let folder = tempfile::tempdir().unwrap();
        let missing = folder.path().join("missing");

        let error = create(&missing.join("new")).unwrap_err();

        assert_eq!(error.kind(), io::ErrorKind::NotFound, "{name}");
        assert!(!missing.exists(), "{name}");
    }
}

#[test]
fn a_missing_folder_is_created_owner_only_and_passes_again_as_it_is() {
    let parent = tempfile::tempdir().unwrap();
    let folder = parent.path().join("managed");

    private::private_directory(&folder).unwrap();
    let created = key_files::access(&folder);
    private::private_directory(&folder).unwrap();

    key_files::assert_owner_only_folder(&folder);
    assert_eq!(key_files::access(&folder), created);
}

#[test]
fn a_folder_whose_parent_is_missing_is_refused_and_the_parent_is_not_created() {
    let parent = tempfile::tempdir().unwrap();
    let folder = parent.path().join("missing").join("managed");

    let error = private::private_directory(&folder).unwrap_err();

    assert_eq!(error.kind(), io::ErrorKind::NotFound);
    assert!(!parent.path().join("missing").exists());
}

#[test]
fn a_folder_others_could_use_is_refused_as_unsafe_and_never_repaired() {
    let parent = tempfile::tempdir().unwrap();
    let folder = parent.path().join("managed");
    private::private_directory(&folder).unwrap();
    key_files::expose_folder(&folder);
    let exposed = key_files::access(&folder);

    let error = private::private_directory(&folder).unwrap_err();

    assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
    assert_eq!(
        error.to_string(),
        format!(
            "unsafe runtime directory {}: {}",
            folder.display(),
            key_files::LOOSE
        )
    );
    assert_eq!(key_files::access(&folder), exposed);
}

#[test]
fn a_file_standing_in_for_a_folder_is_refused_as_unsafe_and_kept() {
    let parent = tempfile::tempdir().unwrap();
    let folder = parent.path().join("managed");
    fs::write(&folder, b"kept").unwrap();

    let error = private::private_directory(&folder).unwrap_err();

    assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
    let text = error.to_string();
    let named = format!("unsafe runtime directory {}: not a ", folder.display());
    assert!(text.starts_with(&named), "{text}");
    assert_eq!(fs::read(&folder).unwrap(), b"kept");
}

#[test]
fn a_plain_file_is_opened_and_read() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("record");
    fs::write(&path, b"contents").unwrap();

    let mut contents = Vec::new();
    private::open_plain_file(&path)
        .unwrap()
        .read_to_end(&mut contents)
        .unwrap();

    assert_eq!(contents, b"contents");
}

#[test]
fn a_missing_file_is_not_found_and_not_created() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("record");

    let error = private::open_plain_file(&path).unwrap_err();

    assert_eq!(error.kind(), io::ErrorKind::NotFound);
    assert!(!path.exists());
}

#[test]
fn a_link_to_a_plain_file_is_never_opened_for_its_target() {
    let folder = tempfile::tempdir().unwrap();
    let elsewhere = tempfile::tempdir().unwrap();
    let target = elsewhere.path().join("record");
    fs::write(&target, b"contents").unwrap();
    let link = folder.path().join("record");
    key_files::file_link(&target, &link);

    let opened = private::open_plain_file(&link);

    assert!(opened.is_err(), "the link was followed");
    assert_eq!(fs::read(&target).unwrap(), b"contents");
}

#[test]
fn a_folder_is_not_opened_as_a_plain_file() {
    let folder = tempfile::tempdir().unwrap();

    let opened = private::open_plain_file(folder.path());

    assert!(opened.is_err(), "a folder opened as a plain file");
}

/// #1434: a file that only climon2 writes is read while only its user can
/// reach it and its folder.
#[test]
fn a_private_file_in_a_private_folder_is_opened_and_read() {
    let folder = key_files::private_tempdir();
    let path = folder.path().join("kept");
    key_files::owner_only_file(&path, b"contents");

    let mut contents = Vec::new();
    private::open_private_file(&path)
        .unwrap()
        .read_to_end(&mut contents)
        .unwrap();

    assert_eq!(contents, b"contents");
}

/// #1434: one whose access was changed, in any way that lets another in or
/// gives it to another, is refused by its name and left as it is.
#[test]
fn a_private_file_whose_access_was_changed_is_refused_by_name_and_never_repaired() {
    for (change, expose) in key_files::exposures() {
        let folder = key_files::private_tempdir();
        let path = folder.path().join("kept");
        key_files::owner_only_file(&path, b"contents");
        expose(&path);
        let exposed = key_files::access(&path);

        let error = private::open_private_file(&path).unwrap_err();

        assert_eq!(error.kind(), io::ErrorKind::InvalidData, "{change}");
        assert_eq!(
            error.to_string(),
            format!("{} is not private to its user", path.display()),
            "{change}"
        );
        assert_eq!(key_files::access(&path), exposed, "{change}");
        assert_eq!(fs::read(&path).unwrap(), b"contents", "{change}");
    }
}

/// #1434: a private file is not opened in a folder that others could use,
/// and a folder that is there is held to the same rule by itself.
#[test]
fn a_private_file_in_a_folder_others_could_use_is_refused_and_the_folder_kept() {
    let folder = key_files::private_tempdir();
    let path = folder.path().join("kept");
    key_files::owner_only_file(&path, b"contents");
    private::require_private_directory(folder.path()).unwrap();
    key_files::expose_folder(folder.path());
    let exposed = key_files::access(folder.path());

    for error in [
        private::open_private_file(&path).unwrap_err(),
        private::require_private_directory(folder.path()).unwrap_err(),
    ] {
        assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
        assert_eq!(
            error.to_string(),
            format!(
                "unsafe runtime directory {}: {}",
                folder.path().display(),
                key_files::LOOSE
            )
        );
    }
    assert_eq!(key_files::access(folder.path()), exposed);
}

/// #1434: what is missing is not found, and nothing is made by looking.
#[test]
fn a_missing_private_file_or_folder_is_not_found_and_not_made() {
    let folder = key_files::private_tempdir();
    let missing = folder.path().join("missing");

    for error in [
        private::open_private_file(&missing).unwrap_err(),
        private::open_private_file(&missing.join("kept")).unwrap_err(),
        private::require_private_directory(&missing).unwrap_err(),
    ] {
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
    }
    assert!(!missing.exists());
}

/// #1434: a link at the name is refused, though it leads to a private file.
#[test]
fn a_link_to_a_private_file_is_not_opened_as_one() {
    let folder = key_files::private_tempdir();
    let target = folder.path().join("target");
    key_files::owner_only_file(&target, b"contents");
    let link = folder.path().join("kept");
    key_files::file_link(&target, &link);

    assert!(private::open_private_file(&link).is_err());
    assert_eq!(fs::read(&target).unwrap(), b"contents");
}
