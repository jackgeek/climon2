//! `tools/check-mutation-workspace.py` with a stand-in Cargo and a stand-in for the
//! pinned mutator's `workers` module, which makes the overlay.
#![cfg(unix)]

use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::Path,
    process::{Command, Output},
};

/// A stand-in for Cargo: it journals its arguments and its folder, and what the build
/// it was pointed at holds of the gate's warm build. It leaves its mark there, so a
/// shared build would show in the gate's own. It fails where `WORKSPACE_CHECK_FAIL` is
/// set.
const CARGO: &str = r#"#!/bin/sh
for last do :; done
printf '%s|%s|%s\n' "$*" "$(basename "$PWD")" "$(cat "$last/warm-proof" 2>/dev/null)" \
    >> "$WORKSPACE_CHECK_JOURNAL"
mkdir -p "$last" && printf 'checked' > "$last/warm-proof"
if [ -n "$WORKSPACE_CHECK_FAIL" ]; then echo 'test broken ... FAILED'; exit 101; fi
"#;

/// The part of the pinned mutator the script uses: an overlay is a folder under
/// `target/mutation-workers` that links the workspace's files.
const WORKERS: &str = r#"
import shutil

def new_run_dir(root):
    directory = root / "target" / "mutation-workers" / "run-proof"
    directory.mkdir(parents=True)
    return directory

def create_workers(run, root, relative, original, count):
    worker = run / "worker-0"
    worker.mkdir()
    (worker / "tools").symlink_to(root / "tools")
    return [worker]

def _copy_importer(worker, root, source):
    pass

def delete_tree(run):
    shutil.rmtree(run)
"#;

struct Checked {
    output: Output,
    calls: Vec<String>,
    warm: String,
    overlays_left: bool,
}

/// Runs the script on a workspace whose warm build holds `warm-proof`.
fn check(fail: bool) -> Checked {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let warm = root.join("target/mutation-tests");
    fs::create_dir_all(&warm).unwrap();
    fs::write(warm.join("warm-proof"), "warm").unwrap();
    fs::create_dir_all(root.join("src")).unwrap();
    fs::write(root.join("src/lib.rs"), "").unwrap();
    fs::create_dir_all(root.join(".metrics")).unwrap();
    fs::create_dir_all(root.join("stand-in/mutator")).unwrap();
    fs::write(root.join("stand-in/mutator/__init__.py"), "").unwrap();
    fs::write(root.join("stand-in/mutator/workers.py"), WORKERS).unwrap();
    let tools = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("tools");
    std::os::unix::fs::symlink(&tools, root.join("tools")).unwrap();
    let staged = root.join("cargo.staged");
    fs::write(&staged, CARGO).unwrap();
    // Only an external `cp` opens the executable for writing (ETXTBSY).
    let cargo = root.join("cargo");
    let copied = Command::new("cp")
        .arg(&staged)
        .arg(&cargo)
        .status()
        .unwrap();
    assert!(copied.success());
    fs::set_permissions(&cargo, fs::Permissions::from_mode(0o755)).unwrap();
    let journal = root.join("calls");
    let mut command = Command::new(
        std::env::var_os("CLIMON2_QUALITY_PYTHON").unwrap_or_else(|| "python3".into()),
    );
    command
        .arg(tools.join("check-mutation-workspace.py"))
        .arg(&root)
        .arg(&cargo)
        .arg("src/lib.rs")
        .current_dir(&root)
        .env("PYTHONPATH", root.join("stand-in"))
        .env("WORKSPACE_CHECK_JOURNAL", &journal)
        .env_remove("CLIMON2_MUTATION_SUITE")
        .env_remove("CLIMON2_TEST_JOBS")
        .env_remove("WORKSPACE_CHECK_FAIL");
    if fail {
        command.env("WORKSPACE_CHECK_FAIL", "yes");
    }
    let output = command.output().unwrap();
    Checked {
        output,
        calls: fs::read_to_string(&journal)
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect(),
        warm: fs::read_to_string(warm.join("warm-proof")).unwrap(),
        overlays_left: root.join("target/mutation-workers/run-proof").exists(),
    }
}

/// Gate speed-up (2026-12-02): the check runs in the overlay, in a build of the
/// overlay's own that starts as a copy of the gate's warm build, as a mutant's worker
/// does. It used to start from nothing and build every crate again, which took a minute.
/// The gate's own build is left as it was, and the overlay is removed.
#[test]
fn the_unmutated_suite_runs_in_an_overlay_that_starts_from_the_warm_build() {
    let checked = check(false);
    let text = String::from_utf8_lossy(&checked.output.stdout);
    assert!(checked.output.status.success(), "{text}");
    assert!(text.contains("Verified unmutated workspace in a real mutation overlay."));
    assert_eq!(
        checked.calls,
        ["test --workspace --locked --target-dir target/mutation-tests|worker-0|warm"]
    );
    assert_eq!(
        checked.warm, "warm",
        "the check built in the gate's own build"
    );
    assert!(!checked.overlays_left);
}

/// A suite that fails in the overlay fails the check with the suite's status and output.
#[test]
fn a_suite_that_fails_in_the_overlay_fails_the_check() {
    let checked = check(true);
    assert_eq!(checked.output.status.code(), Some(101));
    let text = String::from_utf8_lossy(&checked.output.stderr);
    assert!(text.contains("test broken ... FAILED"), "{text}");
    assert!(!checked.overlays_left);
}
