# Platform files are tested on their own operating system; everything else on Linux

macOS and Windows runners are slow, and they used to run almost every test climon2 has: the whole workspace on macOS, and a long list of acceptance tests on Windows. Most of those tests prove behaviour that code with no platform condition decides, so a Linux run already proves it. We decided that each operating system's runner tests and mutates only its own [platform files](../../GLOSSARY.md#testing), through the tests of the `climon2-platform` package, and that everything else is proved on Linux. One [smoke test](../../GLOSSARY.md#testing) per operating system and a short list of [platform scenarios](../../GLOSSARY.md#testing) are the only end-to-end runs left on macOS and Windows. Decided on the map [#1581](https://github.com/jackgeek/climon2/issues/1581) (2026-12-19) and specified in [#1619](https://github.com/jackgeek/climon2/issues/1619); where platform code lives is [ADR 0003](0003-platform-and-shell-seams.md).

## What was decided

- **Each operating system's code is tested on that operating system**, against the real system. No operating system is faked on Linux.
- **The bar.** Every mutant of a platform file, of any of the four suffixes, is caught by the tests of the `climon2-platform` package alone, on the runner that mutates it. The platform files of `climon2-plugin-base`, which ADR 0003 allows, are held to the same bar by that package's own tests, here and in every rule below that names the `climon2-platform` package (#2417). A mutant on a line no test reaches fails the gate as a survivor does. There is no exclusion list and no baseline: an equivalent mutant or an unreachable line is removed by rewriting the code. The bar holds on Linux too, for `.unix.rs` and `.linux.rs` files, although Linux still runs every end-to-end test; otherwise a shared Unix behaviour that only an end-to-end test held would never be tested on macOS.
- **What a unit test of a platform file is.** Any test in the `climon2-platform` package that runs against the real operating system and starts no shipped climon2 program. It may use a real pseudoconsole, CI's second account, a child role of its own test binary, or a fixture program.
- **What each runner mutates.** Linux mutates `.unix.rs` and `.linux.rs` files, and every neutral file. macOS mutates `.macos.rs` files only, and runs the Unix tests. Windows mutates `.windows.rs` files. Shared Unix code that exists only because of the macOS kernel lives in a `.macos.rs` part, so that it is mutated where it can fail.
- **Contract suites.** Behaviour that is the same on every platform is asserted once, in a contract suite `tests/seam_<seam>.rs` with no platform condition, which all three runners run. Each difference a seam's doc comments state has a named test on the platform that has it, in a file named `<seam>_<os>.rs` with one file-level condition.
- **End-to-end tests run on Linux only.** A test file that starts a shipped program carries a Linux-only condition, bar the smoke tests and the platform scenarios.
- **Two end-to-end tiers stay on macOS and Windows.** The smoke test runs against the final archive on every run that tests that system. The platform scenarios, nine on Windows and one on macOS, are whole-product scenarios only that system has: a chain through several shipped programs, another program's behaviour, or a fact about the operating system that no climon2 source decides. They run in release qualification, and on a pull request only when it affects that system.
- **Release evidence.** A neutral scenario's release evidence is its Linux record alone. A Windows-only scenario now held by `climon2-platform` tests stays a row of its acceptance matrix, required on Windows at the Contract layer, because scenario IDs are promises to users.
- **Coverage.** Off Linux, coverage of platform files is measured over the `climon2-platform` package's tests alone, the same tests that judge a mutant. The smoke test and the platform scenarios do not count: they run against a release build with no instrumentation.
- **The launcher and the installer** keep their layout and their own tests on every operating system.

This ends two standing rules: that hosted macOS runs the full tests on every pull request, and that a feature needs the full Windows tests before it merges to `main`. The jobs, variables and commands that carry the decision out are in [development](../for-humans/development.md), [quality runners](../for-humans/quality-runners.md) and [Windows quality](../for-humans/windows/quality.md), not here.

## Considered options

- **Keeping the full acceptance matrix on macOS and Windows at release only:** rejected. A test that runs only at release goes stale between releases.
- **A scheduled run of the platform scenarios on `main`:** rejected. It finds a break days after the change that caused it.
- **Running the smoke test only when a change affects the system:** rejected. A workspace that no longer compiles on Windows would reach `main` unseen.
- **Mutating every `.unix.rs` file on macOS as well:** rejected. It doubles the slow runner's work for code Linux already mutates; the code that can only fail on macOS moves to `.macos.rs`.
- **"Every public item exercised" as the bar:** rejected. No machine checks it, and it follows from the mutation bar for anything with a body.
- **A baseline of allowed uncovered mutants that only goes down:** rejected. Coverage lost when the acceptance tests leave a runner would go unseen.
- **Counting the smoke test and the platform scenarios toward coverage:** rejected. It needs a second, instrumented archive.

## Consequences

- A platform fact that only an acceptance test proves today needs a unit test in `climon2-platform` before that acceptance test may leave its runner.
- A change to neutral code is proved on Linux alone. A fault that appears only when neutral code is compiled for another system is caught by that system's build and its smoke test, and by nothing else.
- macOS and Windows runs are short for most pull requests, and a feature branch needs no platform rules of its own.
- Owner decision, 2026-12-22 (#1940): a feature branch has one rule of its own after all. A pull request into it runs no macOS job, because GitHub's macOS machines were too scarce to wait for; the push that merges it runs the macOS jobs its change affects, and a failure is fixed on the feature branch. A pull request into `main` is unchanged.
- A test file only macOS or only Windows compiles is proved by no Linux run, and most such files are in neither the smoke test, the platform scenarios nor a package the Platform job tests. So a pull request into `main` that changes one runs that system's full tests, which are otherwise left to `main` ([#2009](https://github.com/jackgeek/climon2/issues/2009)). The file is recognised by its path, not its condition, because merge readiness knows only the paths a pull request changes; a test holds the names to the conditions.
