//! Exercise the status publisher with GitHub replies for one PR, not real runners.

#[path = "support/github.rs"]
mod github;

use github::{REPO, tool};
use serde_json::{Value, json};
use std::path::Path;

const BASE: &str = "0000000000000000000000000000000000000001";
const HEAD: &str = "0000000000000000000000000000000000000002";

fn pull() -> Value {
    json!({
        "number": 7, "state": "open", "base": {"ref": "main", "sha": BASE},
        "head": {"ref": "topic", "sha": HEAD, "repo": {"full_name": REPO}},
    })
}

fn run(path: &str, id: u32) -> Value {
    json!({
        "id": id, "path": format!(".github/workflows/{path}.yml"),
        "head_sha": HEAD, "head_branch": "topic", "head_repository": {"full_name": REPO},
        "event": if path == "quality" {"push"} else {"pull_request"},
        "pull_requests": [pull()], "status": "completed", "conclusion": "success"
    })
}

fn jobs(names: &[&str]) -> Value {
    let jobs: Vec<_> = names
        .iter()
        .map(|name| json!({"name": name, "status": "completed", "conclusion": "success"}))
        .collect();
    json!({"jobs": jobs})
}

fn runs_path() -> String {
    format!("repos/{REPO}/actions/runs?head_sha={HEAD}&per_page=100")
}

fn jobs_path(id: u32) -> String {
    format!("repos/{REPO}/actions/runs/{id}/jobs?filter=latest&per_page=100")
}

fn replies(path: &str) -> Value {
    json!({
        format!("repos/{REPO}/commits/{HEAD}/pulls?per_page=100"): [pull()],
        format!("repos/{REPO}/compare/main...{HEAD}?per_page=1"): {
            "base_commit": {"sha": BASE}, "status": "ahead", "files": [{"filename": path}],
        },
        runs_path(): {"workflow_runs": [run("docs", 1)]},
        jobs_path(1): jobs(&["Human-read document tree"]),
    })
}

fn publish(replies: Value) -> Value {
    let outcome = tool(
        "merge-ready.py",
        Path::new("."),
        &[
            "publish",
            "--repo",
            REPO,
            "--head",
            HEAD,
            "--run-id",
            "21",
            "--own-runners",
            "linux,windows,macos",
            "--macos-tests",
            "on",
        ],
        Some(replies),
    );
    assert_eq!(outcome.writes.len(), 1, "{}", outcome.stdout);
    let write = &outcome.writes[0];
    assert_eq!(write["path"], format!("repos/{REPO}/statuses/{HEAD}"));
    assert_eq!(write["body"]["context"], "climon2/merge-ready");
    write["body"].clone()
}

#[test]
fn only_the_latest_matching_run_of_an_up_to_date_documentation_pr_can_pass() {
    let mut data = replies("README.md");
    assert_eq!(publish(data.clone())["state"], "success");
    let runs = runs_path();
    data[&runs]["workflow_runs"][0]["pull_requests"][0]["number"] = json!(9);
    assert_eq!(publish(data.clone())["state"], "pending");
    data[&runs]["workflow_runs"] = json!([run("docs", 1), run("docs", 3)]);
    data[&runs]["workflow_runs"][1]["conclusion"] = json!("cancelled");
    assert_eq!(publish(data)["state"], "failure");
    let mut stale = replies("README.md");
    stale[format!("repos/{REPO}/compare/main...{HEAD}?per_page=1")]["status"] = json!("diverged");
    assert_eq!(publish(stale)["state"], "failure");
}

fn checked(path: &str) -> Value {
    let mut data = replies(path);
    data[runs_path()]["workflow_runs"] = json!([run("docs", 1), run("check", 2)]);
    data[jobs_path(2)] = jobs(&[
        "Platforms",
        "ubuntu-24.04 / bash 5",
        "macos-15 / bash 5",
        "Platform-neutral / ubuntu-24.04",
        "Platform-neutral / windows-latest",
        "Windows scope",
        "Archive scope",
        "Windows dist / windows-2025",
        "Windows test / windows-2025",
        "Windows archive / windows-2025",
        "Release artifact / linux-x86_64-gnu",
        "Release artifact / macos-universal",
        "Final archive / ubuntu-24.04 / bash 5",
        "Final archive / macos-15 / bash 5",
    ]);
    data
}

#[test]
fn a_native_change_requires_its_archive_and_a_trusted_gate_for_the_same_head() {
    let mut data = checked("crates/climon2-platform/src/pty.windows.rs");
    assert_eq!(publish(data.clone())["state"], "pending");
    let runs = runs_path();
    data[&runs]["workflow_runs"]
        .as_array_mut()
        .unwrap()
        .push(run("quality", 3));
    data[jobs_path(3)] = jobs(&[
        "Select the gates and the changed-source mutation base",
        "Linux CRAP and mutation / own hardware",
        "Windows-only CRAP and mutation / own hardware",
    ]);
    assert_eq!(publish(data.clone())["state"], "success");
    let mut wrong = data.clone();
    wrong[&runs]["workflow_runs"][2]["event"] = json!("pull_request");
    assert_eq!(publish(wrong)["state"], "pending");
    let mut skipped = data.clone();
    skipped[jobs_path(3)]["jobs"][2]["conclusion"] = json!("skipped");
    assert_eq!(publish(skipped)["state"], "failure");
    data[jobs_path(2)]["jobs"][12]["conclusion"] = json!("failure");
    assert_eq!(publish(data)["state"], "failure");
}

/// A selected Windows gate that was skipped is never a pass, whatever the Linux
/// gate did and even should GitHub call the run a success. The gates no longer
/// wait for one another (#1789), but a skipped job is still no proof.
#[test]
fn a_skipped_windows_gate_is_never_a_pass() {
    for linux in ["failure", "cancelled"] {
        for run_result in [linux, "success"] {
            let mut data = checked("crates/climon2-platform/src/pty.windows.rs");
            let mut quality = run("quality", 3);
            quality["conclusion"] = json!(run_result);
            data[runs_path()]["workflow_runs"]
                .as_array_mut()
                .unwrap()
                .push(quality);
            data[jobs_path(3)] = jobs(&[
                "Select the gates and the changed-source mutation base",
                "Linux CRAP and mutation / own hardware",
                "Windows-only CRAP and mutation / own hardware",
            ]);
            data[jobs_path(3)]["jobs"][1]["conclusion"] = json!(linux);
            data[jobs_path(3)]["jobs"][2]["conclusion"] = json!("skipped");
            let state = publish(data)["state"].clone();
            assert_eq!(state, "failure", "Linux {linux}, run {run_result}");
        }
    }
}

const ARCHIVES: [&str; 3] = [
    "Windows archive / windows-2025",
    "Final archive / ubuntu-24.04 / bash 5",
    "Final archive / macos-15 / bash 5",
];

/// A Checks run whose archive jobs were skipped, with the Archive scope job's
/// opt-out step ending as `step`, or no such step.
fn without_archives(step: Option<&str>) -> Value {
    let mut data = checked("docs/for-humans/guide/commands.md");
    let jobs = data[jobs_path(2)]["jobs"].as_array_mut().unwrap();
    for job in jobs.iter_mut() {
        if ARCHIVES.contains(&job["name"].as_str().unwrap()) {
            job["conclusion"] = json!("skipped");
        }
        if job["name"] == "Archive scope"
            && let Some(conclusion) = step
        {
            job["steps"] = json!([
                {"name": "Run actions/checkout@v4", "conclusion": "success"},
                {"name": "Archive scope excludes the archive jobs", "conclusion": conclusion},
            ]);
        }
    }
    data
}

/// #1794: the archive jobs run only when a change touches packaging. Their
/// skip passes only when the Archive scope job said so, never by itself.
#[test]
fn skipped_archive_jobs_pass_only_when_the_archive_scope_opted_out() {
    assert_eq!(
        publish(without_archives(Some("success")))["state"],
        "success"
    );
    for step in [None, Some("skipped")] {
        let state = publish(without_archives(step))["state"].clone();
        assert_eq!(state, "failure", "{step:?}");
    }
    // The scope job is required itself: without it nothing opted out.
    let mut data = without_archives(Some("success"));
    data[jobs_path(2)]["jobs"]
        .as_array_mut()
        .unwrap()
        .retain(|job| job["name"] != "Archive scope");
    assert_eq!(publish(data)["state"], "failure");
}

/// An opt-out names only the archive jobs: the Windows test job is still
/// required, and an archive job that ran and failed still fails.
#[test]
fn an_archive_opt_out_requires_every_other_job() {
    let mut data = without_archives(Some("success"));
    data[jobs_path(2)]["jobs"]
        .as_array_mut()
        .unwrap()
        .retain(|job| job["name"] != "Windows test / windows-2025");
    assert_eq!(publish(data)["state"], "failure");
    let mut data = checked("docs/for-humans/guide/commands.md");
    for job in data[jobs_path(2)]["jobs"].as_array_mut().unwrap() {
        if job["name"] == ARCHIVES[1] {
            job["conclusion"] = json!("failure");
        }
    }
    assert_eq!(publish(data)["state"], "failure");
}

#[test]
fn tested_markdown_requires_checks_even_though_it_does_not_select_mutation() {
    let path = "docs/for-humans/guide/commands.md";
    assert_eq!(publish(replies(path))["state"], "pending");
    assert_eq!(publish(checked(path))["state"], "success");
}

#[test]
fn the_publisher_reacts_to_gate_results_without_running_the_candidate() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let text = std::fs::read_to_string(root.join(".github/workflows/merge-ready.yml"))
        .unwrap()
        .replace("\r\n", "\n");
    assert!(text.contains("workflow_run:\n    workflows: [Checks, Docs, Quality]"));
    assert!(text.contains("statuses: write"));
    assert!(text.contains("ref: main"));
    assert!(text.contains("HEAD_SHA: ${{ github.event.workflow_run.head_sha }}"));
    assert!(text.contains("tools/merge-ready.py publish"));
    assert!(!text.contains("self-hosted"));
    assert!(!text.contains("pull_request_target"));
}
