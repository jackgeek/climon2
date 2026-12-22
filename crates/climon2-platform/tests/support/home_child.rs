//! How the home suites run a case in a child of their own test binary (#155):
//! the child gets the environment and path under test, and writes what it
//! found to a file for the parent to check.

use std::{
    ffi::OsStr,
    fmt::Debug,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

/// Names the file a child writes its finding to.
const CHILD: &str = "CLIMON2_HOME_TEST_CHILD";

/// In a child, writes what `find` returned and says so; in the parent, false.
pub fn as_child<T: Debug>(find: impl FnOnce() -> T) -> bool {
    let Some(report) = std::env::var_os(CHILD) else {
        return false;
    };
    fs::write(report, format!("{:?}", find())).unwrap();
    true
}

/// Runs `test` alone in `program`, a copy of this binary, with `HOME` and
/// `CLIMON2_HOME` set or removed, and returns what the child found.
pub fn child(program: &Path, test: &str, user: Option<&OsStr>, climon2: Option<&OsStr>) -> String {
    let scratch = tempfile::tempdir().unwrap();
    let report = scratch.path().join("report");
    let mut command = Command::new(program);
    command.args(["--exact", test]).env(CHILD, &report);
    for (name, value) in [("HOME", user), ("CLIMON2_HOME", climon2)] {
        match value {
            Some(value) => command.env(name, value),
            None => command.env_remove(name),
        };
    }
    let output = command.output().unwrap();
    assert!(output.status.success(), "{test}: {output:?}");
    fs::read_to_string(report).unwrap()
}

pub fn this_binary() -> PathBuf {
    std::env::current_exe().unwrap()
}
