# Coordinator and implementer tools for a spec's stacks

Scripts a coordinating agent and its implementers use while building a spec
on an integration branch (`feature/monitor-links` for spec #488). They keep
state in `~/.cache/climon2-coord` (or `$CLIMON2_COORD_DIR`), outside every
worktree, so all worktrees share it.

| Script | Who runs it | What it does |
| --- | --- | --- |
| `gate.sh <worktree> <log> [base]` | coordinator | Runs `cargo xtask check` under a 40 GB memory cap with the gate flag raised, writes `gate exit <status>` to the log, prints the verdict, and on a pass records the head as the next catch-up base. One gate at a time; a second refuses. |
| `gate-state.sh` | anyone | Prints `running` or `idle`. |
| `gate-wait.sh` | implementers, in the background | Returns once no gate runs, so a blocked step resumes by itself rather than ending the agent's turn. Gives up after 6 hours. |
| `gate-summary.sh <log> [worktree]` | coordinator | One verdict for a gate log: the stage it stopped at (tests, CRAP, load, mutation) and what failed there. With the worktree it lists the functions over CRAP 5. |
| `precheck.sh <worktree> [log]` | coordinator | Minutes-long checks for what fails gates late: the load check's unloaded baseline, built without debug info, and the end-to-end suite against a release archive. Run before `gate.sh`. |
| `land.sh <pr>...` | coordinator | Merges each pull request once its CI is green and it merges cleanly, in order, and points the pull requests stacked on a merged branch at the integration branch. Stops at the first failure or conflict. |
| `catchup.sh <worktree> <log>` | coordinator, on a schedule | Gates the integration branch's tip, counting mutation from the last head a gate passed, so work that landed without its own gate is checked once. |
| `bin/cargo` | implementers, first on `PATH` | While a gate runs: 2 build jobs, 2 test threads, and `llvm-cov` refused. Otherwise unchanged. |
| `bin/mutate <args>` | implementers | The pinned mutator, refused while a gate runs. |

Implementers follow [`docs/agents/monitor-links-implementer.md`](../../docs/agents/monitor-links-implementer.md).
