//! #1432, #1433: what check.yml proves of the web monitor on Windows. The page built
//! there is the page the Page tests test on Linux, byte for byte, and a small
//! set of those tests runs there, in Chromium, against the packaged programs.
use super::{job, workflow};

/// Where `line`, without its indentation, is in the job.
fn at(lines: &[&str], line: &str) -> usize {
    lines
        .iter()
        .position(|held| held.trim_start() == line)
        .unwrap_or_else(|| panic!("no line {line:?}: {lines:#?}"))
}

/// Fails unless the job has each of `wanted`, in that order.
fn in_order(lines: &[&str], wanted: &[&str]) {
    let places: Vec<_> = wanted.iter().map(|line| at(lines, line)).collect();
    assert!(places.is_sorted(), "{places:?}: {lines:#?}");
}

/// Both jobs run whenever the Windows zip is built, so on every pull request
/// into main too, and once it is built.
fn runs_with_the_windows_dist(lines: &[&str], name: &str, runner: &str) {
    for line in [
        format!("    name: {name}"),
        "    needs: [platforms, windows-dist]".to_owned(),
        "    if: needs.platforms.outputs.windows != 'off'".to_owned(),
        format!("    runs-on: {runner}"),
    ] {
        assert!(lines.contains(&line.as_str()), "{line}: {lines:#?}");
    }
}

/// The Windows dist job builds the page and hands it on; the job on Linux
/// builds its own and fails unless the two are the same.
#[test]
fn the_page_built_on_windows_is_compared_with_the_one_built_on_linux() {
    let check = workflow("check.yml");
    in_order(
        &job(&check, "windows-dist"),
        &[
            "run: cargo xtask page-build target/page-windows",
            "name: page-windows",
            "path: target/page-windows",
        ],
    );
    let equality = job(&check, "page-equality");
    runs_with_the_windows_dist(&equality, "Page equality", "ubuntu-24.04");
    in_order(
        &equality,
        &[
            "- uses: actions/download-artifact@v4",
            "name: page-windows",
            "path: target/page-windows",
            "run: cargo xtask page-build target/page-linux --same-as target/page-windows",
        ],
    );
}

/// The Windows page job tests the exact zip the Windows dist job built, whose
/// hash it checks first, and keeps what a failed test leaves.
#[test]
fn the_windows_page_job_tests_the_exact_windows_zip_in_chromium() {
    let check = workflow("check.yml");
    let page = job(&check, "windows-page");
    runs_with_the_windows_dist(&page, "Windows page / windows-2025", "windows-2025");
    in_order(
        &page,
        &[
            "- uses: Swatinem/rust-cache@v2",
            "name: release-dist-windows-x86_64-msvc",
            "path: target/dist",
            "sha256sum -c SHA256SUMS",
            "test \"${#archives[@]}\" = 1",
            "echo \"PAGE_ARCHIVE=target/dist/${archives[0]}\" >> \"$GITHUB_ENV\"",
            "run: cargo xtask page-smoke --archive \"$PAGE_ARCHIVE\"",
            "if: failure()",
            "name: test-evidence-page-windows-2025",
        ],
    );
    at(
        &page,
        "CLIMON2_TEST_EVIDENCE: ${{ runner.temp }}/test-evidence",
    );
}

/// #1433: the Windows Test job builds the web monitor's program, and then runs the
/// Web layer against the exact zip, with no scenario left to a build of the
/// workspace but those of notifications.
#[test]
fn the_windows_test_job_runs_the_web_layer_against_the_zip() {
    let check = workflow("check.yml");
    let test = job(&check, "windows-test");
    in_order(
        &test,
        &[
            "run: cargo test --locked -p climon2-web --no-run",
            "name: release-dist-windows-x86_64-msvc",
            "- name: Test the packaged web monitor",
            "cargo test --locked -p climon2-e2e --test web --test web_requests --test web_page --test web_windows --no-fail-fast",
        ],
    );
    let web = at(&test, "- name: Test the packaged web monitor");
    let step = &test[web..];
    let names = at(
        step,
        r#"CLIMON2_E2E_ARCHIVE="$(cygpath -aw "$(ls target/dist-artifact/*.zip)")""#,
    );
    assert!(
        names
            < at(
                step,
                "cargo test --locked -p climon2-e2e --test web --test web_requests --test web_page --test web_windows --no-fail-fast"
            )
    );
}

/// #1439: the Windows Test job runs the scenarios of notifications on the test
/// build, which alone is told of a push service stand-in: against a zip each
/// passes without running, so nothing names one to that step.
#[test]
fn the_windows_test_job_runs_the_notification_scenarios_on_the_test_build() {
    let check = workflow("check.yml");
    let test = job(&check, "windows-test");
    let step = &test[at(&test, "- name: Test the web monitor's notifications")..];
    let run = at(
        step,
        "run: cargo test --locked -p climon2-e2e --test web_notifications --test web_sending --test web_looking --test web_following --test web_windows_notifications --no-fail-fast",
    );
    let named = |line: &&str| line.contains("CLIMON2_E2E_ARCHIVE");
    assert!(!step[..run].iter().any(named), "{step:#?}");
    assert!(
        !test
            .iter()
            .any(|line| line.trim_start().starts_with("CLIMON2_E2E_ARCHIVE:"))
    );
    let web = at(&test, "run: cargo test --locked -p climon2-web --no-run");
    assert!(web < test.len() - step.len(), "its program is built first");
}

/// The Platforms job tells its script the pull request's own branch, by which
/// one from `web-monitor/win-*` runs every Windows job
/// (`xtask/tests/check_platforms.rs`).
#[test]
fn the_platforms_job_names_the_pull_requests_own_branch() {
    let check = workflow("check.yml");
    let platforms = job(&check, "platforms");
    in_order(
        &platforms,
        &[
            "- id: decide",
            "HEAD_REF: ${{ github.head_ref }}",
            "run: bash tools/check-platforms.sh | tee -a \"$GITHUB_OUTPUT\"",
        ],
    );
}
