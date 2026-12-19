# Which acceptance tests prove platform behaviour

Findings for [Sort the Windows and macOS acceptance tests into platform-neutral behaviour and behaviour only that operating system has](https://github.com/jackgeek/climon2/issues/1583), a ticket of the map [Chart the move of platform-specific code into per-platform files with their own unit tests](https://github.com/jackgeek/climon2/issues/1581). The ticket's resolution comment holds the summary. These files hold the list per test file.

Read from `origin/main` at `b840585b` on 2026-12-19, by five agents, each with the brief in [method.md](method.md). Nothing was built or run. Each file ends with a summary and a list of what its agent could not decide; verdicts taken from a doc comment or a grep, not a full read, are marked.

| File | Covers |
| --- | --- |
| [windows-cli-a-to-l.md](windows-cli-a-to-l.md) | `climon2-cli/tests`: `attach_deadline_windows.rs` to `loss_windows.rs` |
| [windows-cli-m-to-u.md](windows-cli-m-to-u.md) | `climon2-cli/tests`: `monitor_links_windows.rs` to `upgrade_windows.rs`, and the five files with no platform condition |
| [windows-platform-daemon-client-monitor.md](windows-platform-daemon-client-monitor.md) | `climon2-platform/tests` from the Windows side, and the Windows tests of the daemon, the client library and the monitor library |
| [macos-unix-suites.md](macos-unix-suites.md) | The Unix suites of `climon2-platform`, the CLI, the client library, the daemon, discovery, the relay and the embedding crate, from the macOS side |
| [macos-end-to-end-and-neutral-crates.md](macos-end-to-end-and-neutral-crates.md) | `climon2-e2e` from the macOS side, and the crates with no platform code from both sides |

This branch is never merged.
