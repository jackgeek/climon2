//! #1432: what check.yml proves of the web monitor on Windows. The page built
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
/// builds its own and fails unless the two are the same. Neither is in
/// `target`, which a cache of an earlier run brings back with pieces of an
/// earlier page.
#[test]
fn the_page_built_on_windows_is_compared_with_the_one_built_on_linux() {
    let check = workflow("check.yml");
    in_order(
        &job(&check, "windows-dist"),
        &[
            "run: cargo xtask page-build \"$RUNNER_TEMP/page-windows\"",
            "name: page-windows",
            "path: ${{ runner.temp }}/page-windows",
        ],
    );
    let equality = job(&check, "page-equality");
    runs_with_the_windows_dist(&equality, "Page equality", "ubuntu-24.04");
    in_order(
        &equality,
        &[
            "- uses: actions/download-artifact@v4",
            "name: page-windows",
            "path: ${{ runner.temp }}/page-windows",
            "run: cargo xtask page-build \"$RUNNER_TEMP/page-linux\" --same-as \"$RUNNER_TEMP/page-windows\"",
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
