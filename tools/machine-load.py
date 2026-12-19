"""Record how busy a Linux machine is while a gate runs, and summarize it (#1563).

The own-hardware Linux gate shares its PC with the Windows VM and with agents'
builds, and its load is raised step by step until it fully uses 16 cores
(docs/for-humans/quality-runners.md, "Sharing the PC"). Each gate run records
the machine's load, so the next step can be chosen from data.

    python3 tools/machine-load.py sample LOG [--interval SECONDS] [--samples N] [--proc DIR]
    python3 tools/machine-load.py summary LOG

`sample` appends one line to LOG every interval (30 s), until it is killed or has
taken N samples: the time, the 1-minute load average, the CPUs, the CPU time spent
busy and in all (from /proc/stat, in clock ticks), and the memory in use and in
all (MemTotal less MemAvailable, in KiB). `--proc` reads another folder in place
of /proc, for tests.

`summary` prints one paragraph from LOG's lines: how long they span, the load
average's mean and peak, how busy the CPUs were between samples, as a share and
as busy CPUs, and the most memory in use. It prints that no samples were taken
where LOG has fewer than two lines.
"""

import argparse
import os
import sys
import time

FIELDS = ("time", "load", "cpus", "busy", "total", "used", "memory")


def read_sample(proc):
    """One sample of the machine as a dict of FIELDS, read from the folder `proc`."""
    with open(os.path.join(proc, "loadavg"), encoding="ascii") as file:
        load = float(file.read().split()[0])
    busy = total = cpus = 0
    with open(os.path.join(proc, "stat"), encoding="ascii") as file:
        for line in file:
            name, *ticks = line.split()
            if name == "cpu":
                # user nice system idle iowait irq softirq steal: idle and iowait wait.
                values = [int(tick) for tick in ticks[:8]]
                total = sum(values)
                busy = total - values[3] - values[4]
            elif name.startswith("cpu"):
                cpus += 1
    memory = {}
    with open(os.path.join(proc, "meminfo"), encoding="ascii") as file:
        for line in file:
            key, _, rest = line.partition(":")
            memory[key] = int(rest.split()[0])
    return {
        "time": int(time.time()),
        "load": load,
        "cpus": cpus,
        "busy": busy,
        "total": total,
        "used": memory["MemTotal"] - memory["MemAvailable"],
        "memory": memory["MemTotal"],
    }


def sample(log, proc, interval, samples):
    """Append a sample to `log` every `interval` seconds, `samples` times or forever."""
    taken = 0
    while True:
        line = " ".join(str(value) for value in read_sample(proc).values())
        with open(log, "a", encoding="ascii") as file:
            file.write(line + "\n")
        taken += 1
        if samples is not None and taken >= samples:
            return
        time.sleep(interval)


def parse(log):
    """The samples in `log`, skipping a line cut short when the sampler was killed."""
    rows = []
    try:
        with open(log, encoding="ascii") as file:
            lines = file.read().splitlines()
    except FileNotFoundError:
        return rows
    for line in lines:
        parts = line.split()
        if len(parts) != len(FIELDS):
            continue
        try:
            values = [float(part) for part in parts]
        except ValueError:
            continue
        rows.append(dict(zip(FIELDS, values)))
    return rows


def gib(kib):
    return kib / (1024 * 1024)


def summary(rows):
    """One paragraph on the machine's load over `rows`."""
    if len(rows) < 2:
        return "Machine load: no samples were taken."
    minutes = (rows[-1]["time"] - rows[0]["time"]) / 60
    loads = [row["load"] for row in rows]
    shares = []
    for before, after in zip(rows, rows[1:]):
        ticks = after["total"] - before["total"]
        if ticks > 0:
            shares.append((after["busy"] - before["busy"]) / ticks)
    cpus = int(rows[-1]["cpus"])
    peak = max(rows, key=lambda row: row["used"])
    text = (
        f"Machine load: {len(rows)} samples over {minutes:.0f} min."
        f" Load average {sum(loads) / len(loads):.1f} mean, {max(loads):.1f} peak."
    )
    if shares:
        mean = sum(shares) / len(shares)
        text += (
            f" CPUs busy {mean:.0%} mean ({mean * cpus:.1f} of {cpus}),"
            f" {max(shares):.0%} peak ({max(shares) * cpus:.1f})."
        )
    text += f" Memory in use {gib(peak['used']):.1f} GiB peak of {gib(peak['memory']):.1f} GiB."
    return text


def main(argv):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    commands = parser.add_subparsers(dest="command", required=True)
    sampler = commands.add_parser("sample")
    sampler.add_argument("log")
    sampler.add_argument("--interval", type=float, default=30.0)
    sampler.add_argument("--samples", type=int)
    sampler.add_argument("--proc", default="/proc")
    summarizer = commands.add_parser("summary")
    summarizer.add_argument("log")
    args = parser.parse_args(argv)
    if args.command == "sample":
        sample(args.log, args.proc, args.interval, args.samples)
    else:
        print(summary(parse(args.log)))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
