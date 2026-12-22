//! #1663, the Windows switch (#1612 points 6 to 11; owner decisions on #1663,
//! 2026-12-21). Windows runs four jobs on a pull request, chosen by the tier
//! the Platforms job names (`tools/check-platforms.sh`,
//! `xtask/tests/check_platforms.rs`):
//!
//! | Job | Tiers that run it |
//! |---|---|
//! | Windows dist / windows-2025 | `smoke`, `platform`, `full` |
//! | Smoke / windows-2025 | `smoke`, `platform`, `full` |
//! | Platform / windows-2025 | `platform`, `full` |
//! | Scenarios / windows-2025 | `platform`, `full` |
//!
//! A pull request is `smoke`, or `platform` when its change affects Windows.
//! Only a push to main, a tag or a release is `full`, which also runs the
//! full Windows test job. The Windows archive job runs where the change
//! affects Windows and the archive jobs are in scope. `CLIMON2_WINDOWS_TESTS`
//! and the Windows scope job are retired, and so is the neutral job's Windows
//! leg.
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

const ALWAYS: &str = "needs.platforms.outputs.windows != 'off'";
const AFFECTED: &str =
    "needs.platforms.outputs.windows == 'platform' || needs.platforms.outputs.windows == 'full'";
const FULL: &str = "needs.platforms.outputs.windows == 'full'";

#[test]
fn the_dist_and_smoke_jobs_run_whenever_windows_runs_at_all() {
    let check = workflow("check.yml");
    for (name, title) in [
        ("windows-dist", "Windows dist / windows-2025"),
        ("windows-smoke", "Smoke / windows-2025"),
    ] {
        let lines = job(&check, name);
        assert!(
            lines.contains(&format!("    name: {title}").as_str()),
            "{lines:#?}"
        );
        assert_eq!(condition(&lines), ALWAYS, "{name}");
        assert!(lines.contains(&"    runs-on: windows-2025"), "{name}");
    }
    assert_eq!(
        needs(&job(&check, "windows-smoke")),
        "[platforms, windows-dist]"
    );
}

#[test]
fn the_platform_and_scenarios_jobs_run_only_when_the_change_affects_windows() {
    let check = workflow("check.yml");
    for (name, title) in [
        ("windows-platform", "Platform / windows-2025"),
        ("windows-scenarios", "Scenarios / windows-2025"),
    ] {
        let lines = job(&check, name);
        assert!(
            lines.contains(&format!("    name: {title}").as_str()),
            "{lines:#?}"
        );
        assert_eq!(condition(&lines), AFFECTED, "{name}");
        assert!(lines.contains(&"    runs-on: windows-2025"), "{name}");
    }
    assert_eq!(needs(&job(&check, "windows-platform")), "platforms");
    assert_eq!(
        needs(&job(&check, "windows-scenarios")),
        "[platforms, windows-dist]"
    );
    let archive = job(&check, "windows-archive");
    assert_eq!(
        condition(&archive),
        format!("needs.archive-scope.outputs.test == 'true' && ({AFFECTED})")
    );
}

/// The Platform job runs the whole platform package with no list of test
/// files, and the launcher's and the installer's tests, and lints the
/// Windows-only code no Linux run compiles. The cross-account test in the
/// platform package logs on as a second account the job creates first.
#[test]
fn the_platform_job_tests_the_platform_package_the_launcher_and_the_installer() {
    let check = workflow("check.yml");
    let lines = job(&check, "windows-platform");
    let runs: Vec<_> = lines
        .iter()
        .filter_map(|line| line.trim().strip_prefix("run: cargo "))
        .collect();
    assert_eq!(
        runs,
        [
            "clippy --locked -p climon2-platform -p climon2-launcher -p climon2-install --all-targets -- -D warnings",
            "test --locked -p climon2-platform -p climon2-launcher -p climon2-install --no-fail-fast",
        ]
    );
    let position = |start: &str| {
        lines
            .iter()
            .position(|line| line.trim().starts_with(start))
            .unwrap_or_else(|| panic!("no line {start:?}: {lines:#?}"))
    };
    assert!(
        position("- name: Create the second account")
            < position("- name: Test the platform package")
    );
    assert!(
        lines
            .iter()
            .any(|line| line.contains("CLIMON2_SECOND_ACCOUNT=c2second"))
    );
}

/// The smoke test and the platform scenarios each run on the exact zip the
/// Windows Dist job built, from the same steps; each names its own test files
/// and nothing else of the CLI's tests.
#[test]
fn the_smoke_and_scenarios_jobs_test_the_exact_windows_zip() {
    let check = workflow("check.yml");
    let smoke = job(&check, "windows-smoke");
    let scenarios = job(&check, "windows-scenarios");
    assert!(
        smoke.contains(&"    steps: &windows-on-archive"),
        "{smoke:#?}"
    );
    assert!(scenarios.contains(&"    steps: *windows-on-archive"));
    for (lines, kind, tests) in [
        (&smoke, "smoke", "--test smoke_windows"),
        (
            &scenarios,
            "scenarios",
            "--test scenarios_windows --test scenarios_windows_relays",
        ),
    ] {
        assert!(lines.contains(&format!("      KIND: {kind}").as_str()));
        assert!(
            lines.contains(&format!("      TESTS: {tests}").as_str()),
            "{lines:#?}"
        );
    }
    for line in [
        "          name: release-dist-windows-x86_64-msvc",
        "          sha256sum -c SHA256SUMS",
        "          echo \"CLIMON2_E2E_ARCHIVE=$(cygpath -w \"$PWD/${archives[0]}\")\" >> \"$GITHUB_ENV\"",
        "        run: cargo build --locked -p climon2-second-release",
        "        run: cargo test --locked -p climon2-cli $TESTS --no-fail-fast",
        "          CLIMON2_TEST_EVIDENCE: ${{ runner.temp }}/test-evidence",
        "          name: test-evidence-${{ env.KIND }}-windows-2025",
        "          name: crash-evidence-${{ env.KIND }}-windows-2025",
    ] {
        assert!(smoke.contains(&line), "{line}: {smoke:#?}");
    }
    for file in [
        "smoke_windows.rs",
        "scenarios_windows.rs",
        "scenarios_windows_relays.rs",
    ] {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../crates/climon2-cli/tests")
            .join(file);
        assert!(path.is_file(), "{}", path.display());
    }
}

/// The full Windows tests stay, but only where Windows runs in full: the
/// Windows test job, a push to main, a tag or a release (owner decision on
/// #1663, 2026-12-21). The neutral job runs on Linux alone.
#[test]
fn only_a_full_run_runs_the_full_windows_tests() {
    let check = workflow("check.yml");
    let tests = job(&check, "windows-test");
    assert_eq!(condition(&tests), FULL);
    assert_eq!(needs(&tests), "[platforms, windows-dist]");
    assert!(
        tests.iter().any(|line| line.trim()
            == "cargo test --locked -p climon2-launcher -p climon2-cli --no-fail-fast"),
        "{tests:#?}"
    );
    let neutral = job(&check, "neutral");
    assert!(
        neutral.contains(&"        os: [ubuntu-24.04]"),
        "{neutral:#?}"
    );
    assert!(!check.contains("windows-latest"));
}

/// `CLIMON2_WINDOWS_TESTS` is retired: no workflow, tool or merge-readiness
/// rule reads it, and no job waits for the retired Windows scope.
#[test]
fn no_workflow_or_tool_reads_the_retired_windows_switch() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    for folder in [".github/workflows", "tools"] {
        for entry in fs::read_dir(root.join(folder)).unwrap() {
            let path = entry.unwrap().path();
            if path.is_file() {
                let text = fs::read_to_string(&path).unwrap();
                assert!(
                    !text.contains("WINDOWS_TESTS")
                        && !text.contains("windows-tests")
                        && !text.contains("windows-scope")
                        && !text.contains("Windows scope"),
                    "{}",
                    path.display()
                );
            }
        }
    }
}
