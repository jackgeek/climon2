# Windows quality and CI qualification

This document says how Windows code is checked: which CI jobs run, how
Windows-only source meets the same quality thresholds as the rest of climon2,
and what a release needs from Windows before it is published. It is for
contributors. The Test job (see [Pull request jobs](#pull-request-jobs)), its
change trigger and the source check are built
([#313](https://github.com/jackgeek/climon2/issues/313)), and so is the
Quality job with everything [the native-only gate on Windows](#the-native-only-gate-on-windows)
needs ([#314](https://github.com/jackgeek/climon2/issues/314)), and the
harness's Windows host, whose own tests the Test job runs
([#320](https://github.com/jackgeek/climon2/issues/320)), and the Dist job
([#319](https://github.com/jackgeek/climon2/issues/319)), and the Archive job
([#329](https://github.com/jackgeek/climon2/issues/329)), which so far tests
the installer and the download script on the zip. The Test job runs the
tests that build on Windows, the Windows forms of the session suites among
them ([#328](https://github.com/jackgeek/climon2/issues/328)). It
runs on `main`, tags and releases, and a pull request runs the Smoke,
Platform and Scenarios jobs instead ([#1663](https://github.com/jackgeek/climon2/issues/1663)). The Quality job runs the Platform job's
packages, listed as `PLATFORM_SUITE` in `xtask/src/quality.rs`. The
session suites in `climon2-e2e` and the monitor acceptance matrix's own
suites do not build there yet, and the Archive job
runs no end-to-end suite yet. What a [release](#release) needs from Windows is
built ([#330](https://github.com/jackgeek/climon2/issues/330)), and so is
measuring PERF-01 on Windows ([#388](https://github.com/jackgeek/climon2/issues/388)). Not built: the Authenticode test and the memory summary under
[Facts only CI can show](#facts-only-ci-can-show). It was agreed in
[Define Windows quality and CI qualification](https://github.com/jackgeek/climon2/issues/214)
and is the specification the Windows port implements.

[Windows host and shell qualification](qualification.md) says which
scenarios run and what the manual checklist contains. This document says where
they run and how their results are stored.

## Terms

The [glossary](../../../GLOSSARY.md) defines the words used here. The ones that
matter most:

- **Shared source** is compiled on every platform. **Windows-only source** is
  compiled only on Windows.
- A **platform file** is a source file compiled for one operating system, or
  for Linux and macOS. Its name says which by a suffix, so a **Windows platform
  file** is a `.windows.rs` file
  ([Platform files](../architecture/platform-files.md)). The launcher and the
  installer keep their own layout, so their files for one system carry no
  suffix and are listed in `xtask/src/native-sources.txt`. This document
  counts their three Windows files as Windows platform files too:
  `crates/climon2-launcher/src/handoff/windows.rs`, the launcher's hand-off,
  and `crates/climon2-install/src/windows.rs` and
  `crates/climon2-install/src/user_path/windows.rs`, the installer and its
  user PATH edit ([#329](https://github.com/jackgeek/climon2/issues/329)).
- **CRAP** is a score combining a function's complexity with how little of it
  tests cover; climon2 requires 5 or less. **Mutation testing** changes the
  code in small ways (each change is a **mutant**) and reruns the tests: a
  mutant the tests catch is **killed**, one they miss is a **survivor**.
  climon2 requires zero survivors.
- The **native-only gate** is `cargo xtask mutate --native-only`: CRAP and
  mutation over the platform files of the machine it runs on.
- A [release gate](../../../GLOSSARY.md) is a check that must pass before a version
  is released. [Release qualification](../../../GLOSSARY.md) is the release gate
  that runs every scenario on the exact archives about to be published and
  stores an [evidence record](../../../GLOSSARY.md) for each. A
  [disposition](../../../GLOSSARY.md) is the owner's recorded decision to accept a
  case that did not pass.
- A **release candidate** is a tag ending `-rc.N`, published as a prerelease.

## Where Windows runs

CI is the only environment that qualifies Windows. The owner's Windows 11
virtual machine is used for the manual checklist, for measuring facts, and for
development sessions on tickets about Windows run-time behaviour. It never
qualifies a change: the pull request's Windows CI run is the proof, and no
pull request check depends on the virtual machine.

All Windows jobs run on the GitHub runner `windows-2025`, named exactly, not
`windows-latest`. Its image changes weekly and cannot be pinned, so every
Windows evidence record carries the runner image version and the Windows build
number.

## Pull request jobs

Windows has four kinds of job, as macOS has
([#1612](https://github.com/jackgeek/climon2/issues/1612),
[#1663](https://github.com/jackgeek/climon2/issues/1663)), and two jobs for
the web monitor's page. Dist, Smoke and the page jobs always run;
two run only when the change affects Windows (see
[When a change affects Windows](#when-a-change-affects-windows)). The full
tests, in the Test and Test hooks jobs, run on `main`, and on a pull request that
changes a **Windows-only test file**: a test file no other system compiles, such
as `exec_windows.rs`:

| Job | When | What it does |
| --- | --- | --- |
| Dist | Always | Builds the release zip with `cargo xtask dist`, after testing that command's own checks and `cargo xtask install`; also the mutation runner's Windows tests, `xtask/tests/mutation_runner_windows.rs` ([#2043](https://github.com/jackgeek/climon2/issues/2043)). Then builds the [web monitor's page](#the-web-monitors-page) |
| Smoke | Always | The smoke test, `smoke_windows.rs`, against that exact zip |
| Page equality, on Ubuntu | Always | Compares the page that Dist built with one built on Linux |
| Windows page | Always | The page tests that run on Windows, in Chromium, against that exact zip |
| Platform | When affected | The whole `climon2-platform` package, the launcher's and the installer's tests, and clippy over those three packages |
| Scenarios | When affected | The platform scenarios, `scenarios_windows.rs` and `scenarios_windows_relays.rs`, against that exact zip |
| Archive | When affected and packaging changed | The installer's archive tests and an `install.ps1` smoke test on that exact zip, under Windows PowerShell 5.1 and PowerShell 7 |
| Quality | When affected | The native-only gate over Windows platform files; during development, only when its own switch is on (see [The Quality job during development](#the-quality-job-during-development)) |
| Test | `main`, tags and releases; a changed Windows-only test file | The full Windows tests: every workspace test that builds on Windows, the CLI's Windows suites and the harness's host-model scenarios among them, the smoke test against the zip ([#321](https://github.com/jackgeek/climon2/issues/321)) |
| Test hooks | `main`, tags and releases; a changed Windows-only test file | The CLI's Windows suites that check more in a test build than against the zip, run against a test build's programs ([#1827](https://github.com/jackgeek/climon2/issues/1827)) |

The Test job runs the CLI's Windows suites against the release zip, whose
programs have no **test hooks**: code, compiled only into test builds, that a
test steers the program with. The main one is the **hook clock**, a clock the
test moves by hand. A suite that checks a time limit exactly on a hook clock
can show against the zip only that the effect comes. So the Test hooks job runs
those suites again on programs built with their hooks, with
`CLIMON2_E2E_ARCHIVE` (the variable that names a zip to test) unset. It needs no
zip, so it runs beside the Test and Dist jobs
([#1827](https://github.com/jackgeek/climon2/issues/1827)). The job lists its
suites in `check.yml`, and `xtask/tests/workflows/windows.rs` fails when a suite
that asks whether it runs against a zip is missing from that list.

A pull request that changes a Windows-only test file runs the Test and Test
hooks jobs, unless Platform, Smoke or Scenarios already runs that file, and has
Platform and Scenarios beside them
([#2009](https://github.com/jackgeek/climon2/issues/2009);
[Quality runners](../quality-runners.md#one-systems-test-files) says how such a
file is recognised). For any other pull request, a test that runs only in the
Test or Test hooks job is not run on Windows. A push to `main` runs it within the hour, so a difference that
shows only on Windows is caught there; a failure on `main` gets its own ticket,
ahead of other work (owner decision on
[#1663](https://github.com/jackgeek/climon2/issues/1663), 2026-12-21). The
neutral job no longer has a Windows leg: the Test job runs `climon2-core`'s
tests on Windows.

Archive, and the Linux and macOS archive jobs beside it, run only when a
change touches packaging: anything
that builds, lays out, checks, installs or tests a release archive, such as the install scripts, the installer, the
launcher, the dist code, the end-to-end tests and `Cargo.lock`, whose
dependencies are built into the shipped programs. A tag and a release always
run them ([#1794](https://github.com/jackgeek/climon2/issues/1794)).
`tools/archive_scope.py` lists the packaging paths, and the checks' Archive
scope job asks it. When the job finds no packaging change, it says so in its
log and the archive jobs are skipped. With no earlier commit to compare
against, they run.

A pull request into a feature branch, `feature/*`, runs Platform and
Scenarios (with Dist, Smoke and the page jobs) only when its
change affects Windows, and no Windows job otherwise. One from a branch
`web-monitor/win-*` runs every Windows job but Quality, whatever it changes. Quality never runs on
such a pull request (see
[Quality runners](../quality-runners.md#feature-branches)).

### The web monitor's page

The [web monitor](../../../GLOSSARY.md#web-monitor) serves a page to browsers.
Its [page tests](../development.md#page-tests) run in full on Linux only. Two
jobs carry their result to Windows
([#1432](https://github.com/jackgeek/climon2/issues/1432)):

- **Page equality.** The Dist job builds the page on Windows with the Bun
  release that `pins/bun.txt` pins for Windows, by
  `cargo xtask page-build <folder>`. This job builds the page on
  Linux and fails unless both are the same files, byte for byte. It names each
  file that differs. So what the page tests prove on Linux holds for the page
  built on Windows.
- **Windows page.** `cargo xtask page-smoke --archive <zip>` installs the zip
  and runs the [Windows set](../behaviour/web-monitor/acceptance.md#windows)
  against it, in Chromium: the page tests of `crates/climon2-e2e/browser/tests`
  that have `@windows` in their title
  ([#1441](https://github.com/jackgeek/climon2/issues/1441)). Node, Playwright and Chromium are pinned by hash in
  `pins/page-tests.txt`, at the versions Linux has.

The Windows set are the same tests as on Linux, with the same harness. What
differs is in `machine.ts`, beside the harness:

- The zip's programs have no test hooks. The test moves the page's clock alone,
  and the web monitor's is the machine's. So a test that waits for the web
  monitor's time to pass cannot be in the set.
- `c2 web pair` runs in the pinned ConPTY, by the same test tool as on Linux.
- No shell of Windows reads and writes a terminal's bytes. A session runs the
  test tool `climon2-page-session`, which takes the same orders as the bash
  program of the other systems. A test that gives that program shell commands
  (`Program.runs`) cannot be in the set.
- The hosted runner's job lets no process leave it, and a session's daemon must.
  So `climon2-page-session` starts each session outside that job, as the
  Rust tests do.

What `c2 web` does with no browser is tested in the Test job, against the same
zip, by these files of `crates/climon2-e2e/tests`:

- `web.rs`, `web_requests.rs` and `web_page.rs`: what it serves. They run on
  macOS and Linux too.
- `web_windows.rs`: what is promised on Windows alone.
- `web_signin.rs`, `web_pairing.rs`, `web_pair_from_view.rs`,
  `web_pairing_code.rs`, `web_passkey_pairing.rs`, `web_passkeys.rs`,
  `web_status.rs`, `web_pair_address.rs`, `web_list.rs`, `web_revoke.rs` and
  `web_revoke_all.rs`: pairing, signing in and the commands of `c2 web`
  ([#1435](https://github.com/jackgeek/climon2/issues/1435)). They run on
  macOS and Linux too.
- `web_views.rs`, `web_show.rs`, `web_slow.rs`, `web_share.rs`,
  `web_grace.rs`, `web_behind.rs`, `web_history.rs`, `web_delete.rs`,
  `web_stop.rs` and `web_resume.rs`: real sessions that web views show, drive
  and share ([#1436](https://github.com/jackgeek/climon2/issues/1436)). They
  run on macOS and Linux too. The sessions there run a few lines of bash. Here
  they run the test program once more, as a full-screen program that writes
  the same bytes (`tests/windows/programs.rs`).
- `web_addresses.rs`, `web_start.rs` and `web_close_codes.rs`: public
  addresses, what `c2 web` says of them, its flags, and how a web view is
  closed ([#1437](https://github.com/jackgeek/climon2/issues/1437)). They run
  on macOS and Linux too.

- The rest ([#1440](https://github.com/jackgeek/climon2/issues/1440)): what a
  web view shows and sends, its clipboard, toasts, annotations and links, and
  the web monitor's limits, records, visitors, settings and preferences. They
  run on macOS and Linux too, all but `web_owner_only.rs`, which is about file
  modes. The Windows forms of its scenarios are in `web_windows.rs` and
  `web_windows_notifications.rs`.

Which file shows which scenario is listed in the
[acceptance documents](../behaviour/web-monitor/acceptance.md#windows). A test
fails when a scenario has no place in that list, or when this job does not run
what it lists.

Some scenarios of the last four groups move a clock, have a `c2` state another
version, or need a transport that reports an address. The zip's programs have
no test hooks, so these scenarios pass there without running, and the job runs
their files a second time on a test build. A file with no other scenario runs
there alone. `web_records.rs` runs there with the machine in a time zone ahead
of UTC, because the terminal and the log tell local time.

Notifications are tested in the same job on a test build alone, because the
zip's programs send to real push services only and no test contacts one
([#1439](https://github.com/jackgeek/climon2/issues/1439)):
`web_notifications.rs`, `web_sending.rs`, `web_looking.rs` and
`web_following.rs`, which run on macOS and Linux too, and
`web_windows_notifications.rs`, for Windows alone. The package's tests of
anything but the web monitor do not build on Windows.

### The web monitor's Windows platform files

The web monitor's own package, `climon2-web`, holds no Windows-only code. What
Windows does otherwise is in the
[Windows platform files](#terms) of `climon2-platform`, which the
[native-only gate](#the-native-only-gate-on-windows) judges by that package's
own tests. A file's name is all that registers it: none of these is in
`xtask/src/native-sources.txt`. The files of each part of `climon2-platform`
that `climon2-web` names in its code:

| File | What the web monitor has from it |
| --- | --- |
| `connection.windows.rs` | Whether anybody listens at the command socket, and sends to it |
| `descriptor_limit.windows.rs` | Nothing to raise: Windows has no soft limit on open handles |
| `handover.windows.rs` | The upgrade restart: starting the new version and waiting for it |
| `handover.handles.windows.rs` | The listeners and the home's lock, taken from the old web monitor |
| `home.windows.rs` | Where the climon2 home is |
| `home_lock.windows.rs` | One web monitor for each climon2 home, and the locks of its files |
| `key_storage.windows.rs` | Private files read and replaced whole: paired browsers, passkeys, subscriptions and the notification key |
| `logging.windows.rs` | Its log file |
| `loopback.windows.rs` | The exclusive listeners on `127.0.0.1` and `::1` |
| `memo.windows.rs` | What it remembers of control, kept over an upgrade restart |
| `patience.windows.rs` | The wait of up to a second for a file that another program holds open |
| `peer.windows.rs` | Connections to the command socket, whose user Windows does not report |
| `presentation.windows.rs` | Local time in the terminal and the log |
| `private.windows.rs` | The private descriptor of its files and folders, and its check before a use |
| `process.windows.rs` | A process told by its ID and creation time, stopping one, and ending itself with a full status |
| `runtime.windows.rs` | The runtime directory and the command socket in it |
| `terminal.windows.rs` | Its console: the events that stop it, and what it prints |
| `terminal.bridge.windows.rs` | The console of `c2 web pair`'s dialog |
| `terminal.line.windows.rs` | The question of `c2 web pair` that takes a line |
| `terminal.prompt.windows.rs` | Nothing of its own: the question before a nested session, in the same part |
| `waiting.windows.rs` | One wait for sockets or for events |
| `lib.giving.windows.rs` | What the hand-over and the memo share: handles that one process takes from another |

`cargo test -p xtask qualify` fails when `climon2-web` uses a part of
`climon2-platform` whose Windows files are not all listed here, or when a
listed file is gone. The monitor library beneath the web monitor uses more of
that package, as it does for the terminal monitor.

### When a change affects Windows

A change affects Windows when it changes any of:

- a Windows platform file;
- anything else in `crates/climon2-platform/`, or a workspace package it
  depends on;
- the launcher or the installer;
- the Windows smoke test, platform scenarios or their support code: those
  three test files and the CLI's `tests/support/`, the Windows host in
  `climon2-test-term`, and the link peers whose stand-in hub monitor the
  scenarios pair with;
- the build and gate machinery: `.github/`, `tools/`, `xtask/`, `pins/`,
  `Cargo.lock`, `rust-toolchain.toml`, `install.sh` and `install.ps1`.

With no base to compare against, every change affects Windows.
`tools/affected.py` holds this rule, and the same rule for macOS. The
repository variable `CLIMON2_WINDOWS_TESTS`, which once switched the Windows
tests off, is retired.

### The Quality job during development

The Quality job is off for pull requests and pushes to `main`. It was turned
off while Windows support was built. A run takes 25 to 50 minutes, and each round
of fixes waited for one. The gate runs on the Windows development VM instead
(see [Running the gate locally](#running-the-gate-locally)), and each pull
request that changes a Windows platform file reports its result. This was
the owner's decision on 2026-11-22.

A second repository variable, `CLIMON2_WINDOWS_QUALITY`, turns the job back
on when it is `on`. It stays off: the owner's Windows machine runs the same
gate as a self-hosted runner on every push, and that is the check for each
change (owner decision on
[#330](https://github.com/jackgeek/climon2/issues/330); see
[Quality runners](../quality-runners.md)). Release qualification and tags run
the job on `windows-2025` whatever the variable says.

### Running the gate locally

The VM needs Python 3.11 or later and
[cargo-llvm-cov](https://github.com/taiki-e/cargo-llvm-cov); `setup-quality`
installs the pinned tools and builds `cargo-llvm-cov` when it is missing. From
the worktree of the branch, in Git Bash:

```sh
export CLIMON2_QUALITY_PYTHON="$LOCALAPPDATA/Programs/Python/Python313/python.exe"
export CLIMON2_MUTATION_BASE=origin/main
export CLIMON2_NATIVE_MUTATION_WORKERS=2
cargo xtask setup-quality
cargo xtask mutate --native-only
```

- `CLIMON2_MUTATION_BASE` makes the gate mutate the functions changed since
  `main` in the Windows platform files, as the job does on a pull request.
- `CLIMON2_NATIVE_MUTATION_WORKERS` caps the workers. Without it the gate uses
  one per CPU, up to 16. The gate's job uses 8, which left 18 GB of the VM's
  30 GB free. Use 2 when another build or gate is running.
- The gate runs the sentinel and the coverage probe first, as on CI. It fails
  if any function in a changed file scores over 5 or any mutant survives.

The cross-account test is skipped, saying why, unless
`CLIMON2_SECOND_ACCOUNT` and `CLIMON2_SECOND_ACCOUNT_PASSWORD` name a second,
non-administrator account. The Platform job runs it on every pull request
whose change affects Windows.

The VM runs with UAC off, so the gate runs with a full administrator token,
as the runner does.

### Running the CLI's Windows tests locally

The CLI's Windows tests start the monitor and the relay that Cargo last built
into `target/debug`. Its loss tests (`loss_windows.rs`) need those two
programs built with their test hooks, which this command does:

```sh
cargo test --locked -p climon2-monitor-tui -p climon2-relay --no-run
```

A plain `cargo build -p climon2-monitor-tui` or `cargo build -p climon2-relay`
replaces them with programs that have no hooks. The loss tests then fail,
with a message that says so and names the command above. Run that command
again before the tests:

```sh
cargo test --locked -p climon2-cli --test loss_windows
```

[Monitor link scenarios](qualification.md#monitor-link-scenarios) says what
these tests cover.

## Source ownership

Windows-only code lives only in Windows platform files.
The `platform_files` workspace test, which runs on Linux as part of the
[ticket gate](../../../GLOSSARY.md), fails on a platform condition anywhere
else, because such code would be compiled only on Windows and mutated nowhere.
[Platform files](../architecture/platform-files.md) says where the code goes.

| Source | Tests must pass on | CRAP and mutation run on |
| --- | --- | --- |
| Shared | Linux, macOS, Windows | the Linux development host |
| Windows platform files | Windows | Windows CI, by the native-only gate |
| The harness's Windows host (`climon2-test-term`) | Windows | nowhere: it is test code, as on every platform |

A test of shared source that fails only on Windows blocks the pull request.
Ownership of that source does not move.

## The native-only gate on Windows

The gate needs three changes before its result means anything on Windows.
The gate covers and judges with what the Platform job
runs: the installer's, the launcher's and the `climon2-platform` package's
tests, each run on its own
([#1613](https://github.com/jackgeek/climon2/issues/1613),
[#1663](https://github.com/jackgeek/climon2/issues/1663)). The list is
`PLATFORM_SUITE` in `xtask/src/quality.rs`. A mutant of a `.windows.rs` file
runs the platform package's tests alone; a mutant of a listed launcher or
installer file runs its own package's tests and then the smoke test, after
test builds of the programs the smoke test lays out. The gate on Windows is
the native-only gate only: `cargo xtask mutate` without `--native-only`
refuses to run there.

**The mutator.** The upstream mutator has two faults on Windows: it runs its
test command through `cmd.exe`, where the Python path variable is not
expanded, and it crashes on the first timeout. Building
[#314](https://github.com/jackgeek/climon2/issues/314) found two more. It
cannot delete a mutant's working copy once the build inside it passes
Windows's 260-character path limit. And it writes each mutant in text mode,
which turns the CRLF line endings of a Windows checkout into CR CR LF, so
every Rust mutant fails to build and counts as killed; the sentinel below
caught this on the first CI run. All four are fixed in the mutator itself,
on the owner's fork [jackgeek/mutator](https://github.com/jackgeek/mutator)
(branch `windows-runner`), pinned by revision and to be offered upstream.
xtask also passes the test command with the Python path already expanded, on
every platform, so no shell expands a variable.

**The sentinel.** If every mutant failed to start, each would be scored as
killed and the gate would pass having tested nothing. So the Windows gate
first plants two mutants in a fixture, the same check `cargo xtask
mutation-probe` runs: one the tests must kill and one that must survive. The
gate fails unless both come out exactly so.

**Coverage.** `coverage.rs` gains a Windows arm that passes
`-runtime-counter-relocation`. The gate starts with a probe showing that a
process ended by `TerminateProcess` keeps its coverage counters, and fails if
it does not; the daemon is often ended that way in tests.

**Uncovered mutants.** A mutant of a `.windows.rs` file on a line the
gate's coverage run shows no test reaching fails the gate, as a survivor does
([#1613](https://github.com/jackgeek/climon2/issues/1613)). In the launcher's
and the installer's listed files such a mutant is skipped. On Windows the
coverage run is the `PLATFORM_SUITE` runs. `cargo xtask
uncovered-platform-mutants` prints the mutants that the `climon2-platform`
package's tests alone leave uncovered.

**Timeouts.** On Windows a mutant's tests are the runs its file chooses, or
the `PLATFORM_SUITE` runs, in order. Before any mutant runs, the mutator runs them once on the unchanged
source with nothing else running; that run is timed, and
each mutant's whole run then has 10 times that. A mutant that outlives it
counts as killed. When each run ends, whether it passed, failed or timed out,
`tools/test-mutation.py` ends every process the tests started, so a test that
starts a `climon2-daemon` and hangs leaves nothing on the machine. It finds
those processes in the process list: by parent, checked against creation
times because Windows reuses the ID of a process that has exited, and by an
executable in the worker's build folder or in the private temporary folder
(`TMP` and `TEMP`) it gives the tests. The second finds a daemon whose parent
has exited. The Quality job on the owner's VM fails after 120 minutes; its
longest passing run took 68
([#401](https://github.com/jackgeek/climon2/issues/401); see
[Quality runners](../quality-runners.md)).

**Runtime folders.** Tests that start sessions set `LOCALAPPDATA` to a folder
of their own in `%LOCALAPPDATA%\c2t`, not in the private temporary folder,
which is too long for a 107-byte socket path. The folder may be at most 51
bytes, and `\c2t\` and its six-character name add 11, so `%LOCALAPPDATA%`
may be at most 40. Where it is longer, set `CLIMON2_TEST_SHORT_ROOT` to a
folder of at most 40 bytes; the tests then use the `c2t` folder in it. Each
test folder holds a `.lock` file open while its test runs. Each new folder
first removes, from `c2t` only, test folders over an hour old whose lock no
one holds, which a killed run left behind. Other files and folders there are
never removed ([#422](https://github.com/jackgeek/climon2/issues/422)). A
folder's `.lock` is removed last, and kept, or made again, while anything in
the folder cannot be removed, such as a log a leftover process still has open,
so a later run tries again. `c2t` is checked before it is made and before
each sweep, and a `c2t` that is a symbolic link or junction stops the tests
with an error naming it. A test folder in it that is one is skipped, checked
before its lock is opened and before it is emptied
([#434](https://github.com/jackgeek/climon2/issues/434)). These checks are made
by name, so another user who can write in the same folder could swap `c2t` for
a junction between a check and its use. `CLIMON2_TEST_SHORT_ROOT` must
therefore name a folder only you can write to.

**Cost.** When no Windows platform file changed, the gate exits before doing
any mutation work. A release mutates every Windows platform file. That run
is measured in the first implementation slice against a budget of 90 minutes;
over budget, the files are split across parallel jobs. Its first measurement,
on [#343](https://github.com/jackgeek/climon2/pull/343) with one
Windows file and no mutation sites in it, took 8.5 minutes on `windows-2025`
(11 minutes for the whole job). Every run of the Quality job writes its time
to the job summary, and a release run compares it with the budget there.

## Facts only CI can show

These decisions in [ADR 0003](../../adr/0003-platform-and-shell-seams.md) rest on
Windows behaviour. Each is an ordinary test in the Test job:

- the error codes for connecting to a missing socket path and a stale one, and
  for deleting a socket whose listener is alive;
- the runtime directory's access control denying a second, non-administrator
  account, which the job creates; the same account is also denied opening a
  session log, a metadata file and the `logs` folder;
- the Authenticode signatures of the bundled `conpty.dll` and
  `OpenConsole.exe`, which no test checks yet;
- binding the runtime directory on the runner's real `%LOCALAPPDATA%` volume.

[#316](https://github.com/jackgeek/climon2/issues/316) built the first,
second and fourth as tests in `climon2-platform`, listed in its README. On a
Windows 11 VM a missing socket path and a stale socket both refuse with
`WSAECONNREFUSED`, a missing runtime directory fails with `WSAENETDOWN`, and a
live socket file can be deleted. Both Windows jobs create the second account,
a local member of Users with a random password, and name it to the tests in
`CLIMON2_SECOND_ACCOUNT` and `CLIMON2_SECOND_ACCOUNT_PASSWORD`. The test that
uses it is skipped, saying why, where the account is missing, and fails on CI.

The memory used by the daemon and console host, under the inbox and the
bundled ConPTY, is to be written to the job summary on each run, with no
threshold. No job writes it yet.

vim and Microsoft Edit are fetched from their upstream release URLs,
verified against the SHA-256s in `pins/vim.txt` and `pins/edit.txt` and cached
by the zip's hash, in `target/apps` where the Test job's cache keeps them
([#328](https://github.com/jackgeek/climon2/issues/328)). A failed download
or a mismatch fails the job. No mirror is kept.

## Release

`windows-x86_64` is the fourth release qualification platform
([#330](https://github.com/jackgeek/climon2/issues/330)). A release needs all
of these from Windows:

1. Test, Test hooks, Archive, Smoke, Platform, Scenarios, Page equality and
   Windows page pass. The Release workflow calls the checks for its tag, which
   always run every Windows job: a tag and a release are no pull request, so
   Windows runs in full.
2. The native-only gate passes over every Windows platform file, after the
   sentinel and coverage probes: Release calls the checks with `mutate_all`,
   which runs the Quality job's `cargo xtask mutate --native-only
   --mutate-all` on `windows-2025` whatever `CLIMON2_WINDOWS_QUALITY` says.
   The owner's own machines ([Quality runners](../quality-runners.md)) do
   not take part.
3. Every automated scenario case has passed or has a disposition.
4. Every manual checklist case has passed or has a disposition. This applies
   to final tags only.

### Evidence records

The Release workflow's `qualify-windows` job runs `cargo xtask qualify run
--platform windows-x86_64` on the exact zip on `windows-2025`. It records the
existing acceptance matrix on Windows as it does elsewhere, from two runs: the
Windows suite the Quality job tests, on hook-enabled debug builds, and the
CLI's tests and the installer's archive tests against the zip. It also reads
the scenario tables in [Windows host and shell qualification](qualification.md),
which apply to Windows alone:

| IDs | Scenarios | Layer |
| --- | --- | --- |
| `WIN-01` to `WIN-14` | The Windows-only scenario groups | Contract |
| `WINM-01` to `WINM-22` | The manual checklist items | Host manual |

The [web monitor's scenarios](qualification.md#web-monitor-scenarios) have no
evidence records yet, but for the checklist items `WINM-21` and `WINM-22`. The
Test, Page equality and Windows page jobs show them, and a release needs those
jobs.

`WIN-01` to `WIN-14` take their results from the tests that
`crates/climon2-cli/README.md` names for them. Every Windows record also
carries the runner image version (`runner_image`, such as `win25 20251110.1`)
and the Windows build (`windows_build`, from `ver`) in its `environment`. The
verdict blocks a Windows record that lacks either.

A manual checklist case passes when `qualification/manual.json` holds a passed
record for each host its row names: Windows Terminal and VS Code, or VS Code
alone for `WINM-12`. A failed or limited record is a failed case, and a
missing one a not-run case; either needs a disposition. This is stricter than
the existing Host manual check, `FOC-02`, where a host that fails is recorded
as a limitation. A checklist record names the candidate it was run on, by its
version and its zip's SHA-256, and only records of the latest candidate count:

```json
{
  "scenario": "WINM-02", "layer": "Host manual", "os": "windows",
  "host": "Windows Terminal", "gesture": "c2 exec pwsh, a command, detach, c2 list, attach",
  "observed": "the screen was restored", "result": "passed",
  "recorded": "owner, 2026-11-24",
  "candidate": "0.2.0-rc.1", "sha256": "<the zip's SHA-256 from the release's SHA256SUMS>"
}
```

### Manual checklist timing

The checklist needs the candidate installed with `install.ps1`, so it can only
run once a release candidate is published:

1. A release candidate tag publishes its prerelease. Its manual checklist
   cases are recorded as not run and do not block it: the verdict, given the
   tag, gives each one the release rule's disposition, which stays visible in
   the records.
2. The owner runs the checklist on that candidate and commits records naming
   its version and the SHA-256 of its Windows zip.
3. The final tag publishes only if those records name the latest release
   candidate, and the final tag's source differs from that candidate's only in
   the version stamp and the files under `qualification/`. The Release
   workflow's `candidate` job runs `cargo xtask qualify candidate`, which finds
   the published `-rc.N` of the tag's version with the greatest `N` and
   compares every changed file after replacing the candidate's version with
   the final one. It fails when there is no candidate or anything else
   changed, and nothing is published. Otherwise it passes the candidate's
   version and zip SHA-256 to the Windows qualification job.

A release publishes every platform or none. Publishing needs the checks, the
candidate job and the verdict to pass, and uploads the Windows zip and its
stamped `install.ps1` beside the Unix archives, with one `SHA256SUMS` over all
of them and a build-provenance attestation for each file.
