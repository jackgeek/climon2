//! Platform files, known by their suffix (ADR 0003): which runner owns each, which systems
//! compile it, and which of its mutants no test reaches (#1613, #1624).

use std::{collections::BTreeSet, path::Path};

/// A platform-file suffix: the runner that scores and mutates its files (#1613 point 5,
/// #1586: Linux owns `.unix.rs`) and the systems that compile them.
struct Suffix {
    suffix: &'static str,
    owner: &'static str,
    compiled_on: &'static [&'static str],
}

const SUFFIXES: &[Suffix] = &[
    Suffix {
        suffix: ".unix.rs",
        owner: "linux",
        compiled_on: &["linux", "macos"],
    },
    Suffix {
        suffix: ".linux.rs",
        owner: "linux",
        compiled_on: &["linux"],
    },
    Suffix {
        suffix: ".macos.rs",
        owner: "macos",
        compiled_on: &["macos"],
    },
    Suffix {
        suffix: ".windows.rs",
        owner: "windows",
        compiled_on: &["windows"],
    },
];

fn suffix(path: &Path) -> Option<&'static Suffix> {
    let name = path.to_string_lossy();
    SUFFIXES.iter().find(|suffix| name.ends_with(suffix.suffix))
}

/// Whether `path` is a platform file: it carries one of the four suffixes.
pub(crate) fn is_platform_file(path: &Path) -> bool {
    suffix(path).is_some()
}

/// The runner whose own source the platform file `path` is, or None for any other file.
pub(crate) fn owner(path: &Path) -> Option<&'static str> {
    suffix(path).map(|suffix| suffix.owner)
}

/// Whether the system `os` compiles the platform file `path`; None for any other file.
pub(crate) fn compiled_on(path: &Path, os: &str) -> Option<bool> {
    suffix(path).map(|suffix| suffix.compiled_on.contains(&os))
}

/// One mutation site of a mutator scan.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Site {
    pub(crate) line: usize,
    /// The site as the mutator's run log names an uncovered one: `path:line description`.
    pub(crate) text: String,
    /// The scan, given coverage, marked it as on a line no test reaches.
    pub(crate) uncovered: bool,
}

/// The sites of `sites` that no test reaches, on `lines` when given, as `UNCOVERED` lines of
/// the mutator's run log. A file absent from the coverage report (`reported` false) has no
/// site any test reaches, as the mutator counts it.
pub(crate) fn uncovered(
    sites: &[Site],
    lines: Option<&BTreeSet<usize>>,
    reported: bool,
) -> Vec<String> {
    sites
        .iter()
        .filter(|site| site.uncovered || !reported)
        .filter(|site| lines.is_none_or(|lines| lines.contains(&site.line)))
        .map(|site| format!("UNCOVERED {}", site.text))
        .collect()
}

/// The files an LCOV `report` names, relative to `root` where they are below it.
pub(crate) fn reported_files(root: &Path, report: &str) -> BTreeSet<std::path::PathBuf> {
    report
        .lines()
        .filter_map(|line| line.strip_prefix("SF:"))
        .map(|file| {
            let path = Path::new(file);
            path.strip_prefix(root).unwrap_or(path).to_path_buf()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_suffix_names_its_owner_and_the_systems_that_compile_it() {
        for (path, owner_os, compiled) in [
            ("a/b.unix.rs", "linux", ["linux", "macos"].as_slice()),
            ("a/b.linux.rs", "linux", &["linux"]),
            ("a/b.macos.rs", "macos", &["macos"]),
            ("a/b.windows.rs", "windows", &["windows"]),
        ] {
            let path = Path::new(path);
            assert!(is_platform_file(path));
            assert_eq!(owner(path), Some(owner_os), "{path:?}");
            for os in ["linux", "macos", "windows"] {
                assert_eq!(
                    compiled_on(path, os),
                    Some(compiled.contains(&os)),
                    "{path:?} {os}"
                );
            }
        }
        for neutral in ["a/b.rs", "a/linux.rs", "a/b.unix.tests.rs.txt", "a/unix.rs"] {
            let path = Path::new(neutral);
            assert!(!is_platform_file(path), "{neutral}");
            assert_eq!(owner(path), None);
            assert_eq!(compiled_on(path, "linux"), None);
        }
    }

    fn site(line: usize, uncovered: bool) -> Site {
        Site {
            line,
            text: format!("a.linux.rs:{line} + -> -"),
            uncovered,
        }
    }

    #[test]
    fn uncovered_names_the_unreached_sites_on_the_selected_lines() {
        let sites = [site(1, false), site(3, true), site(5, true)];
        assert_eq!(
            uncovered(&sites, None, true),
            [
                "UNCOVERED a.linux.rs:3 + -> -",
                "UNCOVERED a.linux.rs:5 + -> -"
            ]
        );
        let lines = BTreeSet::from([1, 3]);
        assert_eq!(
            uncovered(&sites, Some(&lines), true),
            ["UNCOVERED a.linux.rs:3 + -> -"]
        );
    }

    #[test]
    fn a_file_the_report_leaves_out_has_every_site_uncovered() {
        let sites = [site(1, false), site(3, false)];
        assert_eq!(uncovered(&sites, None, false).len(), 2);
    }

    #[test]
    fn the_report_names_its_files_relative_to_the_workspace() {
        let report = "TN:\nSF:/w/crates/a.linux.rs\nDA:1,1\nend_of_record\nSF:other/b.rs\n";
        assert_eq!(
            reported_files(Path::new("/w"), report),
            BTreeSet::from(["crates/a.linux.rs".into(), "other/b.rs".into()])
        );
    }
}
