//! Keeps the builds a gate keeps in `target` from growing without limit (#1878).
//!
//! The own-hardware runners keep `target` from one gate to the next, so that a gate builds
//! only what changed. Cargo removes nothing a new lock file, feature or test program made
//! obsolete, so the builds only grew. On Linux and macOS a mutation worker copies the
//! warm build each time it changes files: at 126 GiB, not 5, a copy took 92 seconds, not
//! 2, and a gate's 211 copies about 40 minutes of its 80.
//!
//! So before a gate builds anything it removes each kept build that is over its limit, and
//! the gate builds it afresh, which took under a minute for the warm build on the owner's
//! PC. Every limit is about twice a fresh build, so few gates pay for one. The gate says
//! what it removed and why. Nothing of a mutant's has run yet, and a build that cannot be
//! removed stays whole, so a failure here costs time or disk, never a wrong result.
use crate::test_tmp;
use std::{
    fs, io,
    path::{Path, PathBuf},
};

const GIB: u64 = 1 << 30;
/// Where a removed build waits, renamed, until its files are gone. Whatever ends the
/// removal early, no Cargo run finds half a build under the build's own name.
const REMOVED: &str = "kept-builds-removed";
/// Where tests write in a build, `CARGO_TARGET_TMPDIR`. A killed test leaves its files
/// behind. Cargo makes the folder only when it compiles an integration test, so a build
/// with nothing to compile must keep one, empty.
const SCRATCH: &str = "tmp";

/// The most each kept build in `target` may hold when a gate starts, in GiB, on the system
/// `os`. Fresh ones on the PC held: the warm build 5.2, the coverage build 27.6 and the
/// gate's own programs' 0.9. macOS and Windows build three packages, not the workspace, and
/// the Windows VM's disk is small.
fn limits(os: &str) -> [(&'static str, u64); 3] {
    let coverage = if os == "linux" { 60 } else { 30 };
    [
        ("mutation-tests", 10),
        ("coverage-build", coverage),
        ("quality-run", 5),
    ]
}

/// The most each Windows worker's kept build may hold, in GiB: there are nine of them.
const WORKER_LIMIT: u64 = 5;

/// Removes from `root`'s `target`, before a gate on `os` builds there, each kept build over
/// its limit, what tests left in the others, and what a killed gate's load measurement
/// left. `running` is this program's own file. Returns what it did, a line for each.
pub(crate) fn trim(root: &Path, os: &str, running: Option<&Path>) -> Vec<String> {
    let builds = limits(os).map(|(name, limit)| (name, limit * GIB));
    trim_to(root, &builds, WORKER_LIMIT * GIB, running)
}

fn trim_to(
    root: &Path,
    limits: &[(&str, u64)],
    worker_limit: u64,
    running: Option<&Path>,
) -> Vec<String> {
    let target = root.join("target");
    let removed = target.join(REMOVED);
    let mut said = Vec::new();
    // What an interrupted removal left.
    if exists(&removed) {
        said.push(match remove(&removed) {
            Ok(()) => format!("removed target/{REMOVED}, which an earlier gate had not finished"),
            Err(error) => format!("WARNING: cannot remove target/{REMOVED}: {error}"),
        });
    }
    // Each measurement starts its own builds afresh, so only a killed one leaves any.
    if exists(&target.join("mutation-load")) {
        said.push(discard(&target, "mutation-load", "a killed gate left it"));
    }
    let mut builds: Vec<(String, u64)> = limits
        .iter()
        .map(|(name, limit)| ((*name).to_owned(), *limit))
        .collect();
    // On Windows each worker keeps its build in `t`; what else it keeps says what `t`
    // holds, and `tools/test-mutation.py` writes that anew with a new build.
    let mut workers: Vec<_> = fs::read_dir(target.join("mutation-kept"))
        .into_iter()
        .flatten()
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .collect();
    workers.sort();
    builds.extend(
        workers
            .into_iter()
            .map(|worker| (format!("mutation-kept/{worker}/t"), worker_limit)),
    );
    for (name, limit) in builds {
        let build = target.join(&name);
        if !exists(&build) {
            continue;
        }
        said.extend(empty_scratch(&target, &name));
        said.push(match size_up_to(&build, limit) {
            Ok(size) if size <= limit => {
                format!("kept target/{name}: {}, at most {}", gib(size), gib(limit))
            }
            // Windows neither removes nor renames a running program's folder.
            Ok(_) if cfg!(windows) && running.is_some_and(|file| file.starts_with(&build)) => {
                format!(
                    "WARNING: target/{name} holds more than {}, and this gate runs from it: \
                     remove it by hand",
                    gib(limit)
                )
            }
            Ok(_) => discard(
                &target,
                &name,
                &format!(
                    "it held more than {}, so this gate builds it afresh",
                    gib(limit)
                ),
            ),
            Err(error) => format!("WARNING: cannot measure target/{name}, so it stays: {error}"),
        });
    }
    said
}

/// Leaves the build `name` in `target` an empty folder for its tests to write in, and says
/// what that took: nothing when the folder was empty or missing.
fn empty_scratch(target: &Path, name: &str) -> Vec<String> {
    let scratch = format!("{name}/{SCRATCH}");
    let folder = target.join(&scratch);
    let mut said = Vec::new();
    if exists(&folder) && !is_empty(&folder) {
        said.push(discard(target, &scratch, "tests left it"));
    }
    if let Err(error) = fs::create_dir_all(&folder) {
        said.push(format!("WARNING: cannot make target/{scratch}: {error}"));
    }
    said
}

fn is_empty(folder: &Path) -> bool {
    fs::read_dir(folder).is_ok_and(|mut entries| entries.next().is_none())
}

/// Removes the folder `name` in `target`, and says so with the reason `why`, or says why it
/// could not. It is renamed first, so that it is either whole or gone.
fn discard(target: &Path, name: &str, why: &str) -> String {
    let removed = target.join(REMOVED);
    let waiting = removed.join(name.replace('/', "-"));
    if let Err(error) =
        fs::create_dir_all(&removed).and_then(|()| fs::rename(target.join(name), &waiting))
    {
        return format!("WARNING: cannot remove target/{name}, so it stays ({why}): {error}");
    }
    match remove(&removed) {
        Ok(()) => format!("removed target/{name}: {why}"),
        Err(error) => format!(
            "removed target/{name}: {why}. WARNING: some of its files are still in \
             target/{REMOVED}: {error}"
        ),
    }
}

fn exists(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

/// Tests can leave folders no one may write, which only the test folders' own removal gets
/// through; on Windows only the standard library's knows a junction from a folder.
fn remove(path: &Path) -> io::Result<()> {
    if cfg!(windows) {
        fs::remove_dir_all(path)
    } else {
        test_tmp::remove(path)
    }
}

/// The bytes of the files under `folder`, or some number over `limit` as soon as they pass
/// it: how far over does not matter, and a huge build takes long to walk.
fn size_up_to(folder: &Path, limit: u64) -> io::Result<u64> {
    let mut size = 0;
    let mut folders: Vec<PathBuf> = vec![folder.to_owned()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder)? {
            let entry = entry?;
            let metadata = entry.metadata()?;
            if metadata.is_dir() {
                folders.push(entry.path());
            } else {
                size += metadata.len();
            }
            if size > limit {
                return Ok(size);
            }
        }
    }
    Ok(size)
}

fn gib(bytes: u64) -> String {
    format!("{:.1} GiB", bytes as f64 / GIB as f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Limits a few bytes large: the rules are the same.
    const LIMITS: [(&str, u64); 2] = [("mutation-tests", 10), ("coverage-build", 20)];

    fn write(root: &Path, name: &str, bytes: usize) -> PathBuf {
        let path = root.join("target").join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "x".repeat(bytes)).unwrap();
        path
    }

    fn trimmed(root: &Path) -> Vec<String> {
        trim_to(root, &LIMITS, 5, None)
    }

    #[test]
    fn a_build_over_its_limit_goes_and_one_at_its_limit_stays() {
        let root = tempfile::tempdir().unwrap();
        // Over only with every folder counted.
        write(root.path(), "mutation-tests/debug/deps/a", 6);
        write(root.path(), "mutation-tests/debug/incremental/b", 5);
        let kept = write(root.path(), "coverage-build/debug/deps/a", 20);
        let said = trimmed(root.path());
        assert!(!root.path().join("target/mutation-tests").exists());
        assert!(kept.exists());
        assert_eq!(said.len(), 2, "{said:?}");
        assert!(
            said[0].starts_with("removed target/mutation-tests: it held more than "),
            "{said:?}"
        );
        assert!(
            said[1].starts_with("kept target/coverage-build: "),
            "{said:?}"
        );
        assert!(!root.path().join("target").join(REMOVED).exists());
        // The next gate finds nothing more to do.
        assert_eq!(trimmed(root.path()).len(), 1);
    }

    #[test]
    fn what_tests_left_goes_first_and_counts_for_nothing() {
        let root = tempfile::tempdir().unwrap();
        let kept = write(root.path(), "mutation-tests/debug/deps/a", 10);
        let left = write(root.path(), "mutation-tests/tmp/packaged-1/bin/c2", 100);
        let said = trimmed(root.path());
        assert!(kept.exists(), "{said:?}");
        assert!(!left.exists(), "{said:?}");
        assert_eq!(said[0], "removed target/mutation-tests/tmp: tests left it");
    }

    /// Cargo makes the folder only when it compiles an integration test, so without it
    /// every test that writes there fails in a build with nothing to compile.
    #[test]
    fn a_kept_build_has_an_empty_folder_for_its_tests() {
        let root = tempfile::tempdir().unwrap();
        write(root.path(), "mutation-tests/debug/a", 1);
        write(root.path(), "mutation-tests/tmp/left", 1);
        write(root.path(), "coverage-build/debug/a", 1);
        write(root.path(), "mutation-kept/worker-0/t/debug/a", 1);
        let kept = [
            "mutation-tests",
            "coverage-build",
            "mutation-kept/worker-0/t",
        ];
        // The next gate finds nothing left there, and so says nothing of it.
        for removed in [1, 0] {
            let said = trimmed(root.path());
            assert_eq!(said.len(), kept.len() + removed, "{said:?}");
            for build in kept {
                let folder = root.path().join("target").join(build).join(SCRATCH);
                assert!(folder.is_dir() && is_empty(&folder), "{build}: {said:?}");
            }
        }
    }

    #[test]
    fn a_folder_for_tests_that_cannot_be_made_is_said() {
        let root = tempfile::tempdir().unwrap();
        // A file is where the build should be, so nothing can be made in it.
        write(root.path(), "mutation-tests", 1);
        let said = empty_scratch(&root.path().join("target"), "mutation-tests");
        assert_eq!(said.len(), 1, "{said:?}");
        assert!(
            said[0].starts_with("WARNING: cannot make target/mutation-tests/tmp: "),
            "{said:?}"
        );
    }

    /// A Windows worker's junction to its overlay and its notes stay; only its build goes.
    #[test]
    fn each_windows_workers_build_has_a_limit_of_its_own() {
        let root = tempfile::tempdir().unwrap();
        let small = write(root.path(), "mutation-kept/worker-0/t/debug/a", 5);
        let large = write(root.path(), "mutation-kept/worker-1/t/debug/a", 6);
        let note = write(root.path(), "mutation-kept/worker-1/sources", 1);
        let said = trimmed(root.path());
        assert!(small.exists() && !large.exists() && note.exists());
        assert!(
            said[1].starts_with("removed target/mutation-kept/worker-1/t: "),
            "{said:?}"
        );
    }

    #[test]
    fn what_killed_gates_left_goes() {
        let root = tempfile::tempdir().unwrap();
        write(root.path(), "mutation-load/worker-1/debug/a", 1);
        write(root.path(), &format!("{REMOVED}/mutation-tests/a"), 1);
        let other = write(root.path(), "debug/a", 100);
        let said = trimmed(root.path());
        assert_eq!(said.len(), 2, "{said:?}");
        assert!(!root.path().join("target/mutation-load").exists());
        assert!(!root.path().join("target").join(REMOVED).exists());
        assert!(other.exists(), "a build that is no gate's stays");
    }

    #[test]
    fn a_checkout_with_no_builds_has_nothing_to_say() {
        let root = tempfile::tempdir().unwrap();
        assert!(trimmed(root.path()).is_empty());
    }

    /// The build stays whole, under its own name, and the gate is told, not failed.
    #[test]
    fn a_build_that_cannot_be_removed_stays_whole_and_is_said() {
        let root = tempfile::tempdir().unwrap();
        let build = write(root.path(), "mutation-tests/debug/a", 11);
        // Nothing can be moved to where removed builds wait: a file is there.
        write(root.path(), REMOVED, 1);
        let said = discard(&root.path().join("target"), "mutation-tests", "why");
        assert!(
            said.starts_with("WARNING: cannot remove target/mutation-tests, so it stays (why): "),
            "{said}"
        );
        assert!(build.exists());
    }

    /// As a test can leave one, a folder its owner may not write.
    #[cfg(unix)]
    #[test]
    fn a_read_only_folder_in_a_build_does_not_stop_its_removal() {
        use std::os::unix::fs::PermissionsExt;
        let root = tempfile::tempdir().unwrap();
        let file = write(root.path(), "mutation-tests/tmp/read-only/a", 1);
        let folder = file.parent().unwrap();
        fs::set_permissions(folder, fs::Permissions::from_mode(0o500)).unwrap();
        let said = trimmed(root.path());
        assert!(!folder.exists(), "{said:?}");
        assert!(
            said.iter().all(|line| !line.contains("WARNING")),
            "{said:?}"
        );
    }

    #[test]
    fn every_system_limits_every_kept_build() {
        for os in ["linux", "macos", "windows"] {
            let names = limits(os).map(|(name, _)| name);
            assert_eq!(names, ["mutation-tests", "coverage-build", "quality-run"]);
        }
    }
}
