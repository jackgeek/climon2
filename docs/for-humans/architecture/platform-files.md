# Platform files

How to add or change code that calls one operating system: where it goes,
how it is included, where its tests go, and which runner checks it. The rules
are [ADR 0003](../../adr/0003-platform-and-shell-seams.md#platform-seams); how
each platform is tested is
[ADR 0026](../../adr/0026-platform-files-are-tested-on-their-own-operating-system.md).

## Terms

- A **platform seam** is one operating-system concern behind an interface that
  is the same on Linux, macOS and Windows, such as `runtime` or `pty`. Each is
  a module of the `climon2-platform` crate.
- A **neutral file** is a source file that compiles the same way on every
  platform. A seam's neutral file, `<seam>.rs`, declares its interface.
- A **platform file** holds the code for one operating system, or the code
  Linux and macOS share. Its name ends in a suffix that says which.
- A **platform condition** is a `cfg`, `cfg!` or `cfg_attr` that names
  `unix`, `windows`, `target_os` or `target_family`.

The [glossary](../../../GLOSSARY.md#testing) holds the first two terms.

## Where the code goes

Platform-specific code goes in a platform file in `climon2-platform`, behind a
neutral interface, with its tests in that package. Another crate keeps the
policy (what it decides) in a neutral file and calls the seam for the
mechanism. The only platform file outside `climon2-platform` is the client
library's `library.linux.rs`, which holds a link attribute.

A platform file sits beside its neutral file and is named by its suffix:

| Suffix | Its one condition | Holds |
|---|---|---|
| `.linux.rs` | `target_os = "linux"` | Linux code |
| `.macos.rs` | `target_os = "macos"` | macOS code |
| `.windows.rs` | `windows` | Windows code |
| `.unix.rs` | `unix` | code Linux and macOS share |

So `terminal.rs` has `terminal.unix.rs`, `terminal.macos.rs` and
`terminal.windows.rs` next to it. A file past about 1000 lines splits into
parts, `<source>.<part>.<os>.rs`, such as `terminal.bridge.windows.rs`.

Outside a platform file there is no platform condition, no path under
`std::os`, and no use of the crates `libc`, `windows_sys`, `signal_hook` or
`nix`. `socket2` may be used anywhere. `target_env` and `target_arch` may be
used only inside a platform file.

Inside a platform file there is no platform condition either. Where shared
Unix code needs a Linux or macOS part, put that part in `.linux.rs` and
`.macos.rs` and call it from the Unix file as `super::os::…`.

## The include block

Only the neutral file includes its platform files, at its top level, and this
block is the only place a platform condition is written:

```rust
#[cfg(unix)]
#[path = "process.unix.rs"]
mod unix;
#[cfg(target_os = "linux")]
#[path = "process.linux.rs"]
mod linux;
#[cfg(target_os = "linux")]
use linux as os;
```

Each include is the condition its suffix requires, the `#[path]`, and a
private module named after the suffix. A `use <os> as os;` line gives the
platform's module one name. A platform file includes its own parts and its
tests file with a `#[path]` and no platform condition.

Every item of the interface is declared once in the neutral file: a function
whose body calls `os::…`, a constant `pub const X: T = os::X;`, or a neutral
struct wrapping a private platform type. Never write `pub use` from a
platform module, by glob or by name. The one public platform module is the
exception module `process::unix`, which only Unix platform files may reach.

A `#[path]` never climbs with `..` to a source file: the file it includes
sits beside the including file or below it. The coverage report names a file
reached with `..` by that unresolved path, such as
`src/handover/../handover.handles.windows.rs`, and the CRAP check and the
mutator match it to no source file, so the gates see the file as untested.
Move the file next to its includer instead, as `handover/handles.windows.rs`.
A test-only module may still borrow a helper from a `tests` folder with `..`,
since the gates measure only `src`.

## Where the tests go

- A platform file's unit tests are inline, in `#[cfg(test)] mod tests`.
  When the file would pass about 1000 lines, they move to
  `<source>.<os>.tests.rs`, included by the platform file.
- An inline test outside `climon2-platform` that needs one platform moves to
  `<source>.<os>.tests.rs` beside its file. The neutral file includes it as
  `#[cfg(all(test, <condition>))]`, `#[path = "<source>.<os>.tests.rs"]`,
  `mod <os>_tests;`. Its helpers stay in the neutral `tests` module, marked
  `pub(super)`. The mutation gate and the inline-test convention do not
  read a `.tests.rs` file as test code yet, so until they do, such a test
  stays inline and the baseline counts it.
- Under `crates/climon2-platform/tests/`, a file for one platform is
  `<seam>_<os>.rs`, with one file-level `#![cfg(<condition>)]` spelled as
  in the table. A contract suite that every platform runs is
  `seam_<seam>.rs`, with no condition. No test file holds a condition below
  file level.

Every mutant of a platform file must be caught by the `climon2-platform`
package's tests alone, on that platform's runner. Linux mutates `.unix.rs`
and `.linux.rs` files, macOS mutates `.macos.rs` files, and Windows mutates
`.windows.rs` files.

## The check

`cargo test -p xtask --test platform_files` checks these rules on the source
of every shipped package (all but the launcher, the installer and the
test-only crates): all of its `src`, inline tests included, and its
`build.rs`, plus the test file names of `climon2-platform`. It reads source
and builds nothing, so it runs on Linux, in `cargo xtask test`, and gives the
verdict for every platform's files. Each fault names its file and line and
says where the code goes.

Code written before the rules breaks them, so
`xtask/tests/platform_files_baseline.txt` allows each file its count of
faults. A count may only go down, and a file it does not name may have none.
When a change removes faults, lower the count, or write the file afresh:

```sh
CLIMON2_PLATFORM_FILES_BASELINE=write cargo test -p xtask --test platform_files
```

Never raise a count: move the code instead. The file goes when it is empty.
