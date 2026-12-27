//! `tools/quality-scope.sh` decides, for one run of quality.yml, which
//! own-hardware gates run and what they mutate against.
//!
//! #1733: on any branch but main, a push gates only while an open pull
//! request that is not a draft has that branch as its head, and a manual run
//! can ask to select gates by changed paths, as a push does (owner decision,
//! 2026-12-20).
#![cfg(unix)]

use std::{fs, path::Path, process::Command};

const ALL: &str = "linux,windows,macos";

fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid"])
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

fn commit(dir: &Path, name: &str) -> String {
    fs::create_dir_all(dir.join(name).parent().unwrap()).unwrap();
    fs::write(dir.join(name), name).unwrap();
    git(dir, &["add", name]);
    git(dir, &["commit", "-q", "-m", name]);
    git(dir, &["rev-parse", "HEAD"])
}

/// A checkout whose `origin/main` is `main`, whose `feature` is one commit on,
/// and whose `ticket` is one commit on from that.
struct Repo {
    dir: tempfile::TempDir,
    first: String,
    main: String,
    feature: String,
    ticket: String,
}

fn repo() -> Repo {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    git(path, &["init", "-q"]);
    let first = commit(path, "first");
    let main = commit(path, "main");
    git(path, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
    let feature = commit(path, "feature");
    let ticket = commit(path, "ticket");
    Repo {
        dir,
        first,
        main,
        feature,
        ticket,
    }
}

/// The script's `sha` and `gates` outputs with `head` checked out.
fn scope(repo: &Repo, head: &str, event: &str, branch: &str, before: &str) -> (String, String) {
    scope_with(repo, head, event, branch, before, &[])
}

/// As `scope`, with the base job's other inputs (`PR`, `CHANGED`) set.
fn scope_with(
    repo: &Repo,
    head: &str,
    event: &str,
    branch: &str,
    before: &str,
    inputs: &[(&str, &str)],
) -> (String, String) {
    let output = run_scope(repo, head, event, branch, before, inputs);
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
    (value("sha"), value("gates"))
}

fn run_scope(
    repo: &Repo,
    head: &str,
    event: &str,
    branch: &str,
    before: &str,
    inputs: &[(&str, &str)],
) -> std::process::Output {
    git(repo.dir.path(), &["checkout", "-q", "--detach", head]);
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tools/quality-scope.sh");
    Command::new("bash")
        .arg(script)
        .current_dir(repo.dir.path())
        .env("EVENT", event)
        .env("REF", format!("refs/heads/{branch}"))
        .env("BEFORE", before)
        .env_remove("PR")
        .env_remove("CHANGED")
        .envs(inputs.iter().copied())
        .output()
        .unwrap()
}

/// Whether the run's Windows gate waits for its Linux gate.
fn windows_waits(output: &std::process::Output) -> bool {
    let stdout = String::from_utf8_lossy(&output.stdout);
    let waits = stdout
        .lines()
        .find_map(|line| line.strip_prefix("windows_after_linux="));
    waits.expect("a windows_after_linux line").parse().unwrap()
}

/// `repo` with an `origin/feature/web-monitor` at its feature commit.
fn web_monitor_repo() -> Repo {
    let repo = repo();
    let reference = "refs/remotes/origin/feature/web-monitor";
    git(repo.dir.path(), &["update-ref", reference, &repo.feature]);
    repo
}

/// #1432: a manual run on a branch that brings the web monitor to Windows has
/// the Linux gate and the Windows gate, each against the feature branch the
/// branch lands on, and the Windows gate waits for the Linux gate. No other
/// branch's does.
#[test]
fn a_manual_run_on_a_windows_web_monitor_branch_gates_linux_then_windows_against_its_feature() {
    let repo = web_monitor_repo();
    let manual = |branch| {
        let event = "workflow_dispatch";
        let run = run_scope(&repo, &repo.ticket, event, branch, "", &[]);
        let outcome = scope(&repo, &repo.ticket, event, branch, "");
        (outcome, windows_waits(&run))
    };
    assert_eq!(
        manual("web-monitor/win-1432-ci"),
        (outputs(&repo.feature, "linux,windows"), true)
    );
    for branch in ["web-monitor/1301-x", "x/web-monitor/win-1"] {
        let expected = (outputs(&repo.main, ALL), false);
        assert_eq!(manual(branch), expected, "{branch}");
    }
}

/// A push there, and a manual run that asks for it, select by what the branch
/// changes against the feature branch, not by the whole feature.
#[test]
fn a_windows_web_monitor_branch_selects_by_its_own_changes() {
    let repo = web_monitor_repo();
    let dir = repo.dir.path();
    let branch = "web-monitor/win-1433-server";
    // The feature itself changes Windows source.
    git(dir, &["checkout", "-q", "--detach", &repo.feature]);
    let feature = commit(dir, "crates/climon2-platform/src/pty.windows.rs");
    let reference = "refs/remotes/origin/feature/web-monitor";
    git(dir, &["update-ref", reference, &feature]);
    for (path, gates) in [
        ("docs/for-humans/x.md", ""),
        ("crates/climon2-web/src/new.rs", "linux"),
        (
            "crates/climon2-platform/src/web.windows.rs",
            "linux,windows",
        ),
    ] {
        let head = commit(dir, path);
        let push = scope(&repo, &head, "push", branch, "");
        assert_eq!(push, outputs(&feature, gates), "{path}");
        let asked = [("CHANGED", "true")];
        let manual = scope_with(&repo, &head, "workflow_dispatch", branch, "", &asked);
        assert_eq!(manual, push, "{path}");
    }
}

/// Such a branch is stale when it is more than 100 commits behind the feature
/// branch, however far `main` has moved on.
#[test]
fn a_windows_web_monitor_branch_is_stale_behind_its_feature_not_behind_main() {
    let repo = web_monitor_repo();
    let dir = repo.dir.path();
    let advance = |reference: &str| {
        let tree = git(dir, &["rev-parse", &format!("{reference}^{{tree}}")]);
        for _ in 0..101 {
            let tip = git(dir, &["rev-parse", reference]);
            let next = git(dir, &["commit-tree", &tree, "-p", &tip, "-m", "advance"]);
            git(dir, &["update-ref", reference, &next]);
        }
    };
    let push = || run_scope(&repo, &repo.ticket, "push", "web-monitor/win-1", "", &[]);
    advance("refs/remotes/origin/main");
    assert!(push().status.success());
    advance("refs/remotes/origin/feature/web-monitor");
    let stale = push();
    assert!(!stale.status.success());
    let error = String::from_utf8_lossy(&stale.stderr);
    assert!(
        error.contains("101 commits behind origin/feature/web-monitor"),
        "{error}"
    );
}

/// Outputs for a run that mutates `gates` against `sha`.
fn outputs(sha: &str, gates: &str) -> (String, String) {
    (sha.to_owned(), gates.to_owned())
}

#[test]
fn automatic_gates_use_the_whole_branch_and_only_request_relevant_machines() {
    let repo = repo();
    let dir = repo.dir.path();
    git(dir, &["checkout", "-q", "--detach", &repo.main]);
    commit(dir, "docs/research/example/worker.js");
    let mut before = commit(dir, "probes/example/src/main.rs");
    for (path, gates) in [
        ("docs/research/example/results.json", ""),
        ("site/index.html", ""),
        ("tools/test-pages.py", ""),
        ("crates/climon2-cli/tests/exec_windows.rs", "linux"),
        (
            "crates/climon2-platform/src/pty.windows.rs",
            "linux,windows",
        ),
        ("docs/research/example/another.js", "linux,windows"),
        ("crates/climon2-install/src/platform/macos.rs", ALL),
    ] {
        let head = commit(dir, path);
        let outcome = scope(&repo, &head, "push", "research/example", &before);
        assert_eq!(outcome, outputs(&repo.main, gates), "{path}");
        before = head;
    }
}

#[test]
fn moving_the_registry_without_editing_shipped_source_needs_no_native_worker() {
    let repo = repo();
    let head = commit(repo.dir.path(), "xtask/src/native-sources.txt");
    let selected = scope(&repo, &head, "push", "ci/registry", &repo.ticket);
    assert_eq!(selected, outputs(&repo.main, "linux"));
    let new_body = commit(
        repo.dir.path(),
        "crates/climon2-platform/src/new/windows.rs",
    );
    let selected = scope(&repo, &new_body, "push", "ci/registry", &head);
    assert_eq!(selected, outputs(&repo.main, ALL));
}

#[test]
fn other_branches_select_against_main_and_manual_runs_allow_every_gate() {
    let repo = repo();
    for event in ["push", "workflow_dispatch"] {
        // No feature's branches have a rule of their own: not the web monitor's,
        // and no longer the TUI look's, which landed (#2153).
        for branch in [
            "fix/other",
            "feature/web-monitor",
            "web-monitor/1301-x",
            "feature/tui-look",
            "tui-look/1460-drawers",
        ] {
            let outcome = scope(&repo, &repo.ticket, event, branch, &repo.feature);
            let gates = if event == "push" { "linux" } else { ALL };
            assert_eq!(outcome, outputs(&repo.main, gates), "{event} {branch}");
        }
    }
}

#[test]
fn main_selects_against_the_commit_before_the_push() {
    let repo = repo();
    let outcome = scope(&repo, &repo.main, "push", "main", &repo.first);
    assert_eq!(outcome, outputs(&repo.first, "linux"));
    // A push that created the branch, or a manual run, names no commit before it.
    for before in ["", "0000000000000000000000000000000000000000"] {
        let outcome = scope(&repo, &repo.main, "push", "main", before);
        assert_eq!(outcome, outputs(&repo.first, "linux"), "{before:?}");
    }
}

#[test]
fn stale_branches_require_an_explicit_run_with_the_original_merge_base() {
    let repo = repo();
    let dir = repo.dir.path();
    let mut main = repo.main.clone();
    let tree = git(dir, &["rev-parse", "origin/main^{tree}"]);
    for count in 1..=101 {
        main = git(dir, &["commit-tree", &tree, "-p", &main, "-m", "advance"]);
        if count >= 100 {
            git(dir, &["update-ref", "refs/remotes/origin/main", &main]);
            let push = run_scope(&repo, &repo.ticket, "push", "fix/topic", &repo.feature, &[]);
            assert_eq!(push.status.success(), count == 100);
            if count == 101 {
                assert!(push.stdout.is_empty());
                assert!(String::from_utf8_lossy(&push.stderr).contains("101"));
            }
        }
    }
    assert_eq!(
        scope(&repo, &repo.ticket, "workflow_dispatch", "fix/topic", ""),
        outputs(&repo.main, ALL)
    );
}

#[test]
fn a_push_gates_only_while_a_pull_request_that_is_not_a_draft_has_the_branch() {
    let repo = repo();
    for (pr, gates) in [
        ("none", ""),
        ("draft", ""),
        ("ready", "linux"),
        // A failed look-up: any doubt runs the gates.
        ("", "linux"),
    ] {
        let outcome = scope_with(
            &repo,
            &repo.ticket,
            "push",
            "fix/topic",
            &repo.feature,
            &[("PR", pr)],
        );
        assert_eq!(outcome, outputs(&repo.main, gates), "{pr:?}");
    }
    // Main and manual runs never ask.
    let main = scope_with(
        &repo,
        &repo.main,
        "push",
        "main",
        &repo.first,
        &[("PR", "none")],
    );
    assert_eq!(main, outputs(&repo.first, "linux"));
    let manual = scope_with(
        &repo,
        &repo.ticket,
        "workflow_dispatch",
        "fix/topic",
        "",
        &[("PR", "draft")],
    );
    assert_eq!(manual, outputs(&repo.main, ALL));
}

#[test]
fn a_manual_run_with_changed_paths_selects_the_gates_a_push_would() {
    let repo = repo();
    let dir = repo.dir.path();
    let outcome = scope_with(
        &repo,
        &repo.ticket,
        "workflow_dispatch",
        "fix/topic",
        "",
        &[("CHANGED", "true")],
    );
    assert_eq!(outcome, outputs(&repo.main, "linux"));
    let native = commit(dir, "crates/climon2-platform/src/pty.windows.rs");
    let outcome = scope_with(
        &repo,
        &native,
        "workflow_dispatch",
        "fix/topic",
        "",
        &[("CHANGED", "true")],
    );
    assert_eq!(outcome, outputs(&repo.main, "linux,windows"));
}
