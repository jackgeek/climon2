# Brief: sort acceptance tests into platform-neutral and platform-only behaviour

You are one of five agents doing a read-only survey of the Rust workspace at
`origin/main` at `b840585b` (a detached checkout of `origin/main`).
**Read only. Do not edit, build, run cargo, run tests, commit, or touch GitHub.** Other
work is running on this machine. Use `grep`/`rg`, `sed -n`, and file reads. Write your
result to the one output file named at the end of your prompt, nowhere else.

## Why

The project is planning to move every piece of platform-specific code into per-platform
files (`<source>.linux.rs`, `.macos.rs`, `.windows.rs`, and `.unix.rs` for what Linux and
macOS share), all inside the crate `climon2-platform`, each behind an interface that is
the same on every platform and each with its own unit tests. After that, the slow macOS
and Windows CI runners will test and mutate only their own platform files plus one small
packaged smoke test, and everything else (end-to-end tests included) runs on Linux only.
`.unix.rs` files are mutated on Linux; macOS only runs their unit tests.

To plan that, we need to know, for every acceptance test (integration test under
`crates/*/tests/`) that runs on Windows or macOS today, which of two kinds it is.

## The two kinds

Judge each `#[test]` function (group functions that share a verdict):

- **Neutral**: the behaviour it asserts is the same on every platform. It is decided by
  code that has no platform condition (the wire protocol, the daemon's policy, the client,
  the monitor, the relay, config, rendering...). Platform code is only passed through on
  the way; nothing asserted depends on what that code does differently on this operating
  system. For a Neutral test, name the test that asserts the same behaviour on Linux
  (`file::function`, often in `crates/climon2-e2e/tests/` or the Unix twin of the file),
  or write **no Linux counterpart** if you cannot find one. Check by grep, do not guess.
- **Platform**: the assertion can only pass or fail because of code in a platform-specific
  source: a file under `crates/climon2-platform/src/**/{windows,macos,linux,unix}.rs`, an
  inline `mod unix`/`#[cfg(...)]` body in a `climon2-platform` seam file, or one of the
  native files outside it (`crates/climon2-daemon/src/pty.rs` and `pty/windows.rs`,
  `crates/climon2-cli/src/{unix,windows}.rs`, `crates/climon2-relay/src/{unix,windows}.rs`,
  `crates/climon2-client/src/library/linux.rs`, `crates/climon2-core/src/layout/windows.rs`).
  Name the source file(s) and the item(s) that prove it, by today's path. Then say whether
  a **closer test** already asserts the same fact: an inline `#[cfg(test)]` test in that
  source file, or a test in `crates/climon2-platform/tests/` (name it), or **only here**.
  Also say its **size**:
  - *unit-sized*: the fact could be asserted by calling the platform crate's interface
    directly against the real operating system, with no other climon2 program running;
  - *whole-product*: the behaviour only exists when several climon2 programs run together
    (launcher, CLI, daemon, client, monitor, relay), or under a real console host, a job
    object, or the packaged archive.
- **Both**: one function asserts a neutral behaviour and a platform fact. Say which
  assertion is which, and fill in the columns for each half.

A test that is the per-platform contract suite of a `climon2-platform` seam (it calls
`climon2_platform::<seam>::...` directly) is Platform, unit-sized, by definition: say
which seam and which body it exercises on the platform in question.

For Unix files judged from the macOS side, split Platform further:
- **Unix-shared**: proved by a body Linux and macOS share with no condition between them
  (so Linux proves it; macOS would only re-run it);
- **macOS-only**: proved by a macOS-only body (`*/macos.rs`, or a
  `#[cfg(target_os = "macos")]` line). Known macOS-private bodies: `connection`,
  `notifier`, `origin`, `peer::uid`, `process`, `runtime::SocketFreshness`, `library`,
  `link_socket/macos.rs`, `terminal/macos.rs`, `descriptor_limit/macos.rs`, and `cfg`
  lines inside `daemon.rs`, `terminal.rs` and `link_socket/unix.rs` of `climon2-platform`.
  Also report any test or assertion inside the file that is itself conditioned on
  `target_os` (`#[cfg(target_os = ...)]`, `cfg!(target_os = ...)`).

## Scenario IDs

Acceptance scenarios have IDs such as `WIN-07`, `WLNK-05`, `REV-08-W`, `RLY-02`, `MON-12`,
`SEC-07-W`, `LIM-13`. They appear in test doc comments, module headers, test names and
these documents: `docs/for-humans/windows/qualification.md`,
`docs/for-humans/windows/lifecycle.md`, `docs/for-humans/behaviour/**/acceptance.md`.
Record every ID a test names. Many tests name a GitHub issue (`#316`) instead of an ID;
record that as the reference. Do not invent IDs.

`docs/for-humans/windows/qualification.md` (sections "Existing scenarios", "Scenarios with
no Windows form", "Windows-only scenarios", "Monitor and client-library scenarios",
"Monitor link scenarios") already states the project's own view of which scenarios are
shared code and which are Windows's own. Read it first if your files are Windows files,
and say where your verdict differs from it.

## Output format

Markdown. One `###` section per test file, in the order given, each with:

1. one line: path, its `#![cfg(...)]`, lines, number of tests, and a one-phrase file
   verdict (`all Neutral`, `all Platform`, `mixed: 3 Neutral, 5 Platform`...);
2. a table:

   | Test (or group) | IDs / reference | Kind | Proved by (source file: item) | Closer test, or Linux counterpart | Size |

   Keep cells short. Group test functions with the same row values into one row and list
   their names. Every `#[test]` in the file must be covered by some row.
3. optional notes, only for things a planner must know (for example: "the only test of
   `Hosted::finish`"; "needs the packaged zip"; "uses `process::unix` items in the test").

End the file with a `## Summary` section: counts per kind for your group; the list of
Platform facts proved **only here** (no closer test), since those need a new unit test
before the acceptance test can leave that runner; the list of Neutral tests with **no
Linux counterpart**, since those would lose their only run; and anything you could not
decide, with the reason. Mark uncertainty plainly ("unsure: ..."); a wrong confident
verdict is worse than an honest unsure one. Use plain, short sentences.

Your final message back should be 10 lines or fewer: the output path, the counts, and the
two or three findings that most affect the plan.
