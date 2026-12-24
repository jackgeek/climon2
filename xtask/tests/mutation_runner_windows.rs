#![cfg(windows)]
//! What `tools/test-mutation.py` does on Windows only: a worker's build is kept from one
//! mutated file to the next, and each run of a named suite has a timeout of its own.

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

/// A stand-in for Cargo: journals each call's working folder, arguments and the overlay it
/// finds there, notes each test run in its target folder, and fails what
/// `MUTATION_RUNNER_FAILURE` names: a subcommand, where `test` is a run of tests, or
/// `build`, a test build in which a crate does not compile.
const CARGO: &str = r#"
import json, os, sys
from pathlib import Path

arguments = sys.argv[1:]
overlay = Path("overlay")
call = {
    "folder": os.getcwd(),
    "arguments": arguments,
    "overlay": overlay.read_text() if overlay.is_file() else None,
}
with open(os.environ["MUTATION_RUNNER_JOURNAL"], "a") as journal:
    journal.write(json.dumps(call) + "\n")
called = "build" if "--no-run" in arguments else arguments[0]
if called == os.environ.get("MUTATION_RUNNER_FAILURE"):
    if called == "build":
        print("error: could not compile `alpha` (lib) due to 1 previous error", file=sys.stderr)
        sys.exit(101)
    sys.exit(1)
if arguments[0] == "test":
    target = Path(arguments[arguments.index("--target-dir") + 1])
    target.mkdir(parents=True, exist_ok=True)
    with open(target / "built", "a") as built:
        built.write(call["overlay"] or "in place")
        built.write("\n")
"#;

/// The suite the fixture's runs name: one `cargo test` run for each of its two packages.
const SUITE: &str = r#"[["-p","alpha"],["-p","beta"]]"#;

fn python() -> std::ffi::OsString {
    std::env::var_os("CLIMON2_QUALITY_PYTHON").unwrap_or_else(|| "python".into())
}

/// One call of the stand-in Cargo.
#[derive(Debug, serde::Deserialize)]
struct Call {
    folder: PathBuf,
    arguments: Vec<String>,
    overlay: Option<String>,
}

impl Call {
    fn target(&self) -> PathBuf {
        let at = self
            .arguments
            .iter()
            .position(|argument| argument == "--target-dir")
            .unwrap();
        PathBuf::from(&self.arguments[at + 1])
    }

    /// The subcommand and the package it names.
    fn names(&self) -> (&str, &str) {
        let at = self
            .arguments
            .iter()
            .position(|argument| argument == "-p")
            .unwrap();
        (&self.arguments[0], &self.arguments[at + 1])
    }
}

/// A scratch root with the warm build workers copy, a lock file, a stand-in Cargo and its
/// journal.
struct Fixture {
    temp: tempfile::TempDir,
    failure: Option<&'static str>,
    suite: &'static str,
}

impl Fixture {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(temp.path()).unwrap();
        let baseline = root.join("target/mutation-tests");
        fs::create_dir_all(&baseline).unwrap();
        fs::write(baseline.join("seed"), "baseline").unwrap();
        fs::write(root.join("Cargo.lock"), "one").unwrap();
        fs::write(root.join("cargo.py"), CARGO).unwrap();
        let python = python();
        let launcher = format!("@\"{}\" \"%~dp0cargo.py\" %*\r\n", python.display());
        fs::write(root.join("cargo.cmd"), launcher).unwrap();
        Self {
            temp,
            failure: None,
            suite: SUITE,
        }
    }

    /// The root, without the `\\?\` prefix a canonical path has.
    fn root(&self) -> PathBuf {
        let root = fs::canonicalize(self.temp.path()).unwrap();
        PathBuf::from(root.to_str().unwrap().trim_start_matches(r"\\?\"))
    }

    fn kept(&self) -> PathBuf {
        self.root().join("target/mutation-kept/worker-0")
    }

    /// The overlay the mutator's run `run` gives worker 0, holding a private copy of
    /// `source` alone; the overlay of any earlier run is gone, as the mutator removes it.
    fn overlay(&self, run: &str, source: &str) -> PathBuf {
        let workers = self.root().join("target/mutation-workers");
        let _ = fs::remove_dir_all(&workers);
        let overlay = workers.join(format!("run-{run}")).join("worker-0");
        let source = overlay.join(source);
        fs::create_dir_all(source.parent().unwrap()).unwrap();
        fs::write(&source, "").unwrap();
        let package = source.parent().unwrap().parent().unwrap();
        fs::write(package.join("Cargo.toml"), "").unwrap();
        fs::write(overlay.join("overlay"), run).unwrap();
        overlay
    }

    fn command(&self, arguments: &[&str], folder: &Path) -> Command {
        let script = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join("tools/test-mutation.py");
        let mut command = Command::new(python());
        command
            .arg(script)
            .args(arguments)
            .current_dir(folder)
            .env("CLIMON2_MUTATION_CARGO", self.root().join("cargo.cmd"))
            .env("CLIMON2_MUTATION_SUITE", self.suite)
            .env("MUTATION_RUNNER_JOURNAL", self.root().join("calls"))
            .env_remove("CLIMON2_MUTATION_STAGE_TIMEOUTS")
            .env_remove("CLIMON2_MUTATION_TIMINGS")
            .env_remove("MUTATION_RUNNER_FAILURE");
        if let Some(failure) = self.failure {
            command.env("MUTATION_RUNNER_FAILURE", failure);
        }
        command
    }

    /// Runs a mutant of `source` in the overlay of the mutator's run `run`, and returns
    /// the calls of Cargo it made.
    fn mutant(&self, run: &str, source: &str) -> Vec<Call> {
        let journal = self.root().join("calls");
        let _ = fs::remove_file(&journal);
        let output = self
            .command(&[], &self.overlay(run, source))
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        fs::read_to_string(journal)
            .unwrap_or_default()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    /// The overlays whose test runs the kept build holds, in order.
    fn built(&self) -> Vec<String> {
        fs::read_to_string(self.kept().join("t/built"))
            .unwrap()
            .lines()
            .map(str::to_owned)
            .collect()
    }
}

#[test]
fn a_worker_builds_in_one_place_whichever_overlay_it_has() {
    let fixture = Fixture::new();
    let kept = fixture.kept();
    for run in ["first", "second"] {
        let calls = fixture.mutant(run, "crates/alpha/src/lib.rs");
        let names: Vec<_> = calls.iter().map(Call::names).collect();
        assert_eq!(names, [("test", "alpha"), ("test", "beta")]);
        for call in &calls {
            assert_eq!(call.folder, kept.join("w"), "{call:?}");
            assert_eq!(call.target(), kept.join("t"), "{call:?}");
            assert_eq!(call.overlay.as_deref(), Some(run), "{call:?}");
        }
    }
    // The warm build was copied once, and both runs built in that copy.
    assert_eq!(fixture.built(), ["first", "first", "second", "second"]);
    assert_eq!(fs::read_to_string(kept.join("t/seed")).unwrap(), "baseline");
    let baseline = fixture.root().join("target/mutation-tests");
    assert!(
        !baseline.join("built").exists(),
        "a worker built in the warm build"
    );
}

#[test]
fn a_worker_has_cargo_forget_the_package_of_the_file_it_mutated_last() {
    let fixture = Fixture::new();
    let kept = fixture.kept();
    let names = |calls: &[Call]| -> Vec<(String, String)> {
        let names = calls.iter().map(Call::names);
        names.map(|(a, b)| (a.to_owned(), b.to_owned())).collect()
    };
    let pairs = |pairs: &[(&str, &str)]| -> Vec<(String, String)> {
        let pairs = pairs.iter();
        pairs
            .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
            .collect()
    };

    let first = fixture.mutant("first", "crates/alpha/src/lib.rs");
    assert_eq!(names(&first), pairs(&[("test", "alpha"), ("test", "beta")]));

    // Another file of the same package: its other targets may hold the last mutant.
    let second = fixture.mutant("second", "crates/alpha/src/other.rs");
    assert_eq!(
        names(&second),
        pairs(&[("clean", "alpha"), ("test", "alpha"), ("test", "beta")])
    );
    assert_eq!(second[0].folder, kept.join("w"));
    assert_eq!(second[0].target(), kept.join("t"));
    assert_eq!(second[0].overlay.as_deref(), Some("second"));

    // A file of another package, whose tests then come first, after the build of the
    // run they moved past.
    let third = fixture.mutant("third", "crates/beta/src/lib.rs");
    let moved = [("test", "alpha"), ("test", "beta"), ("test", "alpha")];
    assert_eq!(
        names(&third),
        pairs(&[&[("clean", "alpha")][..], &moved[..]].concat())
    );

    // The same file again, as for the next mutant of one file: nothing to forget.
    let fourth = fixture.mutant("fourth", "crates/beta/src/lib.rs");
    assert_eq!(names(&fourth), pairs(&moved));
    assert_eq!(fixture.built().len(), 10);
}

#[test]
fn a_kept_build_cargo_cannot_clean_starts_again_from_the_warm_build() {
    let mut fixture = Fixture::new();
    fixture.mutant("first", "crates/alpha/src/lib.rs");
    fixture.failure = Some("clean");
    fixture.mutant("second", "crates/alpha/src/other.rs");
    assert_eq!(fixture.built(), ["second", "second"]);
    let seed = fixture.kept().join("t/seed");
    assert_eq!(fs::read_to_string(seed).unwrap(), "baseline");
}

#[test]
fn a_changed_lock_file_starts_the_kept_build_again_with_nothing_to_forget() {
    let fixture = Fixture::new();
    fixture.mutant("first", "crates/alpha/src/lib.rs");
    fs::write(fixture.root().join("Cargo.lock"), "two").unwrap();
    let calls = fixture.mutant("second", "crates/alpha/src/other.rs");
    assert!(
        calls.iter().all(|call| call.names().0 == "test"),
        "{calls:?}"
    );
    assert_eq!(fixture.built(), ["second", "second"]);
}

#[test]
fn each_run_of_a_named_suite_is_given_a_timeout_of_its_own() {
    let fixture = Fixture::new();
    let root = fixture.root();
    let timeouts = root.join("measured.json");
    let cargo = root.join("cargo.cmd");
    let arguments = [
        root.to_str().unwrap(),
        cargo.to_str().unwrap(),
        "10",
        timeouts.to_str().unwrap(),
        "crates/alpha/src/lib.rs",
    ];
    let output = fixture.command(&arguments, &root).output().unwrap();
    assert!(output.status.success(), "{output:?}");
    let measured: std::collections::BTreeMap<String, f64> =
        serde_json::from_str(&fs::read_to_string(timeouts).unwrap()).unwrap();
    let keys: Vec<_> = measured.keys().map(String::as_str).collect();
    assert_eq!(keys, ["-p alpha", "-p beta", "suite"]);
    // The stand-in's runs take no time, so each has the least a run of a named suite gets.
    assert_eq!(measured["-p alpha"], 60.0);
    assert_eq!(measured["-p beta"], 60.0);
    assert!(measured["suite"] < 60.0, "{measured:?}");
}

#[test]
fn a_run_of_unit_and_integration_tests_is_made_as_two_each_with_its_timeout() {
    let mut fixture = Fixture::new();
    fixture.suite =
        r#"[["-p","alpha","--lib","--bins","--test","one","--test","two"],["-p","beta"]]"#;
    let root = fixture.root();
    let timeouts = root.join("measured.json");
    let cargo = root.join("cargo.cmd");
    let arguments = [
        root.to_str().unwrap(),
        cargo.to_str().unwrap(),
        "10",
        timeouts.to_str().unwrap(),
        "crates/beta/src/lib.rs",
    ];
    let output = fixture.command(&arguments, &root).output().unwrap();
    assert!(output.status.success(), "{output:?}");
    let measured: std::collections::BTreeMap<String, f64> =
        serde_json::from_str(&fs::read_to_string(timeouts).unwrap()).unwrap();
    let keys: Vec<_> = measured.keys().map(String::as_str).collect();
    assert_eq!(
        keys,
        [
            "-p alpha --lib --bins",
            "-p alpha --test one --test two",
            "-p beta",
            "suite"
        ]
    );

    // A mutant makes the same runs, its own package's first.
    let calls = fixture.mutant("first", "crates/alpha/src/lib.rs");
    let selections: Vec<_> = calls
        .iter()
        .map(|call| {
            let end = call.arguments.iter().position(|a| a == "--locked").unwrap();
            call.arguments[1..end].join(" ")
        })
        .collect();
    assert_eq!(
        selections,
        [
            "-p alpha --lib --bins",
            "-p alpha --test one --test two",
            "-p beta"
        ]
    );
}

/// The stage timeouts file `text` holds, by stage.
fn timeouts(text: &str) -> std::collections::BTreeMap<String, f64> {
    serde_json::from_str(text).unwrap()
}

/// The mutator runs the unmutated suite itself, unloaded, before any worker starts. Where
/// `CLIMON2_MUTATION_MEASURE` gives a timeout factor, that run times the suite's runs and
/// writes their timeouts, so the gate makes no run of the suite only to time it. A
/// worker's run applies what was written and writes nothing.
#[test]
fn the_mutators_own_run_of_the_suite_measures_the_timeouts_where_asked() {
    let fixture = Fixture::new();
    let root = fixture.root();
    let file = root.join("measured.json");
    let run = |folder: &Path| {
        fixture
            .command(&[], folder)
            .env("CLIMON2_MUTATION_STAGE_TIMEOUTS", &file)
            .env("CLIMON2_MUTATION_MEASURE", "10")
            .output()
            .unwrap()
    };

    let output = run(&root);
    assert!(output.status.success(), "{output:?}");
    let measured = timeouts(&fs::read_to_string(&file).unwrap());
    let keys: Vec<_> = measured.keys().map(String::as_str).collect();
    assert_eq!(keys, ["-p alpha", "-p beta", "suite"]);
    assert_eq!(measured["-p alpha"], 60.0);
    // It ran in the warm build, in place.
    let built = fs::read_to_string(root.join("target/mutation-tests/built")).unwrap();
    assert!(built.lines().all(|line| line == "in place"), "{built}");

    let written = r#"{"-p alpha": 61.0, "-p beta": 61.0, "suite": 600.0}"#;
    fs::write(&file, written).unwrap();
    let output = run(&fixture.overlay("first", "crates/alpha/src/lib.rs"));
    assert!(output.status.success(), "{output:?}");
    assert_eq!(fs::read_to_string(&file).unwrap(), written);
}

/// A suite that fails unmutated fails the mutator's own run, measuring or not.
#[test]
fn a_measuring_run_of_a_failing_suite_fails() {
    let mut fixture = Fixture::new();
    fixture.failure = Some("test");
    let root = fixture.root();
    let output = fixture
        .command(&[], &root)
        .env(
            "CLIMON2_MUTATION_STAGE_TIMEOUTS",
            root.join("measured.json"),
        )
        .env("CLIMON2_MUTATION_MEASURE", "10")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1), "{output:?}");
}

/// A test may start a program that an earlier run of the suite builds, as the CLI's
/// tests start the daemon. A kept build holds that program as some earlier mutant or
/// gate left it, or not at all once Cargo forgot its package.
#[test]
fn a_run_moved_first_follows_the_builds_of_the_runs_it_moved_past() {
    let fixture = Fixture::new();
    let calls = fixture.mutant("first", "crates/beta/src/lib.rs");
    let made: Vec<_> = calls
        .iter()
        .map(|call| {
            let only_builds = call.arguments.iter().any(|argument| argument == "--no-run");
            (call.names().1, only_builds)
        })
        .collect();
    assert_eq!(made, [("alpha", true), ("beta", false), ("alpha", false)]);
    for call in &calls {
        assert_eq!(call.target(), fixture.kept().join("t"), "{call:?}");
    }
}

/// #1886: what tests write in the warm build comes and goes while a worker copies it, so
/// the copy leaves it out; and a run says how it ended, as any failure of it looks like a
/// kill to the mutator.
#[test]
fn the_copy_leaves_out_the_tests_folders_and_a_run_records_how_it_ended() {
    let mut fixture = Fixture::new();
    let root = fixture.root();
    let scratch = root.join("target/mutation-tests/tmp");
    fs::create_dir_all(scratch.join("packaged-one")).unwrap();
    let record = root.join("record");
    let source = "crates/alpha/src/lib.rs";
    fs::create_dir_all(root.join(source).parent().unwrap()).unwrap();
    fs::write(root.join(source), "original").unwrap();
    // Tests that pass, a build that does not compile, tests that fail, and an overlay the
    // runner cannot make sense of.
    for (failure, broken, end) in [
        (None, false, "passed"),
        (Some("build"), false, "killed build -p alpha exit 101"),
        (Some("test"), false, "killed test -p alpha exit 1"),
        (None, true, "failed RuntimeError"),
    ] {
        let _ = fs::remove_dir_all(&record);
        fs::create_dir(&record).unwrap();
        fixture.failure = failure;
        let overlay = fixture.overlay("one", source);
        if broken {
            fs::remove_file(overlay.join(source)).unwrap();
        }
        let output = fixture
            .command(&[], &overlay)
            .env("CLIMON2_MUTATION_RECORD", &record)
            .output()
            .unwrap();
        assert_eq!(output.status.success(), end == "passed", "{output:?}");
        let run = fs::read_dir(&record)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .find(|path| path.extension().is_some_and(|extension| extension == "run"))
            .unwrap();
        let text = fs::read_to_string(run).unwrap();
        assert!(text.lines().last().unwrap().starts_with(end), "{text}");
    }
    let copy = fixture.kept().join("t");
    assert_eq!(fs::read_to_string(copy.join("seed")).unwrap(), "baseline");
    assert_eq!(fs::read_dir(copy.join("tmp")).unwrap().count(), 0);
}

/// The part of the pinned mutator that `tools/check-mutation-workspace.py` uses.
const WORKERS: &str = r#"
import shutil

def new_run_dir(root):
    directory = root / "target" / "mutation-workers" / "run-check"
    directory.mkdir(parents=True)
    return directory

def create_workers(run, root, relative, original, count):
    worker = run / "worker-0"
    worker.mkdir()
    return [worker]

def _copy_importer(worker, root, source):
    pass

def worker_count(sites, requested):
    return sites

def delete_tree(run):
    shutil.rmtree(run)
"#;

/// A stand-in for Cargo whose build of a package takes 400 seconds of the hook clock where
/// its target folder does not hold the package yet, and one where it does.
const SLOW_CARGO: &str = r#"
import os, sys
from pathlib import Path

arguments = sys.argv[1:]
target = Path(arguments[arguments.index("--target-dir") + 1])
built = target / ("built-" + arguments[arguments.index("-p") + 1])
if arguments[0] == "clean":
    built.unlink(missing_ok=True)
elif "--no-run" in arguments:
    clock = Path(os.environ["CLIMON2_MUTATION_CLOCK"])
    passed = 1000 if built.exists() else 400000
    built.touch()
    clock.write_text(f"={int(clock.read_text()[1:]) + passed}")
"#;

/// #2168: the mutator ends a mutant's whole run at a limit taken from a run in the warm
/// build, so a worker's first mutant must not have to build everything. The kept build it
/// finds is made before the mutator starts, here where the gate removed the last one.
#[test]
fn a_workers_first_mutant_builds_only_what_the_mutant_changed() {
    let fixture = Fixture::new();
    let root = fixture.root();
    let source = "crates/alpha/src/lib.rs";
    fs::create_dir_all(root.join("crates/alpha/src")).unwrap();
    fs::write(root.join(source), "original").unwrap();
    fs::write(root.join("cargo.py"), SLOW_CARGO).unwrap();
    fs::create_dir_all(root.join(".metrics")).unwrap();
    fs::create_dir_all(root.join("stand-in/mutator")).unwrap();
    fs::write(root.join("stand-in/mutator/__init__.py"), "").unwrap();
    fs::write(root.join("stand-in/mutator/workers.py"), WORKERS).unwrap();
    let clock = root.join("clock");
    fs::write(&clock, "=0").unwrap();
    let runs = r#"{"crates/alpha/src/lib.rs": [["-p","alpha"]]}"#;

    let check = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("tools/check-mutation-workspace.py");
    let warm = r#"{"workers": 1, "sources": ["crates/alpha/src/lib.rs"]}"#;
    let output = Command::new(python())
        .arg(check)
        .arg(&root)
        .arg(root.join("cargo.cmd"))
        .arg(source)
        .current_dir(&root)
        .env("PYTHONPATH", root.join("stand-in"))
        .env("CLIMON2_MUTATION_SUITE", SUITE)
        .env("CLIMON2_MUTATION_RUNS", runs)
        .env("CLIMON2_MUTATION_WARM", warm)
        .env("CLIMON2_MUTATION_CLOCK", &clock)
        .env_remove("CLIMON2_TEST_JOBS")
        .env_remove("CLIMON2_MUTATION_TIMINGS")
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");

    fs::write(&clock, "=0").unwrap();
    let timeouts = root.join("timeouts.json");
    fs::write(&timeouts, r#"{"suite": 300.0}"#).unwrap();
    let output = fixture
        .command(&[], &fixture.overlay("one", source))
        .env("CLIMON2_MUTATION_RUNS", runs)
        .env("CLIMON2_MUTATION_CLOCK", &clock)
        .env("CLIMON2_MUTATION_STAGE_TIMEOUTS", &timeouts)
        .env_remove("CLIMON2_TEST_JOBS")
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    // Its build took one second of the limit, not 400.
    assert_eq!(fs::read_to_string(&clock).unwrap(), "=1000");
}
