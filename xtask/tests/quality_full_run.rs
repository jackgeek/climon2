//! The rolling pass discovers merges in first-parent history, not in a queue
//! of workflow runs. Drive the scheduler with a real history and GitHub replies.

#[path = "support/full_run.rs"]
mod full_run;

use full_run::{Outcome, REPO, script};
use serde_json::{Value, json};
use std::process::Command;

const ISSUES: &str =
    "repos/owner/repo/issues?state=open&creator=github-actions%5Bbot%5D&per_page=100&page=1";
const RUNS: &str = "repos/owner/repo/actions/workflows/quality.yml/runs";

struct History(tempfile::TempDir);

impl History {
    fn new() -> Self {
        let history = Self(tempfile::tempdir().unwrap());
        history.git(&["init", "-q", "--initial-branch=main"]);
        history.commit("Initial commit");
        history
    }

    fn git(&self, args: &[&str]) -> String {
        let output = Command::new("git")
            .args(["-c", "user.name=Test", "-c", "user.email=test@example.com"])
            .args(["-c", "commit.gpgsign=false"])
            .args(args)
            .current_dir(self.0.path())
            .output()
            .unwrap();
        assert!(output.status.success(), "git {args:?}: {output:?}");
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    }

    fn commit(&self, subject: &str) {
        self.git(&["commit", "--quiet", "--allow-empty", "-m", subject]);
    }

    fn head(&self) -> String {
        self.git(&["rev-parse", "HEAD"])
    }

    fn tick(&self, requested: &str, replies: Value) -> Outcome {
        script(
            self.0.path(),
            &[
                "schedule",
                "--repo",
                REPO,
                "--requested",
                requested,
                "--own-runners",
                "linux",
            ],
            Some(replies),
        )
    }

    fn idle(&self, issues: Value) -> Value {
        let head = self.head();
        let mut replies = json!({
            ISSUES: issues,
            format!("{RUNS}?event=push&branch=main&head_sha={head}&per_page=1"): {"total_count": 1},
        });
        for status in ["queued", "in_progress", "pending", "waiting", "requested"] {
            replies[format!("{RUNS}?status={status}&per_page=1")] = json!({"total_count": 0});
        }
        replies
    }
}

fn queue_from(outcome: &Outcome) -> Value {
    let write = outcome.writes.last().expect("saved queue");
    json!([{
        "number": 17, "user": {"login": "github-actions[bot]"},
        "title": "Full mutation backlog", "body": write["body"]["body"],
    }])
}

#[test]
fn a_busy_tick_keeps_every_due_slice_once_and_an_idle_tick_runs_just_one_on_latest_main() {
    let history = History::new();
    for n in 1..=12 {
        history.commit(&format!("Change (#{n})"));
    }

    let mut busy = history.idle(json!([]));
    busy[format!("{RUNS}?status=queued&per_page=1")] = json!({"total_count": 1});
    let paused = history.tick("", busy);
    assert!(paused.output.starts_with("slice=\n"));
    assert!(paused.stdout.contains("queued"));
    history.commit("A direct push mentioning #13 does not advance the rotation");
    let first = history.tick("", history.idle(queue_from(&paused)));
    assert_eq!(first.output, format!("slice=1\nsha={}\n", history.head()));
    // No report came back: 1 is retried after the other nine, not forgotten.
    let second = history.tick("", history.idle(queue_from(&first)));
    assert!(second.output.starts_with("slice=2\n"));
    assert!(
        second.stdout.contains("3,4,5,6,7,8,9,0,1,2"),
        "{}",
        second.stdout
    );
}

#[test]
fn manual_requests_survive_an_unavailable_api_and_new_merges_join_the_queue() {
    let history = History::new();
    let offline = history.tick("7", json!({ISSUES: []}));
    assert!(offline.output.starts_with("slice=\n"));
    assert!(offline.stdout.contains("cannot verify idle"));
    history.git(&["checkout", "-q", "-b", "topic"]);
    history.commit("Not on the main line (#123)");
    history.git(&["checkout", "-q", "main"]);
    history.git(&["merge", "--quiet", "--no-ff", "-m", "Merge topic", "topic"]);
    history.commit("First squash (#100)");
    let idle = history.tick("", history.idle(queue_from(&offline)));
    assert!(idle.output.starts_with("slice=7\n"));
    assert!(idle.stdout.contains("Pending: 1,7."), "{}", idle.stdout);
    let all = history.tick("all", history.idle(queue_from(&idle)));
    assert!(all.stdout.contains("Pending: 1,2,3,4,5,6,7,8,9,0."));
}
