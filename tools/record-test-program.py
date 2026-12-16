"""Cargo's test runner while tools/parallel-tests.py has Cargo list the test programs:
`record-test-program.py DIRECTORY PROGRAM ARGUMENT...`. Cargo starts its test programs
one at a time. This notes each one's folder, environment and command in a new numbered
folder of DIRECTORY and reports success without running it, so that parallel-tests.py
can run them several at once exactly as Cargo would have. A program that is not in a
`deps` folder, where Cargo builds test programs, is run: a documentation test.

It is Python, not a shell script, so that the macOS-only and Windows-only gates can run
their test programs at once too (#1147): Cargo on Windows cannot start `/bin/sh`.
"""

import os
from pathlib import Path
import subprocess
import sys


def note(directory, command):
    """Notes `command` as Cargo started it, in the next numbered folder of `directory`."""
    # One runner at a time, so the count is this program's place in Cargo's order.
    entry = directory / str(len(list(directory.iterdir())))
    entry.mkdir()
    (entry / "folder").write_text(os.getcwd() + "\n", encoding="utf-8")
    (entry / "environment").write_bytes(b"".join(
        os.fsencode(name) + b"=" + os.fsencode(value) + b"\0"
        for name, value in os.environ.items()
    ))
    (entry / "command").write_bytes(b"".join(
        os.fsencode(argument) + b"\0" for argument in command
    ))


def main(arguments):
    directory, *command = arguments
    if Path(command[0]).parent.name != "deps":
        return subprocess.run(command).returncode
    note(Path(directory), command)
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
