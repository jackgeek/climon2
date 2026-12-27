//! #488, #544, #1662 and #1663: `tools/check-platforms.sh` decides, for one
//! run of check.yml, which of its macOS and Windows jobs run.
//!
//! Each system has four tiers (#1662, #1663; owner decisions on #1662 and
//! #1663, 2026-12-21). A run that is not a pull request (a push to main, a
//! tag, a release) is `full` on both: every job, the full test suite among
//! them. A pull request is `platform` on a system its change affects, as
//! `tools/affected.py` decides against its base, and `smoke` (Release
//! artifact and Smoke alone) on the other; it is `full` on a system when it
//! changes a test file only that system compiles and the platform tier does
//! not run (#2009). A pull request into a feature
//! branch, `feature/*`, is `platform` on Windows when its change affects
//! Windows and `off` otherwise (#1612 point 11), and `off` on macOS whatever
//! it changes: it does not wait for GitHub's macOS machines (owner decision,
//! 2026-12-22, #1940). The push that merges it into the feature branch is
//! `platform` on macOS when what it changed affects macOS, and runs nothing
//! else: `linux=off`.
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
    linux: String,
    macos: String,
    windows: String,
    python: Vec<String>,
}

/// What the stand-in `tools/affected.py` answers: whether the change affects
/// macOS and Windows, and whether it needs their full tests.
#[derive(Clone, Copy)]
struct Affects {
    macos: bool,
    windows: bool,
    macos_full: bool,
    windows_full: bool,
}

const NEITHER: Affects = Affects {
    macos: false,
    windows: false,
    macos_full: false,
    windows_full: false,
};
const BOTH: Affects = Affects {
    macos: true,
    windows: true,
    ..NEITHER
};

/// Runs the script for a pull request into `base_ref` (empty for any other
/// event), with a `python3` that records its arguments, prints
/// `answer` and exits with `status`. Returns the script's output and Python's
/// argument lists.
fn script(event: &str, base_ref: &str, answer: Affects, status: i32) -> (Output, Vec<String>) {
    script_of(event, base_ref, answer, status, &[])
}

/// `script`, with `more` variables set as well.
fn script_of(
    event: &str,
    base_ref: &str,
    answer: Affects,
    status: i32,
    more: &[(&str, &str)],
) -> (Output, Vec<String>) {
    let fake = tempfile::tempdir().unwrap();
    let calls = fake.path().join("calls");
    let python = fake.path().join("python3");
    let body = format!(
        "#!/bin/sh\necho \"$*\" >> '{}'\necho macos={}\necho windows={}\necho macos_full={}\necho windows_full={}\nexit {status}\n",
        calls.display(),
        answer.macos,
        answer.windows,
        answer.macos_full,
        answer.windows_full,
    );
    fs::write(&python, body).unwrap();
    fs::set_permissions(&python, fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!("{}:{}", fake.path().display(), env::var("PATH").unwrap());
    let output = Command::new("bash")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("../tools/check-platforms.sh"))
        .env("PATH", path)
        .env("EVENT", event)
        .env("BASE_REF", base_ref)
        .env("BASE", BASE)
        .env_remove("REF")
        .env_remove("BEFORE")
        .env_remove("RELEASE")
        .env_remove("HEAD_REF")
        .envs(more.iter().copied())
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
fn platforms(event: &str, base_ref: &str, answer: Affects) -> Run {
    let (output, python) = script(event, base_ref, answer, 0);
    answered(output, python)
}

/// A successful run's answers.
fn answered(output: Output, python: Vec<String>) -> Run {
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
        linux: value("linux"),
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
/// macOS and Windows job, the full test suites among them, without asking the
/// rule.
#[test]
fn a_run_that_is_no_pull_request_runs_the_full_tier_on_both_systems() {
    for event in ["push", "workflow_call", "workflow_dispatch"] {
        let run = platforms(event, "", NEITHER);
        assert_eq!(decided(&run), ("full", "full"), "{event}");
        assert!(run.python.is_empty(), "{event}");
    }
}

/// A pull request runs the platform tier on each system only when its change
/// affects that system, and otherwise that system's always tier alone.
#[test]
fn a_pull_request_runs_a_systems_platform_tier_only_when_it_affects_that_system() {
    for base_ref in [
        "main",
        "bundle/platform-timing-1",
        // No feature's ticket branches have a rule of their own: not the web
        // monitor's, and no longer the TUI look's, which landed (#2153).
        "web-monitor/1301-x",
        "tui-look/1460-drawers",
        // A name that only resembles a feature's is not one of its branches.
        "x/feature/1",
    ] {
        for (macos, windows) in [(false, false), (true, false), (false, true), (true, true)] {
            let run = platforms(
                "pull_request",
                base_ref,
                Affects {
                    macos,
                    windows,
                    ..NEITHER
                },
            );
            let tier = |affected| if affected { "platform" } else { "smoke" };
            assert_eq!(
                decided(&run),
                (tier(macos), tier(windows)),
                "{base_ref} {macos} {windows}"
            );
            asked_once(&run);
        }
    }
}

/// #2009: a pull request that changes a test file only one system compiles,
/// and no job of the platform tier runs, has that system's full tier. The
/// other system keeps the tier its own answer gives it.
#[test]
fn a_pull_request_runs_a_systems_full_tier_when_it_needs_its_full_tests() {
    for base_ref in ["main", "bundle/platform-timing-1"] {
        for affects in [false, true] {
            let windows = Affects {
                windows: affects,
                windows_full: true,
                ..NEITHER
            };
            let run = platforms("pull_request", base_ref, windows);
            assert_eq!(decided(&run), ("smoke", "full"), "{base_ref} {affects}");
            asked_once(&run);
            let macos = Affects {
                macos: affects,
                macos_full: true,
                ..NEITHER
            };
            let run = platforms("pull_request", base_ref, macos);
            assert_eq!(decided(&run), ("full", "smoke"), "{base_ref} {affects}");
        }
    }
}

/// #2009: a feature's pull requests and pushes keep their own rules. What
/// needs a system's full tests changes none of their tiers.
#[test]
fn a_features_runs_are_the_same_whatever_needs_full_tests() {
    for (macos, windows) in [(false, false), (true, false), (false, true), (true, true)] {
        let without = Affects {
            macos,
            windows,
            ..NEITHER
        };
        let with = Affects {
            macos_full: true,
            windows_full: true,
            ..without
        };
        for base_ref in ["feature/web-monitor", "feature/anything"] {
            let expected = platforms("pull_request", base_ref, without);
            let run = platforms("pull_request", base_ref, with);
            assert_eq!(decided(&run), decided(&expected), "{base_ref}");
        }
        let push = |answer| pushed("refs/heads/feature/web-monitor", Some(BASE), answer);
        assert_eq!(decided(&push(with)), decided(&push(without)));
    }
}

/// #1612 point 11, #1663, #1940: a pull request into any feature branch, the
/// web monitor's among them, runs Windows's platform tier
/// when its change affects Windows, and no macOS job whatever it changes.
#[test]
fn a_feature_pull_request_runs_windows_when_affected_and_never_macos() {
    for base_ref in ["feature/web-monitor", "feature/anything"] {
        for (macos, windows) in [(false, false), (true, false), (false, true), (true, true)] {
            let run = platforms(
                "pull_request",
                base_ref,
                Affects {
                    macos,
                    windows,
                    ..NEITHER
                },
            );
            let tier = |affected| if affected { "platform" } else { "off" };
            assert_eq!(
                decided(&run),
                ("off", tier(windows)),
                "{base_ref} {macos} {windows}"
            );
            asked_once(&run);
            assert_eq!(run.linux, "full", "a pull request runs its Linux jobs");
        }
    }
}

/// #1432: a pull request from a branch `web-monitor/win-*` runs every Windows
/// job, whatever it changes and wherever it goes; its Linux and macOS jobs
/// follow the rules of its base. No other branch's name has a rule.
#[test]
fn a_pull_request_that_brings_the_web_monitor_to_windows_runs_every_windows_job() {
    let from = |head: &str, base_ref: &str, answer| {
        let more = [("HEAD_REF", head)];
        let (output, python) = script_of("pull_request", base_ref, answer, 0, &more);
        answered(output, python)
    };
    for answer in [NEITHER, BOTH] {
        for (base_ref, macos) in [
            ("feature/web-monitor", "off"),
            ("main", if answer.macos { "platform" } else { "smoke" }),
        ] {
            let run = from("web-monitor/win-1432-ci", base_ref, answer);
            assert_eq!(decided(&run), (macos, "full"), "{base_ref}");
            assert_eq!(run.linux, "full", "{base_ref}");
        }
    }
    for head in [
        "web-monitor/1301-x",
        "web-monitor/window",
        "x/web-monitor/win-1",
        "",
    ] {
        let run = from(head, "feature/web-monitor", NEITHER);
        assert_eq!(decided(&run), ("off", "off"), "{head:?}");
    }
}

/// The script's answer for a push to `reference` that replaced `before`.
fn pushed(reference: &str, before: Option<&str>, answer: Affects) -> Run {
    let mut more = vec![("REF", reference)];
    more.extend(before.map(|value| ("BEFORE", value)));
    let (output, python) = script_of("push", "", answer, 0, &more);
    assert!(output.status.success(), "{output:?}");
    answered(output, python)
}

/// #1940: the push that merges a pull request into a feature branch runs the
/// macOS jobs the pull request left out, when what the push changed affects
/// macOS, as `tools/affected.py` decides against the commit it replaced. It
/// runs no Linux and no Windows job: the pull request ran those.
#[test]
fn a_push_to_a_feature_branch_runs_macos_alone_for_what_it_changed() {
    const BEFORE: &str = "89abcdef0123456789abcdef0123456789abcdef";
    for reference in [
        "refs/heads/feature/web-monitor",
        "refs/heads/feature/anything/below",
    ] {
        for (affects, macos) in [
            (BOTH, "platform"),
            (
                Affects {
                    macos: true,
                    windows: false,
                    ..NEITHER
                },
                "platform",
            ),
            (
                Affects {
                    macos: false,
                    windows: true,
                    ..NEITHER
                },
                "off",
            ),
            (NEITHER, "off"),
        ] {
            let run = pushed(reference, Some(BEFORE), affects);
            assert_eq!(decided(&run), (macos, "off"), "{reference}");
            assert_eq!(run.linux, "off", "{reference}");
            assert_eq!(run.python.len(), 1, "{:?}", run.python);
            assert!(
                run.python[0].ends_with(&format!("/affected.py {BEFORE}")),
                "{:?}",
                run.python
            );
        }
        // With no earlier commit to compare with, the macOS jobs run.
        for before in [
            None,
            Some(""),
            Some("0000000000000000000000000000000000000000"),
        ] {
            let run = pushed(reference, before, NEITHER);
            assert_eq!(decided(&run), ("platform", "off"), "{reference} {before:?}");
            assert_eq!(run.linux, "off");
            assert!(run.python.is_empty(), "{:?}", run.python);
        }
    }
}

/// #1940: only a feature branch's push is cut down. A push to main, to a tag
/// or to a branch whose name only resembles a feature's runs everything.
#[test]
fn a_push_to_any_other_ref_runs_every_job() {
    for reference in [
        "refs/heads/main",
        "refs/tags/v1.2.3",
        "refs/tags/feature/x",
        "refs/heads/x/feature/y",
        "refs/heads/features",
    ] {
        let run = pushed(reference, Some(BASE), NEITHER);
        assert_eq!(decided(&run), ("full", "full"), "{reference}");
        assert_eq!(run.linux, "full", "{reference}");
        assert!(run.python.is_empty(), "{reference}");
    }
}

/// #1940: a failed rule fails a feature branch's push too, so a push whose
/// macOS jobs could not be chosen is never taken for one that needed none.
#[test]
fn a_failed_rule_fails_a_feature_pushs_decision() {
    let more = [
        ("REF", "refs/heads/feature/web-monitor"),
        ("BEFORE", "89abcdef0123456789abcdef0123456789abcdef"),
    ];
    let (output, python) = script_of("push", "", BOTH, 1, &more);
    assert!(!output.status.success());
    assert!(!String::from_utf8_lossy(&output.stdout).contains("macos="));
    assert_eq!(python.len(), 1);
}

#[test]
fn a_failed_rule_fails_the_decision() {
    for base_ref in ["main", "feature/web-monitor"] {
        let (output, python) = script("pull_request", base_ref, NEITHER, 1);
        assert!(!output.status.success(), "{base_ref}");
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            !stdout.contains("windows=") && !stdout.contains("macos="),
            "no answer is given: {stdout}"
        );
        assert_eq!(python.len(), 1);
    }
}

/// The machine each attempt of the run's macOS jobs asks for, from attempt 1:
/// the script's `macos_runners` list without its unused entry 0.
fn macos_runners(event: &str, reference: Option<&str>, release: Option<&str>) -> Vec<String> {
    let mut more = Vec::new();
    more.extend(reference.map(|value| ("REF", value)));
    more.extend(release.map(|value| ("RELEASE", value)));
    let (output, _) = script_of(event, "main", NEITHER, 0, &more);
    assert!(output.status.success(), "{output:?}");
    let stdout = String::from_utf8(output.stdout).unwrap();
    let list = stdout
        .lines()
        .find_map(|line| line.strip_prefix("macos_runners="))
        .unwrap_or_else(|| panic!("no macos_runners in {stdout}"));
    let list: Vec<Option<String>> = serde_json::from_str(list).expect(list);
    assert_eq!(list[0], None, "no attempt is numbered 0");
    list.into_iter().skip(1).map(Option::unwrap).collect()
}

/// #1914: GitHub ends a macOS job it has no runner for, and a job cannot
/// change machine while it waits. Rerunning the failed jobs starts the next
/// attempt, and each attempt of a pull request's or of main's macOS jobs asks
/// for the next hosted machine in turn: `macos-15`, then `macos-15-intel`,
/// whose machines are a pool apart from the scarce Apple silicon ones, then
/// `macos-26`, and round again, for every attempt GitHub allows (50 reruns).
#[test]
fn each_attempt_of_a_pull_request_or_of_main_asks_for_the_next_hosted_macos_machine() {
    for (event, reference) in [
        ("pull_request", "refs/pull/7/merge"),
        ("push", "refs/heads/main"),
        // #1940: a feature branch's push moves on as well.
        ("push", "refs/heads/feature/web-monitor"),
    ] {
        for release in [None, Some("false")] {
            let runners = macos_runners(event, Some(reference), release);
            assert_eq!(runners.len(), 51, "{event}");
            for (at, runner) in runners.iter().enumerate() {
                let expected = ["macos-15", "macos-15-intel", "macos-26"][at % 3];
                assert_eq!(runner, expected, "{event} attempt {}", at + 1);
            }
        }
    }
}

/// #1914: a tag and a release are built and tested on `macos-15` alone,
/// whichever attempt it is: the list is empty, and a job with no entry asks
/// for `macos-15` (xtask/tests/workflows/macos.rs). So is any run the rule
/// does not name, such as a push to another branch or one with no ref.
#[test]
fn a_tag_a_release_and_any_other_run_never_leave_macos_15() {
    for (event, reference, release) in [
        ("push", Some("refs/tags/v1.2.3"), Some("true")),
        ("push", Some("refs/tags/v1.2.3"), Some("false")),
        ("push", Some("refs/tags/v1.2.3"), None),
        ("push", Some("refs/heads/main"), Some("true")),
        ("pull_request", Some("refs/pull/7/merge"), Some("true")),
        ("push", Some("refs/heads/mainline"), None),
        ("push", Some("refs/tags/refs/heads/main"), None),
        ("push", None, None),
        ("workflow_dispatch", Some("refs/heads/main"), None),
        ("workflow_call", Some("refs/heads/main"), None),
    ] {
        let runners = macos_runners(event, reference, release);
        assert!(
            runners.is_empty(),
            "{event} {reference:?} {release:?}: {runners:?}"
        );
    }
}
