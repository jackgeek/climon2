//! The platform file rules of ADR 0003 (`docs/adr/0003-platform-and-shell-seams.md`),
//! checked on the source of every shipped package: platform-specific code
//! lives only in a platform file, named by its suffix (`.linux.rs`,
//! `.macos.rs`, `.windows.rs`, `.unix.rs`), and a neutral file's only
//! platform condition is its include block.
//! `docs/for-humans/architecture/platform-files.md` is the contributor's
//! page; `support/platform_rules.rs` states each rule.
//!
//! The scope is every package under `crates` but the ones [`OUT_OF_SCOPE`]
//! names: all of its `src`, inline tests included, and its `build.rs`; and
//! the top-level test files of `climon2-platform/tests`, whose names and
//! file-level conditions are checked. Linux alone gives the verdict for
//! every platform's files, since the test reads source and builds none.
//!
//! Code written before the rules breaks them, so the baseline beside this
//! file allows each file its count of faults. A count may only go down: more
//! faults than the baseline fail, and so do fewer, until the baseline is
//! lowered; a file it does not name may have none. Write it afresh with
//!
//! ```sh
//! CLIMON2_PLATFORM_FILES_BASELINE=write cargo test -p xtask --test platform_files
//! ```
//!
//! and delete it when it is empty.

#[path = "support/platform_rules.rs"]
mod rules;
#[path = "support/sources.rs"]
mod sources;

use rules::{Fault, Source, faults};
use sources::repository;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

/// Set to write the baseline from the tree as it stands.
const REGENERATE: &str = "CLIMON2_PLATFORM_FILES_BASELINE";
const BASELINE: &str = "xtask/tests/platform_files_baseline.txt";
const HEADER: &str = "\
# The platform file faults each file may still have, as `<file> <count>`.
# `cargo test -p xtask --test platform_files` fails when a file has more than
# its count, and when it has fewer: then lower the count, or write this file
# afresh with
#   CLIMON2_PLATFORM_FILES_BASELINE=write cargo test -p xtask --test platform_files
# A count never goes up, and a file not named here may have no fault.
# Delete this file when it is empty.
# docs/for-humans/architecture/platform-files.md says where the code goes.
";

/// The packages under `crates` the rules do not cover: the launcher and the
/// installer, which keep their own layout (ADR 0003), and the crates that
/// exist only for tests. `xtask` is not under `crates`.
const OUT_OF_SCOPE: [&str; 9] = [
    "climon2-e2e",
    "climon2-fixtures",
    "climon2-install",
    "climon2-launcher",
    "climon2-link-peers",
    "climon2-measure",
    "climon2-second-release",
    "climon2-test-net",
    "climon2-test-term",
];

/// Every folder under `folder`, in a stable order.
fn folders(folder: &Path) -> Vec<PathBuf> {
    let entries = std::fs::read_dir(folder).expect("read folder");
    let mut found: Vec<PathBuf> = entries
        .map(|entry| entry.expect("folder entry").path())
        .filter(|path| path.is_dir())
        .collect();
    found.sort();
    found
}

/// Adds every Rust file in `folder` to `sources`, and in its folders too
/// when `deep`.
fn rust_files(folder: &Path, deep: bool, sources: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries {
        let path = entry.expect("source entry").path();
        if path.is_dir() {
            if deep {
                rust_files(&path, deep, sources);
            }
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            sources.push(path);
        }
    }
}

/// Every file of the tree at `root` the rules read, with its text.
fn tree(root: &Path) -> Vec<(String, String)> {
    let mut files = Vec::new();
    for folder in folders(&root.join("crates")) {
        let name = folder.file_name().expect("a crate folder");
        if OUT_OF_SCOPE.iter().any(|out| name == *out) {
            continue;
        }
        rust_files(&folder.join("src"), true, &mut files);
        let build = folder.join("build.rs");
        if build.is_file() {
            files.push(build);
        }
    }
    rust_files(
        &root.join("crates/climon2-platform/tests"),
        false,
        &mut files,
    );
    files.sort();
    let read = files.iter().map(|file| {
        let relative = file.strip_prefix(root).expect("a file of the tree");
        (
            relative.to_string_lossy().replace('\\', "/"),
            std::fs::read_to_string(file).expect("read source"),
        )
    });
    read.collect()
}

fn tree_faults(root: &Path) -> Vec<Fault> {
    let read = tree(root);
    let sources: Vec<Source> = read
        .iter()
        .map(|(path, text)| Source {
            path: path.as_str(),
            text: text.as_str(),
        })
        .collect();
    faults(&sources)
}

fn counts(found: &[Fault]) -> BTreeMap<String, usize> {
    let mut counts = BTreeMap::new();
    for fault in found {
        *counts.entry(fault.path.clone()).or_default() += 1;
    }
    counts
}

/// The baseline that allows exactly `found`, or none when there is nothing
/// to allow.
fn baseline(found: &[Fault]) -> Option<String> {
    let counts = counts(found);
    if counts.is_empty() {
        return None;
    }
    let mut text = HEADER.to_owned();
    for (path, count) in counts {
        text.push_str(&format!("{path} {count}\n"));
    }
    Some(text)
}

/// The counts a baseline allows.
fn allowed(baseline: &str) -> BTreeMap<String, usize> {
    let lines = baseline
        .lines()
        .filter(|line| !line.starts_with('#') && !line.trim().is_empty());
    lines
        .map(|line| {
            let parts: Vec<&str> = line.split_whitespace().collect();
            let [path, count] = parts[..] else {
                panic!("baseline line {line:?} is not `<file> <count>`");
            };
            (path.to_owned(), count.parse().expect("a baseline count"))
        })
        .collect()
}

/// What `found` and the baseline disagree on: a file with more faults than
/// its count, each fault named with where its code goes, and a file with
/// fewer.
fn ratchet(found: &[Fault], baseline: &str) -> Vec<String> {
    let (found_counts, allowed) = (counts(found), allowed(baseline));
    let mut paths: Vec<&String> = found_counts.keys().chain(allowed.keys()).collect();
    paths.sort();
    paths.dedup();
    paths
        .into_iter()
        .filter_map(|path| {
            let has = found_counts.get(path).copied().unwrap_or(0);
            let allows = allowed.get(path).copied().unwrap_or(0);
            let counted = format!("{path}: {has} faults, the baseline allows {allows}");
            match has.cmp(&allows) {
                std::cmp::Ordering::Equal => None,
                std::cmp::Ordering::Less => Some(format!("{counted}: lower the baseline to {has}")),
                std::cmp::Ordering::Greater => Some(format!("{counted}:{}", named(found, path))),
            }
        })
        .collect()
}

/// Each fault of one file, a line apiece.
fn named(found: &[Fault], path: &str) -> String {
    found
        .iter()
        .filter(|fault| fault.path == path)
        .map(|fault| format!("\n  {fault}"))
        .collect()
}

#[test]
fn shipped_source_keeps_the_platform_file_rules_or_its_baseline() {
    let found = tree_faults(&repository());
    let file = repository().join(BASELINE);
    if std::env::var_os(REGENERATE).is_some() {
        match baseline(&found) {
            Some(text) => std::fs::write(&file, text).expect("write the baseline"),
            None => {
                let _ = std::fs::remove_file(&file);
            }
        }
        return;
    }
    let allowed = std::fs::read_to_string(&file).unwrap_or_default();
    let problems = ratchet(&found, &allowed);
    assert!(
        problems.is_empty(),
        "platform file rules (xtask/tests/platform_files.rs, \
         docs/for-humans/architecture/platform-files.md):\n{}",
        problems.join("\n")
    );
}

#[test]
fn every_crate_is_in_scope_unless_named_out_of_it() {
    let names: Vec<String> = folders(&repository().join("crates"))
        .iter()
        .map(|folder| folder.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    for out in OUT_OF_SCOPE {
        assert!(names.iter().any(|name| name == out), "{out} is no crate");
    }
    let read = tree(&repository());
    for scoped in ["climon2-core", "climon2-platform", "climon2-cli"] {
        let source = format!("crates/{scoped}/src/");
        assert!(read.iter().any(|(path, _)| path.starts_with(&source)));
    }
    assert!(
        read.iter()
            .all(|(path, _)| !path.starts_with("crates/climon2-launcher/"))
    );
}

/// The faults in `files`, each as `<path>:<line> <rule>`.
fn found(files: &[(&str, &str)]) -> Vec<String> {
    let sources: Vec<Source> = files
        .iter()
        .map(|(path, text)| Source { path, text })
        .collect();
    let found = faults(&sources);
    found
        .iter()
        .map(|fault| format!("{}:{} {}", fault.path, fault.line, fault.rule.name()))
        .collect()
}

const NEUTRAL: &str = "crates/climon2-core/src/a.rs";
const NONE: [&str; 0] = [];

#[test]
fn a_platform_condition_outside_a_platform_file_is_a_fault() {
    let text = "\
#[cfg(unix)]
fn a() {}
fn b() -> bool { cfg!(windows) }
#[cfg_attr(not(target_os = \"macos\"), allow(dead_code))]
fn c() {}
#[cfg(target_family = \"unix\")]
fn d() {}
#[cfg(all(target_os = \"linux\", target_env = \"gnu\"))]
fn e() {}
#[cfg(target_arch = \"x86_64\")]
fn f() {}
#[cfg(test)]
mod tests {
    #[cfg(unix)]
    fn g() {}
}
#[cfg(feature = \"windows\")]
fn windows() {}
";
    assert_eq!(
        found(&[(NEUTRAL, text)]),
        [1, 3, 4, 6, 8, 10, 14].map(|line| format!("{NEUTRAL}:{line} condition"))
    );
}

#[test]
fn an_operating_system_path_or_crate_outside_a_platform_file_is_a_fault() {
    let text = "\
use std::os::unix::fs::PermissionsExt;
use std::{io, os::fd::AsRawFd};
extern crate libc;
fn a() {
    let parent = std::os::unix::process::parent_id();
    unsafe { libc::kill(0, 0) };
    let _ = windows_sys::Win32::Foundation::CloseHandle;
    let _ = signal_hook::consts::SIGINT;
    let _ = ::nix::unistd::getpid();
    println!(\"{}\", libc::EIO);
    let _ = format!(\"std::os\");
    let _ = socket2::Socket::new;
}
";
    assert_eq!(
        found(&[(NEUTRAL, text)]),
        [
            "1 std-os", "2 std-os", "3 crate", "5 std-os", "6 crate", "7 crate", "8 crate",
            "9 crate", "10 crate",
        ]
        .map(|fault| format!("{NEUTRAL}:{fault}"))
    );
}

const INCLUDES: &str = "\
#[cfg(unix)]
#[path = \"seam.unix.rs\"]
mod unix;
#[cfg(target_os = \"linux\")]
#[path = \"seam.linux.rs\"]
mod linux;
#[cfg(target_os = \"macos\")]
#[path = \"seam.macos.rs\"]
mod macos;
#[cfg(windows)]
#[path = \"seam.windows.rs\"]
mod windows;
#[cfg(target_os = \"linux\")]
use linux as os;
#[cfg(target_os = \"macos\")]
use macos as os;
#[cfg(windows)]
use windows as os;
#[cfg(all(test, unix))]
#[path = \"seam.unix.tests.rs\"]
mod unix_tests;

pub fn call() -> u32 {
    os::call()
}
";

/// A seam laid out as decided: a neutral file and every platform file it
/// includes, each `platform` text.
fn seam(platform: &str) -> Vec<(String, String)> {
    let folder = "crates/climon2-platform/src";
    let mut files = vec![(format!("{folder}/seam.rs"), INCLUDES.to_owned())];
    for name in [
        "seam.unix",
        "seam.linux",
        "seam.macos",
        "seam.windows",
        "seam.unix.tests",
    ] {
        files.push((format!("{folder}/{name}.rs"), platform.to_owned()));
    }
    files
}

fn found_owned(files: &[(String, String)]) -> Vec<String> {
    let borrowed: Vec<(&str, &str)> = files
        .iter()
        .map(|(path, text)| (path.as_str(), text.as_str()))
        .collect();
    found(&borrowed)
}

#[test]
fn a_platform_file_holds_operating_system_code_and_no_condition() {
    let code = "\
use std::os::unix::fs::PermissionsExt;
#[cfg(target_env = \"gnu\")]
pub fn call() -> u32 { unsafe { libc::getpid() as u32 } }
";
    assert_eq!(found_owned(&seam(code)), NONE);
    let conditioned = format!("{code}#[cfg(target_os = \"macos\")]\nfn f() {{}}\n");
    let found = found_owned(&seam(&conditioned));
    assert_eq!(found.len(), 5);
    assert!(found.iter().all(|fault| fault.ends_with(":4 condition")));
}

#[test]
fn an_include_block_out_of_its_decided_shape_is_a_fault() {
    let folder = "crates/climon2-platform/src";
    for (line, include) in [
        (
            1,
            "#[cfg(any(target_os = \"macos\", target_os = \"linux\"))]\n#[path = \"seam.unix.rs\"]\nmod unix;\n",
        ),
        (1, "#[cfg(unix)]\n#[path = \"seam/unix.rs\"]\nmod unix;\n"),
        (1, "#[cfg(unix)]\n#[path = \"seam.unix.rs\"]\nmod native;\n"),
        (
            1,
            "#[cfg(unix)]\n#[path = \"seam.unix.rs\"]\npub mod unix;\n",
        ),
        (1, "#[path = \"seam.unix.rs\"]\n#[cfg(unix)]\nmod unix;\n"),
        (
            1,
            "#[cfg(target_os = \"linux\")]\n#[path = \"seam.unix.rs\"]\nmod unix;\n",
        ),
        (
            2,
            "mod inner {\n#[cfg(unix)]\n#[path = \"seam.unix.rs\"]\nmod unix;\n}\n",
        ),
        (
            1,
            "#[cfg(unix)]\nuse unix as native;\n#[path = \"seam.unix.rs\"]\nmod unix;\n",
        ),
        (1, "#[cfg(test)]\n#[path = \"seam.unix.rs\"]\nmod unix;\n"),
    ] {
        let files = [
            (format!("{folder}/seam.rs"), include.to_owned()),
            (format!("{folder}/seam.unix.rs"), String::new()),
        ];
        let found = found_owned(&files);
        assert!(
            found.contains(&format!("{folder}/seam.rs:{line} include")),
            "{include}: {found:?}"
        );
    }
}

#[test]
fn the_exception_module_is_public_and_reached_only_from_its_platform_files() {
    let folder = "crates/climon2-platform/src";
    let process = "#[cfg(unix)]\n#[path = \"process.unix.rs\"]\npub mod unix;\n";
    let reach = "\nuse crate::process::unix::Terminal;\n";
    let files = [
        (format!("{folder}/process.rs"), process.to_owned()),
        (format!("{folder}/process.unix.rs"), String::new()),
        (format!("{folder}/pty.unix.rs"), reach.to_owned()),
        (format!("{folder}/pty.linux.rs"), reach.to_owned()),
        (format!("{folder}/pty.windows.rs"), reach.to_owned()),
        (format!("{folder}/pty.rs"), reach.to_owned()),
    ];
    let found = found_owned(&files);
    assert!(found.contains(&format!("{folder}/pty.windows.rs:2 exception")));
    assert!(found.contains(&format!("{folder}/pty.rs:2 exception")));
    assert!(!found.iter().any(|fault| fault.contains("pty.unix.rs:2")));
    assert!(!found.iter().any(|fault| fault.contains("pty.linux.rs:2")));
    assert!(!found.iter().any(|fault| fault.contains("process.rs")));
    let elsewhere = "#[cfg(unix)]\n#[path = \"terminal.unix.rs\"]\npub mod unix;\n";
    let files = [
        (format!("{folder}/terminal.rs"), elsewhere.to_owned()),
        (format!("{folder}/terminal.unix.rs"), String::new()),
    ];
    assert_eq!(
        found_owned(&files),
        [format!("{folder}/terminal.rs:1 include")]
    );
}

#[test]
fn a_platform_file_is_included_exactly_once_from_its_neutral_or_platform_file() {
    let folder = "crates/climon2-platform/src";
    let lone = [(format!("{folder}/lone.windows.rs"), String::new())];
    assert_eq!(
        found_owned(&lone),
        [format!("{folder}/lone.windows.rs:1 included")]
    );
    let part = "#[path = \"seam.bridge.unix.rs\"]\nmod bridge;\n#[cfg(test)]\n#[path = \"seam.unix.tests.rs\"]\nmod tests;\n"
        .to_owned();
    let mut files = seam("");
    files[1].1 = part;
    files.push((format!("{folder}/seam.bridge.unix.rs"), String::new()));
    assert_eq!(
        found_owned(&files),
        [format!("{folder}/seam.unix.tests.rs:1 included")]
    );
    let other = "#[path = \"seam.bridge.unix.rs\"]\nmod bridge;\n";
    files.push((format!("{folder}/other.rs"), other.to_owned()));
    let found = found_owned(&files);
    assert!(found.contains(&format!("{folder}/seam.bridge.unix.rs:1 included")));
}

#[test]
fn a_neutral_file_re_exports_nothing_from_a_platform_module() {
    let text = "\
#[cfg(unix)]
#[path = \"seam.unix.rs\"]
mod unix;
#[cfg(unix)]
use unix as os;
#[cfg(unix)]
#[path = \"seam/unix.rs\"]
mod native;
pub use os::*;
pub(crate) use native::{Thing, Other};
pub use self::unix::Third;
use os::Private;
pub use crate::other::Neutral;
";
    let folder = "crates/climon2-platform/src";
    let files = [
        (format!("{folder}/seam.rs"), text.to_owned()),
        (format!("{folder}/seam.unix.rs"), String::new()),
        (format!("{folder}/seam/unix.rs"), String::new()),
    ];
    assert_eq!(
        found_owned(&files),
        [
            format!("{folder}/seam.rs:6 include"),
            format!("{folder}/seam.rs:9 re-export"),
            format!("{folder}/seam.rs:10 re-export"),
            format!("{folder}/seam.rs:11 re-export"),
        ]
    );
}

#[test]
fn a_platform_test_file_is_named_for_its_one_file_level_condition() {
    let tests = "crates/climon2-platform/tests";
    let files = [
        (format!("{tests}/pty_unix.rs"), "#![cfg(unix)]\nfn t() {}\n"),
        (
            format!("{tests}/pty_macos.rs"),
            "#![cfg(target_os = \"macos\")]\n",
        ),
        (format!("{tests}/seam_pty.rs"), "fn t() {}\n"),
        (format!("{tests}/pty_windows.rs"), "fn t() {}\n"),
        (format!("{tests}/pty_linux.rs"), "#![cfg(unix)]\n"),
        (format!("{tests}/hangup.rs"), "#![cfg(unix)]\n"),
        (
            format!("{tests}/seam_x.rs"),
            "fn t() {\n    #[cfg(windows)]\n    let x = 1;\n}\n",
        ),
        (
            format!("{tests}/x_unix.rs"),
            "#![cfg(unix)]\n#[cfg(target_os = \"linux\")]\nfn t() {}\n",
        ),
    ];
    let files: Vec<(String, String)> = files
        .into_iter()
        .map(|(path, text)| (path, text.to_owned()))
        .collect();
    assert_eq!(
        found_owned(&files),
        [
            format!("{tests}/hangup.rs:1 test-file"),
            format!("{tests}/pty_linux.rs:1 test-file"),
            format!("{tests}/pty_windows.rs:1 test-file"),
            format!("{tests}/seam_x.rs:2 test-file"),
            format!("{tests}/x_unix.rs:2 test-file"),
        ]
    );
}

#[test]
fn a_path_that_climbs_to_a_source_file_is_a_fault() {
    let folder = "crates/climon2-platform/src";
    let windows = format!("{folder}/handover/windows.rs");
    let climbs = "#[path = \"../handover.handles.windows.rs\"]\nmod handles;\n";
    let files = [
        (windows.clone(), climbs.to_owned()),
        (
            format!("{folder}/handover.handles.windows.rs"),
            String::new(),
        ),
    ];
    assert!(found_owned(&files).contains(&format!("{windows}:1 climb")));
    let sources = [Source {
        path: &windows,
        text: climbs,
    }];
    let said = faults(&sources)
        .iter()
        .find(|fault| fault.rule == rules::Rule::Climb)
        .expect("a climb fault")
        .to_string();
    assert!(
        said.contains(&format!(
            "as `{folder}/handover/handover.handles.windows.rs`"
        )),
        "{said}"
    );
    let conditional = "#[cfg_attr(test, path = \"../../other/src/x.rs\")]\nmod x;\n";
    let found = found(&[(NEUTRAL, conditional)]);
    assert!(found.contains(&format!("{NEUTRAL}:1 climb")), "{found:?}");
}

#[test]
fn a_path_beside_below_or_out_of_source_is_no_climb() {
    let neutral = "crates/climon2-monitor/src/lib.rs";
    for text in [
        "#[path = \"handover/handles.windows.rs\"]\nmod handles;\n",
        "#[path = \"./beside.rs\"]\nmod beside;\n",
        "#[cfg(test)]\n#[path = \"../tests/common/give_up.rs\"]\nmod give_up;\n",
        "mod tests {\n    #[path = \"../../climon2-link/tests/content/mod.rs\"]\n    mod content;\n}\n",
    ] {
        let found = found(&[(neutral, text)]);
        assert!(
            !found.iter().any(|fault| fault.ends_with(" climb")),
            "{text}: {found:?}"
        );
    }
}

#[test]
fn every_fault_says_where_its_code_goes() {
    let text = "#[cfg(unix)]\nfn a() { libc::getpid(); std::os::unix::process::parent_id(); }\n";
    let sources = [Source {
        path: NEUTRAL,
        text,
    }];
    for fault in faults(&sources) {
        let said = fault.to_string();
        assert!(said.starts_with(&format!("{NEUTRAL}:")), "{said}");
        assert!(said.contains("climon2-platform"), "{said}");
        assert!(said.contains(".rs`"), "{said}");
    }
}

fn fault(path: &str) -> Fault {
    Fault {
        path: path.to_owned(),
        line: 3,
        rule: rules::Rule::Condition,
        detail: "`cfg(unix)`".to_owned(),
    }
}

#[test]
fn a_count_above_the_baseline_fails_and_names_each_fault() {
    let found = [fault("a.rs"), fault("a.rs"), fault("b.rs")];
    let problems = ratchet(&found, "# a header\na.rs 1\nb.rs 1\n");
    assert_eq!(problems.len(), 1);
    assert!(problems[0].starts_with("a.rs: 2 faults, the baseline allows 1:\n  a.rs:3: "));
    assert!(problems[0].contains("platform-files.md"));
}

#[test]
fn a_file_the_baseline_does_not_name_may_have_no_fault() {
    let problems = ratchet(&[fault("new.rs")], "a.rs 1\n");
    assert_eq!(problems.len(), 2);
    assert!(problems[0].starts_with("a.rs: 0 faults, the baseline allows 1: lower"));
    assert!(problems[1].starts_with("new.rs: 1 faults, the baseline allows 0:"));
}

#[test]
fn the_baseline_allows_exactly_what_it_was_written_from_and_goes_when_empty() {
    let found = [fault("a.rs"), fault("b.rs"), fault("a.rs")];
    let written = baseline(&found).unwrap();
    assert!(written.starts_with(HEADER));
    assert!(written.ends_with("a.rs 2\nb.rs 1\n"));
    assert!(ratchet(&found, &written).is_empty());
    assert_eq!(baseline(&[]), None);
    assert!(ratchet(&[], "").is_empty());
}
