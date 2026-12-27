//! The PERF-01 measurement workflow's triggers and placement (#121; owner
//! decisions, 2026-11-16): release candidates and manual dispatch on hosted
//! macos-15, macos-15-intel, ubuntu-24.04 and, since #388, windows-2025,
//! never pull requests, and never
//! gating publication; and release qualification (#122): always on all
//! three native runners, between build and publish, blocking publication.

use std::{fs, path::Path};

#[path = "workflows/archives.rs"]
mod archives;
#[path = "workflows/dependencies.rs"]
mod dependencies;
#[path = "workflows/gate_order.rs"]
mod gate_order;
#[path = "workflows/macos.rs"]
mod macos;
#[path = "workflows/packages.rs"]
mod packages;
#[path = "workflows/release_timing.rs"]
mod release_timing;
#[path = "workflows/unix.rs"]
mod unix;
#[path = "workflows/windows.rs"]
mod windows;
#[path = "workflows/windows_page.rs"]
mod windows_page;

fn workflow(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../.github/workflows")
        .join(name);
    // A Windows checkout may turn each line ending into CRLF.
    fs::read_to_string(path)
        .expect("read workflow")
        .replace("\r\n", "\n")
}

/// The top-level `on:` block's trigger names.
fn triggers(text: &str) -> Vec<&str> {
    let block = text.split("\non:\n").nth(1).expect("an on: block");
    block
        .lines()
        .take_while(|line| line.is_empty() || line.starts_with(' '))
        .filter(|line| line.starts_with("  ") && !line.starts_with("   "))
        .map(|line| line.trim().trim_end_matches(':'))
        .collect()
}

/// The job named `name`'s lines, up to the next job.
fn job<'a>(text: &'a str, name: &str) -> Vec<&'a str> {
    let start = format!("\n  {name}:\n");
    let body = text.split(&start).nth(1).expect("the job");
    body.lines()
        .take_while(|line| line.is_empty() || line.starts_with("    "))
        .collect()
}

#[test]
fn measurement_runs_only_on_dispatch_and_release_candidate_calls() {
    let measure = workflow("measure.yml");
    assert_eq!(triggers(&measure), ["workflow_dispatch", "workflow_call"]);
    let check = workflow("check.yml");
    let named: Vec<&str> = check
        .lines()
        .map(str::trim_start)
        .filter(|line| line.contains("measure") && !line.starts_with('#'))
        .collect();
    assert_eq!(
        named,
        [
            "- name: Test the measurement harness",
            "run: cargo test --locked -p climon2-measure --no-fail-fast"
        ],
        "checks on pull requests test the harness on Windows and never measure"
    );
}

#[test]
fn measurement_covers_four_hosted_runners_and_every_geometry() {
    let measure = workflow("measure.yml");
    let jobs = job(&measure, "measure");
    assert!(
        jobs.contains(&"        runner: [macos-15, macos-15-intel, ubuntu-24.04, windows-2025]")
    );
    assert!(jobs.contains(&"        geometry: [\"80x24\", \"200x60\", \"500x200\"]"));
    assert!(
        jobs.iter().any(|line| line
            .trim_start()
            .starts_with("cargo xtask measure --archive")),
        "{jobs:#?}"
    );
    // The web monitor's page is measured where the page tests' tools run, in
    // the one job whose geometry has its cases (#1430).
    let browser: Vec<&&str> = jobs
        .iter()
        .filter(|line| line.contains("--with-browser"))
        .collect();
    assert_eq!(browser.len(), 1, "{browser:?}");
    assert!(
        browser[0].contains("== ubuntu-24.04-200x60 ]]"),
        "{browser:?}"
    );
}

#[test]
fn release_candidates_are_measured_without_gating_publication() {
    let release = workflow("release.yml");
    let measure = job(&release, "measure");
    assert!(measure.contains(&"    if: contains(github.ref_name, '-rc.')"));
    assert!(measure.contains(&"    uses: ./.github/workflows/measure.yml"));
    assert!(measure.contains(&"      candidate_built: true"));
    let publish = job(&release, "publish");
    let needs = publish
        .iter()
        .find(|line| line.starts_with("    needs:"))
        .unwrap();
    assert!(!needs.contains("measure"), "{publish:#?}");
}

/// Release qualification (#122; owner decisions, 2026-11-16): the Release
/// workflow qualifies natively on ubuntu-24.04, macos-15 and
/// macos-15-intel, always, whatever CLIMON2_MACOS_TESTS says, each job
/// recording every case with `cargo xtask qualify run` on its platform.
#[test]
fn qualification_always_runs_on_all_three_native_runners() {
    let release = workflow("release.yml");
    let qualify = job(&release, "qualify");
    for (runner, archive, platform) in [
        ("macos-15", "macos-universal", "macos-arm64"),
        ("macos-15-intel", "macos-universal", "macos-x86_64"),
        ("ubuntu-24.04", "linux-x86_64-gnu", "linux-x86_64"),
    ] {
        let at = qualify
            .iter()
            .position(|line| *line == format!("          - runner: {runner}"))
            .unwrap_or_else(|| panic!("{runner} missing: {qualify:#?}"));
        assert_eq!(qualify[at + 1], format!("            archive: {archive}"));
        assert_eq!(qualify[at + 2], format!("            platform: {platform}"));
    }
    assert!(
        !qualify
            .iter()
            .any(|line| line.contains("CLIMON2_MACOS_TESTS")),
        "{qualify:#?}"
    );
    assert!(qualify.contains(&"    runs-on: ${{ matrix.runner }}"));
    assert!(
        qualify.iter().any(|line| line
            .trim_start()
            .starts_with("cargo xtask qualify run --platform \"$PLATFORM\"")),
        "{qualify:#?}"
    );
}

/// Qualification sits between build and publish and blocks publishing:
/// it needs the verified build (and any Measure reports), the verdict needs
/// every qualification job, and publishing needs the verdict, which fails
/// unless every case passed or has the owner's disposition. Measurement
/// alone never gates publishing.
#[test]
fn publishing_waits_for_the_qualification_verdict() {
    let release = workflow("release.yml");
    let qualify = job(&release, "qualify");
    assert!(
        qualify.contains(&"    needs: [verify, measure]"),
        "{qualify:#?}"
    );
    assert!(qualify.contains(&"    if: ${{ !cancelled() && needs.verify.result == 'success' }}"));
    let verdict = job(&release, "verdict");
    assert!(
        verdict.contains(&"    needs: [verify, qualify, qualify-windows]"),
        "{verdict:#?}"
    );
    assert!(
        verdict.iter().any(|line| line.trim_start()
            == "run: cargo xtask qualify verdict --evidence target/evidence --out target/verdict --tag \"$GITHUB_REF_NAME\""),
        "{verdict:#?}"
    );
    let publish = job(&release, "publish");
    assert!(
        publish.contains(&"    needs: [verify, candidate, verdict]"),
        "{publish:#?}"
    );
    assert!(
        !publish.iter().any(|line| line.contains("if:")),
        "{publish:#?}"
    );
}

/// Evidence records go to workflow artifacts and release assets (owner
/// decision on #122).
#[test]
fn evidence_records_are_artifacts_and_release_assets() {
    let release = workflow("release.yml");
    let qualify = job(&release, "qualify");
    assert!(qualify.contains(&"          name: qualification-${{ matrix.platform }}"));
    let verdict = job(&release, "verdict");
    assert!(verdict.contains(&"          name: qualification-verdict"));
    let publish = job(&release, "publish");
    assert!(
        publish.contains(&"          pattern: qualification-*"),
        "{publish:#?}"
    );
    assert!(
        publish.contains(
            &"            \"target/evidence/climon2-$version-qualification.tar.gz\" \"${args[@]}\""
        ),
        "{publish:#?}"
    );
}

/// Pull requests never qualify: the checks workflow has no qualification.
#[test]
fn pull_requests_never_qualify() {
    assert!(!workflow("check.yml").contains("qualify"));
    assert!(!workflow("measure.yml").contains("qualify"));
}

/// #319, #1663: the Windows Dist job builds the zip on `windows-2025`. It is
/// one of Windows's always jobs: only a run whose Windows tier is `off`, a
/// pull request into a feature branch that does not affect Windows (#544,
/// #1612 point 11), skips it.
#[test]
fn the_windows_dist_job_runs_on_windows_2025_whatever_the_switch_says() {
    let check = workflow("check.yml");
    let dist = job(&check, "windows-dist");
    assert!(dist.contains(&"    runs-on: windows-2025"), "{dist:#?}");
    assert!(dist.contains(&"    needs: platforms"), "{dist:#?}");
    assert!(
        dist.contains(&"    if: needs.platforms.outputs.windows != 'off'"),
        "{dist:#?}"
    );
    assert!(dist.contains(&"        run: cargo xtask dist"), "{dist:#?}");
    assert!(
        dist.contains(&"          name: release-dist-windows-x86_64-msvc"),
        "{dist:#?}"
    );
}

/// #488 and #544: one script decides whether a run's macOS and Windows jobs
/// run (xtask/tests/check_platforms.rs), and every job with a macOS or
/// Windows leg asks the platforms job for its answer. `off` skips the
/// platform, whatever the repository variables say.
#[test]
fn the_platforms_job_asks_the_platforms_script() {
    let check = workflow("check.yml");
    let platforms = job(&check, "platforms");
    for line in [
        "      macos: ${{ steps.decide.outputs.macos }}",
        "      windows: ${{ steps.decide.outputs.windows }}",
        "          fetch-depth: 0",
        "          EVENT: ${{ github.event_name }}",
        "          BASE_REF: ${{ github.base_ref }}",
        "          BASE: ${{ github.event.pull_request.base.sha }}",
        "        run: bash tools/check-platforms.sh | tee -a \"$GITHUB_OUTPUT\"",
    ] {
        assert!(platforms.contains(&line), "{line}: {platforms:#?}");
    }
    // Windows's always jobs skip only when Windows is `off` (#1663).
    for name in ["windows-dist", "windows-smoke"] {
        let lines = job(&check, name);
        assert!(
            lines.contains(&"    if: needs.platforms.outputs.windows != 'off'"),
            "{name}: {lines:#?}"
        );
    }
    assert!(
        condition(&job(&check, "quality"))
            .starts_with("needs.platforms.outputs.macos != 'off' && "),
    );
    // The test job's macOS leg runs only in the `full` tier (#1662). The
    // neutral job has no Windows leg since the Windows switch (#1663): main's
    // full Windows test job runs those contracts there.
    assert!(
        job(&check, "neutral").contains(&"        os: [ubuntu-24.04]"),
        "{:#?}",
        job(&check, "neutral")
    );
    {
        let (name, key, start) = (
            "macos",
            "runner",
            "fromJSON(needs.platforms.outputs.macos == 'full' && format('[\"{0}\", \"ubuntu-24.04\"]', ",
        );
        let lines = job(&check, name);
        let at = lines
            .iter()
            .position(|line| line.trim_start().starts_with(&format!("{key}:")))
            .unwrap_or_else(|| panic!("{name} has no {key}"));
        let matrix = lines[at..at + 2].join(" ");
        assert!(matrix.contains(start), "{name}: {matrix}");
        assert!(
            lines
                .iter()
                .any(|line| line.starts_with("    needs:") && line.contains("platforms")),
            "{name}: {lines:#?}"
        );
    }
}

/// #544, #1663: the Windows Quality job runs only where Windows runs its
/// platform tier or more, and never for a pull request into a feature branch,
/// whose stack the owner's machines gate (quality.yml). The Windows scope job
/// is retired.
#[test]
fn the_windows_quality_job_runs_only_when_windows_is_affected_and_never_for_a_feature() {
    let check = workflow("check.yml");
    assert!(!check.contains("windows-scope"));
    let quality = job(&check, "windows-quality");
    assert!(quality.contains(&"    needs: platforms"), "{quality:#?}");
    assert!(
        condition(&quality).starts_with(
            "(needs.platforms.outputs.windows == 'platform' || needs.platforms.outputs.windows == 'full') && !startsWith(github.base_ref, 'feature/')"
        ),
        "{quality:#?}"
    );
}

/// #321: the Windows Test job runs the smoke test against the zip the Dist
/// job built, so it waits for that job and names its zip to the tests. Since
/// the Windows switch it runs only in the `full` tier (#1663).
#[test]
fn the_windows_test_job_runs_the_smoke_test_on_the_dist_zip() {
    let check = workflow("check.yml");
    let test = job(&check, "windows-test");
    assert!(
        test.contains(&"    needs: [platforms, windows-dist]"),
        "{test:#?}"
    );
    assert!(
        test.contains(&"    if: needs.platforms.outputs.windows == 'full'"),
        "{test:#?}"
    );
    assert!(
        test.contains(&"          name: release-dist-windows-x86_64-msvc"),
        "{test:#?}"
    );
    assert!(
        test.iter()
            .any(|line| line.contains("CLIMON2_E2E_ARCHIVE=") && line.contains(".zip")),
        "{test:#?}"
    );
}

/// The Windows Test job keeps what tells a program that crashed from one
/// that was ended from outside (PR #716's run of 2026-12-02: a hub monitor
/// left with 0xC0000005 and no other trace). Before any test, Windows is
/// told to write a small dump of every program that crashes; when the job
/// fails, the climon2 programs' dumps and the Application log's crash
/// records are uploaded and kept three days.
#[test]
fn the_windows_test_job_uploads_crash_evidence_when_it_fails() {
    let check = workflow("check.yml");
    let test = job(&check, "windows-test");
    let step = |name: &str| -> Vec<&str> {
        let title = format!("- name: {name}");
        let at = test
            .iter()
            .position(|line| line.trim() == title)
            .unwrap_or_else(|| panic!("no step {name:?}: {test:#?}"));
        test[at + 1..]
            .iter()
            .take_while(|line| !line.trim_start().starts_with("- "))
            .map(|line| line.trim())
            .collect()
    };
    let position = |start: &str| {
        test.iter()
            .position(|line| line.trim().starts_with(start))
            .unwrap_or_else(|| panic!("no line {start:?}"))
    };

    let dumps = step("Keep a small dump of every program that crashes");
    assert!(
        dumps
            .iter()
            .any(|line| line.contains(r"Windows Error Reporting\LocalDumps")),
        "{dumps:#?}"
    );
    for value in ["DumpFolder", "DumpType -Value 1", "DumpCount -Value 10"] {
        assert!(dumps.iter().any(|line| line.contains(value)), "{value}");
    }
    assert!(
        position("- name: Keep a small dump") < position("- name: Test the neutral crates"),
        "dumps are asked for before the first test"
    );

    let collect = step("Collect the climon2 programs' crash evidence");
    assert!(collect.contains(&"if: failure()"), "{collect:#?}");
    for kept in ["c2.exe.*.dmp", "climon2*.dmp", "Id = 1000"] {
        assert!(collect.iter().any(|line| line.contains(kept)), "{kept}");
    }

    let upload = step("Upload the crash evidence");
    for line in [
        "if: failure()",
        "uses: actions/upload-artifact@v4",
        "name: crash-evidence-windows-2025",
        "path: ${{ runner.temp }}/crash-evidence",
        "if-no-files-found: ignore",
        "retention-days: 3",
    ] {
        assert!(upload.contains(&line), "{line}: {upload:#?}");
    }
}

/// #814: a Windows CLI test that keeps evidence beyond its panic message
/// (HOS-01's host bytes and the hub's logs, whose home is gone once the test
/// ends) writes it under `CLIMON2_TEST_EVIDENCE`, and a failed job uploads
/// that folder.
#[test]
fn the_windows_test_job_uploads_failed_tests_evidence() {
    let check = workflow("check.yml");
    let test = job(&check, "windows-test");
    let cli = test
        .iter()
        .position(|line| line.contains("cargo test --locked -p climon2-launcher -p climon2-cli"))
        .unwrap_or_else(|| panic!("no CLI tests: {test:#?}"));
    let started = test[..cli]
        .iter()
        .rposition(|line| line.trim_start().starts_with("- name: "))
        .unwrap();
    let evidence = "CLIMON2_TEST_EVIDENCE: ${{ runner.temp }}/test-evidence";
    assert!(
        test[started..cli]
            .iter()
            .any(|line| line.trim() == evidence),
        "{:#?}",
        &test[started..cli]
    );
    let upload = test
        .iter()
        .position(|line| line.trim() == "- name: Upload failed tests' evidence")
        .unwrap_or_else(|| panic!("no evidence upload: {test:#?}"));
    let step: Vec<_> = test[upload + 1..]
        .iter()
        .take_while(|line| !line.trim_start().starts_with("- "))
        .map(|line| line.trim())
        .collect();
    for line in [
        "if: failure()",
        "uses: actions/upload-artifact@v4",
        "name: test-evidence-windows-2025",
        "path: ${{ runner.temp }}/test-evidence",
        "if-no-files-found: ignore",
    ] {
        assert!(step.contains(&line), "{line}: {step:#?}");
    }
}

/// #327: the Windows Test job builds and tests the monitor before the CLI's
/// tests start it, and checks the native interface's declarations and
/// examples with MSVC.
#[test]
fn the_windows_test_job_tests_the_monitor_and_checks_the_native_interface_with_msvc() {
    let check = workflow("check.yml");
    let test = job(&check, "windows-test");
    let line = |text: &str| {
        test.iter()
            .position(|line| line.contains(text))
            .unwrap_or_else(|| panic!("no {text:?} in {test:#?}"))
    };
    assert!(
        line("cargo test --locked -p climon2-monitor-tui -p climon2-monitor")
            < line("-p climon2-launcher -p climon2-cli")
    );
    line("monitor-client/check.py NativeDeclarations.test_msvc_declarations_and_examples");
}

/// ONE-04 (#498): the Windows Test job runs the whole Link layer, which
/// replays every protocol transcript.
#[test]
fn the_windows_test_job_runs_the_link_code() {
    let check = workflow("check.yml");
    let test = job(&check, "windows-test");
    let run = "run: cargo test --locked -p climon2-link --no-fail-fast";
    assert!(test.iter().any(|line| line.trim() == run), "{test:#?}");
}

/// #1630: the Windows Test job runs the whole `climon2-platform` package,
/// with no list of test files, as Linux (`cargo xtask test` tests the
/// workspace) and macOS's Platform job (#1662) do, so no platform test file
/// is left out.
#[test]
fn the_windows_test_job_runs_the_whole_platform_package() {
    let check = workflow("check.yml");
    let test = job(&check, "windows-test");
    let platform: Vec<&str> = test
        .iter()
        .map(|line| line.trim())
        .filter(|line| line.starts_with("run: cargo test") && line.contains("climon2-platform"))
        .collect();
    assert_eq!(
        platform,
        ["run: cargo test --locked -p climon2-platform --no-fail-fast"]
    );
    let macos = job(&check, "macos-platform");
    assert!(
        macos.iter().any(|line| line.trim()
            == "run: cargo test --locked -p climon2-platform -p climon2-launcher -p climon2-install --no-fail-fast"),
        "{macos:#?}"
    );
}

/// #1103: one CI run shows every failing test. Each `cargo test` in the
/// checks runs all its test programs, and in the jobs with several test
/// steps every test step after the first runs even after an earlier one
/// failed. A failed step still fails the job; only a cancelled run stops.
#[test]
fn one_run_shows_every_failing_test() {
    let check = workflow("check.yml");
    for line in check.lines() {
        let line = line.trim();
        if line.contains("cargo test") && !line.starts_with('#') && !line.contains("--no-run") {
            assert!(line.contains("--no-fail-fast"), "{line}");
        }
    }
    for name in ["neutral", "windows-test", "windows-dist"] {
        let job = job(&check, name);
        let steps: Vec<Vec<&str>> = job.iter().skip_while(|line| line.trim() != "steps:").fold(
            Vec::new(),
            |mut steps, line| {
                if line.trim_start().starts_with("- ") {
                    steps.push(Vec::new());
                }
                if let Some(step) = steps.last_mut() {
                    step.push(line.trim());
                }
                steps
            },
        );
        let tests = |step: &Vec<&str>| step.iter().any(|line| line.contains("cargo test"));
        let first = steps.iter().position(tests).expect("a test step");
        let later: Vec<_> = steps[first + 1..]
            .iter()
            .filter(|step| tests(step))
            .collect();
        assert!(!later.is_empty(), "{name}: {steps:#?}");
        for step in later {
            assert!(
                step.iter()
                    .any(|line| line.starts_with("if: ${{ !cancelled()")),
                "{name}: {step:#?}"
            );
        }
    }
    let test = job(&check, "windows-test");
    let download = test
        .iter()
        .position(|line| line.trim() == "- uses: actions/download-artifact@v4")
        .expect("the smoke test's zip");
    assert_eq!(test[download + 1].trim(), "if: ${{ !cancelled() }}");
}

/// #329: the Windows Archive job tests the exact zip the Windows Dist job
/// built, when the change affects Windows (#1663). Its tests may change the
/// real user PATH, which only that throwaway runner allows.
#[test]
fn the_windows_archive_job_tests_the_windows_dist_jobs_zip() {
    let check = workflow("check.yml");
    let archive = job(&check, "windows-archive");
    for line in [
        "    runs-on: windows-2025",
        "    needs: [platforms, archive-scope, windows-dist]",
        "          name: release-dist-windows-x86_64-msvc",
        "          CLIMON2_E2E_REAL_USER_PATH: \"1\"",
        "          cargo test --locked -p climon2-install --test archive_windows --no-fail-fast",
    ] {
        assert!(archive.contains(&line), "{line}: {archive:#?}");
    }
    let dist = job(&check, "windows-dist");
    assert!(
        dist.contains(&"          path: target/dist/*"),
        "the zip, install.ps1 and SHA256SUMS: {dist:#?}"
    );
}

/// Owner decision, 2026-11-22: while Windows support is built, Windows CRAP
/// and mutation run on the development VM, not on every pull request. The
/// Quality job runs only when `CLIMON2_WINDOWS_QUALITY` is "on", and always
/// for release qualification (`mutate_all`) and tags.
#[test]
fn the_windows_quality_job_waits_for_its_switch_except_for_releases() {
    let check = workflow("check.yml");
    let quality = job(&check, "windows-quality");
    let condition = quality
        .iter()
        .skip_while(|line| !line.starts_with("    if: >-"))
        .take_while(|line| !line.starts_with("    runs-on:"))
        .map(|line| line.trim())
        .collect::<Vec<_>>()
        .join(" ");
    for clause in [
        "needs.platforms.outputs.windows == 'full'",
        "&& (vars.CLIMON2_WINDOWS_QUALITY == 'on' || inputs.mutate_all || startsWith(github.ref, 'refs/tags/'))",
    ] {
        assert!(condition.contains(clause), "{clause} not in {condition}");
    }
    let release = workflow("release.yml");
    assert!(
        release.contains(
            "    uses: ./.github/workflows/check.yml\n    with:\n      mutate_all: true\n"
        )
    );
}

/// The owner's own machines run each platform's CRAP and mutation gate
/// (docs/for-humans/quality-runners.md). The repository is public and a
/// fork's pull request runs its own copy of a workflow, so these
/// self-hosted jobs run only on push and manual dispatch, never on a pull
/// request, and each waits for its platform in `CLIMON2_OWN_RUNNERS`.
#[test]
fn own_hardware_gates_run_on_push_never_on_pull_requests() {
    let quality = workflow("quality.yml");
    assert_eq!(triggers(&quality), ["push", "workflow_dispatch"]);
    for (name, os, gate) in [
        ("linux", "Linux", "cargo xtask mutate ||"),
        ("windows", "Windows", "cargo xtask mutate --native-only ||"),
        ("macos", "macOS", "cargo xtask mutate --native-only ||"),
    ] {
        let lines = job(&quality, name);
        let runs_on = format!("    runs-on: [self-hosted, {os}, X64, climon2-quality]");
        assert!(lines.contains(&runs_on.as_str()), "{name}: {lines:#?}");
        let switch = format!("      && contains(vars.CLIMON2_OWN_RUNNERS, '{name}')");
        assert!(lines.contains(&switch.as_str()), "{name}: {lines:#?}");
        assert!(
            lines.iter().any(|line| line.trim_start().starts_with(gate)),
            "{name}: {lines:#?}"
        );
    }
    for name in ["linux", "windows", "macos"] {
        assert!(
            job(&quality, name).contains(&"        run: rm -rf target/mutation-workers"),
            "{name} must clear leftover mutation workers"
        );
    }
    // The Linux and Windows gates share the owner's PC, and two branches' gates can
    // overlap: eight mutation workers on Linux (2026-12-19, #1563) and eight on Windows
    // (2026-12-02).
    assert!(job(&quality, "linux").contains(&"      CLIMON2_MUTATION_WORKERS: \"8\""));
    assert!(job(&quality, "windows").contains(&"      CLIMON2_NATIVE_MUTATION_WORKERS: \"8\""));
    for name in ["linux", "windows"] {
        // Each worker's Cargo gets 4 build jobs and 4 test threads.
        assert!(job(&quality, name).contains(&"      CLIMON2_MUTATION_WORKER_JOBS: \"4\""));
        // And the rest of the gate, its own baseline included, 4 of each.
        assert!(job(&quality, name).contains(&"      CARGO_BUILD_JOBS: \"4\""));
        assert!(job(&quality, name).contains(&"      RUST_TEST_THREADS: \"4\""));
    }
    // The Mac's gate runs its tests 4 at a time too: CPU-bound timing tests
    // missed their deadlines at its default 16 (#425).
    assert!(job(&quality, "macos").contains(&"      RUST_TEST_THREADS: \"4\""));
    for workflow_name in ["check.yml", "release.yml", "measure.yml"] {
        assert!(
            !workflow(workflow_name).contains("self-hosted"),
            "{workflow_name} must stay on GitHub-hosted runners"
        );
    }
}

/// Each Linux gate, and each Linux slice of the full mutation pass, records how busy the PC
/// was while it mutated, so the next step in its load is chosen from data (#1563): a
/// sampler starts before the mutation, stops after it, and its summary goes to the log
/// and the job summary.
#[test]
fn the_linux_gates_record_the_machines_load_while_they_mutate() {
    for (text, mutation) in [
        (workflow("quality.yml"), "cargo xtask mutate ||"),
        (
            workflow("quality-slice.yml"),
            "cargo xtask mutate --mutate-slice",
        ),
    ] {
        let lines = job(&text, "linux");
        let at = |wanted: &str| {
            lines
                .iter()
                .position(|line| line.trim_start().starts_with(wanted))
                .unwrap_or_else(|| panic!("{wanted}: {lines:#?}"))
        };
        let start = at("python3 tools/machine-load.py sample \"$RUNNER_TEMP/machine-load\" &");
        let mutate = at(mutation);
        let stop = at("kill \"$sampler\"");
        let summary =
            at("load=$(python3 tools/machine-load.py summary \"$RUNNER_TEMP/machine-load\")");
        let printed = at("echo \"$load\"");
        let recorded = at("echo \"- Linux ");
        assert!(
            start < mutate && mutate < stop && stop < summary,
            "{lines:#?}"
        );
        assert!(summary < printed && summary < recorded, "{lines:#?}");
        assert!(lines[recorded].contains("$load\" >> \"$GITHUB_STEP_SUMMARY\""));
    }
}

/// Each of those runs also says how its mutation workers spent their time, whether it passed
/// or failed, and keeps the timings file: a gate that took twice as long as the same run by
/// hand had a log that could not show why (#1878).
#[test]
fn the_linux_gates_summarize_and_keep_their_mutation_timings() {
    for (text, mutation, file) in [
        (
            workflow("quality.yml"),
            "cargo xtask mutate ||",
            "${{ runner.temp }}/mutation-timings.tsv",
        ),
        (
            workflow("quality-slice.yml"),
            "cargo xtask mutate --mutate-slice",
            "${{ runner.temp }}/full-run/mutation-timings.tsv",
        ),
    ] {
        let lines = job(&text, "linux");
        let at = |wanted: &str| {
            lines
                .iter()
                .position(|line| line.trim_start().starts_with(wanted))
                .unwrap_or_else(|| panic!("{wanted}: {lines:#?}"))
        };
        let named = at(&format!("CLIMON2_MUTATION_TIMINGS: {file}"));
        // The runner keeps its folders, so an earlier run's stages would count too.
        let removed = at("rm -f \"$RUNNER_TEMP/machine-load\" \"$CLIMON2_MUTATION_TIMINGS\"");
        let mutate = at(mutation);
        assert!(lines[mutate].ends_with("|| status=$?"), "{}", lines[mutate]);
        // A failed summary changes no gate's result.
        let summary =
            at("python3 tools/mutation-timings.py summary \"$CLIMON2_MUTATION_TIMINGS\" || true");
        let exit = at("exit \"$status\"");
        assert!(
            named < removed && removed < mutate && mutate < summary && summary < exit,
            "{lines:#?}"
        );
        let kept = lines.iter().skip(exit).any(|line| {
            line.trim_start()
                .strip_prefix("path: ")
                .is_some_and(|path| file.starts_with(path))
        });
        assert!(kept, "{file} is not uploaded: {lines:#?}");
    }
}

/// The Windows gates keep them too: a gate whose mutants were all ended while they still
/// built had a log with no build's time in it (#2168).
#[test]
fn the_windows_gates_summarize_and_keep_their_mutation_timings() {
    for (text, file, kept) in [
        (
            workflow("quality.yml"),
            "${{ runner.temp }}/mutation-timings.tsv",
            "path: ${{ runner.temp }}/mutation-timings.tsv",
        ),
        (
            workflow("quality-slice.yml"),
            "${{ runner.temp }}/full-run/mutation-timings.tsv",
            "path: ${{ runner.temp }}/full-run",
        ),
    ] {
        let lines = job(&text, "windows");
        let at = |wanted: &str| {
            lines
                .iter()
                .position(|line| line.trim_start().starts_with(wanted))
                .unwrap_or_else(|| panic!("{wanted}: {lines:#?}"))
        };
        let order = [
            at(&format!("CLIMON2_MUTATION_TIMINGS: {file}")),
            // The runner keeps its folders, so an earlier run's stages would count too.
            at("rm -f \"$CLIMON2_MUTATION_TIMINGS\""),
            at("cargo xtask mutate --native-only"),
            // A failed summary changes no gate's result.
            at(
                "\"$CLIMON2_QUALITY_PYTHON\" tools/mutation-timings.py summary \
                 \"$CLIMON2_MUTATION_TIMINGS\" || true",
            ),
            at("exit \"$status\""),
            at(kept),
        ];
        assert!(order.is_sorted(), "{order:?}: {lines:#?}");
    }
}

/// The gates check out with `clean: false` to keep their build caches, so a runner's
/// work folder keeps the untracked and ignored files of the last branch it ran. A
/// `crates/<name>/` folder another branch left with no Cargo.toml then breaks the
/// workspace's `members = ["crates/*"]`, so each gate removes such folders after its
/// checkout and before any Cargo command.
#[test]
fn own_hardware_gates_remove_crate_folders_without_a_manifest() {
    let quality = workflow("quality.yml");
    let prune =
        "          for dir in crates/*/; do [ -f \"${dir}Cargo.toml\" ] || rm -rf \"$dir\"; done";
    for name in ["linux", "windows", "macos"] {
        let lines = job(&quality, name);
        assert!(
            lines.contains(&"          clean: false"),
            "{name} keeps its caches"
        );
        let checkout = lines
            .iter()
            .position(|line| line.contains("uses: actions/checkout@v4"))
            .expect("a checkout");
        let removal = lines
            .iter()
            .position(|line| *line == prune)
            .unwrap_or_else(|| panic!("{name} must remove crate folders without a Cargo.toml"));
        let first_cargo = lines
            .iter()
            .position(|line| line.contains("cargo xtask"))
            .expect("a cargo command");
        assert!(
            checkout < removal && removal < first_cargo,
            "{name}: {lines:#?}"
        );
    }
}

/// A hung gate must not hold its machine, whose one runner every push shares, for GitHub's
/// six hours (#401). Each job fails at a timeout with a clear margin over its platform's
/// longest passing gate: 171 min on Linux and 68 min on Windows by 2026-11-25. Linux has
/// more since #1257, whose 893 mutants did not finish in 240 min.
#[test]
fn own_hardware_gates_time_out() {
    let quality = workflow("quality.yml");
    for (name, minutes) in [("linux", 720), ("windows", 240), ("macos", 120)] {
        let line = format!("    timeout-minutes: {minutes}");
        assert!(job(&quality, name).contains(&line.as_str()), "{name}");
    }
}

/// #330: Windows is the fourth qualification platform. Its job qualifies the
/// exact zip on windows-2025 whatever the Windows switches say, records with
/// `--platform windows-x86_64`, takes the latest release candidate's
/// checklist records on a final tag, and uploads its evidence for the
/// verdict.
#[test]
fn windows_qualifies_its_exact_zip_on_windows_2025() {
    let release = workflow("release.yml");
    let windows = job(&release, "qualify-windows");
    for line in [
        "    needs: [verify, measure, candidate]",
        "    if: ${{ !cancelled() && needs.verify.result == 'success' && needs.candidate.result == 'success' }}",
        "    runs-on: windows-2025",
        "          name: release-dist-windows-x86_64-msvc",
        "          pattern: measure-windows-2025-*",
        "          CLIMON2_E2E_REAL_USER_PATH: \"1\"",
        "          CANDIDATE_TAG: ${{ needs.candidate.outputs.tag }}",
        "          CANDIDATE_SHA256: ${{ needs.candidate.outputs.sha256 }}",
        "          name: qualification-windows-x86_64",
    ] {
        assert!(windows.contains(&line), "{line}: {windows:#?}");
    }
    assert!(
        windows.iter().any(|line| line
            .trim_start()
            .starts_with("cargo xtask qualify run --platform windows-x86_64")),
        "{windows:#?}"
    );
    assert!(
        !windows
            .iter()
            .any(|line| line.contains("CLIMON2_WINDOWS_TESTS")
                || line.contains("CLIMON2_WINDOWS_QUALITY")),
        "{windows:#?}"
    );
}

/// #330: a final tag takes the latest release candidate, which must exist
/// and differ from it only in the version stamp and qualification/; the
/// candidate job names it and its zip's SHA-256, and publishing waits for it.
#[test]
fn a_final_tag_takes_its_latest_release_candidate() {
    let release = workflow("release.yml");
    let candidate = job(&release, "candidate");
    assert!(
        candidate.contains(&"          fetch-depth: 0"),
        "{candidate:#?}"
    );
    assert!(
        candidate.iter().any(|line| line
            .contains("cargo xtask qualify candidate --tag \"$GITHUB_REF_NAME\" --releases")),
        "{candidate:#?}"
    );
    assert!(
        candidate
            .iter()
            .any(|line| line.contains("-windows-x86_64-msvc\\.zip$")),
        "{candidate:#?}"
    );
    assert!(
        !candidate.iter().any(|line| line.starts_with("    needs:")),
        "a release candidate's run never waits for it: {candidate:#?}"
    );
}

/// #330: the release gate requires the Windows Test, Test hooks (#1827) and Archive jobs and
/// the native-only gate over every Windows platform file, after its
/// probes: Release calls the checks with `mutate_all`, which runs the
/// Windows Quality job whatever `CLIMON2_WINDOWS_QUALITY` says, and a tag or
/// a release call, being no pull request, runs Windows's `full` tier (#1663)
/// and so every Windows job; publishing needs the checks to pass.
#[test]
fn the_release_gate_needs_windows_test_archive_and_mutate_all() {
    let check = workflow("check.yml");
    for name in [
        "windows-test",
        "windows-test-hooks",
        "windows-archive",
        "windows-quality",
    ] {
        assert!(
            job(&check, name)
                .iter()
                .any(|line| line.contains("needs.platforms.outputs.windows == 'full'")),
            "{name}"
        );
    }
    let quality = job(&check, "windows-quality");
    assert!(
        quality
            .iter()
            .any(|line| line.trim() == "flags=(--native-only)"),
        "{quality:#?}"
    );
    assert!(
        quality.iter().any(|line| line
            .trim()
            .starts_with("if [[ \"$MUTATE_ALL\" == true ]]; then flags+=(--mutate-all); fi")),
        "{quality:#?}"
    );
    let release = workflow("release.yml");
    assert!(
        release.contains(
            "    uses: ./.github/workflows/check.yml\n    with:\n      mutate_all: true\n"
        )
    );
    let publish = job(&release, "publish");
    assert!(
        publish
            .iter()
            .any(|line| line.starts_with("    needs: [verify,"))
    );
}

/// #330: one release publishes every platform: the Windows zip and the
/// stamped install.ps1 beside the Unix archives and install.sh, one
/// SHA256SUMS over all of them, and attestations for every file. A missing
/// platform's artifact fails publishing as a whole.
#[test]
fn publication_includes_the_windows_zip_and_install_ps1() {
    let release = workflow("release.yml");
    let publish = job(&release, "publish");
    for line in [
        "          windows=target/downloaded/release-dist-windows-x86_64-msvc",
        "            \"$windows/climon2-$version-windows-x86_64-msvc.zip\" \\",
        "            \"$macos/install.sh\" \"$windows/install.ps1\"; do",
        "            test -f \"$file\"",
        "          cat \"$macos/SHA256SUMS\" \"$linux/SHA256SUMS\" \"$windows/SHA256SUMS\" | sort -u > target/dist/SHA256SUMS",
        "          subject-path: target/dist/*",
        "            \"target/dist/climon2-$version-windows-x86_64-msvc.zip\" \\",
        "            target/dist/install.sh target/dist/install.ps1 target/dist/SHA256SUMS \\",
    ] {
        assert!(publish.contains(&line), "{line}: {publish:#?}");
    }
}

/// #158: where the daemon tests run on macOS, a failed readiness wait's
/// evidence (the test's wait timestamps and daemon.log) is kept and uploaded
/// when the job fails.
#[test]
fn macos_test_jobs_upload_failed_tests_evidence() {
    for file in ["check.yml", "quality.yml"] {
        let text = workflow(file);
        let lines = job(&text, "macos");
        let evidence = "          CLIMON2_TEST_EVIDENCE: ${{ runner.temp }}/test-evidence";
        assert!(lines.contains(&evidence), "{file}: {lines:#?}");
        let upload = lines
            .iter()
            .position(|line| line.trim() == "- name: Upload failed tests' evidence")
            .unwrap_or_else(|| panic!("{file}: no evidence upload"));
        let step: Vec<_> = lines[upload + 1..]
            .iter()
            .take_while(|line| !line.trim_start().starts_with("- "))
            .map(|line| line.trim())
            .collect();
        assert!(step.contains(&"if: failure()"), "{file}: {step:#?}");
        assert!(
            step.contains(&"uses: actions/upload-artifact@v4"),
            "{file}: {step:#?}"
        );
        assert!(
            step.contains(&"path: ${{ runner.temp }}/test-evidence"),
            "{file}: {step:#?}"
        );
    }
}

/// The lines of the job `name`'s folded `if: >-` condition, trimmed and joined.
fn condition(lines: &[&str]) -> String {
    lines
        .iter()
        .skip_while(|line| !line.starts_with("    if: >-"))
        .skip(1)
        .take_while(|line| line.starts_with("      "))
        .map(|line| line.trim())
        .collect::<Vec<_>>()
        .join(" ")
}

/// #442: a push to main looks for a passed run of its tree first, on a
/// GitHub-hosted runner, so the look-up never queues behind an own-hardware
/// gate. Only a push to main looks: any other push or a manual dispatch skips
/// the look-up, which leaves its output empty. #447: it knows which platforms
/// CLIMON2_OWN_RUNNERS lists and the pushed commit, and a failed look-up never
/// turns main's run red.
#[test]
fn only_a_push_to_main_looks_for_a_passed_run_of_its_tree_on_a_hosted_runner() {
    let quality = workflow("quality.yml");
    let prior = job(&quality, "prior");
    for line in [
        "    needs: base",
        "    if: github.event_name == 'push' && github.ref == 'refs/heads/main' && needs.base.outputs.gates != ''",
        "    runs-on: ubuntu-24.04",
        "    continue-on-error: true",
        "      actions: read",
        "      run: ${{ steps.find.outputs.run }}",
        "          GH_TOKEN: ${{ github.token }}",
        "          OWN_RUNNERS: ${{ vars.CLIMON2_OWN_RUNNERS }}",
        "          GATES: ${{ needs.base.outputs.gates }}",
        "        run: python3 tools/quality-prior-run.py --repo \"$GITHUB_REPOSITORY\" --tree \"$(git rev-parse \"$GITHUB_SHA^{tree}\")\" --commit \"$GITHUB_SHA\" --own-runners \"$OWN_RUNNERS\" --gates \"$GATES\"",
    ] {
        assert!(prior.contains(&line), "{line}: {prior:#?}");
    }
    assert!(
        !prior.iter().any(|line| line.contains("self-hosted")),
        "{prior:#?}"
    );
}

/// #442: each gate waits for the look-up and skips only when it found a run,
/// which it does only on a push to main. It runs whatever the look-up's own
/// result, so a failed look-up still runs the gates, as does a branch push,
/// whose look-up is skipped.
#[test]
fn gates_skip_only_when_main_found_a_passed_run_of_its_tree() {
    let quality = workflow("quality.yml");
    // Every gate starts at once (#1789): none waits for another, but a Windows
    // ticket of the web monitor has its Windows gate in a job that does (#1432).
    let waits = |answer| format!(" && needs.base.outputs.windows_after_linux {answer} 'true'");
    for (job_name, name, needs, last) in [
        ("linux", "linux", "[base, prior]", String::new()),
        ("windows", "windows", "[base, prior]", waits("!=")),
        (
            "windows-after-linux",
            "windows",
            "[base, prior, linux]",
            waits("=="),
        ),
        ("macos", "macos", "[base, prior]", String::new()),
    ] {
        let lines = job(&quality, job_name);
        let needs = format!("    needs: {needs}");
        assert!(lines.contains(&needs.as_str()), "{job_name}: {lines:#?}");
        assert_eq!(
            condition(&lines),
            format!(
                "!cancelled() && needs.base.result == 'success' \
                 && contains(needs.base.outputs.gates, '{name}') \
                 && contains(vars.CLIMON2_OWN_RUNNERS, '{name}') \
                 && needs.prior.outputs.run == ''{last}"
            ),
            "{job_name}"
        );
    }
}

/// #488: one script decides which gates a run has and what they mutate
/// against (xtask/tests/quality_scope.rs), and the base job hands its
/// answers to the gates.
#[test]
fn the_base_job_asks_the_scope_script() {
    let quality = workflow("quality.yml");
    let base = job(&quality, "base");
    for line in [
        "      sha: ${{ steps.base.outputs.sha }}",
        "      gates: ${{ steps.base.outputs.gates }}",
        "          EVENT: ${{ github.event_name }}",
        "          REF: ${{ github.ref }}",
        "          BEFORE: ${{ github.event.before }}",
        "          PR: ${{ steps.pr.outputs.pr }}",
        "          CHANGED: ${{ inputs.changed_paths }}",
        "        run: bash tools/quality-scope.sh >> \"$GITHUB_OUTPUT\"",
    ] {
        assert!(base.contains(&line), "{line}: {base:#?}");
    }
}

/// #442: the look-up requires every gate job by the name quality.yml gives it,
/// and #447 by the platform key that job's condition looks for.
#[test]
fn the_look_up_requires_every_gate_by_its_job_name() {
    let quality = workflow("quality.yml");
    let script =
        fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../tools/quality_paths.py"))
            .unwrap()
            .replace("\r\n", "\n");
    for name in ["linux", "windows", "macos"] {
        let title = job(&quality, name)[0]
            .strip_prefix("    name: ")
            .unwrap_or_else(|| panic!("{name} has no name first"));
        assert!(
            script.contains(&format!("    (\"{name}\", \"{title}\"),\n")),
            "{title} missing from GATES"
        );
    }
}

/// #1733: a push to a branch other than main gates only while an open pull
/// request that is not a draft has that branch as its head. The base job
/// looks that up with read access to pull requests, and a failed look-up
/// leaves its answer empty, which the scope script takes for "run the
/// gates". A manual run can ask to select gates by changed paths.
#[test]
fn the_base_job_looks_up_the_branchs_pull_request() {
    let quality = workflow("quality.yml");
    let base = job(&quality, "base");
    for line in [
        "      pull-requests: read",
        "      - id: pr",
        "        if: github.event_name == 'push' && github.ref != 'refs/heads/main'",
        "        continue-on-error: true",
        "            --jq 'if length == 0 then \"none\" elif any(.[]; .draft | not) then \"ready\" else \"draft\" end')",
        "          echo \"pr=$state\" >> \"$GITHUB_OUTPUT\"",
    ] {
        assert!(base.contains(&line), "{line}: {base:#?}");
    }
    assert!(
        quality.contains("  workflow_dispatch:\n    inputs:\n      changed_paths:\n"),
        "a manual run takes changed_paths"
    );
}

/// #1733: a draft pull request runs no Checks job. The platforms job skips
/// for a draft, and every other job needs it, directly or through a job that
/// does, with no condition that would run it after a skipped need.
#[test]
fn a_draft_pull_request_runs_no_checks_job() {
    let check = workflow("check.yml");
    let platforms = job(&check, "platforms");
    assert!(
        platforms.contains(
            &"    if: github.event_name != 'pull_request' || !github.event.pull_request.draft"
        ),
        "{platforms:#?}"
    );
    let jobs = check.split("\njobs:\n").nth(1).expect("a jobs: block");
    let names: Vec<&str> = jobs
        .lines()
        .filter_map(|line| line.strip_prefix("  ")?.strip_suffix(':'))
        .filter(|name| !name.starts_with(' ') && !name.starts_with('#'))
        .collect();
    assert!(names.len() > 5, "{names:?}");
    let mut gated = vec!["platforms"];
    while gated.len() < names.len() {
        let before = gated.len();
        for &name in &names {
            let lines = job(&check, name);
            let needs = lines
                .iter()
                .find_map(|line| line.strip_prefix("    needs:"))
                .unwrap_or("")
                .trim()
                .trim_matches(['[', ']'])
                .split(',')
                .map(str::trim)
                .collect::<Vec<_>>();
            if !gated.contains(&name) && gated.iter().any(|g| needs.contains(g)) {
                gated.push(name);
            }
        }
        assert!(
            gated.len() > before,
            "not behind platforms: {names:?} vs {gated:?}"
        );
    }
    for name in names {
        let lines = job(&check, name).join("\n");
        let head = lines.split("    steps:").next().unwrap();
        for status in ["always()", "!cancelled()", "failure()"] {
            assert!(!head.contains(status), "{name} runs after a skipped need");
        }
    }
}
