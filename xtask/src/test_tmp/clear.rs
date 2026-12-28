//! `cargo xtask clear-test-tmp`: removes what test runs left in this
//! account's temporary folders, for the CI quality jobs to run before and
//! after each gate (#978).
//!
//! It takes only what the tests make, by name, from folders on this machine:
//!
//! - **Linux and macOS:** `/tmp` and the system's temporary folder, which on
//!   macOS is `$TMPDIR` (`/var/folders/…/T`) and `/tmp` is `/private/tmp`.
//!   Only entries this account owns.
//! - **Windows:** the account's `%TEMP%`, and the stale test folders in
//!   `%LOCALAPPDATA%\c2t` that the test harness's own sweep removes.
//!
//! It never takes an entry in use. A run's directory is in use while its
//! xtask holds the lock in it. Anything else is taken only once it has not
//! changed for [`STALE`]: no test runs that long, and a live session's
//! runtime directory is touched more often than that, so that `/tmp` cleaners
//! leave it alone. The account's shared PTY lock, `climon2-<uid>-pty`, is
//! never taken.
use super::{LOCK, PREFIX, remove};
use std::{
    env,
    fs::{self, File, TryLockError},
    io,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Platform {
    Linux,
    MacOs,
    Windows,
}

const HERE: Platform = if cfg!(windows) {
    Platform::Windows
} else if cfg!(target_os = "macos") {
    Platform::MacOs
} else {
    Platform::Linux
};

/// No test runs this long, as the Windows test folders' sweep also assumes,
/// so an entry unchanged this long belongs to a run that has ended.
const STALE: Duration = Duration::from_secs(60 * 60);

/// Removes from each of this account's temporary folders every entry a test
/// run left there that is not in use, and says how many it removed.
pub fn clear() -> io::Result<()> {
    let now = SystemTime::now();
    let mut removed = 0;
    for folder in distinct(folders(HERE, env::temp_dir())) {
        removed += clear_in(&folder, HERE, now)?;
    }
    #[cfg(windows)]
    climon2_test_term::sweep_local_app_data(now);
    eprintln!("Removed {removed} test entries.");
    Ok(())
}

/// The temporary folders tests use on `platform`, given its system
/// temporary folder `temp_dir`.
fn folders(platform: Platform, temp_dir: PathBuf) -> Vec<PathBuf> {
    match platform {
        Platform::Windows => vec![temp_dir],
        Platform::Linux | Platform::MacOs => vec![PathBuf::from("/tmp"), temp_dir],
    }
}

/// `folders` that exist, each once by its canonical path: on Linux the
/// system's temporary folder is usually `/tmp` itself.
fn distinct(folders: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut seen = Vec::new();
    for folder in folders {
        if let Ok(canonical) = fs::canonicalize(&folder)
            && !seen.contains(&canonical)
        {
            seen.push(canonical);
        }
    }
    seen
}

/// Removes every entry in `folder` that [`removable`] allows at `now`, and
/// says how many it removed. One that cannot be removed is reported and
/// kept.
fn clear_in(folder: &Path, platform: Platform, now: SystemTime) -> io::Result<usize> {
    let mut removed = 0;
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        if !removable(&path, platform, now)? {
            continue;
        }
        match remove(&path) {
            Ok(()) => removed += 1,
            Err(error) => eprintln!("xtask: cannot remove {}: {error}", path.display()),
        }
    }
    Ok(removed)
}

/// Whether `path` is an entry a test run made on `platform`, this account
/// owns, and nothing uses at `now`.
fn removable(path: &Path, platform: Platform, now: SystemTime) -> io::Result<bool> {
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
        return Ok(false);
    };
    if !left_by_tests(platform, name) || !owned(path)? {
        return Ok(false);
    }
    if name.starts_with(PREFIX)
        && let Some(free) = run_lock_free(path)?
    {
        return Ok(free);
    }
    let modified = fs::symlink_metadata(path)?.modified()?;
    Ok(stale(modified, now))
}

/// Whether a run's directory's lock is free, or None where it has none.
fn run_lock_free(path: &Path) -> io::Result<Option<bool>> {
    match File::open(path.join(LOCK)) {
        Ok(file) => lock(&file).map(Some),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// Takes `file`'s exclusive lock, if no one else holds it, and says whether
/// it did. The lock is the file's, so it goes when the file is closed.
pub(super) fn lock(file: &File) -> io::Result<bool> {
    match file.try_lock() {
        Ok(()) => Ok(true),
        Err(TryLockError::WouldBlock) => Ok(false),
        Err(TryLockError::Error(error)) => Err(error),
    }
}

/// Whether an entry last changed at `modified` has been left alone for
/// [`STALE`] by `now`.
fn stale(modified: SystemTime, now: SystemTime) -> bool {
    now.duration_since(modified)
        .is_ok_and(|unchanged| unchanged >= STALE)
}

/// Whether `name`, an entry in a temporary folder on `platform`, is one a
/// test run makes there.
fn left_by_tests(platform: Platform, name: &str) -> bool {
    // `tempfile`'s own name, unless a test gives a prefix, and the mutation
    // script's stage folders where no run's directory holds them.
    let everywhere = name.starts_with(".tmp")
        || numbered(name, "m", "")
        || numbered(name, "climon2-relay-config-", "");
    everywhere
        || match platform {
            Platform::Windows => {
                numbered(name, "climon2-not-a-console-", "")
                    || numbered(name, "climon2-job-", ".ps1")
            }
            // Runs' directories; test builds' runtime directories; and the
            // tests that once put their folders straight in `/tmp`.
            Platform::Linux | Platform::MacOs => {
                [PREFIX, "kill-", "client-", ".rt", "exec-"]
                    .iter()
                    .any(|prefix| name.starts_with(prefix))
                    || runtime_name(name)
            }
        }
}

/// Whether `name` is `prefix`, a number, then `suffix`.
fn numbered(name: &str, prefix: &str, suffix: &str) -> bool {
    name.strip_prefix(prefix)
        .and_then(|rest| rest.strip_suffix(suffix))
        .is_some_and(|number| !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()))
}

/// Whether `name` is `climon2-<uid>-<hash8>`, a runtime directory's, and not
/// `climon2-<uid>-pty`, the lock every PTY allocation of the account shares.
pub(super) fn runtime_name(name: &str) -> bool {
    let Some((uid, hash)) = name
        .strip_prefix("climon2-")
        .and_then(|rest| rest.split_once('-'))
    else {
        return false;
    };
    numbered(uid, "", "")
        && hash.len() == 8
        && hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Whether this account owns `path`. On Windows the folders are the
/// account's own.
#[cfg(unix)]
fn owned(path: &Path) -> io::Result<bool> {
    use std::os::unix::fs::MetadataExt;
    // SAFETY: geteuid only reads the process's effective user ID.
    Ok(fs::symlink_metadata(path)?.uid() == unsafe { libc::geteuid() })
}

#[cfg(windows)]
fn owned(_path: &Path) -> io::Result<bool> {
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LATER: Duration = Duration::from_secs(2 * 60 * 60);

    /// When `path` last changed: a time the test needs no clock for.
    fn made(path: &Path) -> SystemTime {
        fs::symlink_metadata(path).unwrap().modified().unwrap()
    }

    #[test]
    fn unix_clears_tmp_and_the_system_temporary_folder_and_windows_its_temp() {
        let mac = PathBuf::from("/var/folders/ab/xyz/T/");
        assert_eq!(
            folders(Platform::MacOs, mac.clone()),
            [PathBuf::from("/tmp"), mac]
        );
        assert_eq!(
            folders(Platform::Linux, "/tmp".into()),
            [PathBuf::from("/tmp"), PathBuf::from("/tmp")]
        );
        let temp = PathBuf::from(r"C:\Users\c2runner\AppData\Local\Temp");
        assert_eq!(folders(Platform::Windows, temp.clone()), [temp]);
    }

    #[test]
    #[cfg(unix)]
    fn each_folder_is_cleared_once_however_it_is_named() {
        let folder = tempfile::tempdir().unwrap();
        let link = folder.path().join("link");
        std::os::unix::fs::symlink(folder.path(), &link).unwrap();
        let missing = folder.path().join("missing");
        let canonical = fs::canonicalize(folder.path()).unwrap();
        assert_eq!(
            distinct(vec![folder.path().into(), link, missing]),
            [canonical]
        );
    }

    #[test]
    fn unix_names_what_its_tests_make_and_nothing_else() {
        for platform in [Platform::Linux, Platform::MacOs] {
            for name in [
                "c2-a1B2c3",
                ".tmpAbC123",
                "kill-x1y2z3",
                "client-x1y2z3",
                ".rtQ1w2e3",
                "exec-x1y2z3",
                "climon2-1001-0123abcd",
                "climon2-0-deadbeef",
                "climon2-relay-config-4242",
                "m0",
                "m17",
            ] {
                assert!(left_by_tests(platform, name), "{platform:?} {name}");
            }
            for name in [
                "climon2-1000-pty",
                "climon2-1000-0123abc",
                "climon2-1000-0123abcde",
                "climon2-1000-0123ABCD",
                "climon2--0123abcd",
                "climon2-x-0123abcd",
                "climon2-0123abcd",
                "climon2-not-a-console-12",
                "m",
                "mx",
                "m1x",
                "claude-1000",
                "com.apple.launchd.x",
                "tmux-1000",
            ] {
                assert!(!left_by_tests(platform, name), "{platform:?} {name}");
            }
        }
    }

    #[test]
    fn windows_names_only_what_its_tests_make_in_temp() {
        for name in [
            ".tmpAbC123",
            "m3",
            "climon2-relay-config-4242",
            "climon2-not-a-console-4242",
            "climon2-job-4242.ps1",
        ] {
            assert!(left_by_tests(Platform::Windows, name), "{name}");
        }
        for name in [
            "c2-a1B2c3",
            "kill-x1y2z3",
            "client-x1y2z3",
            "climon2-1001-0123abcd",
            "climon2-job-4242.ps1.bak",
            "climon2-job-.ps1",
            "climon2-test-evidence",
            "capture_content-failed.txt",
            "MicrosoftEdgeDownloads",
        ] {
            assert!(!left_by_tests(Platform::Windows, name), "{name}");
        }
    }

    #[test]
    fn an_entry_is_stale_once_unchanged_for_an_hour() {
        let then = SystemTime::UNIX_EPOCH + LATER;
        assert!(!stale(then, then + STALE - Duration::from_secs(1)));
        assert!(stale(then, then + STALE));
        assert!(!stale(then, then - Duration::from_secs(1)));
    }

    #[test]
    fn clearing_removes_only_the_stale_entries_tests_left() {
        let folder = tempfile::tempdir().unwrap();
        for directory in ["m0/kill-x", "climon2-relay-config-7", "keep-me"] {
            fs::create_dir_all(folder.path().join(directory)).unwrap();
        }
        fs::write(folder.path().join(".tmpfile"), "").unwrap();
        let now = made(folder.path());
        assert_eq!(clear_in(folder.path(), HERE, now).unwrap(), 0, "in use");
        assert_eq!(clear_in(folder.path(), HERE, now + LATER).unwrap(), 3);
        let left: Vec<_> = fs::read_dir(folder.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(left, ["keep-me"]);
    }

    #[test]
    #[cfg(unix)]
    fn unix_clearing_keeps_the_pty_lock() {
        let folder = tempfile::tempdir().unwrap();
        for directory in ["climon2-1000-0123abcd", "climon2-1000-pty"] {
            fs::create_dir(folder.path().join(directory)).unwrap();
        }
        let later = made(folder.path()) + LATER;
        assert_eq!(clear_in(folder.path(), HERE, later).unwrap(), 1);
        assert!(folder.path().join("climon2-1000-pty").exists());
    }

    #[test]
    #[cfg(unix)]
    fn a_runs_directory_goes_once_its_lock_is_free_and_not_before() {
        let folder = tempfile::tempdir().unwrap();
        let mut run = super::super::made_in(folder.path(), None).unwrap();
        let path = run.path().unwrap().to_owned();
        let later = made(&path) + LATER;
        assert!(!removable(&path, HERE, later).unwrap(), "a live run's");
        // A killed run leaves its directory, and its lock free. The lock is
        // the open file's, and a sibling test's process spawn shares that
        // open file until its child execs, so closing it here may leave the
        // lock held a moment (#1016): unlocking frees it at once, whoever
        // shares the open file.
        let (_, lock) = run.0.take().unwrap();
        lock.unlock().unwrap();
        drop(lock);
        assert!(removable(&path, HERE, made(&path)).unwrap());
    }

    #[test]
    #[cfg(unix)]
    fn a_runs_directory_without_a_lock_goes_only_once_stale() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("c2-abcdef");
        fs::create_dir(&path).unwrap();
        assert!(!removable(&path, HERE, made(&path)).unwrap());
        assert!(removable(&path, HERE, made(&path) + LATER).unwrap());
    }

    #[test]
    #[cfg(unix)]
    fn another_accounts_entry_is_never_taken() {
        // Root's `/` stands in for an entry another account owns.
        let root = unsafe { libc::geteuid() } == 0;
        assert_eq!(owned(Path::new("/")).unwrap(), root);
        assert!(owned(tempfile::tempdir().unwrap().path()).unwrap());
    }
}
