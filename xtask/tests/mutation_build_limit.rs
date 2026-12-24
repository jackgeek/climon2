//! #2168: the mutator ends a mutant's whole run, its build included, at a limit it takes
//! from a run in the warm build. So the Windows workers' kept builds are made before it
//! starts, and a run it ends in a build all the same can be reported with the build's time
//! and the limit. What a warm build saves a mutant is tested in `mutation_runner_windows.rs`.
#![cfg(unix)]

use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Command, Output},
};

/// A stand-in for Cargo. It journals the worker whose build it is given and its arguments up
/// to `--locked`, moves the hook clock on by 45 seconds, and fails where the arguments hold
/// `BUILD_LIMIT_FAIL`.
const CARGO: &str = r#"#!/bin/sh
worker=$(printf '%s' "$*" | sed -n 's|.*/\(worker-[0-9]*\)/t.*|\1|p')
printf '%s: %s\n' "$worker" "$*" | sed 's/ --locked.*--no-run/ (build)/; s/ --locked.*//' \
    >> "$BUILD_LIMIT_JOURNAL"
if [ -n "$CLIMON2_MUTATION_CLOCK" ]; then
    read -r before < "$CLIMON2_MUTATION_CLOCK"
    printf '=%s\n' "$((${before#=} + 45000))" > "$CLIMON2_MUTATION_CLOCK"
fi
if [ -n "$BUILD_LIMIT_FAIL" ]; then
    case "$worker: $*" in *"$BUILD_LIMIT_FAIL"*) echo 'no such crate'; exit 101 ;; esac
fi
"#;

/// Calls `warm_workers` with a link in the place of a junction, which only Windows has.
const WARM: &str = r#"
import importlib.util, json, sys
from pathlib import Path

script, root, cargo, count, *sources = sys.argv[1:]
spec = importlib.util.spec_from_file_location("test_mutation", script)
mutation = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mutation)

def junction(link, overlay):
    link.unlink(missing_ok=True)
    link.symlink_to(overlay)
    return link

mutation.junction = junction
root = Path(root)
raise SystemExit(mutation.warm_workers(cargo, root, root / "overlay", int(count), sources))
"#;

struct Fixture {
    temp: tempfile::TempDir,
}

impl Fixture {
    fn new() -> Self {
        let fixture = Self {
            temp: tempfile::tempdir().unwrap(),
        };
        let root = fixture.root();
        fs::create_dir(root.join("overlay")).unwrap();
        fs::create_dir_all(root.join("target/mutation-tests")).unwrap();
        fs::write(root.join("target/mutation-tests/seed"), "warm").unwrap();
        fs::write(root.join("cargo.staged"), CARGO).unwrap();
        // Only an external `cp` opens the executable for writing (ETXTBSY).
        let copied = Command::new("cp")
            .arg(root.join("cargo.staged"))
            .arg(root.join("cargo"))
            .status()
            .unwrap();
        assert!(copied.success());
        fs::set_permissions(root.join("cargo"), fs::Permissions::from_mode(0o755)).unwrap();
        fixture
    }

    fn root(&self) -> PathBuf {
        self.temp.path().canonicalize().unwrap()
    }

    /// Python with none of the settings of a gate that runs this test.
    fn python(&self) -> Command {
        let mut command = Command::new(
            std::env::var_os("CLIMON2_QUALITY_PYTHON").unwrap_or_else(|| "python3".into()),
        );
        for (name, _) in std::env::vars_os() {
            if name.to_string_lossy().starts_with("CLIMON2_") {
                command.env_remove(name);
            }
        }
        command
            .current_dir(self.root())
            .env("BUILD_LIMIT_JOURNAL", self.root().join("calls"))
            .env("CLIMON2_MUTATION_CARGO", self.root().join("cargo"));
        command
    }

    fn warm(&self, count: &str, sources: &[&str], fail: &str) -> Output {
        self.python()
            .args(["-c", WARM])
            .arg(script())
            .arg(self.root())
            .arg(self.root().join("cargo"))
            .arg(count)
            .args(sources)
            .env("CLIMON2_MUTATION_SUITE", r#"[["-p","one"],["-p","two"]]"#)
            .env(
                "CLIMON2_MUTATION_RUNS",
                r#"{"crates/own/src/lib.rs": [["-p","tool","--no-run"],["-p","own"]]}"#,
            )
            .env("BUILD_LIMIT_FAIL", fail)
            .output()
            .unwrap()
    }

    /// Cargo's calls so far, sorted: the workers' builds are made at the same time.
    fn calls(&self) -> Vec<String> {
        let text = fs::read_to_string(self.root().join("calls")).unwrap_or_default();
        let mut calls: Vec<_> = text.lines().map(str::to_owned).collect();
        calls.sort();
        calls
    }
}

fn script() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("tools/test-mutation.py")
}

#[test]
fn each_workers_build_is_made_with_the_test_builds_its_mutants_run() {
    let fixture = Fixture::new();
    let output = fixture.warm("2", &["crates/own/src/lib.rs"], "");
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        fixture.calls(),
        [
            "worker-0: test -p own (build)",
            "worker-0: test -p tool (build)",
            "worker-1: test -p own (build)",
            "worker-1: test -p tool (build)",
        ]
    );
    for worker in ["worker-0", "worker-1"] {
        let seed = fixture
            .root()
            .join("target/mutation-kept")
            .join(worker)
            .join("t/seed");
        assert_eq!(fs::read_to_string(seed).unwrap(), "warm");
        let said = String::from_utf8_lossy(&output.stderr);
        let line = format!("Made the build of {worker} warm: ");
        assert!(said.contains(&line), "{said}");
    }

    // A source with no runs of its own has the suite's.
    let fixture = Fixture::new();
    let sources = ["crates/own/src/lib.rs", "crates/a/src/lib.rs"];
    assert!(fixture.warm("1", &sources, "").status.success());
    assert_eq!(fixture.calls().len(), 4, "{:?}", fixture.calls());
}

/// The kept build still holds what the last gate's last mutant built.
#[test]
fn a_kept_build_forgets_its_last_mutant_before_it_is_made_warm() {
    let fixture = Fixture::new();
    assert!(
        fixture
            .warm("1", &["crates/own/src/lib.rs"], "")
            .status
            .success()
    );
    let kept = fixture.root().join("target/mutation-kept/worker-0");
    fs::write(kept.join("mutated"), "crates/old/src/lib.rs").unwrap();
    fs::remove_file(fixture.root().join("calls")).unwrap();
    assert!(
        fixture
            .warm("1", &["crates/own/src/lib.rs"], "")
            .status
            .success()
    );
    assert_eq!(
        fixture.calls()[0],
        "worker-0: clean",
        "{:?}",
        fixture.calls()
    );
    assert!(!kept.join("mutated").exists());
}

#[test]
fn an_unchanged_build_that_fails_is_named_and_fails_the_check() {
    let fixture = Fixture::new();
    let output = fixture.warm("2", &["crates/own/src/lib.rs"], "worker-1: test -p own");
    assert_eq!(output.status.code(), Some(101), "{output:?}");
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(
        said.contains("no such crate\n\nThe unchanged build of worker-1 failed."),
        "{said}"
    );
}

/// The mutator's baseline records the limit, and a mutant's run when each thing it did began.
#[test]
fn the_limit_and_the_start_of_each_build_and_test_are_recorded() {
    let fixture = Fixture::new();
    let root = fixture.root();
    let record = root.join("record");
    fs::create_dir(&record).unwrap();
    let clock = root.join("clock");
    let run = |folder: &Path| {
        fs::write(&clock, "=0\n").unwrap();
        let output = fixture
            .python()
            .arg(script())
            .current_dir(folder)
            .env("CLIMON2_MUTATION_CLOCK", &clock)
            .env("CLIMON2_MUTATION_RECORD", &record)
            .env("CLIMON2_MUTATION_TIMEOUT_FACTOR", "10")
            .env("CLIMON2_MUTATION_STAGE_TIMEOUTS", root.join("timeouts"))
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
    };
    fs::write(root.join("timeouts"), r#"{"suite": 6000.0}"#).unwrap();

    // Its build and its tests take 45 seconds each.
    run(&root);
    assert_eq!(fs::read_to_string(record.join("limit")).unwrap(), "900.0");

    let overlay = root.join("target/mutation-workers/run-proof/worker-0");
    for workspace in [&root, &overlay] {
        let package = workspace.join("crates/own");
        fs::create_dir_all(package.join("src")).unwrap();
        fs::write(package.join("Cargo.toml"), "").unwrap();
        fs::write(package.join("src/lib.rs"), "").unwrap();
    }
    run(&overlay);
    let file = fs::read_dir(&record)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| path.extension().is_some_and(|extension| extension == "run"))
        .unwrap();
    let text = fs::read_to_string(file).unwrap();
    let begun: Vec<_> = text
        .lines()
        .filter(|line| line.starts_with("at ") || line.starts_with("running "))
        .collect();
    assert_eq!(
        begun,
        [
            "at 0.0",
            "running copy warm build",
            "at 0.0",
            "running build --lib",
            "at 45.0",
            "running test --lib",
            "at 90.0",
            "running build --workspace",
            "at 135.0",
            "running test --workspace",
        ]
    );
    // The mutant's own timeouts hold: the limit is the mutator's alone.
    assert_eq!(fs::read_to_string(record.join("limit")).unwrap(), "900.0");
}
