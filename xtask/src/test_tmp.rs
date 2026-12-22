//! The test run's own directory (#978). A test removes its temporary folders
//! when it ends, but the mutation gate kills tests that outlive their
//! timeout, and a killed test leaves them. On the gate machine `/tmp` is a
//! tmpfs, so what they leave fills its memory.
//!
//! So on Unix each xtask run makes one directory in `/tmp` and names it in
//! `CLIMON2_TEST_TMP` and `TMPDIR` for every process it starts: test
//! programs put their temporary folders in it, and a test build of the
//! product its runtime directories. The run holds a lock in it while it runs,
//! and removes it when it ends, however its tests ended. An xtask started
//! inside a run keeps that run's directory. Windows keeps its own temporary
//! folders: its tests make short folders of their own for socket paths
//! (#422), and its temporary folders fill a disk, not memory.
//!
//! What a cancelled run leaves, and what tests run outside a run leave, the
//! CI quality jobs clear with `cargo xtask clear-test-tmp` ([`clear`]) before
//! and after each gate run.
mod clear;

pub use clear::clear;

use climon2_platform::runtime::TEST_TMP;
use std::{
    env,
    ffi::OsString,
    fs::{self, File},
    io,
    path::{Path, PathBuf},
};

/// What each run's directory is named with, then six random characters.
const PREFIX: &str = "c2-";
/// The file in a run's directory whose lock the run holds while it runs.
const LOCK: &str = ".lock";

/// The run's directory and its held lock, removed when dropped; none where
/// the run is inside another's or on Windows.
pub(crate) struct RunDirectory(Option<(PathBuf, File)>);

#[cfg(test)]
impl RunDirectory {
    fn path(&self) -> Option<&Path> {
        self.0.as_ref().map(|(path, _)| path.as_path())
    }
}

impl Drop for RunDirectory {
    fn drop(&mut self) {
        if let Some((path, _lock)) = &self.0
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
    if let Some((path, _)) = &directory.0 {
        // SAFETY: the xtask has started no thread yet, so none reads the
        // environment while it changes.
        unsafe {
            env::set_var(TEST_TMP, path);
            env::set_var("TMPDIR", path);
        }
    }
    Ok(directory)
}

/// A new private directory in `parent`, its lock held, unless `inherited`,
/// the run's directory a calling xtask named, says one exists.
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
    let lock = File::create(directory.join(LOCK))?;
    if !clear::lock(&lock)? {
        return Err(io::Error::other("a new run directory's lock is held"));
    }
    Ok(RunDirectory(Some((directory, lock))))
}

/// Removes `path` and all in it. A test may leave a folder it made read-only,
/// which would refuse its entries' removal, so each folder is made writable
/// first.
pub(crate) fn remove(path: &Path) -> io::Result<()> {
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
    #[cfg(unix)]
    fn a_run_holds_its_directorys_lock_until_it_ends() {
        let parent = tempfile::tempdir().unwrap();
        let directory = made_in(parent.path(), None).unwrap();
        let other = File::open(directory.path().unwrap().join(LOCK)).unwrap();
        assert!(!clear::lock(&other).unwrap(), "the run's lock is free");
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
}
