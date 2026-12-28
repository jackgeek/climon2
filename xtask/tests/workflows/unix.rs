use super::{condition, job, workflow};
use std::{fs, path::Path};

/// The repository file at `path`, relative to the workspace root.
fn repo_file(path: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(path);
    fs::read_to_string(path)
        .expect("read repository file")
        .replace("\r\n", "\n")
}

/// macOS takes ShellCheck from its pinned official release archive, checked
/// against the pinned SHA-256, never from Homebrew: Homebrew has no Intel
/// bottle and built GHC from source there (#1128). Linux uses the
/// runner image's.
#[test]
fn macos_installs_the_pinned_shellcheck_and_checks_its_hash() {
    for (file, jobs) in [
        ("check.yml", &["macos", "quality"][..]),
        ("release.yml", &["qualify"][..]),
    ] {
        let text = workflow(file);
        assert!(!text.contains("brew install shellcheck"), "{file}");
        for name in jobs {
            let lines = job(&text, name);
            let step = lines
                .iter()
                .position(|line| line.trim() == "uses: ./.github/actions/shellcheck")
                .unwrap_or_else(|| panic!("{file} {name}: no pinned ShellCheck step"));
            assert!(
                lines[..step]
                    .iter()
                    .any(|line| line.contains("tools/apt-install.sh clang shellcheck"))
                    == (*name != "quality"),
                "{file} {name}: Linux uses the image's"
            );
        }
    }

    let pin = repo_file("pins/shellcheck.txt");
    let fields: Vec<Vec<&str>> = pin
        .lines()
        .filter(|line| !line.starts_with('#') && !line.trim().is_empty())
        .map(|line| line.split_whitespace().collect())
        .collect();
    assert_eq!(fields[0][0], "version");
    for (row, arch) in fields[1..].iter().zip(["darwin.x86_64", "darwin.aarch64"]) {
        assert_eq!(row[0], arch);
        assert_eq!(row[1].len(), 64, "{arch}: a SHA-256 in hex");
        assert!(
            row[1]
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        );
    }
    assert_eq!(fields.len(), 3, "{pin}");

    let action = repo_file(".github/actions/shellcheck/action.yml");
    for needle in [
        "pins/shellcheck.txt",
        "https://github.com/koalaman/shellcheck/releases/download/v$version/$name",
        "shasum -a 256 \"$dir/$name\"",
        "if [[ \"$actual\" != \"$sha256\" ]]; then",
        "echo \"$bin\" >> \"$GITHUB_PATH\"",
    ] {
        assert!(action.contains(needle), "action lacks {needle}");
    }
    let verify = action.find("if [[ \"$actual\" != \"$sha256\" ]]").unwrap();
    let extract = action.find("tar -xJf").expect("extracts the archive");
    assert!(
        verify < extract,
        "the hash is checked before the archive is opened"
    );
}

/// The tests of the coordinator's scripts run on the Linux leg, all of them,
/// with no token that could reach GitHub (#2205).
#[test]
fn linux_runs_every_test_of_the_merge_loops_scripts() {
    let check = workflow("check.yml");
    let lines = job(&check, "macos");
    let step = lines
        .iter()
        .position(|line| line.trim() == "- name: Test the merge loop's scripts")
        .expect("the step");
    assert_eq!(
        lines[step + 1..step + 3],
        [
            "        if: runner.os == 'Linux'",
            "        run: for test in tools/agents/tests/*-test.sh; do bash \"$test\" || exit 1; done",
        ]
    );
    assert!(!lines.iter().any(|line| line.contains("GH_TOKEN")));
}

#[test]
fn each_unix_archive_needs_only_its_own_artifact() {
    let check = workflow("check.yml");
    for (os, runner, platform) in [
        ("linux", "ubuntu-24.04", "linux-x86_64-gnu"),
        ("macos", "macos-15", "macos-universal"),
    ] {
        let dist = job(&check, &format!("{os}-dist"));
        let archive = job(&check, &format!("{os}-archive"));
        let needs = if os == "linux" {
            "    needs: [archive-scope, linux-dist]"
        } else {
            // macOS's final archive also asks for the macOS tier (#1662).
            "    needs: [platforms, archive-scope, macos-dist]"
        };
        assert!(archive.contains(&needs), "{archive:#?}");
        // The macOS jobs ask for the machine of the run's attempt (#1914),
        // which is `macos-15` unless the Platforms job lists another.
        let runner = if os == "linux" {
            runner.to_owned()
        } else {
            format!(
                "${{{{ fromJSON(needs.platforms.outputs.macos_runners || '[]')[github.run_attempt] || '{runner}' }}}}"
            )
        };
        for lines in [&dist, &archive] {
            assert!(lines.contains(&format!("    runs-on: {runner}").as_str()));
        }
        assert!(dist.contains(&format!("      PLATFORM: {platform}").as_str()));
        assert!(dist.contains(&format!("    env: &{os}-artifact").as_str()));
        assert!(archive.contains(&format!("    env: *{os}-artifact").as_str()));
        for (lines, stage) in [(dist, "dist"), (archive, "archive")] {
            let anchor = if os == "linux" { '&' } else { '*' };
            assert!(lines.contains(&format!("    steps: {anchor}unix-{stage}").as_str()));
        }
    }
    for name in ["linux-dist", "linux-archive"] {
        assert!(job(&check, name).contains(&"          name: release-dist-${{ env.PLATFORM }}"));
    }
    assert!(job(&check, "macos-dist").contains(&"    if: needs.platforms.outputs.macos != 'off'"));
}

/// Pull requests ask for arm64 first, and release qualification proves Intel
/// (#1133). check.yml itself names no machine but `macos-15`: the others a
/// later attempt asks for are the Platforms job's to list (#1914,
/// `xtask/tests/check_platforms.rs`).
#[test]
fn check_yml_names_no_macos_machine_but_macos_15() {
    let check = workflow("check.yml");
    for line in check
        .lines()
        .filter(|line| !line.trim_start().starts_with('#'))
    {
        for other in ["macos-15-intel", "macos-26", "macos-14", "macos-latest"] {
            assert!(!line.contains(other), "check.yml names {other}: {line}");
        }
    }
    let tests = job(&check, "macos");
    assert!(
        tests
            .iter()
            .any(|line| line.contains(r#"format('["{0}", "ubuntu-24.04"]', "#)),
        "{tests:#?}"
    );
}

/// The hosted Apple-silicon macOS-only CRAP and mutation job runs for
/// release qualification only: release.yml calls check.yml with
/// `mutate_all`. Pull requests and pushes qualify macOS-only source on the
/// owner's MacBook (quality.yml), so they do not wait on hosted macOS
/// capacity for it.
#[test]
fn the_hosted_macos_quality_job_runs_for_release_qualification_only() {
    let check = workflow("check.yml");
    assert!(
        condition(&job(&check, "quality")).ends_with(" && inputs.mutate_all == true"),
        "{:#?}",
        job(&check, "quality")
    );
    let quality = workflow("quality.yml");
    assert!(
        quality.contains("    name: macOS-only CRAP and mutation / own hardware"),
        "the MacBook gate still qualifies macOS-only source"
    );
    let release = workflow("release.yml");
    assert!(
        release.contains(
            "    uses: ./.github/workflows/check.yml\n    with:\n      mutate_all: true\n"
        )
    );
}

/// #1914: Homebrew has no ready-made bash for Intel Macs and built it from
/// source in every job there. A hosted Intel Mac instead builds the GNU bash
/// pinned in `pins/bash.txt` from its official source archive, checked
/// against the pinned SHA-256 before it is opened, and keeps the program in
/// the Actions cache. An installed bash 5 is used first, so a machine of the
/// owner's builds nothing. In check.yml the step has a time limit.
#[test]
fn a_hosted_intel_mac_builds_the_pinned_bash_once_and_checks_its_hash() {
    let pin = repo_file("pins/bash.txt");
    let fields: Vec<Vec<&str>> = pin
        .lines()
        .filter(|line| !line.starts_with('#') && !line.trim().is_empty())
        .map(|line| line.split_whitespace().collect())
        .collect();
    assert_eq!(fields.len(), 2, "{pin}");
    assert_eq!(fields[0][0], "version");
    assert!(fields[0][1].starts_with("5."), "bash 5.x: {pin}");
    assert_eq!(fields[1][0], "source");
    assert_eq!(fields[1][1].len(), 64, "a SHA-256 in hex");
    assert!(
        fields[1][1]
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    );

    let action = repo_file(".github/actions/controlled-bash/action.yml");
    let only_hosted_intel = "if: steps.installed.outputs.path == '' && runner.arch == 'X64' && runner.environment == 'github-hosted'";
    for needle in [
        "for candidate in /opt/homebrew/bin/bash /usr/local/bin/bash; do",
        "pins/bash.txt",
        "uses: actions/cache@v4",
        "path: ${{ runner.temp }}/climon2-bash",
        "key: bash-${{ hashFiles('pins/bash.txt') }}-${{ runner.os }}-${{ runner.arch }}",
        "if [[ \"$actual\" != \"$sha256\" ]]; then",
        "\"GNU bash, version 5.\"*) ;;",
        "echo \"CLIMON2_TEST_BASH=$bash_path\" >> \"$GITHUB_ENV\"",
    ] {
        assert!(action.contains(needle), "action lacks {needle}");
    }
    // Both the cache and the build are for a hosted Intel Mac with no bash 5.
    assert_eq!(action.matches(only_hosted_intel).count(), 2, "{action}");
    let order = |needle: &str| {
        action
            .find(needle)
            .unwrap_or_else(|| panic!("action lacks {needle}"))
    };
    assert!(order("id: installed") < order("id: pinned"));
    assert!(order("if [[ \"$actual\" != \"$sha256\" ]]") < order("tar -xzf"));
    assert!(order("tar -xzf") < order("brew install bash"));

    let check = workflow("check.yml");
    let lines: Vec<_> = check.lines().collect();
    let uses: Vec<_> = lines
        .iter()
        .enumerate()
        .filter(|(_, line)| line.trim() == "- uses: ./.github/actions/controlled-bash")
        .collect();
    assert_eq!(uses.len(), 4);
    for (at, _) in uses {
        assert_eq!(lines[at + 1].trim(), "timeout-minutes: 15");
    }
}

/// The step that builds the pinned bash, run with stand-in tools (#2050).
#[cfg(unix)]
mod pinned_bash {
    use super::repo_file;
    use std::fs;

    /// What the step that builds the pinned bash did with stand-in tools.
    struct BashBuild {
        succeeded: bool,
        output: String,
        /// The addresses it asked for the source, in order.
        asked: Vec<String>,
        built: bool,
    }

    /// Runs the step of the `controlled-bash` action that builds the pinned bash.
    /// The hosts in `silent` never answer, and every other gives a file whose
    /// hash is `given`.
    fn build_pinned_bash(silent: &str, given: char) -> BashBuild {
        use std::os::unix::fs::PermissionsExt;
        let action = repo_file(".github/actions/controlled-bash/action.yml");
        let (_, step) = action
            .split_once("- name: Build the pinned bash for hosted Intel macOS\n")
            .unwrap();
        let (_, script) = step.split_once("run: |\n").unwrap();
        let (script, _) = script.split_once("\n    - name:").unwrap();

        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        for folder in ["tools", "pins", "runner"] {
            fs::create_dir(root.join(folder)).unwrap();
        }
        let pin = format!("version 5.9\nsource {}\n", "a".repeat(64));
        fs::write(root.join("pins/bash.txt"), pin).unwrap();
        for (tool, text) in [
            (
                "curl",
                r#"for last; do :; done
echo "$last" >> "$ROOT/asked"
for host in $SILENT; do case "$last" in "$host"/*) exit 28 ;; esac; done
while [ "$1" != -o ]; do shift; done
printf %s "$GIVEN" > "$2""#,
            ),
            // The stand-in for a file's hash is what the file holds.
            ("shasum", r#"echo "$(cat "$3")  $3""#),
            (
                "tar",
                r#"mkdir "$4/bash-5.9"
printf '#!/bin/sh\n' > "$4/bash-5.9/configure"
chmod +x "$4/bash-5.9/configure""#,
            ),
            ("sysctl", "echo 1"),
            ("make", "echo built > bash"),
        ] {
            let path = root.join("tools").join(tool);
            fs::write(&path, format!("#!/bin/sh\n{text}\n")).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        }
        let path = std::env::var("PATH").unwrap();
        let run = std::process::Command::new("bash")
            .args(["-c", script])
            .env("PATH", format!("{}:{path}", root.join("tools").display()))
            .env("ROOT", root)
            .env("SILENT", silent)
            .env("GIVEN", given.to_string().repeat(64))
            .env("GITHUB_WORKSPACE", root)
            .env("RUNNER_TEMP", root.join("runner"))
            .output()
            .unwrap();
        let asked = fs::read_to_string(root.join("asked")).unwrap_or_default();
        BashBuild {
            succeeded: run.status.success(),
            output: [run.stdout, run.stderr]
                .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
                .concat(),
            asked: asked.lines().map(str::to_owned).collect(),
            built: root.join("runner/climon2-bash/bin/bash").exists(),
        }
    }

    /// #2050: a host that does not answer costs the job nothing but the next
    /// host's download.
    #[test]
    fn the_pinned_bash_comes_from_a_mirror_when_gnus_host_does_not_answer() {
        let gnu = "https://ftp.gnu.org/gnu/bash/bash-5.9.tar.gz";
        let run = build_pinned_bash("", 'a');
        assert!(run.succeeded && run.built, "{}", run.output);
        assert_eq!(run.asked, [gnu]);

        let run = build_pinned_bash("https://ftp.gnu.org https://ftpmirror.gnu.org", 'a');
        assert!(run.succeeded && run.built, "{}", run.output);
        let mirrors = [
            gnu,
            "https://ftpmirror.gnu.org/bash/bash-5.9.tar.gz",
            "https://mirrors.kernel.org/gnu/bash/bash-5.9.tar.gz",
        ];
        assert_eq!(run.asked, mirrors);

        let run = build_pinned_bash("https:/", 'a');
        assert!(!run.succeeded && !run.built, "{}", run.output);
        assert!(run.output.contains("::error::no host gave bash-5.9.tar.gz"));
        assert_eq!(run.asked, mirrors);
    }

    /// The pinned hash judges the file, a mirror's as well as GNU's own.
    #[test]
    fn a_bash_source_with_another_hash_is_never_built() {
        for silent in ["", "https://ftp.gnu.org"] {
            let run = build_pinned_bash(silent, 'b');
            assert!(!run.succeeded && !run.built, "{}", run.output);
            assert!(run.output.contains("pins/bash.txt pins"), "{}", run.output);
        }
    }
}
