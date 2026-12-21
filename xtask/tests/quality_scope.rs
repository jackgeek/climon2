//! #488: `tools/quality-scope.sh` decides, for one run of quality.yml, which
//! own-hardware gates run and what they mutate against. On the monitor links
//! feature's branches (`feature/monitor-links` and its ticket branches,
//! `monitor-links/*`) a push runs no gate. A manual run on a ticket branch
//! runs the Linux gate alone against the feature branch; a manual run on the
//! feature branch runs every gate against main (owner decisions, 2026-11-27).
//! A manual run on a Stack W ticket branch (`monitor-links/win-*`) runs the
//! Linux and the Windows gate, both against the feature branch (owner
//! decisions, 2026-11-28). The TUI redo feature's
//! branches (`feature/monitor-ui-redo` and `monitor-ui-redo/*`, #845) are
//! gated the same way, with no Windows exception (owner decision, 2026-12-11).
//! The TUI look feature's branches (`feature/tui-look` and `tui-look/*`,
//! #1455) are gated as the TUI redo's, except that a manual run on a ticket
//! branch runs the Linux and the macOS gate (owner decision, 2026-12-18).
//!
//! #1733: on any other branch but main, a push gates only while an open pull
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

/// A checkout whose `origin/main` is `main`, whose `origin/feature/monitor-links`
/// `origin/feature/monitor-ui-redo` and `origin/feature/tui-look` are `feature`,
/// one commit on, and whose
/// `ticket` is one commit on from that.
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
    git(
        path,
        &[
            "update-ref",
            "refs/remotes/origin/feature/monitor-links",
            "HEAD",
        ],
    );
    git(
        path,
        &[
            "update-ref",
            "refs/remotes/origin/feature/monitor-ui-redo",
            "HEAD",
        ],
    );
    git(
        path,
        &["update-ref", "refs/remotes/origin/feature/tui-look", "HEAD"],
    );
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
        ("crates/climon2-cli/tests/exec_windows.rs", "linux"),
        (
            "crates/climon2-platform/src/pty/windows.rs",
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
fn a_push_to_the_features_branches_runs_no_gate() {
    let repo = repo();
    for (head, branch) in [
        (&repo.ticket, "monitor-links/489-link-crate"),
        (&repo.ticket, "monitor-links/win-544-windows-ci"),
        (&repo.feature, "feature/monitor-links"),
        (&repo.ticket, "monitor-ui-redo/850-annotations"),
        (&repo.ticket, "monitor-ui-redo/win-850-annotations"),
        (&repo.feature, "feature/monitor-ui-redo"),
        (&repo.ticket, "tui-look/1460-drawers"),
        (&repo.feature, "feature/tui-look"),
    ] {
        let (_, gates) = scope(&repo, head, "push", branch, &repo.main);
        assert_eq!(gates, "", "{branch}");
    }
}

#[test]
fn a_manual_run_on_a_ticket_branch_runs_linux_against_the_feature_branch() {
    let repo = repo();
    let outcome = scope(
        &repo,
        &repo.ticket,
        "workflow_dispatch",
        "monitor-links/489-link-crate",
        "",
    );
    assert_eq!(outcome, outputs(&repo.feature, "linux"));
}

#[test]
fn a_manual_run_on_a_stack_w_branch_runs_linux_and_windows_against_the_feature_branch() {
    let repo = repo();
    let outcome = scope(
        &repo,
        &repo.ticket,
        "workflow_dispatch",
        "monitor-links/win-544-windows-ci",
        "",
    );
    assert_eq!(outcome, outputs(&repo.feature, "linux,windows"));
}

#[test]
fn a_manual_run_on_the_feature_branch_runs_every_gate_against_main() {
    let repo = repo();
    let outcome = scope(
        &repo,
        &repo.feature,
        "workflow_dispatch",
        "feature/monitor-links",
        "",
    );
    assert_eq!(outcome, outputs(&repo.main, ALL));
}

#[test]
fn a_manual_run_on_a_tui_redo_ticket_branch_runs_linux_against_its_feature_branch() {
    let repo = repo();
    for branch in [
        "monitor-ui-redo/850-annotations",
        // The TUI redo has no Stack W: a win- name gets no Windows gate.
        "monitor-ui-redo/win-850-annotations",
    ] {
        let outcome = scope(&repo, &repo.ticket, "workflow_dispatch", branch, "");
        assert_eq!(outcome, outputs(&repo.feature, "linux"), "{branch}");
    }
}

#[test]
fn a_manual_run_on_the_tui_redo_feature_branch_runs_every_gate_against_main() {
    let repo = repo();
    let outcome = scope(
        &repo,
        &repo.feature,
        "workflow_dispatch",
        "feature/monitor-ui-redo",
        "",
    );
    assert_eq!(outcome, outputs(&repo.main, ALL));
}

#[test]
fn a_manual_run_on_a_tui_look_ticket_branch_runs_linux_and_macos_against_its_feature_branch() {
    let repo = repo();
    for branch in [
        "tui-look/1460-drawers",
        // The TUI look has no Stack W: a win- name gets no Windows gate.
        "tui-look/win-1460-drawers",
    ] {
        let outcome = scope(&repo, &repo.ticket, "workflow_dispatch", branch, "");
        assert_eq!(outcome, outputs(&repo.feature, "linux,macos"), "{branch}");
    }
}

#[test]
fn a_manual_run_on_the_tui_look_feature_branch_runs_every_gate_against_main() {
    let repo = repo();
    let outcome = scope(
        &repo,
        &repo.feature,
        "workflow_dispatch",
        "feature/tui-look",
        "",
    );
    assert_eq!(outcome, outputs(&repo.main, ALL));
}

#[test]
fn other_branches_select_against_main_and_manual_runs_allow_every_gate() {
    let repo = repo();
    for event in ["push", "workflow_dispatch"] {
        // A name that only resembles the feature's is not one of its branches.
        for branch in [
            "fix/other",
            "feature/monitor-links-2",
            "x/monitor-links/1",
            "win-544",
            "x/monitor-links/win-544",
            "feature/monitor-ui-redo-2",
            "x/monitor-ui-redo/1",
            "feature/tui-look-2",
            "x/tui-look/1",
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
    let native = commit(dir, "crates/climon2-platform/src/pty/windows.rs");
    let outcome = scope_with(
        &repo,
        &native,
        "workflow_dispatch",
        "fix/topic",
        "",
        &[("CHANGED", "true")],
    );
    assert_eq!(outcome, outputs(&repo.main, "linux,windows"));
    // The features' branches keep their own rules.
    let outcome = scope_with(
        &repo,
        &repo.ticket,
        "workflow_dispatch",
        "tui-look/1460-drawers",
        "",
        &[("CHANGED", "true")],
    );
    assert_eq!(outcome, outputs(&repo.feature, "linux,macos"));
}
