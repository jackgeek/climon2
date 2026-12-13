//! Temporary climon2 homes that leave nothing behind. The product names each
//! home's runtime directory outside the home, in `/tmp` or the test run's own
//! directory, so removing a test's temporary directory alone would leave that
//! runtime directory behind.
use climon2_core::layout::RuntimeLayout;
use std::{
    fs, io,
    path::{Path, PathBuf},
    thread,
};
use tempfile::TempDir;

/// Where tests put what must have a short path, such as a socket's folder,
/// and where a test build of the product puts its runtime directories: the
/// test run's own directory when the harness names one in
/// `CLIMON2_TEST_TMP`, which it removes when the run ends however its tests
/// ended (#978), else `/tmp`.
pub fn temp_root() -> PathBuf {
    climon2_platform::runtime::temp_root()
}

/// The runtime directory a test build of the product names for
/// `climon2_home` on this machine: `climon2-<uid>-<hash8>` of its canonical
/// path, in [`temp_root`]. The home must exist.
pub fn runtime_directory(climon2_home: &Path) -> PathBuf {
    runtime_directory_in(&temp_root(), climon2_home)
}

fn runtime_directory_in(root: &Path, climon2_home: &Path) -> PathBuf {
    let canonical = climon2_home.canonicalize().expect("canonical home");
    RuntimeLayout::new(root, Some(nix::unistd::getuid().as_raw()), &canonical)
        .expect("runtime layout")
        .directory()
        .to_owned()
}

/// A test's temporary directory holding a climon2 home (the directory itself
/// or a path within it). Dropping it removes the runtime directory the
/// product made for that home, then the temporary directory.
pub struct TempHome {
    climon2_home: PathBuf,
    directory: TempDir,
}

impl TempHome {
    pub fn new(directory: TempDir, climon2_home: impl Into<PathBuf>) -> Self {
        Self {
            climon2_home: climon2_home.into(),
            directory,
        }
    }

    /// The temporary directory.
    pub fn path(&self) -> &Path {
        self.directory.path()
    }
}

/// A temporary directory that is itself the climon2 home.
impl From<TempDir> for TempHome {
    fn from(directory: TempDir) -> Self {
        let climon2_home = directory.path().to_owned();
        Self::new(directory, climon2_home)
    }
}

impl Drop for TempHome {
    /// A home that does not exist has no runtime directory: the product
    /// creates the home before it names one. A product program run without
    /// `CLIMON2_TEST_TMP`, or built without its test hooks, names it in
    /// `/tmp`, so both places are cleared. A failure to remove it fails the
    /// test, unless the test is already failing.
    fn drop(&mut self) {
        if !self.climon2_home.exists() {
            return;
        }
        for root in roots() {
            let runtime = runtime_directory_in(&root, &self.climon2_home);
            match fs::remove_dir_all(&runtime) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) if !thread::panicking() => {
                    panic!("remove runtime directory {}: {error}", runtime.display())
                }
                Err(_) => {}
            }
        }
    }
}

/// [`temp_root`], then `/tmp` where that is another.
fn roots() -> Vec<PathBuf> {
    let mut roots = vec![temp_root()];
    if roots[0] != Path::new("/tmp") {
        roots.push(PathBuf::from("/tmp"));
    }
    roots
}
