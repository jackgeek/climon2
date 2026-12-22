//! Which test runs judge a mutant, chosen by its file (#1612 point 13, #1623).

use std::path::Path;

/// What judges a mutant of a file.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Judge {
    /// A platform file: the `climon2-platform` package's tests only, on every system.
    Platform,
    /// A listed launcher or installer file on macOS or Windows: that package's own tests
    /// and the system's smoke test.
    OwnAndSmoke(&'static str),
    /// Any other file: the suite, as the gate has always run it.
    Suite,
}

/// The packages whose listed files keep their layout and get a choice of their own.
const OWN_AND_SMOKE: &[&str] = &["climon2-launcher", "climon2-install"];

/// The systems whose switch (#1662, #1663) has landed: on them a launcher or installer
/// mutant runs its package's tests and the smoke test, which exists from the switch on.
/// Each switch adds its system here, and its smoke test to [`smoke_runs`].
const SWITCHED: &[&str] = &["macos", "windows"];

/// Whether `path` is a launcher or installer file, which keeps its own package's tests.
pub(crate) fn keeps_own_tests(path: &Path) -> bool {
    OWN_AND_SMOKE
        .iter()
        .any(|package| path.starts_with(Path::new("crates").join(package)))
}

/// What judges a mutant of `path`, a workspace-relative source, on the system `os`.
/// During the move a file known only by the registry keeps the suite (#1616 point 5).
pub(crate) fn judge(path: &Path, os: &str) -> Judge {
    if crate::platform_file::is_platform_file(path) {
        return Judge::Platform;
    }
    if os == "linux" || crate::quality::native_source_os(path) != Some(os) {
        return Judge::Suite;
    }
    OWN_AND_SMOKE
        .iter()
        .find(|package| path.starts_with(Path::new("crates").join(package)))
        .map_or(Judge::Suite, |package| Judge::OwnAndSmoke(package))
}

/// The `cargo test` runs that judge a mutant of `path` on `os` once the systems in
/// `switched` have switched, or None where its mutants keep the suite.
fn runs(path: &Path, os: &str, switched: &[&str]) -> Option<Vec<Vec<String>>> {
    let owned = |runs: &[&[&str]]| {
        runs.iter()
            .map(|run| run.iter().map(|&argument| argument.to_owned()).collect())
            .collect()
    };
    match judge(path, os) {
        Judge::Platform => Some(owned(&[&["-p", "climon2-platform"]])),
        Judge::OwnAndSmoke(package) if switched.contains(&os) => {
            let mut runs = owned(needed_builds(package));
            runs.extend(owned(&[&["-p", package]]));
            runs.extend(smoke_runs(os));
            Some(runs)
        }
        _ => None,
    }
}

/// The test builds that a run of `package`'s tests alone needs first, as `cargo test`
/// argument lists. The installer's Unix tests install the launcher's own `c2` from the
/// same build (`sibling_payload_runs_real_installed_launcher_with_literal_arguments` in
/// `crates/climon2-install/tests/install.rs`), and a run of the installer alone does not
/// build it. Every run of the gate's suite comes after these builds, and a launcher or
/// installer mutant's own runs make them first.
pub(crate) fn needed_builds(package: &str) -> &'static [&'static [&'static str]] {
    match package {
        "climon2-install" => &[&["-p", "climon2-launcher", "--no-run"]],
        _ => &[],
    }
}

/// The `cargo test` runs of the smoke test of `os`, as a mutant runs it: in the test
/// build, not on an archive. macOS's is in the end-to-end crate, which installs the
/// programs of the whole workspace's test build, so that build comes first: a build of
/// the crate alone makes none of them, or makes them without their test hooks (#1556).
/// Windows's is the CLI's, which lays out the launcher, the daemon, the client and its
/// library, the monitor and the relay from the same build. The whole workspace does not
/// build on Windows, so each of those comes from a test build of its own package, as the
/// Windows test job builds them, before the smoke test.
fn smoke_runs(os: &str) -> Vec<Vec<String>> {
    let test = format!("smoke_{os}");
    let runs = if os == "macos" {
        vec![
            vec!["--workspace", "--no-run"],
            vec!["-p", "climon2-e2e", "--test", &test],
        ]
    } else {
        vec![
            vec!["-p", "climon2-daemon", "--test", "windows", "--no-run"],
            vec![
                "-p",
                "climon2-client",
                "--test",
                "library_windows",
                "--no-run",
            ],
            vec![
                "-p",
                "climon2-launcher",
                "-p",
                "climon2-monitor-tui",
                "-p",
                "climon2-relay",
                "--no-run",
            ],
            vec!["-p", "climon2-cli", "--test", &test],
        ]
    };
    runs.into_iter()
        .map(|run| run.into_iter().map(str::to_owned).collect())
        .collect()
}

/// What `tools/test-mutation.py` is told in `CLIMON2_MUTATION_RUNS`: each of `paths` that
/// has runs of its own, with them, as a JSON object; None where none has.
fn told<'a>(
    paths: impl IntoIterator<Item = &'a Path>,
    os: &str,
    switched: &[&str],
) -> Option<String> {
    let chosen: std::collections::BTreeMap<_, _> = paths
        .into_iter()
        .filter_map(|path| Some((slashed(path), runs(path, os, switched)?)))
        .collect();
    (!chosen.is_empty()).then(|| serde_json::to_string(&chosen).expect("the runs serialize"))
}

/// `path` with `/` between its parts on every system, as the worker names its source.
fn slashed(path: &Path) -> String {
    let parts: Vec<_> = path
        .components()
        .map(|part| part.as_os_str().to_string_lossy())
        .collect();
    parts.join("/")
}

/// [`told`] for the mutants of `paths` on this system.
pub(crate) fn told_here<'a>(paths: impl IntoIterator<Item = &'a Path>) -> Option<String> {
    told(paths, std::env::consts::OS, SWITCHED)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLATFORM: &[&[&str]] = &[&["-p", "climon2-platform"]];

    fn chosen(path: &str, os: &str, switched: &[&str]) -> Option<Vec<Vec<String>>> {
        runs(Path::new(path), os, switched)
    }

    fn owned(runs: &[&[&str]]) -> Option<Vec<Vec<String>>> {
        Some(
            runs.iter()
                .map(|run| run.iter().map(|&argument| argument.to_owned()).collect())
                .collect(),
        )
    }

    #[test]
    fn a_suffixed_file_of_each_suffix_runs_the_platform_package_alone_on_every_system() {
        for suffix in ["unix", "linux", "macos", "windows"] {
            let path = format!("crates/climon2-platform/src/host_name.{suffix}.rs");
            assert_eq!(judge(Path::new(&path), "linux"), Judge::Platform, "{path}");
            for os in ["linux", "macos", "windows"] {
                assert_eq!(chosen(&path, os, &[]), owned(PLATFORM), "{path} on {os}");
            }
        }
    }

    /// During the move a file still listed in the registry keeps today's runs.
    #[test]
    fn a_file_known_only_by_the_registry_keeps_the_suite() {
        let path = "crates/climon2-daemon/src/pty/windows.rs";
        assert_eq!(judge(Path::new(path), "windows"), Judge::Suite);
        assert_eq!(chosen(path, "windows", &["macos", "windows"]), None);
    }

    #[test]
    fn a_neutral_file_keeps_the_suite() {
        for path in [
            "crates/climon2-platform/src/host_name.rs",
            "crates/climon2-cli/src/main.rs",
            // A suffix-like word that is not the suffix.
            "crates/climon2-core/src/windows.rs",
            "crates/climon2-core/src/unix_time.rs",
        ] {
            assert_eq!(judge(Path::new(path), "macos"), Judge::Suite, "{path}");
            assert_eq!(chosen(path, "macos", &["macos"]), None, "{path}");
        }
    }

    /// A listed launcher or installer file is judged by its own package's tests and the
    /// smoke test, once its system has switched: until then the smoke test does not exist
    /// and the file keeps today's runs.
    #[test]
    fn a_launcher_or_installer_file_runs_its_package_and_the_smoke_test_once_switched() {
        let launcher = "crates/climon2-launcher/src/handoff/windows.rs";
        assert_eq!(
            judge(Path::new(launcher), "windows"),
            Judge::OwnAndSmoke("climon2-launcher")
        );
        assert_eq!(chosen(launcher, "windows", &["macos"]), None);
        assert_eq!(
            chosen(launcher, "windows", &["windows"]),
            owned(&[
                &["-p", "climon2-launcher"],
                &["-p", "climon2-daemon", "--test", "windows", "--no-run"],
                &[
                    "-p",
                    "climon2-client",
                    "--test",
                    "library_windows",
                    "--no-run"
                ],
                &[
                    "-p",
                    "climon2-launcher",
                    "-p",
                    "climon2-monitor-tui",
                    "-p",
                    "climon2-relay",
                    "--no-run",
                ],
                &["-p", "climon2-cli", "--test", "smoke_windows"],
            ])
        );
        let installer = "crates/climon2-install/src/platform/macos.rs";
        assert_eq!(
            judge(Path::new(installer), "macos"),
            Judge::OwnAndSmoke("climon2-install")
        );
        assert_eq!(chosen(installer, "macos", &[]), None);
        assert_eq!(
            chosen(installer, "macos", &["macos"]),
            owned(&[
                &["-p", "climon2-launcher", "--no-run"],
                &["-p", "climon2-install"],
                &["--workspace", "--no-run"],
                &["-p", "climon2-e2e", "--test", "smoke_macos"],
            ])
        );
    }

    /// The installer's Unix tests install the launcher's own `c2` from the same build, so
    /// an installer mutant's runs build the launcher before its own tests, on each system
    /// that has switched; the launcher's tests need no other package's build.
    #[test]
    fn an_installer_mutant_builds_the_launcher_before_its_own_tests() {
        assert_eq!(
            needed_builds("climon2-install"),
            [&["-p", "climon2-launcher", "--no-run"][..]]
        );
        assert!(needed_builds("climon2-launcher").is_empty());
        assert!(needed_builds("climon2-platform").is_empty());
        for (os, path) in [
            ("macos", "crates/climon2-install/src/platform/macos.rs"),
            ("windows", "crates/climon2-install/src/windows.rs"),
        ] {
            let runs = chosen(path, os, SWITCHED).unwrap();
            let own = runs
                .iter()
                .position(|run| run == &["-p", "climon2-install"])
                .unwrap();
            assert_eq!(
                runs[..own],
                owned(needed_builds("climon2-install")).unwrap(),
                "{path} on {os}"
            );
        }
    }

    /// #1662, #1663: macOS and Windows have switched, so on each system's list its
    /// installer and launcher files run their package's tests and that system's smoke test.
    #[test]
    fn macos_and_windows_have_switched() {
        assert_eq!(SWITCHED, ["macos", "windows"]);
        let installer = Path::new("crates/climon2-install/src/platform/macos.rs");
        let macos = told([installer], "macos", SWITCHED).unwrap();
        assert!(
            macos.contains(r#"["-p","climon2-e2e","--test","smoke_macos"]"#),
            "{macos}"
        );
        let launcher = Path::new("crates/climon2-launcher/src/handoff/windows.rs");
        let windows = told([launcher], "windows", SWITCHED).unwrap();
        assert!(
            windows.contains(r#"["-p","climon2-launcher"],"#)
                && windows.ends_with(r#"["-p","climon2-cli","--test","smoke_windows"]]}"#),
            "{windows}"
        );
    }

    /// On Linux, and for a file not in the registry, a launcher or installer file is
    /// judged by the whole workspace.
    #[test]
    fn a_launcher_or_installer_file_keeps_the_suite_on_linux_or_unlisted() {
        let linux = "crates/climon2-install/src/platform/linux.rs";
        assert_eq!(judge(Path::new(linux), "linux"), Judge::Suite);
        assert_eq!(chosen(linux, "linux", &["linux"]), None);
        let neutral = "crates/climon2-launcher/src/main.rs";
        assert_eq!(judge(Path::new(neutral), "windows"), Judge::Suite);
        assert_eq!(chosen(neutral, "windows", &["windows"]), None);
    }

    /// The workers learn the chosen runs of only the files that have them, keyed by path;
    /// with none, they are told nothing and keep today's runs.
    #[test]
    fn the_workers_are_told_the_runs_of_only_the_files_that_have_them() {
        let paths = [
            Path::new("crates/climon2-cli/src/main.rs"),
            Path::new("crates/climon2-platform/src/host_name.linux.rs"),
        ];
        assert_eq!(
            told(paths, "linux", &[]),
            Some(
                r#"{"crates/climon2-platform/src/host_name.linux.rs":[["-p","climon2-platform"]]}"#
                    .to_owned()
            )
        );
        assert_eq!(told([paths[0]], "linux", &[]), None);
    }
}
