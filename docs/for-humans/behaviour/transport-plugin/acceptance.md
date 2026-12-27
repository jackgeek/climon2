# Transport plugin acceptance criteria

**Status: developer-confirmed specification for
[Define the automated acceptance criteria for transport plugins](https://github.com/jackgeek/climon2/issues/941),
not executed acceptance evidence.** No release contains transport plugins and
nothing here is implemented. The decisions were agreed on 2026-12-14; the
scenario rows are confirmed by the developer in the pull request that adds
this document.

This document says what automated evidence shows that transport plugins meet
the decisions recorded on
[Chart the transport plugin specification](https://github.com/jackgeek/climon2/issues/895).
It follows the
[monitor link acceptance criteria](../monitor-link/acceptance.md) and reuses
their evidence policy.

## Evidence policy

The [evidence policy](../monitor-link/acceptance.md#evidence-policy) of
monitor links applies unchanged, and with it the monitor's: stable scenario
IDs, cumulative layers, tests that fail when the promised behaviour is
absent, independently written expectations for the
[terminal oracle](../../../../GLOSSARY.md#testing), and test hooks that never
ship. The Contract, Monitor, Fault, Docs, Relay and Pair layers keep their
meaning. Transport plugins add two layers and two test tools.

| Layer | Required meaning |
|---|---|
| Host | The host's plugin code (the file check, the first exchange, deadlines, stopping, restarting and the hand-off to the redial rules) driven over in-memory pipes. The test supplies the clock, and the file facts where a row says so. No process is started. |
| Plugin | A packaged first-party plugin program, started by the host's real start code, with real pipes, a real file check and a real process group or job. Only its provider program is replaced, by a provider stand-in. |

What a user sees is proven where it is seen: the monitor's screen at the
Monitor layer, the relay's at Relay, and a hub monitor dialling through a
plugin's candidate to a paired relay at Pair.

Two test tools stand for everything that is not climon2. Both belong to the
Fault layer and neither is shipped.

- The [plugin stand-in](../../../../GLOSSARY.md#testing) is a transport
  plugin that is exact or carries one deliberate defect. It is the plugin of
  every Host, Monitor, Relay and Pair scenario here, every hostile plugin,
  and every broken plugin the conformance kit must fail.
- The [provider stand-in](../../../../GLOSSARY.md#testing) is a program named
  `tailscale`, `devtunnel`, `ngrok` or `ssh` that plays one scripted run of
  the real program (its output, exit codes and waits) and records how it was
  called and how it was stopped.

**No gate talks to a real provider.** The first-party plugins are proven
only against provider stand-ins. Real providers appear only in the
[manual checklist](#manual-checklist).

### Durations

Every duration the host owns is proven exactly at the Host layer, on the
clock the test supplies, as a pair of checks: one millisecond short of the
bound the host keeps waiting, and at the bound it acts. These are the
10 seconds for the `hello` reply and for the `start` acknowledgement, the
30 seconds for a `resolve` answer, the 5-second wait after `stop`, and the
restart delay that doubles from 1 to 60 seconds and resets after 60 seconds
up.

Every duration a first-party plugin owns is proven the same way in that
plugin's own Contract tests, with the plugin's logic given its clock: the
5-second polls, the 60-second rechecks, the plugin's own 1-to-60-second
backoff, the 60-second wait for a provider's ready line and the 3-second
wait before it kills a provider program.

A test never fails for being slow. Plugin-layer scenarios wait for the
effect itself and assert no real elapsed time. Where one must cross a wait
longer than 15 seconds it uses a clock hook built only into test builds, as
the monitor link scenarios do.

### Blanket checks

After every Plugin-layer scenario the harness makes three checks, whatever
the scenario was about:

- **Secrets.** It scans every log, every captured screen and every file in
  the climon2 home for each secret the run used: the ngrok authtoken, an SSH
  key's passphrase, and every answer given to a hidden `ask`.
- **Nothing left running.** No plugin, provider stand-in or helper process of
  the scenario is alive.
- **No window.** On Windows, no visible window appeared.

### Sources

Each scenario names the decisions it covers by a key and an item number, so
`W7-11` means items 7 to 11 of the wire format resolution. An amendment
posted under a resolution has no number and is cited as the key with
"amended". Every numbered item of every resolution below has at least one
scenario, except those listed under
[Decisions with no scenario](#decisions-with-no-scenario).

| Key | Resolution |
|---|---|
| F | [Choose the form of a transport plugin](https://github.com/jackgeek/climon2/issues/896) |
| I | [Define how a transport plugin is installed, selected and checked](https://github.com/jackgeek/climon2/issues/902) |
| T | [Define what a transport plugin does and is trusted with for the web monitor and for monitor links](https://github.com/jackgeek/climon2/issues/654) |
| O | [Define where a monitor link's plugin runs and who owns it](https://github.com/jackgeek/climon2/issues/900) |
| R | [Define how plugin candidate addresses join the redial rules](https://github.com/jackgeek/climon2/issues/901) |
| W | [Define the transport plugin wire format, versioning and lifecycle messages](https://github.com/jackgeek/climon2/issues/905) |
| D | [Define what monitors show about a transport plugin](https://github.com/jackgeek/climon2/issues/938) |
| OP | [Decide where transport plugin options live and which compatibility rules bind them](https://github.com/jackgeek/climon2/issues/977) |
| WN | [Define the Windows differences for transport plugins](https://github.com/jackgeek/climon2/issues/939) |
| SC | [Decide whether a Windows plugin may be a script run by a named interpreter](https://github.com/jackgeek/climon2/issues/979) |
| DOC | [Define the author documentation and conformance kit for transport plugins](https://github.com/jackgeek/climon2/issues/940) |
| TS | [Define what the Tailscale plugin does](https://github.com/jackgeek/climon2/issues/934) |
| DT | [Define what the dev tunnel plugin does](https://github.com/jackgeek/climon2/issues/937), the later of its two resolutions |
| NG | [Define what the ngrok plugin does](https://github.com/jackgeek/climon2/issues/935) |
| SSH | [Define what the SSH forward plugin does](https://github.com/jackgeek/climon2/issues/936) |
| AC | This ticket's own decisions, listed in its resolution |

The words the scenarios quote are fixed by those resolutions. A plugin is
**named** when the user's settings, a flag or a relay's record say to use it.
The **metadata file** is the small file beside a plugin that says which roles
and ends it supports. The **options file** is the user's own settings file
for one plugin. A **candidate** is an address a link-role plugin offers a hub
monitor to dial, and a **pass** is one redial attempt for one relay. A
**transport address** is a relay's address that only the same plugin on a hub
can turn into candidates. The messages are `hello`, `start`, `state`,
`resolve`, `release`, `ready`, `show`, `ask`, `prompt-done` and `stop`. A
**prompt** is a `show` or an `ask`. The seven state words are `Starting`,
`Sign-in needed`, `Up`, `Retrying`, `Failed`, `Not loaded` and `Restarting`.

### What runs where

Every scenario runs on x86-64 GNU/Linux, both macOS architectures and
Windows, except where its row or the [Windows](#windows) section says
otherwise. No climon2 source decides their outcome differently on macOS, so a
pull request runs them there only when its change affects macOS, and then the
Host layer and the Plugin layer
([Quality runners](../../quality-runners.md#the-transport-plugins-on-macos));
a push to `main` and release qualification always do. On Windows a pull request runs none of them either, since
the Windows switch ([#1663](https://github.com/jackgeek/climon2/issues/1663)):
the full Windows test job on a push to `main`, a tag and a release does. That covers the whole Host layer, the hostile catalogue, the
conformance kit's own tests, and every Plugin-layer scenario against provider
stand-ins. Release qualification records the Plugin-layer scenarios for all
four platforms.

A scenario whose Windows behaviour differs has a **Windows form** with the
same ID and a `-W` suffix, run there instead. Scenarios that exist only on
Windows are numbered `WPLG-nn`.

## Installing, selecting and checking

| ID | Setup and action | Required observable result | Decisions | Layers |
|---|---|---|---|---|
| PLG-01 | Name plugins whose names are 1 and 32 characters, 33 characters, start with a digit, hold an upper-case letter or a dot, and `none`. Put a file with a reserved name in the home's `plugins` folder, an extra `climon2-transport-x` file in the version folder, and a plugin of the named name on `PATH` and in the working directory. | Only a name of 1 to 32 characters of `a-z`, `0-9` and `-` that starts with a letter is looked up, and `none` is never a name. A reserved name is looked up only in the version folder and any other name only in the home's `plugins` folder. None of the misplaced files is ever started. The home's `plugins` folder is never created. | I1-3, OP25 | Host, Plugin |
| PLG-02 | Install a plugin and name nothing. Name it in `config.toml`, then override with `--transport <other>` and with `--transport none`. Have a relay's link invitation, a stored address and another plugin's messages each mention a plugin name. | An installed plugin never runs until named, and the four first-party plugins are off by default. The flag wins for that run. `--transport none` starts no plugin. Nothing but the user's setting, flag or relay record ever names a plugin. | I5-7, O1, O4, O11 | Contract, Monitor, Relay |
| PLG-03 | On Unix, make the plugin file, its metadata file and their folder in turn: missing, a directory, not executable, owned by another user, group-writable and world-writable. Make the plugin a symlink to a file that passes and to one that fails. Crash the plugin so that it restarts, having damaged the file in between. | Each failing case leaves the plugin `Not loaded` with the sentence for that case, and it is never started. A symlink is resolved and its target is checked. The check runs again before every start, the restart included. At the Host layer the test supplies each file's owner and mode; the mode, directory and symlink cases also run on real files. | I8, T23, D12, AC16 | Host, Plugin |
| PLG-04 | Give a plugin a metadata file that is missing, 16,385 bytes long, not valid TOML, or holds unknown keys. Name a plugin for the web role, the hub end and the relay end when its file lacks each. | A missing, oversized or unparsable file leaves the plugin `Not loaded`, never started. Unknown keys are ignored. A plugin named for a role or end its file lacks is never started, with `it has no web role` or its fellow. | D9-13, OP22, I amended | Host, Plugin |
| PLG-05 | With a plugin that is `Not loaded` for each reason, start the web monitor with hand-listed addresses, dial a relay whose stored address can be dialled, and run `c2 web` and `c2 monitor pair`. | The web monitor starts on loopback and serves its hand-listed addresses. The link dials the stored address. Each command prints `climon2: warning: transport <name> not loaded: <sentence>`, goes on, and exits as if no transport were named. A TUI shows a notice toast, never a failure toast. No other plugin is substituted and nothing is retried until the next start of that use. | I9, D4-6, T2 | Monitor, Pair, Plugin |
| PLG-06 | Start a plugin stand-in that reports its own arguments, environment and working directory. Put shell characters in the options and in a relay's label. | The plugin is run directly, with exactly one argument, `serve`. Its environment is the user's, unchanged, with no variable added. Its working directory is the climon2 home. Every variable value arrives in a message body. | I10, W43-45 | Plugin |
| PLG-07 | Run `c2 plugin list`, `c2 p l` and the JSON form with: all four first-party plugins, a good third-party plugin, one with no metadata file, a file with a reserved name and a file whose name fails the grammar. Name some in `config.toml` and in relay records. Give one an options file. | One row per reserved name and per file in the home's `plugins` folder, with `KIND`, what the metadata file says it supports, the check's result in the host's sentence, which uses name it, whether its options file exists, and its path. The reserved-name file and the misnamed file come last, as `reserved name, never run` and `not a plugin name`. No plugin is started. | I11, D47-49, OP27 | Contract |
| PLG-08 | Write `transport-<name>.toml`, start a host, edit the file, then crash the plugin so it restarts. Start a host with no file. Leave a `[transport.<name>]` table in `config.toml`. Start a host whose options file is 16,385 bytes, unreadable, not valid TOML, or holds a date, `nan`, `inf` or an integer beyond 2^53. | `start` carries the whole file as one JSON object, and an empty object when there is none. Every start and restart in one host process carries what the host read at its own start. The `config.toml` table is ignored. Each bad file leaves the plugin `Not loaded` with the `bad-options` sentence naming the file, and the plugin is not started. climon2 never creates or changes an options file. | OP1-8, OP11-14, W17 | Host, Plugin |
| PLG-09 | Run `c2 plugin options transport <name>` and `c2 p o t <name>` for a first-party plugin, for a third-party plugin with option tables, with a retired option and with control characters in a description. | It prints a header comment with the path to save at, then each option as its description in a comment and `# key = <default or example>`, retired options last. Control characters are stripped. It writes nothing and starts no plugin. | OP20, OP24-28 | Contract |

## The contract

A **protocol violation** is anything that makes the host kill a plugin at
once and treat it as crashed.

| ID | Setup and action | Required observable result | Decisions | Layers |
|---|---|---|---|---|
| WIRE-01 | Run the first exchange with an exact stand-in for each role and end. Then with stand-ins that pick a version the host did not offer, answer under another name, lack the wanted role or end, lack one their metadata file claims, offer more than their file claims, know no offered version, and stay silent. | The host's first message is `hello`, carrying its versions, the role, the end for a link, and its capabilities. An exact reply is accepted, and so is one that offers more than the file; the extra is never used. Every other stand-in is stopped and shown as `Not loaded`, a warning, and is not retried. The stand-in that knows no version answers `unsupported-version` and exits. Silence is given up on at 10 seconds on the test's clock. | W7-11, D4, D13 | Host |
| WIRE-02 | Have a stand-in send a line of exactly 65,536 bytes and one of 65,537; a CR before the LF; a raw byte below 0x20 inside a line; a byte-order mark; bytes that are not UTF-8; and a line that is not JSON. | The 65,536-byte line is accepted. Each other line is a protocol violation: the host kills the plugin, shows `Restarting` with `it broke the contract`, and restarts it under WIRE-12. The host itself never writes a CR. | W1-4, WN21-22 | Host |
| WIRE-03 | Have each side send messages with unknown fields, an unknown request and an unknown notification. Omit a required field. Use a capability the other side did not announce. | Unknown fields are ignored. An unknown request gets JSON-RPC "method not found" and an unknown notification is ignored. A missing required field is an error, never read as "any". The host never uses a capability the plugin did not announce in `hello`. | W12-16 | Host |
| WIRE-04 | Keep several requests outstanding in both directions and answer them out of order. Send a JSON-RPC batch. Use a string id. | Answers are matched by id in any order. A batch and a non-integer id are protocol violations. | W5-6 | Host |
| WIRE-05 | Send `start` in the web role, at the relay end and at the hub end. Have the stand-in acknowledge late, and bring its transport up minutes later. | `start` carries the port for the web role and the relay end, and only the options at the hub end. An acknowledgement missing at 10 seconds on the test's clock stops the plugin. After the acknowledgement the host sets no deadline and shows the state. | W17 | Host |
| WIRE-06 | Send each of the five states, a second `state` after the first, an `up` with 5 addresses, a `failed` and a `retrying` with and without an error code, and at the hub end an `up` carrying addresses. | Each notice replaces the last. Addresses beyond the fourth are dropped. `failed` and `retrying` show the code's sentence. At the hub end addresses in `state` are never used. | W18, W amended, T4 | Host |
| WIRE-07 | Send `resolve` for two relays, then `release`. Have the stand-in answer with 5 candidates, with `not-ready`, and at 30 seconds plus one millisecond. | Each relay is named by a short handle that differs per plugin process and is not derived from the relay's key. The host never has two `resolve` requests open for one relay, and sends none before `start` is acknowledged. Candidates beyond the fourth are dropped. A late answer is discarded and the path stays held until `release`. | W19-21, R8-9 | Host |
| WIRE-08 | Have a stand-in send a message before its `hello` reply; a `state`, a prompt and a `ready` before `start` is acknowledged; and a message after `stop`. | The first two are protocol violations. After `stop` the host reads nothing more and answers no open prompt. | W27-28, W30-31 | Host |
| WIRE-09 | Answer requests with each code of the closed list, with an unknown code, and with a message of 501 characters holding control characters. | The host acts only on the code and reads an unknown one as `internal`. The message is stripped of control characters, cut to 500 characters and shown in quotes after the host's own sentence for the code. | W32-34, D8 | Host, Monitor |
| WIRE-10 | Report a candidate with port 0, port 65536 and a 254-character host; a transport address with a space, with 256 characters and with a non-ASCII character; a web address that is `http`, has a path, has user information or holds a control character. | Each value is dropped and shown as `it reported an address climon2 cannot use`. It is not a protocol violation: the plugin keeps running and its good addresses stay. | W25-26, T5, T12, O2 | Host |
| WIRE-11 | Stop an exact stand-in, one that ignores `stop` but ends when stdin closes, and one that ignores both and has started a child. Kill a stand-in with no warning. | The host sends `stop`, closes stdin and waits. The stand-in that ignores both, and its child, are killed as a group at 5 seconds on the test's clock, and not a millisecond before. A kill without warning leaves nothing behind. | W22-23, O14 | Host, Plugin |
| WIRE-12 | Crash a stand-in repeatedly after a good start. Let it stay up 59.999 seconds, then 60, before the next crash. Refuse its file check or its version at a restart. | Restart delays are 1, 2, 4, 8, 16, 32, 60, 60 seconds on the test's clock. After 60 seconds up the next delay is 1 second; after 59.999 it is not. The state reads `Restarting` with `it exited unexpectedly`. The file check runs before each restart, and a failed check or refused version ends the restarts. | W24, T23, D7, I amended | Host |
| WIRE-13 | Have a stand-in write megabytes of text with escape sequences to stderr, and a stray line of text to stdout. | stderr reaches the host's log stripped of control characters and capped in size, and is never shown raw. The stray stdout line is a protocol violation. | W41-42 | Host, Plugin |
| WIRE-14 | Replay every [protocol transcript](#protocol-transcripts) of contract version 1 against the host, and the plugin side of each against the Python example plugin. | The host emits the recorded bytes exactly, and so does the example. | W16, AC11 | Host, Plugin |
| WIRE-15 | End a host that runs a plugin stand-in and its child: by a normal exit, by a signal, and by a kill that cannot be caught. Use a stand-in that obeys stdin closing and one that ignores it. | The obedient stand-in sees end-of-file, stops its child and exits, every time. On Linux and Windows the stand-in that ignores stdin and its child are also gone after the uncatchable kill. On macOS that last case is a known limit and is not asserted. | O14, F4 | Plugin |

## Prompts

| ID | Setup and action | Required observable result | Decisions | Layers |
|---|---|---|---|---|
| PRM-01 | Send a `show` with text, an `https` URL and a code, and an `ask` plain and hidden. Dismiss, answer and cancel each. Send a second prompt while one is open. Withdraw an open prompt with `prompt-done`. Leave a prompt open for hours on the test's clock. | `show` returns when dismissed and `ask` returns one line. Backing out answers `cancelled`. The second prompt gets an error. `prompt-done` removes the open prompt. No prompt ever times out. | W35-40, T15 | Host |
| PRM-02 | In the TUI monitor, type into a session while a link plugin sends an `ask`. Open the links dialog, highlight the relay and press `S`. Press Escape in the prompt. | Every keystroke reaches the session and none reaches the prompt. A notice toast says `transport <name>: sign-in needed`. "Answer transport prompt" is available only while that plugin has a prompt waiting, and opens it. The box opens with `From the transport plugin <name>, not from climon2:`, and hidden input shows one `•` per character. Escape answers `cancelled`. | D15-16, D19-20, O10, T16-17 | Monitor |
| PRM-03 | On the relay dashboard, have the relay's plugin send a prompt while the user reads the screen. Press `i`. Run the relay with no terminal. | An event line appears and the key bar gains `i Sign in`; nothing opens by itself. `i` opens a box titled ` transport <name> `. With no terminal the prompt is answered `unsupported`, the state says to run the relay in a terminal once, and the relay keeps serving its hand-typed address. | D17, O13 | Relay |
| PRM-04 | Run `c2 web` and `c2 monitor pair` in a terminal with plugins that prompt; have two plugins of `c2 web` prompt at once. Run `c2 web` with no terminal. | A prompt prints at once, drawn as in the TUI, with the address on its own line. Two prompts print one at a time in arrival order. Enter sends or dismisses, Escape cancels and Ctrl+C stops the command. With no terminal every prompt is answered `unsupported` and the state reads `sign-in needed: run c2 web in a terminal once`. | D18, D20, D41, O9 | Contract, Pair |
| PRM-05 | With a web view open, have the web plugin and a link plugin each send a prompt carrying a recognisable text, address and code. | No web view receives the text, the address or the code, in its page or in anything sent to it. Each shows a notice toast `transport <name>: sign-in needed on <machine>`, the transport line says to answer in the terminal running `c2 web`, and "Answer transport prompt" is listed unavailable with `Answer it on the serving machine`. | D42, T17 | Monitor, Fault |
| PRM-06 | Answer a hidden and a plain `ask` with recognisable text while two plugins run. Send a `show` with an address. | The answer reaches only the plugin that asked. It is in no log and no file. Every prompt is labelled with its plugin's name. climon2 opens no browser and draws no QR code for a plugin's address. | T16, D21 | Host, Monitor |

## Web role

| ID | Setup and action | Required observable result | Decisions | Layers |
|---|---|---|---|---|
| WEB-01 | Start the web monitor with a web-role stand-in that reports a valid address. Send requests whose `Host` is that address, a hand-listed address and an unlisted one. Stop and start the web monitor without the plugin. | The plugin is given the loopback port and nothing else of the web monitor. The reported address joins the `Host` allowlist for that run only, is never written to `config.toml`, and is gone at the next run. Hand-listed addresses are unaffected. | T3, T5 | Monitor |
| WEB-02 | With a browser connected through a reported address, have the stand-in report `retrying`, then `up` with the same address; then withdraw the address, report `failed`, and exit. | While `retrying` the address stays allowed and the browser reconnects with no new pairing. When the address is withdrawn, or the plugin fails or exits, the address leaves the allowlist and connections that came through it are closed. The web monitor stays up on loopback and hand-listed addresses, and stored pairings stay. | T4, T6 | Monitor |
| WEB-03 | Run `c2 web pair` with a hand-listed address, a reported one, and a plugin that is not up. | A reported address is offered exactly as a hand-listed one, QR code included, and carries the short forms of its two reading facts on one line. The plugin that is not up is a warning line and does not stop the command. | T7, D40 | Contract |
| WEB-04 | Have the stand-in report each value of the two reading facts, omit them, send unknown values, and give a provider name of 60 characters with control characters. | The web monitor writes the fixed sentence for each value. A missing or unknown value gets the worst sentence of its fact: readable and changeable by a third party, and open to anyone. The provider's name is cut to 40 printable characters. | T8, D34-35 | Host, Monitor |
| WEB-05 | Run `c2 web` with a stand-in that is slow to come up, changes address, and withdraws one. Run `c2 web status` and its JSON form. | Loopback and hand-listed addresses print at once, never waiting for the plugin. Each change prints one line of `transport <name>: <state>`; a new `up` reprints the address block with its two sentences; a withdrawn address prints `withdrawn`. Status shows `transport: <name>, <state>` and each address with its facts. | D1-3, D36-39 | Contract |
| WEB-06 | Send requests through a reported address carrying `Tailscale-User-Login` and other identity headers, with and without a paired browser's credential. Send one whose `Host` was rewritten to loopback. | An identity header changes nothing: an unpaired browser gets the pairing page and nothing else. The rewritten `Host` fails the web monitor's own check. Nothing about a single connection is shown or logged. | T9-10 | Monitor, Fault |
| WEB-07 | For each first-party plugin with a web role, and its provider stand-in: let the web monitor exit normally, and kill it outright. | In both cases the provider stand-in's record shows it was stopped, so nothing forwards to the web monitor's port. For `devtunnel` the record shows no delete: the tunnel and its address remain. On macOS the kill case holds because the first-party plugins obey stdin closing. | [#1014](https://github.com/jackgeek/climon2/issues/1014), O14, DT12, AC8 | Plugin |

## Link role

| ID | Setup and action | Required observable result | Decisions | Layers |
|---|---|---|---|---|
| TLK-01 | Dial a relay through a hub-end stand-in that records everything it is sent. | It receives the relay's stored address, the user's label for it, a handle and its own options. It never receives the relay's public key, a link identifier, the PIN, an invitation or any link traffic. | T11, T14, F3, W20 | Host, Pair |
| TLK-02 | Dial a relay whose record names a transport when the stand-in returns candidates; returns none; answers `not-ready`; is `Not loaded`; has crashed. Repeat with a stored address that is a transport address, and with host names that hold an underscore or end with a dot. | With candidates the hub dials only those. With none contributed it dials the stored address when that is a host and port, whatever name a resolver may know. A transport address is never dialled directly. | R1-3 | Host, Pair |
| TLK-03 | Return three candidates of which the second leads to the paired relay, the first refuses and the third would also work. Return one that accepts the connection and never speaks. | Candidates are tried one at a time in the plugin's order, never raced. The first to complete the pinned-key handshake wins and the third is never dialled. Each candidate gets its own 10-second connect bound and 30-second handshake deadline on the test's clock. | R4-6, R amended | Host, Pair |
| TLK-04 | Fail two passes in a row with a stand-in that counts its `resolve` requests and changes its answer. Answer one pass at 30 seconds plus a millisecond. | The plugin is asked afresh at every pass and no candidate is reused. The late answer is discarded and the pass goes on as if nothing were contributed. | R7-9 | Host |
| TLK-05 | Make every candidate of a pass fail without an authenticated answer (refused, timed out, wrong key, garbage). In another pass make the first candidate reach the relay, which answers busy. | Each unauthenticated failure moves to the next candidate, and the whole pass counts once on the ordinary per-relay backoff. The relay's authenticated answer ends the pass at once, sets the slow pace, and no further candidate is dialled. | R10-13 | Host, Pair, Fault |
| TLK-06 | While a relay waits on ordinary backoff, have its plugin send `ready` once, then a hundred times. Send it while a dial that then fails is under way. Send `ready` while linked and while on the slow pace. Have another plugin send it. | `ready` starts a pass at once, and the backoff is not reset. A skipped wait still counts to its end: until it would have ended, no `ready` skips another, even if a new wait has begun. A `ready` sent during the dial skips the wait after it. `ready` does nothing while linked or on the slow pace, and never affects a relay that uses another plugin. | R14-15 | Host |
| TLK-07 | Link through the second of three candidates, drop the link, and redial. Read the link store. | The next pass asks again and follows the plugin's order. The stored address is unchanged, and nothing about the candidate is stored. While linked, the transport line ends `linked through <host>:<port>`, or `linked through the stored address`, and loses it when the link ends. | R16-17, D24 | Host, Monitor, Pair |
| TLK-08 | Give a relay a transport address and a plugin that is not installed. Install the plugin; separately, fix a failed permission and press Reconnect. | No dial is made. The relay's state is `No transport`, with `needs transport <name>: not installed; checking again every minute`, worded the same in the selector's status strip. The file is rechecked at 60 seconds on the test's clock and at dial-now, and the link returns with no monitor restart. | R18-19, D25 | Host, Monitor |
| TLK-09 | In one home run two monitors with three relays, two of them naming the same plugin. Disconnect, forget and edit relays to another transport. Exit a monitor. | Each monitor process starts its own plugin process, one per plugin name, when its first link thread needing it begins dialling. A relay's path is held while its link thread lives, the time linked included, and `release` is sent when the relay is disconnected, forgotten or moved to another transport. The plugin is stopped when no relay of that monitor uses it and when the monitor exits. | O5, O7 | Host, Pair |
| TLK-10 | While linked through a plugin's candidate, have the plugin report `failed`, break the contract, crash and restart. | The link stays up through all of it and ends only by its own keepalive rules. The restarted plugin is asked again only at the next redial. | O8 | Pair, Fault |
| TLK-11 | Run `c2 monitor pair --transport <name>` with a plugin that prompts, with one that cannot load and a dialable address, and with one that cannot load and a transport address. | The command starts the plugin for its dial, prompts in its own terminal and stops the plugin on exit. A plugin that cannot load is a warning: the dialable address is still dialled, and the transport address pairs nothing. | O9, D32 | Pair |
| TLK-12 | Start a relay with `transport` set, on a chosen port and on port 0. Use a relay-end stand-in with a hub end, and one without. Restart the relay for an upgrade. | The plugin starts after the listener is bound and is given the actual port; `--listen` is unchanged. The reported address appears in the detail row, the events pane and the invitation box as `Address <address> (a hint)`. The invitation box shows `Transport <name>` only for the plugin with a hub end. The status bar's word and colour never change for a plugin. The plugin stops with the relay and restarts with it. | O11-12, T13, D33, D43, NG39 | Relay |
| TLK-13 | Have a relay's plugin report a transport address. Pair a hub with it using the same plugin, and a hub without that plugin. Change what the plugin resolves it to. Edit a relay's stored address. | The hub checks only the form of a transport address and hands it to the plugin. A hub without the plugin shows that the address needs that transport and does not dial. When the candidates move, or the stored address is edited, the link returns with no new pairing. Nothing new crosses the link. | O2-3 | Pair |
| TLK-14 | Open the pairing and edit forms with plugins that are installed, hidden for lacking a hub end, and unable to load. Step the chooser with keys and clicks. Edit a relay whose stored transport cannot load. Run `c2 monitor list` and its JSON form. | The `Transport` field is a chooser: `none` first, then names in the order of `c2 plugin list`, with no plugin started. A plugin with no hub end is hidden; one that cannot load is dimmed with its reason and cannot be chosen. The pairing form starts on `none`. The edit form opens on the stored name even when it cannot load, and keeps it unless moved. The relay's record holds the name and every monitor of the home sees it. The list gains `TRANSPORT`, and its JSON `transport`, `transport_state`, `transport_why` and `linked_through`. | O4, D22-23, D26-31, D44-46 | Monitor |
| TLK-15 | Drive a link plugin through every state while the hub monitor shows a session. | A notice toast is raised only when a prompt starts waiting, when the plugin becomes `Not loaded` or `Failed`, and when a relay enters `No transport`. `Starting`, `Up`, `Retrying` and `Restarting` show only in the links dialog. The status drawer's links slot does not change. | D50-51 | Monitor |

## What stays with the host

Each row uses a plugin stand-in that claims the opposite of the rule.

| ID | Setup and action | Required observable result | Decisions | Layers |
|---|---|---|---|---|
| HOST-01 | A web-role stand-in reports an identity for the connection, an "already paired" field and an address. Open the address in an unpaired browser. | The browser gets the pairing page. Pairing, the credential, per-browser sessions, attempt limits and revocation work exactly as with no plugin. | T10, T19 | Monitor, Fault |
| HOST-02 | The stand-in reports loopback, a hand-listed address and another site's origin as its own, and asks in unknown fields for another port and bind address. | Only a well-formed `https` origin joins the allowlist, for the run. The web monitor's bind address, its port and its `Origin` check do not change. | T5, T19 | Monitor, Fault |
| HOST-03 | A hub-end stand-in returns a candidate that leads to a link peer stand-in holding the wrong key, and claims in unknown fields that the relay is verified. | The pinned-key handshake refuses it. Nothing is pinned or stored, and the pass moves on. | T14, T19, R12 | Pair, Fault |
| HOST-04 | A stand-in returns candidates that never answer, sends `ready` in a flood and reports addresses that change every second. | The dial bounds, the per-pass backoff and the slow pace are those of the redial rules. No dial storm happens. | T19, R15 | Host, Fault |
| HOST-05 | A stand-in for one role sends the other role's messages, and names another plugin to start. | The other role's messages are refused or ignored as the growth rules say. No other plugin is started. | T2, I5 | Host, Fault |

## Hostile plugin

This is a fixed catalogue of named deterministic cases. Each case is one
plugin stand-in with one defect. Coverage-guided fuzzing is not a gate.

| ID | Setup and action | Required observable result | Decisions | Layers |
|---|---|---|---|---|
| HST-01 | Run every malformed-value case of WIRE-10 while a session is controlled and a link is up. | Each value is dropped and shown as a plugin error. The session, the link, the web monitor and the plugin's other addresses are untouched. | T22, W26 | Monitor, Pair, Fault |
| HST-02 | Run every framing case of WIRE-02 and the ordering cases of WIRE-08 the same way. | The plugin is killed and restarted with backoff. Nothing else changes, and hand-typed addresses keep working. | T22, W4, W31 | Monitor, Pair, Fault |
| HST-03 | Put terminal escape sequences, newlines and bidirectional control characters in an error message, a prompt's text, a provider's name, a state's message, stderr and the descriptions of a metadata file. | Each reaches the screen, the logs and `c2 plugin list` as inert text, checked with the terminal oracle. The plugin's words always sit in quotes after the host's own sentence. | T22, W34, W42, D8, D35 | Monitor, Relay, Fault |
| HST-04 | Never answer `hello`; never acknowledge `start`; never answer `resolve`; ignore `stop` and stdin closing. | Each is given up on at its deadline on the test's clock, and the last ends in a kill of the group. The host stays responsive throughout. | W11, W17, W19, W22 | Host, Fault |
| HST-05 | Open a prompt every few milliseconds; send a second while one is open; send thousands of `state` notices and megabytes of valid messages. | No prompt opens by itself or takes a keystroke. The second prompt gets an error. Only the last state is kept, and the host's memory stays bounded. | D15, W18, W38 | Host, Monitor, Fault |
| HST-06 | Crash at once after every start. | The restart delays of WIRE-12 hold. A linked relay stays linked and other plugins are unaffected. | W24, O8 | Host, Pair, Fault |
| HST-07 | Feed arbitrary bytes to the host's line decoder in one seeded, bounded property test in the ordinary test run. | The decoder never panics, never reads past a line, and accepts or rejects every input within the framing rules. | W1-4 | Host |

## Run outside climon2

Each row runs on all four first-party plugins.

| ID | Setup and action | Required observable result | Decisions | Layers |
|---|---|---|---|---|
| OUT-01 | Start the plugin by hand with no argument, with another argument, with `serve` and a terminal on stdin, and with `serve` and stdin closed at once. Inspect the installed files. | Without `serve` it prints one line saying it is a climon2 transport plugin, and exits. In no case does it start a provider program or print a stored secret. No installed file is setuid or set to run as another account. | T24, W43 | Plugin |
| OUT-02 | Run each plugin through a full scripted session in each role it has, listing the sockets and pipes it and its children hold. | The plugin listens on nothing for control. The only listeners are the forwards its decision names, on loopback. The `ngrok` provider stand-in was started with its local interface off. The only named pipe is the SSH plugin's ask-pass pipe on Windows. | T25, NG29 | Plugin |
| OUT-03 | Run the SSH plugin's ask-pass helper alone: with no environment variable, with a made-up channel name, and with a channel whose question was already answered. | It prints nothing and exits with a failure each time. It never reads the credential store. | T26, SSH amended | Plugin |

## First-party plugins

Every row runs at the Plugin layer against a provider stand-in. The plugin's
own timers are proven in its Contract tests, as [Durations](#durations) says.

### All four

| ID | Setup and action | Required observable result | Decisions | Layers |
|---|---|---|---|---|
| FP-01 | Read each shipped metadata file and each plugin's `hello` reply. Name `ssh` for the web role and `ngrok` for a hub. | The files hold exactly the agreed roles and ends, and each `hello` agrees with its file. `ssh` for the web role and `ngrok` at the hub end are `Not loaded` and never started, and the hub's chooser never offers `ngrok`. | D14, F2, NG1-2, SSH1-2, TS1, DT1 | Contract, Plugin |
| FP-02 | Compare each plugin's list of options in its source with its metadata file's tables and with the output of `c2 plugin options transport <name>`. Send each plugin a `start` for every declared option, and one with an undeclared key. | The three agree. Every declared option is accepted, and the undeclared key is answered `bad-options` naming the key, before any `state`. The test fails when a plugin accepts an option its metadata file lacks. | OP15, OP19, OP23, DOC11 | Contract, Plugin |
| FP-03 | Compare each plugin's options with a list, kept in the tests, of every option it has ever shipped, with its type. | The test fails when an option is missing, renamed or retyped. A retired option is still accepted. An option that narrows access is never accepted and ignored. | OP16-18, AC13 | Contract |
| FP-04 | Start each plugin with its provider program absent, not runnable and one version too old. Then make a good one appear. | The state is `retrying` with `provider-missing` and a one-line message of at most 500 characters that names the problem, gives one install or upgrade step for the platform, names the `program` option, and never tells the user to pipe a script into a shell. `resolve` answers `not-ready` meanwhile. At the next 60-second check on the plugin's clock the transport comes up with no restart. | W amended, DT40-41, NG38, TS amended, SSH amended | Contract, Plugin |
| FP-05 | Put provider stand-ins on `PATH`, in the working directory and at a path given as `program`. | Each plugin finds its program on `PATH` or at `program`, never in the working directory, and never installs or updates one. The Tailscale plugin also looks in the macOS app's own location. | DT2, NG3, TS23, SSH27 | Plugin |
| FP-06 | Start each plugin with an empty options file. | The provider stand-in's record shows the most private mode: tailnet-only serve, a tunnel with no access entries, a forward on loopback. `ngrok` does not start at all. The reading facts reported are the mode in force. | T20, T8 | Plugin |
| FP-07 | Run two instances of each plugin for one home at once, and complete a sign-in in one while the other waits. | Neither assumes a fixed local port or takes a home-wide lock. The waiting instance notices the sign-in and sends `prompt-done`. | O6, O10 | Plugin |
| FP-08 | After every scenario in this section, list every file in the climon2 home and the plugin's temporary folder. | No provider credential is in the climon2 home or any plain file. A plugin's temporary files are gone after stop. | T18, T amended, DT11, NG32 | Plugin |
| FP-09 | Run the workspace test that reads `cargo metadata`, extended for the four plugin crates. Run its checker against a sample crate that breaks the rule. | The test fails when a first-party plugin crate depends on any climon2 host crate. The sample is rejected. The plugins send no message the contract does not define, which WIRE-14's transcripts and the conformance kit show. | F2, DOC8, AC14 | Contract |
| FP-10 | Run `c2 plugin check transport <name> --no-deadlines` on each first-party plugin and on the Python example plugin. | Every check passes or is `skipped` for a deadline, on every platform. | DOC15, SC31 | Plugin |

### Tailscale

| ID | Setup and action | Required observable result | Decisions | Layers |
|---|---|---|---|---|
| TS-01 | Web role, with defaults, with `https_port`, and with `funnel = true`. | The stand-in was run as a foreground `tailscale serve` with HTTPS on 443, or the chosen port, pointed at `http://127.0.0.1:<port>`, never with `--bg`; with `funnel` it was `tailscale funnel`. The address comes from the machine's DNS name in the status JSON, not from the command's text. The facts are "your devices only", and "gated" for serve or "open to anyone" for Funnel. | TS3-9 | Plugin |
| TS-02 | Relay end, with the relay on loopback, on a tailnet address and on the wildcard address. Set `funnel = true`. | On loopback a foreground TCP serve forwards the same port number. Otherwise nothing is started. Either way the plugin reports a dialable address, the machine's tailnet name and the port. `funnel` changes nothing here. | TS8, TS10-13 | Plugin |
| TS-03 | Hub end: resolve a stored address whose host is a tailnet machine, with MagicDNS off, and one that is not a tailnet machine. Resolve while Tailscale is stopped, then start it. | The machine's tailnet addresses come back with the stored port, IPv4 before IPv6. The other host comes back unchanged as the only candidate. While not running the answer is `not-ready`, and `ready` follows when Tailscale runs. The hub end starts no provider program that forwards anything. | TS2, TS14-16 | Plugin |
| TS-04 | Script the status JSON through running, needs login, an expired key, waiting for approval, stopped and not answering. Complete the login. Have the daemon refuse for lack of permission. | The states are `up`, `sign-in-needed` (three times, the third with a message), and `retrying` (twice). On needs-login the plugin runs `tailscale login` and passes the URL through `show`, then sends `prompt-done`. The permission message names `sudo tailscale login`. The stand-in's record never shows `up` or `down`. The plugin never sends `not-signed-in`. | TS17-22, TS amended | Plugin |
| TS-05 | Web role with no HTTPS certificate names in the status JSON; then add one. Dismiss the prompt. Repeat at the relay end. | The plugin sends a `show` with the certificates page and never starts `serve --https` meanwhile. When a name appears it sends `prompt-done` and starts serve. After a dismissal it reports `retrying` with the same sentence and keeps polling. The relay end never prompts. | TS amended | Plugin |
| TS-06 | Play a stand-in older than 1.104.2; one that refuses the serve configuration; one whose tailnet forbids Funnel; and a second serve on a taken port. Send an unknown option and a bad `https_port`. | Too old is FP-04's case. The refusals are `provider-error`, the first naming `sudo tailscale set --operator=$USER`. The options are `bad-options`. | TS24-25 | Plugin |

### Dev tunnels

| ID | Setup and action | Required observable result | Decisions | Layers |
|---|---|---|---|---|
| DT-01 | Start signed out; complete the device-code login; cancel the prompt; answer `unsupported`; sign in from another instance; set `account = "github"`; return exit code 3 mid-run. | The state is `sign-in-needed`. The plugin runs `devtunnel user login -d`, with `-g` for GitHub, and passes the URL and code in one `show`. After a cancel or `unsupported` it stays in the state and keeps polling without prompting again. A login that appears brings `prompt-done`. Exit code 3 returns it to `sign-in-needed` with one more prompt. It never sends `not-signed-in`. | DT5-11, DT39 | Plugin |
| DT-02 | Start the web role with no tunnel on the account, with the plugin's own tunnel there, with another machine's tunnel there, and with `label` set, valid and invalid. | The tunnel is looked for with `--all-labels` and both labels, `climon2-web` and `climon2-at-<machine or label>`, and created only when missing. Another machine's tunnel is never used. A bad `label` is `bad-options`. The plugin keeps no local state. | DT12, DT31-33 | Plugin |
| DT-03 | Start the web role with and without `allow_anonymous`, against a tunnel that already carries an anonymous entry and one that does not. Have `show --json` disagree with what was asked. | The access entries are made to match the option at every start, an entry added by hand included, then read back. The facts reported are "Microsoft" and what `show` returned, not what the option asked. | DT13-15, DT18 | Plugin |
| DT-04 | Start the web role; have `show --json` confirm the two header settings, then not confirm them. | The header settings are made on the port, not passed to `devtunnel host`. `up` is reported only after both are confirmed; otherwise the state is `failed` with `provider-error`, never `up`. The one address is the port's `https` address as reported, never the inspect address. | DT16-17, T9 | Plugin |
| DT-05 | Relay end: start with no tunnel, with one whose port differs from the relay's, and with `allow_anonymous = true`. | A private tunnel with exactly one port is hosted, and a differing port is replaced. The reported address is a transport address that is the bare tunnel ID. No header setting is made, and the tunnel has no anonymous entry. | DT20-22, DT29-30 | Plugin |
| DT-06 | Hub end: resolve a good transport address, one that fails the tunnel ID grammar, and one that begins with a hyphen. Change the forwarding port mid-run. Print no listening line. Release. Resolve a tunnel that is not found. | One `devtunnel connect` runs per relay from the first `resolve` until `release`. A bad address is the `resolve` error `unsupported` and never reaches a command line. The candidate is `127.0.0.1` with the port of the newest forwarding line, and `ready` follows each such line. A connect with no listener is killed and restarted. Not found is `provider-error`; connecting is `not-ready`. The state is `up` once the program is present and the user signed in. | DT23-28 | Plugin |
| DT-07 | Have `host` print its ready line, report the relay connection lost, exit, print nothing for 60 seconds on the plugin's clock, and be displaced by another host. Make the service unreachable for an hour on that clock. | The states follow: `up`, `retrying`, a restart after a delay doubling from 1 to 60 seconds with sign-in checked first, `retrying` with `provider-error` saying the version may be too new, and `failed` naming the `label` option. Network trouble never ends in `failed`. | DT34-37, DT amended (the error table) | Contract, Plugin |
| DT-08 | Stop the plugin, and close its stdin without `stop`, while `host` and `connect` run. Use a stand-in that ignores the signal. | Each child gets SIGINT; the one that ignores it is killed with its process tree at 3 seconds on the plugin's clock. The stand-in's record shows no delete of the tunnel. | DT38 | Plugin |
| DT-09 | Send unknown options, a wrong type and a bad value. Play a stand-in older than 1.0.2214. | `bad-options`; and FP-04's case. | DT3-4 | Plugin |

### ngrok

| ID | Setup and action | Required observable result | Decisions | Layers |
|---|---|---|---|---|
| NG-01 | Start with no authtoken, a malformed one and a revoked one. Paste a token. Cancel. Answer `unsupported`. Save a token from another instance while the prompt is open. Set `NGROK_AUTHTOKEN`. | The state is `sign-in-needed`. One hidden `ask` names the dashboard page, and the answer is saved by `ngrok config add-authtoken`. After a cancel or `unsupported` it does not ask again and its message names that command. A malformed or revoked token gets one fresh prompt saying which. A start that succeeds brings `prompt-done`. The environment variable works. It never sends `not-signed-in`. | NG8-14, NG37 | Plugin |
| NG-02 | Start the web role with neither `allow_emails` nor `public`, with each, and with both. Start the relay end with and without `public`. | With neither, `bad-options` naming both, and the stand-in is never run. With `allow_emails` the policy file runs the OAuth action with Google and denies every address not listed, and the facts say "gated". With only `public` they say "open to anyone". With both the web role stays gated. The relay end starts only with `public = true`. | NG15-18, NG20, NG amended | Plugin |
| NG-03 | Send each of the five options with good and bad values; an email address holding a quote and one holding a backslash; and the keys `oauth_provider`, `authtoken` and `config`. | A bad value and each of the three unknown keys are `bad-options`. Nothing unchecked reaches a command line or the policy file. | NG5-7, NG amended | Plugin |
| NG-04 | Web role with and without `domain`. | One `ngrok http 127.0.0.1:<port>` with `--inspect=false`, and `--url https://<domain>` when set. The one address is the `https` origin of the `started tunnel` log line. Facts name "ngrok". | NG21-23 | Plugin |
| NG-05 | Relay end with and without `tcp_address`. | One `ngrok tcp 127.0.0.1:<port>`, with `--url tcp://<host:port>` when set. The reported address is the host and port of the log line's `tcp://` URL, a dialable address and not a transport address. | NG24-26 | Plugin |
| NG-06 | Inspect how the stand-in was started, with and without a default `ngrok.yml` of the user's. | One child per plugin process, with `--log stdout --log-format json`. The user's file is merged first and the plugin's own second, forcing `web_addr: false`. The generated files are in a private temporary folder. The target is `127.0.0.1`, never `localhost`, and neither pooling nor PROXY protocol is enabled. | NG28-32, NG35 | Plugin |
| NG-07 | Play the log lines for a start, a lost session, a recovered session, and an exit. Make the network unreachable for an hour on the plugin's clock. | `starting`, `up` with the address, `retrying` with the address kept, `up` again, and `retrying` with a restart after 1 second doubling to 60. The plugin never reports `failed`. | NG33-34 | Contract, Plugin |
| NG-08 | Play `ERR_NGROK_121`, `8013`, `108`, `2263`, `9017`, an address in use, no `started tunnel` line for 60 seconds on the plugin's clock, and a `url` of the wrong shape. | `121` is `provider-missing`, as FP-04. The others are `retrying` with `provider-error`, ngrok's first line and its code; the last two kill the child and say the version may be too new. | NG4, NG36 (the error table) | Contract, Plugin |
| NG-09 | Stop the plugin, and close its stdin without `stop`. Use a stand-in that ignores the signal. | The child gets SIGTERM; the one that ignores it is killed with its tree at 3 seconds on the plugin's clock. | NG36 | Plugin |

### SSH forward

| ID | Setup and action | Required observable result | Decisions | Layers |
|---|---|---|---|---|
| SSH-01 | Resolve stored addresses `buildbox:7222`, `me@buildbox`, an alias, one beginning with a hyphen and one holding shell characters. | The destination is checked against a strict character set and passed after `--`. The port defaults to 7222. A bad destination or port is `bad-options` and never reaches a command line. The plugin passes no jump host, identity file or SSH port of its own. | SSH3-7 | Plugin |
| SSH-02 | Resolve two relays. Read how the stand-in was run. Delay its listening. Kill it. Release. | One `ssh -N` child per relay from the first `resolve` until `release`, with no control master, forwarding a free loopback port the plugin picked to `127.0.0.1:<port>`, with a 10-second connect timeout, exit on forward failure and a 15-second keepalive counted 3 times. The answer is `not-ready` until `ssh` listens, then `ready` follows; the plugin opens no connection through the forward to find out. A dead child is restarted at the next `resolve`. | SSH8-12 | Plugin |
| SSH-03 | Have the stand-in ask for a key's passphrase and about an unknown host key, with the exact texts recorded from each platform's `ssh`. Have it report a changed host key. Answer `unsupported`. | The passphrase is a hidden `ask`; the host key is a plain `ask` showing the fingerprint. Each answer goes only to that `ssh` child. A changed host key is never asked about: it is `provider-error` with `ssh`'s warning. Where the host cannot prompt, the `resolve` error is `not-signed-in`, with a message to run `ssh <destination>` once or load the key into the agent. | SSH13-15 | Plugin |
| SSH-04 | Read how the stand-in was run. Have it ask for a password and for a one-time code. | Only public-key authentication is offered. Both questions fail the `resolve` as `not-signed-in`, with a message to set up a key. Neither is ever shown as a prompt or saved. | SSH amended | Plugin |
| SSH-05 | With an agent stand-in running, type a passphrase. With none, type one and connect again. Have `ssh` reject a stored passphrase. Set `remember = false`. Run with no credential store. | With an agent, `ssh` is told to add keys to it and the plugin stores nothing. With none, the passphrase goes to the operating system's credential store, keyed by the key file and labelled, only after the connection authenticated, and the next connection asks nothing. A rejected stored passphrase is deleted and asked for again. `remember = false` and no store mean asking every time. Nothing is ever written to a file. | SSH16-23, SSH amended, T amended | Plugin |
| SSH-06 | Start with a usable `ssh`, with none, and with one older than 8.4. Fail one relay's forward with an arbitrary error. | The state is `up` whenever a usable `ssh` is found; otherwise FP-04's case. One relay's trouble shows only in its `resolve` answer, `provider-error` with `ssh`'s last line. An accepted host key is left to `ssh`'s own known-hosts file. | SSH24-27 | Plugin |

## The conformance kit

The **conformance kit** is the shipped command
`c2 plugin check transport <name>`, which plays the host against an installed
plugin using the host's own code.

| ID | Setup and action | Required observable result | Decisions | Layers |
|---|---|---|---|---|
| KIT-01 | Run the default run against one broken plugin stand-in per check: each file fault, a plugin that runs without `serve`, each `hello` fault, each framing fault, each growth-rule fault, a `start` that accepts an unknown key or sends `state` first, a plugin that outlives a closed stdin, and one that leaves a child behind. | The kit reports `FAILED` on exactly the check that stand-in breaks, with what was expected and what was seen, and exits non-zero. | DOC10-11, DOC13 | Contract, Fault |
| KIT-02 | Run the default run against the exact stand-in, for each role and end its metadata file declares. | Every line is `ok`. The run starts no provider, changes nothing, lists the author rules no program can check, and exits 0. `c2 p c t <name>` is the same command. | DOC10-11, DOC13 | Contract |
| KIT-03 | Run with `--no-deadlines` against a stand-in that answers late. Run the kit's deadline checks on a clock the test moves. | With the flag the kit waits and marks the deadline checks `skipped`. On the moved clock the 10-second and 5-second limits fail a plugin at the bound and pass it a millisecond before. | DOC14 | Contract |
| KIT-04 | Run `--live` against the exact stand-in with an options file, for each role, and for the hub end with an address on the command line. Press Ctrl+C. | It sends a real `start`, shows each prompt in the terminal, prints every state and address, checks their shapes and order, resolves the given address, and stops the plugin on Ctrl+C. | DOC12 | Contract |

## Documentation

| ID | Setup and action | Required observable result | Decisions | Layers |
|---|---|---|---|---|
| DOCS-01 | Compare the rows of `docs/for-humans/guide/transports/README.md` that a program can know (roles, ends, option names, required program version) with each first-party plugin's metadata file and source. | The test fails when a row and a plugin disagree. | DOC16-17, DOC24 | Docs |
| DOCS-02 | Compare every code block of the walkthrough with the Python example plugin's file. | Each block is found in the file, exactly. | DOC6 | Docs |
| DOCS-03 | Run the documentation checks on the contract reference, the walkthrough, the rules page and the user guide's transport pages. | The pages exist and are reachable: one per message, the metadata file, the options file, starting and stopping, the error codes, the numbered rules, one page per first-party plugin and the page on installing someone else's plugin, which opens with the security statement. The contract's page states "contract version 1" and how much is implemented. | DOC1-5, DOC7, DOC18-22 | Docs |

## Windows

All four first-party plugins run on Windows. The **Windows check** is the
form the file check takes there: an owner and an access list in place of an
owner and a mode. A **job** is the Windows object that ends every process in
it when its last handle closes. A **reparse point** is a file or folder that
redirects elsewhere, as a symlink or a junction does. An **app execution
alias** is the kind of reparse point the Microsoft Store puts on `PATH` for a
packaged program.

PLG-03 has the Windows form PLG-03-W, which is WPLG-02. WIRE-15 runs
unchanged: the job makes the uncatchable kill hold. DT-08 and NG-09 have
Windows forms in WPLG-07.

| ID | Setup and action | Required observable result | Decisions | Layers |
|---|---|---|---|---|
| WPLG-01 | Install `climon2-transport-foo.exe`, and beside it files of that name ending `.cmd`, `.bat`, `.com`, `.ps1` and `.py`. Remove the `.exe`. Install `Climon2-Transport-Foo.exe` and name `foo`. Install a file Windows cannot run. | Only the `.exe` is ever started, by a full path climon2 builds, without `PATHEXT`. With no `.exe` the plugin is `Not loaded`. The mixed-case file opens, and `c2 plugin list` lists a file only when its lower-cased name fits the grammar. The file that cannot run is a failed start, shown as `Not loaded`. | WN1-4 | Plugin |
| WPLG-02 | Give the plugin file, its metadata file and their folder in turn: each of the four accepted owners; another owner; an entry giving Users or Authenticated Users modify; a deny entry and an inherit-only entry for them; no access list. Make each a symlink, a junction and a cloud placeholder. Check a folder under `C:\` that all users can write to, and the default install and profile locations untouched. | The four owners pass; any other fails. An entry giving anyone else more than read and execute fails, naming the path and the account; deny and inherit-only entries are ignored; an absent list fails. Every reparse point is refused and never resolved. The default locations pass with no action; the shared folder fails. Nothing is repaired. Only the two files and their own folder are checked. A volume without access lists is proven at the Host layer, with the test supplying the file facts. | WN5-12, I amended | Host, Plugin |
| WPLG-03 | Start a plugin stand-in that starts children, one of them asking to break away from the job. Start it from a host that is itself in a job. Crash the plugin while its child lives. End the host with `TerminateProcess`. | The plugin and every child are in a new kill-on-close job for that start, nested in the host's. The breakaway is refused. After the crash the host terminates that job before the restart, so the old child never runs beside its replacement. When the host is ended, nothing of the plugin survives. | WN14-16, O amended | Plugin |
| WPLG-04 | Hold an inheritable lock, socket and key file handle in the host and start a plugin stand-in that lists its handles and its children's. | The plugin holds only its three pipes of the host's handles, and its children hold none. | WN17 | Plugin |
| WPLG-05 | Start a plugin stand-in and a console child of it from a monitor running in a terminal. Type into the monitor. | No window appears. The plugin has a console of its own with no window, which its children share, and it is not the monitor's: nothing the plugin or its child reads comes from the user's keystrokes, and nothing they write reaches the monitor's screen. | WN18 | Monitor, Plugin |
| WPLG-06 | Stop a plugin stand-in that obeys, and one that ignores `stop` and stdin closing. | The obedient one sees end-of-file on its pipe and exits. The other is ended by terminating its job after the 5-second wait. | WN19-20 | Plugin |
| WPLG-07 | Put `ngrok.cmd` before `ngrok.exe` on `PATH`, and a provider stand-in in the climon2 home. Stop the `ngrok` and dev tunnel plugins with stand-ins that handle Ctrl+Break and that ignore it, while a second console child runs. Stop the Tailscale and SSH plugins. | Each plugin walks `PATH` for `<program>.exe` only and starts it by full path; the `.cmd` and the file in the home are never run. Each provider child is the head of its own console process group in a nested kill-on-close job. Ctrl+Break reaches only that group; the stand-in that ignores it has its job terminated at 3 seconds on the plugin's clock. `ssh` and `tailscale serve` are terminated at once. | WN23-27, NG amended, DT amended | Plugin |
| WPLG-08 | Play Tailscale's refusal to a second Windows user, with the measured text. Put `tailscale.exe` only in `%ProgramFiles%\Tailscale`. | The state is `retrying` with `provider-error` and Tailscale's own line. No message mentions `--operator`. The program is found on `PATH`, then at that location, or at `program`. | WN28-29 | Plugin |
| WPLG-09 | Offer an `ssh` whose version line begins `OpenSSH_for_Windows_8.5`, one at `8.6`, and one from another build. Inspect the ask-pass channel while `ssh` asks. Run with the agent's pipe answering and not answering, and in a session with no credential store. | Only Microsoft's build at 8.6 or later is used; the others are `provider-missing`, naming the Windows optional feature and `program`. The channel is one named pipe per `ssh` child, with a random 128-bit name, the private descriptor, a single instance and remote clients refused, its name in one environment variable set only on that child. With the agent, keys are added to it. Without, the passphrase is one generic Credential Manager entry per key file, kept on this computer only. With no store the plugin asks every time. The plugin never starts or enables the agent service. | WN30-35, SSH amended | Plugin |
| WPLG-10 | Install a script plugin: the extensionless script, a metadata file with `[windows] interpreter`, and an `.exe` of the same name beside it. Use lists of one and four names, and bad values: not a list, empty, five names, a path, a name ending `.exe`. Put on `PATH`, in various orders, a real interpreter, a symlink to one, an app execution alias, a relative entry and an empty entry. Remove every interpreter; leave only aliases. | With the key only the script runs, as `<interpreter's full path> <script's full path> serve`, with the pipes, handle list, hidden console and job of any plugin. Names are tried in list order, each against the whole `PATH`, afresh at every start; aliases, relative entries and empty entries are skipped, and a symlink is an ordinary hit. A bad value is `Not loaded`, naming the key. No interpreter is `Not loaded` with the names tried; only aliases adds that a Microsoft Store shortcut is not used, and for `py` or `python…` names the fix. The script, the metadata file and the folder get the Windows check; the interpreter gets none. `c2 plugin list` and `c2 plugin check` show the interpreter's path. A script that writes CR LF fails at its `hello` reply. | SC1-24, WN amended, D amended | Plugin |
| WPLG-11 | Run the Python example plugin through the conformance kit's default run and through WIRE-14 on Windows. | Both pass, with the example's `[windows] interpreter = ["python", "py"]` and its line setting UTF-8 and LF. | SC30-32, DOC amended | Plugin |
| WPLG-12 | As the gate's second, non-administrator account: install a plugin in that account's own climon2 home, start it from a host running as that account, and end the host. Try a plugin in a folder that account made under `C:\`. | In the account's profile the files pass the Windows check and the plugin starts. The plugin, its interpreter where it is a script, and every program it starts are in the host's job and end with it. The folder under `C:\` fails the check. | WN6-7, WN14, SC25, AC6 | Plugin |
| WPLG-13 | Run every Windows scenario in this section, then list services, scheduled tasks, the firewall's rules and the registry keys climon2 could reach. | Nothing was registered and no firewall rule changed. No first-party plugin listened off loopback. | WN39-40 | Plugin |

## Fixtures

### Protocol transcripts

A [protocol transcript](../../../../GLOSSARY.md#testing) here is the complete
recorded exchange between a host and a plugin for contract version 1: the
bytes each side wrote, line by line. There is one for `hello` in each role
and end, `start`, each of the five states, `resolve` with candidates and with
`not-ready`, `release`, `ready`, a `show` and an `ask` each answered,
cancelled and withdrawn, `stop`, and one answer for each error code. They
are files of the contract reference, whose
[transcripts folder](../../protocol/transport-plugin/transcripts/README.md)
lists them and describes their form.

The host is replayed against the recorded plugin side and must write the
recorded bytes exactly, but for the handle in `resolve` and `release`, which
it draws at random: the replay holds each recorded handle to one drawn in its
place. The Python example plugin is replayed against the
recorded host side for the exchanges it supports. Once a release ships
contract version 1 the transcripts are never refreshed: a changed byte is a
failure. A later contract version adds transcripts of its own.

### Provider scripts

A **provider script** is what a provider stand-in plays: the lines a provider
program writes, the exit codes it returns and the waits between them, for one
run.

- A script is recorded from the real program by a deliberate command, never
  as part of a test run. It names the program's version and the platform it
  was recorded on.
- Each first-party plugin's minimum provider version has recorded scripts
  for its ordinary runs.
- A case a recording cannot easily produce (the service unreachable, a
  version too old, not signed in, a port already taken, a limit reached) is
  written by hand from texts measured for the decisions, and marked as
  written by hand with its source.
- Scripts are additive. Recording a newer provider version keeps the older
  scripts, and the plugin must pass both.

## Manual checklist

These checks need a real provider or a set-up no gate can make. The owner
runs them before the release that first ships each plugin, and again when a
plugin's minimum provider version changes. Each run is recorded as release
evidence with the provider's version, the date and what was seen.

| ID | Check | Required result |
|---|---|---|
| TPM-01 | `c2 plugin check transport <name> --live` for each first-party plugin, in each role and end it has, on each operating system. | Every check passes against the real provider, and stopping leaves nothing forwarding. |
| TPM-02 | Sign in through the `ngrok` plugin's `allow_emails` gate from a desktop browser and from an iPhone, with a listed and an unlisted address. | The listed address reaches the pairing page with the WebSocket working. The unlisted one is refused by ngrok and the web monitor sees no request. |
| TPM-03 | On Windows, as a standard user who has signed in at the logon screen, start a script plugin whose interpreter is reached through a Microsoft Store Python alias or the Python install manager. | Recorded as seen: whether every program is in the host's job and ends with it. The interpreter decision already states this as a limit. |
| TPM-04 | On Windows, run the Tailscale plugin's web role as a standard user who holds the Tailscale client. | A foreground serve starts with no elevation and ends with the plugin. |

## Decisions with no scenario

| Decision | Why |
|---|---|
| F1, F5-6 | The choice of a separate program, a glossary change and an ADR. |
| I4 | "Installed by hand" is the absence of an install command; PLG-01 and PLG-07 cover what is looked up. |
| T1 | It defines the two roles; every section here is its evidence. |
| T21 | "No sandbox" is a statement to the user, made in the user guide (DOCS-03). |
| O15 | A transport the provider owns stays up because the plugin never started it; TS-03 shows the hub end starts nothing. |
| O16-17, R20-22, W46, D52-56, WN45-49 | Flagged amendments to other decisions, covered where the amended item is. |
| OP9-10, OP29-30 | Reasons, and scope set aside for later kinds of plugin. |
| D amended (the `bad-options` sentence) | Covered by PLG-08. |
| WN13 | climon2 does nothing with the downloaded-file mark; the user guide says so. |
| WN36-38, WN41-44 | What does not differ on Windows, covered by the scenarios that run there unchanged; the installer and settings belong to other specifications. |
| DOC9, DOC23 | Superseded by SC30-32; an `AGENTS.md` rule. |
| TS items under "Facts checked", DT items under "Measured", NG40-46, DT43, DT19 | Measurements, known limits and advice, stated in the user guide. |
| NG10, NG19, NG27 | An accepted cost and things left out of version 1. |
| SC26-29 | A stated limit and rules for authors; TPM-03 records the limit. |

## Missing capabilities

Each of the following must be built before the scenarios that need it can
run. Struck through are those that exist:

- ~~the Host layer's harness: in-memory pipes, a supplied clock~~ (#2391),
  ~~supplied file facts~~ (#2389) ~~and a launcher that hands the host
  stand-ins in place of processes, with a standard error and a closable
  standard input~~ (#2393), all in the tests of `climon2-plugin-host`;
- a relay that runs without a terminal, for that half of PRM-03. A relay
  refuses to start without one (RLY-01 of the
  [monitor link acceptance criteria](../monitor-link/acceptance.md)), so
  nothing can reach that half and it is open. The half on the dashboard is
  built (#2409);
- ~~the notice toast `transport <name>: sign-in needed`, for that part of
  PRM-02~~ (#2407), ~~and the rest of PRM-02, and PRM-06 and HST-05 in the
  monitor~~ (#2406);
- the plugin stand-in: ~~its exact form in memory, with the defects of
  WIRE-01 to WIRE-10 and HOST-05~~ (#2391, #2392 and #2395, beside the
  harness), ~~those of WIRE-11 to WIRE-13 and of HST-04~~ (#2393), ~~its
  prompts, for PRM-01, PRM-06 and HST-05~~ (#2394), ~~and a program, with
  the defects of WIRE-11, WIRE-13, WIRE-15 and HST-04 and the blanket
  checks~~ (#2396, in the test-only
  [`climon2-plugin-stand-in`](../../../../crates/climon2-plugin-stand-in/README.md)).
  ~~The program's defects for KIT-01~~ (#2435) exist too; those for the rest
  of the hostile catalogue do not yet;
- ~~the provider stand-in, its script format, and the command that records a
  script from a real provider program~~ (#2415, in the test-only
  [`climon2-provider-stand-in`](../../../../crates/climon2-provider-stand-in/README.md));
- ~~a first-party plugin's running of its provider's program on a supplied
  clock, for the TS, DT, NG and SSH rows~~ (#2417, in
  [`climon2-plugin-base`](../../../../crates/climon2-plugin-base/README.md)),
  ~~and its prompts, for TS-04, FP-07 and the sign-in rows of DT, NG and
  SSH~~ (#2418, in the same crate);
- ~~a clock input for each first-party plugin's own timers~~ (#2416, in
  [`climon2-plugin-base`](../../../../crates/climon2-plugin-base/README.md)), and the test-build
  clock hook for Plugin-layer waits over 15 seconds. The Plugin-layer tests
  of `climon2-plugin-host` need no hook: the test supplies the host's time
  itself (#2396). ~~A monitor that starts plugins needs one~~: its plugins'
  deadlines run on the hook clock of its links (#2399),
  ~~and the relay's plugin on the relay's clock hook, `CLIMON2_RELAY_CLOCK`~~
  (#2408);
- ~~the Host layer for the hub monitor: plugins in memory handed to the
  monitor library, on the links' clock the test moves~~ (#2399, in the
  tests of `climon2-monitor`), and ~~the plugin stand-in installed in a
  packaged hub's home for the Pair layer~~ (#2399, in `climon2-e2e`). Those
  scenarios write a relay's transport into the link store themselves; the
  ones of `c2 monitor pair --transport` (#2402) let the command write it;
- ~~two monitors of one home at the Host layer, each with plugins in memory of
  its own, one of which can ignore its `stop`~~ (#2401, in the tests of
  `climon2-monitor`);
- ~~the protocol transcripts~~ (#2397), and the replay of the Python example
  plugin against them;
- a way for the Windows gate, which runs as a service, to start a process as
  its second account (WPLG-12). The attempts made for
  [Test on Windows how a script interpreter starts as a transport plugin](https://github.com/jackgeek/climon2/issues/980)
  failed, so this is unproven;
- ~~the extension of the `cargo metadata` workspace test for the plugin crates~~
  (FP-09; #2416);
- stand-ins for an SSH agent and for each operating system's credential
  store (SSH-05, WPLG-09).

The monitor link
[fixtures](../monitor-link/acceptance.md#missing-capabilities) are the
starting point for the Monitor, Relay and Pair rows: the terminal harness,
the two-home harness, the link peer stand-in and the clock hooks.

## Deferred scope

- **Android.** No scenario and no manual check covers an Android device. The
  `ngrok` plugin's email gate is unsupported there until it has been tested
  on an Android phone
  ([Test signing in through the ngrok plugin's email allow list from an Android phone](https://github.com/jackgeek/climon2/issues/1126),
  closed as out of scope).
- **Real providers.** No gate proves that a real provider still behaves as
  its recorded scripts say. The manual checklist is that evidence.
- **Two machines.** No scenario uses a second machine. Every plugin's far end
  is a provider stand-in on the same host.
- **A plugin that ignores stdin on macOS.** A third-party plugin that ignores
  stdin closing can outlive a killed host there; only the first-party
  plugins are proven not to.
- **Plugins of any other kind**, and third-party plugins themselves, beyond
  what the conformance kit checks.
