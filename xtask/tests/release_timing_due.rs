//! #1940 (owner decision, 2026-12-22): release timing runs once a day on
//! main, and a day on which main did not change runs nothing.
//! `tools/release-timing-due.py` answers for the daily run: not due when a
//! daily or manual run already timed this commit, passing or failing; due
//! otherwise, and whenever the earlier runs cannot be read.

#[path = "support/github.rs"]
mod github;

use github::{REPO, tool};
use serde_json::{Value, json};
use std::path::Path;

const COMMIT: &str = "abcdef0123456789abcdef0123456789abcdef01";
const OTHER: &str = "0123456789abcdef0123456789abcdef01234567";
/// The asking run.
const RUN: u64 = 50;

fn run(id: u64, event: &str, status: &str, conclusion: Value) -> Value {
    json!({"id": id, "head_sha": COMMIT, "event": event, "status": status, "conclusion": conclusion})
}

/// What the tool prints for these earlier runs of the workflow on the commit.
fn answer(replies: Value) -> String {
    let outcome = tool(
        "release-timing-due.py",
        Path::new("."),
        &["--repo", REPO, "--commit", COMMIT, "--run-id", "50"],
        Some(replies),
    );
    assert!(outcome.writes.is_empty(), "{:?}", outcome.writes);
    outcome.stdout
}

fn due(runs: Value) -> String {
    let path = format!(
        "repos/{REPO}/actions/workflows/release-timing.yml/runs?head_sha={COMMIT}&per_page=100"
    );
    answer(json!({ path: {"workflow_runs": runs} }))
}

#[test]
fn a_commit_no_run_timed_is_due() {
    assert_eq!(due(json!([])), "due=true\n");
    // The asking run itself is no earlier run.
    let asking = run(RUN, "schedule", "in_progress", Value::Null);
    assert_eq!(due(json!([asking])), "due=true\n");
}

#[test]
fn a_commit_a_daily_or_manual_run_timed_is_not_due_whether_it_passed_or_failed() {
    for event in ["schedule", "workflow_dispatch"] {
        for conclusion in ["success", "failure"] {
            let earlier = run(41, event, "completed", json!(conclusion));
            let asking = run(RUN, "schedule", "in_progress", Value::Null);
            assert_eq!(
                due(json!([asking, earlier])),
                "due=false\n",
                "{event} {conclusion}"
            );
        }
    }
}

/// A run that was cancelled, skipped or is still going timed nothing; a
/// release's call and a run of another commit say nothing of this one.
#[test]
fn a_run_that_timed_nothing_of_this_commit_leaves_it_due() {
    let mut other = run(41, "schedule", "completed", json!("success"));
    other["head_sha"] = json!(OTHER);
    for earlier in [
        run(41, "schedule", "completed", json!("cancelled")),
        run(41, "schedule", "completed", json!("skipped")),
        run(41, "schedule", "completed", json!("timed_out")),
        run(41, "schedule", "in_progress", Value::Null),
        run(41, "workflow_dispatch", "queued", Value::Null),
        run(41, "push", "completed", json!("success")),
        run(41, "workflow_call", "completed", json!("success")),
        run(RUN, "schedule", "completed", json!("success")),
        other,
    ] {
        assert_eq!(due(json!([earlier.clone()])), "due=true\n", "{earlier}");
    }
}

/// Any doubt runs the suite: no answer from GitHub, or one of another shape.
#[test]
fn a_look_up_that_fails_leaves_the_commit_due() {
    assert_eq!(answer(json!({})), "due=true\n");
    assert_eq!(due(json!([{"id": 41}])), "due=true\n");
    assert_eq!(due(json!("unexpected")), "due=true\n");
    assert_eq!(due(Value::Null), "due=true\n");
}
