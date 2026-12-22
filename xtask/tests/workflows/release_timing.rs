//! #1820 (owner decision, 2026-12-21): the real-time bounds only a release
//! archive shows run in `cargo xtask release-timing`, against the exact
//! archive, on the owner's own machines: on every push to main and on every
//! release, never on pull requests, each system only while
//! `CLIMON2_OWN_RUNNERS` lists it, and never while a Quality gate loads its
//! machine.
use super::{job, triggers, workflow};

/// Each system's job, its runner's system, and the concurrency group it
/// shares with a gate.
const JOBS: [(&str, &str, &str); 3] = [
    ("linux", "Linux", "own-hardware-windows-gate"),
    ("windows", "Windows", "own-hardware-linux-gate"),
    ("macos", "macOS", "own-hardware-macos-gate"),
];

#[test]
fn release_timing_runs_on_pushes_to_main_and_releases_never_on_pull_requests() {
    let timing = workflow("release-timing.yml");
    assert_eq!(triggers(&timing), ["push", "workflow_call"]);
    assert!(timing.contains("\non:\n  push:\n    branches: [main]\n"));
    assert!(!timing.contains("pull_request"));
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
    // A release brings its own archives; a push to main builds them.
    let dist = job(&timing, "dist");
    assert!(dist.contains(&"    if: ${{ !inputs.candidate_built }}"));
    assert!(dist.contains(&"        run: cargo xtask dist"));
}

#[test]
fn release_timing_runs_each_system_on_its_own_listed_runner_against_the_exact_archive() {
    let timing = workflow("release-timing.yml");
    for (name, os, _) in JOBS {
        let lines = job(&timing, name);
        for line in [
            format!("    runs-on: [self-hosted, {os}, X64, climon2-quality]"),
            format!("      && contains(vars.CLIMON2_OWN_RUNNERS, '{name}')"),
            "      && (needs.dist.result == 'success' || needs.dist.result == 'skipped')"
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
        assert_eq!(gate[at - 1], "    concurrency:");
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
