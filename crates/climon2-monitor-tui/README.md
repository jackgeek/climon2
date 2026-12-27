# climon2-monitor-tui

The [monitor](../../GLOSSARY.md#sessions)'s terminal interface. It builds the
`climon2-monitor` executable that `c2 monitor` and `c2 m` start, and is the
one consumer of the [monitor library](../climon2-monitor/README.md) today
([ADR 0011](../../docs/adr/0011-monitor-library-and-client-embedding.md),
#490). Its library boundary is `run(arguments) -> Result<u32, Error>`; the
thin main prints `climon2: error: …` for an `Error` and exits with its code.
With no arguments it is the monitor. With `pair <host:port>` (#501), which
`c2 monitor pair` and `c2 m p` hand it, it reads the relay's PIN, prompting
`PIN: ` on stderr when stdin is a terminal, which echoes the typing, and
otherwise reading one line of stdin; pairs through the monitor library; and
prints `paired with <name> (key fingerprint <fingerprint>)`, adding
`: another relay is named <suggested>` when the relay's suggested name was
taken and a suffix given. `pair --name <name>` names the relay, and
`--transport <name>|none` chooses the plugin it is reached through (#2402),
whose prompts `src/pair/console.rs` takes in the raw terminal, the
`CommandTerminal` of `climon2-platform`. A PIN that
is not 8 digits, and every pairing failure, exit 125. `forget`, `edit`,
`disconnect` and `reconnect` (#507, #513) change a remembered relay,
print nothing and exit 0; `list` prints NAME, MONITOR, STATE, VERSION,
ADDRESS, LAST LINKED and FINGERPRINT, one row per running monitor and
relay (#793), `-` for what is not known and the last link as a day in UTC,
and `list --json` one line of JSON with the pairing date, what the store
says, and a `monitors` array of `{pid, instance, state, version, why}`
(`src/commands/mod.rs`). `list` logs to the CLI's general log. The same link commands
run on Windows (#549).

It holds what belongs to a terminal and to no other device: checking that
stdin and stdout are terminals, entering and releasing the host, decoding the
host's input (the client escape prefix, key bindings, SGR mouse reports,
bracketed pastes and focus reports) into the library's actions, the
sessions drawers (`src/drawer.rs`, `src/drawer/large.rs`, #857, #858), the key introduction, the preferences file
(`src/preferences.rs`: `monitor-preferences.toml`, whose fields are
`climon2-core`'s preferences registry and whose writes keep every byte but the
changed value, #849, #974), the
links dialog's table, forms and keys (`src/links/`, #512), where a
toast sits and what it covers, painting with Ratatui at most `ui.fps` frames
a second, writing the host attention reports, the host's title with their count
(`src/title.rs`, #1504), the bell (unless the saved
`bell` preference is off) and each pulled clipboard
copy's one OSC 52 write, with a notice to check a write over 600,000 bytes
(`src/clipboard.rs`, #476, ADR 0023), the exit status,
and the fail-stop when the library's verdict demands it.

It depends on `climon2-core`, `climon2-platform` and `climon2-monitor`. It
reaches each session's terminal model only through the read-only views the
library re-exports; only its tests build models of their own, through a `dev`
dependency on `climon2-vt`. Ratatui is a dependency of this crate alone.

How the monitor behaves, which module of which crate holds each part, and the
tests that prove each scenario are in the
[monitor library's README](../climon2-monitor/README.md).
