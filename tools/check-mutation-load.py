"""Require unchanged workspace tests to pass under the mutation workers' load.

The pinned mutator counts a mutant as killed when its test run fails, or outlives
`timeout factor x the unloaded baseline run` (never less than two seconds), and it
starts every test run in its own session (mutator `engine._apply_selected` and
`runner.CommandRunner.run`). Within that run, `test-mutation.py` runs the mutant's
stages in order, and an earlier stage also kills the mutant when it fails or outlives
its own stage timeout (STAGE_TIMEOUTS, which `test-mutation.py` measured unloaded).
Each suite here rehearses that run on the unchanged workspace, in a session of its own:
the earlier stages in order, each under its stage timeout, then the full workspace, all
within the mutator's timeout. Any stage that fails or outlives its timeout here could
have hidden a surviving mutant.

Each test program also runs under its own timeout, where `test-mutation.py` measured
them (the file named as STAGE_TIMEOUTS with `.programs` added), as in a worker. There, as
in a worker, the stages have no timeouts of their own, and a program that outlives its
timeout is held to the factor times its twin's run: the same program from the warm build,
run then under the same load (#1568). A twin that fails is an unchanged test failing under
load, and fails its suite. Each round names the programs it held.

The timeout of a whole run is the suite's among STAGE_TIMEOUTS: the factor times the
unloaded run of the suite that `test-mutation.py` timed, in the warm build, just before
this, and the limit a worker puts on the tests of a mutant's run. Only where that measurement
timed nothing, because nothing is mutated, does this time an unloaded run of its own.
"""

import argparse
from collections import Counter
from contextlib import suppress
import json
import os
from pathlib import Path
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import time

MINIMUM_TIMEOUT = 2.0
# The suite's timeout's key among the stage timeouts, as `test-mutation.py` writes them.
SUITE = "suite"
POLL_SECONDS = 0.05
# libtest prints `test NAME ... RESULT` as each test ends. With one test thread it prints
# the name as the test starts and the result once it ends: whatever the test printed past
# libtest's capture comes between them, a test still running has no result, and a program
# that crashed leaves the line open for what is printed next (#1192).
ANNOUNCED_TEST = re.compile(r"^test (.+?) \.\.\. (ok$|FAILED$|ignored)?", re.MULTILINE)
FAILED_TEST = re.compile(r"^test (.+?)(?: - should panic)? \.\.\. FAILED$", re.MULTILINE)
# The names a failed program ends with, one to a line whatever its tests printed.
FAILURES = re.compile(r"^failures:\n((?:    .+\n)+)", re.MULTILINE)
FAILED_TARGET = re.compile(r"error: test failed, to rerun pass `(.+)`$", re.MULTILINE)
# With one test thread, libtest never says this.
SLOW_TEST = re.compile(r"\btest (.+) has been running for over 60 seconds$", re.MULTILINE)
# What `parallel-tests.py` says of a program held past its timeout for its twin's run.
TWIN_RAN = r"^`([^`]+)` outlived its .+, so its unmutated twin ran under the same load: it "
HELD = re.compile(TWIN_RAN, re.MULTILINE)
TWIN_FAILED = re.compile(TWIN_RAN + "failed", re.MULTILINE)
PROGRAM_ENDED = re.compile(rf"^test result: |{FAILED_TARGET.pattern}", re.MULTILINE)
COPY = ["-cRp"] if sys.platform == "darwin" else ["-a", "--reflink=auto"]


def positive_integer(value):
    number = int(value)
    if number < 1:
        raise argparse.ArgumentTypeError("must be at least one")
    return number


def positive_number(value):
    number = float(value)
    if not number > 0:
        raise argparse.ArgumentTypeError("must be positive")
    return number


def test_runner(cargo):
    """The start of a command that takes `cargo test`'s arguments, as the workers'
    `test-mutation.py` chooses it: `parallel-tests.py` where `CLIMON2_TEST_JOBS` says how
    many test programs to run at once."""
    jobs = os.environ.get("CLIMON2_TEST_JOBS")
    if jobs is None:
        return [cargo, "test"]
    script = Path(__file__).resolve().with_name("parallel-tests.py")
    return [sys.executable, str(script), cargo, jobs]


def load_stages(path):
    """The earlier stages, in the order workers run them, as `(arguments, stage timeout)`,
    and the suite's timeout, or None where none was measured. The suite's timeout is no
    stage's: it bounds each suite's whole run here, as it does a mutant's."""
    timeouts = json.loads(path.read_text())
    stages = [
        (selection.split(), float(timeout))
        for selection, timeout in timeouts.items()
        if selection != SUITE
    ]
    measured = timeouts.get(SUITE)
    return stages, None if measured is None else float(measured)


class Suite:
    """One worker's rehearsal of a mutant's run: its stages in order, each in a session of
    its own, logged to one file."""

    def __init__(self, root, cargo, environment, target, log, stages, timeout, twins=None):
        self.command = [
            *test_runner(cargo), "--workspace", "--locked", "--no-fail-fast",
            "--target-dir", str(target),
        ]
        self.root = root
        self.environment = environment
        if twins is not None:
            twin = {"factor": twins[1], "builds": [[str(target), str(twins[0])]]}
            self.environment = {**environment, "CLIMON2_TEST_TWIN": json.dumps(twin)}
        self.log = log
        self.stages = iter(stages)
        self.started = time.monotonic()
        self.timeout = timeout
        self.process = None
        self.limit = None
        self.killed = None
        # Line-buffered, so each line lands before the next stage's output.
        self.output = log.open("w", buffering=1)

    def advance(self):
        """Starts the next stage; False when none remains."""
        stage = next(self.stages, None)
        if stage is None:
            return False
        arguments, stage_timeout = stage
        self.limit = self.deadline(" ".join(arguments), stage_timeout)
        self.process = subprocess.Popen(
            self.command + arguments, cwd=self.root, env=self.environment,
            stdout=self.output, stderr=subprocess.STDOUT, start_new_session=True,
        )
        return True

    def deadline(self, name, stage_timeout):
        """The earlier of the stage's and the whole run's deadlines, with which one it is."""
        limits = []
        if stage_timeout is not None:
            limits.append(
                (time.monotonic() + stage_timeout, f"the {stage_timeout:.1f}s `{name}` stage timeout")
            )
        if self.timeout is not None:
            limits.append(
                (self.started + self.timeout, f"the {self.timeout:.1f}s mutation timeout")
            )
        return min(limits, default=None)

    def finished(self):
        """Whether the suite is done: passed, failed, or killed at a timeout."""
        code = self.process.poll()
        if code is None:
            if self.limit is None or max(0.0, self.limit[0] - time.monotonic()):
                return False
            code = self.stop(self.limit[1])
        print(f"exit={code}", file=self.output)
        return code != 0 or not self.advance()

    def failed(self):
        return self.process.returncode != 0

    def stop(self, reason):
        """Kills the running stage's session for `reason` and returns its exit status."""
        self.killed = reason
        with suppress(ProcessLookupError):
            os.killpg(self.process.pid, signal.SIGKILL)
        print(f"Killed at {reason}", file=self.output)
        return self.process.wait()

    def close(self):
        if self.process is not None and self.process.poll() is None:
            print(f"exit={self.stop('an interruption')}", file=self.output)
        self.output.close()


def run_suites(root, cargo, environment, suites, stages, timeout=None, twins=None):
    """Runs `(target, log)` suites at once. Each runs `stages`, `(arguments, stage timeout)`
    pairs with None for no stage timeout, in order, stopping at the first that fails or
    outlives its stage timeout or the suite's `timeout` seconds. With `twins`, the warm
    build and the timeout factor, a program that outlives its own timeout is held to its
    twin's run there, as in a worker.

    Returns the logs of failed suites, and for those killed at a timeout, which one.
    Suites still running when the measurement is interrupted are killed too.
    """
    started = []
    try:
        for target, log in suites:
            suite = Suite(root, cargo, environment, target, log, stages, timeout, twins)
            started.append(suite)
            suite.advance()
        running = list(started)
        while running:
            running = [suite for suite in running if not suite.finished()]
            time.sleep(POLL_SECONDS)
    finally:
        for suite in started:
            suite.close()
    failed = [
        suite.log for suite in started
        if suite.failed() or TWIN_FAILED.search(suite.log.read_text(errors="replace"))
    ]
    killed = {suite.log: suite.killed for suite in started if suite.killed}
    return failed, killed


def report_build_failure(log):
    print(f"Mutation load could not build the workspace: {log}", file=sys.stderr)
    print(log.read_text(errors="replace"), file=sys.stderr)


def failing_tests(text):
    """Tests that failed: those a failed program listed at its end, and those that failed
    in a program that crashed or was killed before that."""
    listed = (line.strip() for names in FAILURES.findall(text) for line in names.splitlines())
    return {*listed, *FAILED_TEST.findall(text)}


def stuck_tests(text):
    """Tests that libtest reported running over 60 seconds and that never finished, or,
    where one test thread ran them, the test that was running at the end."""
    slow = set(SLOW_TEST.findall(text))
    if slow:
        # Only several threads say so, and they print a test's name once it has ended.
        # Its result can stand apart from it, behind what another test printed.
        ended = r"test {}(?: - should panic)? \.\.\. "
        return {name for name in slow if not re.search(ended.format(re.escape(name)), text)}
    last = None
    for last in ANNOUNCED_TEST.finditer(text):
        pass
    if last and not last[2] and not PROGRAM_ENDED.search(text, last.end()):
        return {last[1]}
    return set()


def report_failures(failed, killed):
    """Names each failing test and target, and each test stuck in a suite killed at a
    timeout, with the number of suites it happened in."""
    summary = (
        ("Failing tests", failed, failing_tests),
        ("Failing test targets", failed, lambda text: set(FAILED_TARGET.findall(text))),
        ("Tests stuck when killed", killed, stuck_tests),
    )
    for title, logs, names_in in summary:
        names = Counter(
            name for log in logs for name in names_in(log.read_text(errors="replace"))
        )
        if names:
            print(f"{title} (failed suites):", file=sys.stderr)
            for name, suites in sorted(names.items()):
                print(f"  {suites:>3}  {name}", file=sys.stderr)
    if killed:
        print("Suites killed at a timeout:", file=sys.stderr)
        for log, timeout in killed.items():
            print(f"  {log}: {timeout}", file=sys.stderr)
    print("Failed suite logs:", file=sys.stderr)
    for log in failed:
        print(f"  {log}", file=sys.stderr)


def report_held(logs):
    """Names each program held past its own timeout for its twin's run, with the number of
    suites that held it: the load came that close to killing a mutant."""
    held = Counter(
        name for log in logs for name in set(HELD.findall(log.read_text(errors="replace")))
    )
    if held:
        print("Programs held past their timeouts for their twins (suites):", file=sys.stderr)
        for name, suites in sorted(held.items()):
            print(f"  {suites:>3}  {name}", file=sys.stderr)


def remove(path):
    if path.exists():
        shutil.rmtree(path)


def unloaded_timeout(root, cargo, environment, warm, logs, timeout_factor):
    """Times one unloaded run of the suite in the warm build, like the mutator's own, and
    returns the mutation timeout it gives, or None if the run failed."""
    started = time.monotonic()
    failed, _ = run_suites(
        root, cargo, environment, [(warm, logs / "baseline.log")], [([], None)],
    )
    if failed:
        report_failures(failed, {})
        return None
    seconds = time.monotonic() - started
    timeout = max(MINIMUM_TIMEOUT, timeout_factor * seconds)
    print(
        f"Unloaded baseline passed in {seconds:.1f}s; "
        f"the mutation timeout is {timeout:.1f}s.",
        file=sys.stderr,
    )
    return timeout


def measure(
    root, cargo, workers, rounds, timeout_factor, stages, timeout=None, programs=None,
):
    target = root / "target"
    scratch = target / "mutation-load"
    # A killed measurement cannot clean up after itself, so never let its builds accumulate.
    remove(scratch)
    history = target / "flake-logs"
    history.mkdir(parents=True, exist_ok=True)
    logs = Path(tempfile.mkdtemp(prefix="run-", dir=history))
    print(f"Mutation load: {workers} workers, {rounds} rounds; logs: {logs}", file=sys.stderr)
    environment = os.environ.copy()
    for key in ("CARGO_TARGET_DIR", "CARGO_BUILD_TARGET_DIR", "CARGO_BUILD_BUILD_DIR"):
        environment.pop(key, None)
    if programs is not None and programs.is_file():
        # As a worker's runs have them: a program too slow under load fails its suite.
        environment["CLIMON2_TEST_PROGRAM_TIMEOUTS"] = str(programs.resolve())
    warm = target / "mutation-tests"
    failed, _ = run_suites(
        root, cargo, environment, [(warm, logs / "warm.log")], [(["--no-run"], None)],
    )
    if failed:
        report_build_failure(failed[0])
        return 1
    if timeout is None:
        timeout = unloaded_timeout(root, cargo, environment, warm, logs, timeout_factor)
        if timeout is None:
            return 1
    else:
        print(
            f"The mutation timeout is {timeout:.1f}s, from the stage timeouts' "
            "unloaded run of the suite.",
            file=sys.stderr,
        )
    twins = None
    if {"CLIMON2_TEST_JOBS", "CLIMON2_TEST_PROGRAM_TIMEOUTS"} <= environment.keys():
        # As in a worker: the programs' timeouts, held to their twins' runs in the warm
        # build, bound each stage, which then has no timeout of its own.
        stages = [(arguments, None) for arguments, _ in stages]
        twins = (warm, timeout_factor)
        print(
            "Each test program has its own timeout, held to its twin's run in the warm "
            "build; the stages have none.",
            file=sys.stderr,
        )
    for arguments, stage_timeout in stages:
        if stage_timeout is not None:
            print(
                f"Stage `{' '.join(arguments)}` timeout: {stage_timeout:.1f}s.", file=sys.stderr,
            )
    try:
        scratch.mkdir()
        builds = [scratch / f"worker-{worker}" for worker in range(1, workers + 1)]
        for build in builds:
            subprocess.run(["cp", *COPY, str(warm), str(build)], check=True)
        for round_number in range(1, rounds + 1):
            started = time.monotonic()
            suites = [(build, logs / f"r{round_number}-{build.name}.log") for build in builds]
            failed, killed = run_suites(
                root, cargo, environment, suites, stages + [([], None)], timeout, twins,
            )
            print(
                f"Mutation load round {round_number}/{rounds}: "
                f"{len(failed)}/{workers} suites failed "
                f"in {time.monotonic() - started:.1f}s",
                file=sys.stderr,
            )
            report_held([log for _, log in suites])
            if failed:
                report_failures(failed, killed)
                return 1
    finally:
        remove(scratch)
    return 0


def terminate(signum, _frame):
    # Unwinds through the cleanup that kills running suites and removes worker builds.
    raise SystemExit(128 + signum)


def main():
    for signum in (signal.SIGTERM, signal.SIGHUP):
        # An inherited SIG_IGN (as `nohup` sets) stays: that caller asked to keep running.
        if signal.getsignal(signum) is not signal.SIG_IGN:
            signal.signal(signum, terminate)
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("cargo")
    parser.add_argument("--workers", type=positive_integer, required=True)
    parser.add_argument("--rounds", type=positive_integer, required=True)
    parser.add_argument("--timeout-factor", type=positive_number, required=True)
    parser.add_argument("--stage-timeouts", type=Path, required=True)
    args = parser.parse_args()
    stages, timeout = load_stages(args.stage_timeouts)
    return measure(
        args.root.resolve(), args.cargo, args.workers, args.rounds, args.timeout_factor,
        stages, timeout, Path(f"{args.stage_timeouts}.programs"),
    )


if __name__ == "__main__":
    raise SystemExit(main())
