//! Where a test build of the product puts its runtime directories. The
//! temporary homes that remove theirs are `climon2-test-home`'s, which the
//! packages this crate depends on can use too (#2246).
use std::path::{Path, PathBuf};

pub use climon2_test_home::TempHome;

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
    let canonical = climon2_home.canonicalize().expect("canonical home");
    climon2_test_home::runtime_directory_in(&temp_root(), &canonical)
}
