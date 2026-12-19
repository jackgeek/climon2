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

Such a timeout is measured on a quiet machine, and a busy one can stretch an unchanged
program past it (#1568). So where `CLIMON2_TEST_TWIN` gives the timeout factor and, for
each folder of the build the programs come from, the same folder of an unchanged build,
a program that outlives its timeout is not yet failed. Its twin, the same program from
the unchanged build, runs then, under the same load, with a temporary directory of its
own; the program has the factor times the twin's run, or its own timeout if longer, and
is killed only past that. Where the twin fails, the program has LIMIT, and what the twin
wrote is printed. A program with no twin built keeps its own timeout.

Without that file, as in the gate's own runs, every program has the same timeout, LIMIT.
Only a hung program reaches it, which would otherwise hold the gate, unnamed, until the
job's own limit (#1269).

A program killed at its timeout is ended with everything it started, and what it wrote
is printed with the names of its tests that had started and not ended. On Linux and
macOS a process whose own starter has ended is ended too, known by the variable MARK, the
one thing a program is given that Cargo does not give it, or by its standard output or
error, which is still the program's output: macOS hides a protected system program's
environment, such as `sleep`'s, while System Integrity Protection is on (#1257). A process
known by neither, which cleared its environment and redirected its output, is missed. On
Windows, such a process is left to this script's caller.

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
from contextlib import suppress
import importlib.util
import itertools
import json
import os
from pathlib import Path
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
import time
from typing import NamedTuple, Optional

# Cargo's exit status for failed tests.
FAILED = 101
# Set for this script and its callers only, never for a test program.
PRIVATE = (
    "CLIMON2_TEST_JOBS", "CLIMON2_TESTS_ABANDON", "CLIMON2_TEST_PROGRAM_TIMES",
    "CLIMON2_TEST_PROGRAM_TIMEOUTS", "CLIMON2_TEST_UNIT_BUDGET", "CLIMON2_TEST_TWIN",
)
# The variables that name a temporary directory, which a program's twin gets one of its own in.
TEMPORARY = ("TMPDIR", "TMP", "TEMP", "CLIMON2_TEST_TMP")
# The seconds a program may take where the caller gave no timeouts. The slowest took 194 s
# on the Windows VM, the slowest runner (2026-12-17), and a hung test gives itself up after
# 300 s; the Windows job ends after 7200 s.
LIMIT = 1200.0
# In the environment of a test program and of what it starts, which program that is.
MARK = "PARALLEL_TESTS_PROGRAM"
MARKS = itertools.count(1)
# One passed test with libtest's time for it, as `--report-time` prints it.
TIMED_TEST = re.compile(r"^test (.+) \.\.\. ok <([0-9.]+)s>$", re.MULTILINE)
# How many of a slow program's tests are named.
SLOWEST = 3
# libtest's line before its first test. A program with a harness of its own has none, and
# may run its tests again when asked to list them.
LIBTEST = re.compile(r"^running \d+ tests?$", re.MULTILINE)
# A test as `--list` names it.
LISTED_TEST = re.compile(r"^(\S+): test$", re.MULTILINE)
# A test's line in libtest's output, and its result where that follows at once. On one
# thread the line begins when the test does; on several it comes whole once the test ends.
TEST_LINE = re.compile(
    r"\btest (\S+)(?: - should panic)? \.\.\.(?: (ok|FAILED|ignored)\b)?"
)
# How long a program may take to list its tests.
LISTING_TIMEOUT = 60.0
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


def test_threads(program):
    """How many tests `program` runs at once, as libtest decides it."""
    for argument, following in itertools.zip_longest(program.command, program.command[1:]):
        if argument == "--test-threads":
            return int(following)
        if argument.startswith("--test-threads="):
            return int(argument.split("=", 1)[1])
    return int(program.environment.get("RUST_TEST_THREADS") or os.cpu_count() or 1)


def unfinished(program, output):
    """What to say of the tests of `program`, killed after it wrote `output`, that had
    started and not ended. libtest starts its tests in the order it lists them, as many at
    once as it has threads, so they are the first of those that had not ended."""
    if not LIBTEST.search(output):
        return "It does not say which of its tests had started."
    try:
        listing = subprocess.run(
            [*program.command, "--list"], cwd=program.folder, env=program.environment,
            stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
            timeout=LISTING_TIMEOUT, text=True, errors="replace",
        ).stdout
    except (OSError, subprocess.TimeoutExpired) as error:
        return f"Its tests could not be listed: {error}"
    lines = TEST_LINE.findall(output)
    # A test's own output can part its line from its result: only the last line's test can
    # still be running without one.
    ended = {test for test, _ in lines[:-1]} | {test for test, result in lines if result}
    left = [test for test in LISTED_TEST.findall(listing) if test not in ended]
    if not left:
        return "All its tests had ended."
    started = ", ".join(left[:test_threads(program)])
    return f"Its tests that had started and not ended: {started}"


def processes():
    """`test-mutation.py`, which knows how to list and kill processes on every system."""
    path = Path(__file__).with_name("test-mutation.py")
    spec = importlib.util.spec_from_file_location("test_mutation", path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def marked(mark):
    """The live processes whose environment holds `mark`, where the system shows it."""
    variable = f"{MARK}={mark}"
    if sys.platform == "linux":
        found = set()
        for entry in Path("/proc").iterdir():
            if entry.name.isdigit():
                # It has ended, or is another user's.
                with suppress(OSError):
                    if variable.encode() in (entry / "environ").read_bytes().split(b"\0"):
                        found.add(int(entry.name))
        return found
    if os.name == "nt":
        return set()
    listing = subprocess.run(
        ["ps", "-axwwE", "-o", "pid=,command="], stdout=subprocess.PIPE, text=True,
        errors="replace",
    ).stdout
    lines = (line.split() for line in listing.splitlines())
    return {int(line[0]) for line in lines if variable in line and line[0].isdigit()}


def writing_to(output):
    """The live processes whose standard output or error is the file `output`, where the
    system shows it: what a test program starts inherits its output. Only those two, as a
    process this script starts holds another program's output until its exec closes it."""
    if os.name == "nt":
        return set()
    if sys.platform == "linux":
        return linux_writing_to(os.fstat(output.fileno()))
    return lsof_writing_to(output.name)


def linux_writing_to(written):
    """The processes whose standard output or error is the file whose `os.stat` is
    `written`."""
    return {
        int(entry.name) for entry in Path("/proc").iterdir()
        if entry.name.isdigit()
        and any(same_file(entry / "fd" / fd, written) for fd in ("1", "2"))
    }


def lsof_writing_to(name):
    """macOS, which hides a protected system program's environment from other processes
    while System Integrity Protection is on (#1257), but not its open files."""
    listing = subprocess.run(
        ["lsof", "-a", "-d", "1,2", "-t", "--", name],
        stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True,
    ).stdout
    return {int(pid) for pid in listing.split()}


def same_file(path, status):
    """Whether `path` is the file whose `os.stat` is `status`."""
    # It has ended, or is another user's.
    with suppress(OSError):
        return os.path.samestat(os.stat(path), status)
    return False


def end(process, mark, output):
    """Kills `process`, a test program given `mark` and writing to `output`, with
    everything it started, and waits until all it can find of that is gone."""
    known = processes()
    doomed = {process.pid} | known.belonging(known.processes(), process.pid, ())
    for _ in range(known.SWEEP_ROUNDS):
        for pid in doomed:
            known.kill(pid)
        process.wait()
        # A dying process can start another.
        doomed = marked(mark) | writing_to(output)
        if not doomed:
            return
        time.sleep(known.SWEEP_PAUSE)
    print(f"Processes {sorted(doomed)} outlived their test program.", file=sys.stderr)


class Twin(NamedTuple):
    """A test program's twin: the same program from the unchanged build, and the factor
    by which the program's timeout is measured."""
    program: Program
    factor: float


class Run(NamedTuple):
    """How a test program's run ended: its exit status, the timeout it was held to, and
    what its twin's run showed, or None where no twin ran."""
    code: int
    limit: Optional[float]
    twin: Optional[str]


def twin_of(program):
    """`program`'s twin, where `CLIMON2_TEST_TWIN` maps the folders of the build it comes
    from to those of the unchanged build, and that build holds it; otherwise None."""
    given = os.environ.get("CLIMON2_TEST_TWIN")
    if given is None:
        return None
    twin = json.loads(given)
    builds = dict(twin["builds"])
    # A folder's name ends where a path separator or a list separator follows it.
    pattern = re.compile("|".join(
        re.escape(folder) + r"(?=$|[\\/:;])"
        for folder in sorted(builds, key=len, reverse=True)
    ))

    def moved(text):
        return pattern.sub(lambda found: builds[found[0]], text)

    copy = Program(
        moved(program.folder),
        {name: moved(value) for name, value in program.environment.items()},
        [moved(argument) for argument in program.command],
    )
    if copy.command[0] == program.command[0] or not Path(copy.command[0]).is_file():
        return None
    return Twin(copy, float(twin["factor"]))


def own_temporary_directory(environment):
    """`environment` with a new temporary directory of its own, beside the one it names,
    so that a program and its twin share no file; and that directory."""
    given = environment.get("TMPDIR")
    parent = Path(given).parent if given else Path(tempfile.gettempdir())
    directory = processes().short_directory(parent)
    named = {"TMPDIR", *(name for name in TEMPORARY if name in environment)}
    return {**environment, **{name: str(directory) for name in named}}, directory


def run_twin(twin):
    """Runs `twin` to its end, or to the limit of a hung program, with everything it
    started ended after it. Returns its exit status, its seconds and what it wrote."""
    environment, directory = own_temporary_directory(twin.program.environment)
    program = twin.program._replace(environment=environment)
    started = time.monotonic()
    try:
        with tempfile.NamedTemporaryFile() as output:
            code = run_contained(program, output, LIMIT).code
            seconds = time.monotonic() - started
            output.seek(0)
            return code, seconds, output.read()
    finally:
        shutil.rmtree(directory, ignore_errors=True)


def held(name, twin, timeout):
    """The timeout a program named `name`, which has outlived its own `timeout`, is
    held to once its `twin` has run under the same load, and what to say of that run:
    the factor times the twin's run, or `timeout` if longer, where the twin passed, and
    otherwise the limit of a hung program."""
    code, seconds, written = run_twin(twin)
    ran = (
        f"`{name}` outlived its {timeout:.1f}s program timeout, so its unmutated twin "
        f"ran under the same load: it "
    )
    if code == 0:
        limit = max(timeout, twin.factor * seconds)
        return limit, f"{ran}took {seconds:.1f}s, which gives it {limit:.1f}s"
    said = (
        f"{ran}failed after {seconds:.1f}s, which leaves it the {LIMIT:.1f}s limit of a "
        f"hung program. The twin wrote:\n{written.decode(errors='replace')}"
    )
    return max(timeout, LIMIT), said


def run_contained(program, output, timeout, name=None):
    """Runs `program` with its output in the file `output` and returns how it ended:
    TIMED_OUT once it outlives `timeout` seconds, when it is ended with everything it
    started. Where it has a twin, a program that outlives `timeout` is held to the
    timeout its twin's run gives it, and only then ended."""
    mark = f"{os.getpid()}-{next(MARKS)}"
    started = time.monotonic()
    process = subprocess.Popen(
        program.command, cwd=program.folder, env={**program.environment, MARK: mark},
        stdin=subprocess.DEVNULL, stdout=output, stderr=subprocess.STDOUT,
    )
    try:
        return Run(process.wait(timeout), timeout, None)
    except subprocess.TimeoutExpired:
        pass
    twin = None if name is None else twin_of(program)
    limit, said = timeout, None
    if twin is not None:
        limit, said = held(name, twin, timeout)
        with suppress(subprocess.TimeoutExpired):
            remaining = max(0.0, started + limit - time.monotonic())
            return Run(process.wait(remaining), limit, said)
    end(process, mark, output)
    return Run(TIMED_OUT, limit, said)


def run_program(program, heading, timeout=None, times=None):
    """Runs one test program as Cargo would have, prints its output whole under
    `heading`, and returns its exit status: TIMED_OUT once it outlives `timeout`
    seconds, when it is killed and its unfinished tests are named. A passing program's
    seconds go in `times`, if given, and a unit-test program over the caller's budget is
    reported as slow."""
    started = time.monotonic()
    # Named, as macOS finds what holds a file by its name; on Windows any temporary file is.
    with tempfile.NamedTemporaryFile() as output:
        code, limit, twin = run_contained(program, output, timeout, named(program, heading))
        seconds = time.monotonic() - started
        if code == 0 and times is not None:
            times[named(program, heading)] = seconds
        slow = slow_report(program, heading, seconds, unit_budget()) if code == 0 else None
        output.seek(0)
        written = output.read()
        killed = None
        if code == TIMED_OUT:
            tests = unfinished(program, written.decode(errors="replace").replace("\r", ""))
            killed = (
                f"\nKilled `{named(program, heading)}`: "
                f"it outlived its {limit:.1f}s program timeout\n{tests}"
            )
        with PRINTING:
            print(heading, flush=True)
            sys.stdout.buffer.write(written)
            if twin is not None:
                print(twin)
            if killed is not None:
                print(killed)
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
    """What gives a program's timeout by its name: the caller's timeouts, where it gave
    them, and otherwise the one limit for every program."""
    path = os.environ.get("CLIMON2_TEST_PROGRAM_TIMEOUTS")
    if path is not None:
        return json.loads(Path(path).read_text()).get
    return lambda _: LIMIT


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
    timeout_of, times = program_timeouts(), {}

    def run(program):
        fallback = f"     Running {program.command[0]}"
        heading = headings.get(Path(program.command[0]).name, fallback)
        return run_program(program, heading, timeout_of(named(program, heading)), times)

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
