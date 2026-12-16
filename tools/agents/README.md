# Coordinator and implementer tools for a spec's stacks

Scripts a coordinating agent and its implementers use while building a spec
on an integration branch (`feature/monitor-links` for spec #488). They keep
state in `~/.cache/climon2-coord` (or `$CLIMON2_COORD_DIR`), outside every
worktree, so all worktrees share it.

| Script | Who runs it | What it does |
| --- | --- | --- |
| `gate.sh <worktree> <log> [base]` | coordinator | Runs `cargo xtask check` under a 40 GB memory cap with the gate flag raised, writes `gate exit <status>` to the log, prints the verdict, samples the machine's load beside the log, and on a pass records the head as the next catch-up base. One gate at a time; a second refuses. |
| `gate-state.sh` | anyone | Prints `running` or `idle`. |
| `gate-wait.sh` | implementers, in the background | Returns once no gate runs, so a blocked step resumes by itself rather than ending the agent's turn. Gives up after 6 hours. |
| `gate-summary.sh <log> [worktree]` | coordinator | One verdict for a gate log: the stage it stopped at (tests, CRAP, load, mutation) and what failed there. Each failing test comes with its panics and the earlier gates it failed in (`gate-failures.tsv`), and the load samples say what else ran during the stage. With the worktree it lists the functions over CRAP 5. |
| `gate-sample.sh <worktree> <log>` | `gate.sh`, every 60 s | Appends the load average, the builds and tests running outside the gate's worktree, and the CI runner's state to `<log>.load`. |
| `precheck.sh <worktree> [log]` | coordinator | Minutes-long checks for what fails gates late: the load check's unloaded baseline, built without debug info, and the end-to-end suite against a release archive. Run before `gate.sh`. |
| `land.sh [--dry-run] [--once] <pr>...` | coordinator | Squash-merges only the checked head once CI is green (subject: title and `(#n)`; message: description). For `main`, requires both `merge-main.txt` and [merge readiness](../../docs/for-humans/development.md#merge-readiness) against current `main`. Prints `ci-failure.sh`'s digest on failure and waits for infrastructure reruns. Checks the PR state after merging, retargets stacked PRs and exits 0 only when all merged. |
| `merge-loop.sh [--dry-run]` | coordinator, in the background | Every 2 minutes runs `land.sh --once` on each open pull request into a branch listed in `merge-bases.txt` (one per line, `#` comments, re-read every pass) and each `main` one listed in `merge-main.txt`, skipping drafts and `do-not-merge`. Logs to `merge-loop.log`, and exits only when a pull request needs a decision: a real failure, a conflict, or reruns used up. Reports each head once. |
| `ci-failure.sh [--dry-run] <pr>` | coordinator | Why a pull request's CI isn't green, from its own runs only (another pull request with the same head is ignored, and named): each failed job's failing tests and panics, and where each test failed before (`ci-failures.tsv`). Reruns infrastructure failures, 3 per head. GitHub's macOS arm64 capacity notice counts as infrastructure only when no step of the job failed. Tested by `tests/ci-failure-test.sh`, which serves canned answers from a fake `gh`. A workflow that the changed files start but that has no run for the head yet counts as running, so a run GitHub has not listed yet never reads as green. Exit 0 green, 1 failure, 2 rerun, 3 running or not started, 4 reruns used up. |
| `catchup.sh <worktree> <log>` | coordinator, on a schedule | Gates the integration branch's tip, counting mutation from the last head a gate passed, so work that landed without its own gate is checked once. |
| `claim-id.sh <adr\|SERIES> <claimed for> [count]` | coordinator | Claims the next free ADR number, or the next scenario ID of a series such as `CFG`, and prints it. A number is taken when `origin/main` or a merge base has it, when an open pull request adds an ADR with it, or when the ledger `identifiers.tsv` has it. One claim at a time, and a claim that cannot check all three is refused. Sessions on other machines ask the coordinator, because the ledger is this machine's. |
| `bin/cargo` | implementers, first on `PATH` | While a gate runs: 2 build jobs, 2 test threads, and `llvm-cov` refused. Otherwise unchanged. |
| `bin/mutate <args>` | implementers | The pinned mutator, refused while a gate runs. |

Implementers follow [`docs/agents/monitor-links-implementer.md`](../../docs/agents/monitor-links-implementer.md).
