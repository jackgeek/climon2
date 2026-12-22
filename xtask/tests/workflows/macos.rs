//! #1662, the macOS switch (#1612 points 6 to 10; owner decision on #1662,
//! 2026-12-21). macOS runs four jobs on a pull request, chosen by the tier
//! the Platforms job names (`tools/check-platforms.sh`,
//! `xtask/tests/check_platforms.rs`):
//!
//! | Job | Tiers that run it |
//! |---|---|
//! | Release artifact / macos-universal | `smoke`, `platform`, `full` |
//! | Smoke / macos-15 | `smoke`, `platform`, `full` |
//! | Platform / macos-15 | `platform`, `full` |
//! | Scenarios / macos-15 | `platform`, `full` |
//!
//! A pull request is `smoke`, or `platform` when its change affects macOS.
//! Only a push to main, a tag or a release is `full`, which also runs the
//! macOS leg of the full test job and the final archive's end-to-end run.
//! `CLIMON2_MACOS_TESTS` is retired.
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

#[test]
fn the_release_artifact_and_smoke_jobs_run_whenever_macos_runs_at_all() {
    let check = workflow("check.yml");
    for (name, title) in [
        ("macos-dist", "Release artifact / macos-universal"),
        ("macos-smoke", "Smoke / macos-15"),
    ] {
        let lines = job(&check, name);
        assert!(
            lines.contains(&format!("    name: {title}").as_str()),
            "{lines:#?}"
        );
        assert_eq!(condition(&lines), ALWAYS, "{name}");
        assert!(lines.contains(&"    runs-on: macos-15"), "{name}");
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
        ("macos-platform", "Platform / macos-15"),
        ("macos-scenarios", "Scenarios / macos-15"),
    ] {
        let lines = job(&check, name);
        assert!(
            lines.contains(&format!("    name: {title}").as_str()),
            "{lines:#?}"
        );
        assert_eq!(condition(&lines), AFFECTED, "{name}");
        assert!(lines.contains(&"    runs-on: macos-15"), "{name}");
    }
    assert_eq!(needs(&job(&check, "macos-platform")), "platforms");
    assert_eq!(
        needs(&job(&check, "macos-scenarios")),
        "[platforms, macos-dist]"
    );
}

/// The Platform job runs the whole platform package with no list of test
/// files, and the launcher's and the installer's tests, and lints the
/// macOS-only code no Linux run compiles.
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
            "clippy --locked -p climon2-platform -p climon2-launcher -p climon2-install --all-targets -- -D warnings",
            "test --locked -p climon2-platform -p climon2-launcher -p climon2-install --no-fail-fast",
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
            &"          ${{ fromJSON(needs.platforms.outputs.macos == 'full' && '[\"macos-15\", \"ubuntu-24.04\"]' || '[\"ubuntu-24.04\"]') }}"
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
