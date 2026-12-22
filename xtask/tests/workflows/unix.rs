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
/// bottle and built GHC from source there (#1128). Linux keeps apt.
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
                    .any(|line| line.contains("tools/apt-install.sh clang libclang-dev shellcheck"))
                    == (*name != "quality"),
                "{file} {name}: Linux keeps apt"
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

/// Pull requests run on arm64 only. Release qualification still proves Intel (#1133).
#[test]
fn pull_request_checks_run_macos_on_arm64_only() {
    let check = workflow("check.yml");
    assert!(!check.contains("macos-15-intel"), "check.yml names Intel");
    let tests = job(&check, "macos");
    assert!(
        tests
            .iter()
            .any(|line| line.contains(r#"'["macos-15", "ubuntu-24.04"]'"#)),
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
