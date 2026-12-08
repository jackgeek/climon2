//! Spec #488, WLNK-01 and WLNK-02 (Contract; ADR 0013): `links/` and its key
//! files on Windows. A `links/` without exactly the private descriptor, or
//! that is a junction, is refused and left as it was. A key file that is a
//! link, a folder, someone else's, reachable by others or empty is damage. A
//! replace goes through while climon2 reads the file, and fails, after a
//! bounded retry, while another program holds it without delete sharing. A
//! read while another program holds the file without read sharing is
//! unreadable after the same retry, and never damage (#778, items 1 and 2).
#![cfg(windows)]

#[path = "support/key_files.rs"]
mod key_files;

use climon2_core::pairing::unreadable;
use climon2_platform::key_storage::KeyStore;
use key_files::{
    LOOSE, access, exposures, file_link, hand_made_file, owner_only_file, owner_only_folder,
};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read},
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

const IDENTITY: &str = "relay-identity.json";
const SHARE_READ: u32 = 0x1;
const SHARE_WRITE: u32 = 0x2;
const SHARE_DELETE: u32 = 0x4;

fn links() -> (tempfile::TempDir, PathBuf, KeyStore) {
    let home = tempfile::tempdir().expect("a climon2 home");
    let folder = home.path().join("links");
    let store = KeyStore::open(&folder).expect("the links folder opens");
    (home, folder, store)
}

fn names(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(folder)
        .expect("the folder lists")
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

fn assert_refused(folder: &Path, problem: &str) {
    let before = access(folder);
    let listed = names(folder);

    let error = KeyStore::open(folder).expect_err("the folder is refused");

    assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
    assert_eq!(
        error.to_string(),
        format!("unsafe runtime directory {}: {problem}", folder.display())
    );
    assert_eq!(access(folder), before, "the folder was changed");
    assert_eq!(names(folder), listed, "something was written in it");
}

fn icacls(path: &Path, arguments: &[&str]) {
    let output = Command::new("icacls.exe")
        .arg(path)
        .args(arguments)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
}

const NOT_PRIVATE: &str = "not exactly the private owner and DACL";

/// WLNK-01: the descriptor it would inherit from climon2 home.
#[test]
fn wlnk01_a_links_folder_with_the_inherited_descriptor_is_refused_and_left_alone() {
    let home = tempfile::tempdir().unwrap();
    let folder = home.path().join("links");
    fs::create_dir(&folder).unwrap();
    hand_made_file(&folder.join(IDENTITY), b"secret key");

    assert_refused(&folder, NOT_PRIVATE);
}

/// WLNK-01: an extra access-control entry on the private descriptor.
#[test]
fn wlnk01_a_links_folder_with_an_extra_entry_is_refused_and_left_alone() {
    let home = tempfile::tempdir().unwrap();
    let folder = home.path().join("links");
    owner_only_folder(&folder);
    icacls(&folder, &["/grant", "*S-1-5-32-545:(OI)(CI)R"]);

    assert_refused(&folder, NOT_PRIVATE);
}

/// WLNK-01: `BUILTIN\Administrators` as its owner.
#[test]
fn wlnk01_a_links_folder_administrators_own_is_refused_and_left_alone() {
    let home = tempfile::tempdir().unwrap();
    let folder = home.path().join("links");
    owner_only_folder(&folder);
    icacls(&folder, &["/setowner", "*S-1-5-32-544"]);

    assert_refused(&folder, NOT_PRIVATE);
}

/// WLNK-01: a junction where `links/` belongs, even to a private folder.
#[test]
fn wlnk01_a_links_junction_is_refused_and_its_target_left_alone() {
    let home = tempfile::tempdir().unwrap();
    let target = home.path().join("elsewhere");
    owner_only_folder(&target);
    owner_only_file(&target.join(IDENTITY), b"secret key");
    let folder = home.path().join("links");
    let made = Command::new("cmd.exe")
        .args(["/D", "/C", "mklink", "/J"])
        .args([&folder, &target])
        .output()
        .unwrap();
    assert!(made.status.success(), "{made:?}");

    assert_refused(&folder, "not a plain directory");
    assert_eq!(fs::read(target.join(IDENTITY)).unwrap(), b"secret key");
}

fn damage(store: &KeyStore) -> String {
    let error = store
        .load(IDENTITY)
        .expect_err("a damaged key file is an error");
    assert_eq!(error.kind(), io::ErrorKind::InvalidData, "{error}");
    let message = error.to_string();
    assert!(message.contains(IDENTITY), "{message}");
    message
}

/// WLNK-02: a key file that is a reparse point: a file link and a junction.
#[test]
fn wlnk02_a_key_file_that_is_a_reparse_point_is_damaged() {
    let (home, folder, store) = links();
    let elsewhere = home.path().join("elsewhere.json");
    owner_only_file(&elsewhere, b"secret key");
    file_link(&elsewhere, &folder.join(IDENTITY));

    assert!(damage(&store).contains("not a regular file"));

    fs::remove_file(folder.join(IDENTITY)).unwrap();
    let made = Command::new("cmd.exe")
        .args(["/D", "/C", "mklink", "/J"])
        .args([folder.join(IDENTITY), home.path().to_path_buf()])
        .output()
        .unwrap();
    assert!(made.status.success(), "{made:?}");

    assert!(damage(&store).contains("not a regular file"));
}

/// WLNK-02: a folder where a key file belongs.
#[test]
fn wlnk02_a_folder_where_a_key_file_belongs_is_damaged() {
    let (_home, folder, store) = links();
    owner_only_folder(&folder.join(IDENTITY));

    assert!(damage(&store).contains("not a regular file"));
}

/// WLNK-02: a file another account owns, and files others can reach.
#[test]
fn wlnk02_a_key_file_someone_else_owns_or_can_reach_is_damaged() {
    for (how, expose) in exposures() {
        let (_home, folder, store) = links();
        owner_only_file(&folder.join(IDENTITY), b"secret key");
        expose(&folder.join(IDENTITY));

        let message = damage(&store);

        assert!(message.contains(LOOSE), "{how}: {message}");
    }
}

/// WLNK-02: a file written by hand, which gets the folder's inherited entry
/// instead of the private descriptor.
#[test]
fn wlnk02_a_key_file_made_by_hand_in_links_is_damaged() {
    let (_home, folder, store) = links();
    hand_made_file(&folder.join(IDENTITY), b"secret key");

    assert!(damage(&store).contains(LOOSE));
}

/// WLNK-02: an empty file.
#[test]
fn wlnk02_an_empty_key_file_is_damaged() {
    let (_home, folder, store) = links();
    owner_only_file(&folder.join(IDENTITY), b"");

    assert!(damage(&store).contains("empty"));
}

/// The file at `path` open for reading with `share`, as another program or
/// another climon2 process holds it.
fn hold(path: &Path, share: u32) -> File {
    OpenOptions::new()
        .read(true)
        .share_mode(share)
        .open(path)
        .expect("the key file opens")
}

/// WLNK-02: a replace while climon2 reads the file goes through; the
/// reader keeps what it opened.
#[test]
fn wlnk02_a_replace_while_climon2_reads_the_file_succeeds() {
    let (_home, folder, store) = links();
    store.store(IDENTITY, b"old key").unwrap();
    let mut reader = hold(
        &folder.join(IDENTITY),
        SHARE_READ | SHARE_WRITE | SHARE_DELETE,
    );

    store
        .store(IDENTITY, b"new key")
        .expect("the replace goes through");

    let mut held = Vec::new();
    reader.read_to_end(&mut held).unwrap();
    assert_eq!(held, b"old key");
    drop(reader);
    assert_eq!(store.load(IDENTITY).unwrap(), Some(b"new key".to_vec()));
    assert_eq!(names(&folder), [IDENTITY]);
}

/// WLNK-02: a replace while another program holds the file without delete
/// sharing fails after a bounded retry, names the file, and leaves the old
/// file and no temporary file.
#[test]
fn wlnk02_a_replace_while_another_program_holds_the_file_fails_after_its_retry() {
    let (_home, folder, store) = links();
    store.store(IDENTITY, b"old key").unwrap();
    let holder = hold(&folder.join(IDENTITY), SHARE_READ | SHARE_WRITE);
    let started = Instant::now();

    let error = store
        .store(IDENTITY, b"new key")
        .expect_err("the replace fails");

    let waited = started.elapsed();
    assert!(
        waited >= Duration::from_millis(900),
        "gave up after {waited:?}"
    );
    assert!(error.to_string().contains(IDENTITY), "{error}");
    drop(holder);
    assert_eq!(store.load(IDENTITY).unwrap(), Some(b"old key".to_vec()));
    assert_eq!(names(&folder), [IDENTITY]);
}

/// WLNK-02: a replace that waits for a holder that lets go within the retry
/// goes through.
#[test]
fn wlnk02_a_replace_goes_through_once_the_holder_lets_go_within_the_retry() {
    let (_home, folder, store) = links();
    store.store(IDENTITY, b"old key").unwrap();
    let holder = hold(&folder.join(IDENTITY), SHARE_READ);

    std::thread::scope(|scope| {
        scope.spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            drop(holder);
        });
        store
            .store(IDENTITY, b"new key")
            .expect("the replace goes through after the hold");
    });

    assert_eq!(store.load(IDENTITY).unwrap(), Some(b"new key".to_vec()));
    assert_eq!(names(&folder), [IDENTITY]);
}

/// #778, items 1 and 2 (ADR 0013, decision 3): a read while another program
/// holds the file and shares nothing is tried for a second and then fails
/// as unreadable, with the sharing violation kept and the file named. It is
/// never damage and never an absent file. Once the holder lets go, the file
/// reads. That a holder letting go within the second costs nothing is
/// proven on a moved clock, in `key_storage/retry.rs`.
#[test]
fn wlnk02_a_read_while_another_program_holds_the_file_is_unreadable_after_its_retry() {
    let (_home, folder, store) = links();
    store.store(IDENTITY, b"secret key").unwrap();
    let holder = hold(&folder.join(IDENTITY), 0);
    let started = Instant::now();

    let error = store.load(IDENTITY).expect_err("the read is refused");

    let waited = started.elapsed();
    assert!(
        waited >= Duration::from_millis(900),
        "gave up after {waited:?}"
    );
    let seen = unreadable(&error).expect("unreadable, not damaged");
    assert_eq!(seen.cause().raw_os_error(), Some(32), "{error}");
    assert_eq!(seen.file(), folder.join(IDENTITY));
    assert_ne!(error.kind(), io::ErrorKind::InvalidData, "{error}");
    assert!(error.to_string().contains(IDENTITY), "{error}");
    drop(holder);
    assert_eq!(store.load(IDENTITY).unwrap(), Some(b"secret key".to_vec()));
}
