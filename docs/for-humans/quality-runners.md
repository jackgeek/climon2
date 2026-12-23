# Quality runners on the owner's hardware

This document says how climon2's CRAP and mutation gates run on the owner's
own machines instead of GitHub's, and how to set each machine up. It is for
contributors, and mainly for the owner, who keeps the machines. The workflow
is `.github/workflows/quality.yml`.

**Audience:** Contributors.

## What runs where

Each platform's gate runs on its own machine. Every gate of a run starts at
once and passes or fails on its own (owner decision, 2026-12-21,
[#1789](https://github.com/jackgeek/climon2/issues/1789)). Until then the
Windows gate waited for the run's Linux gate and was skipped when that failed
([#1262](https://github.com/jackgeek/climon2/issues/1262)); a run now takes as
long as its slowest gate, and a Linux failure no longer hides the Windows
result. A skipped gate is never taken for a pass:
[merge readiness](development.md#merge-readiness) needs each gate a change
selects to have succeeded.

| Machine | Runner labels | Gate | What it qualifies |
| --- | --- | --- | --- |
| Omarchy PC (Arch Linux) | `self-hosted`, `Linux`, `X64`, `climon2-quality` | `cargo xtask mutate` | Shared source and Linux-only source |
| Windows 11 VM on that PC | `self-hosted`, `Windows`, `X64`, `climon2-quality` | `cargo xtask mutate --native-only` | Registered Windows files |
| 2019 MacBook (Intel) | `self-hosted`, `macOS`, `X64`, `climon2-quality` | `cargo xtask mutate --native-only` | macOS-only source |

A push gates only work that is ready for review (owner decision, 2026-12-20,
[#1733](https://github.com/jackgeek/climon2/issues/1733)). A push to `main`
is always considered. A push to any other branch gets gates only while an
open pull request that is not a **draft** has that branch as its head. A
draft is a pull request marked as not ready for review. A push with no pull
request, or with only a draft one, gets no gates, so a branch waiting to be
bundled with others costs no machine time. If GitHub cannot say which pull
requests the branch has, the gates run.

Marking a pull request ready pushes nothing, so it starts no gate. Start
one by hand with the `changed_paths` input, which selects the machines as a
push would:

```sh
gh workflow run quality.yml --ref BRANCH -f changed_paths=true
```

The coordinator's merge loop does this for each pull request it marks ready
([`tools/agents/README.md`](../../tools/agents/README.md)). A draft pull
request also runs none of the hosted checks until it is marked ready.

For each run, a GitHub-hosted job selects the machines before asking for
them. On `main` it compares the push with the previous head. On a topic
branch it compares the whole branch with its last common commit with
`main` (the **merge base**), not just the latest push.

- Changes confined to `docs/research/`, `probes/`, `LICENSE` and Markdown
  outside `docs/for-humans/protocol/` need no private runner. Moving code
  into an ignored folder still counts at its old path.
- Other changes need Linux coverage, even a test edit with no mutants.
- Windows and macOS run only when a platform file of their own system
  changes. A **platform file** is a source file compiled for some operating
  systems only. It is one whose name carries a suffix: `.macos.rs` for the
  MacBook and `.windows.rs` for the Windows machine. A file still listed for
  that system in `xtask/src/native-sources.txt` counts too. A `.unix.rs`
  file is mutated by the Linux gate only.
- Editing that list alongside crate source selects both machines, because
  the branch and `main` can disagree on which files are native. Moving the
  list alone needs no native runner.

`tools/affected.py` holds this rule. It also holds the rule for when a
change **affects** macOS or Windows, which decides the hosted macOS jobs (see
[Which macOS and Windows jobs a run has](#which-macos-and-windows-jobs-a-run-has)) and the hosted
Windows jobs (see [Which macOS and Windows jobs a run has](#which-macos-and-windows-jobs-a-run-has)
and [Windows quality](windows/quality.md#when-a-change-affects-windows)).
Both rules are written there once. The selector, `merge-ready` and the hosted
jobs read them from there.

If the merge base is more than 100 first-parent commits behind `main`, an
automatic branch gate stops before reserving hardware. Update the branch
from `main`, or deliberately run the full comparison with
`gh workflow run quality.yml --ref BRANCH`. A manual run without
`changed_paths` keeps the original merge base and requests all enabled
machines. It does not replace the need
to be [up to date before merging](development.md#merge-readiness).

Three features' branches are gated differently, whatever their pull
requests: see
[The monitor links feature's branches](#the-monitor-links-features-branches),
[The TUI redo feature's branches](#the-tui-redo-features-branches) and
[The TUI look feature's branches](#the-tui-look-features-branches).

## What a gate mutates

Each gate mutates only the functions a push adds or changes, as the local
ticket gate does ([The quality gate](development.md#the-quality-gate)). Before
[#445](https://github.com/jackgeek/climon2/issues/445) it mutated every
function in every changed file. So three edited functions in a 2,000-line
file kept the Linux gate busy for one to two hours.

- **Changed functions.** A function counts as changed if it is new, or if its
  code differs from the base's. Whitespace and comments don't count.
- **Its dependents.** A changed `struct`, `enum`, `const`, `static` or `type`
  can change how functions that didn't change behave. So it also selects every
  function in the same file whose code names it, counting the header of the
  `impl` the function is in. For example, a new field in `Frame` selects every
  method in `impl Frame`. The rule goes one step only: a function chosen this
  way does not choose the functions that call it. Deleting or renaming one
  selects the functions that used it. A name written inside a format string,
  such as `"{LIMIT}"`, counts, and so do the names a `use` imports from it, so
  changing `Mode` selects the functions that use `A` after `use Mode::{A, B}`.
- **Imports.** Each name a `use` imports is compared on its own. A name that
  is added, removed or imported from somewhere else selects, in the same way,
  every function that uses it, by its original name or its `as` name. Adding
  `Placeholder` to `use screen::{Canvas, Scene}` selects only the functions
  that name `Placeholder`. If no function names a changed import, before or
  after the change, it is most likely a trait whose methods are called, and
  those calls can't be found by name, so the whole file is mutated.
- **Tests.** A test that is added, removed or changed (`mod tests`, `#[test]`
  or `#[cfg(test)]`) selects the functions in the same file that the test's
  code names, methods included, under its old and its new version. A
  weakened or removed test therefore still has to kill the mutants of the
  functions it covered. If a changed test names no function of the file, the
  whole file is mutated. Only tests in the shipped file itself select this
  way: a changed test in another file, such as an integration test under
  `crates/*/tests/`, selects nothing. The local ticket gate does not apply
  this rule.
- **Whole files.** A new file is mutated whole. So is a file in any of these
  cases:
  - its base version is not valid Rust;
  - it adds, removes or changes a glob import (`use x::*`) or an import as
    `_`, whose names can't be found;
  - it has a glob import of a changed or deleted item, such as `use Mode::*`
    when `Mode` changed;
  - it changes code that has no dependents rule yet: a `macro_rules!` or
    other item macro, a trait's method signature or associated type, an
    impl's associated type, a `union` or an `extern` block;
  - an impl is added, removed or changed without a changed function or
    `const` in it to select, such as `impl Error for E {}`,
    `unsafe impl Send for X {}`, or a deleted override of a trait's default
    method.
- **CRAP is not narrowed.** Every function of the source the gate scores is
  still scored, whether or not it changed. A native gate scores its changed
  native files even when their changes select no mutant, for example a
  comment-only edit.

The gate prints its choice before it mutates. It lists each file, its
selected functions and their lines, and the mutants it will try. A whole file
stays in the list even if no mutant is found in it. If the mutator's scan
doesn't report a file under the same path as the gate, the gate fails, so a
file can't be skipped without anyone seeing it. The count is
taken before coverage, so mutants on lines no test runs are not tried.
`cargo xtask check --print-mutation-plan` prints the same choice locally,
with a [`CLIMON2_MUTATION_BASE`](development.md#the-quality-gate) set.

**Which tests judge a mutant.** `xtask` chooses a mutant's test runs by its
file ([#1623](https://github.com/jackgeek/climon2/issues/1623)):

- A mutant of a [platform file](../../GLOSSARY.md), one named with a
  `.unix.rs`, `.linux.rs`, `.macos.rs` or `.windows.rs` suffix, runs the
  `climon2-platform` package's tests and nothing else, on every system: no
  earlier stage and no other run of the suite.
- A mutant of a launcher or installer file listed in
  `xtask/src/native-sources.txt`, on macOS or Windows, runs that package's own
  tests and that system's [smoke test](../../GLOSSARY.md). An installer
  mutant builds the launcher first, because the installer's tests install the
  launcher's own `c2`. Both systems have switched. On macOS the smoke test installs the workspace's own test build,
  so the mutant builds the whole workspace first. On Windows, where the whole
  workspace does not build, it first makes test builds of the daemon, the
  client, the launcher, the monitor and the relay, which the smoke test lays
  out as an installed product.
- A mutant of any other file runs the suite: the whole workspace on Linux; on
  macOS and Windows the `climon2-platform` package's tests and the launcher's
  and the installer's, as their Platform jobs run them (`PLATFORM_SUITE`). The
  launcher's run comes before the installer's, for the same reason.

While platform code moves into platform files, a file still listed in
`xtask/src/native-sources.txt` without a suffix keeps the suite. The gate
passes the chosen runs to `tools/test-mutation.py` in
`CLIMON2_MUTATION_RUNS`. The rule lives in `xtask/src/mutant_runs.rs`.

**Whose platform file it is.** Each runner scores and mutates its own
platform files, known by the suffix: Linux the `.unix.rs` and `.linux.rs`
files, macOS the `.macos.rs` files, Windows the `.windows.rs` files. macOS
compiles the `.unix.rs` files and runs their tests, but leaves their score
and their mutants to Linux
([#1613](https://github.com/jackgeek/climon2/issues/1613)). A file still listed
in `xtask/src/native-sources.txt` belongs to the system its line names.

**An uncovered mutant of a platform file fails the gate.** A mutant is
**uncovered** when it sits on a line that no test reaches in the gate's
coverage run, so the mutator does not try it. In a platform file such a
mutant fails the gate, as a survivor does, and the gate names each one as
`UNCOVERED <file>:<line> <change>`. The gate still runs the other mutants
first, so their survivors are reported in the same run. There is no list of
allowed exceptions: a line no test can reach, such as the failure branch of a
system call, is rewritten or given a way to be tested. In any other file,
neutral, launcher or installer, an uncovered mutant is skipped as before. The
[rolling full mutation pass](#the-rolling-full-mutation-pass) lists them all.

**Coverage on each system.** Linux measures coverage over the whole
workspace. macOS and Windows, since their switches, measure it over their
suite alone: the `climon2-platform` package's tests cover their platform
files, and the launcher's and the installer's own tests cover theirs. The
smoke test and the platform scenarios count for no coverage.

**The worklist.** `cargo xtask uncovered-platform-mutants` measures coverage
of `cargo test -p climon2-platform` alone, the suite each system uses after
its switch. On macOS and Windows, which have switched, the gate itself now
fails on what it lists. It then prints every mutant of this system's own platform
files, registry-listed ones included, that no test of that package reaches.
The launcher's and the installer's files are left out, because they keep
their own package's tests. The command fails on nothing it finds; it is a
list of unit tests to write. Its coverage run replaces the gate's report in
`target/coverage/rust/lcov.info`.

**One run, so one baseline.** A gate starts the mutator once for every file.
Each run first passes the whole unchanged workspace once (the baseline), which
takes minutes, so one run per file would repeat it. But the mutator takes only
one list of lines for all its files. So the gate gives it every line it
selected in any file, and a file can also be mutated on a line number that
was chosen in another file. That only ever tries more mutants, never fewer,
and the plan shows how many each file gains this way. A new file adds all its
lines to the list, so it can gain the most. Until the mutator takes a list per
file, the owner keeps this (2026-11-27).

## Which macOS and Windows jobs a run has

The hosted checks (`check.yml`) test macOS and Windows each in four jobs,
and on `main` in full. Which of them a run has is the system's **tier**. From
`smoke` to `full`, each tier runs the jobs of the tier above it in this table
and more:

| Tier | Runs | Which runs get it |
| --- | --- | --- |
| `smoke` | Release artifact (on Windows the Dist job: the archive, and on macOS the published native header checked against it), and Smoke (the [smoke test](../../GLOSSARY.md) against that archive) | A pull request into `main` whose change does not affect the system |
| `platform` | Also Platform (lint and tests of the `climon2-platform` package, the launcher and the installer) and Scenarios (the system's platform scenarios against that archive: on macOS Apple's vim and `less` in a session, on Windows the console, shell, relay and hub monitor scenarios only Windows has); on Windows also the installer's archive tests when packaging changed | A pull request whose change affects the system, as `tools/affected.py` decides |
| `full` | Also the full test suite on the system, on Windows with the [Test hooks job](windows/quality.md#pull-request-jobs) beside it, and the end-to-end tests against its final archive when packaging changed | A push to `main`, a tag and a release; and a pull request into `main` that changes a test file only this system compiles, when no `platform` job runs it ([One system's test files](#one-systems-test-files)) |
| `off` | Nothing on the system | On macOS, every pull request into a feature branch, and a push to a feature branch that does not affect macOS; on Windows, a pull request into a feature branch whose change does not affect Windows, and every push to a feature branch; and the cases in the feature sections below |

`tools/check-platforms.sh` names each system's tier, and every macOS and
Windows job asks for it. The macOS jobs run on `macos-15`, or on another of
GitHub's machines after a rerun
([When GitHub has no macOS runner](#when-github-has-no-macos-runner)). `merge-ready` requires each system's Release
artifact (Windows dist) and Smoke of every pull request into `main`, and
Platform and Scenarios (and on Windows its archive job, when packaging
changed) of one whose change affects that system, and the full tests' jobs too
of one with the `full` tier.

The full run on `main` keeps the standing guard the pull requests lost: a
difference in shared code that shows only on macOS or Windows fails on
`main` within the hour, and its failure gets a ticket of its own (owner
decisions on [#1662](https://github.com/jackgeek/climon2/issues/1662) and
[#1663](https://github.com/jackgeek/climon2/issues/1663), 2026-12-21). The
repository variables `CLIMON2_MACOS_TESTS` and `CLIMON2_WINDOWS_TESTS`, which
once turned each system's tests on and off, are retired.

### One system's test files

Some test files are compiled for one system only, such as
`crates/climon2-cli/tests/exec_windows.rs`. Most of them run in the full tests
alone, so a pull request that changes one has that system's `full` tier
([#2009](https://github.com/jackgeek/climon2/issues/2009)). Without it, the
changed test would first run on `main`, after the merge.

`tools/affected.py` recognises such a file by its path: `windows` or `macos` is
a word of its name, or of a folder's name below `tests/`
(`exec_windows.rs`, `shared_home_windows/faults.rs`), or its suffix
(`running.windows.tests.rs`). It also lists the helpers that only one system's
test files include. A new test file follows this naming.
`cargo test -p xtask --test one_system_tests` reads what every test file is
compiled for and which tests each job runs, and fails when a file breaks the
naming or no job runs it.

These cases do not ask for the full tests:

- a test file the system's Platform, Smoke or Scenarios job already runs;
- a test file Linux compiles too, a Unix one included: the pull request's Linux
  job runs it;
- a pull request into a feature branch, which keeps
  [its own rule](#feature-branches). The pull request that merges the feature
  branch into `main` has the full tier for every such file the feature changed.

## When GitHub has no macOS runner

GitHub's `macos-15` machines, which are Apple silicon, are sometimes all
busy: on 2026-12-22 a pull request waited over an hour for its macOS release
build ([#1914](https://github.com/jackgeek/climon2/issues/1914)). GitHub ends
a job it has no machine for, after 15 to 25 minutes that day, with "The job
was not acquired by Runner of type hosted", and a job cannot change machine
while it waits.

So each **attempt** of a run asks for the next hosted machine. A run's first
attempt is the run itself, and each rerun of its failed jobs is one more. The
macOS jobs of `check.yml` on a pull request and on a push to `main` ask for:

| Attempt | Machine | Processor | macOS |
| --- | --- | --- | --- |
| 1, 4, 7, … | `macos-15` | Apple silicon | 15 |
| 2, 5, 8, … | `macos-15-intel` | Intel | 15 |
| 3, 6, 9, … | `macos-26` | Apple silicon | 26 |

Intel comes second because GitHub's Intel machines are a pool apart: on
2026-12-22 `macos-26` waited as long as `macos-15` did, and
`macos-15-intel` started within 3 to 13 minutes.

What starts the next attempt is a rerun of the run's failed jobs: **Re-run
failed jobs** on the run's page, `gh run rerun <run> --failed`, or
`tools/agents/ci-failure.sh`, which reruns a job that got no runner. Nothing
reruns by itself, so no workflow needs permission to start runs. A rerun
repeats only the failed jobs and those that waited for them: a job that
passed in an earlier attempt keeps its result and its machine.

A rerun asks for the next machine whatever failed the job. A test that fails
on `macos-15` is rerun on `macos-15-intel`, which runs the other half of the
archive; when it passes there, look at the first attempt's failure before
taking the pass.

GitHub works out a job's name only when the job starts. A macOS job that is
skipped therefore shows its name unevaluated in GitHub's list, as
`Smoke / ${{ (fromJSON(…))[github.run_attempt] || 'macos-15' }}`; that is no
fault, and nothing reads a skipped job's name.

**A check says where it ran.** A job's name ends with its machine, such as
`Smoke / macos-26`, and the Release artifact job, whose name is the
archive's, says it in its summary. Every macOS job runs
`tools/runner-machine.sh` first, which fails the job unless the processor is
the one its machine's label names, and writes a line like this in the job's
summary:

```text
Ran on `macos-15-intel`: Intel (x86_64), attempt 2 of this run.
```

`merge-ready` takes a required macOS job that passed on any of the three
machines, and on no other. When one ran elsewhere than `macos-15`, its
status says so after the pass:

```text
PR #7 passed against main 0123…; macOS jobs on macos-15-intel (Intel)
```

**What each machine proves.** The macOS archive is universal: every binary
holds an Apple silicon half and an Intel half, and a machine runs only its
own half. Any of the three builds the same archive, checks both halves'
signatures and exported symbols, and loads its own half of the client
library. Smoke and Scenarios on `macos-26` test the Apple silicon half on a
newer macOS; on `macos-15-intel` they test the Intel half alone. So a pull
request whose Smoke passed only on its second attempt has not run the Apple
silicon half, and its status says so.

**A release never moves.** A tag's and a release's jobs ask for `macos-15`
on every attempt: `tools/check-platforms.sh` lists other machines only for a
pull request and a push to `main`, and never for a release's call. A release
therefore builds its archive on Apple silicon, runs the full tests there,
and [qualifies](distribution.md#release-qualification) the archive on both
`macos-15` and `macos-15-intel`. When GitHub has no `macos-15` runner, those
jobs fail and nothing is published; the qualification verdict blocks a
release with no Apple silicon evidence.

**The owner's MacBook runs none of this.** The owner allowed it as a last
resort (2026-12-22), and it is not used, for three reasons:

- It is an Intel Mac, so it proves what `macos-15-intel` proves, on a
  machine that is not thrown away after each job.
- `check.yml` runs on `pull_request`, where a fork's pull request runs the
  fork's copy of the workflow. No job of `check.yml` names a machine of the
  owner's, which is the rule the gates keep
  ([Why the jobs run on push](#why-the-jobs-run-on-push)).
- The MacBook's mutation gate and [release timing](#release-timing) keep
  the machine to themselves.

GitHub keeps `macos-15-intel` until it retires the macOS 15 image, which it
has announced for autumn 2027, and supports no Intel Mac after that
([announcement](https://github.blog/changelog/2025-09-19-github-actions-macos-13-runner-image-is-closing-down/)).
The second machine then has to go.

Homebrew has no ready-made bash for Intel Macs and built it from source in
every job there, which took ten minutes in one job and hung in another. So on
a hosted Intel Mac the `controlled-bash` action builds the GNU bash that
`pins/bash.txt` names, from the official source archive checked against the
pinned SHA-256, and keeps the program in the Actions cache for later jobs.
When `ftp.gnu.org` does not answer, it fetches the same archive from a GNU
mirror; the pinned hash decides whether the file is used.
The step has a 15-minute limit in `check.yml`. A machine with bash 5 already
installed, as the owner's MacBook has, uses that and builds nothing.

The release timing workflow's own macOS release build
([Release timing](#release-timing)) still asks for `macos-15` alone.

## Feature branches

A large feature lands on a feature branch, `feature/<name>`, through pull
requests into it, and merges into `main` once, when it is complete. A pull
request into any feature branch runs Linux, plus Windows's platform tier
when its change affects Windows
([#1612](https://github.com/jackgeek/climon2/issues/1612) point 11,
[#1663](https://github.com/jackgeek/climon2/issues/1663)). The pull request
that merges a feature branch into `main` is where its platform changes are
proved, as any pull request into `main` is. `feature/web-monitor` and
`feature/tui-look` follow this rule. The older features below keep named
cases for their ticket branches until the transition's closing ticket
removes them.

### macOS runs after the merge

A pull request into a feature branch runs no macOS job and merges without
waiting for GitHub's macOS machines (owner decision, 2026-12-22,
[#1940](https://github.com/jackgeek/climon2/issues/1940)). Until then it ran
macOS's platform tier when its change affected macOS, and waited hours for a
machine on a busy day. A pull request into `main` keeps every macOS job, so
everything has passed on macOS before it reaches `main`.

The macOS jobs run after the merge instead. The push that merges the pull
request starts `check.yml` on the feature branch. That run has macOS's
platform tier (Release artifact, Smoke, Platform and Scenarios) when what the
push changed affects macOS, as `tools/affected.py` decides against the commit
the push replaced, and no job at all otherwise. It has no Linux and no
Windows job: the pull request ran those. Its jobs change machine on a rerun
as any macOS job does
([When GitHub has no macOS runner](#when-github-has-no-macos-runner)).

No push cancels an earlier push's run, even one still waiting for a machine.
Each run tests only what its own push changed, so a cancelled run's failure
would be lost. The cost is one run for each merge that affects macOS, which
most merges do not.

A failed run is found in three places:

- GitHub marks the merged commit on the feature branch with a red cross, and
  the run is under Actions > Checks, filtered by the branch.
- `tools/agents/feature-macos.sh` lists each failed run of the feature
  branches the coordinator merges into, with the merged commit, the failed
  jobs and the run's address. It reruns a run whose jobs got no runner, up to
  six times.
- `tools/agents/merge-loop.sh` runs that script on every pass and stops with
  its report, which wakes the coordinator. The fix is a pull request into
  the feature branch.

The MacBook's macOS gate keeps its rules, but a pull request into a feature
branch does not wait for it either: `tools/agents/ci-failure.sh` names the
gate while it waits or runs and takes the pull request for green without
it. A gate that has already failed still stops the merge. One that fails
after the merge shows on its own run only, and again on the gates of the
pull request that merges the feature branch into `main`.

## The monitor links feature's branches

The monitor links feature
([#488](https://github.com/jackgeek/climon2/issues/488)) is too large for one
pull request. It lands on a feature branch, `feature/monitor-links`, which
merges into `main` once, when the feature is complete. Each ticket of the
feature has its own branch, a ticket branch, whose pull request targets the
feature branch or another ticket branch. A chain of ticket branches, each
based on the one before, is a stack.

A ticket branch must be named `monitor-links/<ticket>-<slug>`, for example
`monitor-links/489-link-crate`. The name is how the workflow recognises the
branch on a push, which has no pull request to look at.

Stack W is the feature's Windows work: the tickets that build monitor links
on Windows. Its ticket branches are named `monitor-links/win-<ticket>-<slug>`,
for example `monitor-links/win-544-windows-ci`. The `win-` is how the
workflows tell a Stack W branch from the rest (owner decision, 2026-11-28).

These branches are gated as follows (owner decisions, 2026-11-27 and
2026-11-28):

| Branch | On a push | On a manual run |
| --- | --- | --- |
| `monitor-links/win-*` | No gate | The Linux gate and the Windows gate. Each mutates the branch's difference from `feature/monitor-links` |
| Any other `monitor-links/*` | No gate | The Linux gate alone. It mutates the branch's difference from `feature/monitor-links` |
| `feature/monitor-links` | No gate | Every gate. Each mutates the branch's difference from `main` |

A push runs no gate because a gate per push would mutate again, on every push,
all the source the feature has changed so far. Instead, one manual run on the
top branch of a stack gates every ticket branch beneath it:

```sh
gh workflow run quality.yml --ref monitor-links/489-link-crate
```

A manual run on `feature/monitor-links` is the full check before the feature
merges into `main`. Its merge follows the same selection as other merges.

The script `tools/quality-scope.sh` holds these rules. The workflow's first
job runs it, and the gates read its answer.

The feature's pull requests also run fewer hosted checks in
`.github/workflows/check.yml`. A pull request whose base is
`feature/monitor-links` or a `monitor-links/*` branch runs no macOS job,
whatever it changes. Its Windows jobs depend on its head:

- From a Stack W branch it runs Windows's platform tier.
- From any other branch it runs Windows's platform tier only when its change
  affects Windows, as `tools/affected.py` decides against the pull request's
  base, so that a Windows edit never merges untested.
  Otherwise it runs Linux only.

The Windows Quality job never runs on these pull requests: the manual runs
above gate them. Every platform runs on the pull request that merges
`feature/monitor-links` into `main`. The script `tools/check-platforms.sh`
holds these rules, and the workflow's first job runs it.

## The TUI redo feature's branches

The TUI redo ([#845](https://github.com/jackgeek/climon2/issues/845)), the
rework of the monitor's terminal interface, lands the same way as monitor
links: on the feature branch `feature/monitor-ui-redo`, through ticket
branches named `monitor-ui-redo/<ticket>-<slug>`, for example
`monitor-ui-redo/850-annotations-daemon`. Its pull requests are tested on
Linux alone, and the pull request that merges the feature branch into `main`
is tested on every platform (owner decision, 2026-12-11). It has no Stack W:
a `win-` in a ticket branch's name changes nothing.

The gates on the owner's machines run as follows:

| Branch | On a push | On a manual run |
| --- | --- | --- |
| `monitor-ui-redo/*` | No gate | The Linux gate alone. It mutates the branch's difference from `feature/monitor-ui-redo` |
| `feature/monitor-ui-redo` | No gate | Every gate. Each mutates the branch's difference from `main` |

As for monitor links, one manual run on the top branch of a stack gates every
ticket branch beneath it, and a manual run on `feature/monitor-ui-redo` is the
full check before the feature merges into `main`.

In `.github/workflows/check.yml`, a pull request whose base is
`feature/monitor-ui-redo` or a `monitor-ui-redo/*` branch runs no macOS job
and no Windows job, whatever the repository variables say and whatever it
changes, Windows-only code included. Every platform runs on the pull request
that merges `feature/monitor-ui-redo` into `main`. The scripts
`tools/quality-scope.sh` and `tools/check-platforms.sh` hold these rules
alongside the monitor links ones.

## The TUI look feature's branches

The TUI look ([#1455](https://github.com/jackgeek/climon2/issues/1455)) gives
the monitor's terminal interface the web view's look. It lands as the TUI
redo did: on the feature branch `feature/tui-look`, through ticket branches
named `tui-look/<ticket>-<slug>`, for example `tui-look/1460-drawers`. Pull
requests into its ticket branches are tested on Linux alone: not on Windows
(owner decision, 2026-12-18), and not on macOS, as for any feature (owner
decision, 2026-12-22, [#1940](https://github.com/jackgeek/climon2/issues/1940));
pull requests into the feature branch
follow the rule of [Feature branches](#feature-branches), and the pull
request that merges the feature branch into `main` is tested as any other. It has no Stack W: a `win-` in a
ticket branch's name changes nothing.

The gates on the owner's machines run as follows:

| Branch | On a push | On a manual run |
| --- | --- | --- |
| `tui-look/*` | No gate | The Linux and macOS gates. Each mutates the branch's difference from `feature/tui-look` |
| `feature/tui-look` | No gate | Every gate. Each mutates the branch's difference from `main` |

As for the TUI redo, one manual run on the top branch of a stack gates every
ticket branch beneath it, and a manual run on `feature/tui-look` is the full
check before the feature merges into `main`.

In `.github/workflows/check.yml`, a pull request whose base is a
`tui-look/*` branch runs no Windows job, whatever it changes, Windows-only
code included, and no macOS job: its change reaches macOS with the push that
merges it into `feature/tui-look`
([macOS runs after the merge](#macos-runs-after-the-merge)).
A pull request into `feature/tui-look` itself follows the rule of
[Feature branches](#feature-branches). Every platform runs on the pull
request that merges `feature/tui-look` into `main`. The scripts
`tools/quality-scope.sh` and `tools/check-platforms.sh` hold these rules.

## Skipping a squash-merge's gates on main

A pull request's gates run on its branch's push, and they run again on the
push its merge makes to `main`. The Linux gate can take hours on the one Linux
machine, so that second run delays every other branch
([#442](https://github.com/jackgeek/climon2/issues/442)).

A squash-merge of a branch that is up to date with `main` gives `main` the same
**tree**, the snapshot of every file, as the branch's last commit. So on a
push to `main`, a job on a GitHub-hosted runner runs
`tools/quality-prior-run.py` before the gates start. The script looks through
the last 100 successful `quality.yml` runs for a push to another branch whose
commit has that tree. When it finds one in which every gate passed, the gates
on `main` are skipped. The run's summary names the tree and the run it relied
on.

"Every gate" means each gate the push to `main` selects and the repository
variable `CLIMON2_OWN_RUNNERS` enables (see [Turning it on](#turning-it-on)).
A skipped Windows job, for example, is fine for a Linux-only change but
cannot count as a Windows pass
([#447](https://github.com/jackgeek/climon2/issues/447)).

When no run has the tree, the script asks GitHub
which pull request the push merged, and takes the latest passed run on that
pull request's branch. If that run's commit differs from the merged one only
in [ignored files](#what-runs-where), and its gates passed, the gates on
`main` are skipped too. This reuse applies after merging, never to the
required status on a new pull request head.

The gates on `main` still run in every other case:

- a push to any other branch, or a manual run of the workflow;
- a push to `main` whose tree no passed branch run had, such as a direct push
  or a merge of a branch that was not up to date;
- a branch run of that tree in which a listed gate failed or was skipped;
- a merge made while the branch's gates were still running, since the look-up
  finds only finished runs;
- the look-up failing, for example because GitHub's API did not answer. Its
  job may fail without turning `main`'s run red.

So wait for the branch's gates to pass before you merge. A merge made earlier
runs the gates again on `main`, and the Linux gate holds its machine for up to
hours while every other branch waits.

The branch's gate mutated at least the source that `main`'s push changes: the
two trees hold the same gated files, and the branch's gate compared against an
older or equal `main`.

Release qualification does not use these machines. It still runs on
GitHub-hosted runners, from `check.yml`, so its evidence records name a
known image. Its hosted Apple-silicon macOS-only CRAP and mutation job runs
for release qualification only: pull requests and pushes rely on the MacBook
for macOS-only source.

The Mac is an Intel machine, while GitHub's macOS gate runs on Apple silicon.
macOS-only source that differs by architecture is qualified here on x86-64
only.

## The rolling full mutation pass

A gate that mutates only what a push changed misses some faults: a mutant
that survives in code no recent pull request touched, a change in one file
that weakens the tests of another, and anything a narrowed selection left out.
So each squash-merge to `main` requests one **slice**, a tenth of the shipped
files, whole. Ten merges in a row request every slice
([#452](https://github.com/jackgeek/climon2/issues/452)). The workflow
`.github/workflows/quality-full.yml` chooses the slice and runs
`.github/workflows/quality-slice.yml` for it.

### Slices

A file's slice is a number from 0 to 9, taken from a SHA-256 hash of its
path. A file keeps its slice when other files are added or removed, and a new
file joins a slice straight away, so no file misses its turn. Slices hold
whole files, so they differ in size: by lines of source, in November 2026 the
largest was about five times the smallest.

Each machine mutates the files of the slice that it qualifies:

| Machine | Slice pass | What it mutates |
| --- | --- | --- |
| Omarchy PC | `cargo xtask mutate --mutate-slice <k>` | The slice's shared and Linux-only files |
| Windows VM | `cargo xtask mutate --native-only --mutate-slice <k>` | The slice's registered Windows files |
| MacBook | `cargo xtask mutate --native-only --mutate-slice <k>` | The slice's macOS-only files |

A native machine whose slice holds none of its files passes at once. On the
Omarchy PC such a slice prints "No shipped Rust source in slice k to mutate."
The CRAP check scores only the slice's files too, so each slice's findings are
its own.

### When it runs

Twice an hour, `tools/quality-full-run.py` reads `main`'s first-parent
history. It counts a commit whose subject ends in a pull request number,
such as `Fix the frame (#438)`, as a squash-merge. The 110th requests
slice 0, the 111th slice 1, and so on. The count includes documentation
merges and goes by subject alone, even on a direct push.

The **Full mutation backlog** issue, opened by GitHub Actions, holds the last
commit seen and the outstanding slice numbers. Leave it open. Several
requests for one slice take just one place in the queue. A missed schedule
loses no merges: the next run reads everything after the saved commit.
On first use or after a history rewrite removes that commit, it reconstructs
the requests from the whole history.

To request a pass by hand, choose Actions > Full mutation > Run workflow
on `main`, then a slice or `all`. This puts the requested slices first.
It starts at most one now and leaves the rest for later runs. Each pass
uses the latest `main` at selection time, pinned to the same commit on every
machine. A manual request does not change the rotation.

### How it stays out of the way

The rolling pass is not a merge requirement. One scheduler at a time can
update the backlog, run a slice and report it. The hosted scheduling job
checks once for queued or running **Quality** jobs and for the current
`main` push's Quality run. If the gates are busy, the push has not appeared
or GitHub cannot confirm the machines are idle, the scheduler leaves the
work pending and exits. No runner sleeps between attempts.

Before dispatch, the scheduler moves the chosen slice to the back of the
queue. Only a delivered report with a log and exit status 0 from every
enabled machine removes it. A cancellation, failure, timeout or missing
report therefore leaves the slice due without holding up other slices.
The findings issue is separate from the backlog.

A gate pushed after a slice starts can still wait for that machine.
Mutation has a 3 h 45 min limit on Linux and 1 h 45 min on Windows and
macOS. The job limits of 5 h and 2 h 30 min also allow for checkout,
set-up and log upload.

### Reading the results

After the machines finish, a hosted job reads each one's log. It lists:

- each function whose CRAP score is over 5;
- each `SURVIVED` mutant, which no test killed;
- each `UNCOVERED` mutant, on a line no test runs;
- a machine whose pass failed without any of these, such as a failed
  baseline, whose set-up failed, or that timed out;
- a machine listed in `CLIMON2_OWN_RUNNERS` whose job left no log at all.

It writes that list in the slice's own comment on one open issue titled
**Full mutation pass findings**, opened by `github-actions`. The issue's
description is a fixed note on how to read it. Each slice has one comment,
headed "Slice k of 10", with a part per machine, and a hidden marker by which
each pass finds its own slice's comment. A pass rewrites only that comment,
or adds it when the slice has none yet, so the issue always holds each
slice's latest findings, and a clean pass clears its comment. A later pass of
the same slice simply rewrites it.

A machine that didn't run keeps its part with a dated "Did not run on ..."
note, saying whether it isn't in `CLIMON2_OWN_RUNNERS` or its job left no
log. Each new note replaces the one before. A busy scheduler leaves all
findings untouched.

A pass that needs you opens the issue if none is open, or adds a short
comment with the run's link, which notifies you, since an edited comment
doesn't: one with findings, a failure or a missing log. A clean pass
never opens the issue or adds such a notice; it edits its slice's
comment quietly. Close the issue once every slice's comment is clean. Each
machine's whole log is kept with the run, as artifacts
such as `full-run-linux-3` for slice 3. On the Mac it also holds the evidence
of any daemon test whose readiness wait failed.

A pass whose CRAP check fails stops before it mutates, as every gate does.
CRAP scores every function in every gate, so a pull request that breaks it
has already failed its own gates.

## Release timing

Tests read no real clock: a test that needs time to pass moves a clock it
owns, a **hook clock**, which only a test build of climon2 reads. A release
archive has no test hooks, so no test clock can drive it. Against an
archive, the suites therefore check only that a thing happens, such as "the
monitor exits", and never how long it took. Some of what the spec promises
is a time in seconds, such as "the monitor exits 2 to 5 seconds after its
exit starts". Checking that on an archive means reading the real clock, and
on a loaded machine a real-clock check fails for no fault of the code.

The **release-timing suite** holds those checks
([#1820](https://github.com/jackgeek/climon2/issues/1820)).
`cargo xtask release-timing --archive <archive>` runs each scenario of this
system against the archive and checks its bounds on the suite's own clock.
Each bound is one entry of `xtask/src/release_timing/bounds.rs`, which says
what the spec promises, which test shows it, and the least and most time
allowed. The test marks the two moments a bound runs between with
`climon2_test_term::release_timing::mark`, which reads no clock and does
nothing outside the suite. A failed scenario, a missing mark and a bound
outside its limits each fail the suite. `xtask/tests/test_timing.rs` states
that the suite's own files are outside the timing rules.

The workflow `.github/workflows/release-timing.yml` runs the suite:

- once a day on `main`, at 04:23 UTC, against archives it builds on hosted
  runners. A day on which `main` did not change runs nothing: the run first
  asks `tools/release-timing-due.py` whether a daily or manual run already
  timed `main`'s head commit;
- by hand, from the workflow's page or with `gh workflow run
  release-timing.yml`, on any branch;
- on every release, from `release.yml`, against the release's own archives.
  It does not hold up publishing;
- never on pull requests, for the reason in
  [Why the jobs run on push](#why-the-jobs-run-on-push), and no longer on a
  push.

Until 2026-12-22 it ran on every push to `main`. Each run takes every own
machine in turn, and `main` changes many times a day, so the owner moved it
to once a day
([#1940](https://github.com/jackgeek/climon2/issues/1940)). A bound that a
change breaks is now found within a day, by the next daily run, and before
any release.

None of the three starts is open to code from a fork. GitHub runs a schedule
only from the default branch of the repository that holds the workflow, so a
fork's copy runs in the fork, which has none of these machines. Only people
with write access can start a run by hand or push a release's tag.

Each system runs on its own machine while `CLIMON2_OWN_RUNNERS` lists it,
and only while no gate loads that machine. Every gate job in `quality.yml`
has a concurrency group of its own that queues and never cancels:
`own-hardware-linux-gate`, `own-hardware-windows-gate` and
`own-hardware-macos-gate`. A runner runs one job at a time, so a job on a
gate's runner never runs beside that gate. The Linux and Windows gates share
the PC but [start at once](#what-runs-where), so they cannot share one group.
Instead each release-timing job takes one gate's runner and the other's
group:

| Job | Runner | Concurrency group |
| --- | --- | --- |
| Linux | Omarchy PC, Linux | `own-hardware-windows-gate` |
| Windows, after the Linux job | Windows VM | `own-hardware-linux-gate` |
| macOS | MacBook | `own-hardware-macos-gate` |

The rolling full mutation pass has no such group, so a slice can still run
beside a release-timing job of another system.

A failed bound fails the daily run's job on `main`. Its fix gets its own ticket, which
goes ahead of the queue as CI tickets do.

To add a bound, mark its two moments in the scenario where the test read the
clock, then add an entry to `bounds.rs` that names the scenario, the marks
and the limits the test held. A mark made more than once is counted by
number, as for the gaps between successive dials; as the last one before
the bound's end, as for the last unit an end can have heard before it
noticed silence; or pairwise with its end's marks, as for each call the
library host makes. A program the scenario runs can mark too: the library
host marks the library's calls, from `climon2_test_net::release_timing`.

Two kinds of entry go further:

- A scenario that cannot reach its moment without a test hook runs against
  the workspace's own test build instead of the archive, when the bound
  holds in real time there too. LIB-06's cleanup wait is one: the library
  waits for its workers on the system's clock in every build.
- A test that once slept to hold that something did not happen meanwhile
  calls `release_timing::hold` instead. The suite answers that mark only
  after the time `HOLDS` in `bounds.rs` gives it, so the scenario waits
  that long only when the suite runs it.

## Why the jobs run on push

The repository is public. A pull request from a fork runs the workflow file
from the fork, so any guard written in the workflow could be deleted by the
pull request it guards. These jobs therefore never run on `pull_request`.
They run on `push`, which only people with write access can do. GitHub shows
each result on the pull request whose head is that commit, as with any other
check.

The machines still run code from any branch pushed to the repository. Each
runner runs as its own account, so a job cannot read the owner's files or
credentials. On the Windows VM that account must be an administrator: the
gate's tests expect a full administrator token, as the GitHub runner has. An
administrator can read anything on the VM, so the agents' GitHub credentials
there are not protected from a job. Only push access protects them.

## Turning it on

A job runs only while the repository variable `CLIMON2_OWN_RUNNERS` lists its
platform, for example `linux,windows,macos`. A push therefore never waits on
a machine that is not set up yet. Set it under Settings > Secrets and
variables > Actions > Variables, and add each platform as its machine comes
online.

Once a platform is listed, its gate's result is the check to wait for. The
local gate in [Running the gate locally](windows/quality.md#running-the-gate-locally)
is no longer needed for that platform.

## Setting up a machine

Every machine needs the same base:

1. **A runner account.** Make a separate account for the runner, such as
   `c2runner`, rather than using your own.
2. **The tools.** Install Git, [rustup](https://rustup.rs) (the repository's
   `rust-toolchain.toml` picks the toolchain) and Python 3.11 or later.
3. **The runner.** Under Settings > Actions > Runners > New self-hosted
   runner, pick the machine's OS, then follow the download steps as the
   runner account. Configure it with the extra label and a name:

   ```sh
   ./config.sh --url https://github.com/jackgeek/climon2 --token <token> \
     --name <machine> --labels climon2-quality --unattended
   ```

4. **A service.** Install the runner as a service so it starts at boot:
   `sudo ./svc.sh install c2runner` and `sudo ./svc.sh start` on Linux. On
   Windows, answer yes to "run as service" during `config.cmd` and give it the
   runner account. macOS needs a different service, described under
   [MacBook](#macbook).
5. **Its environment.** Put machine-specific settings in the `.env` file in
   the runner's folder, one `NAME=value` per line, then restart the service.

Each gate keeps its build and its quality tools in the runner's work folder
between runs (`clean: false`), so only the first run builds everything.
That folder also keeps the files Git ignores or does not track from whichever
branch ran last, so each gate first removes any `crates/` subfolder with no
`Cargo.toml`: a leftover one would stop Cargo loading the workspace.

Tests also leave folders in `/tmp` when the gate kills them at their
timeout, because a killed test cannot remove its own. On the PC `/tmp` keeps
its files in memory, so these folders used up its memory. So each `cargo
xtask` run gives its tests one folder of their own in `/tmp`, and removes it
when the run ends, however its tests ended. A gate that is cancelled cannot
remove its folder, so every gate runs `cargo xtask clear-test-tmp` before and
after each run. That command removes only what tests leave, by name, and only
what is not in use. A run's folder is in use while its run holds the lock in
it. Anything else is in use until nothing has changed it for an hour. A live
session touches its runtime folder more often than that. It looks in these
places:

- **Linux and macOS:** `/tmp` and `$TMPDIR`, taking only the runner
  account's own entries.
- **Windows:** the runner account's `%TEMP%`, and the test folders in
  `%LOCALAPPDATA%\c2t` whose lock no test holds.

### Omarchy PC

Install the test prerequisites the Linux CI job uses:

```sh
sudo pacman -S --needed base-devel git rustup python clang shellcheck vim less
```

`/bin/bash` must be GNU bash 5, which it is on Arch. The workflow runs the
Linux gate with eight mutation workers (`CLIMON2_MUTATION_WORKERS`); see
[Sharing the PC](#sharing-the-pc) and
[Test programs at once](#test-programs-at-once).

### Windows VM

Install Python 3.13, Git for Windows (the jobs run in its bash), the Visual
Studio Build Tools with the C++ workload, and PowerShell 7 at
`C:\Program Files\PowerShell\7`. The tests use that PowerShell 7 and
refuse the Microsoft Store copy. Make the runner account a local
administrator.

If an installer cannot run, two copies work instead. The runner on the
owner's VM uses both:

- **Python:** a copy of another Python 3.13 installation's folder, such as
  `C:\c2runner\python313`.
- **PowerShell 7:** the release's `win-x64` zip unpacked into
  `C:\Program Files\PowerShell\7`, once its SHA-256 matches the release's.

Turn Smart App Control off, in Windows Security under App & browser control.
In its evaluation mode, which a new Windows installation starts in, it checks
every program the first time it runs. A gate builds new test programs for
every mutant, and each first run then waited 2.5 seconds on average and up to
24, which more than doubled the time of a pass of the tests and made tests
that start a daemon time out. Windows does not let it be turned on again
without a reset. `(Get-MpComputerStatus).SmartAppControlState` shows its
state, which must be `Off`.

Give the runner its own Rust as well. Set `RUSTUP_HOME` and `CARGO_HOME` to
folders of its own, and put their `bin` folder first on the `PATH` in its
`.env`. Otherwise it would use the toolchain of whoever installed rustup.

Create, once, the second, non-administrator account the cross-account test
logs on as. In an elevated PowerShell:

```powershell
$password = Read-Host -AsSecureString
New-LocalUser -Name c2second -Password $password -AccountNeverExpires -PasswordNeverExpires
Add-LocalGroupMember -Group Users -Member c2second
```

Then the runner's `.env`:

```text
CLIMON2_QUALITY_PYTHON=C:\Program Files\Python313\python.exe
CLIMON2_TEST_CONPTY_CACHE=C:\c2runner\conpty
CLIMON2_SECOND_ACCOUNT=c2second
CLIMON2_SECOND_ACCOUNT_PASSWORD=<its password>
```

Use the Python path the installer reports.

### MacBook

Install the Xcode Command Line Tools (`xcode-select --install`), then
[Homebrew](https://brew.sh), and through it `python@3.13`, `shellcheck` and
`bash`. The job uses the bash 5 in `/opt/homebrew/bin` or `/usr/local/bin`,
never `/bin/bash` 3.2, and asks Homebrew only when neither is bash 5. The
runner account need not own Homebrew. Homebrew installs Python as
`python3.13` only, so `python3` on the path is still Apple's 3.9, which is
too old; the `.env` names the right one. In the runner's `.env`:

```text
CLIMON2_NATIVE_MUTATION_WORKERS=4
CLIMON2_QUALITY_PYTHON=/usr/local/bin/python3.13
```

The runner also reads its path from `.path` in its folder. Make that one line
that puts the runner account's `~/.cargo/bin` and `/usr/local/bin` first:

```text
/Users/c2runner/.cargo/bin:/usr/local/bin:/usr/local/sbin:/usr/bin:/bin:/usr/sbin:/sbin
```

Do not use `svc.sh` on macOS. It installs a launch agent, which runs only
while its account is logged in, and a runner account never logs in. Install
a launch daemon instead, which starts at boot and runs as the runner account:

```sh
cd /Users/c2runner/actions-runner
label=actions.runner.jackgeek-climon2.<machine>
sudo cp bin/runsvc.sh runsvc.sh && sudo chown c2runner:staff runsvc.sh
sudo -u c2runner mkdir -p /Users/c2runner/Library/Logs/$label
sed -e "s|{{SvcName}}|$label|g" -e "s|{{RunnerRoot}}|$PWD|g" \
    -e "s|{{User}}|c2runner|g" -e "s|{{UserHome}}|/Users/c2runner|g" \
    bin/actions.runner.plist.template | sudo tee /Library/LaunchDaemons/$label.plist >/dev/null
sudo launchctl bootstrap system /Library/LaunchDaemons/$label.plist
```

To restart it after changing `.env`, run
`sudo launchctl kickstart -k system/$label`.

Stop the Mac sleeping while it is plugged in (System Settings > Battery >
Options, or `sudo pmset -c sleep 0`), or a job waits until it wakes.

## Timeouts

A hung test once held the Linux runner for six hours while every other push
waited ([#401](https://github.com/jackgeek/climon2/issues/401)). Two kinds of
timeout now bound a gate.

The first bounds each mutant. A mutant's tests run in **stages**: its library
tests, then its crate's integration tests, then the whole suite, which is the
full workspace except on Windows. There the suite is a list of `cargo test`
runs and a mutant has no earlier stages: it runs the entries that name its own
crate first, so its own tests can kill it before another crate's run, and then
the rest in order. Before the entries it moved, it builds the entries they
moved past without running them: a test may start a program that an earlier
entry builds, as the CLI's tests start the daemon. Before any mutant runs,
`tools/test-mutation.py` times each stage once, unloaded. On Windows that
timing is not a run of its own: the mutator runs the unchanged suite once
itself before it starts any mutant, and that run is the one timed. Each earlier stage
then gets 10 times its run, and the mutant's whole run gets 10 times one run
of the suite, which keeps it inside the mutator's own timeout. On Windows each
entry of the suite also gets 10 times its own run, and at least a minute, so a
mutant that makes one crate's tests hang ends after that entry's time, not
after the whole suite's. A mutant that outlives a timeout counts as killed, as
one that fails a test does. Where each test program has a timeout of its own
(see [Test programs at once](#test-programs-at-once)), an earlier stage or a
Windows entry has none: the programs' timeouts bound it, and only the whole
run's timeout is left over them.

The mutator runs several mutants at once, each in a **worker**: a folder that
stands in for the checkout, with a copy of the one file being mutated. When a
worker moves to another file, the mutator removes its folder and makes a new
one. The worker's build is not removed with it. On Linux and macOS it waits
beside the folder and is first
[brought back to the gate's build](#where-a-gates-time-goes). On Windows it is
kept in `target/mutation-kept`, one folder for each worker, and Cargo reaches
whichever worker is current through one fixed path there. A worker therefore
copies the gate's build once and afterwards builds only what a mutant
changed. Without that, every mutated file began with each worker copying
several gigabytes and building every crate again, about a minute and a half
for each file. Before any mutant runs, the gate builds and tests the unchanged
source in one worker, to tell a broken worker from a killed mutant; that
check has a kept build of the same kind. A kept build stays for the next
gate, and starts again when `Cargo.lock` or `rust-toolchain.toml` changes.
Deleting `target/mutation-kept` is always safe.

When a stage ends, whether it passed, failed or timed out, the script ends
every process its tests started. That includes a `climon2-daemon` that left
the test's session and whose parent has exited, which killing a process group
misses. The hung runs left exactly such daemons, still holding the mutator's
output pipe, so the mutator waited for them. The script finds these processes
by parent and by an executable in the worker's build folder or in the
private temporary folder (`TMPDIR`, or `TMP` and `TEMP`) it gives the tests.
On Linux it also adopts orphaned processes, so parents alone find them. The
tests write to a file rather than to the mutator's pipe, so a process the
search missed could not stall the mutator either.

A cancelled gate is killed before the script can do this. GitHub then kills
the processes it listed, one at a time. A test that keeps forking adds new
ones while it waits to be killed, and a daemon that clears its environment is
not on the list at all. Two cancelled gates left about 1,200 such processes
running for half a day
([#1748](https://github.com/jackgeek/climon2/issues/1748)). So each gate also
runs `tools/test-mutation.py sweep target` before it starts and again after
it ends, cancelled or not. That ends every process whose executable is in the
workspace's `target` folder, and what those processes started. The
end-to-end tests' forking helper also makes each child it forks end when its
test program ends.

The second bounds each job. `quality.yml` gives each a `timeout-minutes`, a
clear margin over the longest passing run of its gate. GitHub fails a job
that reaches it, ends the job's processes, and the runner takes the next job.

| Gate | Longest passing run, by 2026-11-25 | Timeout |
| --- | --- | --- |
| Linux | 171 min, 287 mutants; the others 4-109 min | 720 min |
| Windows | 68 min | 240 min |
| macOS | none yet | 120 min |

The Linux limit was 240 minutes until 2026-12-17, when #1257, which combines
eighteen pull requests and has 893 mutants, reached it without a hang. The
Windows limit was 120 minutes.

## Memory

On 2026-12-23 a mutant made one test program take memory without end. It
reached 35 GB on the Linux PC, which has 60 GB, and everything else on the PC
was pushed out to swap
([#2037](https://github.com/jackgeek/climon2/issues/2037)). So a run of a
mutant's tests now has a memory limit on Linux: 4 GiB for all its processes
together, test programs and the daemons they start alike.

`tools/test-mutation.py` adds up what those processes hold about twice a
second. Over the limit, it ends the run with every process it started. The
mutant then counts as killed, as one that outlives a timeout does. The gate's
log names each such mutant and the largest processes, with the crate whose
tests started them, before the mutator's results:

```text
1 mutants were stopped for memory, and count as killed:
  crates/climon2-web/src/lib.rs:43: its tests held 4310 MiB of memory, over the limit of 4096 MiB; the largest of 21 processes: 4102 MiB server-1f2bffb6c07614f7 (tests of climon2-web), 31 MiB climon2-daemon (tests of climon2-web), 27 MiB python3.14
```

Where the same limit ends a run of the unmutated code, whether the mutator's
own or the one that measures the timeouts, the gate fails and its log says
`Stopped for memory: the unmutated code`.

**What counts.** The limit bounds the memory the processes hold, in RAM or
swapped out, and counts once what several of them share. Some tests fork over
2,000 processes from one of about 40 MB. Added up one by one they seem to hold
80 GB, when together they hold 0.6 GB. The limit does not bound:

- **Address space:** memory a program reserves and does not use costs nothing.
- **Files:** neither the pages Linux caches, which it can drop, nor what tests
  write to `/tmp`, which on the PC is memory.
- **The time between two looks:** a program can write about 4 GB a second on
  the PC, so it can pass the limit by some 2 GB before it is seen, and by more
  when the machine is loaded.
- **Everything else in a gate:** builds, the coverage run, the load rounds and
  the check of a worker with unchanged code.

**Why 4 GiB.** The whole suite, run on 2026-12-23 as a worker runs it, with 8
programs at once and 4 test threads each, held 0.84 GiB at its peak. The
largest single test program held 0.6 GiB, and the eight largest would hold
2.6 GiB if their peaks fell together. Eight workers at 4 GiB each hold 32 GiB,
under the 40 GiB below. To try another limit, set
`CLIMON2_MUTATION_MEMORY_LIMIT` to a number of MiB; to change it for good, change
`MEMORY_LIMIT_MIB` in the script.

Outside that limit, this is what bounds a gate's memory on each machine:

| Machine | One mutant's tests | The whole gate |
| --- | --- | --- |
| Linux PC | 4 GiB, as above | 40 GiB with no swap: the runner's systemd service has `MemoryMax=40G` and `MemorySwapMax=0` |
| Windows VM | Nothing | Nothing but the VM's own memory, 30 GB, and its page file. The rest of the PC is safe, but other work in the VM is not |
| MacBook | Nothing | Nothing: the runner's launch daemon sets no limit, so a test can fill the laptop's memory and swap |

On Windows and macOS a mutant that takes memory without end is stopped only by
its [timeout](#timeouts), or when an allocation fails.

The Linux limit is not a control group (cgroup) of its own for each mutant,
which the kernel would enforce with no time between looks. The runner's account
may not make one: its service does not delegate its cgroup (`Delegate=no`),
and the account has no systemd user session.

## Sharing the PC

The Linux gate and the Windows gate run on the same PC, the Windows one
inside the VM, and a run's two gates [start at once](#what-runs-where), so
they load the PC together. A test that fails under that load gets its own
ticket; the gates are not throttled to avoid it. The workflow sets their
mutation workers,
set in `quality.yml`: eight on Linux, eight on Windows. The PC has 32 CPUs and
the VM has 16 of them, so the Linux gate aims to keep the other 16 busy (owner
decision, 2026-12-19). Linux had four workers until 2026-12-02, when its
workers began to run several test programs at once, and two until
2026-12-19 (see [Test programs at once](#test-programs-at-once) and
[Raising the Linux gate's load](#raising-the-linux-gates-load)); what follows
is how the counts were first found, with both gates running at once.

How many is a trade-off. With 6 workers each, with 2 build jobs and 2 test
threads per worker, end-to-end tests missed their deadlines on both gates.
With one worker each, nothing failed, but the PC sat at 1-14% busy: a worker
spends most of its time waiting on its tests' processes, pipes and timeouts.
So on 2026-11-23 the owner asked to raise the workers until tests start to
fail, then back off a little. Three workers passed on both gates at once
on 2026-11-23, finishing the Linux gate in 1 h 50 min and the Windows gate
in 1 h 8 min. But the Windows VM's 16 GB ran critically low on memory while
they did, so only the slower Linux gate stepped up to four. Then, with Linux
at four, the Windows gate's load still made the Linux gate's coverage-stage
timing tests fail twice running (an 8 MiB flood with a 15 s deadline took
29 s), so Windows went down to two.

On 2026-12-02 the VM had 30 GB, and Windows went up to eight. A Windows gate
of 75 mutants took 21 min 24 s with two workers and 18 min 40 s with eight,
and eight left 18 GB of memory free. Its load on the Linux gate was not
measured then. If the Linux gate's timing tests fail while a Windows gate
runs, take Windows down again.

Each worker builds and tests the workspace on its own.
`CLIMON2_MUTATION_WORKER_JOBS`, also set in `quality.yml`, gives its Cargo 4
build jobs and 4 test threads. The gate measures its stage timeouts under
the same limit.

The rest of the gate, such as its own coverage build and test run, gets 4
build jobs and 4 test threads (`CARGO_BUILD_JOBS` and `RUST_TEST_THREADS`).
Without a limit, one gate's baseline test run used every thread its machine
has, and the other gate's timing tests failed while it ran. At 8, the Linux
gate's coverage-stage timing tests still failed while the Windows gate built
and tested at the same time, so on 2026-11-23 the owner chose 4.

Each worker also has its own target folder. On Windows, one with debug info
nears 8.4 GB, and 6 of them filled the VM's disk. So every gate builds its
workers without debug info, which halves that.

Change the values in `quality.yml` to resize either.

## Test programs at once

Cargo builds each crate's unit tests, and each file in its `tests/` folder,
into a **test program**, and `cargo test` runs a workspace's test programs one
after another. climon2 has about 300, and most of their time goes on waiting
for the daemons, relays and terminals they start. Run that way on the 32-CPU
Omarchy PC, the suite took eleven minutes with one or two CPUs busy, and a
gate runs the suite at least seven times.

So the gate runs its test programs several at once, with
`tools/parallel-tests.py`. The script has Cargo build and start every test
program as usual, but under a test runner that only notes the program, with
the folder, environment and arguments Cargo gave it. It then runs the noted
programs at once, each exactly as noted. Cargo still runs the documentation
tests itself. The whole suite then takes about a minute and a half.

A test program that hangs is ended after 20 minutes, and the gate fails
(#1269). The slowest program took 194 seconds on the Windows VM, the slowest
runner, and a hung test normally gives itself up after five minutes, so only
a program that would never end gets there. The log then holds what the program
wrote, its name, and the tests that had started and not ended:

```text
Killed `climon2-relay unittests src/lib.rs`: it outlived its 1200.0s program timeout
Its tests that had started and not ended: links::tests::a_test, links::tests::another
```

Everything the program started is ended with it. To find a process whose own
starter has already ended, the script gives each program one variable that
Cargo does not, `PARALLEL_TESTS_PROGRAM`, which what it starts inherits. It
also ends a process that still writes to the program's output, which what the
program starts inherits too. That finds a macOS system program such as
`sleep`, whose variables macOS hides while System Integrity Protection is on.
A process that cleared its variables and sent its output elsewhere is missed.
On Windows, where other processes' variables are not easily read, such a process
is left to the runner's clean-up at the end of the job. The mutation stage measures a shorter timeout
for each program, and uses that instead.

| Variable | Usual value | What it sets |
| --- | --- | --- |
| `CLIMON2_GATE_TEST_JOBS` | 16 on Linux; elsewhere a quarter of the CPUs | Test programs at once in the gate's own runs: its tests and its coverage run |
| `CLIMON2_MUTATION_WORKER_TEST_JOBS` | 8 on Linux, for each worker however many there are; elsewhere three quarters of the CPUs, shared among the workers: 3 each for 4 workers on 16 CPUs | Test programs at once in each mutation worker, in each suite of a load round, and in the run that measures the stage timeouts, so that those fit the workers |

Setting either to `0` gives that part of the gate back to `cargo test`.
`cargo xtask test` alone still uses `cargo test`.

The Linux numbers were measured on the 32-CPU PC. The macOS-only and
Windows-only gates take the same shares of their own machine's CPUs, at
least one each (#1147). The 16-CPU MacBook, with the 4 workers its runner's
`.env` sets, runs 4 programs at once in its coverage run and 3 in each
worker and in the run that measures the stage timeouts. The Windows VM's 8
workers each run one program at a time unless the VM has more than 21 CPUs,
as they did before; its coverage run gets a quarter of its CPUs. Set either
variable in the runner's `.env` or in `quality.yml` to change them. A test
that fails under this load gets its own issue: the settings stay.

Before this, the native gates ran their test programs one at a time. #1147
first proposed running only the tests that can reach the changed files,
chosen by crate dependency. It was rejected: on macOS nearly every test crate
depends on `climon2-platform` or `climon2-install`, so it would have saved
about 5% of the coverage run, and on Windows the CLI's tests start the daemon
and relay programs without depending on their crates, so it was unsafe.

From 2026-12-02 to 2026-12-19 the Linux workers shared 24 programs, two
workers of 12, because more failed tests. With 32, the hub monitor in an
end-to-end test could not confirm its clients' shutdown inside its ten-second
deadline and exited 125. With 64, the PC's load average passed 250 and every
suite of a load round failed on tests that ran out of time. Eight workers of
3 programs each were slower than two of 12: the same gate of 10 mutants took
41 minutes, not under 20, since the gate's unloaded runs of the suite use a
worker's number. Since then the tests have moved onto clocks they control,
and the Linux gate now runs eight workers of 8 programs each (see
[Raising the Linux gate's load](#raising-the-linux-gates-load)).

A mutant's run stops at its first failing test program and ends the others,
so a killed mutant costs no more than that program.

Each test program also has a timeout of its own there. The run that measures
the stage timeouts notes how long each program takes, and each gets 10 times
its longest run, and at least ten seconds. A mutant that makes one program
hang is then killed at that program's timeout. Without it the mutant waited
out its stage's, which is 10 times the run of every program in the stage: 36
seconds for the library tests and 288 for the monitor's integration tests, in
a gate where 15 of 113 mutants hung.

Those timeouts are measured on a quiet machine, and a busy one stretches a
test program's run: at eight workers of 8 programs, a few programs took
more than 10 times their quiet run with nothing wrong with them
([#1568](https://github.com/jackgeek/climon2/issues/1568)). So a program
that outlives its timeout is not yet failed. Its **twin**, the same test
program from the gate's unchanged build, runs then, beside the workers'
other work, so it sees the same load. The program now has 10 times the
twin's run, or its own timeout if that is longer, and fails only if it
outlives that too. Only a program much slower than its unchanged self is
killed, never one the load alone slowed. A mutant that hangs costs more
this way on a busy machine: it is killed at 10 times its twin's run there,
not at 10 times a quiet run. The log says what the twin showed:

```text
`climon2-e2e tests/pair.rs` outlived its 16.8s program timeout, so its unmutated twin ran under the same load: it took 22.7s, which gives it 227.0s
```

If the twin fails, the program has the 20-minute limit of a hung program,
and the twin's output follows that line. A twin runs with a temporary
directory of its own, so it shares no file with the program. A program whose
twin is not built, which only happens in a worker with no warm build, keeps
its timeout as it is.

The load rounds run their suites the same way, with the same program
timeouts and twins from the warm build. A round fails when a suite fails or
when a twin fails, which is an unchanged test failing under load, and it
names the programs it held past their timeouts: load came that close to
killing a mutant.

### A second for a crate's unit tests

A crate's unit tests, run together as one test program, should take no more
than a second on an idle machine. A mutant that makes that program wait (a
test waiting out its give-up limit, say) is killed only at 10 times the
program's run, and a program that takes a second already has the least
timeout, ten seconds. Every second more is ten seconds more for each such
mutant: one 2.4-second unit test cost a gate of 249 mutants about ten
minutes, twice, before anyone saw it.

So while the gate measures its library stage it reports each unit-test
program over the second, with its slowest tests, as a line that starts
`Slow unit tests:`. It is a warning, not a failure. On 2026-12-02 two
programs are over: the relay's (2.4 s, one test) and the monitor's (1.4 s,
its supervisor's shutdown tests, 1.1 s each). Pace a slow unit test by an
event, or move its wait onto a clock the test moves.

## Raising the Linux gate's load

With two workers the Linux gate kept about 6 of the PC's 32 CPUs busy, and
a big gate, such as a bundle of several pull requests, waited on an idle
machine for hours. Its counts were set when many tests waited on real time
and failed under load. Those tests now wait on clocks they control, so on
2026-12-19 the owner decided to raise the gate's load step by step until it
fully uses 16 cores; the Windows VM has the other 16. A test that fails
under the higher load is a finding: it gets its own flaky-test issue and is
fixed, and the load is not lowered for it
([#1563](https://github.com/jackgeek/climon2/issues/1563)).

The first step was measured on the PC on 2026-12-19. Each candidate ran
`cargo xtask mutate` on the same 660 mutants for 30 minutes from the
mutator's start. Each was held to CPUs 0-15 with `taskset`, and ran in a
systemd scope limited to 40 GB, whose control group (cgroup) counts the CPU
time and memory of every process the run started. A bundle gate ran on the
runner throughout, on any CPU, so the busy share of CPUs 0-15 includes some
of its work; the CPUs the candidate itself used come from its control group,
recorded from the fourth run on.

| Workers | Programs each | Mutants run in 30 min | CPUs the gate used | CPUs 0-15 busy | Memory |
| --- | --- | --- | --- | --- | --- |
| 2 | 12 | 66 | not recorded | 6.2 of 16 | 10 GB |
| 4 | 12 | 105 | not recorded | 11.9 of 16 | 15 GB |
| 6 | 8 | 136 | not recorded | 9.5 of 16 | 21 GB |
| 8 | 8 | 156 | 8.9 | 9.3 of 16 | 27 GB |
| 12 | 6 | 159 | 10.1 | 11.0 of 16 | 22 GB, 4.9 GB of it not cache |
| 8 | 12 | 153 | 9.2 | 10.6 of 16 | 25 GB, 6.3 GB of it not cache |

Memory is the control group's peak, which counts the files the workers'
builds wrote that Linux still caches in memory and can drop when it needs
the room. The memory the gate's processes and its test folders in
`/tmp` held never passed 6.3 GB.

Eight workers of 8 programs ran 2.4 times as many mutants as the two of 12.
More workers, or more programs each, ran no more. At the time the mutator
made its workers afresh for each mutated file, so a file with fewer mutants
than workers left the rest idle, and the gate used about 9 of the 16 CPUs.
Since [#1790](https://github.com/jackgeek/climon2/pull/1790) all files share
one set of workers: a worker that finds no more mutants of its file takes the
next file's. The gate's own runs of the suite, such as its
coverage run, went from 8 programs at once to 16.

A **load round** rehearses the workers' load on the unchanged workspace:
`tools/check-mutation-load.py` runs as many suites at once as there are
workers, each under the stage and program timeouts measured unloaded, and
fails if any suite fails. Three rounds at eight workers of 8 programs, on
the same 16 CPUs while the runner's own gate ran, failed 7 of 8 suites in
the first round. Every failure was one of the gate's own timeouts, not a
test's assertion: three test programs that are slow under load outlived
their program timeouts, and a small stage outlived its 3.5 s timeout while
Cargo waited for its package cache lock. The runner's gate has no load
round, so there such a timeout counts a mutant as killed. An earlier run on
an older `main` also failed the daemon's no-progress hook test, which
[#1447](https://github.com/jackgeek/climon2/issues/1447) has since fixed.

[#1568](https://github.com/jackgeek/climon2/issues/1568) made the timeouts
hold at this load. A program past its timeout is held to 10 times its
twin's run (see [Test programs at once](#test-programs-at-once)), and where
the programs have timeouts the stages have none, so Cargo's lock waits no
longer count. In the load rounds that followed, on the same 16 CPUs while
the runner's gate ran, no suite was killed at a timeout. Each round held
about 22 programs past their timeouts, among them the three that had
failed, and several twins themselves took longer than the timeout measured
on a quiet machine: `climon2-e2e tests/pair.rs`, with a 16.8 s timeout, took
22.7 s unchanged. What failed were tests' own assertions under load, each
now an issue of its own:
[#1573](https://github.com/jackgeek/climon2/issues/1573),
[#1574](https://github.com/jackgeek/climon2/issues/1574),
[#1575](https://github.com/jackgeek/climon2/issues/1575),
[#1576](https://github.com/jackgeek/climon2/issues/1576) and
[#1577](https://github.com/jackgeek/climon2/issues/1577). Local gates, such
as `cargo xtask check` on the PC, now have eight workers on Linux too.

The next step should come from the gates' own records. Each Linux gate, and
each Linux slice of the full mutation pass, samples the PC every 30 seconds
while it mutates, with `tools/machine-load.py`, and ends its step with a
line such as:

```text
Machine load: 120 samples over 60 min. Load average 20.1 mean, 59.6 peak. CPUs busy 33% mean (10.6 of 32), 45% peak (14.4). The gate itself used 8.9 CPUs mean, 12.3 peak. Memory in use 30.2 GiB peak of 60.6 GiB.
```

The same line goes to the job's summary. It counts the whole PC, the VM's
work and agents' builds too, except for the CPUs the gate itself used. Those
come from the control group of the runner's service, which holds the gate and
every process it starts. They are the figure to hold against the 16 CPUs the
gate aims for.

### Eight workers or more

Once the workers were shared, more of them could help, so on 2026-12-22 the
counts were compared again. The mutator command of one gate, with 491 mutants,
was run by hand on all 32 CPUs, with 8 programs for each worker and at most
40 GiB of memory. One load round at each count followed.

| Workers | Mutants run | CPUs busy on the PC | Load round |
| --- | --- | --- | --- |
| 8 | 425 in 30 min, then stopped | 20.5 of 32 | 2 of 8 suites failed, each on a test of its own; none reached its time limit |
| 12 | not finished: other work needed the PC | not compared | all 12 suites reached the 1208 s limit |
| 16 | all 491 in 28 min | 23.8 of 32 | not finished, for the same reason |

A gate counts a mutant whose run reaches that limit as killed. At 12 workers
the unchanged code reached it, so a kill there would prove nothing about the
tests. So the gate stays at 8 workers.

At 16 workers, 27 of the 491 mutants were also reported killed with no build
or test noted for them (see [What counts as a kill](#what-counts-as-a-kill)),
so not all of those 28 minutes was spent testing.

### Where a gate's time goes

The gate whose command that was had taken 80 minutes over the same 491
mutants, also with 8 workers
([#1878](https://github.com/jackgeek/climon2/issues/1878)). The mutator prints
its results only when it ends, so the log could not say why. Now each Linux
gate and slice notes every build and test its workers run. Passed or failed,
it ends its step with a summary by `tools/mutation-timings.py`:

- the mutants killed in each 5 minutes;
- how long each worker spent building, testing, copying the gate's build,
  changing files and idle;
- how long workers stood idle once the last mutant was handed out;
- the ten slowest builds and tests.

The noted times are kept with the run, in the artifact
`mutation-timings-linux`, or with a slice's log.

**Copying the build.** Each worker starts from a copy of the gate's own build
in `target/mutation-tests`. A copy leaves out the build's `tmp`, where tests
make their folders ([#1886](https://github.com/jackgeek/climon2/issues/1886)).
When a worker moved to another file, the mutator used to delete the worker's
folder, that copy included, and the worker copied the build again. In four
gates of 2026-12-22 and 23 with 8 workers, deleting and copying took 20%, 21%,
24% and 45% of the workers' time, while under 1% was idle.

So a worker now keeps its build when it changes files
([#1571](https://github.com/jackgeek/climon2/issues/1571)). Each mutant's run
ends by moving the build out of the worker's folder, and the next run moves it
back. If the next mutant is of another file, the worker first compares its
build with the gate's, and replaces every file whose size, permissions or time
of last change differs. The next file's mutants are therefore built from the
same files as with a new copy, and most of the build is not copied again. A
worker whose last run the mutator killed still copies the whole build. The
summary counts the two kinds of copy apart.

**Why that gate was slow.** The gate keeps `target` from one run to the next,
and nothing removed old builds from it. The first gate with this summary, on
2026-12-22, found 126 GiB in `target/mutation-tests`, where a fresh build has
5. Each worker's copy took 92 seconds. The run by hand had a fresh build, and
its copies with their clean-up took about 2 seconds. It made about 211 for 491
mutants. At 92 seconds each, that adds 40 minutes for each of 8 workers to the
35 the run needed: 75 of the 80 minutes. So the size of the build accounts for
the gap.

### The builds a gate keeps

Before a gate builds anything, it removes each build it keeps that has passed
a limit of about twice a fresh one (`xtask/src/kept_builds.rs`), and then
builds it afresh:

| Folder in `target` | What it holds | Limit |
| --- | --- | --- |
| `mutation-tests` | The build the workers copy | 10 GiB |
| `coverage-build` | The build for the coverage run | 60 GiB on Linux, 30 GiB elsewhere |
| `quality-run` | `cargo xtask` itself | 5 GiB |
| `mutation-kept/<worker>/t` | Each Windows worker's own build | 5 GiB each |

It also removes the `tmp` folder that tests left in each of them, and
`mutation-load`, which only a killed load measurement leaves behind. The log
has a line for each:

```text
Kept builds: removed target/mutation-tests: it held more than 10.0 GiB, so this gate builds it afresh.
Kept builds: kept target/coverage-build: 27.6 GiB, at most 60.0 GiB.
```

On the PC, building `mutation-tests` from nothing took 51 seconds, and
`coverage-build` 75 seconds. A limit was chosen over a fresh build every time
because most gates are small and gain nothing from one. Removing only what the
last build did not use would save less than that minute, now and then, and
would depend on how Cargo lays out its folders.

A build that can't be removed stays whole, and the log warns of it. On Windows
that is always so for `quality-run`, because the gate runs from it: once the
log says it is over its limit, delete it by hand while no gate runs.

### What counts as a kill

The mutator counts a mutant as killed whenever its test command fails, even if
no test ran. In the run by hand at 16 workers, 27 of the 491 mutants were
reported killed that way. The likely cause was the copy of the build: tests
running in the gate's own build make and remove folders in its `tmp`, and `cp`
fails when a file vanishes while it copies.

So on every platform the gate now asks for proof of each kill. Each mutant's
run writes a file in `target/mutation-record` that says how it ended, and
`cargo xtask` compares those files with the mutator's results. A kill needs a
build or test of that mutant that failed, tests stopped for their
[memory](#memory), or a test still running at the mutator's time limit. If anything else ended a run, such as a failed copy, the
gate fails and gives the reason:

```text
1 mutation runs failed outside a build or test of the mutant, so the mutator's results are no proof and are left out:
  crates/climon2-relay/src/wire.rs:43: subprocess.CalledProcessError: Command '['cp', ...]' returned non-zero exit status 1.
12 later mutants were not run
```

The mutants after the first such failure are not run. The mutator's results
are not shown, and its saved ones are deleted, so no later run reuses them.

## The Mac's test threads

The Mac's gate runs its tests 4 at a time as well
([#425](https://github.com/jackgeek/climon2/issues/425)). Before that it ran
16 at a time on the laptop's 8 cores, and the same 8 MiB flood missed its
15 s deadline in 4 of 5 gates, at 15.3 to 16.4 s. Alone, the flood takes
about 3 s, or 4 s in the gate's coverage build. It slows as other work takes the CPU, and under load the laptop
throttles itself to 58% of its speed. With 16 other busy processes running,
the flood took 11.3 and 11.8 s with 16 test threads, and 8.5 and 8.7 s with
4, while the whole suite took 13% longer. Which other work slowed the
failing gates is not known, and no gate has yet shown that the cap is
enough. The flood test has had no deadline since
[#1216](https://github.com/jackgeek/climon2/issues/1216), so a slow gate can no
longer fail it that way.
