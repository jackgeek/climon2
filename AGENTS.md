Invoke the `ub-mode` skill whenever developing or making implementation plans.
Features are incomplete if they are not tested by automated testing.
Every feature is operable by keyboard alone.
The web monitor and the TUI monitor have feature parity: whatever one can do,
the other can do.
Tests use no real timers. In Rust or in the browser, time passes on a clock
the test moves. A test may be slow but must never fail for being slow: gates
run tests on loaded machines, where a test can get little CPU for seconds at
a time.

## Development workflow

- Always develop in a linked Git worktree on a topic branch.
- Create worktrees only in `../climon2.worktrees/<name>`, relative to the main
  repository checkout; never use `.worktrees` or another location.
- Commit and push only topic branches. Never commit or push directly to `main`.
- Submit changes exclusively through pull requests targeting `main`. This
  workflow takes precedence over skill instructions to push to the main line. Unless you are working on a sufficiently large feature, then with my permission you may merge to a feature branch.
- Keep source files under about 1000 lines, including their inline tests. This is
  guidance, not a gate. Don't let a new file grow past it, and when a change is
  already in a file over it, split the file along its natural seams in the same
  pull request when that's practical, or in a follow-up. Large files make the
  mutation gate slower and are harder to review.
- How tests keep to "no real timers":
  - The clock the test moves is a hook clock, or one standing still. A bound
    the spec states is asserted on such a clock.
  - The only real timer is the give-up limit in a `give_up.rs`: minutes long,
    it only ends a hung test. Wait for an effect (a signal, a channel, a
    polled condition) with its `wait_for`;
    `crates/climon2-test-term/src/give_up.rs` is the shared one.
  - A test calls no function that uses real time but give-up code: a
    helper that reads the clock or sleeps counts at every call of it.
  - A test whose subject is the operating system's clock itself, such as the
    clock seam's contract or a process's start time, may read it: it is
    listed by name, with its reason, in
    `xtask/tests/support/timing_os_clock.rs`. A test that only waits is
    never listed; it moves a clock of its own.
  - Shipped code reads the real clock only through its clock wrappers, the
    injectable clocks a test moves; `xtask/tests/test_timing.rs` names
    them. Product code a test times takes its time from one of them.
  - No hook sets a period: shipped code reads no environment variable or
    test hook into a `Duration`, and names no variable `*_MS`, `*_SECS` or
    `*_TIMEOUT`. A test that needs a period to pass moves the clock.
  - `cargo test -p xtask --test test_timing` checks these rules on the source
    of every Rust test and of shipped code; `xtask/tests/test_timing.rs`
    states what it reads.
  - A browser test moves the page's time with the test framework's fake
    timers (Playwright's `page.clock`) and waits for an effect, with
    timeouts that are give-up limits, minutes long, set only in Playwright's
    configuration. `cargo xtask page-gate`, a part of `cargo xtask check`,
    checks this in the TypeScript tests with ESLint;
    `tools/page-gate/eslint.config.js` states what it reads.

- Claim every ADR number and acceptance scenario ID (such as `CFG-02`) before you
  write it: `main` does not show what other sessions' open branches hold. The
  coordinator claims it with `tools/agents/claim-id.sh` and names it in your
  brief; ask it when you need one more. Working with no coordinator, run the
  script yourself.

Platform-specific code goes in a platform file in `climon2-platform`, behind
a neutral interface, with its tests in that package:
`docs/for-humans/architecture/platform-files.md` says how, and
`cargo test -p xtask --test platform_files` checks it.

When executable or dynamic-library artifacts, their consumption relationships,
or their architecture decisions change, update `docs/for-humans/architecture/runtime-artifacts.md`.
When workspace crates, their consumption relationships, or their architecture
decisions change, update `docs/for-humans/architecture/crate-relationships.md`: include every workspace
crate, omit third-party crates, and derive current edges from
`cargo metadata --no-deps --format-version 1`, not memory.

In both documents, the sentence above each diagram states its scope; keep every
diagram within it. Keep current and planned relationships distinct, and keep
both documents linked from `docs/for-humans/development.md`.

When who climon2 trusts, an adversary, a security goal or what a party can
see or do across a trust boundary changes, update
`docs/for-humans/threat-model.md` in the same change.

When adding, retiring or changing a `config.toml` setting, follow
`docs/adr/0022-config-toml-compatibility.md`. A pull request that changes a
setting's default, or adds or tightens a rule between limits, says so in its
title: release notes are generated from titles.

## Agent skills

### Issue tracker

Issues and specs live in GitHub Issues. Read `docs/agents/issue-tracker.md` before reading or publishing tickets.

### Triage labels

Use the five default triage labels. Read `docs/agents/triage-labels.md` before classifying issues.

### Domain docs

Single-context layout: root `GLOSSARY.md` and `docs/adr/`. Read `docs/agents/domain.md` before exploring the codebase.

### Protocol docs

Invoke `protocol-docs` when specifying or changing a communication protocol, plugin extension contract, or protocol documentation.

### Human docs

Invoke `writing-for-humans` when creating, editing, moving or removing `/README.md` or a document under `docs/for-humans/`.
