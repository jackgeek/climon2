//! #1432, #1433, #1435, #1436, #1437, #1438, #1440, #1441: what check.yml proves of the web monitor on Windows. The page built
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

/// #1441: the Windows set holds a test of each scenario that the acceptance
/// documents name for it.
#[test]
fn the_windows_set_has_a_test_of_each_of_its_scenarios() {
    let tests = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../crates/climon2-e2e/browser/tests"
    );
    let marked: String = std::fs::read_dir(tests)
        .unwrap()
        .map(|file| std::fs::read_to_string(file.unwrap().path()).unwrap())
        .flat_map(|text| text.lines().map(str::to_owned).collect::<Vec<_>>())
        .filter(|line| line.trim_start().starts_with("test(") && line.contains("@windows"))
        .collect();
    for scenario in ["WSIGN-04", "WTERM-01", "WTERM-05", "WLOSS-10", "WREV-01"] {
        assert!(marked.contains(scenario), "{scenario}: {marked}");
    }
}

/// The step `name` of a job, up to the next one or the comment above it.
fn step<'a>(job: &'a [&'a str], name: &str) -> &'a [&'a str] {
    let from = at(job, &format!("- name: {name}"));
    let rest = &job[from + 1..];
    let ends = |line: &&str| line.starts_with("      - ") || line.starts_with("      #");
    let to = rest.iter().position(ends).unwrap_or(rest.len());
    &rest[..to]
}

/// The names the Windows Test job's Web layer is asked for, as `cargo test`
/// takes them.
fn web_layer(files: &[&str]) -> String {
    let files: Vec<_> = files.iter().map(|file| format!(" --test {file}")).collect();
    let files = files.concat();
    format!("cargo test --locked -p climon2-e2e{files} --no-fail-fast")
}

/// Names the exact zip that the Windows dist job built, for every command
/// after it in its step.
const ZIP: &str = r#"CLIMON2_E2E_ARCHIVE="$(cygpath -aw "$(ls target/dist-artifact/*.zip)")""#;

/// #1433, #1435, #1436, #1437, #1438: the Windows Test job builds the web
/// monitor's program, and then runs the Web layer against the exact zip: what
/// `c2 web` serves, pairing, signing in and its commands, sessions in web
/// views, the upgrade restart and its public addresses.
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
            "- name: Test pairing and the web commands of the package",
            "- name: Test sessions in the package's web views",
            "- name: Test the upgrade restart of the package's web monitor",
            "- name: Test the public addresses of the package",
        ],
    );
    let served = web_layer(&["web", "web_requests", "web_page", "web_windows"]);
    let commands = web_layer(&[
        "web_signin",
        "web_pairing",
        "web_pair_from_view",
        "web_pairing_code",
        "web_passkey_pairing",
        "web_passkeys",
        "web_status",
        "web_pair_address",
        "web_list",
        "web_revoke",
        "web_revoke_all",
    ]);
    let sessions = web_layer(&[
        "web_views",
        "web_show",
        "web_slow",
        "web_share",
        "web_grace",
        "web_behind",
        "web_history",
        "web_delete",
        "web_stop",
        "web_resume",
    ]);
    let addresses = web_layer(&["web_addresses", "web_start", "web_close_codes"]);
    let restart = web_layer(&["web_restart"]);
    for (name, line) in [
        ("Test the packaged web monitor", served),
        ("Test pairing and the web commands of the package", commands),
        ("Test sessions in the package's web views", sessions),
        (
            "Test the upgrade restart of the package's web monitor",
            restart,
        ),
        ("Test the public addresses of the package", addresses),
    ] {
        let step = step(&test, name);
        in_order(step, &[ZIP, "export CLIMON2_E2E_ARCHIVE", &line]);
    }
}

/// #1438: the web monitor restarts into the second-release fixture, which a
/// dependent's tests do not build, on the zip's programs and on a test build.
#[test]
fn the_windows_test_job_runs_the_upgrade_restart_with_the_second_release() {
    let check = workflow("check.yml");
    let test = job(&check, "windows-test");
    let build = "cargo build --locked -p climon2-second-release";
    let restart = web_layer(&["web_restart"]);
    let hooked = "Test the web monitor's upgrade restart on a test build";
    for name in [
        "Test the upgrade restart of the package's web monitor",
        hooked,
    ] {
        in_order(step(&test, name), &[build, &restart]);
    }
    let archive = |line: &&str| line.contains("CLIMON2_E2E_ARCHIVE");
    assert!(!step(&test, hooked).iter().any(archive));
}

/// #1435, #1436, #1437: a scenario that needs a test hook passes against the zip without
/// running, so every file of the Windows Web layer that holds one runs on the
/// test build too, after the steps that build its programs.
#[test]
fn the_windows_test_job_runs_the_scenarios_with_a_hook_on_a_test_build() {
    let check = workflow("check.yml");
    let test = job(&check, "windows-test");
    let pairing = web_layer(&[
        "web_signin",
        "web_pairing",
        "web_pair_from_view",
        "web_pairing_code",
        "web_passkey_pairing",
        "web_revoke",
        "web_revoke_all",
    ]);
    let sessions = web_layer(&[
        "web_views",
        "web_slow",
        "web_grace",
        "web_history",
        "web_stop",
        "web_resume",
    ]);
    let transport = web_layer(&["web_start", "web_close_codes"]);
    for (name, hooked) in [
        ("Test pairing and revoking on a test build", pairing),
        ("Test sessions in web views on a test build", sessions),
        ("Test a transport's addresses on a test build", transport),
    ] {
        in_order(
            &test,
            &[
                "cargo test --locked -p climon2-launcher -p climon2-cli --no-fail-fast",
                &format!("- name: {name}"),
            ],
        );
        let step = step(&test, name);
        at(step, &format!("run: {hooked}"));
        let archive = |line: &&str| line.contains("CLIMON2_E2E_ARCHIVE");
        assert!(!step.iter().any(archive), "{step:#?}");
    }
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

/// #1440: the Windows Test job runs the rest of the Web layer against the zip,
/// and its scenarios with a hook on the test build. That every scenario is
/// in some step is held by xtask's `qualify::web::on_windows`.
#[test]
fn the_windows_test_job_runs_the_rest_of_the_web_layer() {
    let check = workflow("check.yml");
    let test = job(&check, "windows-test");
    let packaged = web_layer(&[
        "web_actions",
        "web_annotations",
        "web_checks",
        "web_clipboard",
        "web_impostor",
        "web_jump",
        "web_keys",
        "web_large",
        "web_links",
        "web_links_dialog",
        "web_memory",
        "web_messages",
        "web_pasting",
        "web_preferences",
        "web_records",
        "web_reopen",
        "web_settings",
        "web_snapshot",
        "web_viewing",
    ]);
    in_order(
        step(&test, "Test the rest of the package's web layer"),
        &[ZIP, "export CLIMON2_E2E_ARCHIVE", &packaged],
    );
    let hooked = web_layer(&[
        "web",
        "web_announced",
        "web_expiry",
        "web_loss",
        "web_policy",
        "web_sixteen",
        "web_toasts",
        "web_visitors",
    ]);
    let hooked = format!("run: {hooked}");
    let records = web_layer(&["web_records"]);
    for (name, wanted) in [
        (
            "Test the rest of the web layer on a test build",
            vec![hooked.as_str()],
        ),
        (
            "Test the web monitor's records in a time zone ahead of UTC",
            vec![
                "tzutil //s \"Nepal Standard Time\"",
                "trap 'tzutil //s \"$before\"' EXIT",
                &records,
            ],
        ),
    ] {
        let step = step(&test, name);
        in_order(step, &wanted);
        let archive = |line: &&str| line.contains("CLIMON2_E2E_ARCHIVE");
        assert!(!step.iter().any(archive), "{step:#?}");
        // A build of the fixture alone has Cargo link the tests again (#2586).
        let builds = |line: &&str| line.contains("cargo build");
        assert!(!step.iter().any(builds), "{step:#?}");
    }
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
