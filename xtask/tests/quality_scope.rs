//! #488: `tools/quality-scope.sh` decides, for one run of quality.yml, which
//! own-hardware gates run and what they mutate against. On the monitor links
//! feature's branches (`feature/monitor-links` and its ticket branches,
//! `monitor-links/*`) a push runs no gate. A manual run on a ticket branch
//! runs the Linux gate alone against the feature branch; a manual run on the
//! feature branch runs every gate against main (owner decisions, 2026-11-27).
//! A manual run on a Stack W ticket branch (`monitor-links/win-*`) runs the
//! Linux gate and then, once it has passed, the Windows gate, both against
//! the feature branch (owner decisions, 2026-11-28). The TUI redo feature's
//! branches (`feature/monitor-ui-redo` and `monitor-ui-redo/*`, #845) are
//! gated the same way, with no Windows exception (owner decision, 2026-12-11).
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
/// and `origin/feature/monitor-ui-redo` are `feature`, one commit on, and whose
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
    let ticket = commit(path, "ticket");
    Repo {
        dir,
        first,
        main,
        feature,
        ticket,
    }
}

/// The script's `sha`, `gates` and `windows_after_linux` outputs with `head`
/// checked out.
fn scope(
    repo: &Repo,
    head: &str,
    event: &str,
    branch: &str,
    before: &str,
) -> (String, String, String) {
    let output = run_scope(repo, head, event, branch, before);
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
    (value("sha"), value("gates"), value("windows_after_linux"))
}

fn run_scope(
    repo: &Repo,
    head: &str,
    event: &str,
    branch: &str,
    before: &str,
) -> std::process::Output {
    git(repo.dir.path(), &["checkout", "-q", "--detach", head]);
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tools/quality-scope.sh");
    Command::new("bash")
        .arg(script)
        .current_dir(repo.dir.path())
        .env("EVENT", event)
        .env("REF", format!("refs/heads/{branch}"))
        .env("BEFORE", before)
        .output()
        .unwrap()
}

/// Outputs for a run whose gates run at once, or not at all.
fn parallel(sha: &str, gates: &str) -> (String, String, String) {
    (sha.to_owned(), gates.to_owned(), "false".to_owned())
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
        assert_eq!(outcome, parallel(&repo.main, gates), "{path}");
        before = head;
    }
}

#[test]
fn moving_the_registry_without_editing_shipped_source_needs_no_native_worker() {
    let repo = repo();
    let head = commit(repo.dir.path(), "xtask/src/native-sources.txt");
    let selected = scope(&repo, &head, "push", "ci/registry", &repo.ticket);
    assert_eq!(selected, parallel(&repo.main, "linux"));
    let new_body = commit(
        repo.dir.path(),
        "crates/climon2-platform/src/new/windows.rs",
    );
    let selected = scope(&repo, &new_body, "push", "ci/registry", &head);
    assert_eq!(selected, parallel(&repo.main, ALL));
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
    ] {
        let (_, gates, _) = scope(&repo, head, "push", branch, &repo.main);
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
    assert_eq!(outcome, parallel(&repo.feature, "linux"));
}

#[test]
fn a_manual_run_on_a_stack_w_branch_runs_linux_then_windows_against_the_feature_branch() {
    let repo = repo();
    let outcome = scope(
        &repo,
        &repo.ticket,
        "workflow_dispatch",
        "monitor-links/win-544-windows-ci",
        "",
    );
    let expected = (
        repo.feature.clone(),
        "linux,windows".to_owned(),
        "true".to_owned(),
    );
    assert_eq!(outcome, expected);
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
    assert_eq!(outcome, parallel(&repo.main, ALL));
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
        assert_eq!(outcome, parallel(&repo.feature, "linux"), "{branch}");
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
    assert_eq!(outcome, parallel(&repo.main, ALL));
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
        ] {
            let outcome = scope(&repo, &repo.ticket, event, branch, &repo.feature);
            let gates = if event == "push" { "linux" } else { ALL };
            assert_eq!(outcome, parallel(&repo.main, gates), "{event} {branch}");
        }
    }
}

#[test]
fn main_selects_against_the_commit_before_the_push() {
    let repo = repo();
    let outcome = scope(&repo, &repo.main, "push", "main", &repo.first);
    assert_eq!(outcome, parallel(&repo.first, "linux"));
    // A push that created the branch, or a manual run, names no commit before it.
    for before in ["", "0000000000000000000000000000000000000000"] {
        let outcome = scope(&repo, &repo.main, "push", "main", before);
        assert_eq!(outcome, parallel(&repo.first, "linux"), "{before:?}");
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
            let push = run_scope(&repo, &repo.ticket, "push", "fix/topic", &repo.feature);
            assert_eq!(push.status.success(), count == 100);
            if count == 101 {
                assert!(push.stdout.is_empty());
                assert!(String::from_utf8_lossy(&push.stderr).contains("101"));
            }
        }
    }
    assert_eq!(
        scope(&repo, &repo.ticket, "workflow_dispatch", "fix/topic", ""),
        parallel(&repo.main, ALL)
    );
}
