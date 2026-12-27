//! Repository conventions that spec #488's branch broke more than once,
//! each costing a diagnosis and a fix pull request: checked here so that
//! the next break fails `cargo test -p xtask` at once.

#[path = "support/sources.rs"]
mod sources;

use sources::{
    module_base, module_files, normal, path_attribute, path_attributes, platform_tests_path,
    repository, test_only, tests_path,
};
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

/// The end-to-end test files under `tests` that make a client library's
/// loader of their own. `support/library.rs` alone makes one: its loader
/// asserts that the process holds the library's clock still, so no test
/// loads a library whose limits run on real time (#2461).
fn own_loaders(tests: &Path) -> Vec<PathBuf> {
    let shared = tests.join("support").join("library.rs");
    let mut sources = Vec::new();
    walk(tests, &mut sources);
    sources.retain(|path| {
        let source = std::fs::read_to_string(path).expect("read test source");
        *path != shared && (source.contains("load::loader") || source.contains("Loader::new"))
    });
    sources.sort();
    sources
}

#[test]
fn every_end_to_end_test_loads_a_client_library_on_a_held_clock() {
    let tests = repository().join("crates/climon2-e2e/tests");
    let shared = std::fs::read_to_string(tests.join("support/library.rs")).unwrap();
    assert!(shared.contains("load::loader"), "the shared loader moved");
    assert_eq!(own_loaders(&tests), Vec::<PathBuf>::new());
}

#[test]
fn the_loader_guard_names_each_test_file_with_a_loader_of_its_own() {
    let sample = tempfile::tempdir().unwrap();
    let support = sample.path().join("support");
    std::fs::create_dir(&support).unwrap();
    let write = |path: PathBuf, source: &str| {
        std::fs::write(&path, source).unwrap();
        path
    };
    write(support.join("library.rs"), "load::loader(home)");
    write(sample.path().join("shared.rs"), "library::loader(home)");
    let own = [
        write(sample.path().join("own.rs"), "load: load::loader(home),"),
        write(support.join("platform.rs"), "Loader::new(home)"),
    ];
    assert_eq!(own_loaders(sample.path()), own);
}

/// Adds every Rust file under `directory` to `sources`.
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

/// Every Rust file under each crate's `src/`, in a stable order.
fn crate_sources() -> Vec<PathBuf> {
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
                let paths = path_attributes(&module.attrs);
                let files = module_files((folder, base), &name, &module.attrs);
                for (index, (file, _)) in files.into_iter().enumerate() {
                    let named = paths.get(index);
                    if testing || named.is_some_and(|path| tests_path(Path::new(path))) {
                        found.push(normal(&file));
                    }
                }
            }
        }
    }
}

/// The out-of-line test module files the inline-test convention allows,
/// each with why. A fixture replay qualifies: a module that replays
/// fixtures another crate's tests own, loaded by `#[path]`, so it cannot
/// be written inline, and kept in a `tests/` folder beside the file whose
/// inline `mod tests` declares it. So does a crate's give-up code, shared
/// by its unit and integration tests: the timing check lets only a file
/// named `give_up.rs` read the real clock, so it cannot be written inline.
/// So does a shared test helper that several crates' tests load by
/// `#[path]`, since one copy keeps what they check the same.
/// So does a crate's stand-in that its unit and integration tests share,
/// since two copies of one contract would drift apart.
/// Besides these, a test that needs one platform lives in
/// `<source>.<os>.tests.rs` (#1586 point 11), whose shape the platform
/// file rules check (`platform_files.rs`).
const FIXTURE_REPLAYS: &[(&str, &str)] = &[
    (
        "crates/climon2-platform/tests/support/key_files.rs",
        "#1656: owner-only key files, shared by the relay's unit tests and the platform, monitor and TUI suites",
    ),
    (
        "crates/climon2-monitor/tests/common/give_up.rs",
        "#1685: the monitor's give-up code, which its unit tests' waits share",
    ),
    (
        "crates/climon2-monitor/tests/transport/plugins.rs",
        "#2401: the plugins in memory of the Host layer, which the plugins' thread's own unit test shares",
    ),
    (
        "crates/climon2-plugin-host/tests/checks/prompted.rs",
        "#2406: a prompt, which only a host makes, shared by the unit tests of the prompt box, the relay and the TUI",
    ),
    (
        "crates/climon2-monitor-tui/tests/support/give_up.rs",
        "#1799: the TUI's give-up code, which its unit tests' waits share",
    ),
    (
        "crates/climon2-relay/src/records/tests/content.rs",
        "#518: replays every climon2-link content fixture through the relay's reader",
    ),
    (
        "crates/climon2-link/tests/content/mod.rs",
        "#518: the content fixtures themselves, which the replay above loads",
    ),
    (
        "crates/climon2-monitor-tui/src/router/tests/cases.rs",
        "#1321: replays every routing case climon2-monitor's tests generate through the router",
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
        .filter(|module| !platform_tests_path(Path::new(module)))
        .collect();
    assert!(
        broken.is_empty(),
        "unit tests belong in an inline `mod tests {{ ... }}`, or in \
         `<source>.<os>.tests.rs` when they need one platform: {broken:#?}"
    );
    // An allowance nothing uses any more is taken out.
    for path in allowed {
        assert!(
            found.iter().any(|module| module == path),
            "{path} is unused"
        );
    }
}

/// The `#[cfg(test)]` modules `source` declares that the mutator mutates
/// as shipped code, by their path in the file. It skips only a module
/// named `tests` and what is inside one, and a module whose file is in a
/// `tests` folder or is a `<source>.<os>.tests.rs`, so another test
/// module's helpers
/// have their literals and operators mutated, and those mutants survive
/// (the second catch-up gate on #488's branch found five so).
fn misnamed_test_modules(source: &str) -> Vec<String> {
    let parsed = syn::parse_file(source).expect("crate source is Rust");
    let mut found = Vec::new();
    misnamed(&parsed.items, "", &mut found);
    found
}

/// Adds to `found` each module in `items`, inside the module path
/// `within`, that is compiled only for tests and the mutator mutates.
fn misnamed(items: &[syn::Item], within: &str, found: &mut Vec<String>) {
    for item in items {
        let syn::Item::Mod(module) = item else {
            continue;
        };
        let name = module.ident.to_string();
        // A module loaded from a `tests` folder is skipped by its file.
        let loaded = path_attributes(&module.attrs);
        if name == "tests" || loaded.iter().any(|path| tests_path(Path::new(path))) {
            continue;
        }
        let path = format!("{within}{name}");
        if test_only(&module.attrs) {
            found.push(path.clone());
        }
        if let Some((_, inner)) = &module.content {
            misnamed(inner, &format!("{path}::"), found);
        }
    }
}

#[test]
fn test_modules_are_named_tests_or_inside_one() {
    let repository = repository();
    let mut found = Vec::new();
    for file in crate_sources() {
        // The mutator skips a file in a `tests` folder, named tests.rs, or
        // named `<source>.<os>.tests.rs`.
        if tests_path(&file) {
            continue;
        }
        let source = std::fs::read_to_string(&file).expect("read crate source");
        let relative = file.strip_prefix(&repository).unwrap();
        let relative = relative.to_string_lossy().replace('\\', "/");
        for module in misnamed_test_modules(&source) {
            found.push(format!("{relative}: {module}"));
        }
    }
    assert!(
        found.is_empty(),
        "the mutator mutates a test module not named `tests` or inside one: {found:#?}"
    );
}

#[test]
fn test_module_name_guard_names_each_module_the_mutator_mutates() {
    let source = r#"
        mod shipped {
            #[cfg(test)]
            mod helpers {}
        }
        #[cfg(test)]
        mod logged {
            #[cfg(test)]
            mod deeper {}
        }
        #[cfg(all(test, unix))]
        mod replay;
        #[cfg(all(test, unix))]
        #[path = "source.unix.tests.rs"]
        mod unix_tests;
        #[cfg(any(test, feature = "test-hooks"))]
        mod hooks {}
        #[cfg(not(test))]
        mod real {}
        #[cfg(test)]
        mod tests {
            mod down {}
            #[cfg(test)]
            mod nested {}
        }
        mod outer {
            #[cfg(test)]
            mod tests {
                mod inner {}
            }
        }
    "#;
    assert_eq!(
        misnamed_test_modules(source),
        ["shipped::helpers", "logged", "logged::deeper", "replay"]
    );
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
        #[cfg_attr(unix, path = "host/unix.rs")]
        #[cfg_attr(windows, path = "host/tests.rs")]
        mod host;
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
            "crates/a/src/host/tests.rs",
            "crates/a/src/parent/tests_inline/helper.rs",
            "crates/a/src/other/tests/fixtures.rs",
        ]
        .map(PathBuf::from)
    );
    let root = out_of_line_tests(Path::new("crates/a/src/lib.rs"), "mod tests;");
    assert_eq!(root, [PathBuf::from("crates/a/src/tests.rs")]);
}

#[test]
fn a_one_platform_test_file_is_test_code_by_its_name() {
    for (path, tests) in [
        ("crates/a/src/running.unix.tests.rs", true),
        ("crates/a/src/listing/running.windows.tests.rs", true),
        ("crates/a/src/preferences.linux.tests.rs", true),
        ("crates/a/src/pty.macos.tests.rs", true),
        ("crates/a/src/running.tests.rs", false),
        ("crates/a/src/running.unix.rs", false),
        ("crates/a/src/.unix.tests.rs", false),
        ("crates/a/src/running.solaris.tests.rs", false),
        ("crates/a/src/running.unix.tests.txt", false),
    ] {
        assert_eq!(platform_tests_path(Path::new(path)), tests, "{path}");
        assert_eq!(tests_path(Path::new(path)), tests, "{path}");
    }
}
