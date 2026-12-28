"""Select own-hardware gates before asking for the machines."""

import re
import subprocess
import sys

from affected import REGISTRY, affected, mutates

GATES = (
    ("linux", "Linux CRAP and mutation / own hardware"),
    ("windows", "Windows-only CRAP and mutation / own hardware"),
    ("macos", "macOS-only CRAP and mutation / own hardware"),
)

# The Markdown read by tests, included again after !**/*.md in check.yml.
TESTED_MARKDOWN = re.compile(
    r"(docs/for-humans/protocol/.*|docs/for-humans/guide/(commands|configuration)"
    r"|docs/for-humans/behaviour/monitor(-link)?/acceptance|docs/for-humans/windows/qualification"
    r"|crates/[^/]+/README|AGENTS)\.md"
)


PAGES_WORKFLOW = ".github/workflows/pages.yml"


def website(path):
    """The website and its test, which nothing of the product reads: only pages.yml
    tests them (#2463)."""
    return path.startswith("site/") or path == "tools/test-pages.py"


def needs_pages(paths):
    """Whether pages.yml's paths filter lists a path: merge-ready then waits for it."""
    return any(website(path) or path == PAGES_WORKFLOW for path in paths)


def needs_checks(paths):
    return any(
        path != "LICENSE"
        and not website(path)
        and (not path.endswith(".md") or TESTED_MARKDOWN.fullmatch(path))
        for path in paths
    )


# What dependencies.yml's paths filter lists: a change to any of them runs
# cargo-deny, and merge-ready then waits for it.
DEPENDENCY_FILES = ("Cargo.lock", "deny.toml", ".github/workflows/dependencies.yml")


def needs_dependency_check(paths):
    return any(path in DEPENDENCY_FILES or path.rsplit("/", 1)[-1] == "Cargo.toml" for path in paths)


def required_gates(own_runners, selected):
    """Match the platform and runner conditions of quality.yml."""
    return [name for key, name in GATES if key in selected and key in own_runners.lower()]


def gated(path):
    """Only changes outside the product and its tests can bypass Linux coverage."""
    if path.startswith(("docs/research/", "probes/")) or website(path):
        return False
    if path.startswith("docs/for-humans/protocol/") and path.endswith(".md"):
        return True
    return not (path.endswith(".md") or path == "LICENSE")


def gates_for(paths):
    paths = set(paths)
    if not any(map(gated, paths)):
        return []
    # The reporter on main and the selector on a branch can have different
    # registries. Only a concurrent crate source change could need either one.
    if REGISTRY in paths and any(
        p.startswith("crates/") and "/src/" in p and p.endswith(".rs") for p in paths
    ):
        return [key for key, _ in GATES]
    machines = affected(paths, mutates)
    return ["linux"] + [os for os in ("windows", "macos") if os in machines]


if __name__ == "__main__":
    if sys.argv[1:] == ["--checks"]:
        print("true" if needs_checks(sys.stdin.read().splitlines()) else "false")
        sys.exit(0)
    if sys.argv[1:] == ["--pages"]:
        print("true" if needs_pages(sys.stdin.read().splitlines()) else "false")
        sys.exit(0)
    if sys.argv[1:] == ["--dependencies"]:
        print("true" if needs_dependency_check(sys.stdin.read().splitlines()) else "false")
        sys.exit(0)
    # A move to an ignored directory must still count at its old path.
    diff = subprocess.check_output(
        ["git", "diff", "--no-renames", "--name-only", "-z", sys.argv[1], "HEAD"]
    )
    print(",".join(gates_for(diff.decode("utf-8", "replace").split("\0")[:-1])))
