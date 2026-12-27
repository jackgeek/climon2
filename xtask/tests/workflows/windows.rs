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
//! A push to main, a tag or a release is `full`, and so is a pull request that
//! changes a test file only Windows compiles (#2009). `full` also runs the
//! full Windows test job, against the zip, and the test hooks job, against
//! programs built with their test hooks (#1827). The Windows archive job runs where the change
//! affects Windows and the archive jobs are in scope. `CLIMON2_WINDOWS_TESTS`
//! and the Windows scope job are retired, and so is the neutral job's Windows
//! leg.
use super::{job, workflow};
use std::{collections::BTreeSet, fs, path::Path};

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
/// Windows test job, in the `full` tier alone (owner decision on #1663,
/// 2026-12-21). The neutral job runs on Linux alone.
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

/// The Windows test files of every package that ask whether they run against
/// a release archive, as `package/file stem`: in the file itself or in its
/// module folder, outside comments.
fn suites_that_ask_for_an_archive() -> BTreeSet<String> {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("../crates");
    let mut found = BTreeSet::new();
    for package in fs::read_dir(crates).unwrap() {
        let package = package.unwrap().path();
        for file in fs::read_dir(package.join("tests")).into_iter().flatten() {
            let file = file.unwrap().path();
            let stem = file.file_stem().unwrap().to_str().unwrap().to_owned();
            if file.extension().is_none_or(|extension| extension != "rs")
                || !stem.contains("_windows")
            {
                continue;
            }
            let modules = fs::read_dir(file.with_extension("")).into_iter().flatten();
            let mut files: Vec<_> = modules.map(|module| module.unwrap().path()).collect();
            files.push(file);
            if files.iter().any(|file| asks_for_an_archive(file)) {
                let package = package.file_name().unwrap().to_str().unwrap();
                found.insert(format!("{package}/{stem}"));
            }
        }
    }
    found
}

/// Whether the code of `file` reads `CLIMON2_E2E_ARCHIVE` or calls an
/// `archive()` that does.
fn asks_for_an_archive(file: &Path) -> bool {
    fs::read_to_string(file)
        .unwrap()
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .any(|line| line.contains("CLIMON2_E2E_ARCHIVE") || line.contains("archive()"))
}

/// #1827: a suite that asks whether it runs against a release archive has a
/// branch only a test build takes, such as LOSS-07's backoff checked to the
/// millisecond on a hook clock. The Windows test job runs the CLI's suites
/// against the zip, so the test hooks job runs every such suite against this
/// build's programs. A suite that starts to ask must join the job's list.
#[test]
fn the_test_hooks_job_runs_every_suite_with_a_branch_only_a_test_build_takes() {
    let mut asking = suites_that_ask_for_an_archive();
    // Without an archive the installer's archive tests pass without running
    // (`Test the installer`): their other branch checks nothing.
    assert!(asking.remove("climon2-install/archive_windows"));
    // The Windows test job runs it on the test build (`windows_page.rs`).
    assert!(asking.remove("climon2-e2e/web_windows_notifications"));
    let check = workflow("check.yml");
    let lines = job(&check, "windows-test-hooks");
    let tests = lines
        .iter()
        .find_map(|line| line.strip_prefix("        run: cargo test --locked -p climon2-cli "))
        .and_then(|tests| tests.strip_suffix(" --no-fail-fast"))
        .unwrap_or_else(|| panic!("no run of the CLI's suites: {lines:#?}"));
    let run: BTreeSet<_> = tests
        .split(" --test ")
        .map(|suite| format!("climon2-cli/{}", suite.trim_start_matches("--test ")))
        .collect();
    assert_eq!(run, asking);

    // Which product to install is asked in the harness (`Package`). A helper
    // that the suites share and that asked for more would give every suite
    // that uses it such a branch.
    let support = Path::new(env!("CARGO_MANIFEST_DIR")).join("../crates/climon2-cli/tests/support");
    let shared: Vec<_> = fs::read_dir(support)
        .unwrap()
        .map(|file| file.unwrap().path())
        .filter(|file| asks_for_an_archive(file))
        .map(|file| file.file_name().unwrap().to_owned())
        .collect();
    assert_eq!(shared, [""; 0]);
}

/// #1827 (owner decision): a job of its own, beside the Windows test and
/// archive jobs, so it waits for no zip. It runs where the suites it covers
/// run, in the `full` tier, and never names an archive to them.
#[test]
fn the_test_hooks_job_runs_beside_the_full_windows_tests_and_names_no_archive() {
    let check = workflow("check.yml");
    let lines = job(&check, "windows-test-hooks");
    assert!(lines.contains(&"    name: Windows test hooks / windows-2025"));
    assert!(lines.contains(&"    runs-on: windows-2025"));
    assert_eq!(needs(&lines), "platforms");
    assert_eq!(condition(&lines), FULL);
    for absent in ["ARCHIVE", "download-artifact", "*windows-on-archive"] {
        assert!(
            !lines.iter().any(|line| line.contains(absent)),
            "{absent}: {lines:#?}"
        );
    }
    // Shared with the smoke job, whose artifacts the job's KIND names too.
    assert!(lines.contains(&"      KIND: test-hooks"));
    for step in [
        "*conpty-cache",
        "*crash-dumps",
        "*second-release",
        "*test-evidence",
        "*collect-crash-evidence",
        "*crash-evidence",
    ] {
        assert!(
            lines.contains(&format!("      - {step}").as_str()),
            "{step}: {lines:#?}"
        );
    }
}

/// #1954: the daemon's unit tests run on Windows too, not only its Windows
/// test file: five of them failed there and nothing said so.
#[test]
fn the_windows_test_job_runs_the_daemons_unit_tests() {
    let check = workflow("check.yml");
    let lines = job(&check, "windows-test");
    let run = "run: cargo test --locked -p climon2-daemon --lib --test windows --no-fail-fast";
    assert!(lines.iter().any(|line| line.trim() == run), "{lines:#?}");
}

/// #1827: the suites install the programs beside the CLI's, so the job builds
/// each from a test build of its own package first, and on Windows that build
/// turns the package's test hooks on. A program without them ignores the hook
/// clock, and its suite waits until it gives up.
#[test]
fn the_test_hooks_job_builds_the_programs_with_their_test_hooks_first() {
    let check = workflow("check.yml");
    let lines = job(&check, "windows-test-hooks");
    let position = |wanted: &str| {
        lines
            .iter()
            .position(|line| line.trim().starts_with(wanted))
            .unwrap_or_else(|| panic!("no {wanted:?}: {lines:#?}"))
    };
    let suites = position("run: cargo test --locked -p climon2-cli ");
    for build in [
        "cargo test --locked -p climon2-daemon --test windows --no-run",
        "cargo test --locked -p climon2-client --test library_windows --no-run",
        "cargo test --locked -p climon2-launcher -p climon2-monitor-tui -p climon2-relay -p climon2-web --no-run",
        "- *second-release",
    ] {
        assert!(position(build) < suites, "{build}");
    }
    for package in ["climon2-daemon", "climon2-monitor-tui", "climon2-relay"] {
        let manifest = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../crates")
            .join(package)
            .join("Cargo.toml");
        let text = fs::read_to_string(manifest).unwrap().replace("\r\n", "\n");
        let windows = text
            .split("[target.'cfg(windows)'.dev-dependencies]\n")
            .nth(1)
            .and_then(|rest| rest.split("\n[").next())
            .unwrap_or_default();
        let hooked = format!("{package} = {{ path = \".\", features = [\"test-hooks\"] }}");
        assert!(windows.lines().any(|line| line == hooked), "{package}");
    }
}
