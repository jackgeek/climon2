//! #1794 (owner decision, 2026-12-21): the three archive jobs run only when a
//! change touches packaging, and always on a tag or a release call. The
//! Archive scope job states the rule once; the release artifact and Windows
//! dist jobs keep running on every run.
use super::{job, workflow};

const ARCHIVES: [&str; 3] = ["linux-archive", "macos-archive", "windows-archive"];

fn condition<'a>(lines: &[&'a str]) -> &'a str {
    lines
        .iter()
        .find_map(|line| line.strip_prefix("    if: "))
        .unwrap_or_else(|| panic!("no condition: {lines:#?}"))
}

#[test]
fn the_archive_scope_asks_the_packaging_list_unless_a_tag_or_release_runs_them() {
    let check = workflow("check.yml");
    let scope = job(&check, "archive-scope");
    for line in [
        "    name: Archive scope",
        "    needs: platforms",
        "      test: ${{ steps.scope.outputs.test }}",
        "      REF_TYPE: ${{ github.ref_type }}",
        "      RELEASE: ${{ inputs.mutate_all || false }}",
        "      BASE: ${{ github.event.pull_request.base.sha || github.event.before }}",
        "        if: env.REF_TYPE != 'tag' && env.RELEASE != 'true'",
        "          fetch-depth: 0",
        "          if [[ \"$REF_TYPE\" == tag || \"$RELEASE\" == true ]]; then",
        "            echo test=true >> \"$GITHUB_OUTPUT\"",
        "            answer=$(python3 tools/archive_scope.py \"$BASE\")",
        "            echo \"test=${answer#archives=}\" >> \"$GITHUB_OUTPUT\"",
        "      - name: Archive scope excludes the archive jobs",
        "        if: steps.scope.outputs.test == 'false'",
    ] {
        assert!(scope.contains(&line), "{line}: {scope:#?}");
    }
    // The scope runs on every run that runs the Linux jobs: all but a
    // feature branch's push, which has no archive job (#1940).
    let conditions: Vec<_> = scope
        .iter()
        .filter(|line| line.starts_with("    if:"))
        .collect();
    assert_eq!(
        conditions,
        [&"    if: needs.platforms.outputs.linux != 'off'"],
        "{scope:#?}"
    );
}

#[test]
fn every_archive_job_waits_for_the_archive_scope_and_skips_with_it() {
    let check = workflow("check.yml");
    for name in ARCHIVES {
        let lines = job(&check, name);
        let needs = lines
            .iter()
            .find_map(|line| line.strip_prefix("    needs: "))
            .unwrap_or_default();
        assert!(needs.contains("archive-scope"), "{name}: {needs}");
        assert!(
            condition(&lines).starts_with("needs.archive-scope.outputs.test == 'true'"),
            "{name}: {}",
            condition(&lines)
        );
    }
    assert_eq!(
        condition(&job(&check, "windows-archive")),
        "needs.archive-scope.outputs.test == 'true' && (needs.platforms.outputs.windows == 'platform' || needs.platforms.outputs.windows == 'full')"
    );
    assert_eq!(
        condition(&job(&check, "macos-archive")),
        "needs.archive-scope.outputs.test == 'true' && needs.platforms.outputs.macos == 'full'"
    );
    // The artifacts are built on every run: Windows test smoke-tests the zip.
    for name in ["linux-dist", "macos-dist", "windows-dist", "windows-test"] {
        assert!(
            !job(&check, name).join("\n").contains("archive-scope"),
            "{name}"
        );
    }
}

/// A release calls the checks with `mutate_all` from a tag push: either
/// alone makes the scope run every archive job.
#[test]
fn a_release_runs_every_archive_job() {
    let release = workflow("release.yml");
    assert!(
        release.contains(
            "    uses: ./.github/workflows/check.yml\n    with:\n      mutate_all: true\n"
        )
    );
    assert!(release.contains("  push:\n    tags: [\"v*\"]\n"));
}
