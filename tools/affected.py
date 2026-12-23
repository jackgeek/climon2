"""When a change affects macOS or Windows (decision #1612, points 3, 4 and 14).

This file is the one place both rules are written. The Platforms job of
check.yml, the Quality scope (through quality_paths.py) and merge-ready read
it.

A change **affects** a system when it touches any of:

- a platform file of that system: one whose name carries the suffix
  `.macos.rs` or `.unix.rs` (macOS) or `.windows.rs` (Windows), or a launcher or
  installer file listed for that system in `xtask/src/native-sources.txt`.
  A platform file affects only its own systems, wherever it lives;
- anything else in `crates/climon2-platform/`, or in a workspace package it
  depends on (its normal and build dependencies, followed through);
- the launcher or the installer;
- that system's smoke test, platform scenarios or their support code;
- the build and gate machinery.

A pull request that affects a system runs its Platform and Scenarios jobs, which
leave out most of the test files only that system compiles. So a change to such
a file **needs the full tests** of its system (#2009) when none of those jobs
runs the file. It is recognised by its path, because merge-ready knows only the
paths a pull request changes:

- a file in a package's `tests/` folder with `windows` or `macos` as a word of
  its own name or of a folder's below `tests/`: `exec_windows.rs`,
  `shared_home_windows/faults.rs`;
- a unit test file with that system's suffix: `running.windows.tests.rs`;
- a helper that only such files include, listed in `ONE_SYSTEM_HELPERS`.

`xtask/tests/one_system_tests.rs` reads what each test file is compiled for and
what each job runs, and fails when a file breaks this convention. A file that
Linux compiles too, a `cfg(unix)` one included, needs no full tests: the pull
request's Linux job runs it.

With no diff to judge (no base, a base of zeros, a base git cannot read),
every system is affected and needs its full tests.

The developer's own machines (point 14) **mutate** a push when it touches a
platform file of their own system alone: a `.macos.rs` file or a listed
macOS file for the MacBook, a `.windows.rs` file or a listed Windows file
for the Windows machine. A `.unix.rs` file is mutated by the Linux gate only.

Usage:
    python3 tools/affected.py [--machines] [<base>]
    python3 tools/affected.py [--machines] --paths < paths

Prints `macos=true|false` and `windows=true|false`, and without `--machines` also
`macos_full=true|false` and `windows_full=true|false`: whether the change needs
that system's full tests. With a base, the paths are
those changed since the merge base of <base> and HEAD.
"""

from fnmatch import fnmatchcase
from functools import lru_cache
from pathlib import Path, PurePosixPath
import subprocess
import json
import re
import sys

try:
    import tomllib
except ModuleNotFoundError:  # Python before 3.11, as on the macOS gate's runner
    tomllib = None

ROOT = Path(__file__).resolve().parents[1]
REGISTRY = "xtask/src/native-sources.txt"
SYSTEMS = ("macos", "windows")

# The systems each suffix is compiled for (ADR 0026).
SUFFIXES = {
    "linux": {"linux"},
    "macos": {"macos"},
    "windows": {"windows"},
    "unix": {"linux", "macos"},
}

PLATFORM = "crates/climon2-platform"

BOTH = (
    # The launcher and the installer.
    "crates/climon2-launcher/",
    "crates/climon2-install/",
    # The build and gate machinery.
    ".github/",
    "tools/",
    "xtask/",
    "pins/",
    "Cargo.lock",
    "rust-toolchain.toml",
    "install.sh",
    "install.ps1",
)

# Each system's smoke test and platform scenarios, which its Smoke and Scenarios
# jobs run.
ARCHIVE_TESTS = {
    "macos": (
        "crates/climon2-e2e/tests/smoke_macos.rs",
        "crates/climon2-e2e/tests/scenarios_macos.rs",
    ),
    "windows": (
        "crates/climon2-cli/tests/smoke_windows.rs",
        "crates/climon2-cli/tests/scenarios_windows.rs",
        # The scenarios split by topic: relay and hub monitor (#1661).
        "crates/climon2-cli/tests/scenarios_windows_relays.rs",
    ),
}

# Those tests and their support code.
TESTS = {
    "macos": ARCHIVE_TESTS["macos"] + ("crates/climon2-e2e/tests/support/",),
    "windows": ARCHIVE_TESTS["windows"]
    + (
        "crates/climon2-cli/tests/support/",
        # The harness's Windows host, which the Windows tests drive.
        "crates/climon2-test-term/src/windows.rs",
        "crates/climon2-test-term/src/windows/",
        "crates/climon2-test-term/tests/windows_host.rs",
        # The link peers whose stand-in hub monitor the relay scenarios pair
        # with (WIN-14).
        "crates/climon2-link-peers/",
    ),
}

# The packages whose tests each system's Platform job runs whole.
PLATFORM_JOB = (PLATFORM + "/", "crates/climon2-launcher/", "crates/climon2-install/")

# Helpers that only one system's test files include, though no name says so.
ONE_SYSTEM_HELPERS = {
    "macos": (),
    "windows": ("crates/climon2-cli/tests/support/",),
}


def suffix_systems(path):
    """The systems a suffixed platform file is compiled for, or None."""
    parts = PurePosixPath(path).name.split(".")
    if len(parts) < 3 or parts[-1] != "rs":
        return None
    for part in parts[1:-1]:
        if part in SUFFIXES:
            return SUFFIXES[part]
    return None


@lru_cache(maxsize=None)
def registry():
    """The system of each launcher or installer file the list names."""
    text = (ROOT / REGISTRY).read_text(encoding="utf-8")
    return dict(reversed(line.split(" ", 1)) for line in text.splitlines() if line)


def platform_file(path):
    """The systems a platform file is compiled for, or None for any other path."""
    systems = suffix_systems(path)
    if systems is None and path in registry():
        systems = {registry()[path]}
    return systems


@lru_cache(maxsize=None)
def platform_packages():
    """`crates/climon2-platform/` and every workspace package it depends on."""
    if tomllib is None:
        return _platform_packages_by_cargo()
    workspace = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))
    shared = workspace.get("workspace", {}).get("dependencies", {})
    found, todo = set(), [PLATFORM]
    while todo:
        package = todo.pop()
        if package in found:
            continue
        found.add(package)
        manifest = tomllib.loads((ROOT / package / "Cargo.toml").read_text(encoding="utf-8"))
        tables = [manifest] + list(manifest.get("target", {}).values())
        for table in tables:
            for kind in ("dependencies", "build-dependencies"):
                for name, spec in table.get(kind, {}).items():
                    within = package
                    if isinstance(spec, dict) and spec.get("workspace"):
                        spec, within = shared.get(name, spec), ""
                    if isinstance(spec, dict) and "path" in spec:
                        todo.append(_normal(f"{within}/{spec['path']}"))
    return {package + "/" for package in found}


def _platform_packages_by_cargo():
    """[`platform_packages`] read from `cargo metadata`, where Python cannot
    read TOML: the same walk over normal and build path dependencies."""
    metadata = json.loads(
        subprocess.run(
            ["cargo", "metadata", "--format-version", "1", "--no-deps", "--offline"],
            cwd=ROOT,
            check=True,
            capture_output=True,
            text=True,
        ).stdout
    )
    root = ROOT.resolve()

    def folder(path):
        return _normal(Path(path).resolve().relative_to(root).as_posix())

    by_folder = {
        folder(Path(package["manifest_path"]).parent): package
        for package in metadata["packages"]
    }
    found, todo = set(), [PLATFORM]
    while todo:
        package = todo.pop()
        if package in found or package not in by_folder:
            continue
        found.add(package)
        for dependency in by_folder[package]["dependencies"]:
            if dependency.get("path") and dependency.get("kind") in (None, "build"):
                todo.append(folder(dependency["path"]))
    return {package + "/" for package in found}


def _normal(path):
    parts = []
    for part in PurePosixPath(path).parts:
        if part == "..":
            parts.pop()
        elif part not in (".", "/"):
            parts.append(part)
    return "/".join(parts)


def _matches(path, pattern):
    """A glob, a folder (ending in `/`) or one file."""
    if "*" in pattern:
        return fnmatchcase(path, pattern)
    return path.startswith(pattern) if pattern.endswith("/") else path == pattern


def affects(path):
    """The systems a change to `path` affects."""
    systems = platform_file(path)
    if systems is not None:
        return set(SYSTEMS) & systems
    if any(_matches(path, pattern) for pattern in BOTH) or any(
        path.startswith(package) for package in platform_packages()
    ):
        return set(SYSTEMS)
    return {system for system in SYSTEMS if any(_matches(path, p) for p in TESTS[system])}


def one_system_tests(path):
    """The systems among `SYSTEMS` that alone compile the test file `path`."""
    systems = {s for s in SYSTEMS if any(_matches(path, p) for p in ONE_SYSTEM_HELPERS[s])}
    within = re.fullmatch(r"crates/[^/]+/tests/(.+)\.rs", path)
    if within:
        systems |= set(SYSTEMS) & set(re.split(r"[/_.]", within[1]))
    elif path.endswith(".tests.rs"):
        systems |= suffix_systems(path) or set()
    return set(SYSTEMS) & systems if len(systems) == 1 else set()


def needs_full_tests(path):
    """The systems whose full tests a change to `path` needs: it is a test file
    only that system compiles, and no smaller job of that system runs it."""
    if path.startswith(PLATFORM_JOB):
        return set()
    return {system for system in one_system_tests(path) if path not in ARCHIVE_TESTS[system]}


def mutates(path):
    """The developer's own macOS and Windows machines a change to `path` mutates on."""
    systems = platform_file(path) or set()
    return set(SYSTEMS) & systems if len(systems) == 1 else set()


def affected(paths, rule=affects):
    """The systems a change to `paths` affects; every one when `paths` is None."""
    if paths is None:
        return set(SYSTEMS)
    return {system for path in paths for system in rule(path)}


def changed(base):
    """The paths changed since the merge base of `base` and HEAD, or None."""
    if not base or set(base) == {"0"}:
        return None
    try:
        # Without renames, a moved file counts at both its old and new path.
        result = subprocess.run(
            ["git", "diff", "--no-renames", "--name-only", "-z", f"{base}...HEAD"],
            capture_output=True, check=False,
        )
    except OSError:
        return None
    if result.returncode != 0:
        return None
    return [path for path in result.stdout.decode("utf-8", "replace").split("\0") if path]


def main(args):
    rules = {"": affects, "_full": needs_full_tests}
    if args[:1] == ["--machines"]:
        rules, args = {"": mutates}, args[1:]
    if args == ["--paths"]:
        paths = sys.stdin.read().splitlines()
    else:
        paths = changed(args[0] if args else "")
    for suffix, rule in rules.items():
        systems = affected(paths, rule)
        for system in SYSTEMS:
            print(f"{system}{suffix}={'true' if system in systems else 'false'}")


if __name__ == "__main__":
    main(sys.argv[1:])
