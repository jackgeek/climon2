//! #488 and #544: `tools/check-platforms.sh` decides, for one run of
//! check.yml, whether its macOS and Windows jobs run. A pull request into the
//! monitor links feature branch, or into one of its ticket branches, skips
//! macOS (owner decision, 2026-11-27). It runs every Windows job when its head
//! is a Stack W ticket branch (`monitor-links/win-*`), or when its change
//! affects Windows, as `tools/affected.py` decides against its base, and none
//! otherwise (owner decision, 2026-11-28). A pull request into
//! the TUI redo feature branch (#845), or into one of its ticket branches,
//! runs neither macOS nor Windows (owner decision, 2026-12-11). A pull
//! request into the TUI look feature branch (#1455), or into one of its ticket
//! branches, runs no Windows job and leaves macOS to the repository variables
//! (owner decision, 2026-12-18). Any other run leaves both to the repository
//! variables.
#![cfg(unix)]

use std::{
    env, fs,
    os::unix::fs::PermissionsExt,
    path::Path,
    process::{Command, Output},
};

const BASE: &str = "0123456789abcdef0123456789abcdef01234567";

/// What the script printed and every argument list it gave Python.
struct Run {
    macos: String,
    windows: String,
    python: Vec<String>,
}

/// Runs the script for a pull request from `head` into `base_ref` (both empty
/// for any other event), with a `python3` that records its arguments, prints
/// `windows=answer` and exits with `status`. Returns the script's output and
/// Python's argument lists.
fn script(
    event: &str,
    base_ref: &str,
    head: &str,
    answer: &str,
    status: i32,
) -> (Output, Vec<String>) {
    let fake = tempfile::tempdir().unwrap();
    let calls = fake.path().join("calls");
    let python = fake.path().join("python3");
    let body = format!(
        "#!/bin/sh\necho \"$*\" >> '{}'\necho macos=true\necho windows={answer}\nexit {status}\n",
        calls.display()
    );
    fs::write(&python, body).unwrap();
    fs::set_permissions(&python, fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!("{}:{}", fake.path().display(), env::var("PATH").unwrap());
    let output = Command::new("bash")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("../tools/check-platforms.sh"))
        .env("PATH", path)
        .env("EVENT", event)
        .env("BASE_REF", base_ref)
        .env("HEAD_REF", head)
        .env("BASE", BASE)
        .output()
        .unwrap();
    let python = fs::read_to_string(&calls)
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect();
    (output, python)
}

/// The script's answer, with a `python3` that answers `answer` and succeeds.
fn platforms(event: &str, base_ref: &str, head: &str, answer: &str) -> Run {
    let (output, python) = script(event, base_ref, head, answer, 0);
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(
        output.status.success(),
        "{stdout}{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value = |key: &str| {
        stdout
            .lines()
            .find_map(|line| line.strip_prefix(&format!("{key}=")))
            .unwrap_or_else(|| panic!("no {key} in {stdout}"))
            .to_owned()
    };
    Run {
        macos: value("macos"),
        windows: value("windows"),
        python,
    }
}

fn decided(run: &Run) -> (&str, &str) {
    (run.macos.as_str(), run.windows.as_str())
}

#[test]
fn a_run_that_is_not_a_feature_pull_request_leaves_both_to_the_switches() {
    for (event, base_ref, head) in [
        ("push", "", ""),
        ("workflow_call", "", ""),
        ("pull_request", "main", "fix/other"),
        ("pull_request", "main", "monitor-links/win-544-windows-ci"),
        ("pull_request", "main", "feature/monitor-links"),
        // A name that only resembles the feature's is not one of its branches.
        (
            "pull_request",
            "feature/monitor-links-2",
            "monitor-links/503-x",
        ),
        ("pull_request", "x/monitor-links/1", "monitor-links/503-x"),
        ("pull_request", "main", "feature/monitor-ui-redo"),
        (
            "pull_request",
            "feature/monitor-ui-redo-2",
            "monitor-ui-redo/850-x",
        ),
        (
            "pull_request",
            "x/monitor-ui-redo/1",
            "monitor-ui-redo/850-x",
        ),
        ("pull_request", "main", "feature/tui-look"),
        ("pull_request", "feature/tui-look-2", "tui-look/1460-x"),
        ("pull_request", "x/tui-look/1", "tui-look/1460-x"),
    ] {
        let run = platforms(event, base_ref, head, "true");
        assert_eq!(
            decided(&run),
            ("switch", "switch"),
            "{event} {base_ref} {head}"
        );
        assert!(run.python.is_empty(), "{event} {base_ref} {head}");
    }
}

#[test]
fn a_stack_w_pull_request_runs_every_windows_job_and_no_macos_job() {
    for base_ref in ["feature/monitor-links", "monitor-links/win-546-key-storage"] {
        let run = platforms(
            "pull_request",
            base_ref,
            "monitor-links/win-547-sockets",
            "false",
        );
        assert_eq!(decided(&run), ("off", "on"), "{base_ref}");
        assert!(run.python.is_empty(), "{base_ref}");
    }
}

#[test]
fn another_feature_pull_request_runs_windows_only_when_its_change_affects_windows() {
    for head in [
        "monitor-links/503-relay-pairing",
        "monitor-links/window-503",
        "x/monitor-links/win-503",
    ] {
        for base_ref in ["feature/monitor-links", "monitor-links/502-delete"] {
            for (answer, windows) in [("true", "on"), ("false", "off")] {
                let run = platforms("pull_request", base_ref, head, answer);
                assert_eq!(
                    decided(&run),
                    ("off", windows),
                    "{base_ref} {head} {answer}"
                );
                assert_eq!(run.python.len(), 1);
                assert!(
                    run.python[0].ends_with(&format!("/affected.py {BASE}")),
                    "{:?}",
                    run.python
                );
            }
        }
    }
}

#[test]
fn a_failed_rule_fails_the_decision() {
    let (output, python) = script(
        "pull_request",
        "feature/monitor-links",
        "monitor-links/503-relay-pairing",
        "false",
        1,
    );
    assert!(!output.status.success());
    assert!(
        !String::from_utf8_lossy(&output.stdout).contains("windows="),
        "no answer is given"
    );
    assert_eq!(python.len(), 1);
}

#[test]
fn a_tui_redo_pull_request_runs_no_macos_or_windows_job() {
    for base_ref in ["feature/monitor-ui-redo", "monitor-ui-redo/850-annotations"] {
        for head in [
            "monitor-ui-redo/851-panes",
            "monitor-ui-redo/win-851-panes",
            "fix/other",
        ] {
            // Even a pull request that changes Windows-only code skips Windows.
            let run = platforms("pull_request", base_ref, head, "true");
            assert_eq!(decided(&run), ("off", "off"), "{base_ref} {head}");
            assert!(run.python.is_empty(), "{base_ref} {head}");
        }
    }
}

#[test]
fn a_tui_look_pull_request_runs_macos_but_no_windows_job() {
    for base_ref in ["feature/tui-look", "tui-look/1460-drawers"] {
        for head in [
            "tui-look/1461-dialogs",
            "tui-look/win-1461-dialogs",
            "spec/1455-tui-web-look",
        ] {
            // Even a pull request that changes Windows-only code skips Windows.
            let run = platforms("pull_request", base_ref, head, "true");
            assert_eq!(decided(&run), ("switch", "off"), "{base_ref} {head}");
            assert!(run.python.is_empty(), "{base_ref} {head}");
        }
    }
}
