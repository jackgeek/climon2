//! #2009: a pull request that changes a test file only one operating system
//! compiles runs a job of that system that runs the file. `tools/affected.py`
//! recognises such a file by its path, because `tools/merge-ready.py` knows
//! only the paths a pull request changes. These tests hold the convention to
//! the sources and to the jobs:
//!
//! - what each file in a package's `tests/` folder is compiled for is read from
//!   its own condition, the conditions of its tests, and the test programs that
//!   include it;
//! - what each job runs is read from the `cargo test` commands of `check.yml`.
//!
//! A one-system file that the rule does not recognise then fails here, and so
//! does one that no job of its tier runs, or a file several systems compile
//! that asks for a system's full tests.
#![cfg(unix)]

#[path = "support/one_system.rs"]
mod one_system;
#[path = "support/sources.rs"]
mod sources;

use one_system::{Compiled, Jobs, Systems, test_files};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

/// The tier a pull request that changes `paths` into `main` has on `system`.
fn tier(paths: &[&str], system: &str) -> &'static str {
    let mut child = Command::new("python3")
        .arg(sources::repository().join("tools/affected.py"))
        .arg("--paths")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(paths.join("\n").as_bytes()).unwrap();
    drop(stdin);
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    let answer = String::from_utf8(output.stdout).unwrap();
    let says = |line: String| answer.lines().any(|found| found == line);
    if says(format!("{system}_full=true")) {
        "full"
    } else if says(format!("{system}=true")) {
        "platform"
    } else {
        "smoke"
    }
}

fn one(systems: &Systems) -> Option<&'static str> {
    match systems.iter().collect::<Vec<_>>()[..] {
        [&system] if system != "linux" => Some(system),
        _ => None,
    }
}

fn check_yml() -> Jobs {
    let path = sources::repository().join(".github/workflows/check.yml");
    Jobs::read(&fs::read_to_string(path).unwrap().replace("\r\n", "\n"))
}

/// Every file in a `tests/` folder of the workspace, and each unit test file
/// whose suffix names one system (`cargo test -p xtask --test platform_files`
/// holds the suffix to what the file is compiled for).
fn compiled() -> BTreeMap<String, Compiled> {
    let root = sources::repository();
    let mut found = BTreeMap::new();
    let mut packages: Vec<_> = fs::read_dir(root.join("crates"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.join("Cargo.toml").is_file())
        .collect();
    packages.push(root.join("xtask"));
    for package in packages {
        found.extend(test_files(&root, &package));
    }
    found
}

/// The test programs including `file` that no job of the tier runs.
fn not_run(jobs: &Jobs, tier: &str, system: &str, file: &Compiled) -> Vec<String> {
    file.programs
        .iter()
        .filter(|(package, program)| !jobs.run(system, tier, package, program))
        .map(|(package, program)| format!("{package} {program}"))
        .collect()
}

#[test]
fn a_change_to_a_one_system_test_file_runs_every_test_program_that_includes_it() {
    let jobs = check_yml();
    let mut missed = BTreeSet::new();
    let mut seen: BTreeMap<&str, usize> = BTreeMap::new();
    for (path, file) in compiled() {
        let Some(system) = one(&file.systems) else {
            continue;
        };
        *seen.entry(system).or_default() += 1;
        let tier = tier(&[&path], system);
        let left_out = not_run(&jobs, tier, system, &file);
        if !left_out.is_empty() {
            eprintln!(
                "{path}: only {system} compiles it, and a pull request that changes it has \
                 {system}'s {tier} tier, which does not run {left_out:?}. Give the file or its \
                 folder a name with the word {system}, or list a shared helper in \
                 ONE_SYSTEM_HELPERS of tools/affected.py; a new test program must also be in a \
                 job of check.yml."
            );
            missed.insert(path);
        }
    }
    assert!(missed.is_empty(), "{missed:#?}");
    // The scan reads both systems' files, so an empty answer is no pass.
    assert!(seen["windows"] > 30 && seen["macos"] > 5, "{seen:?}");
}

#[test]
fn a_test_file_several_systems_compile_needs_no_systems_full_tests() {
    let compiled = compiled();
    let shared: Vec<&str> = compiled
        .iter()
        .filter(|(_, file)| one(&file.systems).is_none())
        .map(|(path, _)| path.as_str())
        .collect();
    assert!(shared.len() > 100, "{}", shared.len());
    for system in ["macos", "windows"] {
        if tier(&shared, system) == "full" {
            let wrong: Vec<_> = shared
                .iter()
                .filter(|path| tier(&[path], system) == "full")
                .collect();
            panic!("the name says only {system} compiles these, and more do: {wrong:?}");
        }
    }
}

/// #2043: every pull request into `main` runs the mutation runner's Windows
/// tests, so one that changes `tools/test-mutation.py` does.
#[test]
fn every_tier_runs_the_mutation_runners_windows_tests() {
    let jobs = check_yml();
    for tier in ["smoke", "platform", "full"] {
        assert_eq!(
            jobs.running("windows", tier, "xtask", "mutation_runner_windows"),
            ["windows-dist"],
            "{tier}"
        );
    }
}

#[test]
fn the_windows_test_job_is_what_runs_the_clis_exec_tests() {
    let jobs = check_yml();
    assert!(!jobs.run("windows", "smoke", "climon2-cli", "exec_windows"));
    assert!(!jobs.run("windows", "platform", "climon2-cli", "exec_windows"));
    assert!(jobs.run("windows", "full", "climon2-cli", "exec_windows"));
    assert_eq!(
        jobs.running("windows", "full", "climon2-cli", "exec_windows"),
        ["windows-test"]
    );
    // The full tier runs a new macOS-only suite of any package.
    assert!(!jobs.run("macos", "platform", "climon2-e2e", "keys_macos"));
    assert_eq!(
        jobs.running("macos", "full", "climon2-e2e", "keys_macos"),
        ["macos"]
    );
}

/// A package at `crates/sample` with these files, scanned.
fn sample(files: &[(&str, &str)]) -> BTreeMap<String, Vec<&'static str>> {
    let root = tempfile::tempdir().unwrap();
    let package = root.path().join("crates/sample");
    for (path, text) in files {
        let path = package.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    test_files(root.path(), &package)
        .into_iter()
        .map(|(path, file)| {
            let name = Path::new(&path).strip_prefix("crates/sample").unwrap();
            let systems = file.systems.into_iter().collect();
            (name.to_str().unwrap().to_owned(), systems)
        })
        .collect()
}

#[test]
fn the_scan_reads_what_a_test_file_is_compiled_for_not_its_name() {
    let found = sample(&[
        ("tests/plain.rs", "#![cfg(windows)]\n#[test]\nfn a() {}"),
        (
            "tests/spelled.rs",
            "#![cfg(all(target_os = \"macos\", not(feature = \"x\")))]\n#[test]\nfn a() {}",
        ),
        ("tests/unix.rs", "#![cfg(unix)]\n#[test]\nfn a() {}"),
        // No condition on the file, but every test has one.
        (
            "tests/each.rs",
            "use std::fs;\nmod inner {\n#[cfg(windows)]\n#[test]\nfn a() {}\n}",
        ),
        (
            "tests/mixed.rs",
            "#[cfg(windows)]\n#[test]\nfn a() {}\n#[cfg(unix)]\n#[test]\nfn b() {}",
        ),
        // Its own `main`, with an empty one for the other systems.
        (
            "tests/stub.rs",
            "#[cfg(not(windows))]\nfn main() {}\n#[cfg(windows)]\nfn main() { run() }",
        ),
        ("tests/any_named_windows.rs", "#[test]\nfn a() {}"),
    ]);
    let all = vec!["linux", "macos", "windows"];
    assert_eq!(
        found,
        BTreeMap::from([
            ("tests/plain.rs".to_owned(), vec!["windows"]),
            ("tests/spelled.rs".to_owned(), vec!["macos"]),
            ("tests/unix.rs".to_owned(), vec!["linux", "macos"]),
            ("tests/each.rs".to_owned(), vec!["windows"]),
            ("tests/mixed.rs".to_owned(), all.clone()),
            ("tests/stub.rs".to_owned(), vec!["windows"]),
            ("tests/any_named_windows.rs".to_owned(), all),
        ])
    );
}

#[test]
fn the_scan_gives_a_helper_the_systems_of_the_files_that_include_it() {
    let found = sample(&[
        (
            "tests/one.rs",
            "#![cfg(windows)]\nmod support;\nmod both;\n#[test]\nfn a() {}",
        ),
        (
            "tests/two.rs",
            "mod both;\n#[cfg(target_os = \"macos\")]\n#[path = \"parts/mac.rs\"]\nmod part;\n#[test]\nfn a() {}",
        ),
        ("tests/support/mod.rs", "pub mod deeper;\npub fn a() {}"),
        ("tests/support/deeper.rs", "pub fn a() {}"),
        ("tests/both/mod.rs", "pub fn a() {}"),
        ("tests/parts/mac.rs", "pub fn a() {}"),
        ("src/part.windows.tests.rs", "#[test]\nfn a() {}"),
        ("src/part.unix.tests.rs", "#[test]\nfn a() {}"),
    ]);
    let all = vec!["linux", "macos", "windows"];
    assert_eq!(found["tests/support/mod.rs"], ["windows"]);
    assert_eq!(found["tests/support/deeper.rs"], ["windows"]);
    assert_eq!(found["tests/both/mod.rs"], all);
    assert_eq!(found["tests/parts/mac.rs"], ["macos"]);
    assert_eq!(found["src/part.windows.tests.rs"], ["windows"]);
    assert_eq!(found["src/part.unix.tests.rs"], ["linux", "macos"]);
}
