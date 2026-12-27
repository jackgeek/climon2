//! #1662, the macOS switch (#1612 points 6 to 10; owner decision on #1662,
//! 2026-12-21). macOS runs four jobs on a pull request, chosen by the tier
//! the Platforms job names (`tools/check-platforms.sh`,
//! `xtask/tests/check_platforms.rs`):
//!
//! | Job | Tiers that run it |
//! |---|---|
//! | Release artifact / macos-universal | `smoke`, `platform`, `full` |
//! | Smoke / <machine> | `smoke`, `platform`, `full` |
//! | Platform / <machine> | `platform`, `full` |
//! | Scenarios / <machine> | `platform`, `full` |
//!
//! A pull request is `smoke`, or `platform` when its change affects macOS.
//! A push to main, a tag or a release is `full`, and so is a pull request that
//! changes a test file only macOS compiles (#2009). `full` also runs the
//! macOS leg of the full test job and the final archive's end-to-end run.
//! `CLIMON2_MACOS_TESTS` is retired.
//!
//! #1914: the machine is the hosted runner the attempt asks for, `macos-15`
//! first. The Platforms job's `macos_runners` output lists one for each
//! attempt of a pull request's or of main's run
//! (`xtask/tests/check_platforms.rs`); a tag and a release stay on
//! `macos-15`.
use super::{job, workflow};
use std::{fs, path::Path};

/// The job's one-line `if:` condition.
fn condition<'a>(lines: &[&'a str]) -> &'a str {
    lines
        .iter()
        .find_map(|line| line.strip_prefix("    if: "))
        .unwrap_or_else(|| panic!("no condition: {lines:#?}"))
}

/// The job's `needs:` line.
fn needs<'a>(lines: &[&'a str]) -> &'a str {
    lines
        .iter()
        .find_map(|line| line.strip_prefix("    needs: "))
        .unwrap_or_else(|| panic!("no needs: {lines:#?}"))
}

const ALWAYS: &str = "needs.platforms.outputs.macos != 'off'";
const AFFECTED: &str =
    "needs.platforms.outputs.macos == 'platform' || needs.platforms.outputs.macos == 'full'";
const FULL: &str = "needs.platforms.outputs.macos == 'full'";
/// The machine this attempt's macOS jobs ask for: the Platforms job's entry
/// for the attempt, and `macos-15` where it lists none.
const MACHINE: &str =
    "fromJSON(needs.platforms.outputs.macos_runners || '[]')[github.run_attempt] || 'macos-15'";

/// Whether the job asks for this attempt's machine.
fn runs_on_the_attempts_machine(lines: &[&str]) -> bool {
    lines.contains(&format!("    runs-on: ${{{{ {MACHINE} }}}}").as_str())
}

#[test]
fn the_release_artifact_and_smoke_jobs_run_whenever_macos_runs_at_all() {
    let check = workflow("check.yml");
    for (name, title) in [
        ("macos-dist", "Release artifact / macos-universal"),
        (
            "macos-smoke",
            format!("Smoke / ${{{{ {MACHINE} }}}}").as_str(),
        ),
    ] {
        let lines = job(&check, name);
        assert!(
            lines.contains(&format!("    name: {title}").as_str()),
            "{lines:#?}"
        );
        assert_eq!(condition(&lines), ALWAYS, "{name}");
        assert!(runs_on_the_attempts_machine(&lines), "{name}");
    }
    assert_eq!(
        needs(&job(&check, "macos-smoke")),
        "[platforms, macos-dist]"
    );
}

#[test]
fn the_platform_and_scenarios_jobs_run_only_when_the_change_affects_macos() {
    let check = workflow("check.yml");
    for (name, title) in [
        (
            "macos-platform",
            format!("Platform / ${{{{ {MACHINE} }}}}").as_str(),
        ),
        (
            "macos-scenarios",
            format!("Scenarios / ${{{{ {MACHINE} }}}}").as_str(),
        ),
    ] {
        let lines = job(&check, name);
        assert!(
            lines.contains(&format!("    name: {title}").as_str()),
            "{lines:#?}"
        );
        assert_eq!(condition(&lines), AFFECTED, "{name}");
        assert!(runs_on_the_attempts_machine(&lines), "{name}");
    }
    assert_eq!(needs(&job(&check, "macos-platform")), "platforms");
    assert_eq!(
        needs(&job(&check, "macos-scenarios")),
        "[platforms, macos-dist]"
    );
}

/// The Platform job runs the whole platform package with no list of test
/// files, the launcher's and the installer's tests, and those of the plugin
/// base with the stand-in they start, and lints the
/// macOS-only code no Linux run compiles. It then tests the plugin host and
/// every first-party transport plugin (#2539).
#[test]
fn the_platform_job_tests_the_platform_package_the_launcher_and_the_installer() {
    let check = workflow("check.yml");
    let lines = job(&check, "macos-platform");
    let runs: Vec<_> = lines
        .iter()
        .filter_map(|line| line.trim().strip_prefix("run: cargo "))
        .collect();
    assert_eq!(
        runs,
        [
            "clippy --locked -p climon2-platform -p climon2-launcher -p climon2-install -p climon2-provider-stand-in -p climon2-plugin-base --all-targets -- -D warnings",
            "test --locked -p climon2-platform -p climon2-launcher -p climon2-install -p climon2-provider-stand-in -p climon2-plugin-base --no-fail-fast",
            "test --locked -p climon2-plugin-host -p climon2-plugin-stand-in -p climon2-provider-stand-in -p 'climon2-transport-*' --no-fail-fast",
        ]
    );
}

/// The smoke test and the platform scenarios each run on the exact archive
/// the Release artifact job built, from the same steps; each names its own
/// test file and nothing else of the end-to-end crate.
#[test]
fn the_smoke_and_scenarios_jobs_test_the_exact_macos_archive() {
    let check = workflow("check.yml");
    let smoke = job(&check, "macos-smoke");
    let scenarios = job(&check, "macos-scenarios");
    assert!(
        smoke.contains(&"    steps: &macos-on-archive"),
        "{smoke:#?}"
    );
    assert!(scenarios.contains(&"    steps: *macos-on-archive"));
    for (lines, tests) in [(&smoke, "smoke_macos"), (&scenarios, "scenarios_macos")] {
        assert!(lines.contains(&"      PLATFORM: macos-universal"));
        assert!(
            lines.contains(&format!("      TESTS: {tests}").as_str()),
            "{lines:#?}"
        );
    }
    for line in [
        "          name: release-dist-${{ env.PLATFORM }}",
        "          shasum -a 256 -c SHA256SUMS",
        "          echo \"CLIMON2_E2E_ARCHIVE=$archive\" >> \"$GITHUB_ENV\"",
        "      - uses: ./.github/actions/controlled-bash",
        "        run: cargo test --workspace --locked --no-run",
        "        run: cargo test --locked -p climon2-e2e --test \"$TESTS\" --no-fail-fast",
    ] {
        assert!(smoke.contains(&line), "{line}: {smoke:#?}");
    }
    for file in ["smoke_macos.rs", "scenarios_macos.rs"] {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../crates/climon2-e2e/tests")
            .join(file);
        assert!(path.is_file(), "{}", path.display());
    }
}

/// The published header's layout is checked against macOS's native target
/// where the macOS archive is built, as no other pull request job runs on
/// macOS.
#[test]
fn the_release_artifact_job_checks_the_native_layout_on_macos() {
    let check = workflow("check.yml");
    let dist = job(&check, "linux-dist");
    for (at, line) in dist.iter().enumerate() {
        if line.contains("--test native_layout") || line.contains("monitor-client/check.py") {
            assert_eq!(
                dist[at - 1].trim(),
                "if: ${{ !cancelled() && runner.os == 'macOS' }}",
                "{line}"
            );
        }
    }
    assert!(dist.contains(
        &"        run: cargo test --locked -p climon2-core --test native_layout --no-fail-fast"
    ));
    assert!(job(&check, "macos-dist").contains(&"    steps: *unix-dist"));
}

/// The full macOS tests stay, but only where macOS runs in full: the macOS
/// leg of the test job, the final archive's end-to-end run, and (at release)
/// the hosted mutation job, which still runs in full only with `mutate_all`.
#[test]
fn only_a_full_run_runs_the_full_macos_tests() {
    let check = workflow("check.yml");
    let tests = job(&check, "macos");
    assert!(
        tests.contains(
            &format!(
                "          ${{{{ fromJSON(needs.platforms.outputs.macos == 'full' && format('[\"{{0}}\", \"ubuntu-24.04\"]', {MACHINE}) || '[\"ubuntu-24.04\"]') }}}}"
            )
            .as_str()
        ),
        "{tests:#?}"
    );
    assert!(tests.contains(&"          cargo xtask test --workspace"));
    let archive = job(&check, "macos-archive");
    assert_eq!(
        condition(&archive),
        format!("needs.archive-scope.outputs.test == 'true' && {FULL}")
    );
    let archive_tests = archive.join("\n");
    assert!(archive_tests.contains("    steps: *unix-archive"));
}

/// `CLIMON2_MACOS_TESTS` is retired: no workflow, tool or merge-readiness
/// rule reads it.
#[test]
fn no_workflow_or_tool_reads_the_retired_macos_switch() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    for folder in [".github/workflows", "tools"] {
        for entry in fs::read_dir(root.join(folder)).unwrap() {
            let path = entry.unwrap().path();
            if path.is_file() {
                let text = fs::read_to_string(&path).unwrap();
                assert!(
                    !text.contains("MACOS_TESTS") && !text.contains("macos-tests"),
                    "{}",
                    path.display()
                );
            }
        }
    }
}

/// #1914: every macOS job of a pull request and of main asks for this
/// attempt's machine, by the one expression, and tells
/// `tools/runner-machine.sh` the label it asked for, which fails the job on
/// another processor and writes the machine in the job's summary
/// (`xtask/tests/runner_machine.rs`). The Platforms job tells the script the
/// run's ref and whether a release called, which keep tags and releases on
/// `macos-15`.
#[test]
fn every_macos_job_asks_for_the_attempts_machine_and_checks_it() {
    let check = workflow("check.yml");
    let platforms = job(&check, "platforms");
    for line in [
        "      macos_runners: ${{ steps.decide.outputs.macos_runners }}",
        "          REF: ${{ github.ref }}",
        "          RELEASE: ${{ inputs.mutate_all || false }}",
    ] {
        assert!(platforms.contains(&line), "{line}: {platforms:#?}");
    }
    let label = format!("      RUNNER_LABEL: ${{{{ {MACHINE} }}}}");
    for name in [
        "macos-dist",
        "macos-smoke",
        "macos-scenarios",
        "macos-platform",
        "macos-archive",
    ] {
        let lines = job(&check, name);
        assert!(runs_on_the_attempts_machine(&lines), "{name}: {lines:#?}");
        assert!(
            lines.contains(&label.as_str()) || lines.contains(&"    env: *macos-artifact"),
            "{name}: {lines:#?}"
        );
        assert!(
            lines
                .iter()
                .any(|line| line.starts_with("    needs:") && line.contains("platforms")),
            "{name}: {lines:#?}"
        );
    }
    // Each set of steps the macOS jobs share, and the Platform job's own,
    // runs the check after its checkout.
    for name in [
        "macos",
        "linux-dist",
        "macos-smoke",
        "macos-platform",
        "linux-archive",
    ] {
        let lines = job(&check, name);
        assert!(
            lines
                .iter()
                .any(|line| line.trim_end().ends_with("bash tools/runner-machine.sh")),
            "{name}: {lines:#?}"
        );
    }
    for (name, steps) in [
        ("macos-dist", "*unix-dist"),
        ("macos-scenarios", "*macos-on-archive"),
        ("macos-archive", "*unix-archive"),
    ] {
        let lines = job(&check, name);
        assert!(
            lines.contains(&format!("    steps: {steps}").as_str()),
            "{name}: {lines:#?}"
        );
    }
    // The full test job's macOS leg takes its label from its matrix.
    assert!(job(&check, "macos").contains(&"          RUNNER_LABEL: ${{ matrix.runner }}"));
}

/// #1914: only the release's own mutation job names a macOS machine outright,
/// `macos-15`, and it runs for a release alone. No job of check.yml, of the
/// release or of Measure names a machine of the owner's, so no pull request,
/// tag or release reaches one from them (`workflows.rs`,
/// `own_hardware_gates_run_on_push_never_on_pull_requests`), and no workflow
/// names a hosted macOS machine by an expression but check.yml.
#[test]
fn no_other_job_changes_its_macos_machine() {
    let check = workflow("check.yml");
    let literal: Vec<_> = check
        .lines()
        .filter(|line| line.trim_start().starts_with("runs-on: macos"))
        .collect();
    assert_eq!(literal, ["    runs-on: macos-15"]);
    let quality = job(&check, "quality");
    assert!(quality.contains(&"    runs-on: macos-15"));
    assert!(quality.contains(&"      && inputs.mutate_all == true"));
    assert!(quality.contains(&"        run: test \"$(uname -m)\" = arm64"));
    // Every other use of the Platforms job's list is the one expression.
    for line in check.lines().filter(|line| line.contains("macos_runners")) {
        assert!(
            line.contains(MACHINE) || line.contains("steps.decide.outputs.macos_runners"),
            "{line}"
        );
    }
    for name in [
        "release.yml",
        "measure.yml",
        "release-timing.yml",
        "quality.yml",
    ] {
        let text = workflow(name);
        assert!(!text.contains("macos_runners"), "{name}");
        assert!(!text.contains("run_attempt"), "{name}");
    }
}

/// #1914: a release fails unless the Apple silicon half of its archive was
/// tested. Its check.yml call sets `mutate_all`, which keeps every macOS job
/// there on `macos-15`; its qualification runs the acceptance matrix on
/// `macos-15` (`workflows.rs`,
/// `qualification_always_runs_on_all_three_native_runners`). Publishing needs
/// the call and the verdict, and the verdict blocks a release whose
/// `macos-arm64` evidence is missing (`xtask/src/qualify/verdict.rs`), so a
/// `macos-15` job GitHub had no runner for fails the release.
#[test]
fn a_release_is_tested_on_apple_silicon_or_fails() {
    let release = workflow("release.yml");
    let verify = job(&release, "verify");
    assert!(verify.contains(&"    uses: ./.github/workflows/check.yml"));
    assert!(verify.contains(&"      mutate_all: true"));
    let qualify = job(&release, "qualify");
    assert!(qualify.contains(&"          - runner: macos-15"));
    assert!(qualify.contains(&"            platform: macos-arm64"));
    assert!(qualify.contains(&"    runs-on: ${{ matrix.runner }}"));
    assert!(
        qualify.contains(
            &"          if [[ \"$RUNNER_LABEL\" != macos-15 ]]; then expected=x86_64; fi"
        )
    );
    assert_eq!(
        needs(&job(&release, "verdict")),
        "[verify, qualify, qualify-windows]"
    );
    assert_eq!(
        needs(&job(&release, "publish")),
        "[verify, candidate, verdict]"
    );
}

/// #1940 (owner decision, 2026-12-22): a pull request into a feature branch
/// merges without waiting for GitHub's macOS machines, and the push that
/// merges it runs the macOS jobs it left out
/// (`xtask/tests/check_platforms.rs`). So Checks also starts on a push to a
/// feature branch, tells the script which commit the push replaced, and skips
/// each Linux job when the script says `linux=off`; the macOS jobs ask only
/// for their tier, and the Windows jobs for theirs, which is `off`. No push
/// cancels another's run, so no merge's macOS result is lost.
#[test]
fn a_feature_branchs_push_runs_only_the_macos_jobs_and_is_never_cancelled() {
    let check = workflow("check.yml");
    assert!(check.contains(
        "    # out (#1940); see the platforms job.\n    branches: [main, \"feature/**\"]\n    paths:\n"
    ));
    let platforms = job(&check, "platforms");
    for line in [
        "      linux: ${{ steps.decide.outputs.linux }}",
        "          BEFORE: ${{ github.event.before }}",
    ] {
        assert!(platforms.contains(&line), "{line}: {platforms:#?}");
    }
    const LINUX: &str = "needs.platforms.outputs.linux != 'off'";
    for name in ["macos", "neutral", "archive-scope", "linux-dist"] {
        assert_eq!(condition(&job(&check, name)), LINUX, "{name}");
    }
    // The two archive jobs wait for the scope, which that leaves skipped.
    for name in ["linux-archive", "macos-archive"] {
        let lines = job(&check, name);
        assert!(needs(&lines).contains("archive-scope"), "{name}");
        assert!(
            condition(&lines).starts_with("needs.archive-scope.outputs.test == 'true'"),
            "{name}"
        );
    }
    // Every other job with a runner is a macOS or Windows job, which asks
    // for its system's tier.
    let mut others = 0;
    for name in [
        "macos-dist",
        "macos-smoke",
        "macos-scenarios",
        "macos-platform",
        "quality",
        "windows-test",
        "windows-quality",
        "windows-dist",
        "windows-smoke",
        "windows-scenarios",
        "windows-test-hooks",
        "windows-platform",
        "windows-archive",
    ] {
        let lines = job(&check, name).join("\n");
        let system = if name.starts_with("windows") {
            "windows"
        } else {
            "macos"
        };
        assert!(
            lines.contains(&format!("needs.platforms.outputs.{system}")),
            "{name}"
        );
        others += 1;
    }
    let jobs = check
        .split("\njobs:\n")
        .nth(1)
        .unwrap()
        .lines()
        .filter(|line| line.starts_with("  ") && !line.starts_with("   ") && line.ends_with(':'))
        .filter(|line| !line.trim_start().starts_with('#'))
        .count();
    assert_eq!(jobs, 1 + 4 + 2 + others, "a new job says when it runs");
    assert!(check.contains(
        "  group: ${{ github.event_name == 'pull_request' && format('checks-pr-{0}', github.event.pull_request.number) || format('checks-run-{0}', github.run_id) }}\n"
    ));
}
