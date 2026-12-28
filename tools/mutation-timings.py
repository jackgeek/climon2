"""Summarize how a mutation run's workers spent their time (#1878).

The mutator prints every result when it ends, so a slow gate's log shows nothing of
the time between. `tools/test-mutation.py` notes each stage of each mutant in the file
`CLIMON2_MUTATION_TIMINGS` names, and this says what that file shows.

    python3 tools/mutation-timings.py summary FILE

Each line of FILE holds seven fields separated by tabs: when the stage ended, in seconds
since 1970; the worker; the mutated source; the stage; `build`, `test`, `build before` or
`copy`; the seconds it took; and its exit status. A `copy` of the stage `warm build` copies
the gate's warm build whole, and one of the stage `kept build` brings a worker's own build
back to it when the worker changes files. Only lines of a `worker-N` with a mutated source
count as a worker's. A copy with the source `-` is the gate's own check of an unmutated
worker, made while no worker runs.

`summary` prints:

- the mutants killed in each 5 minutes from the first stage's start. A mutant that the
  mutator's own timeout ended has no failed stage, so it is not counted.
- the mutants whose copy of the warm build failed, if any. Their runs end there, with no
  test run, and no kill is counted for them; the gate fails.
- what the workers' time went on, all together and each: building, testing and copying
  the warm build, whole or in part; changing files, which is the time with no stage noted
  between two mutants of different files, when the mutator deletes the worker's folder
  and makes a new one; other waits; and idle time once the worker had no more
  to run. FILE's times are whole seconds, so each wait can be a second out.
- when the last mutant was handed out, and how long workers stood idle after that.
- the ten slowest stages.

It prints that no stage was noted where FILE is missing or holds no worker's line.
"""

import argparse
from collections import defaultdict
import math
import re
import sys
from typing import NamedTuple

PERIOD = 300
SLOWEST = 10
# A stage can name every test file of a crate, so a longer name is cut.
STAGE_WIDTH = 60
WORKER = re.compile(r"worker-(\d+)")
# The stage of a copy that brings a worker's kept build back to the warm build.
RENEWED = "kept build"
KINDS = ("build", "test", "copy", "change", "wait", "idle")


class Stage(NamedTuple):
    start: float
    end: float
    worker: str
    source: str
    name: str
    phase: str
    seconds: float
    status: str


def stage(line):
    """The stage `line` notes, or None for a line cut short."""
    fields = line.rstrip("\n").split("\t")
    if len(fields) != 7:
        return None
    ended, worker, source, name, phase, seconds, status = fields
    try:
        end, took = float(ended), float(seconds)
    except ValueError:
        return None
    return Stage(end - took, end, worker, source, name, phase, took, status)


def parse(path):
    """The stages noted in the file at `path`, in its order."""
    try:
        with open(path, encoding="utf-8", errors="replace") as file:
            return [noted for noted in map(stage, file) if noted is not None]
    except FileNotFoundError:
        return []


def by_worker(stages):
    """Each worker's stages in order, the workers by number."""
    workers = defaultdict(list)
    for noted in stages:
        if WORKER.fullmatch(noted.worker) and noted.source != "-":
            workers[noted.worker].append(noted)
    return dict(sorted(workers.items(), key=lambda item: int(item[0].split("-")[1])))


def handed_out(stages):
    """When each mutant of one worker's `stages` started. A new one starts after a stage
    that failed, with another source, or where a stage the last one had comes again."""
    starts = []
    last, seen = None, set()
    for noted in stages:
        step = (noted.name, noted.phase)
        if last is None or last.status != "0" or last.source != noted.source or step in seen:
            starts.append(noted.start)
            seen = set()
        seen.add(step)
        last = noted
    return starts


def spent(stages, start, end):
    """The seconds one worker's `stages` took of the run from `start` to `end`, by KINDS."""
    seconds = dict.fromkeys(KINDS, 0.0)
    free, source = start, None
    for noted in stages:
        gap = "wait" if source in (None, noted.source) else "change"
        seconds[gap] += max(0.0, noted.start - free)
        seconds[noted.phase if noted.phase in KINDS else "build"] += noted.seconds
        free, source = noted.end, noted.source
    seconds["idle"] = end - free
    return seconds


def killed_per_period(stages, start, end):
    counts = [0] * max(1, math.ceil((end - start) / PERIOD))
    for noted in stages:
        if noted.status != "0" and noted.phase != "copy":
            # A stage that ends with the last period belongs to it.
            counts[min(int((noted.end - start) // PERIOD), len(counts) - 1)] += 1
    return counts


def shown(name):
    return name if len(name) <= STAGE_WIDTH else name[:STAGE_WIDTH] + "..."


def minutes(seconds):
    return f"{seconds / 60:.1f}"


def row(label, values):
    return f"  {label:<10}" + "".join(f"{value:>9}" for value in values)


def copies(stages):
    """What the copies of the warm build took, one with no worker running first, and how
    many mutants a failed one left untested."""
    alone = [noted.seconds for noted in stages if noted.phase == "copy" and noted.source == "-"]
    whole, renewed = (
        sorted(
            noted.seconds for noted in stages
            if noted.phase == "copy" and noted.source != "-"
            and (noted.name == RENEWED) == kept
        )
        for kept in (False, True)
    )
    if alone:
        # The gate's own tests copy tiny builds of their own, in next to no time.
        yield f"Copying the warm build with no worker running took {max(alone):.1f} s."
    for did, took in (
        ("copied it", whole),
        ("brought their own builds back to it", renewed),
    ):
        if took:
            yield (
                f"The workers {did} {len(took)} times:"
                f" {took[len(took) // 2]:.1f} s median, {took[-1]:.1f} s longest."
            )
    failed = sum(
        noted.phase == "copy" and noted.source != "-" and noted.status != "0"
        for noted in stages
    )
    if failed:
        yield (
            f"WARNING: {failed} copies failed. Each ended a mutant's run with no test run,"
            " which fails the gate."
        )


def summary(stages):
    """The report on `stages`, as text."""
    workers = by_worker(stages)
    if not workers:
        return "Mutation timings: no worker's stage was noted."
    own = [noted for noted_by in workers.values() for noted in noted_by]
    start, end = min(noted.start for noted in own), max(noted.end for noted in own)
    killed = killed_per_period(own, start, end)
    table = {name: spent(noted, start, end) for name, noted in workers.items()}
    total = {kind: sum(seconds[kind] for seconds in table.values()) for kind in KINDS}
    last = max(time for noted in workers.values() for time in handed_out(noted))
    ends = {name: max(last, noted[-1].end) for name, noted in workers.items()}
    after = [end - time for time in ends.values()]
    lines = [
        f"Mutation timings: {sum(killed)} mutants killed in {minutes(end - start)} min"
        f" by {len(workers)} workers.",
        f"Killed per {PERIOD // 60} min: {' '.join(map(str, killed))}",
        "Each worker's minutes:",
        row("", KINDS),
        *(row(name, map(minutes, seconds.values())) for name, seconds in table.items()),
        row("all", map(minutes, total.values())),
        *copies(stages),
        f"The last mutant was handed out at {minutes(last - start)} min. After that the"
        f" workers stood idle for {minutes(sum(after))} worker-minutes in all, one for"
        f" {minutes(max(after))} min.",
        f"The {SLOWEST} slowest stages:",
    ]
    for noted in sorted(own, key=lambda noted: -noted.seconds)[:SLOWEST]:
        lines.append(
            f"  {noted.seconds:6.1f} s  {noted.phase:<5} exit {noted.status}, ended at"
            f" {minutes(noted.end - start)} min, {noted.worker}, {noted.source},"
            f" {shown(noted.name)}"
        )
    return "\n".join(lines)


def main(argv):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    commands = parser.add_subparsers(dest="command", required=True)
    summarizer = commands.add_parser("summary")
    summarizer.add_argument("file")
    args = parser.parse_args(argv)
    print(summary(parse(args.file)))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
