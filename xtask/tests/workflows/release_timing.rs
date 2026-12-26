//! #1820 (owner decision, 2026-12-21): the real-time bounds only a release
//! archive shows run in `cargo xtask release-timing`, against the exact
//! archive, on the owner's own machines, each system only while
//! `CLIMON2_OWN_RUNNERS` lists it, and never while a Quality gate loads its
//! machine.
//!
//! #1940 (owner decision, 2026-12-22): once a day on main, by hand and on
//! every release; no longer on every push to main, and never on pull
//! requests. A day on which main did not change runs nothing
//! (`xtask/tests/release_timing_due.rs`).
use super::{job, triggers, workflow};

/// Each system's job, its runner's system, and the concurrency group it
/// shares with a gate.
const JOBS: [(&str, &str, &str); 3] = [
    ("linux", "Linux", "own-hardware-windows-gate"),
    ("windows", "Windows", "own-hardware-linux-gate"),
    ("macos", "macOS", "own-hardware-macos-gate"),
];

#[test]
fn release_timing_runs_daily_by_hand_and_on_releases_never_on_a_push_or_pull_request() {
    let timing = workflow("release-timing.yml");
    assert_eq!(
        triggers(&timing),
        ["schedule", "workflow_dispatch", "workflow_call"]
    );
    // Once a day, and no start a fork's code can use.
    assert!(timing.contains(
        "\non:\n  schedule:\n    - cron: \"23 4 * * *\"\n  workflow_dispatch:\n  workflow_call:\n"
    ));
    assert_eq!(timing.matches("cron:").count(), 1);
    for trigger in ["pull_request", "push:", "workflow_run", "issue_comment"] {
        assert!(!timing.contains(trigger), "{trigger}");
    }
    let release = workflow("release.yml");
    let called = job(&release, "release-timing");
    for line in [
        "    needs: verify",
        "    uses: ./.github/workflows/release-timing.yml",
        "      candidate_built: true",
    ] {
        assert!(called.contains(&line), "{line}: {called:#?}");
    }
    // Like Measure, it never gates publishing.
    let publish = job(&release, "publish");
    let needs = publish
        .iter()
        .find(|line| line.starts_with("    needs:"))
        .unwrap();
    assert!(!needs.contains("release-timing"), "{publish:#?}");
    // A release brings its own archives; a daily or manual run builds them.
    let dist = job(&timing, "dist");
    assert!(dist.contains(&"      && !inputs.candidate_built"));
    assert!(dist.contains(&"        run: cargo xtask dist"));
}

/// #1940: only the schedule asks whether main's head was already timed, on a
/// hosted runner that may read the workflow's runs and nothing more. The
/// archives are built unless the answer is no; a manual run, a release and a
/// failed look-up, which leave no answer, run the suite. An own machine's job
/// runs after a built archive, or on a release's own, and never because the
/// daily run built none.
#[test]
fn the_daily_run_times_nothing_when_main_was_already_timed() {
    let timing = workflow("release-timing.yml");
    let due = job(&timing, "due");
    for line in [
        "    if: github.event_name == 'schedule'",
        "    runs-on: ubuntu-24.04",
        "    continue-on-error: true",
        "    permissions:",
        "      actions: read",
        "      contents: read",
        "      due: ${{ steps.due.outputs.due }}",
        "        run: python3 tools/release-timing-due.py --repo \"$GITHUB_REPOSITORY\" --commit \"$GITHUB_SHA\" --run-id \"$GITHUB_RUN_ID\" | tee -a \"$GITHUB_OUTPUT\"",
    ] {
        assert!(due.contains(&line), "{line}: {due:#?}");
    }
    assert!(!due.iter().any(|line| line.contains("write")), "{due:#?}");
    // The workflow's own permission is to read the code, and no other job
    // asks for more.
    assert!(timing.contains("\npermissions:\n  contents: read\n"));
    assert_eq!(timing.matches("permissions:").count(), 2);
    let dist = job(&timing, "dist");
    for line in [
        "    needs: due",
        "      !cancelled()",
        "      && needs.due.outputs.due != 'false'",
    ] {
        assert!(dist.contains(&line), "{line}: {dist:#?}");
    }
    assert!(!dist.iter().any(|line| line.contains("self-hosted")));
}

#[test]
fn release_timing_runs_each_system_on_its_own_listed_runner_against_the_exact_archive() {
    let timing = workflow("release-timing.yml");
    for (name, os, _) in JOBS {
        let lines = job(&timing, name);
        for line in [
            format!("    runs-on: [self-hosted, {os}, X64, climon2-quality]"),
            format!("      && contains(vars.CLIMON2_OWN_RUNNERS, '{name}')"),
            "      && (needs.dist.result == 'success' || (inputs.candidate_built && needs.dist.result == 'skipped'))"
                .to_owned(),
            "          path: target/release-timing-dist".to_owned(),
            "        run: cargo xtask release-timing --archive \"$CLIMON2_RELEASE_TIMING_ARCHIVE\""
                .to_owned(),
        ] {
            assert!(lines.contains(&line.as_str()), "{name}: {line}: {lines:#?}");
        }
        assert!(
            lines.iter().any(|line| line.contains("SHA256SUMS")),
            "{name} checks the exact artifact: {lines:#?}"
        );
        // A failed bound fails the job: nothing lets the check step fail
        // quietly.
        let check = lines
            .iter()
            .position(|line| line.contains("cargo xtask release-timing"))
            .unwrap();
        assert_eq!(
            lines[check - 1],
            "      - name: Check every real-time bound on this exact archive",
            "{name}"
        );
    }
    // The end-to-end suite needs the whole workspace built (Unix only).
    for name in ["linux", "macos"] {
        assert!(
            job(&timing, name).contains(&"        run: cargo test --workspace --locked --no-run")
        );
    }
}

/// Each gate of quality.yml has a queueing concurrency group of its own.
/// The Linux and Windows gates share the PC but start at once (#1789), so
/// each release-timing job takes one gate's runner and the other's group,
/// and the Windows job waits for the Linux one: no gate of a machine and no
/// other release-timing job runs while one runs.
#[test]
fn release_timing_shares_a_concurrency_group_with_its_machines_gates() {
    let quality = workflow("quality.yml");
    let timing = workflow("release-timing.yml");
    for (name, os, group) in JOBS {
        let gate = job(&quality, name);
        let own = format!("      group: own-hardware-{name}-gate");
        let at = gate
            .iter()
            .position(|line| *line == own)
            .unwrap_or_else(|| panic!("{name}: {gate:#?}"));
        // The Windows gate's second job takes the group by its anchor
        // (gate_order.rs).
        let key = if name == "windows" {
            "    concurrency: &windows-machine"
        } else {
            "    concurrency:"
        };
        assert_eq!(gate[at - 1], key);
        assert_eq!(gate[at + 1], "      queue: max");
        let lines = job(&timing, name);
        let shared = format!("      group: {group}");
        let at = lines
            .iter()
            .position(|line| *line == shared)
            .unwrap_or_else(|| panic!("{name}: {lines:#?}"));
        assert_eq!(lines[at - 1], "    concurrency:");
        assert_eq!(lines[at + 1], "      queue: max");
        // The group's other member is the gate on this job's machine, and
        // this job's runner is the other gate's.
        let runner = format!("    runs-on: [self-hosted, {os}, X64, climon2-quality]");
        assert!(gate.contains(&runner.as_str()), "{name}");
    }
    assert!(!timing.contains("cancel-in-progress"));
    assert!(job(&timing, "windows").contains(&"    needs: [dist, linux]"));
}
