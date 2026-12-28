//! #1794 (owner decision, 2026-12-21): `tools/archive_scope.py` holds the one
//! list of packaging paths. The Archive scope job of check.yml asks it whether
//! a pull request or a push to `main` runs the three archive jobs.
#![cfg(unix)]

use std::{
    fs,
    io::Write,
    path::Path,
    process::{Command, Output, Stdio},
};

fn script() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../tools/archive_scope.py")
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

/// Whether the script says the archive jobs run.
fn answer(output: &Output) -> bool {
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "{stdout}{}",
        String::from_utf8_lossy(&output.stderr)
    );
    match stdout.trim() {
        "archives=true" => true,
        "archives=false" => false,
        other => panic!("{other}"),
    }
}

/// Whether a change to `path` alone runs the archive jobs.
fn packaging(path: &str) -> bool {
    answer(&run(&["--paths"], Path::new("."), &format!("{path}\n")))
}

fn assert_packaging(cases: &[(&str, bool)]) {
    for (path, expected) in cases {
        assert_eq!(packaging(path), *expected, "{path}");
    }
}

#[test]
fn what_builds_installs_or_tests_an_archive_is_packaging() {
    assert_packaging(&[
        // The install scripts and the installer.
        ("install.sh", true),
        ("install.ps1", true),
        ("crates/climon2-install/src/lib.rs", true),
        ("crates/climon2-install/tests/archive_windows.rs", true),
        // The launcher, laid out at the archive's root.
        ("crates/climon2-launcher/src/main.rs", true),
        // The code that builds, lays out and checks an archive.
        ("xtask/src/dist.rs", true),
        ("xtask/src/windows_dist.rs", true),
        ("xtask/src/release.rs", true),
        ("xtask/src/release/unix.rs", true),
        ("xtask/src/pe.rs", true),
        ("xtask/src/licences.rs", true),
        ("pins/crate-licences/some-crate-1.2.3.txt", true),
        ("pins/std-licences/some-crate-1.2.3/LICENSE-MIT.md", true),
        ("pins/runtime-licences/index.json", true),
        ("crates/climon2-core/src/layout.rs", true),
        // The release profile, the version every package ships under, the
        // dependencies built into the shipped programs, the toolchain.
        ("Cargo.toml", true),
        ("Cargo.lock", true),
        ("rust-toolchain.toml", true),
        // The end-to-end tests the archive jobs run, and the second release
        // they install beside it.
        ("crates/climon2-e2e/tests/packaged.rs", true),
        ("crates/climon2-e2e/Cargo.toml", true),
        ("crates/climon2-second-release/src/main.rs", true),
        // The jobs themselves, the release that calls them and this rule.
        (".github/workflows/check.yml", true),
        (".github/workflows/release.yml", true),
        (".github/actions/controlled-bash/action.yml", true),
        ("tools/archive_scope.py", true),
    ]);
}

#[test]
fn product_source_docs_and_other_machinery_are_not() {
    assert_packaging(&[
        ("README.md", false),
        ("docs/for-humans/windows/quality.md", false),
        ("crates/climon2-cli/src/main.rs", false),
        ("crates/climon2-core/src/config.rs", false),
        ("crates/climon2-platform/src/pty.windows.rs", false),
        ("crates/climon2-cli/Cargo.toml", false),
        ("xtask/src/quality.rs", false),
        ("xtask/tests/workflows.rs", false),
        (".github/workflows/quality.yml", false),
        ("tools/affected.py", false),
        ("crates/climon2-e2e-extra/src/lib.rs", false),
        ("x/install.sh", false),
    ]);
}

#[test]
fn one_packaging_path_among_many_runs_the_archive_jobs() {
    let paths = "README.md\ncrates/climon2-cli/src/main.rs\ninstall.sh\n";
    assert!(answer(&run(&["--paths"], Path::new("."), paths)));
    assert!(!answer(&run(&["--paths"], Path::new("."), "")));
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
    commit(dir, "crates/climon2-cli/src/main.rs");
    assert!(!answer(&run(&[&base], dir, "")));
    // A packaging change on the base's side after the fork is not this change.
    git(dir, &["checkout", "-q", "-b", "other", &base]);
    let other = commit(dir, "install.sh");
    git(dir, &["checkout", "-q", "-"]);
    assert!(!answer(&run(&[&other], dir, "")));
    git(dir, &["checkout", "-q", "other"]);
    commit(dir, "crates/climon2-e2e/tests/packaged.rs");
    assert!(answer(&run(&[&base], dir, "")));
}

#[test]
fn with_no_diff_to_judge_the_archive_jobs_run() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    git(dir, &["init", "-q"]);
    commit(dir, "README.md");
    for args in [
        &[][..],
        &[""][..],
        &["0000000000000000000000000000000000000000"][..],
        &["0123456789abcdef0123456789abcdef01234567"][..],
    ] {
        assert!(answer(&run(args, dir, "")), "{args:?}");
    }
}
