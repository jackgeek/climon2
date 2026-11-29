//! Repository conventions that spec #488's branch broke more than once,
//! each costing a diagnosis and a fix pull request: checked here so that
//! the next break fails `cargo test -p xtask` at once.

#[path = "support/sources.rs"]
mod sources;

use sources::{module_base, module_file, normal, path_attribute, repository, test_only};
use std::{
    path::{Path, PathBuf},
    process::Command,
};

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

/// Every Rust file under each crate's `src/`, in a stable order.
fn crate_sources() -> Vec<PathBuf> {
    fn walk(directory: &Path, sources: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(directory).expect("read source directory") {
            let path = entry.expect("source entry").path();
            if path.is_dir() {
                walk(&path, sources);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                sources.push(path);
            }
        }
    }
    let mut sources = Vec::new();
    for entry in std::fs::read_dir(repository().join("crates")).expect("read crates") {
        let source = entry.expect("crate entry").path().join("src");
        if source.is_dir() {
            walk(&source, &mut sources);
        }
    }
    sources.sort();
    sources
}

/// Whether a module file is test code by its path: a `tests.rs`, or a file
/// in a `tests` folder.
fn tests_path(path: &Path) -> bool {
    path.file_stem().is_some_and(|stem| stem == "tests")
        || path
            .parent()
            .is_some_and(|parent| parent.components().any(|part| part.as_os_str() == "tests"))
}

/// The unit-test modules that `source`, the file at `file`, declares out of
/// line, each as the file it names: a `mod tests;`, a module compiled only
/// under `cfg(test)` or declared inside one, or one whose `#[path]` names a
/// tests file. The repository's unit tests are inline `mod tests { ... }`.
fn out_of_line_tests(file: &Path, source: &str) -> Vec<PathBuf> {
    let parsed = syn::parse_file(source).expect("crate source is Rust");
    let folder = file.parent().expect("a source file has a folder");
    let mut found = Vec::new();
    declared(
        &parsed.items,
        (folder, &module_base(file, false)),
        false,
        &mut found,
    );
    found
}

/// Adds to `found` each out-of-line unit-test module `items` declare. A
/// `#[path]` on a file's own items is read from `folder`; every other
/// module file from `base`. `testing` says `items` are test code already.
fn declared(
    items: &[syn::Item],
    (folder, base): (&Path, &Path),
    testing: bool,
    found: &mut Vec<PathBuf>,
) {
    for item in items {
        let syn::Item::Mod(module) = item else {
            continue;
        };
        let name = module.ident.to_string();
        let testing = testing || name == "tests" || test_only(&module.attrs);
        let path = path_attribute(&module.attrs);
        match &module.content {
            Some((_, inner)) => {
                let base = match &path {
                    Some(path) => base.join(path),
                    None => base.join(&name),
                };
                declared(inner, (&base, &base), testing, found);
            }
            None => {
                let file = module_file((folder, base), &name, path.as_deref());
                if testing
                    || path
                        .as_deref()
                        .is_some_and(|path| tests_path(Path::new(path)))
                {
                    found.push(normal(&file));
                }
            }
        }
    }
}

/// The out-of-line test module files the inline-test convention allows,
/// each with why. Only a fixture replay qualifies: a module that replays
/// fixtures another crate's tests own, loaded by `#[path]`, so it cannot
/// be written inline, and kept in a `tests/` folder beside the file whose
/// inline `mod tests` declares it.
const FIXTURE_REPLAYS: &[(&str, &str)] = &[
    (
        "crates/climon2-relay/src/records/tests/content.rs",
        "#518: replays every climon2-link content fixture through the relay's reader",
    ),
    (
        "crates/climon2-link/tests/content/mod.rs",
        "#518: the content fixtures themselves, which the replay above loads",
    ),
];

#[test]
fn unit_tests_are_inline_except_for_fixture_replays() {
    let repository = repository();
    let mut found = Vec::new();
    for file in crate_sources() {
        let source = std::fs::read_to_string(&file).expect("read crate source");
        for module in out_of_line_tests(&file, &source) {
            let relative = module.strip_prefix(&repository).unwrap();
            found.push(relative.to_string_lossy().replace('\\', "/"));
        }
    }
    let allowed: Vec<&str> = FIXTURE_REPLAYS.iter().map(|(path, _)| *path).collect();
    let broken: Vec<&String> = found
        .iter()
        .filter(|module| !allowed.contains(&module.as_str()))
        .collect();
    assert!(
        broken.is_empty(),
        "unit tests belong in an inline `mod tests {{ ... }}`: {broken:#?}"
    );
    // An allowance nothing uses any more is taken out.
    for path in allowed {
        assert!(
            found.iter().any(|module| module == path),
            "{path} is unused"
        );
    }
}

#[test]
fn inline_test_guard_names_each_out_of_line_test_module() {
    let source = r#"
        mod shipped;
        #[cfg(test)]
        mod tests;
        #[cfg(all(test, unix))]
        mod replay;
        #[cfg(any(test, feature = "test-hooks"))]
        mod hooks;
        #[cfg(not(test))]
        mod real;
        #[path = "checks/tests.rs"]
        mod checks;
        #[path = "native/unix.rs"]
        mod native;
        #[cfg(test)]
        mod tests_inline {
            mod helper;
            #[path = "../../other/tests/fixtures.rs"]
            mod fixtures;
        }
        mod inline {
            mod nested;
        }
    "#;
    let found = out_of_line_tests(Path::new("crates/a/src/parent.rs"), source);
    assert_eq!(
        found,
        [
            "crates/a/src/parent/tests.rs",
            "crates/a/src/parent/replay.rs",
            "crates/a/src/checks/tests.rs",
            "crates/a/src/parent/tests_inline/helper.rs",
            "crates/a/src/other/tests/fixtures.rs",
        ]
        .map(PathBuf::from)
    );
    let root = out_of_line_tests(Path::new("crates/a/src/lib.rs"), "mod tests;");
    assert_eq!(root, [PathBuf::from("crates/a/src/tests.rs")]);
}
