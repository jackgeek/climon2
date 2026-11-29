# Windows link probes: results

Measurements for
[Probe Windows facts for monitor links and record Windows link security (#545)](https://github.com/jackgeek/climon2/issues/545),
part of [monitor links (#488)](https://github.com/jackgeek/climon2/issues/488).
They test the Windows facts that ADR 0013 rests on, the same way
[#300](https://github.com/jackgeek/climon2/issues/300) tested the Windows
port's lifecycle (`docs/research/windows-probes.md` on branch
`research/windows-probes`). This file records what was seen. The decisions
are in [ADR 0013](../adr/0013-windows-link-security.md).

The probe program is `probes/windows-links`, a crate outside the workspace
that is never built by the workspace's jobs and never shipped. Each
subcommand is one probe step. `probes/windows-links/scripts/*.ps1` drive
them, and the raw output of every run is in `probes/windows-links/results/`,
one JSON object per line. Win32 and Winsock errors are decimal, and times are
in milliseconds.

## Surprises

Each item contradicts an expectation in the #545 draft of ADR 0013. After items
1 and 2, the owner re-decided the home lock and the replace on 2026-11-28
(ADR 0013, decisions 4 and 5).

1. **The home lock cannot be handed on (decision 5).** A `LockFileEx` lock
   belongs to the process that took it, not to the handle. A child that
   inherits the handle cannot use the locked range while the parent holds
   it. When the parent closes its copy, Windows releases the lock at once,
   although the child still holds the handle, and any third process can
   then take it. An open with share mode 0 used as the lock instead does
   pass to the child and stays exclusive.
2. **`MoveFileExW` cannot replace an open file (decision 4).**
   `MOVEFILE_REPLACE_EXISTING` fails with access denied (5) whenever any
   other process has the target open, even when that process shares
   delete. A POSIX-semantics rename (`FileRenameInfoEx`) does replace it
   under a reader that shares delete.
3. **The firewall's Block rules come with the prompt, not with Cancel
   (decision 8).** As soon as the prompt appears, Windows adds inbound
   Block rules for that program path, and they override a port-based Allow
   rule added later. The user guide must also tell users to remove them.
4. **`SO_EXCLUSIVEADDRUSE` protects a wildcard listener fully, but a
   specific-address one only partly (decision 6).** A later `0.0.0.0` bind
   of the same port succeeds beside a relay on 127.0.0.1 or a LAN address,
   for any account. And a relay that binds a specific address next to a
   same-user `0.0.0.0` listener without the option starts without error, so
   RLY-01's "a port already in use is a start failure" fails in that order.
   `SO_REUSEADDR` alone never let a socket share the relay's exact
   address: that bind failed with 10013, not 10048.
5. **Close events arrive one process at a time, each with 5 s.** In
   conhost, Windows Terminal 1.25 and both ConPTYs, the newest process got
   the event first and was ended at 5 s, then the next one was signalled. A
   chain of three took 15 s. #300 saw oldest first in Windows Terminal 1.18.
   In VS Code the task's own process got no event.
6. **Defender never held a fresh file.** None of 220 new files (key-like
   text and executables) was refused an exclusive open or a replace.

## Environment

| Item | Value |
| --- | --- |
| Host | `WIN-A751F7IN4JA`, the owner's VM |
| OS | Windows 11 Pro, version 25H2, build 26200.9974 (the registry's `ProductName` still reads "Windows 10 Pro", as on every Windows 11) |
| Machine | QEMU Standard PC (Q35 + ICH9) in a Docker container on the owner's Linux host, 16 logical processors, 16 GB |
| Network | `Ethernet` 172.30.0.2/24, profile Private. The container forwards TCP from 172.18.0.2 to the VM, without NAT. |
| UAC | **off** (`EnableLUA = 0`) |
| Defender | 4.18.26100.4, engine 1.1.26100.4, signatures 1.463.512.0, real-time protection on, tamper protection on, no exclusions |
| Terminals | Windows Terminal 1.25.3131.0, VS Code 1.147.0 (workspace trust off and automatic tasks allowed in user settings, as for #300), conhost, the inbox ConPTY, and the bundled ConPTY 1.25.261109001 |
| Probes | Rust 1.96.0, PowerShell 7.7.0, run from the account `jack` (a local administrator) in RDP session 2 |
| Runner | The VM's self-hosted runner `climon2-windows-vm` was running a mutation job during probes 2, 3 (replace), 4 and 5, at 3–7 % CPU (`results/conditions.log`), and was idle for the Defender timing. The close budget is fixed by Windows, and the other probes measure outcomes, not times. |
| Date | 2026-11-28 |

Second account: the temporary local standard account `c2probe` (member of
Users only), created with a random password at the start of each probe that
needed it and deleted, with its profile, at the end. The runner's own
`c2second` account was not used.

## Probe 2: exclusive listener

`scripts/exclusive.ps1`, VM. A first socket bound and listened on the
relay's address. Then a second socket tried to bind and listen on the same
port, from a second process of the same user or from the temporary standard
account `c2probe`, while a dial to the first socket's address showed who
accepted. Each of the 84 cases ran once. The first socket was plain or set
`SO_EXCLUSIVEADDRUSE`, on 127.0.0.1, the LAN address 172.30.0.2 or
`0.0.0.0`. The second was plain, `SO_REUSEADDR` or `SO_EXCLUSIVEADDRUSE`.
10048 is `WSAEADDRINUSE` and 10013 is `WSAEACCES`. "ok" means the second
socket bound and listened.

**First socket on a specific address** (127.0.0.1 or 172.30.0.2). Its
`SO_EXCLUSIVEADDRUSE` made no difference in any cell, and neither did the
second socket's account:

| Second socket | Plain | `SO_REUSEADDR` | `SO_EXCLUSIVEADDRUSE` |
| --- | --- | --- | --- |
| Same specific address | 10048 | 10013 | 10048 |
| `0.0.0.0` | **ok** | **ok** | 10048 |

Every dial to the specific address still reached the first socket.

**First socket on `0.0.0.0`:**

| Second socket | First plain, same user | First plain, second account | First `SO_EXCLUSIVEADDRUSE`, either account |
| --- | --- | --- | --- |
| `0.0.0.0`, plain or `SO_EXCLUSIVEADDRUSE` | 10048 | 10048 | 10048 |
| `0.0.0.0`, `SO_REUSEADDR` | 10013 | 10013 | 10013 |
| 127.0.0.1 or 172.30.0.2, any option | **ok, and takes the dials** | 10013 | 10013 |

When the same user's second socket bound 127.0.0.1 or the LAN address
beside a plain wildcard listener, every dial to that address reached the
second socket. The second account's binds were all refused, which is
Windows' enhanced socket security.

What this means for the relay:

- A relay on `0.0.0.0` with `SO_EXCLUSIVEADDRUSE` excludes every other
  bind of its port, by any account and with any option. Without the option, a
  same-user program can take its dials on any one address.
- A relay on a specific address cannot stop a later wildcard bind of the
  same port, with or without the option. That bind takes no dial the relay
  would have accepted: it only gets the addresses the relay did not bind.
- The reverse order breaks RLY-01's "a port already in use is a start
  failure". A relay that binds 127.0.0.1 or the LAN address while a
  same-user program holds `0.0.0.0` on that port starts without error, even
  with `SO_EXCLUSIVEADDRUSE`, because the earlier socket did not set the
  option. When the earlier socket belongs to another account, the relay's
  bind fails with 10013, not 10048.

### The listener handed to a child

`scripts/handoff.ps1`, VM (`results/handoff.jsonl`). The parent bound and
listened with `SO_EXCLUSIVEADDRUSE`, made the socket inheritable, and started
a child with `bInheritHandles = TRUE` and a
`PROC_THREAD_ATTRIBUTE_HANDLE_LIST` naming only that socket. Then it
closed its copy (`closesocket` returned 0) and either waited for the child
or exited. Each of the four cases (127.0.0.1 and `0.0.0.0`, parent waits
and parent exits) ran once.

- The child's socket kept `SO_EXCLUSIVEADDRUSE` set and kept its address.
  Dials after the parent had closed its copy or exited, and again after the
  attempted binds below, all reached the child.
- Every attempt by another socket to bind the port, by the same user or by
  `c2probe` (whose process reported itself as `c2probe`), gave exactly
  what it gave against a listener that was never handed on. That is the
  `SO_EXCLUSIVEADDRUSE` column of the tables above: on `0.0.0.0` every bind
  failed, and on 127.0.0.1 only the wildcard binds without the option
  succeeded.

Handing the open socket to the restarted relay works as ADR 0013 assumes.

## Probe 3: replace under sharing

`scripts/replace.ps1`, VM, in a folder under `%USERPROFILE%` (where
climon2 home lives). A holder process opened `identity.key` for reading with
the sharing named in the table and kept it open for 2.5 s. Meanwhile the
replace wrote a new temporary file beside it with `CREATE_NEW`, flushed it
(`FlushFileBuffers`) and moved it over the key. It retried every 10 ms for
up to 1 s, and after the holder had closed, it ran once more. Every cell
below held in both its runs (`results/replace.jsonl`,
`results/replace-posix.jsonl`).

| Holder's sharing | `MoveFileExW(REPLACE_EXISTING \| WRITE_THROUGH)` | `MoveFileExW(REPLACE_EXISTING)` | `SetFileInformationByHandle(FileRenameInfoEx, REPLACE_IF_EXISTS \| POSIX_SEMANTICS)` |
| --- | --- | --- | --- |
| read, write, delete | **5** after 1 s (92–93 tries) | **5** after 1 s | ok at once (6–11 ms) |
| read, write | 5 after 1 s | 5 after 1 s | 32 after 1 s |
| read | 5 after 1 s | 5 after 1 s | 32 after 1 s |
| holder closed | ok (8–15 ms) | ok | ok (5–15 ms) |

- **`MoveFileExW` cannot replace a file that any other process has open,
  even when that process shares delete.** It fails with 5
  (`ERROR_ACCESS_DENIED`), not with a sharing violation. The holder's
  sharing changes nothing.
- The POSIX rename replaces the file under a holder that shares delete. That
  holder keeps reading the old contents (`old`). Under a holder without
  delete sharing, the rename fails with 32 (`ERROR_SHARING_VIOLATION`). The
  rename needs a handle to the temporary file opened with `DELETE` access.
- In every failure the old file stayed, and the replace removed its
  temporary file.
- `MOVEFILE_WRITE_THROUGH` changed nothing that can be seen without a power
  cut. Microsoft documents that the call does not return until the move is
  on disk. It was not tested whether that survives losing power.
  `FileRenameInfoEx` has no write-through flag.

### Defender's hold on a fresh file

`probe defender`, VM, with the runner idle (`results/defender.jsonl`,
`results/conditions.log`). Real-time protection was on, tamper protection
was on, and there were no exclusions. 200 times, a new key-like file (text,
85 bytes) was written, flushed and closed in a folder under `%USERPROFILE%`.
At once, an open with no sharing was tried, then a replace over the file,
each retried every 0.5 ms for up to 5 s. 20 more runs did the same with a
copy of the probe executable (a PE file, which Defender scans fully).

| File | Runs | Refused at least once | Slowest exclusive open | Slowest replace |
| --- | --- | --- | --- | --- |
| Key-like text | 200 | 0 | 6.9 ms | 2.7 ms |
| Executable | 20 | 0 | 2.4 ms | 1.3 ms |

Defender never held a newly written file long enough to refuse an open or a
replace. Its scan on close finished before the next call. Other scanners,
indexers and backup tools were not tested.

## Probe 4: home lock

`scripts/lock.ps1`, VM (`results/lock.jsonl`). The lock was
`LockFileEx(LOCKFILE_EXCLUSIVE_LOCK | LOCKFILE_FAIL_IMMEDIATELY)` over the
whole file, on a handle opened with read, write and delete sharing. To time
each release, a second process tried the lock every 0.1 ms. It started
when the holder ended by itself, or when it called `TerminateProcess` on
the holder.

| How the holder ended | Runs | Lock won after |
| --- | --- | --- |
| Normal exit | 5 | 0.02 ms after the process ended |
| `TerminateProcess` | 5 | 0.9–1.1 ms after the call |

**The handed-on lock.** The parent took the lock, started a child with a
one-entry handle list naming the lock's handle, and closed its copy:

| Case | Child reads or writes the range | A third process takes the lock |
| --- | --- | --- |
| Parent still holds its copy | refused (33) | refused (33) |
| Parent closed its copy, child does nothing | allowed | **allowed**, while the child holds the handle (4 of 4 cases) |
| Parent closed its copy, child then calls `LockFileEx` itself | allowed | refused (33) until the child ends |

- **A `LockFileEx` lock belongs to the process that took it, not to the
  handle.** While the parent holds it, the child is locked out of the range
  even through the inherited handle (`ERROR_LOCK_VIOLATION`, 33, for
  read, write and lock). When the parent closes its handle, Windows releases
  the parent's locks on that file at once, although the child still holds a
  handle to the same file object. This happened whether the parent then waited
  for the child or exited.
- A child that takes the lock again itself holds it properly. But between
  the parent's close and the child's `LockFileEx` there is a gap, in which
  any process can win the lock. The child cannot take it earlier, because the
  parent's lock refuses it.

**The alternative: an open with no sharing.** The same cases were run with
the lock being the handle itself: `CreateFileW` with share mode 0 and no
`LockFileEx`. Another process's open then fails with 32
(`ERROR_SHARING_VIOLATION`).

| Case | Runs | Result |
| --- | --- | --- |
| Normal exit | 5 | open won 0.17–0.19 ms after the process ended |
| `TerminateProcess` | 5 | open won 0.9–1.2 ms after the call |
| Handed to a child; parent closed its copy and waited | 1 | third process refused (32) while the child lived; won 0.3 ms after it ended |
| Handed to a child; parent exited | 1 | refused (32) after the parent exited; won 0.35 ms after the child ended |
| Handed to a child, child killed with `TerminateProcess` | 1 | won 4.0 ms after the call |

Sharing belongs to the file object, so it passes to the child with the
handle, and the lock is free only when the last handle closes. The child
can read and write the file through the inherited handle.

## Probe 5: close budget

`scripts/close.ps1` and `scripts/close-vscode.ps1`, VM. Three
`close-watch` processes run as a chain, each started by the one before, as
the launcher starts the CLI and the CLI starts the relay. Each installs a
console control handler that logs the event and never returns, then logs a
heartbeat every 50 ms. The host was then closed: `WM_CLOSE` to the console
window for conhost (started as `conhost.exe` explicitly) and for a Windows
Terminal window holding only that tab, and `ClosePseudoConsole` for the
pseudoconsoles. Times are from the close.

| Host | Runs | Relay (newest): event, last heartbeat | CLI: event, last | Launcher (oldest): event, last |
| --- | --- | --- | --- | --- |
| conhost | 3 | 0.00–0.01 s, 4.98–5.01 s | 5.01–5.02 s, 9.97–10.02 s | 10.02–10.03 s, 14.96–15.01 s |
| Windows Terminal 1.25.3131 | 3 | 0.01–0.02 s, 4.98–5.01 s | 5.01–5.02 s, 9.97–10.00 s | 10.02–10.04 s, 14.99–15.01 s |
| Inbox ConPTY | 3 | 0.00 s, 4.95–5.01 s | 5.00–5.01 s, 9.98–10.02 s | 10.01–10.02 s, 14.99–15.00 s |
| Bundled ConPTY 1.25.261109001 | 3 | 0.00 s, 4.98–5.01 s | 5.01–5.02 s, 9.98–10.00 s | 10.01–10.03 s, 15.01–15.02 s |
| VS Code 1.147.0 task terminal | 3 | 0.28–0.29 s, 5.27–5.28 s | 5.30 s, 10.25–10.26 s | no event; gone by 18 s |

- **Windows sends the close event to one process at a time, newest first,
  and gives each 5 s.** It ends that process at 5 s, then signals the next
  one. A process that does not return from its handler keeps every older
  process waiting. So the relay, the newest process in the chain, always
  gets the first 5 s: its event arrives within 20 ms of the close, and it is
  ended at 5.0 s.
- The launcher and the CLI each get their own 5 s afterwards. The chain
  as a whole takes 15 s to end.
- `ClosePseudoConsole` returned in about 1 ms with both the inbox and the
  bundled ConPTY. The pseudoconsole then delivers the events on its own
  schedule.
- Windows Terminal 1.25.3131 delivered newest first, like conhost. #300 saw
  oldest first in Windows Terminal 1.18. The order depends on the terminal's
  version, so a relay must not rely on it.
- In VS Code (`WM_CLOSE` to the window, as #300's H2), the two newest
  processes got the same 5 s each, starting 0.28 s after the close. The
  oldest, the task's own process, got no event at all. It was gone when
  checked 18 s after the close, but the probe cannot tell when VS Code
  ended it.
- **Logoff and shutdown were not measured.** Each would end the session
  that runs the probes and this agent, and the VM also hosts the runner. As
  in #300, they remain a manual check: run `probe close-watch --chain 2 --out
  <file>` in a terminal, sign out or shut down, and read the file after
  signing in again. Microsoft documents that `CTRL_LOGOFF_EVENT` and
  `CTRL_SHUTDOWN_EVENT` reach only console processes that load neither
  `user32.dll` nor `gdi32.dll`.

## Probe 1: firewall

`scripts/firewall.ps1`, `scripts/fw-cancel.ps1` and manual single-prompt
runs, VM. The VM's network profile is **Private**. The firewall is on for
every profile with `NotifyOnListen` set, and there is no firewall Group
Policy. **UAC is off on this VM** (`EnableLUA = 0`), which shapes the
prompt results below. Each listener was a copy of the probe named
`climon2-relay.exe`, in a version folder of its own, as each relay version
has its own path. Inbound dials came from the Linux host that runs the VM
(172.18.0.1), through the container's TCP forwarding. The VM saw them as
coming from 172.18.0.1, so they crossed the VM's firewall as LAN traffic
does. Raw output: `results/firewall-*.jsonl`,
`results/firewall-reach-dials.txt` (the host's exact output),
`results/firewall-rules-before-cleanup.txt`, and screenshots
`results/firewall-prompt-*.png`.

**The prompt.** For each identity and address (one run each):

| Listening on | Elevated administrator | Administrator, filtered token (`runas /trustlevel:0x20000`) | Standard user (`c2probe`) |
| --- | --- | --- | --- |
| 127.0.0.1 | no prompt, no rule | no prompt, no rule | no prompt, no rule |
| 172.30.0.2 (LAN) | prompt | prompt | prompt |
| `0.0.0.0` | prompt | prompt | prompt |

- The prompt reads "Do you want to allow public and private networks to
  access this app? Windows Firewall has blocked some features of
  climon2-relay.exe on all public and private networks", with Publisher
  "Unknown", and buttons Allow and Cancel. It does not expose its text or its
  buttons to UI Automation.
- **As soon as the prompt appears, before anyone answers it, Windows has
  added two inbound Block rules for that program path** (TCP and UDP, the
  current profile only, named after the executable, with internal names
  `TCP Query User{…}` and `UDP Query User{…}`). This happens for every
  identity.
- The elevated administrator's prompt has Allow enabled. Pressing it turned
  the two Block rules into Allow rules (Private profile only), with no
  consent step, because UAC is off.
- The filtered administrator's and the standard user's prompts say "This
  setting is managed by your organization", with Allow disabled. Neither can
  allow the program, because with UAC off neither can elevate. **A default
  Windows 11 with UAC on was not measured.** There, an administrator's
  prompt would normally offer Allow behind a consent prompt, and a standard
  user's would ask for an administrator's credentials.
- Cancel closed the prompt and changed no rule. The Block rules it had added
  stayed.
- A new version folder (the upgrade) prompted again and added its own Block
  rules, whatever the earlier version's rules were.
- **With a port-based Allow rule already covering the port, a new program
  path listening on `0.0.0.0` raised no prompt and added no rule.**

**Reachability from the host.** Each listener was on `0.0.0.0` unless
named. The dials were `echo | nc -v -w 3 172.18.0.2 <port>`, run once each:

| Port | Rules in force | Dial |
| --- | --- | --- |
| 47201 | the prompt left unanswered (its Block rules) | timed out |
| 47202 | a port Allow rule added before the first listen; no prompt | **reached** |
| 47203 | a prompt's Block rules, then a port Allow rule for the port | **timed out** |
| 47204 | a program Allow rule for this path (what Allow adds) | reached |
| 47205 | the next version's path; only 47204's program rule exists, plus this path's prompt Block rules | timed out |
| 47206 | listening on 172.30.0.2, with a port Allow rule | reached |
| 47207 | a prompt's Block rules only | timed out |

- **The Block rules a prompt leaves override a port-based Allow rule**
  (47203). A port rule works only for a program path that never prompted:
  added before the relay first listens on a non-loopback address, or after
  those Block rules are deleted.
- A per-program rule does not survive an upgrade (47205), as ADR 0013
  expects.

**The rule the user guide will publish.** Run once, as an administrator,
in PowerShell, replacing 7222 if the relay listens on another port:

```powershell
New-NetFirewallRule -DisplayName "climon2 relay" -Direction Inbound -Action Allow -Protocol TCP -LocalPort 7222 -Profile Private
```

Then remove the Block rules that any earlier prompt left for any version of
the relay, because they override it:

```powershell
Get-NetFirewallApplicationFilter | Where-Object { $_.Program -like '*\climon2-relay.exe' } | Get-NetFirewallRule | Where-Object Action -eq Block | Remove-NetFirewallRule
```

The measured rule was `-Profile Private`, the VM's profile. On a network
Windows treats as Public, the rule would need that profile too, and the
user guide should say so instead of using `-Profile Any`. 7222 is the
relay's default port, but the default listen address is loopback, which
needs no rule.

**What the probe created and removed.** All of it is in
`results/cleanup.log`. The cleanup removed 35 rules (31 program rules for
copies under `C:\c2fw` and `C:\c2probe-out`, and 4 port rules), the folder
`C:\c2fw`, and the account `c2probe`. It stopped every listener, and the
stale prompts were closed with Cancel. Afterwards no rule for either path
remained. The forwarding test's temporary rule and listener on port 47199
were removed earlier.

## Probe 6: host name

`probe host` and `hostname.exe`, VM (`results/host.jsonl`,
`results/host-hostname-exe.txt`). Every source gave the same string,
`WIN-A751F7IN4JA`:

| Source | Value |
| --- | --- |
| `GetComputerNameExW(ComputerNameDnsHostname)` | `WIN-A751F7IN4JA` |
| `GetComputerNameExW(ComputerNamePhysicalDnsHostname)` | `WIN-A751F7IN4JA` |
| `GetComputerNameExW(ComputerNameNetBIOS)` | `WIN-A751F7IN4JA` |
| `GetComputerNameExW(ComputerNameDnsFullyQualified)` | `WIN-A751F7IN4JA` (no domain, so no suffix) |
| `GetComputerNameExW(ComputerNameDnsDomain)` | empty |
| Winsock `gethostname` and `GetHostNameW` | `WIN-A751F7IN4JA` |
| `hostname.exe`, `%COMPUTERNAME%` | `WIN-A751F7IN4JA` |
| Registry `Tcpip\Parameters\Hostname`, `ComputerName\ComputerName` | `WIN-A751F7IN4JA` |

This VM's name is upper case in both its DNS and its NetBIOS form, so this
run cannot show whether the calls differ in case. On the `windows-2025`
runner (below), every call gave the lower-case `runnervmop6rv`, NetBIOS
included, so none of them changes the case.

## The `windows-2025` runner

The temporary workflow `link-probes-545.yml` ran the same scripts on a
GitHub-hosted runner:
[run 46179494379](https://github.com/jackgeek/climon2/actions/runs/46179494379).
Its results are in `results/windows-2025/`.

| Item | Value |
| --- | --- |
| Image | `win25-vs2026`, version 20261123.321.1 |
| OS | Windows Server 2025 Datacenter, 24H2, build 26100.33828 |
| Host | `runnervmop6rv`, account `runneradmin` (elevated), session 2 |
| Defender | 4.18.26100.4, **real-time protection off** |
| Firewall | on for every profile, `NotifyOnListen` off; the network is Public |

| Probe | Result on the runner |
| --- | --- |
| 2, exclusive listener | All 84 cases gave the same result as on the VM (the LAN address mapped to the runner's own). |
| 2, handed-on listener | Same as the VM: 8 of 8 dials reached the child, and only the wildcard binds without the option succeeded beside the 127.0.0.1 listener. The second account's process reported itself as `c2probe`. |
| 3, replace | Same as the VM in every cell: `MoveFileExW` 5 under any holder; the POSIX rename ok under delete sharing, 32 without it. |
| 3, Defender | 0 of 220 held, but real-time protection is off on this image, so this says nothing about Defender. |
| 4, home lock | Same as the VM: free 0.02 ms after an exit and 1.6 ms after `TerminateProcess`; the handed-on `LockFileEx` lock was free to a third process in every case; the share-mode lock stayed exclusive (32) after the hand-on. |
| 5, close budget | Inbox ConPTY only (no desktop for conhost or Windows Terminal), 3 runs: the same 5 s per process, newest first, ending at 4.99, 9.98 and 15.0 s. |
| 6, host name | Every API and `hostname.exe` gave `runnervmop6rv`, in lower case, including `ComputerNameNetBIOS`. |
| 1, firewall | Not measured: the runner has no interactive desktop, `NotifyOnListen` is off so there is no prompt, and nothing outside it can dial in. |
