"""Publish climon2/merge-ready for an open PR's exact head against current main."""

import argparse
from datetime import datetime, timedelta, timezone
import json
import re
import sys

from affected import affected
from ci_github import ApiError, fixture_api, gh_api
from quality_paths import gates_for, needs_checks, required_gates

CONTEXT = "climon2/merge-ready"
CHECK = {"context": CONTEXT, "integration_id": 15368}  # GitHub Actions on github.com


def candidate(api, repo, sha):
    pulls = api("GET", f"repos/{repo}/commits/{sha}/pulls?per_page=100")
    matches = [
        pr for pr in pulls
        if pr["state"] == "open" and pr["base"]["ref"] == "main" and pr["head"]["sha"] == sha
    ]
    if len(matches) > 1 or len(pulls) == 100:
        raise ValueError("Cannot identify a unique main PR for this head")
    return matches[0] if matches else None


def latest(runs, workflow, pr, repo):
    def matches(run):
        if (
            run["path"] != f".github/workflows/{workflow}.yml"
            or run["head_sha"] != pr["head"]["sha"]
            or run["head_branch"] != pr["head"]["ref"]
        ):
            return False
        if workflow == "quality":
            return (
                run["event"] in ("push", "workflow_dispatch")
                and run["head_repository"]["full_name"] == repo
                and pr["head"]["repo"]["full_name"] == repo
            )
        return run["event"] == "pull_request" and any(
            link["number"] == pr["number"] and link["head"]["sha"] == pr["head"]["sha"]
            and link["base"]["ref"] == "main" and link["base"]["sha"] == pr["base"]["sha"]
            for link in run["pull_requests"]
        )

    return max(filter(matches, runs), key=lambda run: run["id"], default=None)


def success(pr):
    return f"PR #{pr['number']} passed against main {pr['base']['sha']}"


def changed_paths(api, root, pr, comparison):
    files = comparison["files"]
    # Compare truncates at 300. Never infer that a later file is irrelevant.
    if len(files) >= 300:
        path = f"{root}/pulls/{pr['number']}"
        current = api("GET", path)
        count = current["changed_files"]
        if current["head"]["sha"] != pr["head"]["sha"] or count > 3000:
            raise ValueError("Cannot verify the complete change list for this head")
        files = []
        for page in range(1, (count + 99) // 100 + 1):
            files.extend(api("GET", f"{path}/files?per_page=100&page={page}"))
        if len(files) != count:
            raise ValueError("Incomplete file list")
    return {item[key] for item in files for key in ("filename", "previous_filename") if key in item}


def opted_out(jobs, scope, step):
    """Whether the scope job ran its opt-out step: a skip alone is no proof."""
    return any(
        item["name"] == step and item["conclusion"] == "success"
        for item in jobs.get(scope, {}).get("steps", [])
    )


# macOS's jobs that run on every pull request, and those that run when its change
# affects macOS (#1612 points 6 and 9, #1662).
MACOS_ALWAYS = ["Release artifact / macos-universal", "Smoke / macos-15"]
MACOS_AFFECTED = ["Platform / macos-15", "Scenarios / macos-15"]


def hosted_checks(args, jobs, paths):
    required = [
        "Platforms", "ubuntu-24.04 / bash 5", "Platform-neutral / ubuntu-24.04",
        "Platform-neutral / windows-latest", "Windows scope", "Archive scope",
        "Windows dist / windows-2025",
        "Release artifact / linux-x86_64-gnu", *MACOS_ALWAYS,
    ]
    # The same rule the Platforms job asks (tools/affected.py), here over the
    # pull request's changed paths.
    if "macos" in affected(paths):
        required.extend(MACOS_AFFECTED)
    # Only a change to packaging, a tag or a release runs the archive jobs
    # (#1794). Accept their skip only from the Archive scope's opt-out.
    archives = not opted_out(jobs, "Archive scope", "Archive scope excludes the archive jobs")
    if archives:
        required.append("Final archive / ubuntu-24.04 / bash 5")
    # Even with the switch off, xtask can force Windows testing. Accept only
    # an explicit opt-out from the scope job, never a skipped test by itself.
    excluded = args.windows_tests == "off" and opted_out(
        jobs, "Windows scope", "Windows scope excludes runtime tests"
    )
    if not excluded:
        required.append("Windows test / windows-2025")
        if archives:
            required.append("Windows archive / windows-2025")
        if args.windows_quality == "on":
            required.append("Windows-only CRAP and mutation / windows-2025")
    return required


def verdict(api, args, pr):
    root = f"repos/{args.repo}"
    comparison = api("GET", f"{root}/compare/main...{args.head}?per_page=1")
    if comparison["status"] != "ahead" or comparison["base_commit"]["sha"] != pr["base"]["sha"]:
        return "failure", "Update this branch from main and push again"
    paths = changed_paths(api, root, pr, comparison)
    required = {"docs": ["Human-read document tree"]}
    if needs_checks(paths):
        required["check"] = []
    gates = gates_for(paths)
    if gates:
        required["quality"] = [
            "Select the gates and the changed-source mutation base",
            *required_gates(args.own_runners, gates),
        ]
    response = api("GET", f"{root}/actions/runs?head_sha={args.head}&per_page=100")
    runs = response["workflow_runs"]
    if response.get("total_count", len(runs)) > len(runs):
        raise ValueError("Incomplete workflow run list")
    pending = []
    for workflow, names in required.items():
        run = latest(runs, workflow, pr, args.repo)
        if not run or run["status"] != "completed":
            pending.append(workflow)
            continue
        if run["conclusion"] != "success":
            return "failure", f"{workflow}: {run['conclusion']}"
        url = f"{root}/actions/runs/{run['id']}/jobs?filter=latest&per_page=100"
        jobs = {job["name"]: job for job in api("GET", url)["jobs"]}
        if workflow == "check":
            names = hosted_checks(args, jobs, paths)
        for name in names:
            job = jobs.get(name)
            if not job or job["status"] != "completed" or job["conclusion"] != "success":
                return "failure", f"Missing or unsuccessful: {name}"
    if pending:
        return "pending", "Waiting for " + ", ".join(pending)
    return "success", success(pr)


def publish(api, args):
    try:
        pr = candidate(api, args.repo, args.head)
        if not pr:
            print("No open main PR for this head.")
            return
        state, description = verdict(api, args, pr)
    except (ApiError, KeyError, TypeError, ValueError) as error:
        print(error, file=sys.stderr)
        state, description = "error", "Could not verify CI results; see the reporter log"
    print(f"{args.head}: {state}: {description}")
    api("POST", f"repos/{args.repo}/statuses/{args.head}", {
        "context": CONTEXT, "state": state, "description": description[:140],
        "target_url": f"https://github.com/{args.repo}/actions/runs/{args.run_id}",
    })
    if state == "error":
        raise SystemExit(1)


def verified_status(api, args):
    root = f"repos/{args.repo}"
    pr = api("GET", f"{root}/pulls/{args.pr}")
    if pr["state"] != "open" or pr["base"]["ref"] != "main":
        raise ValueError("Not an open PR into main")
    head = pr["head"]["sha"]
    if args.head and head != args.head:
        print("PR head changed during qualification")
        return None
    # The statuses endpoint returns newest first. Never search past a newer
    # failure or pending update to find an older green result.
    statuses = api("GET", f"{root}/commits/{head}/statuses?per_page=100")
    status = next((s for s in statuses if s["context"] == CONTEXT), None)
    if not status or status["state"] == "pending":
        print(f"Waiting for {CONTEXT} on {head}")
        return None
    if (
        status["state"] != "success"
        or status["creator"]["login"] != "github-actions[bot]"
        or status["description"] != success(pr)
    ):
        raise ValueError(f"{CONTEXT} missing a trusted pass for this PR and current main")
    return status


def strict(rules):
    return any(
        rule["type"] == "required_status_checks"
        and rule["parameters"]["strict_required_status_checks_policy"]
        and CHECK in rule["parameters"]["required_status_checks"]
        for rule in rules
    )


def activate(api, args, status, now):
    """Create an additive, main-only ruleset after a real successful rollout."""
    root = f"repos/{args.repo}"
    if strict(api("GET", f"{root}/rules/branches/main")):
        print(f"{CONTEXT} is already required on current main.")
        return
    issued = datetime.fromisoformat(status["created_at"].replace("Z", "+00:00"))
    if not timedelta() <= now - issued < timedelta(days=7):
        raise ValueError("GitHub needs a successful status from the last seven days")
    prefix = f"https://github.com/{args.repo}/actions/runs/"
    url = status["target_url"] or ""
    if not url.startswith(prefix) or not url[len(prefix):].isdigit():
        raise ValueError("Missing publisher run URL")
    publisher = api("GET", f"{root}/actions/runs/{url[len(prefix):]}")
    if (
        publisher["path"] != ".github/workflows/merge-ready.yml"
        or publisher["head_branch"] != "main"
        or publisher["event"] != "workflow_run"
        or publisher["conclusion"] != "success"
    ):
        raise ValueError("The status must come from a successful reporter run on main")
    rule = {
        "type": "required_status_checks",
        "parameters": {"strict_required_status_checks_policy": True, "required_status_checks": [CHECK]},
    }
    settings = {
        "name": "Require climon2 merge readiness", "target": "branch", "enforcement": "active",
        "conditions": {"ref_name": {"include": ["refs/heads/main"], "exclude": []}},
        "rules": [rule],
    }
    if not args.apply:
        print(json.dumps(settings, indent=2))
        print("Preview only. Add --apply to create this ruleset.")
        return
    created = api("POST", f"{root}/rulesets", settings)
    saved = api("GET", f"{root}/rulesets/{created['id']}")
    if (
        saved["enforcement"] != "active" or saved["target"] != "branch"
        or saved["conditions"] != settings["conditions"] or not strict(saved["rules"])
    ):
        raise ValueError(f"Check ruleset {created['id']}: GitHub returned unexpected settings")
    print(f"Verified strict {CONTEXT} on main in ruleset {created['id']}.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    for name in ("publish", "verify", "activate"):
        command = commands.add_parser(name)
        command.add_argument("--repo", required=True)
        if name != "activate":
            command.add_argument("--head", required=True)
        if name != "publish":
            command.add_argument("--pr", type=int, required=True)
        command.add_argument("--fixtures")
        command.add_argument("--record")
    publisher = commands.choices["publish"]
    publisher.add_argument("--run-id", type=int, required=True)
    publisher.add_argument("--own-runners", default="")
    publisher.add_argument("--windows-tests", default="")
    publisher.add_argument("--windows-quality", default="")
    activation = commands.choices["activate"]
    activation.set_defaults(head=None)
    activation.add_argument("--apply", action="store_true", help="create and verify the ruleset")
    args = parser.parse_args()
    if args.head is not None and not re.fullmatch("[0-9a-f]{40}", args.head):
        parser.error("--head must name a commit SHA")
    api = fixture_api(args.fixtures, args.record) if args.fixtures else gh_api
    if args.command == "publish":
        publish(api, args)
    else:
        status = verified_status(api, args)
        if not status:
            return 3
        if args.command == "activate":
            activate(api, args, status, datetime.now(timezone.utc))
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (ApiError, ValueError, KeyError, TypeError) as error:
        sys.exit(f"{CONTEXT}: {error}")
