//! #1571: a mutation worker keeps its build when it changes files. `tools/test-mutation.py`
//! brings it back to the gate's warm build, replacing only what differs, so the next file's
//! mutants are built and judged from the same files as with a new copy.
#![cfg(unix)]

use std::{
    collections::BTreeMap,
    env, fs,
    os::unix::fs::{MetadataExt, PermissionsExt, symlink},
    path::{Path, PathBuf},
    process::{Command, Output},
    time::{Duration, SystemTime},
};

/// A stand-in for Cargo. It keeps a copy of the build it was given, as `seen/<call>`, then
/// changes the build as the shell script `rebuild` says, where there is one.
const CARGO: &str = r#"#!/bin/sh
call=$(ls "$KEPT_BUILD_ROOT/seen" | wc -l | tr -d ' ')
cp -Rp target/mutation-tests "$KEPT_BUILD_ROOT/seen/$call"
if [ -f "$KEPT_BUILD_ROOT/rebuild" ]; then
    cd target/mutation-tests && . "$KEPT_BUILD_ROOT/rebuild"
fi
"#;

/// What a build does to the files of the build it starts from.
const REBUILD: &str = "\
set -e
printf MUTANT > debug/deps/a.rlib
printf new > debug/deps/a-other
rm debug/deps/gone
rm debug/link && ln -s deps/b.rlib debug/link
chmod 700 debug/program
rm debug/incremental/a/s-1/part && printf x > debug/incremental/a/s-1/part-2
mkdir debug/incremental/c && printf x > debug/incremental/c/part
rm -r debug/build && printf file > debug/build
mkdir tmp/left && printf x > tmp/left/file
";

/// The worker's folder, and where its build is between two mutants' runs.
const OVERLAY: &str = "target/mutation-workers/run-proof/worker-0";
const KEPT: &str = "target/mutation-workers/run-proof/kept-worker-0/build";

struct Fixture {
    temp: tempfile::TempDir,
}

impl Fixture {
    /// A root with a warm build whose files are all old, and a stand-in Cargo.
    fn new() -> Self {
        let fixture = Self {
            temp: tempfile::tempdir().unwrap(),
        };
        let root = fixture.root();
        fs::create_dir(root.join("seen")).unwrap();
        fs::write(root.join("cargo.staged"), CARGO).unwrap();
        // Only an external `cp` opens the executable for writing, so no fork inherits a
        // write descriptor for it (ETXTBSY).
        let copied = Command::new("cp")
            .args([root.join("cargo.staged"), root.join("cargo")])
            .status()
            .unwrap();
        assert!(copied.success());
        fs::set_permissions(root.join("cargo"), fs::Permissions::from_mode(0o755)).unwrap();
        let warm = fixture.warm();
        for (file, text) in [
            // As long as what the rebuild writes there.
            ("debug/deps/a.rlib", "origin"),
            ("debug/deps/b.rlib", "b"),
            ("debug/deps/gone", "removed by the rebuild"),
            ("debug/program", "program"),
            ("debug/incremental/a/s-1/part", "part"),
            ("debug/incremental/b/s-1/part", "part"),
            ("debug/build/a/output", "output"),
            ("tmp/twin/file", "a twin's"),
        ] {
            fs::create_dir_all(warm.join(file).parent().unwrap()).unwrap();
            fs::write(warm.join(file), text).unwrap();
        }
        symlink("deps/a.rlib", warm.join("debug/link")).unwrap();
        let long_ago = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        for path in paths(&warm) {
            if !path.is_symlink() {
                let file = fs::File::open(&path).unwrap();
                file.set_modified(long_ago).unwrap();
            }
        }
        fixture
    }

    fn root(&self) -> &Path {
        self.temp.path()
    }

    fn warm(&self) -> PathBuf {
        self.root().join("target/mutation-tests")
    }

    /// Gives the worker a new overlay for a mutant of the crate `name`, as the mutator does
    /// for each file: with the old one removed.
    fn change_file(&self, name: &str) {
        let overlay = self.root().join(OVERLAY);
        if overlay.exists() {
            fs::remove_dir_all(&overlay).unwrap();
        }
        let package = overlay.join("crates").join(name);
        fs::create_dir_all(package.join("src")).unwrap();
        fs::write(package.join("Cargo.toml"), "").unwrap();
        fs::write(package.join("src/lib.rs"), "").unwrap();
    }

    /// Runs a mutant of the worker's file, with one stage, whose failure is `cp`'s where
    /// `broken_cp` has every `cp` of the runner fail.
    fn run(&self, broken_cp: bool) -> Output {
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tools/test-mutation.py");
        let mut command =
            Command::new(env::var_os("CLIMON2_QUALITY_PYTHON").unwrap_or("python3".into()));
        // A gate's own settings must not reach the runner.
        for (name, _) in env::vars_os() {
            if name.to_string_lossy().starts_with("CLIMON2_") {
                command.env_remove(name);
            }
        }
        if broken_cp {
            let tools = self.root().join("tools");
            fs::create_dir_all(&tools).unwrap();
            let real = ["/bin/false", "/usr/bin/false"];
            let real = real.iter().find(|path| Path::new(path).exists()).unwrap();
            symlink(real, tools.join("cp")).unwrap();
            let path = format!("{}:{}", tools.display(), env::var("PATH").unwrap());
            command.env("PATH", path);
        }
        command
            .arg(script)
            .current_dir(self.root().join(OVERLAY))
            .env("CLIMON2_MUTATION_CARGO", self.root().join("cargo"))
            .env("CLIMON2_MUTATION_SUITE", r#"[["--workspace"]]"#)
            .env("CLIMON2_MUTATION_TIMINGS", self.root().join("timings"))
            .env("KEPT_BUILD_ROOT", self.root())
            .output()
            .unwrap()
    }

    /// [`Fixture::run`], which must pass, and the build its Cargo was given.
    fn build_given(&self) -> BTreeMap<PathBuf, String> {
        let call = fs::read_dir(self.root().join("seen")).unwrap().count();
        let output = self.run(false);
        let errors = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{errors}");
        contents(&self.root().join("seen").join(call.to_string()))
    }

    /// The copies of the warm build that the runner noted, in order.
    fn copies(&self) -> Vec<String> {
        fs::read_to_string(self.root().join("timings"))
            .unwrap()
            .lines()
            .map(|line| line.split('\t').collect::<Vec<_>>())
            .filter(|fields| fields[4] == "copy")
            .map(|fields| format!("{} {}", fields[3], fields[6]))
            .collect()
    }
}

/// `folder` and everything under it.
fn paths(folder: &Path) -> Vec<PathBuf> {
    let mut found = vec![folder.to_owned()];
    if folder.is_dir() && !folder.is_symlink() {
        for entry in fs::read_dir(folder).unwrap() {
            found.extend(paths(&entry.unwrap().path()));
        }
    }
    found
}

/// Each path in `build`, its `tmp` and the build's own folder aside, with its permissions,
/// its time and what it holds.
fn contents(build: &Path) -> BTreeMap<PathBuf, String> {
    paths(build)
        .into_iter()
        .filter(|path| path != build && !path.starts_with(build.join("tmp")))
        .map(|path| {
            let entry = path.symlink_metadata().unwrap();
            let held = if entry.is_symlink() {
                format!("link to {}", fs::read_link(&path).unwrap().display())
            } else {
                let text = if entry.is_file() {
                    fs::read_to_string(&path).unwrap()
                } else {
                    String::new()
                };
                let (time, part) = (entry.mtime(), entry.mtime_nsec());
                format!("{:o} {time}.{part} {text}", entry.mode())
            };
            (path.strip_prefix(build).unwrap().to_owned(), held)
        })
        .collect()
}

/// A worker's build goes from one mutant of a file to the next as the last one left it. The
/// first mutant of another file gets the warm build, though the build's folder is the same:
/// what the last file's mutants changed, added, removed or left in `tmp` is undone, and what
/// they did not touch is not copied again.
#[test]
fn a_build_kept_for_another_file_is_the_warm_build_again() {
    let fixture = Fixture::new();
    let warm = contents(&fixture.warm());
    let kept = fixture.root().join(KEPT);
    let untouched = ["debug/deps/b.rlib", "debug/incremental/b/s-1/part"];
    let copies = |files: [&str; 2]| files.map(|file| fs::metadata(kept.join(file)).unwrap().ino());

    fixture.change_file("first");
    fs::write(fixture.root().join("rebuild"), REBUILD).unwrap();
    assert_eq!(fixture.build_given(), warm);
    let first = copies(untouched);
    let rebuilt = contents(&kept);
    assert_ne!(rebuilt, warm);
    fs::remove_file(fixture.root().join("rebuild")).unwrap();
    assert_eq!(
        fixture.build_given(),
        rebuilt,
        "the same file's next mutant"
    );

    fixture.change_file("second");
    assert_eq!(fixture.build_given(), warm, "another file's first mutant");
    assert_eq!(fs::read_dir(kept.join("tmp")).unwrap().count(), 0);
    assert_eq!(
        copies(untouched),
        first,
        "a file no mutant changed was copied"
    );
    assert_eq!(fixture.copies(), ["warm build 0", "kept build 0"]);
    assert_eq!(contents(&fixture.warm()), warm);
}

/// A build that could not be brought back to the warm build is never used: the run fails with
/// no stage run, and so would the next until a renewal succeeds.
#[test]
fn a_renewal_that_fails_runs_no_stage_and_is_made_again() {
    let fixture = Fixture::new();
    let warm = contents(&fixture.warm());
    fixture.change_file("first");
    fs::write(fixture.root().join("rebuild"), REBUILD).unwrap();
    fixture.build_given();
    fs::remove_file(fixture.root().join("rebuild")).unwrap();

    fixture.change_file("second");
    let output = fixture.run(true);
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "{errors}");
    assert!(errors.contains("CalledProcessError"), "{errors}");
    let calls = fs::read_dir(fixture.root().join("seen")).unwrap().count();
    assert_eq!(calls, 1, "a stage ran");
    assert_eq!(fixture.build_given(), warm);
    let copies = ["warm build 0", "kept build 1", "kept build 0"];
    assert_eq!(fixture.copies(), copies);
}

/// A run that the mutator kills leaves its build in the overlay, which goes with the file, so
/// the worker starts the next file from a whole copy.
#[test]
fn a_build_lost_with_its_overlay_is_copied_whole() {
    let fixture = Fixture::new();
    let warm = contents(&fixture.warm());
    fixture.change_file("first");
    fixture.build_given();
    let overlay_build = fixture.root().join(OVERLAY).join("target/mutation-tests");
    fs::rename(fixture.root().join(KEPT), overlay_build).unwrap();
    fixture.change_file("second");
    assert_eq!(fixture.build_given(), warm);
    assert_eq!(fixture.copies(), ["warm build 0", "warm build 0"]);
}
