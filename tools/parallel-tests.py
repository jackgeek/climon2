"""Runs the tests `cargo test` would run, several test programs at once.

`cargo test` runs a workspace's test programs one after another. Most of this
workspace's programs spend their time waiting on the processes they start, so one
program at a time leaves the machine idle: the suite's 300 programs took eleven
minutes that way, with one or two of the machine's 32 processors busy. A gate runs
the suite several times.

Usage: `parallel-tests.py CARGO JOBS ARGUMENT...`, where the arguments are `cargo
test`'s. It runs `cargo test ARGUMENT...` with `record-test-program.py` as Cargo's
test runner, so that Cargo builds everything and starts each test program as usual,
but the program is only noted, with the folder, environment and arguments Cargo gave
it. Documentation tests are not noted: Cargo runs them there and then. The noted
programs then run JOBS at a time, each exactly as Cargo started it. With `--no-run`
Cargo only builds, as ever.

Each program's output is printed whole when the program ends, under the `Running`
line Cargo prints for it, and a failed program is named as Cargo names it (`error:
test failed, to rerun pass ...`). The exit status is 0 when everything passed, Cargo's
own when its build or a documentation test failed, and 101 when a test program
failed. After the first failed program no further one starts, unless the arguments
hold `--no-fail-fast`; those already running finish. When the environment variable
`CLIMON2_TESTS_ABANDON` is set, this instead exits at the first failure and leaves the
running programs to its caller, which must end them: a mutant's run does, so that a
killed mutant costs no more than its first failing program.

A hung test program would otherwise hold its run until its caller's timeout for the
whole run, which for a mutant is ten times a stage of dozens of programs. So each
program can have a timeout of its own. Where `CLIMON2_TEST_PROGRAM_TIMES` names a file,
this notes there how long each passing program took, in seconds by the program's name
(its package, then what Cargo's `Running` line says it tests), keeping the longer time
where the file already has one. Where `CLIMON2_TEST_PROGRAM_TIMEOUTS` names a file of
timeouts by those names, a program that outlives its own is killed and has failed, with
exit status 124.

Where `CLIMON2_TEST_UNIT_BUDGET` gives a number of seconds, a passing unit-test program
(one whose `Running` line says `unittests`) that took longer is reported as slow, with
its slowest tests, found by running it once more with libtest's times. The gate asks for
this where it measures the library stage: a mutant that makes a unit-test program wait
is killed only at ten times that program's run, so one slow unit test sets what every
such mutant costs.

The test programs see none of these variables, nor `CLIMON2_TEST_JOBS`, by which the
quality scripts are told to use this: a test that runs those scripts decides for
itself.
"""

from concurrent.futures import FIRST_COMPLETED, ThreadPoolExecutor, wait
import json
import os
from pathlib import Path
import re
import signal
import subprocess
import sys
import tempfile
import threading
import time
from typing import NamedTuple

# Cargo's exit status for failed tests.
FAILED = 101
# Set for this script and its callers only, never for a test program.
PRIVATE = (
    "CLIMON2_TEST_JOBS", "CLIMON2_TESTS_ABANDON", "CLIMON2_TEST_PROGRAM_TIMES",
    "CLIMON2_TEST_PROGRAM_TIMEOUTS", "CLIMON2_TEST_UNIT_BUDGET",
)
# One passed test with libtest's time for it, as `--report-time` prints it.
TIMED_TEST = re.compile(r"^test (.+) \.\.\. ok <([0-9.]+)s>$", re.MULTILINE)
# How many of a slow program's tests are named.
SLOWEST = 3
# A test program killed at its timeout exits as `timeout` does.
TIMED_OUT = 124
# Cargo's line before it starts a test program: what the program tests, and its path.
RUNNING = re.compile(r"^\s+Running (unittests )?(\S+) \((.+)\)$")
PRINTING = threading.Lock()


class Program(NamedTuple):
    """A test program as Cargo started it."""
    folder: str
    environment: dict
    command: list


def noted(entry):
    """The test program the recorder noted in the folder `entry`."""
    variables = (entry / "environment").read_bytes().split(b"\0")
    environment = dict(
        os.fsdecode(variable).split("=", 1) for variable in variables if b"=" in variable
    )
    command = (entry / "command").read_bytes().split(b"\0")[:-1]
    return Program(
        (entry / "folder").read_text(encoding="utf-8").removesuffix("\n"),
        {name: value for name, value in environment.items() if name not in PRIVATE},
        [os.fsdecode(argument) for argument in command],
    )


def listed(cargo, arguments, notes):
    """Has Cargo build `arguments`' tests and start each test program under the
    recorder, which notes it in `notes`. Prints what Cargo prints, but for the
    `Running` lines, and returns Cargo's exit status, the noted programs in Cargo's
    order, and each one's `Running` line by the program's file name."""
    recorder = Path(__file__).with_name("record-test-program.py")
    parts = (sys.executable, recorder, notes)
    runner = ", ".join(f"'{part}'" for part in parts)
    if any("'" in str(part) for part in parts):
        raise ValueError(f"cannot name the test runner to Cargo: {parts}")
    cargo_arguments, test_arguments = split(arguments)
    command = [
        cargo, "test", *cargo_arguments,
        "--config", f"target.'cfg(all())'.runner = [{runner}]",
    ]
    if test_arguments:
        command += ["--", *test_arguments]
    listing = subprocess.Popen(
        command, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True,
        errors="replace",
    )
    headings = {}
    for line in listing.stdout:
        running = RUNNING.match(line)
        if running is None:
            sys.stdout.write(line)
            sys.stdout.flush()
        else:
            headings[Path(running[3]).name] = line.rstrip("\n")
    code = listing.wait()
    entries = sorted(Path(notes).iterdir(), key=lambda entry: int(entry.name))
    return code, [noted(entry) for entry in entries], headings


def split(arguments):
    """`arguments` as Cargo's own and the test programs', which follow `--`."""
    if "--" in arguments:
        at = arguments.index("--")
        return arguments[:at], arguments[at + 1:]
    return arguments, []


def rerun(program, heading):
    """How Cargo names `program`, whose `Running` line is `heading`, as failed."""
    package = program.environment.get("CARGO_PKG_NAME", "?")
    running = RUNNING.match(heading)
    source = Path(running[2]) if running else Path("?")
    name = Path(program.command[0]).name.rsplit("-", 1)[0]
    if running and running[1]:
        selection = "--lib" if source.name == "lib.rs" else f"--bin {name}"
    else:
        kind = {"examples": "example", "benches": "bench"}.get(source.parts[0], "test")
        selection = f"--{kind} {name}"
    return f"-p {package} {selection}"


def named(program, heading):
    """The name a program's time and timeout go by: its package, then what it tests."""
    running = RUNNING.match(heading)
    tested = f"{running[1] or ''}{running[2]}" if running else Path(program.command[0]).name
    return f"{program.environment.get('CARGO_PKG_NAME', '?')} {tested}"


def unit_budget():
    """The seconds a unit-test program may take before it is reported, if the caller
    set any."""
    budget = os.environ.get("CLIMON2_TEST_UNIT_BUDGET")
    return None if budget is None else float(budget)


def slow_report(program, heading, seconds, budget):
    """What to say of a passing unit-test program that took `seconds`, over `budget`:
    its name, and its slowest tests where a second run with libtest's times gives
    them. Nothing of a program within the budget, or of one that tests no unit."""
    running = RUNNING.match(heading)
    if budget is None or seconds <= budget or not (running and running[1]):
        return None
    said = (
        f"Slow unit tests: `{named(program, heading)}` took {seconds:.1f}s, over the "
        f"{budget:.1f}s a unit-test program may take"
    )
    try:
        timed = subprocess.run(
            [*program.command, "-Zunstable-options", "--report-time"],
            cwd=program.folder, env=dict(program.environment, RUSTC_BOOTSTRAP="1"),
            stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
            timeout=max(60.0, 10 * seconds), text=True, errors="replace",
        ).stdout
    except (OSError, subprocess.TimeoutExpired):
        timed = ""
    tests = sorted(
        ((float(took), test) for test, took in TIMED_TEST.findall(timed)), reverse=True,
    )
    slowest = ", ".join(f"{test} {took:.1f}s" for took, test in tests[:SLOWEST])
    return f"{said}; its slowest: {slowest}" if slowest else said


def run_program(program, heading, timeout=None, times=None):
    """Runs one test program as Cargo would have, prints its output whole under
    `heading`, and returns its exit status: TIMED_OUT once it outlives `timeout`
    seconds, when it is killed. A passing program's seconds go in `times`, if given,
    and a unit-test program over the caller's budget is reported as slow."""
    started = time.monotonic()
    with tempfile.TemporaryFile() as output:
        try:
            code = subprocess.run(
                program.command, cwd=program.folder, env=program.environment,
                stdin=subprocess.DEVNULL, stdout=output, stderr=subprocess.STDOUT,
                timeout=timeout,
            ).returncode
        except subprocess.TimeoutExpired:
            code = TIMED_OUT
        seconds = time.monotonic() - started
        if code == 0 and times is not None:
            times[named(program, heading)] = seconds
        slow = slow_report(program, heading, seconds, unit_budget()) if code == 0 else None
        with PRINTING:
            print(heading, flush=True)
            output.seek(0)
            sys.stdout.buffer.write(output.read())
            if code == TIMED_OUT:
                print(
                    f"Killed `{named(program, heading)}`: "
                    f"it outlived its {timeout:.1f}s program timeout"
                )
            if slow is not None:
                print(slow)
            if code:
                print(f"error: test failed, to rerun pass `{rerun(program, heading)}`")
            if code < 0:
                ended = f"signal: {-code}, {signal.Signals(-code).name}"
                print(f"\nCaused by:\n  process didn't exit successfully: ({ended})")
            sys.stdout.flush()
    return code


def run_all(runs, jobs, keep_going, abandon):
    """Runs `runs`, callables that return an exit status, `jobs` at a time, and returns
    whether all passed. After a failure it starts no more unless `keep_going`, and with
    `abandon` it does not wait for those running either."""
    waiting = list(reversed(runs))
    passed = True
    running = set()
    with ThreadPoolExecutor(max_workers=jobs) as pool:
        while running or (waiting and (passed or keep_going)):
            while waiting and len(running) < jobs and (passed or keep_going):
                running.add(pool.submit(waiting.pop()))
            done, running = wait(running, return_when=FIRST_COMPLETED)
            if any(finished.result() for finished in done):
                passed = False
                if abandon:
                    sys.stdout.flush()
                    # The caller ends the programs still running.
                    os._exit(FAILED)
    return passed


def program_timeouts():
    """Each program's timeout by its name, where the caller gave them."""
    path = os.environ.get("CLIMON2_TEST_PROGRAM_TIMEOUTS")
    return {} if path is None else json.loads(Path(path).read_text())


def note_times(times):
    """Adds `times` to the file the caller named for them, if it named one, keeping the
    longer time of a program the file already holds."""
    path = os.environ.get("CLIMON2_TEST_PROGRAM_TIMES")
    if path is None:
        return
    noted = json.loads(Path(path).read_text()) if Path(path).is_file() else {}
    for name, seconds in times.items():
        noted[name] = max(seconds, noted.get(name, 0.0))
    Path(path).write_text(json.dumps(noted))


def main(arguments):
    cargo, jobs, *rest = arguments
    if "--no-run" in split(rest)[0]:
        return subprocess.run([cargo, "test", *rest]).returncode
    started = time.monotonic()
    with tempfile.TemporaryDirectory() as notes:
        code, programs, headings = listed(cargo, rest, notes)
    if code:
        return code
    timeouts, times = program_timeouts(), {}

    def run(program):
        fallback = f"     Running {program.command[0]}"
        heading = headings.get(Path(program.command[0]).name, fallback)
        return run_program(program, heading, timeouts.get(named(program, heading)), times)

    runs = [(lambda program=program: run(program)) for program in programs]
    passed = run_all(
        runs, int(jobs), "--no-fail-fast" in rest, "CLIMON2_TESTS_ABANDON" in os.environ,
    )
    note_times(times)
    print(
        f"Ran {len(runs)} test programs, {jobs} at a time, in "
        f"{time.monotonic() - started:.1f}s.",
        flush=True,
    )
    return 0 if passed else FAILED


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
