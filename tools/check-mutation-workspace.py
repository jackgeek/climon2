"""Reject infrastructure failures before they can count as killed mutants.

Builds and tests the unmutated workspace in a real mutation overlay, where a mutant's
worker would: in a copy of the gate's warm build, `target/mutation-tests`, as a worker
starts from, so that nothing the gate has built is built again. On Windows it is a kept
build of its own, `target/mutation-kept/check`, reached through a junction as a worker's
is (tools/test-mutation.py), so that only what changed since the last gate is built.

Where `CLIMON2_MUTATION_WARM` names the workers that will run and the sources they will
mutate, as a JSON object `{"workers": 8, "sources": [...]}`, each of those workers' kept
builds is then made in the same overlay. No limit is running yet, so a build that starts
from nothing cannot use up the mutator's (#2168). `cargo xtask` sets it on Windows.
"""

import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys

from mutator import workers


def runner():
    """tools/test-mutation.py, which says where a worker builds."""
    path = Path(__file__).with_name("test-mutation.py")
    spec = importlib.util.spec_from_file_location("test_mutation", path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def build(root, worker):
    """The folder Cargo runs in and its target folder, for the overlay `worker`."""
    mutation = runner()
    if sys.platform != "win32":
        # As a mutant's worker starts: from a copy of the gate's warm build.
        mutation.seeded(root / mutation.TARGET, worker / mutation.TARGET)
        return worker, mutation.TARGET
    kept = root / mutation.KEPT / "check"
    kept.mkdir(parents=True, exist_ok=True)
    folder = mutation.junction(kept / "w", worker)
    target = kept / "t"
    mutation.discard_outdated(root, target, kept / "sources", kept / "mutated")
    mutation.seeded(root / mutation.TARGET, target)
    return folder, str(target)


def main():
    root = Path(sys.argv[1]).resolve()
    cargo = sys.argv[2]
    sources = sys.argv[3:]
    if not sources:
        raise ValueError("the workspace proof needs shipped source paths")
    run = workers.new_run_dir(root)
    log = root / ".metrics" / "worker-baseline.log"
    try:
        worker = workers.create_workers(
            run, root, sources[0], (root / sources[0]).read_bytes(), 1
        )[0]
        # Expand every shipped crate, not just one worker's mutated source spine.
        for source in sources[1:]:
            workers._copy_importer(worker, root, source)
        # The whole workspace, or the runs CLIMON2_MUTATION_SUITE names where only part
        # of it builds (Windows so far), as tools/test-mutation.py runs a mutant.
        suite = json.loads(os.environ.get("CLIMON2_MUTATION_SUITE", '[["--workspace"]]'))
        folder, target = build(root, worker)
        with log.open("w") as output:
            for selection in suite:
                result = subprocess.run(
                    [
                        *runner().test_runner(cargo),
                        *selection,
                        "--locked",
                        "--target-dir",
                        target,
                    ],
                    cwd=folder,
                    stdout=output,
                    stderr=subprocess.STDOUT,
                )
                if result.returncode:
                    break
        if result.returncode:
            print(log.read_text(errors="replace"), file=sys.stderr)
            return result.returncode
        print("Verified unmutated workspace in a real mutation overlay.", flush=True)
        warm = os.environ.get("CLIMON2_MUTATION_WARM")
        if warm is None:
            return 0
        asked = json.loads(warm)
        return runner().warm_workers(
            cargo, root, worker, workers.worker_count(asked["workers"], None), asked["sources"],
        )
    finally:
        workers.delete_tree(run)


if __name__ == "__main__":
    raise SystemExit(main())
