//! Private files and folders on Unix (ADR 0003, "Private files and
//! folders"; #18, #311, #312): a file's and a folder's privacy is its mode
//! and its owner, a name is never opened through a symlink, and a folder
//! anyone else could use is refused and left as it was. `seam_private.rs`
//! holds what every platform promises.
#![cfg(unix)]

use climon2_platform::{private, runtime};
use std::{
    ffi::CString,
    fs,
    io::{self, Read},
    os::unix::{
        ffi::OsStrExt,
        fs::{MetadataExt, PermissionsExt, symlink},
    },
    path::Path,
};

#[path = "support/user.rs"]
mod user;

fn directory() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix(".rt")
        .tempdir_in(runtime::temp_root())
        .unwrap()
}

#[test]
fn issue18_private_directory_refuses_symlink_file_and_permissive_mode_without_repair() {
    let root = directory();
    let private = root.path().join("private");
    private::private_directory(&private).unwrap();
    assert_eq!(
        fs::metadata(&private).unwrap().permissions().mode() & 0o777,
        0o700
    );
    private::private_directory(&private).unwrap();
    fs::set_permissions(&private, fs::Permissions::from_mode(0o750)).unwrap();
    assert!(private::private_directory(&private).is_err());
    assert_eq!(
        fs::metadata(&private).unwrap().permissions().mode() & 0o777,
        0o750
    );
    let link = root.path().join("link");
    std::os::unix::fs::symlink(&private, &link).unwrap();
    assert!(private::private_directory(&link).is_err());
    let file = root.path().join("file");
    fs::write(&file, b"").unwrap();
    assert!(private::private_directory(&file).is_err());
}

#[test]
fn issue18_private_directory_refuses_existing_root_owned_directory_without_repair() {
    let path = std::path::Path::new("/usr");
    let before = fs::symlink_metadata(path).unwrap();
    assert!(before.is_dir());
    assert_eq!(before.uid(), 0);
    assert_ne!(before.uid(), user::effective_uid());

    let error = private::private_directory(path).unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::PermissionDenied);
    assert!(error.to_string().contains("wrong owner"));

    let after = fs::symlink_metadata(path).unwrap();
    assert_eq!(
        (
            after.dev(),
            after.ino(),
            after.uid(),
            after.gid(),
            after.mode()
        ),
        (
            before.dev(),
            before.ino(),
            before.uid(),
            before.gid(),
            before.mode()
        )
    );
}

/// #311: session metadata is published through a file only its user can
/// use, created fresh and never through a symlink.
#[test]
fn issue311_a_private_file_is_new_owner_only_and_never_a_symlink() {
    let directory = directory();
    let path = directory.path().join("metadata.publishing");
    let file = private::create_private_file(&path).unwrap();
    assert_eq!(file.metadata().unwrap().permissions().mode() & 0o777, 0o600);
    assert_eq!(
        private::create_private_file(&path).unwrap_err().kind(),
        std::io::ErrorKind::AlreadyExists
    );
    let link = directory.path().join("link");
    std::os::unix::fs::symlink(directory.path().join("absent"), &link).unwrap();
    assert!(private::create_private_file(&link).is_err());
    assert!(!directory.path().join("absent").exists());
}

/// #312: a new file is created with the umask applied, unlike a private
/// file, and never over an existing file.
#[test]
fn issue312_a_new_file_keeps_the_umask_and_never_replaces_a_file() {
    let directory = directory();
    let path = directory.path().join("instance.log");
    let file = private::create_new_file(&path).unwrap();
    assert_eq!(file.metadata().unwrap().permissions().mode() & 0o077, 0);
    assert_eq!(
        private::create_new_file(&path).unwrap_err().kind(),
        std::io::ErrorKind::AlreadyExists
    );
}

fn assert_unsafe(error: &io::Error, folder: &Path, problem: &str) {
    assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
    assert_eq!(
        error.to_string(),
        format!("unsafe runtime directory {}: {problem}", folder.display())
    );
}

fn mode(path: &Path) -> u32 {
    fs::symlink_metadata(path).unwrap().permissions().mode() & 0o7777
}

/// A FIFO at `path`, which blocks whoever opens it to read and waits.
fn fifo(path: &Path) {
    let name = CString::new(path.as_os_str().as_bytes()).unwrap();
    // SAFETY: the name is NUL-terminated and outlives the call.
    assert_eq!(unsafe { libc::mkfifo(name.as_ptr(), 0o600) }, 0);
}

/// Each way a folder can be open to its group or to others is refused by
/// name, and the folder keeps the mode it had.
#[test]
fn a_folder_with_any_group_or_other_permission_is_refused_and_left_as_it_was() {
    let root = directory();
    for loose in [0o740, 0o720, 0o710, 0o704, 0o702, 0o701] {
        let folder = root.path().join(format!("{loose:o}"));
        private::private_directory(&folder).unwrap();
        fs::set_permissions(&folder, fs::Permissions::from_mode(loose)).unwrap();

        let error = private::private_directory(&folder).unwrap_err();

        assert_unsafe(&error, &folder, "group or other permissions");
        assert_eq!(mode(&folder), loose);
    }
}

/// A folder the user has taken their own access from is still private: only
/// what others may do is judged.
#[test]
fn a_folder_with_no_group_or_other_permission_is_private_whatever_the_users_own() {
    let root = directory();
    let folder = root.path().join("private");
    private::private_directory(&folder).unwrap();
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o500)).unwrap();

    private::private_directory(&folder).unwrap();

    assert_eq!(mode(&folder), 0o500);
}

/// A symlink to a private folder, a file and a FIFO are each not a real
/// directory, and none is replaced.
#[test]
fn a_link_a_file_or_a_fifo_standing_in_for_a_folder_is_refused_as_no_real_directory() {
    let root = directory();
    let target = root.path().join("target");
    private::private_directory(&target).unwrap();
    let link = root.path().join("link");
    symlink(&target, &link).unwrap();
    let file = root.path().join("file");
    fs::write(&file, b"kept").unwrap();
    let pipe = root.path().join("pipe");
    fifo(&pipe);

    for stand_in in [&link, &file, &pipe] {
        let error = private::private_directory(stand_in).unwrap_err();
        assert_unsafe(&error, stand_in, "not a real directory");
    }

    assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
    assert_eq!(fs::read(&file).unwrap(), b"kept");
}

/// A dangling symlink at a folder's name is not followed: nothing is
/// created at its target.
#[test]
fn a_dangling_link_standing_in_for_a_folder_is_refused_and_its_target_is_not_created() {
    let root = directory();
    let target = root.path().join("absent");
    let link = root.path().join("link");
    symlink(&target, &link).unwrap();

    let error = private::private_directory(&link).unwrap_err();

    assert_unsafe(&error, &link, "not a real directory");
    assert!(!target.exists());
}

/// The file is opened as the name itself: a symlink to a plain file is
/// refused by the system (`ELOOP`), whatever it points at.
#[test]
fn a_link_to_a_plain_file_is_not_opened() {
    let root = directory();
    let target = root.path().join("target");
    fs::write(&target, b"secret").unwrap();
    let link = root.path().join("link");
    symlink(&target, &link).unwrap();

    let error = private::open_plain_file(&link).unwrap_err();

    assert_eq!(error.raw_os_error(), Some(libc::ELOOP));
}

/// A folder opens for reading on Unix, so it is refused by what it is.
#[test]
fn a_folder_is_refused_as_not_a_plain_file() {
    let root = directory();

    let error = private::open_plain_file(root.path()).unwrap_err();

    assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    assert_eq!(
        error.to_string(),
        format!("{} is not a plain file", root.path().display())
    );
}

/// A FIFO nobody writes would hold a reader for ever: it is opened without
/// waiting and refused by what it is, never read.
#[test]
fn a_fifo_is_refused_as_not_a_plain_file_without_waiting_for_a_writer() {
    let root = directory();
    let pipe = root.path().join("pipe");
    fifo(&pipe);

    let error = private::open_plain_file(&pipe).unwrap_err();

    assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    assert_eq!(
        error.to_string(),
        format!("{} is not a plain file", pipe.display())
    );
}

/// A plain file is opened to read, and only to read.
#[test]
fn a_plain_file_is_opened_to_read_only() {
    use std::io::Write;
    let root = directory();
    let path = root.path().join("record");
    fs::write(&path, b"contents").unwrap();

    let mut file = private::open_plain_file(&path).unwrap();

    let mut contents = Vec::new();
    file.read_to_end(&mut contents).unwrap();
    assert_eq!(contents, b"contents");
    assert!(file.write_all(b"more").is_err());
}

/// A new file is opened to write and not to read, with every permission
/// bit but the user's read and write off.
#[test]
fn a_new_file_is_write_only_and_at_most_owner_read_write() {
    use std::io::Write;
    let root = directory();
    for create in [private::create_new_file, private::create_private_file] {
        let path = root.path().join("new");

        let mut file = create(&path).unwrap();

        file.write_all(b"written").unwrap();
        assert!(file.read_to_end(&mut Vec::new()).is_err());
        assert_eq!(mode(&path) & !0o600, 0, "{:o}", mode(&path));
        assert_eq!(fs::read(&path).unwrap(), b"written");
        fs::remove_file(&path).unwrap();
    }
}

/// A symlink at a new file's name is refused even when its target exists,
/// and the target is left as it was.
#[test]
fn a_link_to_an_existing_file_at_a_new_files_name_is_refused_and_the_file_kept() {
    let root = directory();
    let target = root.path().join("target");
    fs::write(&target, b"kept").unwrap();
    let link = root.path().join("link");
    symlink(&target, &link).unwrap();

    for create in [private::create_new_file, private::create_private_file] {
        let error = create(&link).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
    }

    assert_eq!(fs::read(&target).unwrap(), b"kept");
    assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
}
