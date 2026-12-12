//! The test run's own directory (#978). A test removes its temporary folders
//! when it ends, but the mutation gate kills tests that outlive their
//! timeout, and a killed test leaves them. On the gate machine `/tmp` is a
//! tmpfs, so what they leave fills its memory.
//!
//! So on Unix each xtask run makes one directory in `/tmp` and names it in
//! `CLIMON2_TEST_TMP` and `TMPDIR` for every process it starts: test
//! programs put their temporary folders in it, and a test build of the
//! product its runtime directories. The run removes it when it ends, however
//! its tests ended. An xtask started inside a run keeps that run's directory.
//! Windows keeps its own temporary folders: its tests make short folders of
//! their own for socket paths (#422), and its temporary folders fill a disk,
//! not memory.
//!
//! What a cancelled run leaves, and what runs before this one left, the CI
//! quality jobs clear with `cargo xtask clear-test-tmp` before and after
//! each gate run. It removes every such entry the account owns, so it is
//! only for an account that runs nothing else, such as a CI runner's.
use climon2_platform::runtime::TEST_TMP;
use std::{
    env,
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
};

/// What each run's directory is named with, then six random characters.
const PREFIX: &str = "c2-";

/// The run's directory, removed when dropped; none where the run is inside
/// another's or on Windows.
pub(crate) struct RunDirectory(Option<PathBuf>);

#[cfg(test)]
impl RunDirectory {
    fn path(&self) -> Option<&Path> {
        self.0.as_deref()
    }
}

impl Drop for RunDirectory {
    fn drop(&mut self) {
        if let Some(path) = &self.0
            && let Err(error) = remove(path)
        {
            eprintln!("xtask: cannot remove {}: {error}", path.display());
        }
    }
}

/// Makes this run's directory and names it to every process the run starts.
/// Call it first, before the xtask starts a thread.
pub(crate) fn enter() -> io::Result<RunDirectory> {
    if cfg!(windows) {
        return Ok(RunDirectory(None));
    }
    let directory = made_in(Path::new("/tmp"), env::var_os(TEST_TMP))?;
    if let Some(path) = &directory.0 {
        // SAFETY: the xtask has started no thread yet, so none reads the
        // environment while it changes.
        unsafe {
            env::set_var(TEST_TMP, path);
            env::set_var("TMPDIR", path);
        }
    }
    Ok(directory)
}

/// A new private directory in `parent`, unless `inherited`, the run's
/// directory a calling xtask named, says one exists.
fn made_in(parent: &Path, inherited: Option<OsString>) -> io::Result<RunDirectory> {
    if inherited.is_some() {
        return Ok(RunDirectory(None));
    }
    let mut builder = tempfile::Builder::new();
    builder.prefix(PREFIX);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o700));
    }
    let directory = builder.tempdir_in(parent)?.keep();
    Ok(RunDirectory(Some(directory)))
}

/// Removes `path` and all in it. A test may leave a folder it made read-only,
/// which would refuse its entries' removal, so each folder is made writable
/// first.
fn remove(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
        Ok(metadata) if !metadata.is_dir() => return fs::remove_file(path),
        Ok(_) => {}
    }
    writable(path)?;
    for entry in fs::read_dir(path)? {
        remove(&entry?.path())?;
    }
    match fs::remove_dir(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

#[cfg(unix)]
fn writable(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o700))
}

#[cfg(windows)]
fn writable(_path: &Path) -> io::Result<()> {
    Ok(())
}

/// Whether `name`, an entry in a temporary folder, is one a test run makes
/// there: a run's directory; a test build's runtime directory,
/// `climon2-<uid>-<hash8>`; or a test's temporary folder, which `tempfile`
/// names `.tmp` and six random characters unless the test gives a prefix
/// (`kill-`, `client-` and `.rt` before #978). The mutation script's stage
/// folders were `m<number>` in the temporary folder before #978.
fn left_by_tests(name: &str) -> bool {
    [PREFIX, ".tmp", "kill-", "client-", ".rt"]
        .iter()
        .any(|prefix| name.starts_with(prefix))
        || runtime_name(name)
        || name
            .strip_prefix('m')
            .is_some_and(|number| !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()))
}

/// Whether `name` is `climon2-<uid>-<hash8>`, a runtime directory's, and not
/// `climon2-<uid>-pty`, the lock every PTY allocation of the account shares.
fn runtime_name(name: &str) -> bool {
    let Some((uid, hash)) = name
        .strip_prefix("climon2-")
        .and_then(|rest| rest.split_once('-'))
    else {
        return false;
    };
    !uid.is_empty()
        && uid.bytes().all(|b| b.is_ascii_digit())
        && hash.len() == 8
        && hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Removes from each temporary folder this account's tests use every entry
/// a test run made there and this account owns: `/tmp` and the system's
/// temporary folder on Unix, the account's own temporary folder on Windows.
pub fn clear() -> io::Result<()> {
    let mut folders = vec![env::temp_dir()];
    if cfg!(unix) && folders[0] != Path::new("/tmp") {
        folders.push(PathBuf::from("/tmp"));
    }
    let mut removed = 0;
    for folder in folders {
        removed += clear_in(&folder)?;
    }
    eprintln!("Removed {removed} test entries.");
    Ok(())
}

/// Removes every entry in `folder` that [`left_by_tests`] names and this
/// account owns, and says how many it removed. One that cannot be removed is
/// reported and kept.
fn clear_in(folder: &Path) -> io::Result<usize> {
    let mut removed = 0;
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let path = entry.path();
        if !entry.file_name().to_str().is_some_and(left_by_tests) || !owned(&path)? {
            continue;
        }
        match remove(&path) {
            Ok(()) => removed += 1,
            Err(error) => eprintln!("xtask: cannot remove {}: {error}", path.display()),
        }
    }
    Ok(removed)
}

/// Whether this account owns `path`. On Windows every entry in the account's
/// own temporary folder is.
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

    #[test]
    fn a_run_makes_its_own_private_directory_and_removes_it_when_it_ends() {
        let parent = tempfile::tempdir().unwrap();
        let directory = made_in(parent.path(), None).unwrap();
        let path = directory.path().unwrap().to_owned();
        assert_eq!(path.parent(), Some(parent.path()));
        assert!(
            path.file_name()
                .unwrap()
                .to_str()
                .unwrap()
                .starts_with(PREFIX)
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o700);
        }
        fs::create_dir_all(path.join("kill-x/exe")).unwrap();
        fs::write(path.join("kill-x/exe/climon2-client"), "").unwrap();
        drop(directory);
        assert!(!path.exists());
        assert_eq!(fs::read_dir(parent.path()).unwrap().count(), 0);
    }

    #[test]
    fn a_run_inside_another_keeps_that_runs_directory() {
        let parent = tempfile::tempdir().unwrap();
        let directory = made_in(parent.path(), Some("/tmp/c2-outer".into())).unwrap();
        assert_eq!(directory.path(), None);
        assert_eq!(fs::read_dir(parent.path()).unwrap().count(), 0);
    }

    /// The longest socket path a test makes in a run's directory fits the
    /// tightest budget, macOS's 104 bytes with the NUL: a test build's
    /// session socket in its runtime directory, in the mutation script's
    /// stage folder.
    #[test]
    fn a_session_socket_in_a_runs_directory_fits_macos() {
        let run = Path::new("/tmp").join(format!("{PREFIX}XXXXXX"));
        let socket = run
            .join("m99")
            .join("climon2-4294967295-0123abcd")
            .join("12345678-1234-4234-8234-123456789abc.sock");
        let length = socket.as_os_str().len();
        assert!(length <= 103, "{} is {length} bytes", socket.display());
    }

    #[test]
    #[cfg(unix)]
    fn removal_reaches_into_folders_a_test_left_read_only() {
        use std::os::unix::fs::PermissionsExt;
        let parent = tempfile::tempdir().unwrap();
        let locked = parent.path().join("run/locked");
        fs::create_dir_all(&locked).unwrap();
        fs::write(locked.join("file"), "").unwrap();
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o500)).unwrap();
        remove(&parent.path().join("run")).unwrap();
        assert!(!parent.path().join("run").exists());
        remove(&parent.path().join("run")).unwrap();
    }

    #[test]
    fn removal_takes_a_file_or_symbolic_link_alone() {
        let parent = tempfile::tempdir().unwrap();
        let file = parent.path().join("file");
        fs::write(&file, "").unwrap();
        remove(&file).unwrap();
        assert!(!file.exists());
        #[cfg(unix)]
        {
            let kept = parent.path().join("kept");
            fs::create_dir(&kept).unwrap();
            fs::write(kept.join("inside"), "").unwrap();
            let link = parent.path().join("link");
            std::os::unix::fs::symlink(&kept, &link).unwrap();
            remove(&link).unwrap();
            assert!(kept.join("inside").exists());
        }
    }

    #[test]
    fn what_test_runs_leave_is_named_and_nothing_else() {
        for name in [
            "c2-a1B2c3",
            ".tmpAbC123",
            "kill-x1y2z3",
            "client-x1y2z3",
            ".rtQ1w2e3",
            "climon2-1001-0123abcd",
            "climon2-0-deadbeef",
            "m0",
            "m17",
        ] {
            assert!(left_by_tests(name), "{name}");
        }
        for name in [
            "climon2-1000-pty",
            "climon2-1000-0123abc",
            "climon2-1000-0123abcde",
            "climon2-1000-0123ABCD",
            "climon2--0123abcd",
            "climon2-x-0123abcd",
            "climon2-0123abcd",
            "m",
            "mx",
            "m1x",
            "claude-1000",
            "systemd-private-1",
            "tmux-1000",
        ] {
            assert!(!left_by_tests(name), "{name}");
        }
    }

    #[test]
    fn clearing_removes_only_the_accounts_test_entries() {
        let folder = tempfile::tempdir().unwrap();
        for directory in [
            "c2-abcdef/m0/kill-x",
            "climon2-1000-0123abcd",
            "climon2-1000-pty",
        ] {
            fs::create_dir_all(folder.path().join(directory)).unwrap();
        }
        fs::write(folder.path().join(".tmpfile"), "").unwrap();
        fs::write(folder.path().join("other"), "").unwrap();
        assert_eq!(clear_in(folder.path()).unwrap(), 3);
        let mut left: Vec<_> = fs::read_dir(folder.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        left.sort();
        assert_eq!(left, ["climon2-1000-pty", "other"]);
    }

    #[test]
    #[cfg(unix)]
    fn clearing_keeps_another_accounts_entries() {
        // Root's own `/` stands in for an entry another account owns.
        assert!(!owned(Path::new("/")).unwrap() || unsafe { libc::geteuid() } == 0);
        let folder = tempfile::tempdir().unwrap();
        assert!(owned(folder.path()).unwrap());
    }
}
