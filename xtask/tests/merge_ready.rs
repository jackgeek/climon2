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
        .map(|name| {
            // A job's labels are the machine it asked for: a macOS job's name
            // has it, and the macOS archive's job names none.
            let name_of = name.trim_end_matches(" / bash 5");
            let machine = name_of.rsplit(" / ").next().unwrap();
            let machine = if machine == "macos-universal" {
                "macos-15"
            } else {
                machine
            };
            json!({
                "name": name, "status": "completed", "conclusion": "success",
                "labels": [machine],
            })
        })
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

/// #2463: a change to the website alone waits for the test of its pages, and for no
/// other check of the product's.
#[test]
fn a_website_only_change_needs_the_pages_test_and_no_product_check() {
    for path in ["site/index.html", "site/logo.jpg", "tools/test-pages.py"] {
        let mut data = replies(path);
        assert_eq!(publish(data.clone())["state"], "pending", "{path}");
        data[runs_path()]["workflow_runs"] = json!([run("docs", 1), run("pages", 2)]);
        data[jobs_path(2)] = jobs(&["Static site"]);
        assert_eq!(publish(data.clone())["state"], "success", "{path}");
        data[jobs_path(2)]["jobs"][0]["conclusion"] = json!("failure");
        assert_eq!(publish(data)["state"], "failure", "{path}");
    }
    // Neither the workflow itself, which this crate's tests read, nor a change
    // that touches anything else skips the product's checks.
    for path in [
        ".github/workflows/pages.yml",
        "tools/test-pages.sh",
        "crates/site/a.rs",
    ] {
        let mut data = replies(path);
        data[runs_path()]["workflow_runs"] = json!([run("docs", 1), run("pages", 2)]);
        data[jobs_path(2)] = jobs(&["Static site"]);
        let waits = publish(data);
        assert_eq!(waits["description"], "Waiting for check, quality", "{path}");
    }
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
        "Page equality",
        "Windows page / windows-2025",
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
/// macOS final archive are not required of a change that needs none.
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

/// #1663, #1432: a pull request runs Windows's dist, Smoke and page jobs
/// always, and they are required always; the full Windows tests and the test hooks job beside
/// them (#1827) are not required of a change that needs none, nor are the
/// retired Windows scope and the neutral job's Windows leg ever.
#[test]
fn every_pull_request_requires_the_windows_dist_and_smoke_test() {
    let path = "docs/for-humans/guide/commands.md";
    assert_eq!(publish(checked(path))["state"], "success");
    for name in [
        "Windows dist / windows-2025",
        "Smoke / windows-2025",
        "Page equality",
        "Windows page / windows-2025",
    ] {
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

/// Asserts that `data` passes and that each of `names` is required in it.
fn requires_each(data: &Value, names: &[&str]) {
    assert_eq!(publish(data.clone())["state"], "success");
    for name in names {
        let missing = publish(without(data.clone(), name));
        assert_eq!(missing["state"], "failure", "{name}");
        let skipped = publish(concluded(data.clone(), name, "skipped"));
        assert_eq!(skipped["state"], "failure", "{name}");
    }
}

/// #2009: a pull request that changes a test file only one system compiles
/// requires the jobs of that system's full tier, the one that runs the file
/// among them, and none of the other system's; a platform-neutral test file
/// requires neither's.
#[test]
fn a_one_system_test_file_requires_that_systems_full_tests() {
    // The jobs that ran for `path`, and the Quality gate its change needs.
    let ran = |path: &str, names: &[&str]| {
        let mut data = with(checked(path), names);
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
    let windows = [
        "Windows test / windows-2025",
        "Windows test hooks / windows-2025",
        "Platform / windows-2025",
        "Scenarios / windows-2025",
        "Windows archive / windows-2025",
    ];
    let path = "crates/climon2-cli/tests/exec_windows.rs";
    requires_each(&ran(path, &windows), &windows);
    for machine in ["macos-15", "macos-26"] {
        let macos = [
            format!("{machine} / bash 5"),
            format!("Platform / {machine}"),
            format!("Scenarios / {machine}"),
            format!("Final archive / {machine} / bash 5"),
        ];
        let macos = macos.each_ref().map(String::as_str);
        let path = "crates/climon2-e2e/tests/keys_macos.rs";
        requires_each(&ran(path, &macos), &macos);
    }
    for path in [
        "crates/climon2-cli/tests/exec.rs",
        "crates/climon2-cli/tests/config.rs",
    ] {
        requires_each(&ran(path, &[]), &["ubuntu-24.04 / bash 5"]);
    }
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

/// The same commit can be on two branches (#2201): the other branch's finished
/// Quality run, though later, stands in neither for a gate still running nor
/// for a run that is missing.
#[test]
fn a_quality_run_of_the_same_commit_on_another_branch_never_counts() {
    let gates = [
        "Select the gates and the changed-source mutation base",
        "Linux CRAP and mutation / own hardware",
    ];
    let mut data = checked("src/lib.rs");
    data[jobs_path(3)] = jobs(&gates);
    data[jobs_path(4)] = jobs(&gates);
    let mut own = run("quality", 3);
    let mut other = run("quality", 4);
    other["head_branch"] = json!("other");
    let runs = |quality: &[&Value]| {
        let mut all = vec![run("docs", 1), run("check", 2)];
        all.extend(quality.iter().map(|&run| run.clone()));
        json!({"workflow_runs": all})
    };
    data[runs_path()] = runs(&[&own, &other]);
    assert_eq!(publish(data.clone())["state"], "success");
    own["status"] = json!("in_progress");
    own["conclusion"] = Value::Null;
    data[runs_path()] = runs(&[&own, &other]);
    assert_eq!(publish(data.clone())["state"], "pending");
    data[runs_path()] = runs(&[&other]);
    assert_eq!(publish(data)["state"], "pending");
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
    assert!(
        text.contains("workflow_run:\n    workflows: [Checks, Dependencies, Docs, Pages, Quality]")
    );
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

/// `data` with the Checks job `name` having asked for the machines `labels`.
fn labelled(mut data: Value, name: &str, labels: Value) -> Value {
    let job = data[jobs_path(2)]["jobs"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|job| job["name"] == name)
        .unwrap_or_else(|| panic!("no job {name}"));
    job["labels"] = labels;
    data
}

/// A run whose change affects macOS, with its Smoke, Platform and Scenarios
/// jobs named for the machine in `machines` each ran on, and its archive
/// built on `artifact`. Every gate that change needs has passed.
fn macos_on(artifact: &str, machines: [&str; 3]) -> Value {
    let path = "crates/climon2-platform/src/host_name.unix.rs";
    let names: Vec<_> = ["Smoke", "Platform", "Scenarios"]
        .iter()
        .zip(machines)
        .map(|(kind, machine)| format!("{kind} / {machine}"))
        .collect();
    let names: Vec<_> = names.iter().map(String::as_str).collect();
    let mut data = with(without(checked(path), "Smoke / macos-15"), &names);
    data = labelled(
        data,
        "Release artifact / macos-universal",
        json!([artifact]),
    );
    data[runs_path()]["workflow_runs"]
        .as_array_mut()
        .unwrap()
        .push(run("quality", 3));
    data[jobs_path(3)] = jobs(&[
        "Select the gates and the changed-source mutation base",
        "Linux CRAP and mutation / own hardware",
    ]);
    data
}

const PASSED: &str = "PR #7 passed against main 0000000000000000000000000000000000000001";

/// #1914: an attempt of the macOS jobs may ask for another hosted machine
/// than `macos-15` (`xtask/tests/check_platforms.rs`). A pass on one counts,
/// and the status says which machines and processors they were, in the order
/// they are tried; a pass on `macos-15` alone says nothing more than before.
#[test]
fn a_pass_on_another_macos_machine_counts_and_the_status_names_it() {
    for (artifact, machines, note) in [
        ("macos-15", ["macos-15"; 3], ""),
        (
            "macos-26",
            ["macos-26"; 3],
            "; macOS jobs on macos-26 (Apple silicon)",
        ),
        (
            "macos-15-intel",
            ["macos-15-intel"; 3],
            "; macOS jobs on macos-15-intel (Intel)",
        ),
        // The archive's job names no machine: its labels alone say.
        (
            "macos-15-intel",
            ["macos-15"; 3],
            "; macOS jobs on macos-15-intel (Intel)",
        ),
        // A rerun of one failed job leaves the others where they passed.
        (
            "macos-15",
            ["macos-15-intel", "macos-15", "macos-26"],
            "; macOS jobs on macos-15-intel (Intel), macos-26 (Apple silicon)",
        ),
    ] {
        let status = publish(macos_on(artifact, machines));
        assert_eq!(status["state"], "success", "{artifact} {machines:?}");
        assert_eq!(
            status["description"],
            format!("{PASSED}{note}"),
            "{artifact} {machines:?}"
        );
        assert!(status["description"].as_str().unwrap().len() <= 140);
    }
}

/// #1914: on whichever machine, each macOS job is still required and must
/// have passed.
#[test]
fn every_macos_job_is_still_required_on_another_machine() {
    for machine in ["macos-26", "macos-15-intel"] {
        let passed = macos_on(machine, [machine; 3]);
        for kind in ["Smoke", "Platform", "Scenarios"] {
            let name = format!("{kind} / {machine}");
            let missing = publish(without(passed.clone(), &name));
            assert_eq!(missing["state"], "failure", "{name}");
            assert_eq!(
                missing["description"],
                format!("Missing or unsuccessful: {kind} / macos-15")
            );
            for conclusion in ["skipped", "failure", "cancelled"] {
                let data = concluded(passed.clone(), &name, conclusion);
                assert_eq!(publish(data)["state"], "failure", "{name} {conclusion}");
            }
        }
        let name = "Release artifact / macos-universal";
        let failed = concluded(passed.clone(), name, "failure");
        assert_eq!(publish(failed)["state"], "failure", "{machine}");
    }
}

/// #1914: a macOS job counts only on a hosted machine the rule names. One
/// named for another machine is missing; one that asked for other labels than
/// its name says, such as a machine of the owner's, is refused by name.
#[test]
fn a_macos_job_on_a_machine_the_rule_does_not_name_never_counts() {
    for machine in ["macos-14", "macos-26-intel", "self-hosted", "ubuntu-24.04"] {
        let status = publish(macos_on("macos-15", [machine, "macos-15", "macos-15"]));
        assert_eq!(status["state"], "failure", "{machine}");
        assert_eq!(
            status["description"],
            "Missing or unsuccessful: Smoke / macos-15"
        );
    }
    let passed = macos_on("macos-15", ["macos-15"; 3]);
    for name in [
        "Release artifact / macos-universal",
        "Smoke / macos-15",
        "Platform / macos-15",
        "Scenarios / macos-15",
    ] {
        for labels in [
            json!(["self-hosted", "macOS", "X64", "climon2-quality"]),
            json!(["self-hosted"]),
            json!(["macos-26-intel"]),
            json!(["macos-15", "macos-26"]),
            json!([]),
            json!("macos-15"),
            Value::Null,
        ] {
            let status = publish(labelled(passed.clone(), name, labels.clone()));
            assert_eq!(status["state"], "failure", "{name} {labels}");
            assert_eq!(
                status["description"],
                format!("On a machine this rule does not know: {name}")
            );
        }
    }
}

/// Whether `verify` takes a `climon2/merge-ready` success whose description
/// is `description` as the trusted pass of pull request 7.
fn verifies(description: &str) -> bool {
    let temp = tempfile::tempdir().unwrap();
    let fixtures = temp.path().join("responses.json");
    let replies = json!({
        format!("repos/{REPO}/pulls/7"): pull(),
        format!("repos/{REPO}/commits/{HEAD}/statuses?per_page=100"): [{
            "context": "climon2/merge-ready", "state": "success",
            "creator": {"login": "github-actions[bot]"}, "description": description,
        }],
    });
    std::fs::write(&fixtures, replies.to_string()).unwrap();
    let tool = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tools/merge-ready.py");
    let status = std::process::Command::new(github::python())
        .arg(tool)
        .args(["verify", "--repo", REPO, "--pr", "7", "--head", HEAD])
        .arg("--fixtures")
        .arg(&fixtures)
        .output()
        .unwrap()
        .status;
    assert!(matches!(status.code(), Some(0 | 1)), "{status}");
    status.success()
}

/// #1914: the merge takes a pass that names other macOS machines, and still
/// only a pass for this pull request against this main.
#[test]
fn the_merge_takes_a_pass_that_names_other_macos_machines() {
    assert!(verifies(PASSED));
    assert!(verifies(&format!(
        "{PASSED}; macOS jobs on macos-26 (Apple silicon)"
    )));
    for description in [
        format!("{PASSED}0"),
        format!("{PASSED} macOS jobs on macos-26"),
        "PR #7 passed against main 0000000000000000000000000000000000000002".to_owned(),
        format!("PR #70{}", &PASSED[5..]),
        "; macOS jobs on macos-26 (Apple silicon)".to_owned(),
        String::new(),
    ] {
        assert!(!verifies(&description), "{description}");
    }
}

/// #1940 (owner decision, 2026-12-22): a pull request into a feature branch
/// merges without waiting for GitHub's macOS machines, so its Checks run has
/// no macOS job. `climon2/merge-ready` is main's rule alone: it publishes
/// nothing for such a pull request, and a pull request into `main` whose run
/// has no macOS job still fails, so everything passes on macOS before it
/// reaches `main`.
#[test]
fn only_a_pull_request_into_main_is_judged_and_it_still_needs_its_macos_jobs() {
    let path = "crates/climon2-platform/src/host_name.unix.rs";
    let without_macos = |data: Value| {
        let mut data = data;
        data[jobs_path(2)]["jobs"]
            .as_array_mut()
            .unwrap()
            .retain(|job| {
                let name = job["name"].as_str().unwrap();
                !name.contains("macos")
            });
        data
    };
    let passed = macos_on("macos-15", ["macos-15"; 3]);
    assert_eq!(publish(passed.clone())["state"], "success");
    let status = publish(without_macos(passed.clone()));
    assert_eq!(status["state"], "failure");
    assert_eq!(
        status["description"],
        "Missing or unsuccessful: Release artifact / macos-universal"
    );

    let mut feature = without_macos(checked(path));
    let pulls = format!("repos/{REPO}/commits/{HEAD}/pulls?per_page=100");
    feature[&pulls][0]["base"]["ref"] = json!("feature/web-monitor");
    let outcome = tool(
        "merge-ready.py",
        Path::new("."),
        &["publish", "--repo", REPO, "--head", HEAD, "--run-id", "21"],
        Some(feature),
    );
    assert!(outcome.writes.is_empty(), "{:?}", outcome.writes);
    assert_eq!(outcome.stdout, "No open main PR for this head.\n");
}
