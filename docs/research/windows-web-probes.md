# Windows web monitor probes: what is measured and what is not

Measurements for
[Probe Windows facts for the web monitor, and record its Windows security (#1431)](https://github.com/jackgeek/climon2/issues/1431),
part of the [web monitor (#1300)](https://github.com/jackgeek/climon2/issues/1300).
They test the Windows facts that
[ADR 0025](../adr/0025-web-monitor-windows-security.md) rests on, the way
[Windows link probes](windows-link-probes.md) tested those of ADR 0013.

**Status: the probes ran on 2026-12-22, on two Windows machines hosted by
GitHub and not on the owner's Windows 11 VM**, which runs the Windows gate.
Each machine is new for every run and is thrown away after it. Both have a
desktop, so the probes that open windows ran too. What is still not measured
is under [Not measured](#not-measured), and what only a person can do is
under [Checks by hand](#checks-by-hand).

The probe program is `probes/windows-web`, a crate outside the workspace that
is never built by the workspace's jobs and never shipped. Each subcommand is
one probe step. `probes/windows-web/scripts/*.ps1` drive them. The raw output
is in `probes/windows-web/results/windows-11-arm64/` and
`probes/windows-web/results/windows-server-2025/`, one JSON object per line.
Win32 and Winsock errors are decimal, and times are in milliseconds.

## Surprises

No measurement contradicts a decision of
[ADR 0025](../adr/0025-web-monitor-windows-security.md). These contradict an
expectation this document had, or bind a ticket that is not built yet.

1. **Only a process that ends itself ends with 129 (probe 3).** A process
   that returns from its close handler, or never returns from it, is ended
   by Windows with 3221225786 (`STATUS_CONTROL_C_EXIT`). ADR 0025's decision
   7 says a closing console ends the web monitor with 129, so the web
   monitor must end itself with 129 inside the handler, after it has closed
   its web views.
2. **The `qrcode` crate's own drawing reads only with dark and light
   exchanged (probe 5).** Every console that was tried has a dark background
   by default, so the variant `half` draws light modules where the code has
   dark ones. The decoder read it only after exchanging the two. `sgr` and
   `half-swapped` read as drawn in all three consoles.
3. **The variant `cells` does not fit (probe 5).** It needs 82 columns and
   41 rows. Windows Terminal's window had 38 rows on a 768-pixel screen, and
   VS Code's terminal panel had 61 columns and 35 rows. It read only in
   conhost, whose window had 43 rows.
4. **The second account read the creation time (probe 4).** The expectation
   was a refusal. The second account's process was started from the first
   account's session, which is the only way a script has. It changes no
   decision: climon2 reads every error but "no such process" as "cannot
   tell", so it never counted on the refusal.
5. **The firewall's control saw a prompt on Windows 11 only (probe 2).**
   Windows Server 2025 as GitHub sets it up does not notify when a program
   listens, so the firewall result of that machine shows only that no rule
   was made.

## The six facts

| Fact #1431 asks for | Result | How it was measured |
| --- | --- | --- |
| 1. An IPv4 and an IPv6 loopback listener, each bound so that no other program can take the port | **Yes, for both addresses and for both together.** `::1` behaves as 127.0.0.1 does. A copy of each listener made with `DuplicateHandle` stays as exclusive. A socket on every address at once can still be bound on the port, and receives nothing sent to loopback | [Probe 1](#probe-1-exclusive-loopback-listeners): 80 cases of two programs and 90 cases after a hand-over, on each machine, with the same results on both |
| 2. What Windows Defender Firewall does for a loopback-only listener | **No prompt and no rule**, for 127.0.0.1 and `::1` together, as an elevated administrator, an administrator with a filtered token and a standard user | [Probe 2](#probe-2-the-firewall-and-a-loopback-only-listener), on Windows 11, where the control prompted |
| 3. How long a closing console gives a program to close its web views | **5 seconds, and the Close frames take under 2 ms.** All 16 web views got their frame and ended in order, in conhost, Windows Terminal and VS Code, however the process then ended | [Probe 3](#probe-3-a-closing-console-and-the-web-views): 18 runs on each machine |
| 4. How a process named in a state file is told from another that reused its number | **By its PID with its creation time.** 20 of 20 reused PIDs on each machine came with another creation time | [Probe 4](#probe-4-a-process-number-that-was-reused) |
| 5. Whether the QR code draws in the consoles climon2 supports | **Yes, in conhost, Windows Terminal and VS Code, when the drawing sets its own colours** (`sgr`) or exchanges dark and light (`half-swapped`). Read by a decoder from a picture of the window. No phone has scanned one | [Probe 5](#probe-5-the-qr-code) |
| 6. Where the outbound HTTPS client finds its certificate roots | **In the program.** The client builds on Windows for x64 and ARM64 with no NASM, CMake or clang, accepts each push service's certificate, refuses a self-signed one, and loads no certificate library of Windows | [Probe 6](#probe-6-certificate-roots) |

## Environment

| Item | Windows 11 | Windows Server 2025 |
| --- | --- | --- |
| Results folder | `results/windows-11-arm64/` | `results/windows-server-2025/` |
| GitHub runner | `windows-11-arm`, image `windows-11-vs2026-arm64` 20261213.244.1 | `windows-2025`, image `windows-2025-vs2026` 20261213.340.1 |
| Windows | Windows 11 Enterprise 25H2, build 26200.10251, ARM64 | Windows Server 2025 Datacenter 24H2, build 26100.34034, x64 |
| Machine | Virtual machine, 4 logical processors, 16 GB | The same |
| Account | `runneradmin`, an administrator, elevated; UAC on | The same |
| Session | Session 2, with a desktop | The same |
| Firewall | Every profile on; notifies when a program listens; the network is Public | Every profile on; does not notify; the network is Public |
| Defender | Real-time protection on | Real-time protection off |
| conhost | The one of the Windows build; Consolas, 8 by 16 | The same |
| Windows Terminal | 1.25.3131.0 | 1.23.20211.0 |
| VS Code | 1.151.1, installed for the run | The same |
| Rust | 1.96.0, `aarch64-pc-windows-msvc` | 1.96.0, `x86_64-pc-windows-msvc` |
| PowerShell | 7.6.11 | The same |

On the Windows 11 machine a first-sign-in screen was open, and the `wt`
command existed only once that screen was closed, so Windows Terminal's QR
run there is a run of its own (`qr-wt.jsonl`).

The registry of the Windows 11 machine gives its product name as "Windows 10
Enterprise", as Windows 11 does; the build number tells them apart.
`environment.json` in each folder is what `scripts/environment.ps1` wrote.

The runs differ from the owner's VM, where the earlier probes ran, in four
ways: UAC is on, the Windows 11 machine is ARM64, the account is always an
elevated administrator, and nothing else has ever run on the machine.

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
- **After a hand-over.** `scripts/handed.ps1`, to `results/handed.jsonl`.
  `take-pair` stands for the web monitor of a new release. It copies the two
  listeners out of a running `bind-pair` with `DuplicateHandle`, the way the
  upgrade hand-over does, and the same second sockets and dials follow. The
  old process is still running with its handles closed, or has ended, or
  still holds its handles, as it would if closing them failed. Last, the
  second account asks for the listeners itself
  (`results/handed-second-account.jsonl`).

**Result.** The same on both machines, in every case.

*The web monitor first* (60 cases on each machine):

| The second socket binds | Plain | With `SO_REUSEADDR` | With `SO_EXCLUSIVEADDRUSE` |
| --- | --- | --- | --- |
| 127.0.0.1 | Refused, 10048 | Refused, 10013 | Refused, 10048 |
| `::1` | Refused, 10048 | Refused, 10013 | Refused, 10048 |
| `0.0.0.0` | Binds | Binds | Refused, 10048 |
| `::` | Binds | Binds | Refused, 10048 |
| `::`, taking IPv4 as well | Binds | Binds | Refused, 10048 |

- The table holds for a second socket of the same account and of the second
  account.
- Every dial to 127.0.0.1, to `::1` and to `localhost` reached the web
  monitor, also while a second socket was bound on every address. No dial
  reached the second socket.
- `localhost` resolved to `::1` first and then to 127.0.0.1, and the dial
  reached the web monitor's `::1` listener.
- The table is the same when the web monitor's sockets are plain. In this
  order the option changes nothing that these cases show. #545 found the
  same on IPv4.

*Another program first* (20 cases on each machine):

| The first program holds | The web monitor then |
| --- | --- |
| 127.0.0.1 or `::1`, any option, either account | Does not start: that address is refused with 10048. It holds neither address |
| `0.0.0.0`, `::` or `::` taking IPv4, plain, **the same account** | Starts on both addresses, and every dial to loopback reaches the web monitor |
| The same three, plain, the second account | Does not start: 10013 on the address family the first program holds |
| The same three, with `SO_EXCLUSIVEADDRUSE`, either account | Does not start: 10013 |

So the two limits ADR 0013 accepted for the relay on IPv4 hold for `::1` and
for the two listeners together. A program can listen on the port at every
address beside the web monitor and gets nothing sent to loopback. And the
web monitor starts although a program of the same account already listens
that way, without the option.

*After a hand-over* (90 cases on each machine):

- Each copy reports the address it was bound to, that it is listening, and
  that `SO_EXCLUSIVEADDRUSE` is still set.
- With the old process's handles closed, the table above holds unchanged for
  the copies, whether the old process still runs or has ended. Every dial
  reached the new process.
- While the old process still holds its handles, the table also holds, and
  each dial reached the old or the new process and never a third.
- The second account was refused the old process with error 5, when that
  process ran elevated and, on Windows 11, when it ran with a filtered
  token. The listeners stayed with the old process. On Windows Server 2025
  the old process with a filtered token did not start, so that one case
  shows nothing there.

## Probe 2: the firewall and a loopback-only listener

`scripts/firewall.ps1`, to `results/firewall.jsonl`. A copy of the probe
named `climon2-web.exe`, in a folder of its own as each version's web monitor
will be, listens on 127.0.0.1 and `::1` as an elevated administrator, as an
administrator with a filtered token and as a standard user. The script
records every window that appears, the program's firewall rules before and
after, and whether a dial to each address arrives. A last listener on
`0.0.0.0` is the control: #545 measured that it prompts, so a run in which
it does not prompt cannot see prompts at all.

**Result, on Windows 11.** No window appeared and no rule was made for the
loopback pair, as an elevated administrator, as an administrator with a
filtered token and as a standard user. Every dial to 127.0.0.1 and to `::1`
arrived. The control prompted: a "Windows Security" window appeared for the
listener on `0.0.0.0`, with two inbound Block rules for its path, as #545
found. The standard user set `SO_EXCLUSIVEADDRUSE` and bound both addresses
without error.

**On Windows Server 2025** the same was seen for the loopback pair, and the
control did not prompt, because that machine's firewall does not notify. Its
run shows that no rule is made and cannot show that no prompt appears.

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

**Result.** The same in all 36 runs: three hosts, three modes, two runs
each, on two machines.

- The server got the event before the two processes above it.
- It wrote all 16 Close frames within 1.1 ms of the event, with no error.
- All 16 connections received exactly the frame and then ended in order.
- A server that ended itself was seen by the process above it with status
  129. A server that returned from the handler, or never returned, was seen
  with 3221225786 (`STATUS_CONTROL_C_EXIT`).
- A server that never returned was ended between 5.00 and 5.02 seconds
  after its event.
- In conhost and Windows Terminal the server's event came 1 to 30 ms after
  the window was asked to close. In VS Code it came 290 to 350 ms after.
- In VS Code the outermost process, the task itself, logged no event and no
  status of its child. #545 saw the same. The web monitor is never that
  process: the launcher is.

#545 measured that the order in which a console's processes get the event
depends on the terminal's version, so the web monitor must not count on
being first: it has its own 5 seconds from whenever its event arrives.

A sign-out and a shutdown end the session that runs the probes, so they stay
a [check by hand](#checks-by-hand), as for #545.

## Probe 4: a process number that was reused

`scripts/identity.ps1`, to `results/identity.jsonl`. `id-self` reports a
process's own creation time, and `id-of` reads it from another process: of
the same account, of the same account with a filtered token, and of a
temporary standard account; then again after the process has ended, while
something still holds it open and after. `id-reuse` starts short-lived
processes until Windows has given out a PID a second time, 20 times over,
and compares the creation times of each PID's two holders.

**Result.**

- **A reused PID.** On each machine 20 PIDs came round again within 340
  processes. No two holders of a PID had the same creation time. The closest
  two were 853 ms apart.
- **The same account** read the creation time, and it was the value the
  process reported for itself. On Windows 11 the same holds with a filtered
  token. On Windows Server 2025 the step with a filtered token wrote
  nothing, so it shows nothing there.
- **The second account** also read it, on both machines. Its process was
  started from the first account's session. An account signed in on its own
  was not tried.
- **An ended process** was reported as ended while something held it open.
  Once nothing did, on Windows Server 2025, it was "no such process" (87).
  On Windows 11 something still held it open at that step, and it was
  reported as ended.

This is how
[a session daemon is already identified](../for-humans/windows/lifecycle.md#identity-and-liveness).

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

**Result.** Whether the decoder read the code in the picture of the window:

| Variant | conhost | Windows Terminal | VS Code |
| --- | --- | --- | --- |
| `half` | Only with dark and light exchanged | Only with dark and light exchanged | Only with dark and light exchanged |
| `half-swapped` | As drawn | As drawn | As drawn |
| `sgr` | As drawn | As drawn | As drawn |
| `cells` | As drawn | Not read: the window is too short | Not read: the panel is too narrow |

- conhost and VS Code gave the same on both machines. Windows Terminal is
  from 1.23 on Windows Server 2025 and from 1.25 on Windows 11.
- Writing through Rust's standard output and writing raw UTF-8 bytes gave
  the same, in conhost and in Windows Terminal.
- conhost drew the half blocks edge to edge in Consolas at 8 by 16, with no
  gap between rows.
- The console's cells, read back, held the characters that were written,
  for every variant that fitted. The output code page was 437 throughout,
  and the block characters arrived all the same.
- `half`, `half-swapped` and `sgr` take 41 columns and 21 rows. `cells`
  takes 82 columns and 41 rows.
- The pictures of the Windows 11 machine are in its results folder. A
  picture is what the window itself drew, not what the screen showed,
  because other windows lay over the consoles on that machine.

No phone has scanned a code. That is a [check by hand](#checks-by-hand).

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

**Result, the same on both machines** (`results/*/roots.jsonl`,
`roots-build-*.log`).

- **The build.** The client built for `x86_64-pc-windows-msvc` and for
  `aarch64-pc-windows-msvc` with the machine as it is, and again with NASM,
  CMake and clang taken off the path. It needs the C compiler of the Visual
  Studio build tools and nothing else.
- **The certificates.** One host each of Google's, Mozilla's, Apple's and
  Microsoft's push service was accepted. The host with a self-signed
  certificate was refused as "UnknownIssuer".
- **The libraries.** The process had loaded 19 or 20 libraries of Windows
  after its requests. None is a certificate library: no `crypt32.dll`, no
  `schannel.dll` and no `ncrypt.dll`. `bcryptprimitives.dll` is among them,
  which Rust's standard library loads for random numbers.

## Not measured

- **Windows 11 on x64.** The Windows 11 machine is ARM64 and the x64 machine
  is Windows Server 2025, which has the same kernel. The owner's VM is
  Windows 11 on x64. `scripts/` now run as they are, so a session on the VM
  can repeat any probe when the VM is free. On 2026-12-22 the owner decided
  that these measurements are enough to build on, and that the VM is
  measured before the web monitor's feature branch goes to `main`.
- **A phone reading the QR code, a sign-out and a shutdown.** See
  [Checks by hand](#checks-by-hand).
- **An account signed in on its own** as the second account. Each second
  account here was started from the first one's session.
- **A web monitor run by a standard user** in probes 1, 3, 4 and 6. Probe 2
  shows a standard user binding both listeners with the option.
- **UAC off**, as on the owner's VM, and a machine in a domain.
- **The filtered-token cases on Windows Server 2025** of probes 1 and 4.
- **The web monitor's own restart**, by these probes. They copy two listeners
  as the hand-over does. The hand-over's own code with two listeners and the
  home lock is shown by `WLIFE-03-W` since
  [#1438](https://github.com/jackgeek/climon2/issues/1438).
- **The ConPTY hosts** that #545 ran its close probe in.

## Checks by hand

Two things no script can do. Each takes a few minutes on any Windows 11
machine with the probe built.

1. **Scan the QR code with a phone.** Run
   `probe qr --variant sgr --hold 60000` in Windows Terminal, in conhost and
   in VS Code's terminal, and scan each with the phone's camera. Do the same
   with `--variant half` to learn whether the phone also reads a code with
   dark and light exchanged. Record which were read.
2. **Sign out and shut down.** Start `scripts/close.ps1 -Hosts wt -Modes exit
   -Runs 1` up to the point where the window is open, sign out instead of
   closing the window, sign in again and read the result file: the event
   should be `CTRL_LOGOFF`, with 16 frames received. Repeat with a shutdown
   for `CTRL_SHUTDOWN`. #545 left the same two unmeasured.

## What a run must leave behind

Each script removes what it made, because the owner's VM also runs the
Windows gate: the temporary account `c2probe` with its profile, the folders
`C:\c2webprobe`, `C:\c2webfw` and `C:\c2webvsc`, and every firewall rule for
a program under `C:\c2webfw`. Each writes what it removed to
`results/cleanup.log`. On the hosted machines every script reported all of it
removed (`results/*/cleanup-run*.log`).

No probe changes the certificate store, and none installs anything. On the
hosted machines the run itself installed VS Code first, which a session on
the owner's VM must not do.
