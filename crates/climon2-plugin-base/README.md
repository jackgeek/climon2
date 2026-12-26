# climon2-plugin-base

What climon2's own
[transport plugins](../../docs/for-humans/behaviour/transport-plugin/README.md)
share: the plugin's half of the
[contract](../../docs/for-humans/protocol/transport-plugin/README.md), written
once. `climon2-transport-tailscale` is the only plugin built on it so far
([#2416](https://github.com/jackgeek/climon2/issues/2416)).

A plugin's crate and this one may use no other crate of climon2: they speak to
climon2 only through the documented contract, as anyone else's plugin does
(FP-09). `xtask/tests/architecture.rs` fails when one does. That includes
`climon2-platform`, so code for one operating system has no home here yet.

## What a plugin gives

- A `Plugin`: its name, the roles and ends it serves, and its options. The
  metadata file is generated from it, so a test finds any difference.
- A `Transport`: what it does for its provider. `new` takes the role and the
  options, `turn` is told that something happened and what time it is, and
  `wakes` says when it next wants a turn. It speaks through `Host`, and
  **dropping it must take down everything it started**.

`main` does the rest. It prints one line and exits unless its one argument is
`serve`. It answers `hello`, checks every option before the transport exists,
and drops the transport at `stop`, when standard input closes, or when a line
from the host makes no sense. Nothing but protocol lines goes to standard
output.

A transport never reads the time or sleeps: its turns carry the time, from a
`Clock` that a test replaces.

What is not here yet, because no plugin needs it: addresses in an `up` notice,
prompts, a turn for what a provider printed, and time to wait for a provider to
end. The ticket that needs one adds it here.

## Adding a plugin

1. Make the crate `climon2-transport-<name>`, shaped as
   [`climon2-transport-tailscale`](../climon2-transport-tailscale) is:
   `lib.rs` with a `PLUGIN` and a `Transport`, a one-line `main.rs`, the
   metadata file `climon2-transport-<name>.toml`, and `tests/contract.rs`,
   which includes this crate's `tests/checks`.
2. Add its name to `PLUGINS` in `climon2-install/src/plugins.rs`, and to
   `PACKAGES` and `WINDOWS_PACKAGES` in `xtask/src/release.rs`. The installer
   and the archives take both of its files from there.
3. Add it where the tests and checks keep lists of their own: `SHIPPED` in
   `xtask/src/quality.rs`, `WINDOWS_WORKSPACE` in `xtask/src/qualify.rs`, the
   Windows job in `check.yml`, `xtask/tests/architecture.rs`, and the expected
   files in the tests of the installer, `dist` and `climon2-e2e`. Each of the
   tests fails until it is there.
4. Add it to the documents that list the shipped files and crates.

An option, once shipped, is never removed or given another type. Retire it
instead: it is still accepted, and does nothing.
