//! #488, #544 and #1662: `tools/check-platforms.sh` decides, for one run of
//! check.yml, which of its macOS and Windows jobs run.
//!
//! macOS has four tiers (#1662; owner decision on #1662, 2026-12-21). A run
//! that is not a pull request (a push to main, a tag, a release) is `full`:
//! every macOS job, the full test suite among them. A pull request is
//! `platform` when its change affects macOS, as `tools/affected.py` decides
//! against its base, and `smoke` (Release artifact and Smoke alone)
//! otherwise.
//!
//! A pull request into the monitor links feature branch, or into one of its
//! ticket branches, skips macOS (owner decision, 2026-11-27). It runs every
//! Windows job when its head is a Stack W ticket branch
//! (`monitor-links/win-*`), or when its change affects Windows, and none
//! otherwise (owner decision, 2026-11-28). A pull request into the TUI redo
//! feature branch (#845), or into one of its ticket branches, runs neither
//! macOS nor Windows (owner decision, 2026-12-11). A pull request into the TUI
//! look feature branch (#1455), or into one of its ticket branches, runs no
//! Windows job and gets any pull request's macOS tier (owner decision,
//! 2026-12-18). Any other run leaves Windows to the repository variables.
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

/// What the stand-in `tools/affected.py` answers: whether the change affects
/// macOS and Windows.
#[derive(Clone, Copy)]
struct Affects {
    macos: bool,
    windows: bool,
}

const NEITHER: Affects = Affects {
    macos: false,
    windows: false,
};
const BOTH: Affects = Affects {
    macos: true,
    windows: true,
};

/// Runs the script for a pull request from `head` into `base_ref` (both empty
/// for any other event), with a `python3` that records its arguments, prints
/// `answer` and exits with `status`. Returns the script's output and Python's
/// argument lists.
fn script(
    event: &str,
    base_ref: &str,
    head: &str,
    answer: Affects,
    status: i32,
) -> (Output, Vec<String>) {
    let fake = tempfile::tempdir().unwrap();
    let calls = fake.path().join("calls");
    let python = fake.path().join("python3");
    let body = format!(
        "#!/bin/sh\necho \"$*\" >> '{}'\necho macos={}\necho windows={}\nexit {status}\n",
        calls.display(),
        answer.macos,
        answer.windows,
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
fn platforms(event: &str, base_ref: &str, head: &str, answer: Affects) -> Run {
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

/// A pull request asks the rule once, about the change since its base.
fn asked_once(run: &Run) {
    assert_eq!(run.python.len(), 1, "{:?}", run.python);
    assert!(
        run.python[0].ends_with(&format!("/affected.py {BASE}")),
        "{:?}",
        run.python
    );
}

/// A push to main, a tag and a release are no pull request: they run every
/// macOS job, the full test suite among them, without asking the rule.
#[test]
fn a_run_that_is_no_pull_request_runs_the_full_macos_tier() {
    for event in ["push", "workflow_call", "workflow_dispatch"] {
        let run = platforms(event, "", "", NEITHER);
        assert_eq!(decided(&run), ("full", "switch"), "{event}");
        assert!(run.python.is_empty(), "{event}");
    }
}

/// A pull request runs the platform tier on macOS only when its change affects
/// macOS, and otherwise the always tier alone; Windows stays with its switch.
#[test]
fn a_pull_request_runs_the_macos_platform_tier_only_when_it_affects_macos() {
    for (base_ref, head) in [
        ("main", "fix/other"),
        ("main", "monitor-links/win-544-windows-ci"),
        ("main", "feature/monitor-links"),
        // A name that only resembles a feature's is not one of its branches.
        ("feature/monitor-links-2", "monitor-links/503-x"),
        ("x/monitor-links/1", "monitor-links/503-x"),
        ("main", "feature/monitor-ui-redo"),
        ("feature/monitor-ui-redo-2", "monitor-ui-redo/850-x"),
        ("x/monitor-ui-redo/1", "monitor-ui-redo/850-x"),
        ("main", "feature/tui-look"),
        ("feature/tui-look-2", "tui-look/1460-x"),
        ("x/tui-look/1", "tui-look/1460-x"),
        ("feature/web-monitor", "web-monitor/1301-x"),
    ] {
        for (answer, macos) in [(BOTH, "platform"), (NEITHER, "smoke")] {
            let run = platforms("pull_request", base_ref, head, answer);
            assert_eq!(decided(&run), (macos, "switch"), "{base_ref} {head}");
            asked_once(&run);
        }
        let windows_only = Affects {
            macos: false,
            windows: true,
        };
        let run = platforms("pull_request", base_ref, head, windows_only);
        assert_eq!(decided(&run), ("smoke", "switch"), "{base_ref} {head}");
    }
}

#[test]
fn a_stack_w_pull_request_runs_every_windows_job_and_no_macos_job() {
    for base_ref in ["feature/monitor-links", "monitor-links/win-546-key-storage"] {
        for answer in [BOTH, NEITHER] {
            let run = platforms(
                "pull_request",
                base_ref,
                "monitor-links/win-547-sockets",
                answer,
            );
            assert_eq!(decided(&run), ("off", "on"), "{base_ref}");
        }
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
            for (windows, answer) in [(true, "on"), (false, "off")] {
                // Even a change that affects macOS runs no macOS job.
                let affects = Affects {
                    macos: true,
                    windows,
                };
                let run = platforms("pull_request", base_ref, head, affects);
                assert_eq!(
                    decided(&run),
                    ("off", answer),
                    "{base_ref} {head} {windows}"
                );
                asked_once(&run);
            }
        }
    }
}

#[test]
fn a_failed_rule_fails_the_decision() {
    for base_ref in ["main", "feature/monitor-links"] {
        let (output, python) = script(
            "pull_request",
            base_ref,
            "monitor-links/503-relay-pairing",
            NEITHER,
            1,
        );
        assert!(!output.status.success(), "{base_ref}");
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            !stdout.contains("windows=") && !stdout.contains("macos="),
            "no answer is given: {stdout}"
        );
        assert_eq!(python.len(), 1);
    }
}

#[test]
fn a_tui_redo_pull_request_runs_no_macos_or_windows_job() {
    for base_ref in ["feature/monitor-ui-redo", "monitor-ui-redo/850-annotations"] {
        for head in [
            "monitor-ui-redo/851-panes",
            "monitor-ui-redo/win-851-panes",
            "fix/other",
        ] {
            // Even a pull request that changes platform code skips both.
            let run = platforms("pull_request", base_ref, head, BOTH);
            assert_eq!(decided(&run), ("off", "off"), "{base_ref} {head}");
        }
    }
}

#[test]
fn a_tui_look_pull_request_runs_its_macos_tier_but_no_windows_job() {
    for base_ref in ["feature/tui-look", "tui-look/1460-drawers"] {
        for head in [
            "tui-look/1461-dialogs",
            "tui-look/win-1461-dialogs",
            "spec/1455-tui-web-look",
        ] {
            // Even a pull request that changes Windows-only code skips Windows.
            for (answer, macos) in [(BOTH, "platform"), (NEITHER, "smoke")] {
                let run = platforms("pull_request", base_ref, head, answer);
                assert_eq!(decided(&run), (macos, "off"), "{base_ref} {head}");
                asked_once(&run);
            }
        }
    }
}
