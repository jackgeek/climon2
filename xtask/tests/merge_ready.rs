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
        "Platform-neutral / ubuntu-24.04",
        "Archive scope",
        "Windows dist / windows-2025",
        "Smoke / windows-2025",
        "Release artifact / linux-x86_64-gnu",
        "Release artifact / macos-universal",
        "Smoke / macos-15",
        "Final archive / ubuntu-24.04 / bash 5",
    ]);
    data
}

/// `checked(path)` for a change that affects Windows, with the Windows jobs
/// such a change runs: Platform, Scenarios and, the archive jobs being in
/// scope, the Windows archive.
fn checked_windows(path: &str) -> Value {
    with(checked(path), &WINDOWS_AFFECTED)
}

/// `data` with the Checks job `name` ending as `conclusion`.
fn concluded(mut data: Value, name: &str, conclusion: &str) -> Value {
    let job = data[jobs_path(2)]["jobs"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|job| job["name"] == name)
        .unwrap_or_else(|| panic!("no job {name}"));
    job["conclusion"] = json!(conclusion);
    data
}

/// `data` without the Checks job `name`.
fn without(mut data: Value, name: &str) -> Value {
    data[jobs_path(2)]["jobs"]
        .as_array_mut()
        .unwrap()
        .retain(|job| job["name"] != name);
    data
}

/// `data` with the Checks jobs `names` added, each a success.
fn with(mut data: Value, names: &[&str]) -> Value {
    let jobs = data[jobs_path(2)]["jobs"].as_array_mut().unwrap();
    for job in jobs_of(names) {
        jobs.push(job);
    }
    data
}

fn jobs_of(names: &[&str]) -> Vec<Value> {
    jobs(names)["jobs"].as_array().unwrap().clone()
}

const MACOS_AFFECTED: [&str; 2] = ["Platform / macos-15", "Scenarios / macos-15"];
const WINDOWS_AFFECTED: [&str; 3] = [
    "Platform / windows-2025",
    "Scenarios / windows-2025",
    "Windows archive / windows-2025",
];

/// #1662: a pull request runs macOS's Release artifact and Smoke jobs
/// always, and they are required always; the full macOS tests and the
/// macOS final archive run only on main and are never required.
#[test]
fn every_pull_request_requires_the_macos_release_artifact_and_smoke_test() {
    let path = "docs/for-humans/guide/commands.md";
    assert_eq!(publish(checked(path))["state"], "success");
    for name in ["Release artifact / macos-universal", "Smoke / macos-15"] {
        assert_eq!(
            publish(without(checked(path), name))["state"],
            "failure",
            "{name}"
        );
        for conclusion in ["skipped", "failure", "cancelled"] {
            let data = concluded(checked(path), name, conclusion);
            assert_eq!(publish(data)["state"], "failure", "{name} {conclusion}");
        }
    }
}

/// #1662: a change that affects macOS, as `tools/affected.py` decides, also
/// requires the Platform and Scenarios jobs; one that does not, does not.
#[test]
fn a_change_that_affects_macos_requires_its_platform_and_scenarios_jobs() {
    let path = "crates/climon2-platform/src/host_name.unix.rs";
    let gated = |data: Value| {
        let mut data = data;
        data[runs_path()]["workflow_runs"]
            .as_array_mut()
            .unwrap()
            .push(run("quality", 3));
        data[jobs_path(3)] = jobs(&[
            "Select the gates and the changed-source mutation base",
            "Linux CRAP and mutation / own hardware",
        ]);
        data
    };
    assert_eq!(publish(gated(checked(path)))["state"], "failure");
    let both = gated(with(checked(path), &MACOS_AFFECTED));
    assert_eq!(publish(both.clone())["state"], "success");
    for name in MACOS_AFFECTED {
        assert_eq!(
            publish(without(both.clone(), name))["state"],
            "failure",
            "{name}"
        );
        let skipped = concluded(both.clone(), name, "skipped");
        assert_eq!(publish(skipped)["state"], "failure", "{name}");
    }
    // A Windows-only change leaves macOS's platform tier out.
    let windows = "crates/climon2-platform/src/host_name.windows.rs";
    let mut data = checked_windows(windows);
    data[runs_path()]["workflow_runs"]
        .as_array_mut()
        .unwrap()
        .push(run("quality", 3));
    data[jobs_path(3)] = jobs(&[
        "Select the gates and the changed-source mutation base",
        "Linux CRAP and mutation / own hardware",
        "Windows-only CRAP and mutation / own hardware",
    ]);
    assert_eq!(publish(data)["state"], "success");
}

/// #1663: a pull request runs Windows's dist and Smoke jobs always, and they
/// are required always; the full Windows tests and the test hooks job beside
/// them (#1827) run only on main and are never required, nor are the retired Windows scope and the neutral job's Windows
/// leg.
#[test]
fn every_pull_request_requires_the_windows_dist_and_smoke_test() {
    let path = "docs/for-humans/guide/commands.md";
    assert_eq!(publish(checked(path))["state"], "success");
    for name in ["Windows dist / windows-2025", "Smoke / windows-2025"] {
        assert_eq!(
            publish(without(checked(path), name))["state"],
            "failure",
            "{name}"
        );
        for conclusion in ["skipped", "failure", "cancelled"] {
            let data = concluded(checked(path), name, conclusion);
            assert_eq!(publish(data)["state"], "failure", "{name} {conclusion}");
        }
    }
    let not_required = [
        "Windows test / windows-2025",
        "Windows test hooks / windows-2025",
        "Windows scope",
        "Platform-neutral / windows-latest",
    ];
    let mut data = checked(path);
    for job in jobs_of(&not_required) {
        let mut job = job;
        job["conclusion"] = json!("skipped");
        data[jobs_path(2)]["jobs"].as_array_mut().unwrap().push(job);
    }
    assert_eq!(publish(data)["state"], "success");
}

/// #1663: a change that affects Windows, as `tools/affected.py` decides, also
/// requires the Windows Platform and Scenarios jobs, and the Windows archive
/// when the archive jobs are in scope; one that does not, does not.
#[test]
fn a_change_that_affects_windows_requires_its_platform_scenarios_and_archive_jobs() {
    // A change to the launcher affects Windows and mutates on no own machine.
    let path = "crates/climon2-launcher/src/main.rs";
    let gated = |data: Value| {
        let mut data = data;
        data[runs_path()]["workflow_runs"]
            .as_array_mut()
            .unwrap()
            .push(run("quality", 3));
        data[jobs_path(3)] = jobs(&[
            "Select the gates and the changed-source mutation base",
            "Linux CRAP and mutation / own hardware",
        ]);
        with(data, &MACOS_AFFECTED)
    };
    assert_eq!(publish(gated(checked(path)))["state"], "failure");
    let all = gated(checked_windows(path));
    assert_eq!(publish(all.clone())["state"], "success");
    for name in WINDOWS_AFFECTED {
        assert_eq!(
            publish(without(all.clone(), name))["state"],
            "failure",
            "{name}"
        );
        let skipped = concluded(all.clone(), name, "skipped");
        assert_eq!(publish(skipped)["state"], "failure", "{name}");
    }
    // A macOS-only change leaves Windows's platform tier out.
    let macos = "crates/climon2-platform/src/host_name.macos.rs";
    let mut data = with(checked(macos), &MACOS_AFFECTED);
    data[runs_path()]["workflow_runs"]
        .as_array_mut()
        .unwrap()
        .push(run("quality", 3));
    data[jobs_path(3)] = jobs(&[
        "Select the gates and the changed-source mutation base",
        "Linux CRAP and mutation / own hardware",
        "macOS-only CRAP and mutation / own hardware",
    ]);
    assert_eq!(publish(data)["state"], "success");
}

/// #1794, #1663: a Windows change whose Archive scope opted out needs no
/// Windows archive, but still its Platform and Scenarios jobs.
#[test]
fn a_windows_change_out_of_archive_scope_needs_no_windows_archive() {
    let mut data = without_archives(Some("success"));
    data[format!("repos/{REPO}/compare/main...{HEAD}?per_page=1")]["files"] =
        json!([{"filename": "crates/climon2-cli/tests/smoke_windows.rs"}]);
    data = with(data, &WINDOWS_AFFECTED[..2]);
    data[runs_path()]["workflow_runs"]
        .as_array_mut()
        .unwrap()
        .push(run("quality", 3));
    data[jobs_path(3)] = jobs(&[
        "Select the gates and the changed-source mutation base",
        "Linux CRAP and mutation / own hardware",
    ]);
    for job in data[jobs_path(2)]["jobs"].as_array_mut().unwrap() {
        if job["name"] == ARCHIVES[0] {
            job["conclusion"] = json!("skipped");
        }
    }
    assert_eq!(publish(data.clone())["state"], "success");
    assert_eq!(
        publish(without(data, WINDOWS_AFFECTED[0]))["state"],
        "failure"
    );
}

#[test]
fn a_native_change_requires_its_archive_and_a_trusted_gate_for_the_same_head() {
    let mut data = checked_windows("crates/climon2-platform/src/pty.windows.rs");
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
    let data = concluded(data, "Final archive / ubuntu-24.04 / bash 5", "failure");
    assert_eq!(publish(data)["state"], "failure");
}

/// A selected Windows gate that was skipped is never a pass, whatever the Linux
/// gate did and even should GitHub call the run a success. The gates no longer
/// wait for one another (#1789), but a skipped job is still no proof.
#[test]
fn a_skipped_windows_gate_is_never_a_pass() {
    for linux in ["failure", "cancelled"] {
        for run_result in [linux, "success"] {
            let mut data = checked_windows("crates/climon2-platform/src/pty.windows.rs");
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

const ARCHIVES: [&str; 2] = [
    "Windows archive / windows-2025",
    "Final archive / ubuntu-24.04 / bash 5",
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

/// An opt-out names only the archive jobs: the Windows smoke job is still
/// required, and an archive job that ran and failed still fails.
#[test]
fn an_archive_opt_out_requires_every_other_job() {
    let mut data = without_archives(Some("success"));
    data[jobs_path(2)]["jobs"]
        .as_array_mut()
        .unwrap()
        .retain(|job| job["name"] != "Smoke / windows-2025");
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
    assert!(text.contains("workflow_run:\n    workflows: [Checks, Dependencies, Docs, Quality]"));
    assert!(text.contains("statuses: write"));
    assert!(text.contains("ref: main"));
    assert!(text.contains("HEAD_SHA: ${{ github.event.workflow_run.head_sha }}"));
    assert!(text.contains("tools/merge-ready.py publish"));
    assert!(!text.contains("self-hosted"));
    assert!(!text.contains("pull_request_target"));
}

/// `checked(path)` with every macOS and Windows job a change can select, and a
/// passed run of every own-hardware gate: all that any of these paths needs
/// but the dependency check.
fn every_job(path: &str) -> Value {
    let mut data = with(checked_windows(path), &MACOS_AFFECTED);
    data[runs_path()]["workflow_runs"]
        .as_array_mut()
        .unwrap()
        .push(run("quality", 3));
    data[jobs_path(3)] = jobs(&[
        "Select the gates and the changed-source mutation base",
        "Linux CRAP and mutation / own hardware",
        "Windows-only CRAP and mutation / own hardware",
        "macOS-only CRAP and mutation / own hardware",
    ]);
    data
}

#[test]
fn a_dependency_change_requires_the_dependency_check() {
    for path in ["Cargo.lock", "crates/climon2-core/Cargo.toml", "deny.toml"] {
        let mut data = every_job(path);
        let waiting = publish(data.clone());
        assert_eq!(
            waiting["state"], "pending",
            "{path}: {}",
            waiting["description"]
        );
        data[runs_path()]["workflow_runs"]
            .as_array_mut()
            .unwrap()
            .push(run("dependencies", 4));
        data[jobs_path(4)] = jobs(&["cargo-deny"]);
        assert_eq!(publish(data.clone())["state"], "success", "{path}");
        data[jobs_path(4)]["jobs"][0]["conclusion"] = json!("failure");
        assert_eq!(publish(data)["state"], "failure", "{path}");
    }
    assert_eq!(
        publish(every_job("crates/climon2-core/src/lib.rs"))["state"],
        "success"
    );
}
