//! Temporary climon2 homes that leave nothing behind (#2246). The product
//! names each home's runtime directory outside the home, in `/tmp`, the test
//! run's own directory or, on Windows, `%LOCALAPPDATA%\c2`, and never
//! removes it. So a test that removed only its temporary directory would
//! leave that runtime directory behind.
//!
//! A runtime directory is removed here because its home was the test's and
//! is over, by the name the home gives it, never because of how it looks.
use climon2_core::layout::RuntimeLayout;
use climon2_platform::runtime::TEST_TMP;
use std::{
    env, fs, io,
    path::{Path, PathBuf},
    thread,
};
use tempfile::TempDir;

/// A test's temporary directory holding a climon2 home (the directory itself
/// or a path within it). Dropping it removes the runtime directory the
/// product made for that home, then the temporary directory. Drop what runs
/// in the home first: a program that starts there later makes the runtime
/// directory again.
pub struct TempHome {
    /// The home's canonical path, which names its runtime directory even
    /// once a test has removed the home; and the path the test gave, where
    /// that is another, since a test that starts the library with it has the
    /// runtime directory named by it. The system's temporary folder is not
    /// canonical on macOS or Windows.
    climon2_homes: Vec<PathBuf>,
    directory: TempDir,
}

impl TempHome {
    /// `climon2_home`, absolute, need not exist yet, but must be in `directory`: this
    /// never removes the runtime directory of a home that is not the test's.
    pub fn new(directory: TempDir, climon2_home: impl AsRef<Path>) -> Self {
        let given = climon2_home.as_ref().to_owned();
        let mut climon2_homes = vec![canonical(&given)];
        assert!(
            climon2_homes[0].starts_with(canonical(directory.path())),
            "{} is not in the test's own directory {}",
            given.display(),
            directory.path().display()
        );
        if given != climon2_homes[0] {
            climon2_homes.push(given);
        }
        Self {
            climon2_homes,
            directory,
        }
    }

    /// The temporary directory.
    pub fn path(&self) -> &Path {
        self.directory.path()
    }
}

/// A new temporary directory that is itself the climon2 home.
pub fn temp_home() -> TempHome {
    TempHome::from(tempfile::tempdir().expect("a temporary climon2 home"))
}

/// A temporary directory that is itself the climon2 home.
impl From<TempDir> for TempHome {
    fn from(directory: TempDir) -> Self {
        let climon2_home = directory.path().to_owned();
        Self::new(directory, climon2_home)
    }
}

impl Drop for TempHome {
    /// A product program run without `CLIMON2_TEST_TMP`, or built without
    /// its test hooks, names the runtime directory in `/tmp`, so every place
    /// is cleared. A failure to remove it fails the test, unless the test is
    /// already failing.
    fn drop(&mut self) {
        for root in roots() {
            for home in &self.climon2_homes {
                remove(&runtime_directory_in(&root, home));
            }
        }
    }
}

fn remove(runtime: &Path) {
    match fs::remove_dir_all(runtime) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) if !thread::panicking() => {
            panic!("remove runtime directory {}: {error}", runtime.display())
        }
        Err(_) => {}
    }
}

/// `path` as the product canonicalizes it once it exists: its nearest
/// existing folder's canonical path, and the names not made yet.
fn canonical(path: &Path) -> PathBuf {
    match (path.canonicalize(), path.parent(), path.file_name()) {
        (Ok(canonical), ..) => canonical,
        (Err(_), Some(parent), Some(name)) => canonical(parent).join(name),
        (Err(error), ..) => panic!("no canonical path for {}: {error}", path.display()),
    }
}

/// The runtime directory the product names in `root` for the home it was
/// told is at `climon2_home`, its canonical path unless a test gave another.
pub fn runtime_directory_in(root: &Path, climon2_home: &Path) -> PathBuf {
    RuntimeLayout::new(root, uid(), climon2_home)
        .expect("runtime layout")
        .directory()
        .to_owned()
}

/// The places the product names runtime directories in: the test run's own
/// directory where the harness names one (#978), and `/tmp`.
#[cfg(unix)]
fn roots() -> Vec<PathBuf> {
    let run = env::var_os(TEST_TMP).map(PathBuf::from);
    let mut roots = vec![PathBuf::from("/tmp")];
    roots.extend(run.filter(|run| run.is_absolute() && *run != roots[0]));
    roots
}

/// The place the product names runtime directories in.
#[cfg(windows)]
fn roots() -> Vec<PathBuf> {
    let local = env::var_os("LOCALAPPDATA").map(PathBuf::from);
    let local = local.filter(|local| local.is_absolute());
    local.map(|local| local.join("c2")).into_iter().collect()
}

/// The user ID that names this user's runtime directories.
#[cfg(unix)]
fn uid() -> Option<u32> {
    Some(nix::unistd::geteuid().as_raw())
}

/// Windows names a runtime directory without one.
#[cfg(windows)]
fn uid() -> Option<u32> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use climon2_platform::runtime::{RuntimeDirectory, canonical_home};
    use std::panic::{AssertUnwindSafe, catch_unwind};

    /// The runtime directory the product makes for `home`.
    fn prepared(home: &Path) -> PathBuf {
        let home = canonical_home(home).unwrap();
        RuntimeDirectory::prepare(&home).unwrap().path().to_owned()
    }

    /// The directory the product made goes with the home, whatever is in it.
    #[test]
    fn the_runtime_directory_goes_with_its_home() {
        let home = temp_home();
        let directory = home.path().to_owned();
        let runtime = prepared(home.path());
        fs::write(runtime.join("left behind"), "").unwrap();
        drop(home);
        assert!(!runtime.exists(), "{} survived", runtime.display());
        assert!(!directory.exists());
    }

    /// A test that starts the library with the home's path as it is, not made
    /// canonical, has the runtime directory named by that path.
    #[test]
    fn a_runtime_directory_named_by_the_path_as_given_goes_too() {
        let home = temp_home();
        let runtime = RuntimeDirectory::prepare(home.path()).unwrap();
        drop(home);
        assert!(!runtime.path().exists());
    }

    /// The same where the path goes through a symbolic link, as macOS's
    /// temporary folder does.
    #[test]
    #[cfg(unix)]
    fn a_home_reached_through_a_link_leaves_nothing_by_either_path() {
        let directory = tempfile::tempdir().unwrap();
        fs::create_dir(directory.path().join("real")).unwrap();
        let link = directory.path().join("link");
        std::os::unix::fs::symlink("real", &link).unwrap();
        let home = TempHome::new(directory, &link);
        let as_given = RuntimeDirectory::prepare(&link).unwrap();
        let canonical = prepared(&link);
        assert_ne!(as_given.path(), canonical);
        drop(home);
        assert!(!as_given.path().exists());
        assert!(!canonical.exists());
    }

    /// Another home's directory, such as one in use, stays.
    #[test]
    fn another_homes_runtime_directory_stays() {
        let other = temp_home();
        let kept = prepared(other.path());
        let home = temp_home();
        let runtime = prepared(home.path());
        drop(home);
        assert!(!runtime.exists());
        assert!(kept.exists());
    }

    /// A home within the temporary directory, made only after it was named
    /// and gone before the test ended, still names its runtime directory.
    #[test]
    fn a_home_made_later_and_removed_by_its_test_leaves_nothing() {
        let directory = tempfile::tempdir().unwrap();
        let climon2_home = directory.path().join("not/yet");
        let home = TempHome::new(directory, &climon2_home);
        let runtime = prepared(&climon2_home);
        fs::remove_dir_all(&climon2_home).unwrap();
        drop(home);
        assert!(!runtime.exists(), "{} survived", runtime.display());
    }

    #[test]
    fn a_failing_test_leaves_nothing() {
        let mut runtime = PathBuf::new();
        catch_unwind(AssertUnwindSafe(|| {
            let home = temp_home();
            runtime = prepared(home.path());
            panic!("the test fails");
        }))
        .unwrap_err();
        assert!(!runtime.exists(), "{} survived", runtime.display());
    }

    /// A home that is not the test's own, such as the user's, is refused
    /// before anything of it is removed.
    #[test]
    fn a_home_outside_the_tests_directory_is_refused() {
        let other = temp_home();
        let kept = prepared(other.path());
        let refused = catch_unwind(|| {
            TempHome::new(tempfile::tempdir().unwrap(), other.path());
        });
        refused.unwrap_err();
        assert!(kept.exists());
    }
}
