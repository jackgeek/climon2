# Development and releases

How to build, test, check and release climon2.

Two diagrams show how the code fits together:

- [Executables and dynamic libraries](architecture/runtime-artifacts.md)
  shows the programs that run, the client library, the test tools, and how the
  monitor loads client libraries.
- The [workspace crate diagram](architecture/crate-relationships.md)
  shows which climon2 crates use which, including test tools.

Code that calls one operating system goes in a platform file, as
[Platform files](architecture/platform-files.md) describes. The workspace test
`cargo test -p xtask --test platform_files`, part of every workspace test run,
fails on platform code anywhere else and names where it should go.

```sh
cargo test --workspace --locked
cargo xtask setup-quality
cargo xtask check
cargo xtask check --print-mutation-plan
cargo xtask check --full
cargo xtask check --full --mutate-all
cargo xtask dist
cargo xtask install
cargo xtask install --dir "$HOME/tools/climon2"
```

`cargo xtask` on its own lists every command with its flags and a one-line
summary. `cargo xtask help <command>` explains one command in full, such as
`cargo xtask help check`.

## What you need

- The pinned Rust toolchain, a C compiler and clang.
- ShellCheck, Python 3.11 or newer, GNU bash 5.x, vim and less.

Interactive tests use `CLIMON2_TEST_BASH` if set. Otherwise they look for
Homebrew bash on macOS, or `/bin/bash` and `/usr/bin/bash` on Linux. macOS
`/bin/bash` 3.2 is not used for these tests. If bash 5 is missing, CI fails;
locally the tests are skipped and the skip is reported. On Arch Linux, use
`CLIMON2_TEST_BASH=/usr/bin/bash`. `install.sh` still works with macOS
`/bin/bash` 3.2.

On macOS, Apple Silicon or Intel, add both Rust targets before you run
workspace tests, `dist` or `install`:
`rustup target add aarch64-apple-darwin x86_64-apple-darwin`.

## What CI runs

On Linux, CI runs the full runtime tests, real-terminal tests and tests of the
packaged build.

On macOS arm64 (`macos-15`) and on Windows (`windows-2025`), a pull request
runs only what tests that system's own code:

| Job | What it runs | When |
|---|---|---|
| Release artifact (Windows: Dist) | builds the system's archive; on macOS also checks the published native header against it | always |
| Smoke | the [smoke test](../../GLOSSARY.md) against that archive: `climon2-e2e/tests/smoke_macos.rs`, `climon2-cli/tests/smoke_windows.rs` | always |
| Platform | the tests of the `climon2-platform` package, the launcher, the installer and `climon2-plugin-base`; on macOS also those of the first-party transport plugins and `climon2-plugin-host`, which starts them | when the change affects the system |
| Scenarios | the platform scenarios against that archive: `climon2-e2e/tests/scenarios_macos.rs`; `climon2-cli/tests/scenarios_windows.rs` and `scenarios_windows_relays.rs` | when the change affects the system |

A **platform scenario** is a whole-product scenario only one operating system
has; macOS has one, Apple's vim and `less` in a session, and Windows's are the
console, shell, relay and hub monitor scenarios in its two scenario files
([Windows quality](windows/quality.md)). `tools/affected.py` decides when a
change affects macOS or Windows ([Quality runners](quality-runners.md)). A
pull request that changes a test file only one of them compiles, such as
`exec_windows.rs`, also runs that system's full test suite
([One system's test files](quality-runners.md#one-systems-test-files)). A
push to `main`, a tag and a release run the full test suite on both
systems, and the end-to-end tests against their final archives, so a
difference that shows only on one of them is found on `main`.

A pull request's macOS jobs ask for `macos-15` first. When GitHub has no
such runner, rerunning the failed jobs asks for `macos-15-intel`, and then
for `macos-26`
([Quality runners](quality-runners.md#when-github-has-no-macos-runner)); each
job's name or summary says where it ran. Apart from that, Intel macOS is
tested only by
[release qualification](distribution.md#release-qualification) and the
Measure workflow. Each platform tests the archive its own build uploaded,
without waiting for another platform's build.

Three documents describe Windows support:

- [Windows host and shell qualification](windows/qualification.md)
  says what a Windows release will have to pass.
- [Windows quality and CI qualification](windows/quality.md)
  says how CI will check it.
- The [Windows platform and lifecycle contract](windows/lifecycle.md)
  says how its processes will start, run and end.

The [quality runners](quality-runners.md) run two more checks:

- **CRAP**, a score that combines a function's complexity with how much of it
  the tests cover.
- **Mutation testing**, which makes small changes (**mutants**) to the code
  and checks that some test fails for each one. A mutant no test catches is a
  **survivor**.

Linux checks shared and Linux-only source. Windows and macOS check their
own [platform files](architecture/platform-files.md), and the launcher's and
the installer's files for that system, with `cargo xtask mutate --native-only`.
A push that changes only shared source needs neither native mutation runner.
`tools/affected.py` holds the rules for which machines a push needs and for
when a change affects macOS or Windows
([Quality runners](quality-runners.md)). This does
not narrow the runtime tests, the unchanged worker baseline or the release
checks.

Once a day on `main` and at each release, the quality runners also run the
[release-timing suite](quality-runners.md#release-timing) (until 2026-12-22,
after each push to `main`). It checks the
times in seconds the spec promises, against the release archive. A release
archive has no test hooks, so these are the only checks that read the real
clock. They run only while no gate loads the machine.

### Dependencies and code scanning

Two more workflows check for security problems. Both run on GitHub's own
runners and need no account or secret.

- **Dependencies** runs [cargo-deny](https://embarkstudios.github.io/cargo-deny/)
  on the workspace's third-party crates, with the rules in `deny.toml`. It
  fails on any crate named in a [RustSec](https://rustsec.org/) advisory, the
  Rust community's list of vulnerable, unmaintained or unsound crates. It
  also fails on a yanked version, a licence `deny.toml` does not allow, or a
  crate from somewhere other than crates.io. A pull request runs it only
  when it changes a `Cargo.toml`, `Cargo.lock` or `deny.toml`. `main` is also
  checked every day, because a new advisory can name a crate already in
  `Cargo.lock`. To run it locally, install cargo-deny with
  `cargo install --locked cargo-deny` and run `cargo deny check`. An advisory
  that does not apply goes in `deny.toml`'s `ignore` list, with the reason.
- **CodeQL** runs GitHub's code scanning on the Rust crates, the Python
  scripts and the workflow files, on `main` and once a week. It scans Rust
  on Linux, Windows and macOS, because each scan reads only the code its
  own platform compiles. Its findings appear in the repository's
  **Security** tab, under **Code scanning**. It does not run on pull
  requests.

GitHub's Dependabot alerts are turned on in the repository's settings. They
also show in the **Security** tab when an advisory names a crate in
`Cargo.lock` or an action a workflow uses. Dependabot then opens a pull
request that upgrades it.

## Merge readiness

For a pull request into `main`, look for the commit status
`climon2/merge-ready`. It covers the pull request's head commit and names
the `main` commit it passed against. If `main` advances, update the branch
and push again. Passing against the old base is not enough. A draft pull
request gets no checks and no quality gates until it is marked ready
([Quality runners](quality-runners.md#what-runs-where)).

The **Merge readiness** workflow reads GitHub's results whenever **Docs**,
**Checks**, **Dependencies** or **Quality** finishes. It runs only the
reporting code from `main`, never the candidate's code. It needs the document
tree check, the hosted jobs the changed files select,
the dependency check when the pull request changes what it reads, and the
[selected quality gates](quality-runners.md#what-runs-where). A successful
workflow with a missing or skipped required job does not pass. The archive
jobs may be skipped only when their scope job's log says it left them out. A macOS job
that passed on another of GitHub's machines than `macos-15` counts, and the
status then names the machine
([Quality runners](quality-runners.md#when-github-has-no-macos-runner)). A different
pull request's results cannot stand in for this one's. Code from forks
needs review and a trusted branch in this repository before it can get
the private runners' results.

`tools/agents/land.sh` checks this status before merging into `main` and
asks GitHub to merge only the head it checked. To require the status on
GitHub too, first land the reporting workflow. Then choose an **open** pull
request (`PR` below) that has passed against current `main` in the last
seven days. From an up-to-date checkout, preview the rule, then activate it
as a repository administrator:

```sh
python3 tools/merge-ready.py activate --repo jackgeek/climon2 --pr "$PR"
python3 tools/merge-ready.py activate --repo jackgeek/climon2 --pr "$PR" --apply
```

The first command changes nothing. The second creates a separate ruleset
for `main` only, requiring the GitHub Actions status and an up-to-date
branch, then reads the rule back. Neither command merges a pull request.
The workflow itself cannot change repository rules.

## The quality gate

`xtask check` runs: formatting, strict clippy, unit, integration and
packaged tests (built by the installer), ShellCheck, append-only metadata
fixtures, proofs that instrumentation and worker isolation work, a CRAP score
of 5 or less on every shipped function (using coverage), and mutation testing
with no survivors. It runs the tests in its coverage build, and once more in a
build without coverage before it mutates. `cargo xtask test` runs them alone,
without coverage.

On macOS and Windows both commands are smaller, and match what CI runs there:

- `cargo xtask test` runs the same source checks, then the Platform job's
  tests, the native layout test, and the smoke test and platform scenarios.
  These run against the archive `CLIMON2_E2E_ARCHIVE` names, or else against
  the workspace's own build. `cargo xtask test --workspace` runs the whole
  workspace's tests instead, on any system.
- `cargo xtask check` runs the source checks and the native-only gate
  (`cargo xtask mutate --native-only`), with or without `--full`. It scores and
  mutates only macOS's own files, `.macos.rs` files and the installer's
  listed macOS file. Their coverage, and the tests that judge each mutant,
  come from the tests of the file's own package alone, `climon2-platform` or
  `climon2-plugin-base`, or for the installer's file from its own package's tests and the smoke test.
- On Windows, where the whole workspace does not build, `cargo xtask test`
  skips the workspace's source checks and runs the Platform job's lint and
  tests, the Dist job's tests, test builds of the programs the smoke test
  lays out, and the smoke test and platform scenarios, against the archive
  `CLIMON2_E2E_ARCHIVE` names or else this build. Windows builds no
  `cargo xtask check`; its gate is `cargo xtask mutate --native-only`, which
  scores and mutates only `.windows.rs` files and the launcher's and the
  installer's listed Windows files, judged the same way.

Test code is not shipped, so neither score applies to it: an inline
`mod tests`, a crate's `tests/` folder, and a test-only module file under its
`src/`, which is any `tests.rs` and any file in a `tests/` folder below `src/`.

It comes in two levels:

- The **ticket gate**, `cargo xtask check`, measures load once (see below) and
  mutates only the functions your change adds or edits.
  - A function, `const` or `static` counts as changed if it is new, or if the
    base has no item with the same path and the same tokens. A path looks like
    `<Pty as Drop>::drop` or `outer::inner`.
  - Whitespace, comments and doc comments do not count. So functions that only
    moved, or only had their docs edited, are not mutated.
  - Nested items are compared on their own, including those inside `const` and
    `static` values. An item owns every line its own code is on.
  - A changed `struct`, `enum`, `const`, `static` or `type` also selects every
    function in the same file whose code, or whose impl header, names it. The
    rule goes one step only
    ([#445](https://github.com/jackgeek/climon2/issues/445)).
  - Each import of a `use` is compared on its own. One that is added, removed
    or changed selects, in the same way, the functions that name it. A
    changed glob import, one imported as `_`, one that no function names (most
    likely a trait), or a glob of a changed item, marks the whole file.
  - A deleted or renamed item selects the functions that used it. A name in a
    format string (`"{LIMIT}"`) counts as naming it.
  - A file is mutated whole if a changed item has no such rule yet: for
    example an item macro, a trait method signature, an associated type or a
    `union`. So is a file whose base is not valid Rust.
  - Editing an impl or trait header (generics, bounds, where clause, self type,
    trait path or attributes), or the attributes of the module around it,
    changes every item inside.
  - Renamed files are compared with their old path, except a file renamed
    into a platform file (`.linux.rs`, `.macos.rs`, `.windows.rs`,
    `.unix.rs`) or to a suffix another runner owns: its runner has never
    judged it, so it is mutated whole. Added, copied and untracked files are
    mutated whole. Test-only code is skipped.
  - One mutation run covers every file with a chosen site, so the whole
    workspace baseline runs only once. The run gives each changed file its
    own `--file-lines`: the lines that hold that file's chosen sites, found
    with the mutator's `--scan`, which runs no tests. A file mutated whole
    gets none.
  - The mutator tests several mutants at once, each in its own worker: a
    copy of the workspace with one file changed. The run's workers share
    every file's mutants. A worker that finishes one
    file's mutants starts on the next file's, so no worker waits idle for
    another file's last mutant.
  - `cargo xtask check --print-mutation-plan` prints this choice and exits:
    each file, its chosen items, and its mutants. The gate prints it too,
    before it mutates.
- The **full gate**, `cargo xtask check --full`, measures load five times and
  mutates whole changed files. Run it once before a feature branch merges into
  `main`, with `CLIMON2_MUTATION_BASE=origin/main`.

`--mutate-all` mutates every shipped file whole, at either level.
`cargo xtask mutate`, which the [quality runners](quality-runners.md) run,
chooses as the ticket gate does, and also chooses the functions that a file's
changed tests name. It does not measure load.

**Platform files.** A **platform file** holds code for one kind of operating
system and is named by its suffix: `.unix.rs`, `.linux.rs`, `.macos.rs` or
`.windows.rs`. Every mutant of one must be reached by a test. A mutant on a
line no test reaches, an **uncovered** mutant, fails the gate there as a
survivor does; in any other file it is skipped. `cargo xtask
uncovered-platform-mutants` prints the mutants of this system's platform files
that the tests of `climon2-platform` and `climon2-plugin-base` alone leave uncovered, and fails on
none of them. [What a gate mutates](quality-runners.md#what-a-gate-mutates)
has the details.

**Build check.** Like `cargo xtask test`, the gate's tests first run the
build test of `climon2-monitor-tui`, the package that builds the monitor
binary, alone. This proves the plain monitor binary has no test
hooks. Only then do the workspace tests build it with hooks at the same path.

**How a mutant is tested.** The unchanged workspace must pass inside a real
mutation copy before mutation starts. A worker that breaks for its own reasons
can never count as a caught mutant. Each mutant runs in stages:

1. the workspace library tests;
2. its own crate's integration tests;
3. the whole workspace.

A failing stage stops the run at once. A mutant that passes the first two
stages still runs the whole workspace before it can count as a survivor. The
unchanged baseline always runs the whole workspace.

**Stage time limits.** After coverage, with nothing else running, the gate
times each of the first two stages for every target once, in the warm
`target/mutation-tests` build. It writes the **stage time limits** (10 times
each run, at least 2 s) to `target/mutation-stage-timeouts.json`. A mutant
builds each of those stages, then runs its tests under that stage's limit. If
a stage runs past it, the whole process group is killed and the mutant counts
as caught, the same as with the mutator's own time limit. So a test that hangs
a mutant's library stage frees its worker in seconds, not after 10 whole
workspace runs. The whole-workspace stage has no stage limit. The mutator's
limit for the whole run (10 times the unchanged whole-workspace run, at least
2 s) still applies.

**Load measurement.** Both levels measure how tests behave under load before
mutating, even when no changed shipped code needs mutating. The gate has already
timed one whole-workspace run with nothing else running, in the warm build,
for its stage limits; with nothing to mutate, the measurement times that run
itself. Then it runs its rounds (one for the ticket gate, five for the full gate). Each
round runs a suite for each mutation worker at once (two on Linux, eight
elsewhere), each in its own copy of the warm build
(copy-on-write where the file system supports it). Each suite acts out a
mutant's run on the unchanged workspace, in its own session: the first two
stages in order, each under its stage limit, then the whole workspace, all
inside the mutator's limit.

A suite fails if any stage has a failing test or runs past its limit. Either
result would count a mutant as caught and hide a survivor. A failure under
load is a bug in the tests, so nothing is retried. The measurement stops after
the failing round. It names each failing test and test target, how many suites
each failed in, and the limit each killed suite hit. Then it lists their logs.
Logs from every run stay in their own folder under `target/flake-logs/`.
Worker builds are deleted afterwards. The next measurement deletes any left by
one that was killed.

Workers get their own copies of the warm build (copy-on-write where
supported). They do not rebuild dependencies from scratch for each changed
file.

**Choosing the base.** `CLIMON2_MUTATION_BASE` sets what the changes are
compared with (default `HEAD`). Both levels compare with the merge base of
that revision and `HEAD`. So a base like `origin/main` that has moved on does
not pull in its own changes. For committed work, set it to the target branch
or the merge base, for example
`CLIMON2_MUTATION_BASE=origin/main cargo xtask check --full`.

Code for one platform must live in a [platform
file](architecture/platform-files.md), which the gate knows by its suffix, such
as `.macos.rs`. The launcher and the installer keep their own layout:
`xtask/src/native-sources.txt` lists their files for one platform. Shared files
must not hide macOS-only code that Linux cannot check.

## Recording a provider script

A transport plugin is an optional program that makes the web monitor or a
relay reachable through a provider, such as Tailscale. The plugins in this
repository each drive their provider's command-line tool: `tailscale`,
`devtunnel`, `ngrok` or `ssh`. Their tests run a
[provider stand-in](../../GLOSSARY.md#testing) in the tool's place, which plays
a **provider script**: a JSON file with the lines one run of the tool wrote,
its exit code and the points where it waited. The
[crate's README](../../crates/climon2-provider-stand-in/README.md) describes
the format and how a test uses it.

To record a script from the tool installed on your machine:

```sh
cargo run -p climon2-provider-stand-in --bin climon2-provider-record -- \
  status-running.json tailscale status --json
```

The first argument is the new file, the second the tool, by name or path, and
the rest are the tool's own arguments. The command:

1. asks the tool for its version, then runs it and shows what it writes;
2. marks a wait each time you type a name and press Enter. Do so when the tool
   is waiting for something, such as a sign-in. No times are recorded;
3. on Ctrl+C sends the tool SIGINT and records what it does then. A second
   Ctrl+C kills a tool that goes on running;
4. writes the file when the tool has ended. It never replaces a file: a newer
   version of a tool gets scripts of its own beside the older ones.

On Windows only a run that ends by itself can be recorded so far.

**It runs the real tool on your real account.** The file holds whatever the
tool wrote and the arguments you gave: machine names, addresses, email
addresses, sign-in codes and tokens. This repository is public, so replace
each with an invented value of the same shape before you commit the file.

No test and no gate runs this command on a real provider.

## Building release archives

`xtask dist` needs either a **macOS host**, Apple Silicon or Intel, with both
Rust macOS targets, or an **x86_64 GNU/Linux host**. Either Mac builds the
same universal archive. Published archives are built on Apple Silicon, by the
`macos-dist` job on `macos-15`.

- macOS builds keep deployment target 15.0, universal binaries and signature
  checks.
- Linux builds check that the programs are native ELF files. Published Linux
  builds are made on Ubuntu 24.04, not Arch, to set the lowest glibc version
  they need.

Every archive also holds `THIRD-PARTY-LICENSES.txt`, the licences of the crates
and of the Rust standard library built into it. `dist` makes it, and
[Third-party licences](distribution.md#third-party-licences) says what to do
when a new crate or a new toolchain fails its check.

Both builds keep the packages without test hooks apart. They write the
platform's archive, a stamped `install.sh` and `SHA256SUMS` to `target/dist/`.
Each version folder also holds the client library: `libclimon2_client.dylib`
on macOS or `libclimon2_client.so` on Linux. It must export only its start-up
function and report exactly the archive's version. The Linux library must also
have no soname, RPATH or RUNPATH, and need only glibc's libraries.
`release-check` runs these library checks on the local per-package release
build too. Set `CLIMON2_E2E_ARCHIVE` to the archive to test it as it is.

On an **x86_64 Windows host**, `xtask dist` builds the Windows zip, the
download script `install.ps1`, and their `SHA256SUMS` instead, with the pinned
ConPTY files. It fails if any shipped program or library needs the Visual C++
runtime. The zip's `install.exe` installs it, and each release publishes the
zip and the stamped `install.ps1`. See
[Windows packaging and upgrades](windows/distribution.md).

`xtask install` builds and checks the same release files as `dist`, then runs
the installer without making an archive. It works the same on every `dist`
host, and needs the same host and tools as `dist`. By default it installs to
`~/.local/share/climon2` on macOS and Linux and to `%LOCALAPPDATA%\climon2` on
Windows; `--dir <directory>` picks another folder. It keeps other versions.

It never puts the folder on your `PATH`: it does not touch shell start-up
files, and on Windows it runs `install.exe` with `--no-modify-path`, so your
user `PATH` stays as it was. The installer prints the entry to add instead. To
install on Windows as a release would, with the `PATH` change, run
`cargo xtask dist` and the `install.exe` in the zip it makes.

## Releasing

Before a release, the maintainer must run
`cargo xtask check --full --mutate-all` locally on the exact release commit and
see it pass. CI does not repeat it.

A `v<workspace version>` tag runs:

1. full macOS-only mutation, and every macOS check, the full test suite and
   the final archive's end-to-end tests among them;
2. [release qualification](distribution.md#release-qualification)
   of the exact archives on all four platforms.

The same final macOS archive must pass on both architectures. The Linux
archive must pass on Ubuntu 24.04, under bash 5, with vim and less. The
Windows zip must pass on `windows-2025`, with the Windows Test, Test hooks
and Archive jobs and the native-only gate over every Windows-only file
([Windows quality](windows/quality.md#release)). Every platform must pass
before one GitHub Release is published, with the Windows zip, `install.ps1`
and a provenance attestation for each file.

`-rc.N` tags are prereleases, published without the Windows manual checklist.
A final tag needs the checklist's records of its latest release candidate. From the second published release on, it must
work with the release before it. The first release has nothing to be
compatible with.

**No Intel runner, no release.** If GitHub retires the `macos-15-intel`
runner, a new native Intel macOS 15+ runner must pass the same archive tests.
A missing runner, or passing on arm64 alone, does not prove Intel support.
