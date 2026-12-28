//! #339: private files and folders on Windows (ADR 0003, "Private files and
//! folders"). A new file is never created through a link or over an existing
//! name, and a managed folder that is a link, or whose owner or access is not
//! exactly the user's, is refused and left as it was.
#![cfg(windows)]
use climon2_platform::{logging, private};
use std::{
    ffi::OsStr,
    fs,
    io::{self, Read},
    os::windows::fs::{OpenOptionsExt, symlink_dir, symlink_file},
    path::Path,
    process::Command,
    time::{Duration, SystemTime},
};

#[test]
fn a_dangling_file_link_at_the_final_name_is_refused_and_nothing_appears_at_its_target() {
    let folder = tempfile::tempdir().unwrap();
    let elsewhere = tempfile::tempdir().unwrap();
    let target = elsewhere.path().join("planted.log");
    let link = folder.path().join("daemon.log");
    symlink_file(&target, &link).unwrap();

    let error = private::create_new_file(&link).unwrap_err();

    assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
    assert!(!target.exists(), "the link's target was created");
    assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
}

#[test]
fn an_existing_file_is_refused_and_kept() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("daemon.log");
    fs::write(&path, "earlier").unwrap();

    let error = private::create_new_file(&path).unwrap_err();

    assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
    assert_eq!(fs::read_to_string(&path).unwrap(), "earlier");
}

#[test]
fn a_name_holding_a_nul_is_refused_and_nothing_is_created_at_its_prefix() {
    let folder = tempfile::tempdir().unwrap();
    let mut name = folder.path().join("daemon").into_os_string();
    name.push("\0.log");

    let error = private::create_new_file(Path::new(&name)).unwrap_err();

    assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
    assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 0);
}

#[test]
fn a_created_file_carries_exactly_the_private_descriptor() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("daemon.log");

    drop(private::create_new_file(&path).unwrap());

    assert_eq!(descriptor(&path), private_descriptor(FILE));
}

/// ADR 0013, decision 4 (#1277): only the key store's new files are opened
/// with delete access, which would refuse every program that does not share
/// it.
#[test]
fn a_created_file_can_be_held_without_delete_sharing() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("daemon.log");
    let _created = private::create_private_file(&path).unwrap();

    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(0x1 | 0x2)
        .open(&path);

    assert!(held.is_ok(), "{held:?}");
}

#[test]
fn a_prepared_folder_carries_exactly_the_private_descriptor_and_preparing_again_keeps_it() {
    let parent = tempfile::tempdir().unwrap();
    let folder = parent.path().join("logs");

    prepare(&folder);
    prepare(&folder);

    assert_eq!(descriptor(&folder), private_descriptor(FOLDER));
}

#[test]
fn a_folder_whose_parent_is_missing_is_not_prepared() {
    let parent = tempfile::tempdir().unwrap();
    let folder = parent.path().join("missing").join("logs");

    let error = private::private_directory(&folder).unwrap_err();

    assert_eq!(error.kind(), io::ErrorKind::NotFound);
    assert!(!parent.path().join("missing").exists());
}

#[test]
fn a_folder_with_the_inherited_descriptor_is_refused_and_left_unrepaired() {
    let parent = tempfile::tempdir().unwrap();
    let folder = parent.path().join("logs");
    fs::create_dir(&folder).unwrap();
    let inherited = descriptor(&folder);

    let error = private::private_directory(&folder).unwrap_err();

    assert_unsafe(&error, &folder, "not exactly the private owner and DACL");
    assert_eq!(descriptor(&folder), inherited);
}

#[test]
fn a_folder_with_an_extra_ace_is_refused_and_left_unrepaired() {
    let parent = tempfile::tempdir().unwrap();
    let folder = parent.path().join("logs");
    prepare(&folder);
    let granted = Command::new("icacls.exe")
        .arg(&folder)
        .args(["/grant", "*S-1-1-0:(R)"])
        .output()
        .unwrap();
    assert!(granted.status.success(), "{granted:?}");
    let widened = descriptor(&folder);

    let error = private::private_directory(&folder).unwrap_err();

    assert_unsafe(&error, &folder, "not exactly the private owner and DACL");
    assert_eq!(descriptor(&folder), widened);
}

#[test]
fn a_file_standing_in_for_a_folder_is_refused() {
    let parent = tempfile::tempdir().unwrap();
    let folder = parent.path().join("logs");
    fs::write(&folder, "").unwrap();

    let error = private::private_directory(&folder).unwrap_err();

    assert_unsafe(&error, &folder, "not a plain directory");
}

#[test]
fn a_junction_or_directory_link_standing_in_for_a_folder_is_refused() {
    let parent = tempfile::tempdir().unwrap();
    let target = parent.path().join("target");
    prepare(&target);
    for (name, link) in [
        ("junction", junction as fn(&Path, &Path)),
        ("link", directory_link),
    ] {
        let folder = parent.path().join(name);
        link(&target, &folder);

        let error = private::private_directory(&folder).unwrap_err();

        assert_unsafe(&error, &folder, "not a plain directory");
    }
}

/// A plain file opens to read, with what it holds.
#[test]
fn a_plain_file_is_opened_and_read() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("owner");
    fs::write(&path, "contents").unwrap();

    let mut contents = String::new();
    private::open_plain_file(&path)
        .unwrap()
        .read_to_string(&mut contents)
        .unwrap();

    assert_eq!(contents, "contents");
}

/// The name itself is opened, so a file link is seen as the link it is and
/// refused, whatever it points at; its target is never read.
#[test]
fn a_file_link_is_refused_as_not_a_plain_file_whether_its_target_exists_or_not() {
    let folder = tempfile::tempdir().unwrap();
    let elsewhere = tempfile::tempdir().unwrap();
    let target = elsewhere.path().join("owner");
    fs::write(&target, "contents").unwrap();
    for (name, target) in [
        ("to-a-file", target.clone()),
        ("dangling", elsewhere.path().join("absent")),
    ] {
        let link = folder.path().join(name);
        symlink_file(&target, &link).unwrap();

        let error = private::open_plain_file(&link).unwrap_err();

        assert_not_plain(&error, &link);
        assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
    }
    assert_eq!(fs::read_to_string(&target).unwrap(), "contents");
    assert!(!elsewhere.path().join("absent").exists());
}

/// A folder, and a junction or a directory link to one, never opens as a
/// file.
#[test]
fn a_folder_or_a_link_to_one_is_not_opened_as_a_plain_file() {
    let parent = tempfile::tempdir().unwrap();
    let target = parent.path().join("target");
    prepare(&target);
    let by_junction = parent.path().join("junction");
    junction(&target, &by_junction);
    let by_link = parent.path().join("link");
    directory_link(&target, &by_link);

    for folder in [&target, &by_junction, &by_link] {
        let opened = private::open_plain_file(folder);

        assert!(opened.is_err(), "{} opened", folder.display());
    }
}

/// A name with nothing at it is not found, and nothing is created there.
#[test]
fn a_missing_file_is_not_found_and_not_created() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("owner");

    let error = private::open_plain_file(&path).unwrap_err();

    assert_eq!(error.kind(), io::ErrorKind::NotFound);
    assert!(!path.exists());
}

#[test]
fn a_general_log_is_a_private_file_in_private_folders() {
    let home = tempfile::tempdir().unwrap();

    let log = logging::LogFile::general(home.path()).unwrap();

    let folder = private_descriptor(FOLDER);
    assert_eq!(descriptor(&home.path().join("logs")), folder);
    assert_eq!(
        descriptor(&home.path().join("logs").join("general")),
        folder
    );
    assert_eq!(descriptor(log.path()), private_descriptor(FILE));
}

#[test]
fn a_junction_or_directory_link_standing_in_for_logs_is_refused_and_pruning_leaves_its_target_alone()
 {
    let elsewhere = tempfile::tempdir().unwrap();
    let general = elsewhere.path().join("general");
    fs::create_dir(&general).unwrap();
    let old = general.join("20000101T000000Z-1.log");
    fs::write(&old, "kept").unwrap();
    let modified = SystemTime::UNIX_EPOCH + Duration::from_secs(MODIFIED);
    fs::File::options()
        .write(true)
        .open(&old)
        .unwrap()
        .set_modified(modified)
        .unwrap();
    for link in [junction as fn(&Path, &Path), directory_link] {
        let home = tempfile::tempdir().unwrap();
        let logs = home.path().join("logs");
        link(elsewhere.path(), &logs);

        let error = logging::LogFile::general(home.path()).err().unwrap();
        logging::prune(home.path(), long_after());

        assert_unsafe(&error, &logs, "not a plain directory");
        assert_eq!(fs::read_to_string(&old).unwrap(), "kept");
        assert_eq!(fs::read_dir(&general).unwrap().count(), 1);
    }
}

/// When the old log of the pruning test was last written: 1 January 2000.
const MODIFIED: u64 = 946_684_800;
/// A time of pruning ten years after [`MODIFIED`], by when a log is old.
fn long_after() -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(MODIFIED + 315_360_000)
}

/// Prepares `folder`, which must succeed; a refusal shows what was found.
fn prepare(folder: &Path) {
    if let Err(error) = private::private_directory(folder) {
        panic!(
            "{error}; found {}, expected {}",
            descriptor(folder),
            private_descriptor(FOLDER)
        );
    }
}

fn assert_not_plain(error: &io::Error, path: &Path) {
    assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    assert_eq!(
        error.to_string(),
        format!("{} is not a plain file", path.display())
    );
}

fn assert_unsafe(error: &io::Error, folder: &Path, problem: &str) {
    assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
    assert_eq!(
        error.to_string(),
        format!("unsafe runtime directory {}: {problem}", folder.display())
    );
}

/// Makes `link` a junction to `target`; junctions need no privilege.
fn junction(target: &Path, link: &Path) {
    let made = Command::new("cmd.exe")
        .args(["/D", "/C", "mklink", "/J"])
        .args([link, target])
        .output()
        .unwrap();
    assert!(made.status.success(), "{made:?}");
}

/// Makes `link` a directory symbolic link to `target`.
fn directory_link(target: &Path, link: &Path) {
    symlink_dir(target, link).unwrap();
}

/// A file's ACE has no inheritance flags.
const FILE: &str = "";
/// A folder's ACE is inherited by objects and containers created in it.
const FOLDER: &str = "OICI";

/// The private descriptor, owned by the current user with one ACE granting
/// that user full control, as .NET writes it in SDDL: the form `Get-Acl`
/// uses, which spells a well-known SID such as the built-in Administrator's
/// by its alias.
fn private_descriptor(ace_flags: &str) -> String {
    powershell(
        "$user = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value;          $sddl = \"O:${user}D:P(A;$env:CLIMON2_ACE_FLAGS;FA;;;$user)\";          [Security.AccessControl.RawSecurityDescriptor]::new($sddl).GetSddlForm('Owner, Access')",
        &[("CLIMON2_ACE_FLAGS", OsStr::new(ace_flags))],
    )
}

/// The owner and DACL of `path` in SDDL, as `Get-Acl` reads them.
fn descriptor(path: &Path) -> String {
    powershell(
        "(Get-Acl -LiteralPath $env:CLIMON2_ACL_PATH).GetSecurityDescriptorSddlForm('Owner, Access')",
        &[("CLIMON2_ACL_PATH", path.as_os_str())],
    )
}

fn powershell(script: &str, environment: &[(&str, &OsStr)]) -> String {
    let output = Command::new("powershell.exe")
        .args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            script,
        ])
        // A PowerShell 7 parent's module path would load its own modules here.
        .env_remove("PSModulePath")
        .envs(environment.iter().copied())
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}
