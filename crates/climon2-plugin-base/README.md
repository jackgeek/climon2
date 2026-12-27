# climon2-plugin-base

What climon2's own
[transport plugins](../../docs/for-humans/behaviour/transport-plugin/README.md)
share: the plugin's half of the
[contract](../../docs/for-humans/protocol/transport-plugin/README.md), written
once. `climon2-transport-tailscale`
([#2416](https://github.com/jackgeek/climon2/issues/2416)) and
`climon2-transport-devtunnel`
([#2421](https://github.com/jackgeek/climon2/issues/2421)) are built on it.

A plugin's crate and this one may use no other crate of climon2: they speak to
climon2 only through the documented contract, as anyone else's plugin does
(FP-09). `xtask/tests/architecture.rs` fails when one does. That includes
`climon2-platform`, so the code for one operating system that plugins need is
here, in [platform files](../../docs/for-humans/architecture/platform-files.md)
such as `process.unix.rs`. No plugin's own crate has any.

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

At the hub end a transport also gets `Resolve`, a relay's address to turn into
places to dial, and `Release`, the end of the monitor's interest in it. It
answers the first at once, with `Host::candidates` or an error, and calls
`Host::ready` when asking again is worth it.

## Prompts

A plugin speaks to its user only through its host: a
[`show`](../../docs/for-humans/protocol/transport-plugin/show.md) for a message
to read, an [`ask`](../../docs/for-humans/protocol/transport-plugin/ask.md) for
one line to type. It prints nothing for the user itself.

- **`Host::show`** takes a `Show`: the plugin's own words, and optionally an
  `Address` and a `Passcode`. Those two can only be made by `Address::parse`
  and `Passcode::parse`, which give nothing for text outside the form the
  contract allows. So what a provider's program printed reaches the user only
  if it is such an address or code, whole. `Address::host` and
  `Address::after_host` let the plugin check that it is its provider's own.
- **`Host::ask`** takes the question and `Typing::Hidden` or `Typing::Seen`.
  There is no default.
- Both give a `Prompt`. What becomes of it comes later, as
  `Event::Answered` with a `Reply`:

  | `Reply` | Meaning | What the plugin does |
  |---|---|---|
  | `Dismissed` | The user read a `show`. It does not say they did what it asked. | Goes on watching its provider. |
  | `Typed` | The line the user gave an `ask`. | Hands `Typed::expose` to the provider's own keeping, and to nothing else. |
  | `Cancelled` | The user backed out. | Does not ask again at once. |
  | `Unsupported` | This host has nowhere to show a prompt. | Sends no other prompt, and stays in `sign-in-needed`. |
  | `Refused` | The host did not show it, or its answer had no form the base knows. | Treats it as never shown. |

- **`Host::withdraw`** withdraws a prompt that is no longer needed, with
  `prompt-done`. Nothing more is told of it.
- **One prompt.** A plugin has one prompt open at most, so a new `show` or
  `ask` withdraws the one that is open. The host sets no deadline, and the
  base sets none either.
- **A typed line may be a secret.** `Typed` shows nothing in debug text. Do
  not put it in a `state`, a `Trouble`, standard error, a file, or the
  arguments or environment of a program.
- **The state.** `State::SignInNeeded` may carry a `message`. The host of
  contract version 1 does not show it, so a plugin that wants its user to read
  why it waits says so in a `show`.

The text of a prompt is the plugin's own. The host refuses one over 1,000
characters; the base does not cut or check it.

## Saying that the transport is up

`State::Up` is for a hub end, which reports no address. A relay end says
`State::UpAt`, with each host and port where a hub monitor can dial the relay
as it is. The web role says `State::UpOn`, with each `WebAddress`: its
`origin`, and the two facts `reads` and `reach`
([`state`](../../docs/for-humans/protocol/transport-plugin/state.md#the-two-facts-of-a-web-address)).
Neither fact has a default, so a plugin cannot leave one out; say what is in
force, not what an option asked for. A transport address has no form yet: the
ticket that needs it adds it.

`Options::is_on` reads a flag that opens a transport wider: it is on for a
written `true` and for nothing else. `Options::port` reads a port.

## Running the provider's program

A transport never starts a process itself. There are three ways, each built on
the one before:

- **A run** is a program for as long as it lasts, such as a tunnel's agent.
  `Host::run` takes the command and how it is ended, `Interrupt`,
  `Terminate` or `AtOnce`, and gives a `Run` to know it by. Each line it prints comes as
  `Event::Printed`, from either stream, and after its last line comes
  `Event::Ended`, with its exit code or why it never started. `Host::end` asks
  it to end and kills it 3 seconds later ([how](#how-a-run-is-ended)). The program must be
  a full path. It gets no standard input, and a line past 65,536 bytes is cut.
- **`Question`** is a short run whose whole output is the answer, such as
  `tailscale status --json`. It counts as unanswered after 15 seconds.
- **`Finder`** finds the program and checks its version: the `program` option
  if it is set, or else each full path on `PATH` and then the provider's usual
  places. A `Program` says what is particular to one provider. When none will
  do, `Finder` gives the `Trouble` to report, `provider-missing` with what to
  do, and looks again every 60 seconds.

When the transport is dropped, the base ends every run left in the same way
and the plugin exits when all are gone.

### How a run is ended

| `Stopping` | Linux and macOS | Windows |
|---|---|---|
| `Interrupt` | SIGINT, and a kill after 3 seconds | Ctrl+Break, and a kill after 3 seconds |
| `Terminate` | SIGTERM, and a kill after 3 seconds | Ctrl+Break, and a kill after 3 seconds |
| `AtOnce` | SIGTERM, and a kill after 3 seconds | a kill at once |

Take `AtOnce` for a program that leaves nothing behind however it ends, as
`tailscale serve` does.

On Linux and macOS only the program itself gets the signal and the kill; what
it started is in the plugin's process group, which the host ends.

On Windows each run has a job, the Windows object that ends every process in
it when its last handle closes, inside the job the host made for the plugin.
So the kill ends what the program started too, and so does the program's own
end. Each run is also the head of a console process group of its own, and
Ctrl+Break goes to that group alone: not to another run, nor to the plugin,
whose hidden console they all share. A program there inherits its own three
streams and no other handle of the plugin's, and only an `.exe` is started: a
`program` option that names a script is refused, as no shell may read a
provider's arguments.

In a test, `tests/checks/served.rs` runs a transport on a clock the test
moves, with
[`climon2-provider-stand-in`](../climon2-provider-stand-in/README.md) as the
provider's program. No test may start a real one: name the stand-in, or
`checks::nowhere()`, in the `program` option of every role that looks for it.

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
