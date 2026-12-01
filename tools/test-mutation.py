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

With `ROOT CARGO TIMEOUT_FACTOR STAGE_TIMEOUTS SOURCE...`, run from ROOT, times each
earlier stage of the given sources once, then the suite, unloaded in the warm
`target/mutation-tests` build. It writes each earlier stage's timeout, and the suite's
under the key `suite`, to the STAGE_TIMEOUTS file: TIMEOUT_FACTOR times that run, at least
two seconds, as the mutator times the whole command. Without sources nothing is mutated,
so nothing is timed.

When `CLIMON2_MUTATION_STAGE_TIMEOUTS` names that file, each stage of a mutant is built
first and its tests then run under a timeout: an earlier stage's own, and for the run as
a whole the suite's, so that a mutant's run ends before the mutator's timeout for the
whole command (the factor times its unloaded run of the suite) would kill it. A stage that
outlives its timeout fails, so the mutator counts the mutant as killed.

When `CLIMON2_MUTATION_TIMINGS` names a file, each stage of a mutant appends a line to it
for its build and one for its tests: the time, the worker, the mutated source, the stage,
`build` or `test`, the seconds it took and its exit status, separated by tabs. It shows
which stage killed each mutant and what it cost.

Each stage's tests, measured or not, write to a file rather than to the caller's pipe, and
get a temporary directory of their own. When they end or time out, every process they
started is killed:
their descendants, and any process whose executable lies in the stage's build or temporary
directory, with its descendants. That finds a daemon that left its session, which a
process group does not, and whose parent has exited (#401). On Linux this process also
adopts orphans, so descent alone finds them. It reaps them while the tests run, as an
orphan a test kills stays a zombie until reaped, and a test may wait for it to be gone.
"""

from collections import defaultdict
from contextlib import suppress
import ctypes
import functools
import itertools
import json
import os
from pathlib import Path
import shutil
import signal
import subprocess
import sys
import tempfile
import time
from typing import NamedTuple, Optional

MINIMUM_TIMEOUT = 2.0
TARGET = "target/mutation-tests"
# The key of the suite's timeout in the stage timeouts file.
SUITE = "suite"
# A stage killed at its timeout exits as `timeout` does.
TIMED_OUT = 124
# A dying process can start another, so a sweep repeats until none is left.
SWEEP_ROUNDS = 100
SWEEP_PAUSE = 0.05
# How often a stage's wait reaps adopted orphans.
REAP_PAUSE = 0.02
PR_SET_CHILD_SUBREAPER = 36
WINDOWS_STILL_ACTIVE = 259


def mutated_source(workspace):
    if not (
        workspace.name.startswith("worker-")
        and workspace.parent.name.startswith("run-")
        and workspace.parent.parent.name == "mutation-workers"
    ):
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


def seed_build(workspace):
    """Gives a worker the warm build, and returns whether it has one."""
    baseline = workspace.parents[3] / TARGET
    destination = workspace / TARGET
    if destination.exists():
        return True
    if not baseline.is_dir():
        print("No baseline artifact cache; building a cold mutation worker.", file=sys.stderr)
        return False
    if sys.platform == "win32":
        # No cp. copy2 keeps the modification times Cargo's freshness checks read, and
        # extended-length paths pass the 260-character limit a worker's build reaches.
        shutil.copytree(
            "\\\\?\\" + str(baseline.resolve()),
            "\\\\?\\" + str(destination.resolve()),
            symlinks=True,
        )
        return True
    destination.mkdir(parents=True)
    options = ["-cRp"] if sys.platform == "darwin" else ["-a", "--reflink=auto"]
    subprocess.run(
        ["cp", *options, str(baseline) + "/.", str(destination)],
        check=True,
    )
    return True


def name(selection):
    """A stage's key in the stage timeouts file."""
    return " ".join(selection)


def cargo_test(cargo, selection):
    return [cargo, "test", *selection, "--locked", "--target-dir", TARGET]


def names(selection, package):
    """Whether `selection` tests the package named `package`."""
    return any(pair == ("-p", package) for pair in zip(selection, selection[1:]))


def suite(cargo, first=None):
    """The suite's `cargo test` runs, as `(name, command)` pairs: those that name the
    package `first` come first, and each group keeps the suite's order."""
    text = os.environ.get("CLIMON2_MUTATION_SUITE")
    selections = [["--workspace"]] if text is None else json.loads(text)
    selections.sort(key=lambda selection: not names(selection, first))
    return [(name(selection), cargo_test(cargo, selection)) for selection in selections]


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


def stages(cargo, workspace):
    source = mutated_source(workspace)
    if source is None:
        return suite(cargo)
    warm = seed_build(workspace)
    return earlier(cargo, [source]) + suite(cargo, package(source).name if warm else None)


def stage_timeouts():
    path = os.environ.get("CLIMON2_MUTATION_STAGE_TIMEOUTS")
    if path is None:
        return {}
    return {
        selection: float(timeout)
        for selection, timeout in json.loads(Path(path).read_text()).items()
    }


def limit(own, deadline):
    """The sooner of a stage's own timeout and the run's deadline, in seconds from now."""
    limits = [] if own is None else [own]
    if deadline is not None:
        limits.append(max(0.0, deadline - time.monotonic()))
    return min(limits, default=None)


def run():
    started = time.monotonic()
    # The rustup proxy pins rustc for nested builds too; tests may substitute Cargo.
    cargo = os.environ.get("CLIMON2_MUTATION_CARGO", "cargo")
    timeouts = stage_timeouts()
    budget = timeouts.get(SUITE)
    deadline = None if budget is None else started + budget
    for stage, command in stages(cargo, Path.cwd()):
        code = run_stage(stage, command, limit(timeouts.get(stage), deadline))
        if code:
            return code
    return 0


def timed_status(stage, phase, work):
    """`work()`'s exit status, with its duration noted in the timings file, if one is named."""
    started = time.monotonic()
    code = work()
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


def run_stage(stage, command, timeout):
    if timeout is not None:
        # Only running tests can hang; a mutant's rebuild stays within the mutator's timeout.
        built = timed_status(
            stage, "build", lambda: subprocess.run(command + ["--no-run"]).returncode
        )
        if built:
            return built
    code = timed_status(stage, "test", lambda: contain(command, timeout))
    if code == TIMED_OUT:
        print(
            f"Killed this run: `{stage}` outlived its {timeout:.1f}s stage timeout",
            file=sys.stderr,
        )
    return code


def contain(command, timeout):
    """Runs `command` with its output in a file and a temporary directory of its own, and
    returns its status, or TIMED_OUT once it outlives `timeout` seconds. Either way, every
    process it started is gone before this returns, so none holds the mutator's pipe."""
    scratch = short_directory(Path(tempfile.gettempdir()))
    environment = dict(os.environ, TMPDIR=str(scratch), TMP=str(scratch), TEMP=str(scratch))
    try:
        with tempfile.TemporaryFile() as output:
            process = subprocess.Popen(
                command, stdout=output, stderr=subprocess.STDOUT, env=environment
            )
            try:
                code = wait(process, timeout)
            finally:
                sweep([Path(TARGET), scratch])
                process.wait()
            output.seek(0)
            sys.stdout.flush()
            shutil.copyfileobj(output, sys.stdout.buffer)
            sys.stdout.flush()
    finally:
        shutil.rmtree(scratch, ignore_errors=True)
    return code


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


def wait(process, timeout):
    """`process`'s status, or TIMED_OUT once it outlives `timeout` seconds. Meanwhile
    reaps the orphans this process adopted, so none that dies stays a zombie: a test that
    kills its orphan waits until it is gone."""
    deadline = None if timeout is None else time.monotonic() + timeout
    while True:
        code = process.poll()
        if code is not None:
            return code
        if deadline is not None and time.monotonic() >= deadline:
            return TIMED_OUT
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
    one of `directories`, with their descendants."""
    roots = owned(directories)
    for _ in range(SWEEP_ROUNDS):
        doomed = belonging(processes(), os.getpid(), roots)
        if not doomed:
            return
        for pid in doomed:
            kill(pid)
        reap()
        time.sleep(SWEEP_PAUSE)
    print(f"Processes {sorted(doomed)} outlived the stage's cleanup.", file=sys.stderr)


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


def measure(root, cargo, timeout_factor, output, sources):
    runs = suite(cargo)
    for _, command in runs:
        subprocess.run(command + ["--no-run"], check=True)
    timeouts = {}
    if sources:
        for stage, command in earlier(cargo, [root / source for source in sources]):
            seconds = timed(command)
            timeouts[stage] = max(MINIMUM_TIMEOUT, timeout_factor * seconds)
            print(f"Stage `{stage}` took {seconds:.1f}s unloaded.", file=sys.stderr)
        seconds = sum(timed(command) for _, command in runs)
        timeouts[SUITE] = max(MINIMUM_TIMEOUT, timeout_factor * seconds)
        print(f"The suite took {seconds:.1f}s unloaded.", file=sys.stderr)
    output.write_text(json.dumps(timeouts))


def timed(command):
    started = time.monotonic()
    code = contain(command, None)
    if code:
        raise subprocess.CalledProcessError(code, command)
    return time.monotonic() - started


def main(arguments):
    adopt_orphans()
    if not arguments:
        return run()
    root, cargo, timeout_factor, output, *sources = arguments
    measure(Path(root), cargo, float(timeout_factor), Path(output), sources)
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
