"""Say whether the daily release-timing run has anything to time (#1940).

Release timing runs once a day on main (owner decision, 2026-12-22;
docs/for-humans/quality-runners.md, "Release timing"). A day on which main
did not change runs nothing: this prints `due=false` when a daily or manual
run of `release-timing.yml` already timed this commit, passing or failing,
and `due=true` otherwise, for `$GITHUB_OUTPUT`. A run that was cancelled or
is still going timed nothing. A look-up that fails prints `due=true`: any
doubt runs the suite.

Run with `python3 tools/release-timing-due.py --repo OWNER/NAME --commit SHA
--run-id ID`, where ID is the asking run, which is not its own earlier run.
"""

import argparse
import sys

from ci_github import ApiError, fixture_api, gh_api

RUNS = "repos/{repo}/actions/workflows/release-timing.yml/runs?head_sha={commit}&per_page=100"


def timed(run, args):
    return (
        run["id"] != args.run_id
        and run["head_sha"] == args.commit
        and run["event"] in ("schedule", "workflow_dispatch")
        and run["status"] == "completed"
        and run["conclusion"] in ("success", "failure")
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repo", required=True)
    parser.add_argument("--commit", required=True)
    parser.add_argument("--run-id", type=int, required=True)
    parser.add_argument("--fixtures")
    parser.add_argument("--record")
    args = parser.parse_args()
    api = fixture_api(args.fixtures, args.record) if args.fixtures else gh_api
    try:
        runs = api("GET", RUNS.format(repo=args.repo, commit=args.commit))["workflow_runs"]
        earlier = [run["id"] for run in runs if timed(run, args)]
    except (ApiError, KeyError, TypeError) as error:
        print(f"Could not read the earlier runs, so the suite runs: {error}", file=sys.stderr)
        earlier = []
    if earlier:
        print(f"Run {earlier[0]} already timed {args.commit}.", file=sys.stderr)
    print(f"due={'false' if earlier else 'true'}")


if __name__ == "__main__":
    main()
