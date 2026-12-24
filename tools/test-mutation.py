"""Fail fast on relevant tests; only the full workspace can certify a survivor.

Without arguments, runs a mutant's test stages: workspace library tests, then the mutated
crate's integration tests, then the suite, which is the full workspace. The first failing
stage kills the mutant.

Where only part of the workspace builds (Windows so far), `CLIMON2_MUTATION_SUITE` names
the `cargo test` runs that make up the suite, as a JSON list of argument lists. A mutant
then runs those alone, with no earlier stages: first the runs that name the mutated source's
package, so that its own tests can kill it before any other crate's run, then the rest in
order. A worker with no warm build keeps the suite's order, as a later run may need what an
earlier one builds.

The mutator gives a worker a new overlay for each mutated file it moves to, and removes the
old one. A worker's build does not go with it. Elsewhere than on Windows each mutant's run
ends by moving the build out of the overlay, into `kept-worker-N` beside it, and the
worker's next run moves it back to the same path, so Cargo sees one path throughout. Where
that run's mutant is another file's, the build is first made what a new copy of the warm
build would be: whatever differs from the warm build is replaced from it, and the rest, by
far the most, stays. So a mutant is built and judged from the same files as with a new
copy. A run the mutator kills leaves its build in the overlay, and a worker that moves to
another file then copies the warm build whole.

On Windows a worker's build is kept under `target/mutation-kept/<worker>`, and
Cargo runs there through a junction that points at the worker's current overlay. Cargo sees
one path whatever overlay is behind it, so a worker copies the warm build once and builds
only what a mutant changed, instead of copying and rebuilding for every file. Cargo takes a
source as unchanged while it is no newer than what was built from it, and a file a mutant
changed returns to its original with its original time. So when a worker's mutated file is
another than its last one, it first has Cargo forget what it built of the last one's
package. A kept build starts again when `Cargo.lock` or the toolchain file changes, which
is what leaves old files behind.

A build that starts again takes minutes on a loaded machine, and the mutator ends a
mutant's whole run, its build included, at a limit it takes from a run in the warm build.
So before the mutator starts, `check-mutation-workspace.py` has `warm_workers` build each
worker's kept build with unchanged source, under no limit (#2168). A mutant's build then
makes only what the mutant changed.

Where `CLIMON2_MUTATION_RUNS` gives the mutated file runs of its own, as a JSON object of
workspace-relative paths, with `/` between their parts, to lists of `cargo test` argument
lists, the mutant runs those alone, in that order, with no earlier stage and no other run
of the suite: `xtask` chooses them by the file (`xtask/src/mutant_runs.rs`). Such a run
that the measurement did not time has no timeout of its own; the suite's still ends the
whole run. A file it does not name keeps the stages above.

With `ROOT CARGO TIMEOUT_FACTOR STAGE_TIMEOUTS SOURCE...`, run from ROOT, times each
earlier stage of the given sources once, then the suite, unloaded in the warm
`target/mutation-tests` build. It writes each earlier stage's timeout, and the suite's
under the key `suite`, to the STAGE_TIMEOUTS file: TIMEOUT_FACTOR times that run, at least
two seconds, as the mutator times the whole command. Each run of a named suite gets a
timeout of its own as well, at least a minute, so that a mutant that makes one crate's
tests hang is killed after that run's time, not the whole suite's. A run that names a
package's unit tests and integration tests is made as two for the same reason: a hang in
the unit tests, which take a second, need not wait out the integration tests' time.
Without sources nothing is mutated, so nothing is timed.

With `sweep DIRECTORY...`, kills every process whose executable lies under one of the
directories, with its descendants, and fails if any outlives the sweep. The quality jobs
sweep their workspace's `target` before and after each gate, cancelled or not: a run the
runner kills ends before its own sweep, and the runner's one pass over the processes its
job started kills only those it lists, so a test process forking as it went once left a
thousand children, and a daemon that cleared its environment escaped it (#1748).

The mutator runs the unmutated suite itself, with no arguments and unloaded, before its
workers start. When `CLIMON2_MUTATION_MEASURE` gives a timeout factor, that run does the
timing: it writes the suite's timeouts to the file `CLIMON2_MUTATION_STAGE_TIMEOUTS`
names, so the suite is not run once more only to be timed. It times no earlier stage, so
it serves where the suite is named.

That run, the mutator's baseline, has unchanged code, so a test program that takes longer
than it did when it was measured is slow, not wrong: the load of a shared machine stretched
it, and it is its own twin (#1750). So its test programs never get their measured timeouts.
Where `CLIMON2_TEST_JOBS` has `parallel-tests.py` run them, it is held to none of the
timeouts below either, whatever the stage timeouts file says: no stage timeout and no
deadline for the whole run. Only a hung program is ended, at the limit `parallel-tests.py`
gives a program with no timeout of its own. Without it, nothing else would end a hung run,
so the stage timeouts still apply.

When `CLIMON2_MUTATION_STAGE_TIMEOUTS` names that file, each stage of a mutant is built
first and its tests then run under a timeout: an earlier stage's own, and for the tests of
the run as a whole the suite's. Builds do not count: a slow one once could use up the
suite's time, and the tests after it were ended at once and passed for hung (#2174). The
mutator's own timeout covers builds and tests, and is longer, so a hung test is ended here
first. A stage that outlives its timeout fails, so the mutator counts the mutant as killed. Where the test
programs have timeouts of their own (below), an earlier stage has none: they bound it.

When `CLIMON2_MUTATION_TIMINGS` names a file, each stage of a mutant appends a line to it
for its build and one for its tests: the time, the worker, the mutated source, the stage,
`build` or `test`, the seconds it took and its exit status, separated by tabs. It shows
which stage killed each mutant and what it cost. Each copy of the warm build notes a line
too, on Linux and macOS with a failed copy's status, as the stage `warm build` and `copy`,
and so does each kept build brought back to it, as `kept build` and `copy`.
`mutation-timings.py` summarizes the file.

The mutator counts any run of this script that fails as a kill, whatever failed. So when
`CLIMON2_MUTATION_RECORD` names a folder, each mutant's run writes a file of its own there,
which `cargo xtask` holds the mutator's kills to (`xtask/src/mutation_record.rs`, #1886).
A build that fails kills its mutant only where Cargo says a crate could not be compiled.
Any other failure, such as a command Cargo refuses, says nothing of the mutant, and is
recorded as a failure of the run (#2174).
Its first line is the mutated source and the mutant's line, and the last of the others
says how the run ended: `killed` by a stage's build or tests, or `passed`; `failed`, with
the reason, where anything else went wrong; or, where the mutator's own timeout killed the
script, what it was doing. Before each thing it does, a line says how many seconds into the
run it began, and before a test how many seconds it was given; and the baseline writes the mutator's timeout, in seconds, to a file named
`limit`, so a run ended in its build can be reported with how long the build had taken
(#2168). The first such failure also leaves a file named `failed`, and
every later run ends at once as `skipped`: the gate has failed, and need not go on to say
so.

A copy of the warm build leaves out its `tmp`, `CARGO_TARGET_TMPDIR`, and has an empty one.
Tests make their folders there, and the twins of a mutant's test programs run in the warm
build while other workers copy it, where `cp` fails on a file that vanishes under it.

Where `CLIMON2_TEST_JOBS` gives a number, every run of tests here goes through
`parallel-tests.py`, which runs that many test programs at once and, in a stage, stops at
the first that fails. The measurement then also notes how long each test program took,
and writes each one's timeout, TIMEOUT_FACTOR times its longest run and at least ten
seconds, to the file named as STAGE_TIMEOUTS with `.programs` added. Every later run that
is given the stage timeouts gives the test programs those: a mutant that makes one
program hang is killed at that program's timeout, not at its stage's, which is ten times
the run of every program in the stage. Those timeouts are measured unloaded, and the
workers' load can stretch an unchanged program past one (#1568). So a mutant's runs are
told, as `CLIMON2_TEST_TWIN`, where its build's folders lie in the unchanged warm build,
and the timeout factor (`CLIMON2_MUTATION_TIMEOUT_FACTOR`): `parallel-tests.py` holds a
program that outlives its timeout to the factor times its twin's run there.

While it times the earlier stages, the measurement has `parallel-tests.py` report each
crate's unit-test program that takes over a second unloaded, with its slowest tests
(`Slow unit tests: ...`): that program's run, times ten, is what each mutant that makes
it wait costs.

Each stage's tests, measured or not, write to a file rather than to the caller's pipe, and
get a temporary directory of their own, named in `TMPDIR`, `TMP`, `TEMP` and
`CLIMON2_TEST_TMP`, where a test build of the product also puts its runtime directories. It
is removed when the stage ends. When the mutator kills this script at its own timeout, the
directory is left in the run's directory, which `cargo xtask` removes when the run ends (#978). When they end or time out, every process they
started is killed:
their descendants, and any process whose executable lies in the stage's build or temporary
directory, with its descendants. That finds a daemon that left its session, which a
process group does not, and whose parent has exited (#401). On Linux this process also
adopts orphans, so descent alone finds them. It reaps them while the tests run, as an
orphan a test kills stays a zombie until reaped, and a test may wait for it to be gone.

On Linux a run of tests is also ended once its processes together hold more memory than
its limit, MEMORY_LIMIT_MIB or the MiB that `CLIMON2_MUTATION_MEMORY_LIMIT` names. One
mutant's test program once grew to 35 GB, which the runner's own limit of 40 GB allowed,
and took the PC's memory (#2037). The run's status is then OUT_OF_MEMORY, so the mutant
counts as killed, as at a timeout, and the output and the mutant's record say what held
the memory. An unmutated run fails the same way, and so fails the gate. What counts is the
memory the processes hold, swapped out or not, with what several of them share counted
once. It is not the address space they reserve, nor the pages of files, which the system
can drop. Files the tests write in a temporary folder kept in memory count for the
runner's limit alone. The processes are looked at about twice a second, so a run can pass
its limit by what it takes until the next look, which a loaded machine puts off. A build
made for a stage before its tests run has no such limit. On Windows and macOS there is none.

The time a run's tests take and its stages' timeouts are read on the system's monotonic clock,
unless `CLIMON2_MUTATION_CLOCK` names a hook clock file, which a test writes as
`climon2_platform::hook_clock`'s still form: `=` and a number of milliseconds. The clock
then stands at that time, from 0 until the file first says one, and moves only when the
test writes another, so a timeout ends a stage only when the test says it has passed
(#1722).
"""

from collections import defaultdict
from concurrent.futures import ThreadPoolExecutor
from contextlib import suppress
import ctypes
import functools
import hashlib
import itertools
import json
import os
from pathlib import Path
import shutil
import signal
import stat
import subprocess
import sys
import tempfile
import time
import traceback
from typing import NamedTuple, Optional
import uuid

MINIMUM_TIMEOUT = 2.0
# The least timeout of one run of a named suite: some take a fraction of a second unloaded,
# and a loaded machine must not kill a mutant such a run would have let live.
NAMED_MINIMUM_TIMEOUT = 60.0
# The least timeout of one test program: most take well under a second unloaded.
PROGRAM_MINIMUM_TIMEOUT = 10.0
# How long a crate's unit-test program may take unloaded before the measurement reports
# it: one that takes a second has the least timeout with the usual factor of ten, and
# every second more is ten seconds more for each mutant that makes the program wait.
UNIT_PROGRAM_BUDGET = 1.0
TARGET = "target/mutation-tests"
# Where each Windows worker's build is kept from one mutated file to the next.
KEPT = "target/mutation-kept"
# The key of the suite's timeout in the stage timeouts file.
SUITE = "suite"
# What tests write in a build, `CARGO_TARGET_TMPDIR`: no copy of the build takes it.
SCRATCH = "tmp"
# The variable that names the folder of the mutants' run records.
RECORD = "CLIMON2_MUTATION_RECORD"
# The file in that folder that holds the mutator's timeout for a mutant's whole run.
LIMIT = "limit"
# What Cargo says where a crate does not compile, in whatever colour: it exits with the same
# status for much else, such as a package it does not find.
NOT_COMPILED = b"could not compile `"
# The option of a run of `cargo test` that builds its tests and runs none.
NO_RUN = "--no-run"
# How much of what such a build said its report holds, in characters.
REPORTED = 500
# What the timings file calls a copy of the warm build, and a kept build brought back to it.
WARM = "warm build"
RENEWED = "kept build"
# How deep in a build a folder is replaced whole where anything in it differs: one crate's
# in `debug/incremental`, `debug/.fingerprint` or `debug/build`.
WHOLE_DEPTH = 3
# The most paths one `cp` is given, well inside the system's limit on a command's length.
COPY_BATCH = 1000
# A stage killed at its timeout exits as `timeout` does.
TIMED_OUT = 124
# A dying process can start another, so a sweep repeats until none is left.
SWEEP_ROUNDS = 100
SWEEP_PAUSE = 0.05
# How often a stage's wait reaps adopted orphans.
REAP_PAUSE = 0.02
PR_SET_CHILD_SUBREAPER = 36
WINDOWS_STILL_ACTIVE = 259
# The status of a run of tests ended for its memory: a shell's for a process the system killed.
OUT_OF_MEMORY = 137
# The variable that gives the memory limit, in MiB, and the limit where it is not set. What
# it was chosen from is in docs/for-humans/quality-runners.md, "Memory".
MEMORY_LIMIT = "CLIMON2_MUTATION_MEMORY_LIMIT"
MEMORY_LIMIT_MIB = 4096
# How many of a wait's rounds, each REAP_PAUSE long, go by between two looks at the memory.
MEMORY_ROUNDS = 25
# How many of the processes that hold the most memory a report names.
LARGEST = 3
# The variable that names a test's hook clock file.
CLOCK = "CLIMON2_MUTATION_CLOCK"


class Build(NamedTuple):
    """Where a run builds: the folder Cargo runs in, or None for this process's own; Cargo's
    target folder; whether that held a warm build when the run began; and for a mutant's
    build, each of its folders paired with the same folder of the unchanged build."""
    folder: Optional[Path]
    target: Path
    warm: bool
    unchanged: tuple = ()


# The build of a run that is no worker's: in place, in the warm build.
IN_PLACE = Build(None, Path(TARGET), True)


def is_overlay(workspace):
    """Whether `workspace` is a mutator worker's overlay, so that a run there is a mutant's."""
    return (
        workspace.name.startswith("worker-")
        and workspace.parent.name.startswith("run-")
        and workspace.parent.parent.name == "mutation-workers"
    )


def mutated_source(workspace):
    if not is_overlay(workspace):
        return None
    sources = []
    # The walk never enters a symlinked directory, so only private copies are found.
    for directory, children, files in os.walk(workspace):
        children[:] = [name for name in children if name not in ("target", ".git", ".metrics")]
        for name in files:
            path = Path(directory) / name
            if (
                path.suffix == ".rs"
                and "src" in path.relative_to(workspace).parts
                and not path.is_symlink()
            ):
                sources.append(path)
    if len(sources) != 1:
        raise RuntimeError(f"expected one private mutated Rust source, found {sources}")
    return sources[0]


def package(source):
    """The folder of the package that holds `source`."""
    return next(
        parent for parent in source.parents
        if (parent / "Cargo.toml").is_file()
    )


def early_stages(source):
    """The stages that can kill a mutant of `source` before the suite runs."""
    yield ["--lib"]
    targets = sorted((package(source) / "tests").glob("*.rs"))
    if targets:
        yield [item for target in targets for item in ("--test", target.stem)]


def long(path):
    """`path` in the extended-length form, which passes Windows' 260-character limit."""
    return "\\\\?\\" + str(path.resolve())


def seeded(baseline, target):
    """Gives `target` the warm build in `baseline`, but none of its tests' folders, and
    returns whether it has one."""
    if target.exists():
        return True
    if not baseline.is_dir():
        print("No baseline artifact cache; building a cold mutation worker.", file=sys.stderr)
        return False
    if sys.platform == "win32":
        # No cp. copy2 keeps the modification times Cargo's freshness checks read, and
        # extended-length paths pass the 260-character limit a worker's build reaches.
        def copy_tree():
            top = long(baseline)
            shutil.copytree(
                top, long(target), symlinks=True,
                ignore=lambda folder, _: [SCRATCH] if folder == top else [],
            )
            (target / SCRATCH).mkdir()
            return 0

        timed_status(WARM, "copy", copy_tree)
        return True
    target.mkdir(parents=True)
    (target / SCRATCH).mkdir()
    parts = [str(path) for path in sorted(baseline.iterdir()) if path.name != SCRATCH]
    if parts:
        copy = copying(parts, target)
        code = timed_status(WARM, "copy", lambda: subprocess.run(copy).returncode)
        if code:
            raise subprocess.CalledProcessError(code, copy)
    return True


def copying(paths, folder):
    """The command that copies `paths` into `folder`, times and all, sharing their blocks
    where the file system can."""
    options = ["-cRp"] if sys.platform == "darwin" else ["-a", "--reflink=auto"]
    return ["cp", *options, *paths, str(folder)]


def renew(baseline, target):
    """Makes the build `target`, once a copy of the warm build `baseline`, what a new copy
    would be, and notes how long that took."""
    failure = []

    def work():
        try:
            empty(target / SCRATCH)
            replace_differing(baseline, target, 1)
        except subprocess.CalledProcessError as error:
            failure.append(error)
            return error.returncode
        return 0

    if timed_status(RENEWED, "copy", work):
        raise failure[0]


def empty(folder):
    """Leaves `folder` there, with nothing in it."""
    if folder.exists():
        shutil.rmtree(folder)
    folder.mkdir()


def replace_differing(source, copy, depth):
    """Replaces from the folder `source` whatever differs in `copy`, `depth` levels into a
    build, removes what `source` lacks, and gives `copy` its times. A build's `tmp` is no
    part of either."""
    wanted, held = (entries(folder, depth) for folder in (source, copy))
    missing = []
    for name, entry in held.items():
        if name not in wanted:
            remove(entry)
    for name, entry in wanted.items():
        mine = held.get(name)
        if mine is not None and depth < WHOLE_DEPTH and is_folder(entry) and is_folder(mine):
            replace_differing(entry.path, mine.path, depth + 1)
        elif mine is None or not alike(entry, mine):
            if mine is not None:
                remove(mine)
            missing.append(entry.path)
    for start in range(0, len(missing), COPY_BATCH):
        subprocess.run(copying(missing[start:start + COPY_BATCH], copy), check=True)
    times = os.stat(source)
    os.utime(copy, ns=(times.st_atime_ns, times.st_mtime_ns))


def entries(folder, depth):
    """What `folder`, `depth` levels into a build, holds, by name, without the build's `tmp`."""
    with os.scandir(folder) as found:
        return {entry.name: entry for entry in found if depth > 1 or entry.name != SCRATCH}


def is_folder(entry):
    return entry.is_dir(follow_symlinks=False)


def remove(entry):
    if is_folder(entry):
        shutil.rmtree(entry.path)
    else:
        os.unlink(entry.path)


def alike(first, second):
    """Whether two entries hold the same: files by their kind, permissions, size and time of
    last change to the nanosecond, which a copy keeps and any write to a file moves; links by
    where they point; and folders by all they hold."""
    one, other = (entry.stat(follow_symlinks=False) for entry in (first, second))
    if one.st_mode != other.st_mode:
        return False
    if stat.S_ISLNK(one.st_mode):
        return os.readlink(first.path) == os.readlink(second.path)
    if one.st_mtime_ns != other.st_mtime_ns:
        return False
    if not stat.S_ISDIR(one.st_mode):
        return one.st_size == other.st_size
    # Only the top of a build has a `tmp` that is not compared.
    ours, theirs = (entries(entry.path, WHOLE_DEPTH) for entry in (first, second))
    return ours.keys() == theirs.keys() and all(
        alike(entry, theirs[name]) for name, entry in ours.items()
    )


def build_of(cargo, workspace, source):
    """Where the worker at `workspace` builds its mutant of `source`."""
    root = workspace.parents[3]
    if sys.platform == "win32":
        return kept_build(cargo, root, workspace, source)
    take_up(root / TARGET, workspace, source.relative_to(workspace).as_posix())
    warm = seeded(root / TARGET, workspace / TARGET)
    return Build(None, Path(TARGET), warm, ((str(workspace), str(root)),))


def put_aside(workspace):
    """Where the worker at `workspace` keeps its build between two mutants' runs, and the
    note of the file whose mutants it was last made from. The mutator removes both with the
    run's other folders."""
    kept = workspace.with_name(f"kept-{workspace.name}")
    return kept / "build", kept / "mutated"


def take_up(baseline, workspace, mutated):
    """Moves the build the worker at `workspace` put aside back into its overlay, ready for
    a mutant of the file `mutated`: a build made from another file's mutants is first
    renewed from the warm build `baseline`."""
    build, last = put_aside(workspace)
    target = workspace / TARGET
    if target.exists() or not build.exists():
        return
    if last.read_text() != mutated:
        # A renewal cut short leaves the note as it was, so the next run makes it again.
        renew(baseline, build)
        last.write_text(mutated)
    target.parent.mkdir(parents=True, exist_ok=True)
    build.rename(target)


def put_away(workspace, mutated):
    """Moves the build of the worker at `workspace`, which holds a mutant of `mutated`, out
    of the overlay, which the mutator removes before the worker's next file. A build made
    with no warm build stays: nothing could renew it."""
    build, last = put_aside(workspace)
    target = workspace / TARGET
    warm = workspace.parents[3] / TARGET
    if sys.platform == "win32" or not (target.exists() and warm.is_dir()):
        return
    build.parent.mkdir(exist_ok=True)
    last.write_text(mutated)
    target.rename(build)


def kept_build(cargo, root, workspace, source):
    """The kept build of the Windows worker at `workspace`, pointed at that overlay and
    ready for a mutant of `source`."""
    folder, target, last = kept_place(root, workspace.name, workspace)
    forget_last(cargo, folder, target, last, source.relative_to(workspace).as_posix())
    unchanged = ((str(target), str(root / TARGET)), (str(folder), str(root)))
    return Build(folder, target, seeded(root / TARGET, target), unchanged)


def kept_place(root, worker, overlay):
    """The folder Cargo runs in for the Windows worker named `worker`, pointed at `overlay`;
    its kept build's folder, with no outdated build in it; and the note of the file that
    build last held a mutant of."""
    kept = root / KEPT / worker
    kept.mkdir(parents=True, exist_ok=True)
    folder = junction(kept / "w", overlay)
    target, last = kept / "t", kept / "mutated"
    discard_outdated(root, target, kept / "sources", last)
    return folder, target, last


def warm_workers(cargo, root, overlay, count, sources):
    """Makes the kept builds of the first `count` Windows workers warm, all at once as the
    workers would: each holds every test build that mutants of `sources` run, made from
    the unchanged source in `overlay`. Returns the first failed build's status, or 0."""
    runs = runs_of(sources)
    work = lambda number: warm_worker(cargo, root, overlay, f"worker-{number}", runs)
    with ThreadPoolExecutor(count) as pool:
        return next(filter(None, pool.map(work, range(count))), 0)


def warm_worker(cargo, root, overlay, worker, runs):
    """Makes the kept build of `worker` hold the test builds of `runs`, says how long that
    took, and returns the first failed build's status, or 0."""
    started = time.monotonic()
    folder, target, last = kept_place(root, worker, overlay)
    if last.is_file():
        # Whatever it holds of its last mutant goes, and it then holds none.
        forget_last(cargo, folder, target, last, "")
        last.unlink()
    seeded(root / TARGET, target)
    ready = time.monotonic()
    for selection in runs:
        command = cargo_test(cargo, selection, target)
        with tempfile.TemporaryFile() as output:
            build = lambda: subprocess.run(
                building(command), cwd=folder, stdout=output, stderr=subprocess.STDOUT,
            ).returncode
            code = timed_status(f"{worker} {name(selection)}", "build", build)
            if code:
                output.seek(0)
                text = output.read().decode(errors="replace")
                print(f"{text}\nThe unchanged build of {worker} failed.", file=sys.stderr)
                return code
    print(
        f"Made the build of {worker} warm: {ready - started:.1f}s to copy or clean, "
        f"{time.monotonic() - ready:.1f}s to build.",
        file=sys.stderr, flush=True,
    )
    return 0


def runs_of(sources):
    """Every run that mutants of `sources`, workspace-relative paths, make, each once: a
    source's own where it has them, and otherwise the suite's."""
    given = json.loads(os.environ.get("CLIMON2_MUTATION_RUNS", "{}"))
    found = []
    for source in sources:
        for selection in given.get(source) or selections():
            found += [part for part in parts(selection) if part not in found]
    return found


def junction(link, overlay):
    """Points the junction `link` at `overlay`, and returns it."""
    import _winapi
    if os.path.lexists(link):
        # Removes the junction alone, never what it pointed at.
        os.rmdir(link)
    _winapi.CreateJunction(str(overlay), str(link))
    return link


def discard_outdated(root, target, seal, last):
    """Removes the kept build `target`, and `last`, the note of what it last held a mutant
    of, unless the build was made under this lock file and toolchain file, which `seal`
    records: either changing leaves the old build's files behind for good."""
    parts = [root / "Cargo.lock", root / "rust-toolchain.toml"]
    now = hashlib.sha256(
        b"".join(part.read_bytes() for part in parts if part.is_file())
    ).hexdigest()
    if target.exists() and not (seal.is_file() and seal.read_text() == now):
        shutil.rmtree(long(target))
        last.unlink(missing_ok=True)
    seal.write_text(now)


def forget_last(cargo, folder, target, last, mutated):
    """Has Cargo forget what the build `target` holds of the package whose source it last
    held a mutant of, which `last` records, unless that source is `mutated`: the mutator
    writes a mutant's file anew, so Cargo rebuilds what holds it, but a file that went
    back to its original has its original time, and Cargo would take what was built from
    its mutant as built from it. If Cargo cannot forget, the whole build goes."""
    before = last.read_text() if last.is_file() else mutated
    if before != mutated and target.exists():
        package = before.split("/src/")[0].rsplit("/", 1)[-1]
        clean = [cargo, "clean", "--locked", "-p", package, "--target-dir", str(target)]
        if subprocess.run(clean, cwd=folder, stdout=sys.stderr).returncode:
            shutil.rmtree(long(target))
    last.write_text(mutated)


def name(selection):
    """A stage's key in the stage timeouts file."""
    return " ".join(selection)


def cargo_test(cargo, selection, target=TARGET):
    return [*test_runner(cargo), *selection, "--locked", "--target-dir", str(target)]


def building(command):
    """The `cargo test` run `command` as one that only builds: Cargo refuses a second
    `--no-run`, which some of a mutant's own runs already hold."""
    return command if NO_RUN in command else [*command, NO_RUN]


def test_runner(cargo):
    """The start of a command that takes `cargo test`'s arguments: `cargo test` itself,
    which runs one test program at a time, or where `CLIMON2_TEST_JOBS` gives a number,
    `parallel-tests.py`, which runs that many at once."""
    jobs = os.environ.get("CLIMON2_TEST_JOBS")
    if jobs is None:
        return [cargo, "test"]
    script = Path(__file__).resolve().with_name("parallel-tests.py")
    return [sys.executable, str(script), cargo, jobs]


def names(selection, package):
    """Whether `selection` tests the package named `package`."""
    return any(pair == ("-p", package) for pair in zip(selection, selection[1:]))


def parts(selection):
    """`selection` as the runs made of it: one that names both a package's own targets
    (`--lib`, `--bins`) and integration tests is two, the unit tests first. They are the
    same tests, but each run then has a timeout of its own, and the unit tests' is short."""
    own = [argument for argument in selection if argument in ("--lib", "--bins")]
    if not own or "--test" not in selection:
        return [selection]
    first = selection.index("--test")
    packages = [argument for argument in selection[:first] if argument not in own]
    return [packages + own, packages + selection[first:]]


def selections():
    """The suite's runs, in its order."""
    text = os.environ.get("CLIMON2_MUTATION_SUITE")
    named = [["--workspace"]] if text is None else json.loads(text)
    return [part for selection in named for part in parts(selection)]


def suite(cargo, first=None, target=TARGET):
    """The suite's `cargo test` runs into `target`, as `(name, command)` pairs: those that
    name the package `first` come first, and each group keeps the suite's order."""
    order = sorted(selections(), key=lambda selection: not names(selection, first))
    return [(name(selection), cargo_test(cargo, selection, target)) for selection in order]


def passed_builds(cargo, first, target):
    """The builds of the runs that those naming the package `first` moved past, as
    `(name, command)` pairs. A test may start a program that an earlier run builds, and a
    kept build holds that program as an earlier mutant or gate left it, or not at all."""
    order = selections()
    moved = [at for at, selection in enumerate(order) if names(selection, first)]
    return [
        (name(selection), building(cargo_test(cargo, selection, target)))
        for selection in order[:max(moved, default=0)]
        if not names(selection, first)
    ]


def earlier(cargo, sources):
    """The earlier stages of `sources`, each once, as `(name, command)` pairs; none where
    the suite is only part of the workspace."""
    if "CLIMON2_MUTATION_SUITE" in os.environ:
        return []
    workspace = cargo_test(cargo, ["--workspace"])
    stages = {}
    for source in sources:
        for selection in early_stages(source):
            stages.setdefault(name(selection), workspace + selection)
    return list(stages.items())


def chosen(workspace, source):
    """The runs `CLIMON2_MUTATION_RUNS` gives a mutant of `source`, the mutated file in
    `workspace`, or None where it gives none."""
    text = os.environ.get("CLIMON2_MUTATION_RUNS")
    if text is None:
        return None
    return json.loads(text).get(source.relative_to(workspace).as_posix())


def stages(cargo, workspace, source):
    """Where the run in `workspace` builds, the builds its stages need first, and its
    stages: a mutant's of `source`, or with none the unmutated suite's."""
    if source is None:
        return IN_PLACE, [], suite(cargo)
    build = build_of(cargo, workspace, source)
    own = chosen(workspace, source)
    if own is not None:
        # Each run builds what its tests need, so no run is moved past.
        runs = [part for selection in own for part in parts(selection)]
        return build, [], [(name(run), cargo_test(cargo, run, build.target)) for run in runs]
    first = package(source).name if build.warm else None
    runs = earlier(cargo, [source]) + suite(cargo, first, build.target)
    # Only a kept build outlives the gate's own baseline, which a copy starts from.
    kept = build.folder is not None
    return build, passed_builds(cargo, first, build.target) if kept else [], runs


def stage_timeouts():
    path = os.environ.get("CLIMON2_MUTATION_STAGE_TIMEOUTS")
    if path is None:
        return {}
    return {
        selection: float(timeout)
        for selection, timeout in json.loads(Path(path).read_text()).items()
    }


def programs_timed():
    """Whether each test program of a stage runs under a timeout of its own, which
    `parallel-tests.py` holds to the run of its twin in the unchanged build."""
    programs = program_timeouts(os.environ.get("CLIMON2_MUTATION_STAGE_TIMEOUTS"))
    return "CLIMON2_TEST_JOBS" in os.environ and programs is not None and programs.is_file()


class HookClock:
    """The time, in seconds, the hook clock file `path` last said: 0 until it says one. A
    file that is missing, being replaced or holds no `=` and number keeps the last time."""

    def __init__(self, path):
        self.path = Path(path)
        self.seconds = 0.0

    def __call__(self):
        with suppress(OSError, ValueError):
            text = self.path.read_text(encoding="utf-8").strip()
            if text.startswith("="):
                self.seconds = int(text[1:]) / 1000
        return self.seconds


def timeout_clock():
    """The clock that times the run's tests and its stages' timeouts."""
    path = os.environ.get(CLOCK)
    return time.monotonic if path is None else HookClock(path)


now = timeout_clock()


def limit(own, left):
    """The shorter of a stage's own timeout and what is `left` for the run's tests, each in
    seconds, or None where there is neither."""
    limits = [seconds for seconds in (own, left) if seconds is not None]
    return min(limits, default=None)


class Record:
    """The file in the folder `CLIMON2_MUTATION_RECORD` names that says how this mutant's
    run went; nothing where it names none, or before `open`, as in the mutator's baseline."""

    def __init__(self):
        self.folder = self.path = None
        self.started = now()

    def open(self):
        folder = os.environ.get(RECORD)
        if folder is not None:
            self.folder = Path(folder)
            self.path = self.folder / f"{uuid.uuid4()}.run"

    def note(self, line):
        if self.path is not None:
            with open(self.path, "a", encoding="utf-8") as file:
                file.write(" ".join(line.split()) + "\n")

    def begin(self, what, given=None):
        """Notes that the run now does `what`, how far into the run that is, and the seconds
        it is `given`, where it has a timeout."""
        self.note(f"at {now() - self.started:.1f}")
        if given is not None:
            self.note(f"given {given:.1f}")
        self.note(f"running {what}")

    def has_failure(self):
        """Whether some mutant's run has already failed outside its stages."""
        return self.folder is not None and (self.folder / "failed").exists()

    def fail(self, reason):
        if self.path is not None:
            self.note(f"failed {reason}")
            (self.folder / "failed").touch()


record = Record()


def mutant_line(workspace, source):
    """The first line of the mutated file `source` that is not the original's."""
    original = workspace.parents[3] / source.relative_to(workspace)
    pairs = zip(source.read_bytes().splitlines(), original.read_bytes().splitlines())
    return next((at for at, (new, old) in enumerate(pairs, 1) if new != old), 0)


def mutant(workspace, source):
    """The mutant of `source` in `workspace`, as its record and reports name it."""
    return f"{source.relative_to(workspace).as_posix()}:{mutant_line(workspace, source)}"


def run_mutant():
    """Runs a mutant's stages, and records whether one of them killed it. Its exit status
    alone cannot say so: the mutator takes any failure of this script as a kill."""
    record.open()
    try:
        workspace = Path.cwd()
        source = mutated_source(workspace)
        if record.path is not None:
            record.note(mutant(workspace, source))
        if record.has_failure():
            record.note("skipped another mutant's run failed outside its stages")
            return 1
        record.note("preparing")
        code = run()
        if code == 0:
            record.note("passed")
        return code
    except BaseException as error:
        record.fail("".join(traceback.format_exception_only(error)))
        raise


def run_unmutated():
    """Runs the suite as the mutator's baseline, and records the timeout the mutator then
    gives each mutant's whole run: the factor times this one, at least two seconds."""
    started = now()
    code = run()
    folder = os.environ.get(RECORD)
    factor = os.environ.get("CLIMON2_MUTATION_LIMIT_FACTOR")
    if folder is not None and factor is not None:
        seconds = max(MINIMUM_TIMEOUT, float(factor) * (now() - started))
        (Path(folder) / LIMIT).write_text(f"{seconds:.1f}")
    return code


def run():
    # The rustup proxy pins rustc for nested builds too; tests may substitute Cargo.
    cargo = os.environ.get("CLIMON2_MUTATION_CARGO", "cargo")
    workspace = Path.cwd()
    source = mutated_source(workspace)
    factor = os.environ.get("CLIMON2_MUTATION_MEASURE")
    if source is None and factor is not None:
        return unmutated(cargo, float(factor))
    # The unmutated suite, the mutator's baseline, is slow at worst, never wrong: where
    # `parallel-tests.py` ends a hung program, nothing else need bound it.
    baseline = source is None and "CLIMON2_TEST_JOBS" in os.environ
    timeouts = {} if baseline else stage_timeouts()
    budget = timeouts.get(SUITE)
    if programs_timed():
        # Each program's own timeout bounds a stage; only the limit on the run's tests stays.
        timeouts = {}
    build, builds, runs = stages(cargo, workspace, source)
    code = run_stages(build, builds, runs, timeouts, budget)
    if source is not None:
        put_away(workspace, source.relative_to(workspace).as_posix())
    return code


def run_stages(build, builds, runs, timeouts, budget):
    """Makes `builds`, then runs the stages `runs`, and returns the first failure's status.
    The stages' tests get `budget` seconds in all, where it is given; builds use none."""
    for stage, command in builds:
        code = run_build(stage, "build before", command, build)
        if code:
            return code
    left = budget
    for stage, command in runs:
        timeout = limit(timeouts.get(stage), left)
        only_builds = NO_RUN in command
        # A mutant the gate holds to its record is always built first, so that no command
        # Cargo refuses can look like a failed test.
        if only_builds or timeout is not None or record.path is not None:
            code = run_build(stage, "build", command, build)
            if code:
                return code
        if only_builds:
            continue
        began = now()
        code = run_tests(stage, command, timeout, build)
        if code:
            return code
        if left is not None:
            left = max(0.0, left - (now() - began))
    return 0


def run_build(stage, phase, command, build):
    """Builds what the run `command` tests, and returns 0, or Cargo's status where a crate
    does not compile, which kills the mutant. Any other failure raises. Only tests are
    ended here; a build that hangs is left to the mutator's timeout."""
    def work():
        with tempfile.TemporaryFile() as output:
            code = subprocess.run(
                building(command), cwd=build.folder, stdout=output, stderr=subprocess.STDOUT,
            ).returncode
            output.seek(0)
            said = output.read()
        sys.stdout.flush()
        sys.stdout.buffer.write(said)
        sys.stdout.flush()
        if code and NOT_COMPILED not in said:
            end = " ".join(said.decode(errors="replace").split())[-REPORTED:]
            raise RuntimeError(
                f"the build of `{stage}` failed with status {code}, but no crate failed to "
                f"compile: {end}"
            )
        return code

    return timed_status(stage, phase, work)


def unmutated(cargo, timeout_factor):
    """The mutator's own run of the suite, which measures: it writes the stage timeouts
    file the workers then read, and fails as the suite does."""
    output = Path(os.environ["CLIMON2_MUTATION_STAGE_TIMEOUTS"])
    try:
        measure(cargo, timeout_factor, output, [])
    except subprocess.CalledProcessError as error:
        return error.returncode
    return 0


def timed_status(stage, phase, work, given=None):
    """`work()`'s exit status, with its duration noted in the timings file, if one is named.
    `given` is its timeout, for the mutant's record."""
    started = time.monotonic()
    record.begin(f"{phase} {stage}", given)
    code = work()
    if phase != "copy":
        record.note(f"killed {phase} {stage} exit {code}" if code else "preparing")
    path = os.environ.get("CLIMON2_MUTATION_TIMINGS")
    if path is not None:
        workspace = Path.cwd()
        source = mutated_source(workspace)
        mutated = "-" if source is None else source.relative_to(workspace).as_posix()
        fields = [
            f"{time.time():.0f}", workspace.name, mutated, stage, phase,
            f"{time.monotonic() - started:.1f}", str(code),
        ]
        with open(path, "a", encoding="utf-8") as timings:
            timings.write("\t".join(fields) + "\n")
    return code


def run_tests(stage, command, timeout, build):
    """Runs the tests of `stage`, and returns their status: TIMED_OUT past `timeout`."""
    code = timed_status(stage, "test", lambda: contain(command, timeout, build), timeout)
    if code == TIMED_OUT:
        print(
            f"Killed this run: `{stage}` outlived its {timeout:.1f}s stage timeout",
            file=sys.stderr,
        )
    return code


def contain(command, timeout, build=IN_PLACE):
    """Runs `command` in `build` with its output in a file and a temporary directory of its
    own, and returns its status, TIMED_OUT once it outlives `timeout` seconds, or
    OUT_OF_MEMORY once its processes hold more than the memory limit. However it ends,
    every process it started is gone before this returns, so none holds the mutator's
    pipe. Its test programs get their measured timeouts only where `build` has an
    unchanged twin, a mutant's: a program of the unchanged build is its own twin."""
    scratch = short_directory(Path(tempfile.gettempdir()))
    environment = dict(
        os.environ, TMPDIR=str(scratch), TMP=str(scratch), TEMP=str(scratch),
        CLIMON2_TEST_TMP=str(scratch),
    )
    # A test that runs this script is no mutant of the gate's.
    environment.pop(RECORD, None)
    programs = program_timeouts(os.environ.get("CLIMON2_MUTATION_STAGE_TIMEOUTS"))
    if build.unchanged and programs is not None and programs.is_file():
        environment["CLIMON2_TEST_PROGRAM_TIMEOUTS"] = str(programs.resolve())
        factor = os.environ.get("CLIMON2_MUTATION_TIMEOUT_FACTOR")
        if factor is not None:
            twin = {"factor": float(factor), "builds": build.unchanged}
            environment["CLIMON2_TEST_TWIN"] = json.dumps(twin)
    if "CLIMON2_TEST_JOBS" in environment:
        # The sweep below ends what a failed run of several test programs leaves running.
        environment["CLIMON2_TESTS_ABANDON"] = "1"
    try:
        with tempfile.TemporaryFile() as output:
            process = subprocess.Popen(
                command, stdout=output, stderr=subprocess.STDOUT, env=environment,
                cwd=build.folder,
            )
            memory = Memory()
            try:
                code = wait(process, timeout, memory)
            finally:
                sweep([build.target, scratch])
                process.wait()
            output.seek(0)
            sys.stdout.flush()
            shutil.copyfileobj(output, sys.stdout.buffer)
            sys.stdout.flush()
            if code == OUT_OF_MEMORY and memory.passed is not None:
                report_memory(memory.passed)
    finally:
        shutil.rmtree(scratch, ignore_errors=True)
    return code


def report_memory(passed):
    """Says that this run was ended for its memory, `passed` being what held it: last in the
    output, of which the mutator shows only the end where its baseline fails, and in the
    mutant's record, from which the gate names it."""
    record.note(f"memory {passed}")
    workspace = Path.cwd()
    source = mutated_source(workspace)
    named = "the unmutated code" if source is None else mutant(workspace, source)
    print(f"Stopped for memory: {named}: {passed}", file=sys.stderr, flush=True)


class Memory:
    """The memory the processes this one started hold together, against the limit. `passed`
    says what held it once it was over, and is None until then."""

    def __init__(self):
        self.limit = int(os.environ.get(MEMORY_LIMIT, MEMORY_LIMIT_MIB))
        self.rounds = 0
        self.passed = None

    def over(self):
        """Whether the processes hold more than the limit, looking every MEMORY_ROUNDS calls."""
        self.rounds += 1
        if sys.platform != "linux" or self.rounds % MEMORY_ROUNDS:
            return False
        started = belonging(processes(), os.getpid(), ())
        # Quick to read, and never less than the processes hold together: a page that forked
        # processes share counts for each. Where that is over the limit, the slower reading
        # that divides such a page among them decides.
        for reading in (whole_memory, shared_memory):
            held = {pid: reading(pid) for pid in started}
            total = sum(held.values())
            if total <= self.limit:
                return False
        largest = sorted(held, key=held.get, reverse=True)[:LARGEST]
        listed = ", ".join(f"{held[pid]:.0f} MiB {described(pid)}" for pid in largest)
        self.passed = (
            f"its tests held {total:.0f} MiB of memory, over the limit of {self.limit} MiB; "
            f"the largest of {len(held)} processes: {listed}"
        )
        return True


def whole_memory(pid):
    """The MiB that the process `pid` holds in memory that is not of files, or has swapped
    out, with all of what it shares with other processes."""
    return summed(f"/proc/{pid}/status", (b"RssAnon", b"RssShmem", b"VmSwap"))


def shared_memory(pid):
    """The same with only its share of what it shares: a page that four processes hold
    counts a quarter for each."""
    try:
        return summed(f"/proc/{pid}/smaps_rollup", (b"Pss_Anon", b"Pss_Shmem", b"SwapPss"))
    except PermissionError:
        # A process may hide its memory's layout, but not its size.
        return whole_memory(pid)


def summed(path, names):
    """The sum, in MiB, of the fields `names` of the file `path`, each in KiB: none for a
    process that is gone, or is ending and holds no memory any more."""
    try:
        lines = Path(path).read_bytes().splitlines()
    except (FileNotFoundError, ProcessLookupError):
        return 0.0
    fields = dict(line.split(b":", 1) for line in lines if b":" in line)
    return sum(int(fields.get(name, b"0").split()[0]) for name in names) / 1024


def described(pid):
    """What a report calls the process `pid`: its executable, and the package whose tests
    started it, which Cargo names in the environment of each test program."""
    executable, package = "a process that has ended", None
    with suppress(OSError):
        executable = os.path.basename(os.readlink(f"/proc/{pid}/exe"))
        for variable in Path(f"/proc/{pid}/environ").read_bytes().split(b"\0"):
            if variable.startswith(b"CARGO_PKG_NAME="):
                package = os.fsdecode(variable).split("=", 1)[1]
    return executable if package is None else f"{executable} (tests of {package})"


def program_timeouts(stage_timeouts):
    """The file of each test program's timeout that goes with the stage timeouts file
    `stage_timeouts`, or None where that is None."""
    return None if stage_timeouts is None else Path(f"{stage_timeouts}.programs")


def short_directory(parent):
    """A new directory in `parent`, private to this process, named as briefly as the
    directories already there allow. Tests bind sockets under the temporary directory, and
    a socket path has a budget of 104 to 108 bytes: a Windows runtime test needs the
    caller's own temporary directory plus at most 6 bytes, where `mkdtemp` adds 10 (#415)."""
    for number in itertools.count():
        directory = parent / f"m{number}"
        try:
            directory.mkdir(mode=0o700)
        except FileExistsError:
            continue
        return directory


def wait(process, timeout, memory):
    """`process`'s status, TIMED_OUT once it outlives `timeout` seconds, or OUT_OF_MEMORY
    once `memory` finds what this process started over the limit. Meanwhile reaps the
    orphans this process adopted, so none that dies stays a zombie: a test that kills its
    orphan waits until it is gone."""
    deadline = None if timeout is None else now() + timeout
    while True:
        code = process.poll()
        if code is not None:
            return code
        if deadline is not None and now() >= deadline:
            return TIMED_OUT
        if memory.over():
            return OUT_OF_MEMORY
        reap_adopted(process.pid)
        time.sleep(REAP_PAUSE)


def reap_adopted(spare):
    """Reaps every exited child but `spare`, whose status its Popen collects. Only Linux
    adopts orphans; elsewhere this process's only child is `spare`."""
    if sys.platform != "linux":
        return
    while True:
        try:
            exited = os.waitid(os.P_ALL, 0, os.WEXITED | os.WNOHANG | os.WNOWAIT)
        except ChildProcessError:
            return
        if exited is None or exited.si_pid == spare:
            return
        with suppress(ChildProcessError):
            os.waitpid(exited.si_pid, 0)


class Process(NamedTuple):
    parent: int
    # The executable's path, where it can be read.
    executable: Optional[str]
    # Where a dead parent's ID can be reused for a later process (Windows), the creation
    # time; elsewhere None, as an orphan gets a live parent.
    created: Optional[int]


def adopt_orphans():
    """On Linux, this process's orphaned descendants become its children."""
    if sys.platform == "linux":
        libc = ctypes.CDLL(None, use_errno=True)
        if libc.prctl(PR_SET_CHILD_SUBREAPER, 1, 0, 0, 0) != 0:
            raise OSError(ctypes.get_errno(), "prctl(PR_SET_CHILD_SUBREAPER)")


def sweep(directories):
    """Kills every process this one started, and every process whose executable lies under
    one of `directories`, with their descendants, and returns those still there after the
    last round: none, unless they outlived every round."""
    roots = owned(directories)
    for _ in range(SWEEP_ROUNDS):
        doomed = belonging(processes(), os.getpid(), roots)
        if not doomed:
            return set()
        for pid in doomed:
            kill(pid)
        reap()
        time.sleep(SWEEP_PAUSE)
    print(f"Processes {sorted(doomed)} outlived the stage's cleanup.", file=sys.stderr)
    return doomed


def owned(directories):
    """Each directory as given and resolved, normalized for comparison, ending in a
    separator."""
    return tuple({
        os.path.join(os.path.normcase(path), "")
        for directory in directories
        for path in (os.path.abspath(directory), os.path.realpath(directory))
    })


def belonging(table, me, roots):
    """The processes in `table`, other than `me` and its ancestors, that descend from `me`
    or whose executable lies under one of `roots`, with their descendants."""
    children = defaultdict(list)
    for pid, process in table.items():
        parent = table.get(process.parent)
        if parent is not None and pid != process.parent and started_after(parent, process):
            children[process.parent].append(pid)
    found = set()
    pending = [me] + [
        pid for pid, process in table.items()
        if process.executable is not None
        and os.path.normcase(process.executable).startswith(roots)
    ]
    while pending:
        pid = pending.pop()
        if pid not in found:
            found.add(pid)
            pending.extend(children[pid])
    ancestors = set()
    ancestor = me
    while ancestor is not None and ancestor not in ancestors:
        ancestors.add(ancestor)
        ancestor = table[ancestor].parent if ancestor in table else None
    return found - ancestors


def started_after(parent, child):
    """Whether `parent` can be `child`'s parent, rather than a later process that reused
    the ID of a parent that exited."""
    if parent.created is None or child.created is None:
        return parent.created is None and child.created is None
    return parent.created <= child.created


def processes():
    """Every live process, by ID."""
    if sys.platform == "linux":
        return linux_processes()
    if os.name == "nt":
        return windows_processes()
    return ps_processes()


def linux_processes():
    found = (
        (int(entry.name), linux_process(entry.path))
        for entry in os.scandir("/proc")
        if entry.name.isdigit()
    )
    return {pid: process for pid, process in found if process is not None}


def linux_process(folder):
    """The process whose /proc folder is `folder`, or None for a zombie or a process gone."""
    try:
        # The name before the last ")" is whatever bytes the executable's name held.
        fields = Path(folder, "stat").read_bytes().rsplit(b")", 1)[1].split()
    except OSError:
        return None
    state, parent = fields[:2]
    if state == b"Z":
        return None
    try:
        executable = os.readlink(Path(folder, "exe"))
    except OSError:
        executable = None
    return Process(int(parent), executable, None)


def ps_processes():
    """macOS, where `ps` gives the executable's path as `comm`, as it was run: resolved
    here, since the directories compared with it are resolved (`/var` is `/private/var`).
    The listing leaves out the `ps` that made it, a child of this process that has exited
    by the time anyone could sweep it."""
    lister = subprocess.Popen(
        ["ps", "-axww", "-o", "pid=,ppid=,stat=,comm="],
        stdout=subprocess.PIPE,
        text=True,
    )
    listing, _ = lister.communicate()
    if lister.returncode != 0:
        raise subprocess.CalledProcessError(lister.returncode, lister.args)
    table = {}
    for line in listing.splitlines():
        pid, parent, state, executable = line.split(None, 3)
        if not state.startswith("Z") and int(pid) != lister.pid:
            if os.path.isabs(executable):
                executable = os.path.realpath(executable)
            table[int(pid)] = Process(int(parent), executable, None)
    return table


@functools.cache
def windows():
    """kernel32, typed for the calls here, and the Toolhelp process entry."""
    from ctypes import wintypes

    class Entry(ctypes.Structure):
        _fields_ = [
            ("size", wintypes.DWORD),
            ("usage", wintypes.DWORD),
            ("pid", wintypes.DWORD),
            ("heap", ctypes.c_size_t),
            ("module", wintypes.DWORD),
            ("threads", wintypes.DWORD),
            ("parent", wintypes.DWORD),
            ("priority", ctypes.c_long),
            ("flags", wintypes.DWORD),
            ("name", ctypes.c_wchar * 260),
        ]

    kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
    handle, dword, pointer = wintypes.HANDLE, wintypes.DWORD, ctypes.c_void_p
    signatures = {
        "CreateToolhelp32Snapshot": (handle, [dword, dword]),
        "Process32FirstW": (wintypes.BOOL, [handle, ctypes.POINTER(Entry)]),
        "Process32NextW": (wintypes.BOOL, [handle, ctypes.POINTER(Entry)]),
        "OpenProcess": (handle, [dword, wintypes.BOOL, dword]),
        "GetExitCodeProcess": (wintypes.BOOL, [handle, ctypes.POINTER(dword)]),
        "QueryFullProcessImageNameW": (
            wintypes.BOOL, [handle, dword, wintypes.LPWSTR, ctypes.POINTER(dword)]
        ),
        "GetProcessTimes": (wintypes.BOOL, [handle, pointer, pointer, pointer, pointer]),
        "TerminateProcess": (wintypes.BOOL, [handle, wintypes.UINT]),
        "CloseHandle": (wintypes.BOOL, [handle]),
    }
    for function, (result, arguments) in signatures.items():
        getattr(kernel32, function).restype = result
        getattr(kernel32, function).argtypes = arguments
    return kernel32, Entry


def windows_processes():
    kernel32, Entry = windows()
    snapshot = kernel32.CreateToolhelp32Snapshot(0x2, 0)  # TH32CS_SNAPPROCESS
    if snapshot is None or snapshot == ctypes.c_void_p(-1).value:
        raise ctypes.WinError(ctypes.get_last_error())
    table = {}
    entry = Entry(size=ctypes.sizeof(Entry))
    try:
        listed = kernel32.Process32FirstW(snapshot, ctypes.byref(entry))
        while listed:
            details = windows_details(entry.pid)
            if details is not None:
                table[entry.pid] = Process(entry.parent, *details)
            listed = kernel32.Process32NextW(snapshot, ctypes.byref(entry))
    finally:
        kernel32.CloseHandle(snapshot)
    return table


def windows_details(pid):
    """`(executable, created)`, both None for a process this one cannot open, or None for
    one that has exited."""
    from ctypes import wintypes

    kernel32, _ = windows()
    handle = kernel32.OpenProcess(0x1000, False, pid)  # PROCESS_QUERY_LIMITED_INFORMATION
    if not handle:
        return None, None
    try:
        code = wintypes.DWORD()
        if kernel32.GetExitCodeProcess(handle, ctypes.byref(code)):
            if code.value != WINDOWS_STILL_ACTIVE:
                return None
        path = ctypes.create_unicode_buffer(32768)
        size = wintypes.DWORD(len(path))
        executable = None
        if kernel32.QueryFullProcessImageNameW(handle, 0, path, ctypes.byref(size)):
            executable = path.value
        times = [wintypes.FILETIME() for _ in range(4)]
        created = None
        if kernel32.GetProcessTimes(handle, *map(ctypes.byref, times)):
            created = (times[0].dwHighDateTime << 32) | times[0].dwLowDateTime
        return executable, created
    finally:
        kernel32.CloseHandle(handle)


def kill(pid):
    if os.name != "nt":
        with suppress(ProcessLookupError, PermissionError):
            os.kill(pid, signal.SIGKILL)
        return
    kernel32, _ = windows()
    handle = kernel32.OpenProcess(0x1, False, pid)  # PROCESS_TERMINATE
    if handle:
        kernel32.TerminateProcess(handle, 1)
        kernel32.CloseHandle(handle)


def reap():
    """Collects killed children, adopted orphans among them, so none lingers as a zombie."""
    if os.name == "nt":
        return
    with suppress(ChildProcessError):
        while os.waitpid(-1, os.WNOHANG)[0]:
            pass


def measure(cargo, timeout_factor, output, early):
    """Builds the suite, then times `early`, the earlier stages, and the suite's runs, and
    writes their timeouts to `output`. With `early` None nothing is timed."""
    runs = suite(cargo)
    for _, command in runs:
        subprocess.run(building(command), check=True)
    # The last measurement's are not this one's.
    programs = program_timeouts(output)
    programs.unlink(missing_ok=True)
    times = Path(f"{output}.program-times")
    times.unlink(missing_ok=True)
    os.environ["CLIMON2_TEST_PROGRAM_TIMES"] = str(times.resolve())
    timeouts = {}
    if early is not None:
        # Only the earlier stages hold unit tests alone; the report is `parallel-tests.py`'s.
        os.environ["CLIMON2_TEST_UNIT_BUDGET"] = str(UNIT_PROGRAM_BUDGET)
        for stage, command in early:
            seconds = timed(command)
            timeouts[stage] = max(MINIMUM_TIMEOUT, timeout_factor * seconds)
            print(f"Stage `{stage}` took {seconds:.1f}s unloaded.", file=sys.stderr)
        del os.environ["CLIMON2_TEST_UNIT_BUDGET"]
        named = "CLIMON2_MUTATION_SUITE" in os.environ
        seconds = 0.0
        for stage, command in runs:
            took = timed(command)
            seconds += took
            if named:
                timeouts[stage] = max(NAMED_MINIMUM_TIMEOUT, timeout_factor * took)
                print(f"Suite run `{stage}` took {took:.1f}s unloaded.", file=sys.stderr)
        timeouts[SUITE] = max(MINIMUM_TIMEOUT, timeout_factor * seconds)
        print(f"The suite took {seconds:.1f}s unloaded.", file=sys.stderr)
    output.write_text(json.dumps(timeouts))
    if times.is_file():
        each = {
            program: max(PROGRAM_MINIMUM_TIMEOUT, timeout_factor * seconds)
            for program, seconds in json.loads(times.read_text()).items()
        }
        programs.write_text(json.dumps(each))
        times.unlink()


def timed(command):
    started = time.monotonic()
    code = contain(command, None)
    if code:
        raise subprocess.CalledProcessError(code, command)
    return time.monotonic() - started


def main(arguments):
    adopt_orphans()
    if not arguments:
        return run_mutant() if is_overlay(Path.cwd()) else run_unmutated()
    if arguments[0] == "sweep":
        return 1 if sweep(arguments[1:]) else 0
    root, cargo, timeout_factor, output, *sources = arguments
    # Without sources nothing is mutated.
    early = earlier(cargo, [Path(root) / source for source in sources]) if sources else None
    measure(cargo, float(timeout_factor), Path(output), early)
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
