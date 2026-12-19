# Windows web monitor probes: what is measured and what is not

Measurements for
[Probe Windows facts for the web monitor, and record its Windows security (#1431)](https://github.com/jackgeek/climon2/issues/1431),
part of the [web monitor (#1300)](https://github.com/jackgeek/climon2/issues/1300).
They test the Windows facts that
[ADR 0025](../adr/0025-web-monitor-windows-security.md) rests on, the way
[Windows link probes](windows-link-probes.md) tested those of ADR 0013.

**Status: the probes are written and have not run on Windows.** The session
that wrote them ran on Linux and could reach no Windows machine. Every
"Expected" below comes from reading documentation and from the earlier
probes, and may be wrong. A result that contradicts one is the most valuable
thing a run can bring: it goes to the owner, and the decision it touches
stays open in the ADR. No probe is adjusted until it agrees.
[The handoff](../agents/windows-web-probes-handoff.md) says how to run them
on the owner's Windows 11 VM.

The probe program is `probes/windows-web`, a crate outside the workspace that
is never built by the workspace's jobs and never shipped. Each subcommand is
one probe step. `probes/windows-web/scripts/*.ps1` drive them and write
`probes/windows-web/results/`, one JSON object per line. Win32 and Winsock
errors are decimal, and times are in milliseconds.

## The six facts

| Fact #1431 asks for | Already measured | Still to measure on Windows 11 |
| --- | --- | --- |
| 1. An IPv4 and an IPv6 loopback listener, each bound so that no other program can take the port | IPv4 only, by [#545](windows-link-probes.md#probe-2-exclusive-listener): every other bind of 127.0.0.1 on the port fails, and every dial to it reaches the first socket | `::1`; the two listeners together; a socket on `::` that also takes IPv4; which address `localhost` reaches |
| 2. What Windows Defender Firewall does for a loopback-only listener | IPv4 only, by [#545](windows-link-probes.md#probe-1-firewall): no prompt and no rule, for an elevated administrator, a filtered administrator and a standard user | `::1`, and the two listeners together |
| 3. How long a closing console gives a program to close its web views | By [#545](windows-link-probes.md#probe-5-close-budget): the newest process of the console gets the event first and is ended 5 s later, in conhost, Windows Terminal 1.25 and both ConPTYs | Whether Close frames written in that time reach every web view, however the process then ends, and the status its parent sees |
| 4. How a process named in a state file is told from another that reused its number | The identity itself, by [#300](https://github.com/jackgeek/climon2/issues/300): a PID with its creation time, which a change of the clock does not alter | That a reused PID comes with another creation time, and who can read a process's creation time |
| 5. Whether the QR code draws in the consoles climon2 supports | Nothing | Everything |
| 6. Where the outbound HTTPS client finds its certificate roots | Decided, not measured: compiled into the program, on every platform (ADR 0024, [#1322](https://github.com/jackgeek/climon2/issues/1322)). Shown from Linux: for the Windows target the client links no crate that reads Windows' certificate store | That the client builds on Windows, that each push service's certificate is accepted there, and which Windows libraries the process loads |

## Environment

Not recorded yet. `scripts/environment.ps1` writes
`results/environment.json`: the Windows build, the machine, UAC, Defender,
the firewall profiles, the terminals' versions and the console font. The
earlier probes ran on Windows 11 Pro 25H2 (build 26200.9974) with UAC off;
a run must record its own.

## Probe 1: exclusive loopback listeners

`scripts/exclusive.ps1`, to `results/exclusive.jsonl`. `bind-pair` stands for
the web monitor: one socket on 127.0.0.1 and one on `::1`, the same port,
each with `SO_EXCLUSIVEADDRUSE` set before it binds. `bind` stands for any
other program, run by the same account and by a temporary standard account.

- **The web monitor first.** A second socket then tries 127.0.0.1, `::1`,
  `0.0.0.0`, `::`, and `::` taking IPv4 as well, each plain, with
  `SO_REUSEADDR` and with `SO_EXCLUSIVEADDRUSE`. Dials to 127.0.0.1, to `::1`
  and to `localhost` show who answers. The same cases run with the web
  monitor's sockets plain, to show what the option adds.
- **Another program first.** It holds one of those addresses, then the web
  monitor's pair tries to start.

**Expected, not measured.** On IPv4, #545 found that a socket on a specific
address keeps that address to itself with or without the option, that a
socket on `0.0.0.0` can still be bound beside it and receives nothing
addressed to 127.0.0.1, and that a specific-address socket starts beside a
same-account `0.0.0.0` socket that did not set the option. The expectation is
that `::1` and `::` behave as 127.0.0.1 and `0.0.0.0` do.

**Result.** Not measured.

## Probe 2: the firewall and a loopback-only listener

`scripts/firewall.ps1`, to `results/firewall.jsonl`. A copy of the probe
named `climon2-web.exe`, in a folder of its own as each version's web monitor
will be, listens on 127.0.0.1 and `::1` as an elevated administrator, as an
administrator with a filtered token and as a standard user. The script
records every window that appears, the program's firewall rules before and
after, and whether a dial to each address arrives. A last listener on
`0.0.0.0` is the control: #545 measured that it prompts, so a run in which
it does not prompt cannot see prompts at all.

**Expected, not measured.** No prompt and no rule, as #545 found for
127.0.0.1 alone.

**Result.** Not measured.

## Probe 3: a closing console and the web views

`scripts/close.ps1` and `scripts/close-vscode.ps1`, to
`results/close-<host>-<mode>-<run>.jsonl`. `views-serve` stands for the web
monitor and holds 16 loopback connections, the most web views a web monitor
serves. `views-client` stands for the browsers. It runs outside the console,
and logs what each connection receives and how it ends. Two waiting processes
sit above the server in the console, as the launcher and the CLI will. When
its console control handler runs, the server writes a WebSocket Close frame
with code 4002 to each connection and then, by mode, returns from the
handler, ends itself with status 129, or never returns. The hosts are
conhost, Windows Terminal and the VS Code integrated terminal.

**Expected, not measured.** The server gets the event first, writes all 16
frames in well under a second, and every connection receives its frame and
ends in order in all three modes. A waiting process sees 129 when the server
ends itself. #545 measured that the order in which a console's processes get
the event depends on the terminal's version, so the web monitor must not
count on being first: it has its own 5 s from whenever its event arrives.

**Result.** Not measured. A sign-out and a shutdown end the session that
runs the probes, so they stay a check by hand, as for #545.

## Probe 4: a process number that was reused

`scripts/identity.ps1`, to `results/identity.jsonl`. `id-self` reports a
process's own creation time, and `id-of` reads it from another process: of
the same account, of the same account with a filtered token, and of a
temporary standard account; then again after the process has ended, while
something still holds it open and after. `id-reuse` starts short-lived
processes until Windows has given out a PID a second time, 20 times over,
and compares the creation times of each PID's two holders.

**Expected, not measured.** Two holders of one PID never have the same
creation time. The same account reads the creation time with either token.
The second account is refused, which climon2 reads as "cannot tell", never
as "ended". An ended process is reported as ended while it is held open and
as no such process afterwards. This is how
[a session daemon is already identified](../for-humans/windows/lifecycle.md#identity-and-liveness).

**Result.** Not measured.

## Probe 5: the QR code

`scripts/qr.ps1` and `scripts/qr-vscode.ps1`, to `results/qr.jsonl` and
`results/qr-<host>-<variant>.png`. `qr` draws a code as long as a pairing
link, in four ways:

| Variant | How it is drawn |
| --- | --- |
| `half` | The `qrcode` crate's own half-block characters. A dark module is the console's text colour. |
| `half-swapped` | The same characters with dark and light exchanged. A dark module is the console's background. |
| `sgr` | `half`, with black text on a white background set on every line. |
| `cells` | Two spaces for each module, coloured by background alone. It uses no block character and is twice as wide and as tall. |

Each is written by Rust's standard output and again as raw UTF-8 bytes under
code page 65001, as climon2's client writes. On Windows the step reads the
console's cells back, and records the console's font. The script saves a
picture of the window, and `qr-decode` says whether the code in the picture
reads as drawn, or only with dark and light exchanged. The hosts are
conhost, Windows Terminal and the VS Code integrated terminal. A person
should also scan each window with a phone, which is the reader that matters.

**Shown on Linux.** The unit tests draw each variant as a console with exact
half blocks would, on a light and on a dark console, and decode the picture
(`results/linux-x86_64.txt`). The decoder reads a code only when its dark
modules are dark. So `half` reads as drawn on a light console only,
`half-swapped` on a dark one only, and `sgr` and `cells` on both. Phone
cameras differ in whether they read a code with the two exchanged.

**Expected, not measured.** Windows Terminal and VS Code draw block
characters themselves, edge to edge, so every variant should read there.
conhost draws them from the font, and may leave gaps between rows.

**Result.** Not measured.

## Probe 6: certificate roots

`scripts/roots.ps1`, to `results/roots.jsonl`. `roots` is the HTTPS client
ADR 0024 chooses, `ureq` with `rustls` and `webpki-roots`, set as the web
monitor will set it: HTTPS only, no redirect followed, no proxy. It asks one
host of each push service for its root page, and one host whose certificate
no authority vouches for. A reply with any HTTP status means that the
certificate was accepted. On Windows it then lists the libraries the process
has loaded.

**Shown on Linux, 2026-12-19.**

- `results/roots-tree-x86_64-pc-windows-msvc.txt` lists every crate the
  client links when built for Windows. The certificate check is
  `rustls-webpki` with `webpki-roots`. No crate in the list reads Windows'
  certificate store.
- `results/roots-linux-x86_64.jsonl`: one host each of Google's, Mozilla's,
  Apple's and Microsoft's push service presented a certificate that
  Mozilla's list accepts. The host with a self-signed certificate was
  refused.

**Expected, not measured.** The same on Windows, with no certificate library
of Windows among those loaded, and a build that needs a C compiler and
neither NASM nor CMake.

**Result.** Not measured on Windows. The client has never been compiled for
Windows: its TLS library is C, and the Linux machine has no Windows C
compiler.

## What a run must leave behind

The VM also runs the Windows gate, so each script removes what it made: the
temporary account `c2probe` with its profile, the folders `C:\c2webprobe`,
`C:\c2webfw` and `C:\c2webvsc`, and every firewall rule for a program under
`C:\c2webfw`. Each writes what it removed to `results/cleanup.log`. No probe
changes the certificate store, and none installs anything.
