# Implementing a monitor-links ticket

You build one ticket of spec [#488](https://github.com/jackgeek/climon2/issues/488)
on the integration branch `feature/monitor-links`. A coordinator session lands
pull requests, runs the gates and answers for the owner. Read `AGENTS.md`,
your ticket, the spec and the pages it points at, and the owner-decision
comments on #488 before writing code.

## Steps

1. **Base.** Work only in the worktree and on the branch your prompt names
   (`monitor-links/<ticket>-<slug>`, or `monitor-links/win-<ticket>-<slug>`
   for Stack W). Confirm it starts from the base the prompt gives you.
2. **Build test-first** with the `tdd` skill, following `ub-mode`. Before
   writing a store rule, a log line, a state or a helper another ticket may
   also need, search open pull requests and sibling worktrees for it:
   duplicated work across parallel tickets (the log subscriber, supersede,
   relay-side forget, naming rules) has cost a merge each time. Reuse it, or
   say in your pull request what you share.
3. **Quality.** Every shipped function you add or change scores CRAP 5 or
   less and has its mutants killed with nothing uncovered. See
   [Quality commands](#quality-commands).
4. **End-to-end tests pass twice:** in a test build and against a release
   archive (`cargo xtask dist`, then `CLIMON2_E2E_ARCHIVE` set to the
   tarball). The archive has no test hooks, so a test that moves a hook clock
   must have an archive path that shows only what real time can show
   (commits 5ce07dcc and ef4a51d5).
5. **Merge** the latest `origin/feature/monitor-links`, rerun what the merge
   touched, push normally, and open a pull request into
   `feature/monitor-links` with the `pr` skill, saying "Part of #488" and
   "Resolves #<ticket>". Record any owner decision you were given in its body.
6. **Report** in the [format below](#report).

## Rules

- **Commits and pull requests carry no AI attribution:** no `Co-Authored-By`
  trailer and no "Generated with" footer (owner rule). Each commit says why,
  what, and how it was proven, and ends with `(#<ticket>)`.
- **Push only your own branch, with ordinary pushes.** The coordinator merges.
- **Before every push to an open pull request, merge the current
  `origin/feature/monitor-links` tip.**
- **One pull request per slice, never stacked.** Open the next slice's pull
  request as soon as the previous one merges (`gh pr view <n> --json state`
  says `MERGED`), without waiting to be told.
- **When your pull request merges, merge the tip into any branch still in
  progress.**
- **When a permission prompt is denied, stop and report it.** Leave the action
  undone.
- **Unit tests stay inline** as `#[cfg(test)] mod tests { ... }`. Coverage
  profiles (`*.profraw`) are never committed.
- **Tests wait on the effect they check:** the file written, the row drawn,
  the process gone. A first log line, or a frame read mid-redraw, comes
  before its effect on a slow runner (races fixed in #572, #576, #578).
- **Files stay under 1,000 lines.** `supervisor.rs`, `relayed.rs`,
  `registry.rs`, the relay's `links.rs` and `streams.rs`, and the terminal
  interface's `selector.rs` are already over, with a split scheduled
  (#564): put new code in its own module.
- **Scripts go in `scratchpad/<your ticket>/`.** A shared file name lets
  another agent overwrite your script.

## Test timing check

`cargo test -p xtask --test test_timing` holds test code to the timing rules
of `AGENTS.md`: no real clock and no real timer outside a `give_up.rs`. Run
it after touching a test or a test-support crate. Its header states the
rules.

- **A new fault fails it,** naming the line and the sentence broken: mend the
  test. Make time pass on a hook clock, and wait for an effect with
  `climon2_test_term::give_up::wait_for`, which takes no limit.
- **A mended fault fails it too,** asking for a lower count: lower that line
  of `xtask/tests/test_timing_baseline.txt`, or write the file afresh with
  the command its header gives. A count never goes up.

## The machine

Quality gates and other implementers share this machine. The gate flag
decides how hard you may build:

- Put `tools/agents/bin` first on your `PATH`. Its `cargo` reads the flag and
  uses 2 build jobs and 2 test threads while a gate runs, and refuses
  `llvm-cov` and the mutator then. Without a gate it uses the job count you
  set.
- **On Windows under `pwsh`**, keep `tools/agents/bin` off your `PATH`:
  pwsh cannot run its bash `cargo`. Run `bash tools/agents/gate-state.sh`
  yourself before any build, and wait while it says `running`.
- `tools/agents/gate-state.sh` prints `running` or `idle`. When a step needs
  the machine and a gate is running, start `tools/agents/gate-wait.sh` in the
  background, do any light work meanwhile, and carry on with that step when
  it ends. Report only when the ticket is done or you are truly stuck, not
  to say you are waiting.
- **Wait in the foreground** for any run under ten minutes. Report once there
  is a result, so a background wait doesn't end your turn with nothing to say.

## Quality commands

Pinned tools live in `/home/jack/dev/climon2.worktrees/ml-gate-a/.metrics/tools/venv/bin/python`.
That path is on the Linux machine only. On Windows, run `cargo xtask
setup-quality` in your worktree once, with `CLIMON2_QUALITY_PYTHON` set as
[Windows quality](../for-humans/windows/quality.md) says.

```sh
mkdir -p target/coverage/rust
cargo llvm-cov --no-fail-fast --workspace --no-report
cargo llvm-cov report --lcov --output-path target/coverage/rust/lcov.info
"$PY" -m crapper --use-existing-coverage --threshold 5 <changed files>
CARGO_PROFILE_DEV_DEBUG=0 cargo build --workspace   # before mutating relay or e2e-tested code
"$PY" -m mutator --use-existing-coverage --mutate-all --max-workers 6 \
  --timeout-factor 10 --test-command "cargo test -p <crate> -q" \
  --lines <changed lines> <file>
```

Run the packaged end-to-end suites after `cargo build --workspace`: a
per-crate build leaves binaries without test hooks.

**On Windows**, before the CLI's loss tests (`cargo test --locked -p
climon2-cli --test loss_windows`), build the hooked monitor and relay:

```sh
cargo test --locked -p climon2-monitor-tui -p climon2-relay --no-run
```

Never run `cargo build -p climon2-monitor-tui` or `cargo build -p
climon2-relay` between that command and the tests: it replaces the two
programs with unhooked ones, and the loss tests then fail after three
minutes with a message that says so. Run the command above again to repair
it.

## Report

At most fifteen lines, in this order:

1. The pull request's URL and head SHA, or "no PR yet" and why.
2. What was built, in three to six bullets.
3. Checks: tests (both modes), CRAP worst score, mutants killed of total.
4. Decisions you made where the spec was silent, one line each.
5. Questions for the owner, each answerable with a choice.
