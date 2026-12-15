"""Schedule and report the rolling full mutation pass on main (#452).

- `schedule`: catch up from main's first-parent history, coalescing each due
  slice in a bot-owned issue. Give at most one slice to idle machines. No
  runner waits for a gate. The workflow serializes scheduling and reporting.
- `report`: reads each platform's log and status and puts its CRAP, SURVIVED
  and UNCOVERED findings, and any failure, timeout or missing log, into its
  slice's own comment on one open tracking issue. The first report with
  findings opens the issue, whose body is a fixed header. Each slice's comment
  is found by its hidden marker and only it is rewritten, so reports of
  different slices never touch the same text and need no concurrency group; a
  later report of the same slice replaces it. A slice or platform that did not
  run keeps its earlier result, with a dated note saying why it did not run
  this time. Findings add a short comment, so the owner is notified; a clean
  pass edits its slice's comment quietly.

Each outcome is printed and added to `$GITHUB_STEP_SUMMARY`.
"""

import argparse
import json
import os
import re
import subprocess
import sys
from collections import namedtuple
from pathlib import Path

SLICES = 10
LABELS = [str(index) for index in range(SLICES)]
SQUASH = re.compile(r"\(#\d+\)$")
BACKLOG = "Full mutation backlog"
GATE_RUNS = "repos/{repo}/actions/workflows/quality.yml/runs"
# The tracking issue: the one open issue the workflow's token opened with this title.
TITLE = "Full mutation pass findings"
BOT = "github-actions[bot]"
ISSUES = "repos/{repo}/issues?state=open&creator=github-actions%5Bbot%5D&per_page=100&page={page}"
COMMENTS = "repos/{repo}/issues/{number}/comments?per_page=100&page={page}"
PER_PAGE = 100
# Enough pages for 10,000 issues or comments; a search stops at the first short page.
PAGES = 100
PLATFORMS = (("linux", "Linux"), ("windows", "Windows"), ("macos", "macOS"))
CRAP_THRESHOLD = 5.0
MUTANT = re.compile(r"^(SURVIVED|UNCOVERED) +\S+:\d+ ")
# A slice's comment; it may lack its final newline once it has been edited in the browser.
SECTION = re.compile(r"<!-- slice (\w+) -->\n(.*?)<!-- end slice \1 -->(?:\n|\Z)", re.S)
PLATFORM = re.compile(r"<!-- platform (\w+) -->\n(.*?)<!-- end platform \1 -->(?:\n|\Z)", re.S)
# The dated note of why a slice or platform did not run; the next note replaces it.
NOTE = re.compile(r"\A> (Skipped|Did not run) on .*\n\n?")
HEADER = (
    "Each squash-merge to main queues one slice of the shipped files. The scheduler "
    "runs due slices on the latest main (docs/for-humans/quality-runners.md).\n\n"
    "Each slice has one comment below, headed **Slice k of 10**, which holds its latest "
    "pass's findings and is rewritten by its next pass. Other comments only announce new "
    "findings. Close this issue once every slice's comment is clean.\n"
)
# GitHub refuses a comment over 65,536 characters; each slice's comment is its own.
SECTION_LIMIT = 60000
# What a platform's status file says before its pass records an exit status.
SETUP_FAILED = "setup-failed"
STARTED = "started"


# What a report knows of its run: the platforms' logs, the run's link, CLIMON2_OWN_RUNNERS,
# today's date and the commit.
Run = namedtuple("Run", "logs url own date sha")


class ApiError(Exception):
    pass


def due(before, head):
    """Merge n requests n mod 10. If history was replaced, reconstruct from scratch."""
    history = subprocess.check_output(
        ["git", "log", "--first-parent", "--reverse", "--format=%H %s", head],
        encoding="utf-8", errors="replace",
    )
    count = 0
    labels = []
    for row in history.splitlines():
        sha, _, subject = row.partition(" ")
        if SQUASH.search(subject.strip()):
            count += 1
            labels.append(str(count % SLICES))
        if sha == before:
            labels.clear()
    return labels


def named(slices):
    """`slices` in words, such as "slice 3" or "slices 0 to 9"."""
    if len(slices) == 1:
        return f"slice {slices[0]}"
    if slices == LABELS:
        return f"slices 0 to {SLICES - 1}"
    return "slices " + ", ".join(slices)


def gh_api(method, path, body=None):
    """The JSON GitHub returns for `method path`, through `gh api`."""
    command = ["gh", "api", "--method", method, path]
    if body is not None:
        command += ["--input", "-"]
    try:
        result = subprocess.run(
            command,
            input=None if body is None else json.dumps(body),
            capture_output=True,
            text=True,
            timeout=60,
            check=False,
        )
    except (OSError, subprocess.SubprocessError) as error:
        raise ApiError(f"gh api {path}: {error}") from error
    if result.returncode != 0:
        raise ApiError(f"gh api {path}: exit {result.returncode}: {result.stderr.strip()}")
    try:
        return json.loads(result.stdout or "{}")
    except ValueError as error:
        raise ApiError(f"gh api {path}: {error}") from error


def fixture_api(file, record):
    """For tests: answers GETs from a JSON file mapping each path to its response, and
    appends every other call to `record` as one JSON line."""
    with open(file, encoding="utf-8") as handle:
        responses = json.load(handle)

    def api(method, path, body=None):
        if method != "GET":
            with open(record, "a", encoding="utf-8") as handle:
                handle.write(json.dumps({"method": method, "path": path, "body": body}) + "\n")
            return {"html_url": f"https://github.com/{path}", "number": 1, "id": 1}
        if path not in responses:
            raise ApiError(f"no response for {path}")
        return responses[path]

    return api


def read_backlog(issue):
    if not issue:
        return "", []
    state = json.loads(issue["body"].split("```json", 1)[1].split("```", 1)[0])
    head, pending = state["head"], state["pending"]
    if (
        not re.fullmatch("[0-9a-f]{40}", head)
        or not isinstance(pending, list)
        or any(key not in LABELS for key in pending)
        or len(set(pending)) != len(pending)
    ):
        raise ValueError("Invalid full mutation backlog; not dispatching a slice")
    return head, pending


def save_backlog(repo, api, issue, head, pending):
    state = json.dumps({"head": head, "pending": pending})
    body = (
        "The rolling mutation scheduler owns this queue. Leave it open. "
        "Findings go in the separate findings issue.\n\n"
        f"```json\n{state}\n```"
    )
    if not issue:
        api("POST", f"repos/{repo}/issues", {"title": BACKLOG, "body": body})
    elif issue["body"].replace("\r\n", "\n") != body:
        api("PATCH", f"repos/{repo}/issues/{issue['number']}", {"body": body})


def busy(repo, api, head):
    # Filter on GitHub: a still active gate can be older than the latest 100 runs.
    runs = GATE_RUNS.format(repo=repo)
    query = f"event=push&branch=main&head_sha={head}&per_page=1"
    if not api("GET", f"{runs}?{query}")["total_count"]:
        return "main's Quality run has not appeared"
    for state in ("requested", "waiting", "pending", "queued", "in_progress"):
        if api("GET", f"{runs}?status={state}&per_page=1")["total_count"]:
            return f"Quality is {state}"
    return ""


def schedule(repo, api, requested, own):
    head = subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip()
    issue = tracking_issue(repo, api, BACKLOG)
    before, pending = read_backlog(issue)
    manual = LABELS if requested == "all" else [requested] if requested else []
    pending = list(dict.fromkeys(manual + pending + due(before, head)))
    selected = ""
    reason = "no slice due"
    if pending:
        reason = "no enabled machines"
        if any(key in own.lower() for key, _ in PLATFORMS):
            try:
                reason = busy(repo, api, head)
            except (ApiError, KeyError, TypeError) as error:
                reason = f"cannot verify idle gates: {error}"
            if not reason:
                # A cancelled or failed slice keeps its turn, behind the other slices.
                selected = pending.pop(0)
                pending.append(selected)
                reason = f"dispatching slice {selected}"
    save_backlog(repo, api, issue, head, pending)
    append("GITHUB_OUTPUT", f"slice={selected}\nsha={head}\n")
    return f"Full mutation: {reason}. Pending: {','.join(pending) or 'none'}."


def crap_findings(lines):
    """The CRAP report's rows over the threshold."""
    findings = []
    in_table = False
    for line in lines:
        if line.startswith("Function ") and line.rstrip().endswith("CRAP"):
            in_table = True
        elif in_table and not line.strip():
            in_table = False
        elif in_table and not line.startswith("---"):
            try:
                score = float(line.split()[-1])
            except (ValueError, IndexError):
                continue
            if score > CRAP_THRESHOLD:
                findings.append("CRAP " + " ".join(line.split()))
    return findings


def platform_result(folder):
    """(status, findings) from a platform's log and status files. The status is an exit
    status, SETUP_FAILED, or STARTED when the pass never recorded its end."""
    log = folder / "gate.log"
    lines = (
        log.read_text(encoding="utf-8", errors="replace").splitlines() if log.is_file() else []
    )
    findings = crap_findings(lines) + [line.rstrip() for line in lines if MUTANT.match(line)]
    status_file = folder / "status"
    status = status_file.read_text(encoding="utf-8").strip() if status_file.is_file() else ""
    return status or STARTED, findings


def listed(findings, run_url, room):
    """The findings in a text block of at most about `room` characters."""
    shown = []
    used = 0
    for finding in findings:
        if used + len(finding) + 1 > room:
            break
        shown.append(finding)
        used += len(finding) + 1
    text = "```text\n" + "\n".join(shown) + "\n```\n"
    if len(shown) < len(findings):
        text += f"\nAnd {len(findings) - len(shown)} more in {run_url}.\n"
    return text


def blocks(pattern, text):
    """Each block `pattern` finds in `text`, by its key, with its content."""
    return {match.group(1): match.group(2) for match in pattern.finditer(text or "")}


def kept(old, note, fallback):
    """`note` first, then an earlier block's content without its earlier note, or
    `fallback` when there is none. The note always comes first, so the next replaces it."""
    return f"{note}\n\n{NOTE.sub('', old) if old is not None else fallback}"


def platform_block(key, text):
    return f"<!-- platform {key} -->\n{text}<!-- end platform {key} -->\n"


def enabled(key, run):
    """Whether CLIMON2_OWN_RUNNERS lists platform `key`, as the workflow's contains() does."""
    return key in run.own.lower()


def platform_text(key, name, label, run):
    """(a platform's new content or None to keep its old one with a note, the note,
    whether it needs the owner's attention)."""
    folder = run.logs / f"full-run-{key}-{label}"
    if not folder.is_dir():
        if not enabled(key, run):
            return None, f"> Did not run on {run.date}: it is not in CLIMON2_OWN_RUNNERS.", False
        return None, f"> Did not run on {run.date}: its job left no log ({run.url}).", True
    status, findings = platform_result(folder)
    if status == SETUP_FAILED:
        outcome = "its set-up failed"
    elif status == STARTED:
        outcome = "no exit status: the slice timed out or was cancelled"
    else:
        outcome = f"exit {status}"
    room = SECTION_LIMIT // len(PLATFORMS) - 200
    if findings:
        head = f"### {name}: {len(findings)} findings, {outcome}\n\n"
        return head + listed(findings, run.url, room), None, True
    if status != "0":
        return f"### {name}: no findings, {outcome}\n\nSee the run's log.\n", None, True
    return f"### {name}: no findings\n", None, False


def section(old, label, gates, run):
    """(slice `label`'s new section content, whether it needs the owner's attention).
    `old` is its earlier content, or None."""
    if gates != "idle":
        why = "gates were busy" if gates == "busy" else "a job that waits for the gates failed"
        note = f"> Skipped on {run.date}: {why} ({run.url})."
        return kept(old, note, f"## Slice {label} of {SLICES}\n"), gates == "failed"
    parts = [f"## Slice {label} of {SLICES}, at {run.sha}\n\n{run.url}\n"]
    earlier = blocks(PLATFORM, old)
    attention = False
    for key, name in PLATFORMS:
        text, note, needs = platform_text(key, name, label, run)
        attention = attention or needs
        if text is None:
            text = kept(earlier.get(key), note, f"### {name}\n")
        parts.append(platform_block(key, text))
    return "\n".join(parts), attention


def paged(api, template, **fields):
    """Every item of a listing GitHub pages, page by page until a short page."""
    for page in range(1, PAGES + 1):
        items = api("GET", template.format(page=page, **fields))
        yield from items
        if len(items) < PER_PAGE:
            return


def tracking_issue(repo, api, title=TITLE):
    """The named open issue, from every page of the bot's open issues, or None."""
    for issue in paged(api, ISSUES, repo=repo):
        if (
            issue.get("title") == title
            and (issue.get("user") or {}).get("login") == BOT
            and "pull_request" not in issue
        ):
            return issue
    return None


def slice_comments(repo, api, number):
    """Each slice's comment on issue `number`, by its label, with its section content. A
    comment edited in the browser comes back with CRLF line ends, which would hide its
    section from the pattern."""
    found = {}
    for comment in paged(api, COMMENTS, repo=repo, number=number):
        if (comment.get("user") or {}).get("login") != BOT:
            continue
        body = (comment.get("body") or "").replace("\r\n", "\n")
        for label, content in blocks(SECTION, body).items():
            found.setdefault(label, (comment, content))
    return found


def comment_body(label, content):
    return f"<!-- slice {label} -->\n{content}<!-- end slice {label} -->\n"


def finished(folder):
    log = folder / "gate.log"
    status = folder / "status"
    return (
        log.is_file() and log.stat().st_size > 0
        and status.is_file() and status.read_text(encoding="utf-8").strip() == "0"
    )


def retire(repo, api, slices, run):
    """A green workflow alone isn't proof: every enabled machine must have finished."""
    machines = [key for key, _ in PLATFORMS if enabled(key, run)]
    if not machines:
        return
    issue = tracking_issue(repo, api, BACKLOG)
    head, pending = read_backlog(issue)
    if head != run.sha:
        return
    done = {
        label for label in slices
        if all(finished(run.logs / f"full-run-{key}-{label}") for key in machines)
    }
    if done.intersection(pending):
        save_backlog(repo, api, issue, head, [key for key in pending if key not in done])


def report(repo, api, slices, gates, run):
    """What the report did with the tracking issue."""
    try:
        issue = tracking_issue(repo, api)
        comments = slice_comments(repo, api, issue["number"]) if issue else {}
        failure = None
    except (ApiError, KeyError, TypeError, AttributeError) as error:
        issue, comments, failure = None, {}, error
    new = {}
    noted = []
    for label in slices:
        old = comments[label][1] if label in comments else None
        new[label], attention = section(old, label, gates, run)
        if attention:
            noted.append(label)
    name = named(slices)
    if gates == "busy":
        lead = f"{name} skipped: gates were busy"
    elif gates == "failed":
        lead = f"{name} skipped: a job that waits for the gates failed"
    elif not any(enabled(key, run) for key, _ in PLATFORMS):
        lead = f"no pass of {name} ran: CLIMON2_OWN_RUNNERS lists no machine"
    elif noted:
        lead = f"findings in {named(noted)}"
    else:
        lead = f"no findings in {name}"
    try:
        if failure:
            raise ApiError(failure)
        if not issue and not noted:
            if gates == "idle":
                retire(repo, api, slices, run)
            return lead
        opened = not issue
        if opened:
            issue = api("POST", f"repos/{repo}/issues", {"title": TITLE, "body": HEADER})
        for label in slices:
            # A clean pass clears the slice's old findings, so its comment keeps only open ones.
            body = {"body": comment_body(label, new[label])}
            if label in comments:
                api("PATCH", f"repos/{repo}/issues/comments/{comments[label][0]['id']}", body)
            else:
                api("POST", f"repos/{repo}/issues/{issue['number']}/comments", body)
        if noted and not opened:
            # Editing a comment notifies no one, so findings say so in a new one.
            api(
                "POST",
                f"repos/{repo}/issues/{issue['number']}/comments",
                {"body": f"{lead[0].upper()}{lead[1:]}: {run.url}"},
            )
        if gates == "idle":
            retire(repo, api, slices, run)
        return f"{lead}; {issue['html_url']} is {'opened' if opened else 'updated'}"
    except (ApiError, KeyError, TypeError, AttributeError) as error:
        return f"{lead}, but could not update the tracking issue: {error}"


def append(variable, text):
    path = os.environ.get(variable)
    if path:
        with open(path, "a", encoding="utf-8") as handle:
            handle.write(text)


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    commands = parser.add_subparsers(dest="command", required=True)
    for name in ("schedule", "report"):
        command = commands.add_parser(name)
        command.add_argument("--repo", required=True)
        command.add_argument("--own-runners", default="")
        command.add_argument("--fixtures", help="answer API calls from this JSON file (tests)")
        command.add_argument("--record", help="append API writes to this file (tests)")
    commands.choices["schedule"].add_argument("--requested", default="", choices=["", "all", *LABELS])
    report_command = commands.choices["report"]
    report_command.add_argument("--slices", required=True, type=json.loads)
    report_command.add_argument("--gates", default="idle", choices=("idle", "busy", "failed"))
    report_command.add_argument("--date", required=True)
    report_command.add_argument("--logs", required=True, type=Path)
    report_command.add_argument("--run-url", required=True)
    report_command.add_argument("--sha", required=True)
    args = parser.parse_args()

    api = fixture_api(args.fixtures, args.record) if args.fixtures else gh_api
    if args.command == "schedule":
        message = schedule(args.repo, api, args.requested, args.own_runners)
    else:
        slices = [label for label in args.slices if label in LABELS]
        if not slices:
            parser.error(f"--slices names no slice: {args.slices!r}")
        run = Run(args.logs, args.run_url, args.own_runners, args.date, args.sha)
        message = report(args.repo, api, slices, args.gates, run)
        message = message[0].upper() + message[1:] + "."
    print(message)
    append("GITHUB_STEP_SUMMARY", f"- {message}\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
