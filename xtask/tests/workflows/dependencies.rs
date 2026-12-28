//! The dependency check (dependencies.yml), code scanning (codeql.yml) and the
//! website's test (pages.yml).

use super::{job, triggers, workflow};
use std::{fs, path::Path};

/// The `paths:` list under the trigger `event`.
fn paths<'a>(text: &'a str, event: &str) -> Vec<&'a str> {
    let block = text
        .split(&format!("\n  {event}:\n"))
        .nth(1)
        .unwrap_or_else(|| panic!("no {event} trigger"));
    block
        .split("    paths:\n")
        .nth(1)
        .unwrap_or_else(|| panic!("{event} has no paths"))
        .lines()
        .map_while(|line| line.strip_prefix("      - "))
        .map(|line| line.trim_matches('"'))
        .collect()
}

/// A pull request runs cargo-deny exactly when merge-ready waits for it: the
/// workflow's paths filter is quality_paths.py's DEPENDENCY_FILES and every
/// Cargo.toml, so the two cannot drift apart.
#[test]
fn the_dependency_check_runs_for_the_files_merge_ready_waits_on() {
    let script =
        fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../tools/quality_paths.py"))
            .unwrap()
            .replace("\r\n", "\n");
    let tuple = script
        .split("DEPENDENCY_FILES = (")
        .nth(1)
        .and_then(|rest| rest.split(')').next())
        .expect("DEPENDENCY_FILES in quality_paths.py");
    let mut expected = vec!["**/Cargo.toml"];
    expected.extend(tuple.split(", ").map(|file| file.trim_matches('"')));
    assert!(script.contains(r#"path.rsplit("/", 1)[-1] == "Cargo.toml""#));
    let text = workflow("dependencies.yml");
    for event in ["push", "pull_request"] {
        assert_eq!(paths(&text, event), expected, "{event}");
    }
    let merge_ready = workflow("merge-ready.yml");
    assert!(merge_ready.contains("    workflows: [Checks, Dependencies, Docs, Pages, Quality]"));
}

/// #2463: the website is what Checks leaves out, last, and what Pages runs for, beside
/// its own workflow. `quality_paths.py` names the same files (`merge_ready.rs`).
#[test]
fn checks_leave_out_the_website_that_pages_tests() {
    let website = ["site/**", "tools/test-pages.py"];
    let (checks, pages) = (workflow("check.yml"), workflow("pages.yml"));
    let own = ".github/workflows/pages.yml";
    for event in ["push", "pull_request"] {
        let checked = paths(&checks, event);
        for path in website {
            let left_out = checked
                .iter()
                .position(|line| line[..] == format!("!{path}"));
            let all = checked.iter().position(|line| *line == "**");
            assert!(all < left_out, "{event}: {path}");
        }
        assert_eq!(paths(&pages, event), [website[0], website[1], own]);
    }
    assert!(job(&pages, "test").contains(&"    name: Static site"));
}

/// A new advisory can name a crate already in Cargo.lock, so main is checked
/// on a schedule too; a draft runs nothing until it is ready (#1733).
#[test]
fn the_dependency_check_runs_daily_and_skips_drafts() {
    let text = workflow("dependencies.yml");
    assert_eq!(
        triggers(&text),
        ["push", "pull_request", "schedule", "workflow_dispatch"]
    );
    assert!(text.contains("    types: [opened, synchronize, reopened, ready_for_review]"));
    assert!(text.contains("    - cron: \"17 6 * * *\""));
    let deny = job(&text, "cargo-deny");
    assert!(deny.contains(
        &"    if: github.event_name != 'pull_request' || !github.event.pull_request.draft"
    ));
    assert!(deny.contains(&"      - uses: EmbarkStudios/cargo-deny-action@v2"));
}

/// Code scanning covers every language the repository's own source is in,
/// on main and weekly, never on pull requests. Rust runs on each platform,
/// because a scan without a build reads only its runner's cfg.
#[test]
fn code_scanning_covers_rust_on_every_platform_python_and_the_workflows() {
    let text = workflow("codeql.yml");
    assert_eq!(triggers(&text), ["push", "schedule", "workflow_dispatch"]);
    let analyze = job(&text, "analyze");
    for leg in [
        "          - { language: rust, runner: ubuntu-24.04, platform: linux }",
        "          - { language: rust, runner: windows-2025, platform: windows }",
        "          - { language: rust, runner: macos-15, platform: macos }",
        "          - { language: python, runner: ubuntu-24.04, platform: linux }",
        "          - { language: actions, runner: ubuntu-24.04, platform: linux }",
        "    runs-on: ${{ matrix.runner }}",
        "          category: /language:${{ matrix.language }}/${{ matrix.platform }}",
    ] {
        assert!(analyze.contains(&leg), "{leg}");
    }
    assert!(analyze.contains(&"      security-events: write"));
}
