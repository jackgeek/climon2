//! #1914: `tools/runner-machine.sh` holds a job's name to the machine that ran
//! it. check.yml's macOS jobs ask for a different hosted machine on each
//! attempt, so each job fails unless the processor is the one its runner label
//! names, and writes the label, the processor and the attempt in its summary.
#![cfg(unix)]

use std::{
    env, fs,
    os::unix::fs::PermissionsExt,
    path::Path,
    process::{Command, Output},
};

/// Runs the script for `label` on a machine whose `uname -m` prints `machine`.
/// Returns its output and the job summary it wrote.
fn machine(label: &str, machine: &str, attempt: &str) -> (Output, String) {
    let fake = tempfile::tempdir().unwrap();
    let uname = fake.path().join("uname");
    fs::write(&uname, format!("#!/bin/sh\necho {machine}\n")).unwrap();
    fs::set_permissions(&uname, fs::Permissions::from_mode(0o755)).unwrap();
    let summary = fake.path().join("summary");
    let path = format!("{}:{}", fake.path().display(), env::var("PATH").unwrap());
    let output = Command::new("bash")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("../tools/runner-machine.sh"))
        .env("PATH", path)
        .env("RUNNER_LABEL", label)
        .env("GITHUB_RUN_ATTEMPT", attempt)
        .env("GITHUB_STEP_SUMMARY", &summary)
        .output()
        .unwrap();
    (output, fs::read_to_string(summary).unwrap_or_default())
}

#[test]
fn the_summary_names_the_machine_its_processor_and_the_attempt() {
    for (label, uname, attempt, line) in [
        (
            "macos-15",
            "arm64",
            "1",
            "Ran on `macos-15`: Apple silicon (arm64), attempt 1 of this run.\n",
        ),
        (
            "macos-26",
            "arm64",
            "2",
            "Ran on `macos-26`: Apple silicon (arm64), attempt 2 of this run.\n",
        ),
        (
            "macos-15-intel",
            "x86_64",
            "3",
            "Ran on `macos-15-intel`: Intel (x86_64), attempt 3 of this run.\n",
        ),
        (
            "ubuntu-24.04",
            "x86_64",
            "1",
            "Ran on `ubuntu-24.04`: x86-64 (x86_64), attempt 1 of this run.\n",
        ),
    ] {
        let (output, summary) = machine(label, uname, attempt);
        assert!(output.status.success(), "{label}: {output:?}");
        assert_eq!(summary, line, "{label}");
        assert_eq!(String::from_utf8_lossy(&output.stdout), line, "{label}");
    }
}

/// A job never passes under a label whose processor it did not run on, and
/// writes no summary that says it did.
#[test]
fn a_machine_with_another_processor_than_its_label_names_fails_the_job() {
    for (label, uname) in [
        ("macos-15", "x86_64"),
        ("macos-26", "x86_64"),
        ("macos-15-intel", "arm64"),
        ("ubuntu-24.04", "aarch64"),
    ] {
        let (output, summary) = machine(label, uname, "1");
        assert_eq!(output.status.code(), Some(1), "{label}: {output:?}");
        assert_eq!(summary, "", "{label}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains(&format!("but this machine is {uname}")),
            "{stderr}"
        );
    }
}

/// A label the script has no rule for fails, so a new machine in
/// `tools/check-platforms.sh` cannot run a job unchecked.
#[test]
fn a_label_with_no_rule_fails_the_job() {
    for label in ["macos-26-intel", "macos-14", "self-hosted", ""] {
        let (output, summary) = machine(label, "arm64", "1");
        assert_eq!(output.status.code(), Some(1), "{label}: {output:?}");
        assert_eq!(summary, "", "{label}");
    }
}
