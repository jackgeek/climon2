//! #1622 (spec #1619, decision #1612 points 3, 4 and 14): `tools/affected.py`
//! holds the one rule for when a change affects macOS or Windows, and the rule
//! for when the developer's own macOS and Windows machines mutate a push. The
//! Platforms job, the Quality scope and `merge-ready` read it.
#![cfg(unix)]

use std::{
    fs,
    io::Write,
    path::Path,
    process::{Command, Output, Stdio},
};

fn script() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../tools/affected.py")
}

fn run(args: &[&str], dir: &Path, stdin: &str) -> Output {
    let mut child = Command::new("python3")
        .arg(script())
        .args(args)
        .current_dir(dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(stdin.as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

/// The systems the script says a change affects, as `"macos,windows"`.
fn answer(output: &Output) -> String {
    named(output, "")
}

/// The systems whose full tests the script says a change needs (#2009).
fn full(output: &Output) -> String {
    named(output, "_full")
}

/// The systems whose `<system><suffix>` line is `true`.
fn named(output: &Output, suffix: &str) -> String {
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "{stdout}{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value = |system: &str| {
        let line = stdout
            .lines()
            .find_map(|line| line.strip_prefix(&format!("{system}{suffix}=")))
            .unwrap_or_else(|| panic!("no {system} in {stdout}"));
        match line {
            "true" => true,
            "false" => false,
            other => panic!("{system}={other}"),
        }
    };
    ["macos", "windows"]
        .into_iter()
        .filter(|system| value(system))
        .collect::<Vec<_>>()
        .join(",")
}

/// The systems a change to `path` alone affects.
fn affects(path: &str) -> String {
    answer(&run(&["--paths"], Path::new("."), &format!("{path}\n")))
}

/// The developer's own machines a push changing `path` alone mutates on.
fn mutates(path: &str) -> String {
    answer(&run(
        &["--machines", "--paths"],
        Path::new("."),
        &format!("{path}\n"),
    ))
}

fn assert_affects(cases: &[(&str, &str)]) {
    for (path, systems) in cases {
        assert_eq!(affects(path), *systems, "{path}");
    }
}

#[test]
fn a_platform_file_affects_only_its_own_systems() {
    assert_affects(&[
        (
            "crates/climon2-platform/src/host_name.windows.rs",
            "windows",
        ),
        ("crates/climon2-platform/src/host_name.macos.rs", "macos"),
        ("crates/climon2-platform/src/host_name.unix.rs", "macos"),
        ("crates/climon2-platform/src/host_name.linux.rs", ""),
        // A code part and a long file's unit tests carry the suffix too.
        (
            "crates/climon2-platform/src/pty.spawn.windows.rs",
            "windows",
        ),
        ("crates/climon2-platform/src/pty.unix.tests.rs", "macos"),
        ("crates/climon2-client/src/library.linux.rs", ""),
    ]);
}

#[test]
fn a_file_still_in_the_registry_is_a_platform_file_of_its_system() {
    assert_affects(&[
        ("crates/climon2-install/src/windows.rs", "windows"),
        // The launcher's and the installer's listed files are platform files.
        ("crates/climon2-launcher/src/handoff/windows.rs", "windows"),
        ("crates/climon2-install/src/platform/macos.rs", "macos"),
        ("crates/climon2-install/src/platform/linux.rs", ""),
    ]);
}

#[test]
fn the_rest_of_the_platform_crate_and_what_it_depends_on_affect_both() {
    assert_affects(&[
        ("crates/climon2-platform/src/host_name.rs", "macos,windows"),
        ("crates/climon2-platform/Cargo.toml", "macos,windows"),
        (
            "crates/climon2-platform/tests/seam_runtime.rs",
            "macos,windows",
        ),
        ("crates/climon2-core/src/config.rs", "macos,windows"),
        // A package the platform crate only tests with is not a dependency.
        ("crates/climon2-fixtures/src/lib.rs", ""),
        ("crates/climon2-daemon/src/session.rs", ""),
        ("crates/climon2-platform-extra/src/lib.rs", ""),
    ]);
}

#[test]
fn the_launcher_and_the_installer_affect_both() {
    assert_affects(&[
        ("crates/climon2-launcher/src/main.rs", "macos,windows"),
        ("crates/climon2-launcher/Cargo.toml", "macos,windows"),
        ("crates/climon2-install/src/lib.rs", "macos,windows"),
        ("crates/climon2-install/tests/windows.rs", "macos,windows"),
    ]);
}

#[test]
fn a_systems_smoke_test_scenarios_and_their_support_affect_that_system() {
    assert_affects(&[
        ("crates/climon2-cli/tests/smoke_windows.rs", "windows"),
        ("crates/climon2-cli/tests/scenarios_windows.rs", "windows"),
        (
            "crates/climon2-cli/tests/scenarios_windows_relays.rs",
            "windows",
        ),
        ("crates/climon2-cli/tests/support/mod.rs", "windows"),
        ("crates/climon2-test-term/src/windows.rs", "windows"),
        ("crates/climon2-test-term/src/windows/host.rs", "windows"),
        ("crates/climon2-test-term/tests/windows_host.rs", "windows"),
        ("crates/climon2-e2e/tests/smoke_macos.rs", "macos"),
        ("crates/climon2-e2e/tests/scenarios_macos.rs", "macos"),
        ("crates/climon2-e2e/tests/support/mod.rs", "macos"),
        // The link peers whose stand-in the relay scenarios pair with.
        ("crates/climon2-link-peers/src/stand_in.rs", "windows"),
        // Neither the Platform nor the Scenarios job runs the CLI's other
        // Windows suites (#1663): they need the full tests instead (#2009).
        ("crates/climon2-cli/tests/pair_windows.rs", ""),
        ("crates/climon2-cli/tests/shared_home_windows/main.rs", ""),
        ("crates/climon2-relay/tests/relay.rs", ""),
        ("crates/climon2-cli/tests/list.rs", ""),
        ("crates/climon2-e2e/tests/packaged.rs", ""),
        ("crates/climon2-test-term/src/terminal.rs", ""),
    ]);
}

/// The systems whose full tests a change to `path` alone needs.
fn needs(path: &str) -> String {
    full(&run(&["--paths"], Path::new("."), &format!("{path}\n")))
}

/// #2009: a test file one system alone compiles, which neither its Platform
/// nor its Smoke and Scenarios jobs run, needs that system's full tests.
/// `xtask/tests/one_system_tests.rs` holds every file of the workspace to it.
#[test]
fn a_test_file_only_one_system_compiles_needs_its_full_tests() {
    for (path, systems) in [
        ("crates/climon2-cli/tests/exec_windows.rs", "windows"),
        ("crates/climon2-cli/tests/loss_windows.rs", "windows"),
        ("crates/climon2-daemon/tests/windows.rs", "windows"),
        ("crates/climon2-test-term/tests/windows_host.rs", "windows"),
        // A module in a folder the name of which says it.
        (
            "crates/climon2-cli/tests/shared_home_windows/faults.rs",
            "windows",
        ),
        // The helpers of the CLI's Windows suites, which no name says.
        ("crates/climon2-cli/tests/support/still.rs", "windows"),
        // A unit test file of a package the Platform job does not test.
        (
            "crates/climon2-monitor/src/listing/running.windows.tests.rs",
            "windows",
        ),
        ("crates/climon2-e2e/tests/keys_macos.rs", "macos"),
        ("crates/climon2-e2e/tests/keys_macos/held.rs", "macos"),
        ("crates/climon2-monitor/src/saved.macos.tests.rs", "macos"),
    ] {
        assert_eq!(needs(path), systems, "{path}");
    }
}

#[test]
fn a_test_file_another_job_of_the_pull_request_runs_needs_no_full_tests() {
    for path in [
        // Platform-neutral, or Unix, which the Linux job runs.
        "crates/climon2-core/tests/wire_examples.rs",
        "crates/climon2-cli/tests/exec.rs",
        "crates/climon2-cli/tests/list.rs",
        "crates/climon2-e2e/tests/keys.rs",
        "crates/climon2-e2e/tests/support/mod.rs",
        "crates/climon2-monitor-tui/src/preferences.unix.tests.rs",
        "crates/climon2-test-term/tests/shell_linux.rs",
        // The word is only part of another.
        "crates/climon2-cli/tests/subwindows.rs",
        // The Smoke and Scenarios jobs' own files.
        "crates/climon2-cli/tests/smoke_windows.rs",
        "crates/climon2-cli/tests/scenarios_windows_relays.rs",
        "crates/climon2-e2e/tests/smoke_macos.rs",
        "crates/climon2-e2e/tests/scenarios_macos.rs",
        // The Platform job's packages.
        "crates/climon2-platform/tests/command_windows.rs",
        "crates/climon2-platform/tests/daemon_macos.rs",
        "crates/climon2-install/tests/windows.rs",
        "crates/climon2-launcher/tests/windows.rs",
        // No test file.
        "crates/climon2-test-term/src/windows.rs",
        "crates/climon2-platform/src/host_name.windows.rs",
        "docs/for-humans/windows/quality.md",
    ] {
        assert_eq!(needs(path), "", "{path}");
    }
    // Asked about the owner's machines, the script says nothing of it.
    let machines = run(&["--machines", "--paths"], Path::new("."), "README.md\n");
    assert_eq!(
        String::from_utf8(machines.stdout).unwrap(),
        "macos=false\nwindows=false\n"
    );
}

#[test]
fn the_build_and_gate_machinery_affects_both() {
    assert_affects(&[
        (".github/workflows/check.yml", "macos,windows"),
        (
            ".github/actions/controlled-bash/action.yml",
            "macos,windows",
        ),
        ("tools/test-mutation.py", "macos,windows"),
        ("xtask/src/dist.rs", "macos,windows"),
        ("pins/conpty.txt", "macos,windows"),
        ("Cargo.lock", "macos,windows"),
        ("rust-toolchain.toml", "macos,windows"),
        ("install.sh", "macos,windows"),
        ("install.ps1", "macos,windows"),
    ]);
}

#[test]
fn anything_else_affects_neither() {
    assert_affects(&[
        ("README.md", ""),
        ("docs/for-humans/development.md", ""),
        ("crates/climon2-cli/src/main.rs", ""),
        ("crates/climon2-other/src/windows.rs", ""),
        ("x.github/workflows/check.yml", ""),
        ("Cargo.toml", ""),
    ]);
}

#[test]
fn a_change_affects_every_system_one_of_its_paths_affects() {
    let output = run(
        &["--paths"],
        Path::new("."),
        "README.md\ncrates/climon2-platform/src/a.macos.rs\nb/c.windows.rs\n",
    );
    assert_eq!(answer(&output), "macos,windows");
    assert_eq!(answer(&run(&["--paths"], Path::new("."), "")), "");
}

#[test]
fn the_own_machines_mutate_only_their_own_platform_files() {
    for (path, systems) in [
        ("crates/climon2-platform/src/host_name.macos.rs", "macos"),
        (
            "crates/climon2-platform/src/host_name.windows.rs",
            "windows",
        ),
        // A .unix.rs file is mutated by the Linux gate only.
        ("crates/climon2-platform/src/host_name.unix.rs", ""),
        ("crates/climon2-platform/src/host_name.linux.rs", ""),
        ("crates/climon2-install/src/windows.rs", "windows"),
        ("crates/climon2-launcher/src/handoff/windows.rs", "windows"),
        ("crates/climon2-install/src/platform/macos.rs", "macos"),
        ("crates/climon2-platform/src/host_name.rs", ""),
        (".github/workflows/check.yml", ""),
    ] {
        assert_eq!(mutates(path), systems, "{path}");
    }
}

fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid"])
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(output.status.success(), "git {args:?}");
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

fn commit(dir: &Path, name: &str) -> String {
    fs::create_dir_all(dir.join(name).parent().unwrap()).unwrap();
    fs::write(dir.join(name), name).unwrap();
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-q", "-m", name]);
    git(dir, &["rev-parse", "HEAD"])
}

#[test]
fn a_base_judges_what_changed_since_its_merge_base_with_head() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    git(dir, &["init", "-q"]);
    let base = commit(dir, "README.md");
    commit(dir, "crates/climon2-platform/src/a.macos.rs");
    assert_eq!(answer(&run(&[&base], dir, "")), "macos");
    // A change on the base's side after the fork is not this change.
    git(dir, &["checkout", "-q", "-b", "other", &base]);
    let other = commit(dir, "b.windows.rs");
    git(dir, &["checkout", "-q", "-"]);
    assert_eq!(answer(&run(&[&other], dir, "")), "macos");
    // A move judges the path it left as well as the one it reached.
    git(dir, &["checkout", "-q", "other"]);
    let moved = git(dir, &["rev-parse", "HEAD"]);
    git(dir, &["mv", "b.windows.rs", "b.txt"]);
    git(dir, &["commit", "-q", "-m", "move"]);
    assert_eq!(answer(&run(&[&moved], dir, "")), "windows");
}

#[test]
fn with_no_diff_to_judge_every_system_is_affected() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    git(dir, &["init", "-q"]);
    commit(dir, "README.md");
    for args in [
        &[][..],
        &[""][..],
        &["0000000000000000000000000000000000000000"][..],
        &["0123456789abcdef0123456789abcdef01234567"][..],
        &["--machines"][..],
    ] {
        let output = run(args, dir, "");
        assert_eq!(answer(&output), "macos,windows", "{args:?}");
        if !args.contains(&"--machines") {
            assert_eq!(full(&output), "macos,windows", "{args:?}");
        }
    }
}
