//! Repository conventions that spec #488's branch broke more than once,
//! each costing a diagnosis and a fix pull request: checked here so that
//! the next break fails `cargo test -p xtask` at once.

use std::{
    path::{Path, PathBuf},
    process::Command,
};

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask sits in the repository")
        .to_path_buf()
}

fn git(directory: &Path, args: &[&str]) -> std::process::Output {
    Command::new("git")
        .args(args)
        .current_dir(directory)
        .output()
        .expect("run git")
}

/// What is wrong with the coverage profiles in the Git repository at
/// `repository`: each tracked `*.profraw` file, and a `.gitignore` that
/// does not ignore one. Instrumented test processes write these profiles
/// beside their crate, and twice one was committed.
fn profraw_problems(repository: &Path) -> Vec<String> {
    let tracked = git(repository, &["ls-files", "-z", "*.profraw"]);
    assert!(tracked.status.success(), "{tracked:?}");
    let mut problems: Vec<String> = tracked
        .stdout
        .split(|byte| *byte == 0)
        .filter(|path| !path.is_empty())
        .map(|path| format!("tracked: {}", String::from_utf8_lossy(path)))
        .collect();
    // `--no-index` asks the ignore rules alone, tracked or not; a profile
    // is written beside a crate, so the probe is one folder down. The rule
    // that decides must be the repository's own `.gitignore`, not a clone's
    // `info/exclude` or a user's global excludes file.
    let probe = "crates/probe/default_1.profraw";
    let ignored = git(repository, &["check-ignore", "-v", "--no-index", probe]);
    assert!(
        matches!(ignored.status.code(), Some(0 | 1)),
        "git check-ignore: {ignored:?}"
    );
    let rule = String::from_utf8_lossy(&ignored.stdout);
    let (source, pattern) = rule
        .split_once(':')
        .map(|(source, rest)| (source, rest.split_once(':').map_or("", |(_, rest)| rest)))
        .unwrap_or_default();
    if source != ".gitignore" || pattern.starts_with('!') {
        problems.push(format!(".gitignore does not ignore {probe}"));
    }
    problems
}

#[test]
fn no_coverage_profile_is_tracked_and_every_one_is_ignored() {
    assert_eq!(profraw_problems(&repository()), Vec::<String>::new());
}

#[test]
fn profraw_guard_names_a_tracked_profile_and_a_missing_ignore_rule() {
    let sample = tempfile::tempdir().unwrap();
    let init = git(sample.path(), &["init", "-q"]);
    assert!(init.status.success(), "{init:?}");
    std::fs::create_dir(sample.path().join("crates")).unwrap();
    std::fs::write(sample.path().join("crates/a.profraw"), "profile").unwrap();
    let added = git(sample.path(), &["add", "crates/a.profraw"]);
    assert!(added.status.success(), "{added:?}");
    assert_eq!(
        profraw_problems(sample.path()),
        [
            "tracked: crates/a.profraw",
            ".gitignore does not ignore crates/probe/default_1.profraw",
        ]
    );

    std::fs::write(sample.path().join(".gitignore"), "*.profraw\n").unwrap();
    assert_eq!(
        profraw_problems(sample.path()),
        ["tracked: crates/a.profraw"]
    );
}
