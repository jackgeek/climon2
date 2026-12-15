"""Select own-hardware gates before asking for the machines."""

from pathlib import Path
import subprocess
import sys

REGISTRY = "xtask/src/native-sources.txt"
GATES = (
    ("linux", "Linux CRAP and mutation / own hardware"),
    ("windows", "Windows-only CRAP and mutation / own hardware"),
    ("macos", "macOS-only CRAP and mutation / own hardware"),
)


def required_gates(own_runners, selected):
    """Match the platform and runner conditions of quality.yml."""
    return [name for key, name in GATES if key in selected and key in own_runners.lower()]


def gated(path):
    """Only changes outside the product and its tests can bypass Linux coverage."""
    if path.startswith(("docs/research/", "probes/")):
        return False
    if path.startswith("docs/for-humans/protocol/") and path.endswith(".md"):
        return True
    return not (path.endswith(".md") or path == "LICENSE")


def gates_for(paths):
    paths = set(paths)
    if not any(map(gated, paths)):
        return []
    gates = ["linux"]
    registry = Path(__file__).resolve().parents[1] / REGISTRY
    entries = [line.split(" ", 1) for line in registry.read_text(encoding="utf-8").splitlines()]
    changed = {os for os, path in entries if path in paths}
    for os in ("windows", "macos"):
        if os in changed or REGISTRY in paths:
            gates.append(os)
    return gates


if __name__ == "__main__":
    # A move to an ignored directory must still count at its old path.
    diff = subprocess.check_output(
        ["git", "diff", "--no-renames", "--name-only", "-z", sys.argv[1], "HEAD"]
    )
    print(",".join(gates_for(diff.decode("utf-8", "replace").split("\0")[:-1])))
