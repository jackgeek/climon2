"""When a change runs the archive jobs (owner decision on #1794, 2026-12-21).

The three archive jobs of check.yml (`Final archive / ubuntu-24.04 / bash 5`,
`Final archive / macos-15 / bash 5` and `Windows archive / windows-2025`)
test the exact release archive: its layout, the install scripts and the
end-to-end tests against the shipped programs. A pull request or a push to
`main` runs them only when it changes **packaging**: anything that builds,
lays out, checks, installs or tests an archive. A change to the programs'
own source does not count; the bash 5 and Windows test jobs test that. A
change to `Cargo.lock` does (owner decision on #1795): a dependency bump
changes the shipped programs the archive's end-to-end tests run.

The Archive scope job reads this list. A tag or a release call runs the
archive jobs whatever it says; the job decides that before asking.

With no diff to judge (no base, a base of zeros, a base git cannot read),
the archive jobs run.

Usage:
    python3 tools/archive_scope.py [<base>]
    python3 tools/archive_scope.py --paths < paths

Prints `archives=true|false`. With a base, the paths are those changed since
the merge base of <base> and HEAD.
"""

import sys

from affected import _matches, changed

PACKAGING = (
    # The install scripts, the installer and the launcher at the archive's root.
    "install.sh",
    "install.ps1",
    "crates/climon2-install/",
    "crates/climon2-launcher/",
    # What builds, lays out and checks an archive, and the installed layout's names.
    "xtask/src/dist.rs",
    "xtask/src/windows_dist.rs",
    "xtask/src/release.rs",
    "xtask/src/release/",
    "xtask/src/pe.rs",
    # What makes the licence texts it holds, and those crates do not ship.
    "xtask/src/licences.rs",
    "pins/crate-licences/",
    "pins/std-licences/",
    "pins/runtime-licences/",
    "crates/climon2-core/src/layout.rs",
    # The release profile, the version every package ships under, the
    # dependencies built into the shipped programs, the toolchain.
    "Cargo.toml",
    "Cargo.lock",
    "rust-toolchain.toml",
    # The end-to-end tests the archive jobs run, and the second release they
    # install beside the archive's.
    "crates/climon2-e2e/",
    "crates/climon2-second-release/",
    # The jobs, the release workflow that calls them, and this rule.
    ".github/workflows/check.yml",
    ".github/workflows/release.yml",
    ".github/actions/controlled-bash/",
    "tools/archive_scope.py",
)


def packaging(paths):
    """Whether a change to `paths` runs the archive jobs; yes when `paths` is None."""
    if paths is None:
        return True
    return any(_matches(path, pattern) for path in paths for pattern in PACKAGING)


def main(args):
    if args == ["--paths"]:
        paths = sys.stdin.read().splitlines()
    else:
        paths = changed(args[0] if args else "")
    print(f"archives={'true' if packaging(paths) else 'false'}")


if __name__ == "__main__":
    main(sys.argv[1:])
