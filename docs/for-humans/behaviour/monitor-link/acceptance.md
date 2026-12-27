# Monitor link acceptance criteria

**Status: developer-confirmed specification for
[Define the automated acceptance criteria for monitor links](https://github.com/jackgeek/climon2/issues/481),
not executed acceptance evidence.** No release contains monitor links.
They are being built ticket by ticket on a feature branch of
[#488](https://github.com/jackgeek/climon2/issues/488), whose pull requests
name the scenarios they prove.

This document says what automated evidence shows that monitor links meet the
decisions recorded on
[Chart the monitor link specification](https://github.com/jackgeek/climon2/issues/189).
It follows the [monitor's acceptance criteria](../monitor/acceptance.md) and
reuses their evidence policy.

## Evidence policy

The monitor's [evidence policy](../monitor/acceptance.md#evidence-policy)
applies unchanged: stable scenario IDs, cumulative layers, tests that fail
when the promised behaviour is absent, independently specified expectations
for the [terminal oracle](../../../../GLOSSARY.md#testing), and test hooks
that never ship. Its Contract, Monitor, Fault, Measure and Docs layers keep
their meaning. Monitor links add three layers and two test tools.

| Layer | Required meaning |
|---|---|
| Link | The link code, in both roles, driven over in-memory byte streams. The test supplies the time and the randomness. No socket, file or process is involved. |
| Relay | The actual packaged `climon2-relay`, started with `c2 relay` and driven through a pseudo-terminal, with real session daemons behind it. |
| Pair | A packaged hub monitor and a packaged relay on one host, each in its own climon2 home, joined over loopback TCP, with real session daemons behind the relay. |

The **link code** is the part of climon2 that performs pairing, the
handshake, framing and relayed records over a plain byte stream. It lives in
its own crate, `climon2-link`.

Pair is the only end-to-end layer. No scenario needs a second machine or a
second operating system. Relay and Pair scenarios are neutral and run as the
monitor's scenarios do: on x86-64 GNU/Linux for a pull request, and on macOS
too for a push to `main` and in release qualification on both macOS
architectures. None runs on macOS for a pull request.
[What Windows runs](#what-windows-runs) covers Windows.

Two test tools stand for every attacker in the threat model. Both belong to
the Fault layer and neither is shipped.

- The [on-path proxy](../../../../GLOSSARY.md#testing) sits between the two
  ends on loopback. It can drop, delay, reorder, replay, edit and inject
  bytes. No operating-system network tooling is used.
- The [link peer stand-in](../../../../GLOSSARY.md#testing) speaks the link's
  bytes itself, as a hub monitor or as a relay, with one deliberate defect.

### Durations

The specification fixes many durations. Each is proven exactly at the Link or
Contract layer, with the test supplying the time. Relay and Pair scenarios
wait in real time only for durations of 15 seconds or less. For longer ones
they use a clock hook built only into test builds, as the monitor's
deterministic daemon clock is. No release artifact carries the hook.

A test never fails for being slow, so no scenario asserts that something
happened within some real elapsed time. Where the specification states an
upper bound, a test build proves it on the clock hook, which can make a
process's clock **stand still**: the clock then moves only when the scenario
sets it, and the bound is checked on that clock. The Windows Pair scenarios
of LOSS-01, LOSS-02 and LOSS-07 are proven this way:

- **LOSS-01 and LOSS-02.** Both ends' clocks stand still from before their
  processes start. With an end's clock 14.999 seconds past the last unit it
  heard, its log shows that it evaluated the link's timers and kept the link.
  With the clock at 15 seconds, it loses the link.
- **LOSS-07.** The hub monitor's clock stands still. With the clock 59.999
  seconds past a busy refusal, the monitor's log shows that it evaluated the
  redial timer and kept waiting. With the clock at 60 seconds, it dials. A
  second minute goes the same way.

A run against a release archive has no hook. It proves only what real time
can prove on a slow machine: that the loss or the redial comes, and that it
comes no sooner than it may. For LOSS-01 and LOSS-02 that is 15 seconds
after the on-path proxy last took bytes to carry to the end that notices,
and for LOSS-07 it is 60 seconds after the refusal.

### Blanket checks

After every Relay and Pair scenario the harness makes two checks, whatever the
scenario was about:

- **Secrets.** It scans every log, the links status file, every file under
  `links/` that is not a key file, and the hub monitor's captured terminal
  output for the PIN and for the bytes of every private key and session key
  the run used. The PIN may appear only in the relay's invitation box and at
  the hub monitor's PIN prompt.
- **Permissions.** `links/` is owner-only (`0700`) and every file in it is
  owner-only (`0600`).

### Sources

Each scenario names the decisions it covers by a key and an item number, so
`P10-12` means items 10 to 12 of the pairing resolution. Every numbered item
of every resolution below has at least one scenario, except those listed
under [Decisions with no scenario](#decisions-with-no-scenario).

| Key | Resolution |
|---|---|
| T | [Threat model and security goals](https://github.com/jackgeek/climon2/issues/192#issuecomment-7163864321) |
| P | [Link invitation and PIN pairing ceremony](https://github.com/jackgeek/climon2/issues/193#issuecomment-7167131871) |
| X | [Relay executable's shape and lifetime](https://github.com/jackgeek/climon2/issues/194#issuecomment-7167833345) |
| A | [Session advertisement and how a relay carries daemon traffic](https://github.com/jackgeek/climon2/issues/195#issuecomment-7169769180). Its decisions are not numbered, so scenarios cite it whole. |
| V | [Version compatibility across a monitor link](https://github.com/jackgeek/climon2/issues/196#issuecomment-7170358970) |
| U | [Hub monitor authority and relay-side consent, visibility and cut-off](https://github.com/jackgeek/climon2/issues/197#issuecomment-7175111392) |
| L | [What a lost monitor link means for sessions the hub monitor controls](https://github.com/jackgeek/climon2/issues/198#issuecomment-7176810208) |
| S | [Remote sessions and link state in the selector](https://github.com/jackgeek/climon2/issues/199#issuecomment-7225800159) |
| ST | [How remembered pairings are stored and forgotten](https://github.com/jackgeek/climon2/issues/407#issuecomment-7227004326) |
| RT | [The relay's terminal interface](https://github.com/jackgeek/climon2/issues/408#issuecomment-7228080820), with [RT15](https://github.com/jackgeek/climon2/issues/408#issuecomment-7683451522): rows too wide end in `…` |
| LM | [Limits and accounting for remote sessions and the relay](https://github.com/jackgeek/climon2/issues/412#issuecomment-7227371018) |
| C | [A session's clipboard copies in the monitor](https://github.com/jackgeek/climon2/issues/414#issuecomment-7227768450) |
| D | [The hub monitor's links dialog](https://github.com/jackgeek/climon2/issues/474#issuecomment-7228329441) |
| K | [Keepalive, dead-link detection and redial backoff](https://github.com/jackgeek/climon2/issues/477#issuecomment-7228501211) |
| CM | [Command and configuration surface for relays and links](https://github.com/jackgeek/climon2/issues/478#issuecomment-7228779376) |
| R | [What the relay and hub monitor record about links](https://github.com/jackgeek/climon2/issues/479#issuecomment-7228936965) |
| W | [The link protocol's records for link revision 1](https://github.com/jackgeek/climon2/issues/480#issuecomment-7229751020) |
| AN | [Carry annotations-v1 across monitor links](https://github.com/jackgeek/climon2/issues/616), decisions Q1 to Q10 as AN1 to AN10. |
| M | [The user stories of the monitor links specification](https://github.com/jackgeek/climon2/issues/488), as amended for Windows on 2026-11-28. Only the [Windows](#windows) scenarios cite it, for the stories that amendment added or changed. |

The messages and records these scenarios name are specified byte for byte in
the [monitor link protocol](../../protocol/monitor-link/README.md) for link revision 1. Its
[cryptography](../../protocol/monitor-link/README.md#cryptography) section names the two
constructions: CPace, the key exchange that pairing runs on the PIN, and
Noise `IK`, the handshake a remembered pairing uses. The **opening exchange**
is the [request](../../protocol/monitor-link/opening-request.md) and
[reply](../../protocol/monitor-link/opening-reply.md) that start every connection, unencrypted, and
pick the [link revision](../../../../GLOSSARY.md#monitor-links). A
[unit](../../protocol/monitor-link/README.md#units) is one encrypted piece of a link, and a **record**
is one message carried in units. The protocol's
[limits](../../protocol/monitor-link/README.md#limits) and [timings](../../protocol/monitor-link/README.md#timings) sections
hold the numbers the scenarios quote.

## Pairing

| ID | Setup and action | Required observable result | Decisions | Layers |
|---|---|---|---|---|
| PAIR-01 | Mint an invitation on the relay. Pair from the links dialog's pair form and, separately, with `c2 monitor pair`, typing the PIN with and without hyphens and spaces. | Pairing takes four messages on its own connection, which carries no session traffic. Each side shows the other's name and key fingerprint. The hub monitor reports "paired" only after its first pinned-key handshake succeeds. The invitation is consumed. The hub monitor used a fresh keypair; the relay kept its one identity key, added a remembered hub monitor and evicted none. | P1, P4-5, P15-17, P19-23, W6, D8, CM15 | Link, Pair |
| PAIR-02 | Mint, then mint again. Let an invitation reach 5 minutes. Cancel one with Escape. Pair once, then try the same PIN again. | A relay has one live invitation: a new one revokes the old. Expiry at 5 minutes is final and nothing is minted automatically. The pair box stays in the foreground and reports paired, expired, used up or cancelled. An invitation pairs one hub monitor. | P6-9, X6, RT10 | Link, Relay |
| PAIR-03 | Fail pairing three times with a wrong PIN. Separately, after the relay's share, hang up, time out and send a malformed message. Before the relay's share, connect and close, send garbage, and open with no shared link revision. Start a second pairing run while one is in flight. | Every failure after the relay's share counts; none before it does. The third failure destroys the invitation. A concurrent run is refused at once and does not count. A run that passes 30 seconds, or sends an oversized message, fails. The relay reports each failed attempt with the attempts left and the source address, marked unauthenticated. | P10-12, P24, V18 | Link, Relay, Fault |
| PAIR-04 | From the dialog and from the command, pair with an unreachable address, with a relay that has no invitation open, and with a wrong PIN. | The hub monitor names which of the three failures happened. The dialog's pair form names it on its message line and stays filled to try again; while pairing runs it ignores every key but exit. The command reports them by message on stderr, all with status 125. | P25, D7, CM24, [#838](https://github.com/jackgeek/climon2/issues/838) | Monitor, Pair, Fault |
| PAIR-05 | A stand-in dialler without the PIN runs pairing. A stand-in relay without the PIN accepts a hub monitor's pairing. | The dialler receives the relay's share and never a confirmation, because the hub monitor confirms first. Neither stand-in receives anything that tests more than one guess per run, and the PIN's digits never cross the wire. | P2, T16 | Link, Fault |
| PAIR-06 | The on-path proxy edits either opening message, swaps the two roles' messages, or splices the shares of two runs. | Pairing fails, counts as an attempt and pins nothing on either side. | P3, T17 | Link, Fault |
| PAIR-07 | Stop the hub monitor after the relay has verified its confirmation and before its first pinned-key handshake. | The relay consumed the invitation and keeps an entry its user can forget. The hub monitor never reported "paired". | P20 | Link, Pair, Fault |
| PAIR-08 | Mint while a hub monitor is linked, and while on hold. Let the invitation fail, expire and be cancelled. Then pair a second hub monitor successfully. | Minting and an unsuccessful invitation change nothing: the link stays up, or the hold stays. A successful pairing lifts a hold and closes every link connection that is up with "replaced by a newly paired hub monitor". The relay then admits only the newly paired hub home until one of its monitors links or 30 seconds pass. The displaced one stays remembered and afterwards gets the ordinary busy refusal. | U10-12 | Link, Pair |
| PAIR-09 | Pair with a relay already remembered. Pair again with a relay that forgot this hub monitor. Pair when the relay's suggested name is taken, and when it is `local` in any letter case or empty. Run `pair` with a PIN that is not 8 digits, a `--name` (`-n`) already in use, a `--name` of `local`, and a full store of 64 relays. Fill the relay's 64 remembered hub monitors and pair a 65th. | A known relay's record is replaced and keeps the user's name and address. Pair again asks only for the PIN. The dialog's naming and edit forms refuse a taken name and `local`, and ask for another; the command takes the first free suffix and says so. A relay that suggests `local` or an empty name is remembered as `relay`, with the same suffix when that is taken. The four bad inputs fail with 125 before anything is dialled, so no attempt is spent. A full relay refuses the new pairing with an explicit message. | D9-10, CM11-14, LM4 | Contract, Monitor, Pair |
| PAIR-10 | Run `c2 monitor pair` with stdin a terminal and with stdin a pipe. Try to supply a PIN by flag, environment variable and setting. | With a terminal it prompts `PIN: ` on stderr and echoes the typing. Otherwise it reads one line from stdin. No flag, variable or setting carries a PIN. The address the user gives is used as typed and remembered, never checked against the invitation's hint. | P13-14, D6, CM10 | Contract, Pair |

## Link security

| ID | Setup and action | Required observable result | Decisions | Layers |
|---|---|---|---|---|
| SEC-01 | Link twice with the same remembered pairing and compare the two connections. | Both ends authenticate each other with Noise `IK` over X25519, ChaCha20-Poly1305 and SHA-256. Each connection uses fresh ephemeral keys, so the two share no session key and no ciphertext. | T2-3, W1-2 | Link, Pair |
| SEC-02 | The on-path proxy flips a bit in, truncates, drops, reorders, duplicates and injects units on an established link. | No altered, repeated or out-of-order unit is delivered to either end as a record. The link ends and the hub monitor redials. | T2 | Link, Pair, Fault |
| SEC-03 | Replay a recorded first handshake message to the relay, alone and while that hub monitor is linked. Replay a whole recorded connection. | The relay treats nothing as linked, replaces no existing link and changes no state, because the hub monitor's first record never arrives. A replayed connection delivers nothing. | W3 | Link, Fault |
| SEC-04 | Send the relay a malformed, partial or late opening message. Complete the handshake as a stand-in with a key the relay does not remember. Dial a stand-in relay that holds the wrong key. | A bad or late opening is closed without a byte in reply, after at most 10 seconds. The unknown key gets a Close with "not paired" and nothing else. The wrong relay receives nothing that identifies the hub monitor, and no record. Before authentication the wire carries only the fixed marker, the purpose and link revision numbers. | T15, V6-7, V9, W4-5 | Link, Fault |
| SEC-05 | While a hub monitor is linked, open unauthenticated connections up to and past the limit of 8, hold each open, and forge an opening refusal on a new dial. | The established link is never cut or delayed. The ninth connection is refused at once, and each held one is closed at 30 seconds. A forged refusal costs the dialler one dial and nothing else. | T5, V19, LM8 | Link, Relay, Fault |
| SEC-06 | Move the relay to another address and port and edit the address on the hub monitor. Put a different relay at the remembered address. Link successfully through a second address. | The moved relay links with no PIN. The different relay fails the handshake and the record is unchanged. A link that succeeds on a different address replaces the stored one. An address is never evidence of identity. | T13-14, ST12 | Link, Pair, Fault |
| SEC-07 | As a second local user on either machine, read `links/`, the logs and the runtime directory, and connect to the relay's listener. | Every file and folder climon2 creates there is owner-only, so none can be read. T6's owner-only config files are these: a configuration file the user wrote is theirs to protect (owner decision on [#515](https://github.com/jackgeek/climon2/issues/515), 2026-11-29). The listener gives that user no more than SEC-04 and SEC-05 give any network attacker. | T6 | Pair, Fault |
| SEC-07-W | On Windows, as a second account that is not an administrator, open `links/`, each file in it, the relay's log and each hub monitor's status folder, status file and lock in `links/status/`, and connect to the relay's listener. | Every open is denied. The listener gives that account no more than SEC-04 and SEC-05 give any network attacker. | T6, M48, M119 | Contract, Pair |
| SEC-08 | Run the link code against published and frozen known answers: the published CPace vectors for ristretto255 with SHA-512, and climon2's own frozen vectors for the pairing key schedule, for the hybrid handshake and for binding the opening exchange into both key exchanges. No published vector exists for the hybrid handshake. An independent reference computes its frozen vectors, and first proves itself against a published Noise `IK_25519_ChaChaPoly_SHA256` vector and NIST's ML-KEM-768 vectors. | The link code produces the expected bytes exactly. Changing the handshake code, or replacing or upgrading a cryptographic crate, cannot change them unnoticed. | T12, W1 | Link |
| SEC-09 | Pair with a stolen invitation before its owner does, then let the owner try. Forget a hub monitor on the relay, then dial with its key. | The first pairing consumes the invitation and the relay shows who paired, by name and fingerprint. The owner's attempt fails. A forgotten key gets only "not paired". | T8, T10-11 | Link, Pair |
| SEC-10 | Run every Relay and Pair scenario. | The [blanket checks](#blanket-checks) pass. | T18, P26, R16-17, ST1, ST4 | Relay, Pair |

## Link revisions

| ID | Setup and action | Required observable result | Decisions | Layers |
|---|---|---|---|---|
| REV-01 | Dial with a stand-in offering link revisions 1 and a higher unknown one, in each order. Link the same pairing repeatedly. | The opening request is 26 bytes and the reply 20, with the specified layout. The ends use the highest revision they share. Every connection negotiates from scratch and no record of a past revision is kept. | V1, V6, V10, W4 | Link, Fault |
| REV-02 | Dial with a stand-in that shares no link revision, as hub monitor and as relay, for a link and for a pairing. | The link is refused as incompatible. Each end shows both revision lists and names the machine to upgrade: `Upgrade` on the hub monitor's rows, Incompatible on the relay's status bar. The pairing is kept, and the hub monitor redials every 60 seconds. During pairing, the invitation and its attempts are untouched. | V15-18, RT9 | Link, Monitor, Relay, Fault |
| REV-03 | The on-path proxy edits the revision lists in either opening message, on a link and on a pairing connection. | The key exchange that follows fails. Neither end falls back to another revision. | V8, T17 | Link, Fault |
| REV-04 | Send a record with an unknown tag. Send a Hello with unknown capability tokens. | The unknown tag is a protocol error that ends the link and is never skipped. Unknown tokens are ignored: each end learns the tokens the other lists, and a capability is in use only when both list it, so both ends hold the same set. Tokens travel only in Hello, inside the encrypted link. Link revision 1 defines one, [`yield-v1`](../../protocol/monitor-link/README.md#capabilities): on a link without it in use neither end sends its records, and one that arrives is an unknown tag. | V3-4, W9 | Link, Fault |
| REV-05 | Link with stand-ins that report older, newer and malformed release versions. | Release versions cross only in Hello, inside the encrypted link, and are shown. No behaviour differs between the runs. | V14 | Link, Pair, Fault |
| REV-06 | On the relay's machine, run sessions from the release under test and from the [second-release fixture](../../../../GLOSSARY.md#testing), then remove one session's version folder. Open each from the hub monitor, which has neither release's libraries for them. | Opening a stream states the client interface revision and passes the library's capability list unchanged. The relay loads each session's own release's client library once. A session with a missing version folder is still advertised; opening it is a failed start that names the cause, as for a local session. The hub monitor needs none of the relay's releases. | V11-13 | Relay, Pair |
| REV-06-W | REV-06 with the relay on Windows, where a release's version folder cannot be removed while one of its sessions runs, because the session's daemon runs from it. Remove that release's client library instead. | As REV-06, except that the version folder stays: the session with a missing client library is still advertised, and opening it is a failed start naming "the relay cannot load the session's client library". | V11-13 | Relay, Pair |
| REV-07 | Replay every [protocol transcript](#protocol-transcripts) of every supported link revision. | Each end reproduces the recorded bytes exactly, in every test run of every release. | V2, V5 | Link |
| REV-08 | With a hub monitor linked, install the second-release fixture as the current version. Repeat with an invitation live, and with the relay on hold. | The relay closes the link with "restarting for an upgrade", shows the version it restarts into, and runs the new version in the same terminal with its original arguments. With an invitation live it waits, at most 5 minutes. The hub monitor reconnects without a PIN. A hold survives. If the new version fails to start, its error shows and nothing falls back. | X15-19, RT14 | Pair |
| REV-08-W | REV-08 with the relay on Windows. Dial the relay, and start a second relay in its home, while it restarts. | As REV-08, except that the relay hands its open listening socket and its home lock to the new version's relay, starts it in the same console with its original arguments, and waits for it, passing its status through. The port never closes: the dial is not refused, and the second relay fails to start. | X15-19, RT14, M15 | Pair |

## Advertisement

| ID | Setup and action | Required observable result | Decisions | Layers |
|---|---|---|---|---|
| ADV-01 | Start a relay with live sessions and no link, then link, then start, change and end sessions. | Unlinked, the relay runs no discovery pass and makes no probe or connection to any session daemon. Discovery starts when the handshake completes. The hub monitor receives every session, then Snapshot complete, then one record per appearance, change and withdrawal. | X12-13, W13, A | Relay, Pair |
| ADV-02 | Advertise sessions and inspect the records. | Each carries the session id, command, arguments, working directory, depth, creation time and release version. The socket path, daemon process id, daemon start time and Linux daemon identity never cross the link. The working directory is display text only. | A | Link, Pair |
| ADV-03 | Start the relay inside a session at depth 1 and at depth 2, in a home with other sessions. Start it too in a depth-1 session started from a terminal that only inherited another session's variables. | At depth 2 the relay refuses to start, and so it does in that depth-1 session, as its environment came through two sessions. Otherwise, at depth 1 it advertises every live session in its home except its own. There is no per-session filter. | X14, U1, U3 | Relay, Pair |
| ADV-04 | Make a session unreachable without proving it stale, then prove it stale. Do both for a row the hub monitor never connected and one it did. Drop the link and reconnect. | A session is withdrawn only on proof. A row never connected is dropped; one that was connected stays Disconnected with its history. After a reconnect the hub monitor discards what it held and takes the fresh snapshot. | A | Pair, Fault |
| ADV-05 | Give a local session and sessions on two relays the same session id. Reconnect and change a relay's address. | The three stay distinct rows and are never merged. A remote session keeps its identity, the relay's key plus the session id, across reconnects and address changes. | A | Link, Pair, Fault |
| ADV-06 | Run more than 128 live sessions in the relay's home. Advertise a 129th session from a stand-in relay. Advertise a session larger than the hub monitor's stated ceiling. Change one session many times while the hub monitor reads slowly. | An honest relay advertises the first 128 in its listing order and says on its screen how many are not served. A 129th is a link-level violation. An oversized session is not advertised. The relay keeps at most one pending change per session. Advertised listing data counts in the hub monitor's memory total. | LM3, W17 | Link, Relay, Pair, Fault |

## Session streams and parity

| ID | Setup and action | Required observable result | Decisions | Layers |
|---|---|---|---|---|
| STR-01 | On a remote session, take control, type, resize, kill and delete from the hub monitor. Look for any way to start a session on the relay's machine or reach its configuration or pairings. | Each action has the result it has on a local session. Delete is a Kill followed by a dismissal the hub monitor keeps for its own run; the relay deletes no metadata. No record starts a session or reaches the relay's settings. | U2, A | Monitor, Pair |
| STR-02 | Open, close and reopen streams. Drop the link and reconnect. Refuse a stream and watch the relay. | The relay creates a client instance only when the hub monitor opens a stream, tears it down on request and never retries by itself. There is one stream per client instance, opened with the families a local monitor asks for, `clipboard-v1` included. Stream numbers rise from 1 and are never reused. A reconnect means new instances and new streams. Stream ended is always a stream's last record and carries the run report. | W14, A | Link, Pair |
| STR-03 | Send a large event on one stream while control records and another stream's events are queued. Replay every [content fixture](#content-fixtures). | Every unit is at most 16,384 bytes and carries one fragment of one record. Control records overtake the large event. Requests and events arrive complete and in order. Each client interface record is encoded by the one mechanical rule. | W7-8, A | Link |
| STR-04 | Open a stream to a session that was just withdrawn, and to one whose client library fails to load. | The stream reports a failed start, as a local client instance does. | A | Pair, Fault |
| STR-05 | Change a remote session's status and raise notifications before control, in the background, and during a link gap. | Status and notifications arrive through the session's own stream, as for a local session. Advertisement carries no status. After a reconnect the new client's initial metadata carries the current status. Notifications raised during the gap are not replayed. | A | Monitor, Pair |
| STR-06 | While the hub monitor controls a remote session, take it with a local monitor and with `c2 attach`. Repeat while the on-path proxy has silently stopped carrying bytes and the link is not yet declared lost. | The local client takes control every time: the most recent takeover wins. The hub monitor shows the take control screen. A local client that loses control to the hub monitor sees the ordinary viewed-elsewhere screen with no mention of a remote controller. | U14, and the standing requirement in L | Pair, Fault |
| STR-07 | Copy to the clipboard inside a remote session, with a copy at the hub monitor's limit and one above it. Copy during a link gap. Run the copy command, drop the link part way through the copy, and send more bytes than the stated size. | Only the copy's number and size cross when it is made; its bytes cross only when the copy command pulls them, as ordinary session-stream records under the stream's credit. The relay holds no copy. The hub monitor applies its own limit, `payload.clipboard_kib`, to the size stated and to the bytes received, and writes the copy only when all of it has arrived, through its copy command. A copy made during a gap is still held by its session daemon and is announced when the link is back. A pull cut short writes nothing and says so. | C11 | Monitor, Pair, Fault |
| STR-08 | Open a remote session whose daemon has `annotations-v1`. Read its name, colour and note in the hub monitor, save each field, and clear each. Watch the relay's screen. | The hub monitor selects `annotations-v1` in its Open because Stream opened lists it, as for a local session. The values arrive in an Annotations event `0x90` right after Initial metadata, and each save travels as Set annotations `0x4c`, whose own Annotations event comes before its Response with the Changed result. The relay forwards both unchanged; its own screen neither selects nor shows annotations. The drawer behaves as it does for a local session. | AN1-3, AN9, W7-8 | Link, Monitor, Pair |
| STR-09 | Edit one remote session's note in the hub monitor while a local monitor on the relay's machine saves the same field, and then saves another field. | The last save wins on both monitors. The hub monitor shows the other note at once in place of its draft, with no message, and updates the field not being edited in place; what is typed after that is saved over the other change. Session advertisement carries no annotations; they arrive only on the session's stream. | AN6, AN8 | Monitor, Pair |
| STR-10 | Behind a relay, run a session whose daemon lacks `annotations-v1`. | The hub monitor does not select the family. Its drawer is read-only with the daemon's reason, `This session's daemon cannot store a name, colour or note.`; there is no reason of the relay's own, and no value is fabricated. | AN4-5 | Monitor, Pair, Fault |
| STR-11 | With the hub monitor controlling a remote session, choose another. Choose the first again. Repeat on a link without the `yield-v1` link capability in use, and with a holder that retakes. | The hub monitor yields the session it stops showing, as it does a local one: its session daemon reports no attachment and no controller, and keys reach only the session shown. Choosing it again takes control with Take control. A holder that retakes sends a Retake by the control period it held, which the session daemon grants only if no control period has started since. Without the capability in use the hub monitor's Open does not ask for the `yield-v1` family, it sends neither request, and the session keeps its control in the background. | [ADR 0019](../../../adr/0019-control-follows-showing.md), [#1312](https://github.com/jackgeek/climon2/issues/1312) | Link, Relay, Monitor, Pair |
| STR-12 | End a remote session's command while the hub monitor has yielded it. Have a relay send a last screen on a stream whose Open did not select `yield-v1`, and a second one. | The session shows its outcome and its last screen, with what it printed after the yield, read-only. A last screen grants nothing. One on a stream that did not select the family, a second one, and an answer to Open that selects a `yield-v1` family the hub monitor did not ask for, is a stream violation: the hub monitor closes that stream. | [ADR 0019](../../../adr/0019-control-follows-showing.md), [#1913](https://github.com/jackgeek/climon2/issues/1913), [#1312](https://github.com/jackgeek/climon2/issues/1312) | Monitor, Pair |

## Limits and credit

| ID | Setup and action | Required observable result | Decisions | Layers |
|---|---|---|---|---|
| LIM-07 | Link ends with different limits. Fill the hub monitor's limits with remote sessions, local sessions and a mix. | Each end states only what it can accept: the largest record, in Hello, and the most bytes a relayed client accepts in one Input, in Stream opened ([#1281](https://github.com/jackgeek/climon2/issues/1281)). A remote session counts against `monitor.limits` exactly as a local one does, with no separate budget, and reserves nothing for a client library. Each link reserves its descriptors (its socket and its streams' notifier) and its buffers. | LM1-2, W9 | Contract, Monitor, Pair |
| LIM-08 | Start the relay with valid, invalid and absent `relay.limits`, and with fields that exist only for the monitor. Change the file while it runs. | The relay applies the same field names, defaults and validation as `monitor.limits` where a field applies, and reports errors explicitly. Its memory total defaults to 268435456 bytes. It reads the section once at start. `relay.limits` is the only new setting. | LM5-6, CM25 | Contract, Relay |
| LIM-09 | Exhaust the relay's admission, then open another stream. | That stream is refused with "relay out of resources". The hub monitor whose stream it was, and no other monitor of its home, shows `Awaiting resources` and retries at its admission rate. The link and the other streams carry on. | LM7, W12 | Pair, Fault |
| LIM-10 | Stop the hub monitor draining one session while others run. Send events past the credit from a stand-in relay. | Credit counts the bytes of Event records and nothing else. A stream's credit is the free space in the hub monitor's event queue for that session. The relay buffers no more than the credit it holds and stops draining that client. Advertisement and control never wait behind session output. | LM10, W15, A | Link, Pair, Fault |
| LIM-11 | Leave one busy stream with no credit for three quarters of the relay's delivery stall deadline. | The relay sends a deliberate Leave on that client and ends the stream as fallen behind. A session it controls for the hub monitor is yielded first (LIM-15). The session keeps running. The hub monitor's ordinary passive retry reopens it. Other streams and the link carry on. | L4, LM11 | Link, Pair, Fault |
| LIM-12 | From a stand-in, break a per-stream bound. Separately send an oversized unit, a record above the receiver's stated ceiling, an advertisement flood, and more than 1,048,576 bytes or 1,024 records of unprocessed control traffic. | The per-stream breach ends only that stream, as a stream violation. Each of the others closes the link with an authenticated "protocol violation", and the hub monitor redials every 60 seconds. | LM9, W17, K8 | Link, Fault |
| LIM-13 | Flood a relay from many busy sessions with the hub monitor reading slowly. Run the monitor's [measurement job](../../../../GLOSSARY.md#testing) with remote sessions in place of some local ones. | The relay stays within `relay.limits`. The hub monitor's measured totals count remote sessions as local ones. No latency or throughput target is set. | LM6, LM2 | Measure |
| LIM-14 | Start the hub monitor with `payload.wire_frame_bytes` or `queues.event_bytes` of 16383, then of 16384. From a stand-in, state a Hello ceiling of 16,383 bytes at either end, and send an Open stream with 16,383 bytes of credit. Then open a remote session whose daemon has `annotations-v1` with every ceiling and credit at 16,384 bytes, and save a note at its limit full of quotes. Open a remote session whose screen takes far more than 16,384 bytes to restore, with a hub monitor at both least values and with one at the least `queues.event_bytes` alone. | The hub monitor refuses each 16383 at start, naming the setting, and starts with 16384. The short Hello and the short Open stream each close the link with "protocol violation". At the least values the hub monitor selects `annotations-v1` with no size check, and the largest annotations record crosses both ways. The screen is shown whole each time: the relay sends the output in events that fit and leaves none out ([#2203](https://github.com/jackgeek/climon2/issues/2203)). | AN6, W17 | Link, Monitor, Fault |
| LIM-15 | Have the hub monitor control the remote session it shows while a local monitor watches another session, and leave that stream with no credit until it falls behind (LIM-11). Repeat with a holder that retakes, once with nobody taking control meanwhile and once with a local monitor taking it. Repeat on a link without the `yield-v1` link capability in use, with a client that does not control its session, and with a session daemon that never answers. | The relay yields the session before it leaves it, as when a whole link ends (LOSS-02): the local monitor's passive connection is not promoted, the session has no controller and no control period starts. An unanswered Yield holds the leaving up for at most `deadlines.operation_ms`, and no other stream waits for it. Nothing more the hub monitor asks on that stream reaches the session. The stream still ends as fallen behind and the hub monitor's passive retry reopens it. On its return the hub monitor takes control as it does after a link's end (LOSS-06). A holder that retakes asks by itself, once, as the session's new client opens, with a Retake for the control period it held when the stream ended ([#2139](https://github.com/jackgeek/climon2/issues/2139)): it is granted only if nobody controlled the session meanwhile, so a monitor that took control keeps it. Such a holder asks only for a session the hub monitor controlled when the stream ended and that it still shows with no selection change in between, and only where the relay gave fallen behind as the reason for the stream's end: after any other end of a client without a reconnect it takes nothing back. Without the capability, or without control, the relay only leaves, as before [#2127](https://github.com/jackgeek/climon2/issues/2127), and a holder that retakes takes nothing back. | [ADR 0019](../../../adr/0019-control-follows-showing.md) | Relay, Pair, Fault |

## Link loss and recovery

| ID | Setup and action | Required observable result | Decisions | Layers |
|---|---|---|---|---|
| LOSS-01 | Leave a link idle. Have the on-path proxy stop carrying bytes in one direction. Send one large record slowly. Feed unauthenticated bytes to a silent link. Have the relay take longer than 15 seconds to load a session's client library. Hold up either end's link thread. | Each end sends a keepalive, an empty unit on stream 0, after 5 seconds of sending nothing. An end that receives no authenticated unit for 15 seconds declares the link lost. Each authenticated unit resets the timer, so the slow record keeps the link. Unauthenticated bytes do not. Neither number is a setting. The relay sends its keepalives while the library loads, so the link stays up, and answers the stream once the library is loaded. An end that had sent nothing for 6 seconds, or heard nothing for 7.5, records it at DEBUG when that silence ends: once, with how long it was and the slowest thing the end's own thread did meanwhile, and no key, address or session content. | K1-4, W16 | Link, Pair, Fault |
| LOSS-02 | End a link in each way: loss, cut, hub monitor disconnect, replacement, clean relay stop and upgrade restart. The hub monitor controls the session it shows: in turn one with a local attachment, one with a local monitor watching, and one with nobody else. Repeat on a link without the `yield-v1` link capability in use. | The relay sends a deliberate Leave on every client instance and waits for each daemon to accept it. No session ends. On a link that carries Yield, the relay first yields each session it controls for the hub monitor, waiting for the answer at most `deadlines.operation_ms`, and leaves the others at once: control goes back to the local attachment, the local monitor's passive connection is not promoted and its session has no controller, and the session with nobody else runs detached. On a link without the capability the relay only leaves, at once, so the local monitor's passive connection is promoted, as before [#1312](https://github.com/jackgeek/climon2/issues/1312). The relay holds no instance through the gap. | L1-3, [ADR 0019](../../../adr/0019-control-follows-showing.md) | Relay, Pair, Fault |
| LOSS-03 | End a link while one session daemon does not accept the Leave. | The relay gives up on that daemon after `deadlines.leave_ms` from `relay.limits`. Its other Leaves are not delayed. Where the relay owes that session a Yield first (LOSS-02), it waits for the Yield's answer at most `deadlines.operation_ms` before the Leave. | L5 | Relay, Fault |
| LOSS-04 | Kill the relay outright while the hub monitor controls an ordinary session with no other participant. Kill it again while the hub monitor controls a session with a local attachment and has yielded that ordinary session and a kept one. | The ordinary session the hub monitor controls ends, as it does when a monitor is killed. Every other session is unaffected: the local attachment has control again, and the yielded ordinary session runs on. | L6, [ADR 0019](../../../adr/0019-control-follows-showing.md) | Pair, Fault |
| LOSS-05 | Drop a link while the hub monitor shows one of its sessions. Type, and send a Kill, as it drops. | Every remote session of that relay shows `Link lost` and keeps its history read-only. While the hub monitor redials, the session frame's read-only history tab reads `Link lost · Reconnecting... · read-only history` and the control slot `Read-only`. Input typed during the gap is discarded and never replayed. The Kill is never replayed; its outcome is learned after the reconnect. | L8, [#1455](https://github.com/jackgeek/climon2/issues/1455) | Monitor, Pair, Fault |
| LOSS-06 | Drop and restore a link while the hub monitor controls its selected remote session. Repeat with control lost to a local client before the drop, with a local client taking control during the gap, with another row selected, and with the selection moved to another row and back as soon as the link has ended, before and after the session's client has ended. Repeat the first case with a local session whose daemon connection drops. | The hub monitor takes control again by itself of the session selected when its client opens, in whichever order it hears that the link ended, that the client ended and that the relay linked again, and also from the local client that took control during the gap (owner decision, 2026-12-22, [#1963](https://github.com/jackgeek/climon2/issues/1963)). It takes nothing where a local client had taken control from it before the drop, whose take control screen shows, nor of a session not selected. A holder that retakes takes back only a session controlled at the drop, with a Retake that the session daemon grants only if nobody controlled the session meanwhile; it does the same after only the session's stream fell behind (LIM-15). | L9 | Monitor, Pair, Fault |
| LOSS-07 | Lose a link and refuse every redial. Then let a link connect and die at once, and let one stay up 15 seconds. End links with each close reason. Hold a dial's TCP connect open. | The delay doubles from `monitor.limits.retry.initial_ms` to `cap_ms`, with the configured jitter, kept per relay, with no end. It resets only after a link has stayed up 15 seconds. After on hold, cut, busy, replaced, incompatible and protocol violation the hub monitor redials every 60 seconds with jitter. A connect not complete in 10 seconds is a failed dial. After "forgotten" and after its own user's disconnect it never dials. | K5-10, U18, U21-22 | Contract, Pair, Fault |
| LOSS-08 | While a relay waits to redial, press Reconnect, and edit its address. Start a monitor with several remembered relays, one refusing. Suspend the timer across a pending redial. | Reconnect and an address edit dial at once. A starting monitor dials every relay it was not told to disconnect, at once. The refusing relay returns to the 60-second pace after that one dial. A pending redial keeps the wait it had left; nothing treats sleep specially. | K11-13 | Contract, Monitor, Pair |
| LOSS-09 | With the on-path proxy holding the old connection open and silent, dial again from the same hub monitor, stating the same [monitor instance ID](../../../../GLOSSARY.md#monitor-links). Drop a link while on hold is not set, then while several hub monitors are remembered. | The relay accepts the new connection in place of the old and closes the old with "superseded by your own new connection": superseding holds per monitor instance. It keeps listening, shows "Link lost, waiting for" the hub monitor, and never dials. A drop sets no hold, lifts none and forgets nobody. | U7, U19-20, W12 | Link, Pair, Fault |
| LOSS-10 | Drop a link while the hub monitor shows a remote session's annotations, with a field being edited. Change the annotations on the relay's machine during the gap, then let the link return. | The last values stay, read-only, and the drawer says `Not connected`; the draft stays visible but cannot be saved, and says `Not connected: changes not saved`. After the reconnect the new stream's first Annotations record replaces the stale values, including the change made in the gap. Nothing is replayed. | AN7 | Monitor, Pair, Fault |

## Authority and cut-off

| ID | Setup and action | Required observable result | Decisions | Layers |
|---|---|---|---|---|
| AUTH-01 | Start a relay with a remembered hub monitor and nobody at its terminal. | The hub monitor links with no prompt on the relay. Only a cut or a forget withdraws that consent. | U4-5 | Pair |
| AUTH-02 | While one hub monitor is linked, dial from a second remembered one, and from an unknown key. | The second, a monitor of another [hub home](../../../../GLOSSARY.md#monitor-links), is refused as busy, after it has authenticated. The unknown key learns nothing about whether anyone is linked. | U6 | Link, Pair, Fault |
| AUTH-03 | Cut a link. Dial from every remembered hub monitor. Lift the hold by accepting links, by a new pairing, and by stopping and starting the relay. Try to hold an idle relay. | Cut drops the link and puts the relay on [hold](../../../../GLOSSARY.md#monitor-links): every remembered hub monitor is refused and every pairing is kept. Each of the three actions lifts the hold. A relay the user starts always accepts links. The cut item exists only while a hub monitor is linked and reads "Accept links" on hold. | U8-9, RT11 | Relay, Pair |
| AUTH-04 | Close or refuse a link for each reason: cut, relay stopping, restarting for an upgrade, hub monitor forgotten, on hold, busy with another hub home, replaced, relay full, hub monitor stopped. End one with no reason. | Each deliberate close is one Close record with its reason code and no text, sent after the handshake. A refusal sends Close alone, with no Hello from the relay. The hub monitor shows the reason against that relay's sessions. An ending with no reason is "link lost". | U16, W10, W12 | Link, Pair |
| AUTH-05 | Disconnect a relay from the hub monitor, restart the monitor, then reconnect. | The link closes and the relay shows "hub monitor disconnected". The hub monitor does not dial that relay, across restarts, until its user reconnects it. Both actions are immediate, with no confirmation. | U17, ST10, D12 | Monitor, Pair |
| AUTH-06 | Link, open streams and take control of some sessions. Watch the relay's screen, its terminal's bell and the sessions themselves. | The relay shows the hub monitor's name, fingerprint, source address marked unauthenticated, time linked, and which sessions it has open and controls. It never shows session content. A new link rings no bell, raises no notification and writes nothing into a session; a timestamped event line records it. With several monitors of the hub home linked the screen reads as [HOME-07](#monitors-sharing-a-home) says; with one, as here. | U13, U15 | Relay, Pair |

## Pairing store

| ID | Setup and action | Required observable result | Decisions | Layers |
|---|---|---|---|---|
| STO-01 | Pair, then read `links/` on each machine. Kill each program during a write. | The relay holds `relay-identity.json`, `hub-monitors.json` and `relay.listen` (the addresses it last listened on); the hub monitor holds `relays.json`, with the specified fields. Private keys are plain owner-only files. A write goes to a temporary file and is renamed, so an interrupted write leaves the old file or the new one. | ST2-5 | Contract, Pair, Fault |
| STO-02 | Damage each store file, make each one unreadable, and remove the relay's identity. Run every link command, the monitor and the relay. | A damaged file is an explicit error and never read as empty. Every link command fails with 125 and says why. A file whose open or read failed is an [unreadable store](../../../../GLOSSARY.md#monitor-links), not a damaged one: every link command fails with 125, naming the file and the operating system's error, and a relay does not start. A missing identity is created only on a relay's first start; with a new identity, every hub monitor sees a different relay and must pair again. | ST5, CM20, [#778](https://github.com/jackgeek/climon2/issues/778) items 1-2 | Contract, Relay, Fault |
| STO-03 | Forget a hub monitor on the relay while it is linked, and while it is offline. | A live link closes at once with "hub monitor forgotten". An offline hub monitor gets "not paired" on its next dial. Either way every running monitor of its home stops redialling, and the record is kept, shown as `Pair again`. | ST8, W11 | Link, Pair |
| STO-04 | Forget a relay on the hub monitor while linked, while the relay is unreachable, and by command with no monitor running. | The hub monitor deletes its record and its keypair for that pairing. A live link closes with "forgotten by the hub monitor" and the relay drops its entry. Otherwise the relay keeps a stale entry that links nothing, until its user forgets it. | ST9, P18, CM16 | Monitor, Pair, Fault |
| STO-05 | Start two monitors in one home and open both links dialogs. Pair, edit, disconnect, reconnect and forget from one dialog and by command. Leave an edit form open in one while renaming in the other, then submit an address change. Act on a relay forgotten meanwhile. Reconnect, by command and from one dialog, a relay both monitors wait to dial again after a lost link, and one they are linked to that is lost later. Start a monitor after a reconnect. Edit the address of a relay while a monitor dials the old one, and while it is linked. | Both monitors have the full dialog and the ordinary status strip. Each follows every change within one second and applies it to its own link. The form writes only the fields its user changed. The act on the forgotten relay is refused as no longer remembered. No `links/monitor.lock` is made. Each reconnect raises the record's `reconnects` counter, and a record without it reads as zero. Every monitor waiting to dial again has started its dial within one second of the store write, with its backoff not started afresh, whichever way the reconnect came; one linked uses it up, so a link lost later waits its backoff; one started later does not dial because of it. An address edit abandons a dial under way within one second and dials the new address; a linked monitor keeps its link. | M1, M6, M7, M8, [#776](https://github.com/jackgeek/climon2/issues/776) | Monitor, Pair |
| STO-06 | With a monitor running, pair, forget and disconnect by command. Pair by command with no monitor running, then start one. | Every running monitor notices each change: it dials the new relay and closes its own link with the forgotten or disconnected relay. A pairing command completes the first handshake, closes that link with "hub monitor disconnected" and leaves the record connected, so the next monitor dials it. | ST14-15 | Pair |
| STO-07 | List pairings on both sides. Link a hub monitor with the stored last-linked time absent, a minute old, and more than a minute old. | Each side shows the other's name, fingerprint, pairing date and when it last linked. The hub monitor also shows the address and link state. The relay shows the name each hub monitor suggested and offers no rename. On the hub, the last-linked time is when a monitor of the home last established a link, to within a minute: a link-up writes it only when the stored value is more than a minute old, or absent, and every display shows the store's value. | ST7, [#786](https://github.com/jackgeek/climon2/issues/786) | Monitor, Relay |
| STO-08 | Under running monitors, one relay linked and one waiting to redial, damage the store, then make it unreadable, storing a change while each lasts. Start a monitor on a store it can't read. Remove the store for one look, and for two. | Every linked relay stays linked and every waiting one keeps dialling on its last-known record. At the first good look the change stored meanwhile is followed. The log has one warning when looks start failing and one line when they recover, however many looks fail. A monitor started on the store has no relays, keeps looking and picks them up at its first good look. A store missing for one look ends no link; one missing for two ends them. While looks fail, the links dialog's message line, one notice toast and the status drawer's links slot say so. | [#778](https://github.com/jackgeek/climon2/issues/778) items 3-5, [#838](https://github.com/jackgeek/climon2/issues/838) | Monitor, Fault |
| STO-09 | Refuse the store's writes. On the hub, let a link thread write the last-linked time and the forgotten-by-relay mark, then pair, forget, disconnect, reconnect and edit an address. On the relay, link a remembered hub monitor, then pair a new one. | A write a link thread makes never costs a link: the refusal is logged and the thread carries on. A write the user asked for fails with the error, naming the file. A relay whose link-up write of the last-linked time and the hub monitor's name is refused logs it and keeps the link; its remembered pane shows the older day and name until the next link-up. A refused write while pairing fails the pairing. | [#778](https://github.com/jackgeek/climon2/issues/778) items 7-8 | Relay, Monitor, Fault |

A store's file has three outcomes when it is there
([#787](https://github.com/jackgeek/climon2/issues/787)): it is read; it is
damaged, when it was opened and found wrong; or it is unreadable, when the
open or the read itself failed. The two failures are told apart by what was
observed, never by an error code, and neither is read as an empty store. On
Windows a read that another program's hold on the file refuses is tried
again for one second first
([ADR 0013](../../../adr/0013-windows-link-security.md), decision 3). No
test waits out that second to prove it: the bound is proven on a clock the
tests move, and each test makes its own unreadable file.

Each monitor reads the store in one place
([#788](https://github.com/jackgeek/climon2/issues/788)): a watcher looks
every quarter second, and at once after the monitor's own writes, and
publishes each good look as a whole snapshot that its link threads read. A
failed look publishes nothing, so no link thread ends because of the store.
STO-08 is built at the Monitor and Fault layers, each failure made by the
test on a links' clock it moves; that a store missing for exactly one look
ends nothing is proven on the watcher itself, since no test can make a file
missing for exactly one look. STO-09 is built at the Relay layer for the
relay's half, and at the Monitor and Fault layers for the hub's
([#789](https://github.com/jackgeek/climon2/issues/789)): a refused
last-linked write is logged and keeps the link, and a refused
forgotten-by-relay mark is logged and tried again a minute later on a
links' clock the test moves. The hub's writes are refused by a folder
standing where the store's lock belongs, so reads still succeed.

While looks fail, the links dialog says so, naming the file and the error,
and so do a notice toast and the band's links slot: at once for a damaged store, and once looks have failed
for five seconds on the links' clock for an unreadable one. The first good
look clears it. It is no link state
([#789](https://github.com/jackgeek/climon2/issues/789); resolution
[#778](https://github.com/jackgeek/climon2/issues/778), item 6).

## Relay interface

| ID | Setup and action | Required observable result | Decisions | Layers |
|---|---|---|---|---|
| RLY-01 | Start the relay with `c2 relay` and `c2 r`, without a terminal, twice in one home, in two homes, and on a port already in use. Run `c2 exec`, the monitor and an install without starting one. Leave it with no sessions, link or pairing. | Both commands run `climon2-relay` from the CLI's own version. It refuses to start without a terminal. A second start in the same home fails and names the running relay; two homes run two relays. The listener is bound once at start and a bind failure is a start failure. Nothing but the command starts a relay, and an idle relay keeps running. | X1-2, X4, X7, X9-11 | Relay |
| RLY-02 | Stop the relay from its menu, with SIGTERM, and by closing its terminal, each while linked. Start it with an unknown flag and with each start failure. | Each stop is clean: the link closes with its reason and sessions keep running. The statuses are 0, 143 and 129. A usage error is 2. Any other start failure is 125, with the reason and the log file's name on stderr after the terminal is restored. A clean stop names no log. | X8, CM5, R3 | Relay, Pair |
| RLY-02-W | On Windows, stop the relay from its menu, with a Ctrl+C and a Ctrl+Break console event, and by closing its console, each while linked. Start it with an unknown flag and with each start failure. | Each stop is clean, as in RLY-02, and the relay sends the link's Close before Windows ends a closing console. The statuses are 0, 130, 130 and 129; there is no 143. A usage error is 2 and any other start failure 125, as in RLY-02. | X8, CM5, R3, M10, M12, M118 | Relay, Pair |
| RLY-03 | Start the relay in a new home with no listen value, then with `--listen` and with its short form `-l`, then with `--listen` repeated for an IPv4 and an IPv6 loopback, then again with no flag, with one address given twice, and with a flag on a port another program holds beside one that is free. Damage the remembered addresses. Make them unreadable and start with no flag, with one, and for an upgrade restart. Give an IPv4 literal, an IPv6 literal, port 0, a host name and a missing port. | In a new home the default is `127.0.0.1:7222`. A repeated `--listen` listens on every address given, each taking connections, and the screen shows them all; an address given twice is a usage error. With no flag, the relay listens on the addresses the home's last relay listened on; the flags override them and are remembered once all are bound. One refused bind refuses the start, naming that address, lets the others go and remembers nothing; damaged remembered addresses fall back to the default and are replaced. Remembered addresses that cannot be read are left as they are: that run uses the default, or the flags' addresses without remembering them, and the events pane and the log say so. An upgrade restart keeps its addresses and does not read them. With port 0 the port actually bound is remembered and shown. IP literals with a port are accepted; a host name or a missing port is refused. | CM1-4, [#1279](https://github.com/jackgeek/climon2/issues/1279) | Contract, Relay |
| RLY-04 | Drive the relay through each state: listening, pairing, linked, link lost, on hold, incompatible and restarting. | The top row is a coloured status bar naming the state, with the specified detail on the row under it. Three panes are always visible: sessions served, remembered hub monitors, and events. Unlinked, the sessions pane says the relay is not looking at sessions. The bottom row lists one letter per action. With several monitors of the hub home linked the screen reads as [HOME-07](#monitors-sharing-a-home) says; with one, as here. | X3, RT1-9 | Relay |
| RLY-05 | Open pair, forget and stop, linked and unlinked. | Pair shows the PIN, the listen address as a hint, the time left and the attempts left. Forget lists the remembered hub monitors, asks "are you sure" and says what forgetting does. Stop asks for confirmation, defaulting to Cancel, only while a hub monitor is linked. With several monitors of the hub home linked the stop box reads as [HOME-07](#monitors-sharing-a-home) says; with one, as here. | RT10, RT12-13 | Relay |
| RLY-06 | Look for any way to control or query a running relay from another terminal. | There is none: no control socket and no stop, status or forget command. The relay's screen is its only control surface. | X5 | Relay, Docs |

## Sessions drawer and links dialog

These rows state the monitor interface: the
[sessions drawer](../monitor/sessions-drawer.md) in place of the selector,
the links slot, and the
[links dialog](../monitor/links-dialog.md) restyled with relay commands
([#838](https://github.com/jackgeek/climon2/issues/838)). PAIR-01, PAIR-04, PAIR-09, STO-08 and HOS-01 were
reworded with them.
[#1455](https://github.com/jackgeek/climon2/issues/1455) reworded SEL-07, and
LOSS-05 in [Link loss and recovery](#link-loss-and-recovery), for the read-only
history tab that replaces the `Reconnecting...` overlay; SEL-04 for the
machine chip, the label without a machine and the new row layouts; SEL-06,
SEL-09 and HOS-01 for the band that replaces the status drawer; and STR-06 for
the take control screen.

| ID | Setup and action | Required observable result | Decisions | Layers |
|---|---|---|---|---|
| SEL-04 | Show local sessions and sessions from two relays in the small and the large sessions drawer. Search by machine name. | One list in the existing order. A small row shows a remote session's machine as plain bright black text at the right of its third line and nothing for a local one; the large drawer has a machine column after the title while a relay is remembered, blank for a local session and the relay's name for a remote one. A remote session's label in the band carries no machine; its toasts show the machine as a chip before the label, and the large drawer's machine column shows it as a chip too. The search matches as the sessions drawer's does, against `status machine: name • title` for a remote session, so a machine name finds that relay's sessions. | S1, [#838](https://github.com/jackgeek/climon2/issues/838) | Monitor |
| SEL-05 | Bring each relay's link down for each reason, with the small and the large drawer open. | Its rows read `Link lost`, `On hold`, `Relay full`, `Upgrade` or `Disconnected` in both layouts, in their state colours, with every close reason mapped onto one of them. They sort where Disconnected rows sort. Final rows keep their outcome. | S2, [#838](https://github.com/jackgeek/climon2/issues/838) | Monitor, Fault |
| SEL-06 | Highlight a row whose link is down in the large drawer, then one whose link is up; open the small drawer and close every drawer. | The large drawer's links strip shows the relay's name, the reason and what happens next, otherwise one state mark per relay; the small drawer has no strip. Whatever drawers are open, the band's links slot shows which machine the selected session comes from, with the down relay's mark in the colour of `Link lost`, and a click on it opens the links dialog. | S3, [#838](https://github.com/jackgeek/climon2/issues/838), [#1211](https://github.com/jackgeek/climon2/issues/1211) | Monitor, Fault |
| SEL-07 | Select a row whose link is down, while the hub monitor is redialling and while it is not. | Its retained history opens read-only; the status slot shows its label, the control slot reads `Read-only`, and the error slot names the relay and the reason. The session frame's read-only history tab reads `Link lost · Reconnecting... · read-only history` only while redialling; otherwise it reads `<label> · Not reconnecting: <why> · read-only history`, naming the reason. | S4, [#1455](https://github.com/jackgeek/climon2/issues/1455) | Monitor, Fault |
| SEL-08 | Pair with a relay, keep its suggested name in the naming form, then rename it with Edit relay. | The name defaults to the relay's hostname, which arrives inside the encrypted link. The user's chosen name never crosses the link. | S5 | Link, Monitor |
| SEL-09 | Look for link actions in the sessions drawer and the band. | They gain none, beyond the links slot opening the dialog. Pair, edit, disconnect, reconnect and forget are the links dialog's relay commands and `c2 monitor` commands. | S6, [#838](https://github.com/jackgeek/climon2/issues/838) | Monitor |
| DLG-01 | Run "Monitor links" over a session and over the small sessions drawer, with relays in each state and with none, chrome on and off. Open the palette over it. | The dialog opens as a centred modal panel with one row per relay: name, state, release version, address and when it last linked. The states are Linked, Link lost, On hold, Relay full, Upgrade, Disconnected, Dialling, Pair again and No transport (its plugin is not loaded and nothing else can use its address), each but Linked in its state's colour. A detail strip gives the highlighted relay's fingerprint, pairing date, and the reason and next step when its link is down. With no relays it explains how to get a PIN. The relay commands that apply are always-shown buttons; the palette over the dialog runs them, and elsewhere shows them unavailable. Escape closes it. | D1-5, [#838](https://github.com/jackgeek/climon2/issues/838), [#2403](https://github.com/jackgeek/climon2/issues/2403) | Monitor |
| DLG-02 | Edit a relay's name and address. Forget one. Give a relay another's name, and the name `local`, in the dialog and with `c2 monitor edit`. Disconnect one. | One form changes the name and the address, its fields drawn as the annotations editor's with the cursor shown, and no change needs a PIN. A name already in use is refused, and so is `local` in any letter case, with the reason. Forget asks in a confirmation, defaulting to Cancel, and says what it does. Disconnect acts at once. | D9, D11-13, [#838](https://github.com/jackgeek/climon2/issues/838), [#861](https://github.com/jackgeek/climon2/issues/861#issuecomment-7622684574) | Monitor |
| DLG-03 | Do each relay command's action with a `c2 monitor` command instead. | Each command has the same effect as the relay command, including the unique-name rule. | D15 | Contract, Pair |

## Commands and configuration

| ID | Setup and action | Required observable result | Decisions | Layers |
|---|---|---|---|---|
| CMD-01 | Run each `c2 monitor` verb by its full name and one-letter shortcut, bare `c2 monitor`, and an unknown verb. | Each verb works under both spellings. The bare command still starts the monitor. An unknown verb is a usage error with status 2. | CM6 | Contract, Pair |
| CMD-02 | Run `edit` with a name, an address, both and neither. Name a relay by exact name, by fingerprint prefix, ambiguously, and where one relay's name is another's fingerprint prefix. Use a host name as an address and change what it resolves to. | `edit` needs at least one flag. A relay is its exact name or an unambiguous fingerprint prefix, and the name wins a clash. No match, or several, fails with 125 and lists the matches. A host name is resolved at each dial. | CM7-9 | Contract, Pair |
| CMD-03 | Run `edit`, `disconnect`, `reconnect` and `forget` with and without a monitor running, including when nothing would change, and `reconnect` on a relay showing `Pair again`. | Each returns once the store is written, dials nothing and prints nothing. A command that changes nothing exits 0. `forget` asks nothing. `reconnect` on `Pair again` fails with 125 and says to pair. | CM16-19 | Contract, Pair |
| CMD-04 | Run `c2 monitor list` and `list --json` (or `-j`) with two monitors in different states, with one killed outright, with one suspended, with a relay disconnected, with none running, with a running monitor's status file of another version or damaged, with two `list` runs at once, and with an earlier build's `links/links-status.json` and `links/monitor.lock` left behind. | The columns are NAME, MONITOR, STATE, VERSION, ADDRESS, LAST LINKED and FINGERPRINT. Each running monitor gives each relay a row of its own, by process ID, with its own state, release and reason, derived by the monitors' display function from its status file; a monitor with no report yet shows `Dialling`. A killed monitor gives no row. A relay the store marks, and every relay while none runs, has one row with `-` under MONITOR. A monitor whose file is more than 15 seconds old, on a clock the test moves, shows `Not responding` and `-` for VERSION. A file of another version shows `-` for STATE; a damaged one `-` for STATE and MONITOR, with one warning in the CLI log, and `list` exits 0. `list` deletes no file and never takes a lock, and two runs never show each other. JSON keeps each relay's store fields, its `state`, `version` and `why` only what the store says, and adds `monitors` of `{pid, instance, state, version, why}`. The earlier build's files are ignored. | CM21-23 | Contract, Pair |

## Records and secrets

| ID | Setup and action | Required observable result | Decisions | Layers |
|---|---|---|---|---|
| LOG-01 | Run a relay, a hub monitor and each link command, then read the logs. | The relay writes one general log per run under a `relay` role. The hub monitor's link records are in its monitor log and each command's in the CLI's general log. The existing level, size cap and seven-day deletion apply unchanged: a general log is deleted only once its process has ended, however long a running relay or hub monitor has been quiet ([#482](https://github.com/jackgeek/climon2/issues/482)). | R1-2 | Relay, Pair |
| LOG-02 | Produce more than 200 events on a relay across midnight, then restart it. | Every events-pane line is also an INFO record. The pane keeps the last 200 lines, starts empty on every start, and shows local `HH:MM:SS`, with the date on lines from an earlier day. The log stays UTC. | R4-5 | Relay |
| LOG-03 | Do everything a relay records: start, stop, each invitation outcome, a failed attempt, link up and ended, each refusal, cut, accept, forget, a violation, an upgrade restart. Open, control and kill sessions from the hub monitor. | Each has its INFO record with the specified fields. Session activity is recorded by session id only: streams opened and closed, control gained and lost, and Kill requests. A record about one connection also carries `monitor` and the counts that [HOME-11](#monitors-sharing-a-home) gives. | R6-7, G1-G3 | Relay, Pair |
| LOG-04 | Flood the relay with connections that fail before authentication. Redial repeatedly from a refused hub monitor, and repeat one violation. | Unauthenticated failures are counted, with at most one summary line a minute and individual lines only at DEBUG. A repeated refusal or violation is recorded once, then counted until the reason changes or that hub monitor links. Refusals are counted for the hub home and the reason, as [HOME-11](#monitors-sharing-a-home) says, with `Relay full` among the reasons. Failed pairing attempts stay individual. | R8-9, G4 | Relay, Fault |
| LOG-05 | Start a relay, end a link, run it idle past 24 hours, and fill its log to the cap. | The effective `relay.limits` and release constants are logged once at start. Each ended link leaves one line of counters. A "still running" record is written every 24 hours. Reaching the cap is said once in the events pane. The screen shows neither limits nor counters. | R10-13 | Relay, Fault |
| LOG-06 | On the hub monitor, pair, link after several failed dials, lose the link, and use each link action. | INFO records cover pairing results, link up with the number of dials, link ended with its reason, the first failed dial after a loss, each action and each violation. Later failed dials appear only at DEBUG. Each ended link leaves one line of counters. Each monitor also writes the first 8 hexadecimal digits of its monitor instance ID once when it starts, and records a `Relay full` refusal as it records the others ([HOME-11](#monitors-sharing-a-home)). | R14-15, G5 | Monitor, Pair |
| LOG-07 | Link with stand-ins whose suggested names hold control characters, escape sequences and more than the fixed length. | Each name is logged and shown with control characters removed and cut to the fixed length. Arguments, working directories, environment values, session content and copied text appear in no log at any level. | R16, R18 | Monitor, Relay, Fault |

## Hostile relay

A compromised relay may lie about its own sessions and nothing else. These
scenarios run a hub monitor against a link peer stand-in in the relay's role
and check the hub monitor's host terminal with the terminal oracle.

| ID | Setup and action | Required observable result | Decisions | Layers |
|---|---|---|---|---|
| HOS-01 | Send escape sequences and control characters in the relay's name, session titles, commands, arguments and working directories. | They reach the sessions drawer, the band, the links dialog and its forms, toasts and logs as inert text. The host terminal receives none of them as sequences. | T9, R18, [#838](https://github.com/jackgeek/climon2/issues/838) | Monitor, Fault |
| HOS-02 | Break the protocol on one link while the hub monitor holds other links and local sessions. | That link closes with its reason. The monitor keeps running and its other links and local sessions are unaffected. | T9, LM9 | Monitor, Fault |
| HOS-03 | Send copy notices, repeatedly and stating every size. Send copy bytes that no pull asked for, more than a pull's answer stated, and fewer. | Nothing reaches the host clipboard until the user runs the copy command and the whole copy has arrived, and the copied text is never drawn. A notice never causes a pull. Bytes that follow no pull of the copy command's are discarded; bytes past the stated size end that run with a notice and write nothing; a copy that ends short writes nothing. | T9, C11 | Monitor, Fault |
| HOS-04 | Advertise session ids that match another relay's sessions and local sessions, and send records for streams the hub monitor never opened. | No session of another relay, and no local session, changes row, content, status or control. | T9, A | Monitor, Fault |
| HOS-05 | Feed arbitrary bytes to every decoder in the link code, from a recorded seed and for a bounded number of cases, in the ordinary test run. | No decoder panics, reads past its input or allocates beyond its stated bound. Coverage-guided fuzzing is not a gate. | T9, T5 | Link |
| HOS-06 | Send Annotations records with a name of 65 scalar values, a note of 4,097 bytes, a control character or escape sequence in the name, one in the note other than line feed and tab, a colour of 17, a present empty value and invalid UTF-8. Send one before Initial metadata and one on a stream that did not select the family. Then send a valid name and note at their limits. | Each bad record ends only its own stream, which the hub monitor closes as a stream violation; nothing is truncated, and the link and other sessions carry on. The record at the limit is accepted and its text reaches the drawer and the sessions drawer as inert text. The host terminal receives no sequence. | AN5, T9 | Link, Monitor, Fault |

## Monitors sharing a home

Every monitor of a climon2 home links with the home's relays, as
[Every monitor of a home sees and drives remote sessions](https://github.com/jackgeek/climon2/issues/705)
specifies. Its scenarios are numbered `HOME-nn`, and each is added here by
the pull request that proves it.

These scenarios name the decisions of that specification by its own keys,
which are not the keys of [Sources](#sources):

| Key | Resolution |
|---|---|
| A | [Relay admission of several monitors of one hub home](https://github.com/jackgeek/climon2/issues/684) |
| M | [The pairing store and links dialog with several monitors](https://github.com/jackgeek/climon2/issues/685) |
| R | [Link revision 1 for several monitors of one hub home](https://github.com/jackgeek/climon2/issues/687) |
| V | [The relay's dashboard with several monitors of one hub home](https://github.com/jackgeek/climon2/issues/688) |
| G | [What the relay and monitors log with several monitors linked](https://github.com/jackgeek/climon2/issues/689) |

A [linked monitor](../../../../GLOSSARY.md#monitor-links) is one monitor
of a hub home, as a relay sees it. Up to 8 link with one relay, and the
[link peer stand-in](../../../../GLOSSARY.md#testing) plays them in the Link
and Relay layers, each with a
[monitor instance ID](../../../../GLOSSARY.md#monitor-links) of its own.

| ID | Setup and action | Required observable result | Decisions | Layers |
|---|---|---|---|---|
| HOME-01 | Run two monitors of one home against a relay with sessions. Open the same session in both. Take control from each in turn; type, resize, kill and delete from each. | Both list the relay's sessions. Each has its own client instance on the session's daemon. The most recent takeover wins, and every action works from either monitor as for a local session. | A11, parity, control | Monitor, Pair |
| HOME-02 | While one monitor controls a remote session, exit a second, kill a third outright and suspend a fourth. Then start a new monitor. | The controlling monitor is unaffected and the relay stays linked. The relay leaves only the ended connection's client instances. The new monitor links with no PIN. | A3, A9, A10 | Pair, Fault |
| HOME-03 | Exchange Hello in both directions. Send a Hello without the Monitor instance field. | Hello ends with 16 bytes of monitor instance, with no length prefix, matching the documented example. A monitor sends the same random value on every dial; the relay sends zeros, which the hub monitor ignores. A Hello without the field is a protocol violation. | R1-R4, R9 | Link, Contract |
| HOME-04 | Redial from one monitor instance with the on-path proxy holding its old connection open. Dial from a second instance. Link 8, dial a ninth, then end one. With 8 linked, redial one of them. Dial while not paired, on hold and busy. | The same instance supersedes its old connection with reason 9; a different one joins. The ninth is refused with reason 10, shows `Relay full` and redials every 60 seconds, then links once one leaves; its reason names `c2 monitor list`. The redial at 8 supersedes and is not refused. The checks run: not paired, on hold, busy, supersede, full. | A1, A2, A4, R5, R6 | Link, Relay, Fault |
| HOME-05 | Exhaust `relay.limits` from one monitor, then open a stream from another. From a stand-in, advertise and queue control traffic past the per-connection bounds on one connection while another is linked. | The second monitor's stream is refused and shows `Awaiting resources` in that monitor only, its reason naming `c2 monitor list`. The 128 advertised sessions, the control queue bounds, the largest record and stream credit apply to each connection separately. | A5, A6 | Link, Pair, Fault |
| HOME-06 | With several monitors linked: cut, forget, stop, restart for an upgrade, and pair anew. Dial from every monitor while on hold. Dial from a second hub home while one connection is up, and during a new pairing's reservation. | Each act closes every connection of the hub home with its reason. A hold refuses them all. The other hub home is refused as busy while at least one connection is up. The reservation admits every monitor of the newly paired home and nobody else. | A7, A8, R7 | Relay, Pair |
| HOME-07 | Drive the relay with one, two and eight linked monitors. Open and control sessions from several. End them one by one. Open the stop box. | The status bar, detail row, session marks with their digit, remembered pane, event lines and stop box read as V1 to V8 specify. With one monitor every text is today's. `Link lost, waiting for` shows only when the last one ends. No monitor is told from another. | V1-V8, A9 | Relay |
| HOME-08 | Pair from one monitor's dialog with two running, and by command with none. Close every monitor, then start one. Pair again while two are linked. Link from several monitors in turn. | The pairer reports `paired` after its own first pinned-key handshake, then every running monitor dials. The monitor started later links with no PIN. After pairing again both redial at once, not after 60 seconds, and the name and address are kept. `last_linked_at` is when a monitor of the home last linked, to within a minute, and never moves backwards; every monitor and `c2 monitor list` show the same last-linked day. | M2, M3, M4, [#786](https://github.com/jackgeek/climon2/issues/786) | Pair |
| HOME-09 | Forget the home on the relay while several monitors are linked, and while one is in backoff and none is linked. Start a monitor afterwards. Mark the record while a monitor is linked. Pair again. | Every monitor shows `Pair again` and stops redialling within one second of the first learning it, including the one in backoff and the one started later. A linked monitor keeps its link when another marks the record, shows `Pair again`, logs one warning, and stops for good when the relay's Close arrives. The new pairing clears it for all. | M5, [#782](https://github.com/jackgeek/climon2/issues/782) | Monitor, Pair, Fault |
| HOME-11 | Link and end several monitors, cut, forget, refuse a ninth repeatedly, open and control sessions, pair again, and read both logs. | Per-connection records carry `monitor`, the first 8 hexadecimal digits of the monitor instance, and link up and ended carry the count linked. Paired, forgotten, cut, hold and "relay link lost" are one record per hub home. A repeated refusal is counted per hub home and reason. Each monitor logs its instance once at start. | G1-G7 | Relay, Pair |
| HOME-12 | With a relay linked, disconnect and reconnect it between two looks. Forget a relay and pair it again within one look; then forget one in one look and pair it again in a later one. | The relay stays linked and shown as Linked. A relay forgotten and paired again within one look is dialled at once with the new keypair, its backoff started afresh. One forgotten in one look and paired in a later one is dialled by a new link thread while the old one may still be closing. | [#775](https://github.com/jackgeek/climon2/issues/775) item 7, [#785](https://github.com/jackgeek/climon2/issues/785) items 1-2 | Monitor |

Built so far: HOME-04 at its three layers, HOME-05 at the Link layer, and
HOME-06 and HOME-07 at the Relay layer
([#708](https://github.com/jackgeek/climon2/issues/708),
[#713](https://github.com/jackgeek/climon2/issues/713)), where stand-ins
play the linked monitors. HOME-07's session marks are proven on Windows,
where two stand-ins open and control a real session of a packaged relay,
and where two packaged monitors of one home do the same in HOME-01. Every
monitor of a home now holds its own links
([#709](https://github.com/jackgeek/climon2/issues/709)), so packaged
monitors of one climon2 home play HOME-01 at the Monitor and Pair layers,
HOME-02, HOME-05 and HOME-06 at the Pair layer, and the part of LIM-09 that
says no other monitor of the home is told of a refused stream. The M
decisions also rewrite STO-05 and amend STO-03 and STO-06, in
[Pairing store](#pairing-store). A pairing belongs to the home
([#710](https://github.com/jackgeek/climon2/issues/710)), so packaged
monitors play HOME-08 and HOME-09 at the Pair layer. The dialog pairing of
HOME-08, with two monitors running, is the one STO-05 makes.

HOME-11 is built at the Relay and Pair layers
([#714](https://github.com/jackgeek/climon2/issues/714)), and with it the G
decisions amend LOG-03, LOG-04 and LOG-06 in
[Records and secrets](#records-and-secrets). In the relay's log, every
record about one connection has a `monitor` field:

- "relay link up" also has `monitors`, the number of monitors linked now.
- "relay link ended" has `why`, and `monitors`, the number still linked.
- "relay link counters" and the session records have it too, and so does
  the record of an events-pane line that is about one connection.

A cut, a forget and a new pairing that replaces the link each write their
one record for the hub home, then one "relay link ended" for each
connection they closed. The daily "relay still running" record gives the
number of linked monitors in `links`, as in `linked to laptop, 2 monitors`.
The Relay layer plays eight monitors with stand-ins and refuses a ninth.
The Pair layer runs three packaged monitors of one home, and checks that
the digits each wrote in its own log are the ones the relay wrote of its
connection.

HOME-12's second half, a relay forgotten and paired again, is built at the
Monitor layer ([#788](https://github.com/jackgeek/climon2/issues/788)). Its
first half is built there too
([#789](https://github.com/jackgeek/climon2/issues/789)): a relay's link
thread is the only writer of its live state, and every display is one pure
function of the record as last read and the thread's last report, so a
disconnect and a reconnect that the roster sees and the link thread does
not leave the relay shown as Linked. The roster's own look is driven by
hand, so no clock bounds it. HOME-09's linked monitor that keeps its link
on the mark is built at the Monitor layer.

HOME-02 is built at the Fault layer too
([#763](https://github.com/jackgeek/climon2/issues/763)). The monitor
killed outright and the one suspended are the faults: a kill signal, or
`TerminateProcess` on Windows, and a stop signal, or every thread
suspended on Windows. The relay's clock and every monitor's links' clock
stand still from before each process starts, so the suspended monitor's
last unit is heard at 0. With the relay's clock at 14.999 seconds its log
shows both remaining links kept, and the controlling monitor types; at 15
seconds the relay ends the silent link alone, with one monitor still
linked. A release archive has no hook, and there the loss is only waited
for.

Each running monitor writes its own status file in `links/status/`
([#792](https://github.com/jackgeek/climon2/issues/792)): its process ID,
its monitor instance ID and what each relay's link thread last reported,
typed, rewritten on every change and otherwise every 5 seconds, proven on a
clock the test moves at the Monitor layer. A starting monitor deletes a
killed monitor's files, and a monitor that leaves cleanly leaves none.

CMD-04 is built at the Contract layer, where the test writes each status
file and holds each lock, and at the Pair layer
([#793](https://github.com/jackgeek/climon2/issues/793)). `list` tests each
lock with a shared try-lock, a mode the platform lock gained, so it never
takes a monitor's lock and two runs never take each other for a monitor.
The 15-second bound is proven at the Contract layer on a clock the test
moves; at the Pair layer a suspended monitor shows `Not responding` once 15
seconds have passed. The reasons with `Relay full` and with `Awaiting
resources` from the relay's budget name `c2 monitor list`, checked at the
Monitor layer for HOME-04 and HOME-05.

HOME-09 is built at the Fault layer too: a link peer stand-in plays the
relay, so the test decides when its Close comes, and the test marks the
record as the monitor answered "not paired" does. The linked monitor keeps
its link, shows `Pair again` and logs one warning; when the stand-in closes
the link as "not paired" it ends and the monitor dials no more. Like the
other Fault rows it runs where the Relay and Pair scenarios run.

STO-05 and HOME-09 say each monitor follows a change within one second.
Each monitor's watcher reads the store again every quarter of a second on a
clock of its own, and its link threads act on each new look at once: while
a link is up, while it waits to dial again, and while a dial is under way
([#762](https://github.com/jackgeek/climon2/issues/762),
[#788](https://github.com/jackgeek/climon2/issues/788)). A link thread has
no wait of its own between looks. The second is proven at the Monitor layer
on clocks the test moves: the watcher's clock and the links' clock both
stand still, so no look comes and no backoff ends by themselves. The test
stores a reconnect, sees no dial, moves the watcher's clock on by one
second, and the waiting monitor then dials. In the packaged tests the
watcher runs in real time, and the links' clock stands still in a test
build, so a wait of 60 seconds never ends and a dial that nobody answers
never gives up. A monitor that then stops waiting, or abandons its dial,
did so because of the change in the store. The packaged tests wait for each
effect without a time bound ([Durations](#durations)).

A reconnect reaches every monitor through the store alone
([#790](https://github.com/jackgeek/climon2/issues/790)): it raises the
relay's `reconnects` counter, and a link thread that waits to dial again and
reads a new value dials at once, while one that is dialling or linked takes
the value as used up. The links dialog's Reconnect writes the store as the
command does, and wakes nothing inside its own monitor. A change of address
abandons a dial under way to the old address, and leaves an established link
alone.

## One link implementation

The map requires the code that speaks between a relay and a hub monitor to be
the same on every platform, so that evidence from one operating system holds
for every pairing of them. A **platform seam** is the interface behind which
climon2 keeps code that differs by operating system
([ADR 0003](../../../adr/0003-platform-and-shell-seams.md)).

| ID | Setup and action | Required observable result | Layers |
|---|---|---|---|
| ONE-01 | Run the workspace test that reads `cargo metadata` ([ADR 0004](../../../adr/0004-crate-layout-and-dependency-direction.md)), extended for `climon2-link`. Run its checker against sample crates that each break one rule. | The test fails when `climon2-link` depends on anything outside its allowlist, which holds no `climon2-platform`, no operating-system or socket crate and no async runtime. It fails on any `cfg` that names an operating system, family or architecture, and on any use of `std::net`, `std::os`, `std::fs`, `std::process`, `std::env` or the standard clocks. Each sample crate is rejected for its own rule. | Contract |
| ONE-02 | Inspect how the link code obtains time and randomness. | Both arrive only as inputs from the caller. ONE-01 rejects any other source. | Contract, Link |
| ONE-03 | Run one shared contract suite per seam (sockets, key storage, randomness and clock) against each platform's implementation, in that platform's own test job. | Every implementation passes the same suite, with no link code and no second machine. Key files are owner-only, writes are atomic and a damaged file is an error. A listener honours the connect and opening deadlines. Randomness comes from the operating system's generator. | Contract |
| ONE-04 | Run the Link layer and replay every fixture in every platform's test job, including Windows. | The same tests pass on every platform with no platform-specific expectation. | Link |

`climon2-link` is not required to build without the standard library. That
would be a stronger proof, but it would constrain the choice of cryptographic
crates, which is left to the implementation.

### What Windows runs

The Windows test job runs the whole Link layer and replays every fixture,
which proves the link code is the same there. It also runs the seam suites,
the Relay and Pair scenarios specified under [Windows](#windows), and the
hub-side replay of every platform's content fixtures, Windows' own among them
(Stack W, #544 to #553). That job runs on a push to `main`, a tag and a
release, and on a pull request that changes a test file only Windows compiles
([#2009](https://github.com/jackgeek/climon2/issues/2009)); any other pull
request runs none of these on Windows, only Windows's smoke
test and, when its change affects Windows, its platform scenarios, which hold
RLY-02-W, REV-06-W, REV-08-W and one hub monitor scenario through a
pseudoconsole ([#1663](https://github.com/jackgeek/climon2/issues/1663)).
Release qualification records the Relay and Pair
scenarios for `windows-x86_64`
([Windows host and shell qualification](../../windows/qualification.md#monitor-link-scenarios)).

## Windows

Monitor links were extended to Windows on 2026-11-28, at both ends. **Stack W**
is the set of tickets that builds them there. The developer accepted the
scenario rows in this section, and the Windows forms beside the scenarios they
replace, on 2026-11-28; the owner added REV-06-W on 2026-11-30. All of them
run in the Windows Test job.

A scenario whose Windows behaviour differs has a **Windows form**, with the
same ID and a `-W` suffix, in the same table as the scenario: RLY-02-W,
REV-06-W, REV-08-W and SEC-07-W. On Windows the form is run instead of the scenario.
Scenarios that exist only on Windows are numbered `WLNK-nn` and listed below.
On Windows the Relay scenarios run under both
[host models](../../windows/qualification.md) of the Windows qualification
document and the Pair scenarios under its Windows Terminal model. LIM-13 is
not run on Windows, as PERF-01 is not. No scenario pairs Windows with macOS
or Linux: the [content fixtures](#content-fixtures) recorded on each platform,
and the manual checklist's `WINM-17` to `WINM-20`, are that evidence (owner,
2026-11-28).

Windows has no file modes. There, owner-only means climon2's **private
descriptor**
([ADR 0003](../../../adr/0003-platform-and-shell-seams.md), "Private files and
folders"): the user as owner and one access-control entry granting that user
full control, with nothing inherited. A **reparse point** is a file or folder
that redirects to another location, as a junction does.
On Windows the [blanket permissions check](#blanket-checks) reads each
descriptor instead of a mode.

| ID | Setup and action | Required observable result | Decisions | Layers |
|---|---|---|---|---|
| WLNK-01 | Give `links/` the descriptor it would inherit from climon2 home, add an access-control entry to its private descriptor, make `BUILTIN\Administrators` its owner, and replace it with a junction. Use it each time. | Each `links/` is refused with the "unsafe runtime directory" error, which names the path and the problem. It is left exactly as it was, and nothing in it is read or written. | M48, M119 | Contract |
| WLNK-02 | Make a key file a reparse point, a folder, a file another account owns, a file with an extra access-control entry, and an empty file, and read each. Replace a key file while another climon2 process reads it, and while another program holds it open without delete sharing. | Each listed key file is damaged, and the error names it. The replace during climon2's read succeeds. The replace during the other program's hold fails after a bounded retry, names the file, and leaves the old file and no temporary file. | M48, M119 | Contract |
| WLNK-03 | While a relay listens, bind its address and port from another socket, with and without `SO_REUSEADDR`, from the same account and from a second one, on the relay's address and on the wildcard address. Start a relay on a port another program has bound. | Every bind fails while the relay runs, and the hub monitor's dials still reach the relay. A port already bound is a start failure, status 125. | M120 | Contract, Relay |
| WLNK-04 | While a hub monitor is linked, deliver the sign-out and the shutdown console events to the relay. | Each is handled as a closed console: the relay sends the link's Close with its reason before Windows ends it, and its status is 129. Every session keeps running. | M10, M12, M118 | Relay |
| WLNK-05 | Start the relay on a loopback address, then on an address that is not loopback. | While it listens on the address that is not loopback, and only then, the relay's screen warns that Windows Defender Firewall may block it. No firewall rule changes. | M121 | Relay |
| WLNK-06 | In every platform's test job, replay on the hub monitor's side the content fixtures recorded on Windows. | The terminal oracle matches the expectations written by hand for each script, including Windows native paths and titles with unpaired UTF-16 surrogates, and an ending with a Windows status such as `0xC000013A`. | M114, M116 | Contract |
| WLNK-07 | Hold the relay's home lock, start a second relay in the same home and a child process of the holder, then end the holder with `TerminateProcess` and start a relay again. | The second relay fails to start and names the running one. The child does not hold the lock. Once the holder ends, however it ends, the next relay starts at once. | M4, M116 | Contract |
| WLNK-08 | Install the Windows release zip and run `c2 relay` and `c2 r` from it. | The zip holds `<version>\climon2-relay.exe` and its exact-contents check names it. Both commands run that file from the CLI's own version. | M1, M116 | Relay |

## Fixtures

Recorded fixtures are committed to the repository and replayed by every
platform's test run, on both ends. They let each pairing of operating systems
be checked against the same bytes without the two ever meeting.

### Protocol transcripts

A [protocol transcript](../../../../GLOSSARY.md#testing) holds the complete
bytes of one exchange, both directions, made with fixed test keys and fixed
randomness. Link revision 1 has these:

| Transcript | Exchange |
|---|---|
| Opening | An [opening request](../../protocol/monitor-link/opening-request.md) and [reply](../../protocol/monitor-link/opening-reply.md) that choose revision 1, and a refusal with no shared revision. |
| Pairing | The four pairing messages ([shares](../../protocol/monitor-link/pairing-share.md) and [confirmations](../../protocol/monitor-link/pairing-confirmation.md)) for a correct PIN, a run that fails on a wrong PIN, and a full relay's refusal. |
| Handshake | The pinned-key handshake ([initiation](../../protocol/monitor-link/handshake-initiation.md) and [reply](../../protocol/monitor-link/handshake-reply.md)) and both [Hello](../../protocol/monitor-link/hello.md) records, once listing no [link capability](../../protocol/monitor-link/README.md#capabilities) and once with each end listing tokens no release defines, one of them shared. |
| Refusal | A handshake answered by [Close](../../protocol/monitor-link/close.md) alone, once for each refusal reason. |
| Link | A short link: a snapshot, one stream opened, requests, events split into fragments, [credit](../../protocol/monitor-link/credit.md), a [keepalive](../../protocol/monitor-link/keepalive.md), a stream ending and a Close. |

Replay gives one end the recorded bytes of its peer and requires it to emit
its own recorded bytes exactly, then does the same for the other end.

Once a link revision ships, its transcripts are never refreshed. A changed
byte is a failure, not a reason to record again. A new link revision adds
transcripts of its own and keeps the old ones.

### Content fixtures

A [content fixture](../../../../GLOSSARY.md#testing) holds two things recorded
from one scripted real session: the client interface events the session
produced, and the link records they become, taken before encryption.
Encryption does not depend on content, so these fixtures stay readable and
need no keys.

Each script is recorded on GNU/Linux and on macOS:

| Script | Content |
|---|---|
| Paths and titles | The [generic terminal fixture](../../../../GLOSSARY.md#testing) with non-ASCII and non-UTF-8 paths, arguments and titles. |
| Full-screen program | The [TUI fixture](../../../../GLOSSARY.md#testing): alternate screen, mouse, paste and a redraw after resize. |
| Reports | Status, progress and notification reports. |
| Clipboard | A clipboard copy. |
| Ending | A session that ends, with its run report. |

Replay on the relay's side feeds the events to the encoder and requires the
recorded records. Replay on the hub monitor's side feeds the records to the
monitor and checks the terminal oracle against expectations written by hand,
not derived from the recording.

A content fixture is recorded only by a deliberate capture command, never as
a side effect of a test run. Recording is additive: a new script or a new
operating system adds files, and existing files are kept. Because a fixture
holds the client interface events as well as the link records, content from
Windows can later be recorded from a Windows session without a Windows relay.

## Documentation

| ID | Setup and action | Required observable result | Decisions | Layers |
|---|---|---|---|---|
| DOC-03 | Review the published documents against the decisions that are promises to the reader and not behaviour. | They say that traffic analysis is not defended and that an administrator is outside the threat model. They record the cryptographic crates as pinned and unaudited, an accepted risk. They say that `links/` holds secrets and that copying a home clones its keys. | T4, T7, T12, ST6 | Docs |

## Decisions with no scenario

| Decision | Why |
|---|---|
| T1 | It scopes the threat model; on Windows [ADR 0013](../../../adr/0013-windows-link-security.md) extends it, and the Windows scenarios above hold its promises. |
| L7 | `c2 exec --keep` and `--detached` are specified and built outside this map, by [Add c2 exec --keep and --detached for sessions that outlive their clients](https://github.com/jackgeek/climon2/issues/423). |
| ST11 | Withdrawn by RT14, which REV-08 and AUTH-03 cover. |
| ST16 | A glossary definition. |
| AN10 | It corrects two documents: a colour range and an ADR number. |
| C1-10, C12 | Clipboard copies for local sessions are specified and accepted outside this map, by [Offer a session's clipboard copies in the monitor (clipboard-v1)](https://github.com/jackgeek/climon2/issues/476). |

## Missing capabilities

Each of the following must be built before the scenarios that need it can
run. Struck through are those that exist:

- ~~the Link layer's harness, which supplies time and randomness~~ (#492);
- ~~the on-path proxy and the link peer stand-in~~ (#501; since #550 in the
  test-only `climon2-link-peers`, which builds on every platform);
- ~~a harness that runs two climon2 homes on one host and joins them over
  loopback~~ (#501 in `climon2-e2e`'s test support; on Windows #550, in
  `climon2-cli`'s);
- the test-build clock hook for the relay, and the same for the monitor's
  redial timer;
- ~~the capture command for content fixtures~~ (#518, `cargo run -p
  climon2-e2e --example capture_content`; on Windows #552,
  `CLIMON2_CAPTURE_CONTENT=1 cargo test -p climon2-cli --test
  capture_content_windows`);
- ~~the extension of the `cargo metadata` workspace test~~ (#492).

The monitor's
[existing fixtures](../monitor/acceptance.md#existing-fixtures-and-missing-capabilities)
are the starting point for the Relay and Pair layers: the terminal harness,
per-test isolation and the packaged-test route.

## Deferred scope

No gate here covers a relay with no terminal, or rendezvous plugins. On
Windows, the Windows Test job runs the Pair scenarios against the release
archive, which has no clock hooks, so the upper time bounds of LOSS-01,
LOSS-02 and LOSS-07 are proven there only by a test build, which the Windows
Test hooks job runs ([Durations](#durations),
[#1827](https://github.com/jackgeek/climon2/issues/1827)). Relay chaining and more
than one hub monitor per relay at a time are outside the specification.
