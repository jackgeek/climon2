# Windows web monitor security

The [web monitor](../../GLOSSARY.md#web-monitor) was specified for macOS and
Linux, where its files are owner-only by file mode and its command socket
checks that the peer is the same OS user. On 2026-12-18 the owner brought
Windows into the specification
([#1300](https://github.com/jackgeek/climon2/issues/1300#issuecomment-7846537525)).
We decided that on Windows the web monitor is protected by what climon2
already has there and by nothing new: the **private descriptor** of
[ADR 0003](0003-platform-and-shell-seams.md) ("Private files and folders") on
its files and folders, and the rules [ADR 0013](0013-windows-link-security.md)
made for monitor links on its key file, its home lock and its listeners. Its
command socket is a socket in the private runtime directory, as a session
daemon's is, with no check of the peer. One set of Windows rules is then
tested once and holds for sessions, links and the web monitor alike. The
price is a set of limits a Windows user must accept, stated below. The owner
named three of them: an administrator, a roaming profile and the unchecked
peer.

Tickets [#1432](https://github.com/jackgeek/climon2/issues/1432) to
[#1442](https://github.com/jackgeek/climon2/issues/1442) build it. Since
[#1433](https://github.com/jackgeek/climon2/issues/1433) `c2 web` runs on
Windows, with decisions 5 and 7, and since
[#1438](https://github.com/jackgeek/climon2/issues/1438) it restarts for an
upgrade as decision 6 says.

#### What protects the web monitor on Windows

1. **Its files and their folders.** Every file the web monitor keeps (paired
   browsers, passkeys, subscriptions, web view preferences, the state file
   and the log) and the folders that hold them carry the private descriptor.
   Each file is created through the one `climon2-platform` creation helper.
   Before each use a folder must be a directory, no reparse point, owned by
   the user and holding exactly the private access list. Otherwise it is
   refused with the "unsafe runtime directory" error, naming the path and
   the problem, and left as it is. Nothing is repaired (ADR 0013, decisions
   1 and 2). A file that only climon2 writes is held to the same before each
   use. The preferences and the key bindings are not: the user may write
   those by hand, with whatever access their editor gives them, and they let
   nobody in.
2. **The key that signs notifications** is a key file under ADR 0013's
   decisions 3 and 4. It is read only if it is a regular file, owned by the
   user, with exactly the private access list and not empty. It is replaced
   through a private temporary file and a rename that a reader never sees
   half done. A read or a replace that another program holds up waits for up
   to one second. So does every other replace and removal of a file that the
   web monitor or a `c2 web` command makes, with one second for all that
   `c2 web revoke --all` removes
   ([#1439](https://github.com/jackgeek/climon2/issues/1439),
   [#2565](https://github.com/jackgeek/climon2/issues/2565)). It stays a
   plain file: no DPAPI and no Credential Manager, for ADR 0013's reasons.
3. **The home lock and the state file.** The web monitor holds a home lock
   of ADR 0013's kind (decision 5) for its life: an open of the lock file
   that lets others only read it, released by Windows when the process ends,
   however it ends. The state file names the process that serves by its PID
   together with its creation time, which is how climon2 already tells a
   process from a later one with the same PID
   ([Windows lifecycle](../for-humans/windows/lifecycle.md#identity-and-liveness)).
   `c2 web revoke --all` stops a web monitor that does not answer only when
   the lock is held, its note and the state file name the same process, and
   the system gives that process the creation time in the state file
   ([#1435](https://github.com/jackgeek/climon2/issues/1435)). Otherwise it
   stops nothing and says so.
4. **The command socket** is a Unix domain socket in the private
   [runtime directory](../../GLOSSARY.md#sessions), the transport climon2
   uses on every platform (ADR 0003, "Transport"). There is no named pipe.
   Windows reports no peer for such a socket, so the web monitor checks none
   there. The directory's private descriptor is the only barrier, as it is
   for a session daemon's socket. It is checked when the web monitor starts,
   and by each command before it connects.
5. **The listeners.** The web monitor listens on 127.0.0.1 and on `::1`, and
   sets `SO_EXCLUSIVEADDRUSE` on each socket before it binds (ADR 0013,
   decision 6). It listens on no other address, and climon2 changes no
   firewall rule for it.
6. **The upgrade restart.** Windows cannot replace a running process. The
   web monitor starts the new version in the same console and waits for it.
   It hands on its two open listeners and its home lock as a relay hands on
   its own (ADR 0013, decision 5, as amended on 2026-12-21), through the
   same code. No handle to a listener or to the lock can be inherited in any
   process. The old web monitor names itself, by process ID and start time,
   and those three handles in the new version's environment. The new web
   monitor opens that process, checks its start time, copies each handle
   from it, checks that each copy is a listening TCP socket or is open on
   its home's lock file while the lock is held, and then closes the old
   process's handles. So the port never closes, and no second web monitor
   can start in the home meanwhile. Each upgrade leaves one more old process
   waiting, as a relay's does, and it holds neither a listener nor the lock.
   The state file names the process that serves, and `c2 web status` and
   `c2 web revoke --all` act on that one.

   Nothing else is handed on. The old web monitor starts the new version
   through a handle list that names only the console's standard handles, so
   no web view's connection, no file and no command socket that it has open
   reaches the new version or the launcher and the CLI in between.

   What the monitor remembers of control goes the same way
   ([#1438](https://github.com/jackgeek/climon2/issues/1438)). It is in a
   pipe in the system's memory, on which no handle can be inherited, and the
   new web monitor takes it from the old one through the code that takes the
   listeners and the lock. It is in no file, no argument and no variable.

   While the old web monitor waits it does nothing else. It has let go of the
   notification subscriptions and the key that signs notifications, so
   after a revocation no process that waits sends anything.

   Amended 2026-12-22
   ([#1897](https://github.com/jackgeek/climon2/issues/1897)). This decision
   first said that the listeners and the lock went through a handle list
   that named only those, and that the old web monitor then closed its own
   copies. That was ADR 0013's method when this record was written.
   [#1763](https://github.com/jackgeek/climon2/issues/1763) replaced it for
   the relay, because a handle list takes only handles that can be
   inherited, and for a moment any other program the old process started
   with inheritance on would have got them too. The same reason holds for
   the web monitor, and nothing about a web monitor asks for another method:
   its lock is a home lock of the same kind, and its listeners are sockets
   of the same kind, bound by the same code. Two listeners are handed on
   where a relay with one address hands on one; the hand-over takes any
   number. No web monitor ran on Windows under the first text.

   Accepted with it, as ADR 0013 accepted for the relay:

   - The old web monitor must still be running when the new one takes over,
     or the new one refuses the hand-over and does not start. Nothing falls
     back, so the web monitor is then stopped until the user starts it
     again. The old one waits for the new one, so this takes the old process
     being ended from outside in that moment. The owner accepted this for
     the web monitor on 2026-12-22.
   - The new web monitor must be allowed to open the old one. That needs
     the access every program of the same user has. The restart runs the
     new version as the same user, in the same console and with the old
     one's own rights, so it has that access.
   - The hand-over adds no access of its own. A program running as the
     same user can open the web monitor's process as the new version does,
     with or without a restart. Such a program is already outside what this
     ADR protects against (see below).
   - The new web monitor trusts its environment for the names, as it does
     for everything else it reads there. A value that names anything but
     listening TCP sockets and the held lock of its own home is refused and
     changes nothing.
   - The start time is what tells the old web monitor from a later process
     with the same process ID. That a reused process ID comes with another
     start time has been measured (see below); decision 3 rests on the same
     fact.
7. **Stopping.** Windows has no SIGTERM. Ctrl+C or Ctrl+Break ends the web
   monitor with status 130. A closing console, a sign-out or a shutdown ends
   it with 129. There is no 143. After a close Windows gives each process of
   the console 5 seconds in turn, in an order that depends on the terminal,
   so the web monitor closes its web views inside its own 5 seconds and
   counts on nothing earlier.
8. **What stays out.** Nothing about the web monitor registers with
   Windows: no service, no scheduled task, no firewall rule and no URL
   reservation. The installer stays per-user and needs no administrator. A
   push service's certificate is checked against a list compiled into the
   program, never against Windows' certificate store (ADR 0024,
   [#1322](https://github.com/jackgeek/climon2/issues/1322)).

#### What a Windows user must accept

- **An administrator can bypass the private descriptor.** So can anyone
  holding the backup or restore privilege, such as a Backup Operator, and an
  administrator can read the web monitor's memory. The
  [threat model](../for-humans/threat-model.md#outside-the-model) already
  puts an administrator outside what climon2 defends against. This is the
  acceptance ADR 0003 and ADR 0013 made.
- **A roaming profile can copy the files.** The climon2 home is
  `%USERPROFILE%\.climon2`, which a roaming profile copies to the domain's
  profile server at each sign-out, with the descriptor it has. Whoever can
  read that copy has the web monitor's files. The file of paired browsers is
  enough to check a browser and not to pose as one. The notification key and
  the subscriptions are enough to send the user's browsers a notification,
  which is why a notification carries no authority
  ([THR-16](../for-humans/threat-model.md#thr-16)). The runtime directory is
  under `%LOCALAPPDATA%`, which never roams, so the command socket is not
  copied.
- **The command socket's peer is not checked.** Whoever can open the runtime
  directory can use the socket. With the private descriptor that is the user
  and those of the first limit. A user who names another runtime directory
  with `runtime.directory` must put it where no other user can replace it,
  because on Windows nothing stands behind the directory (ADR 0003).
- **Another program running as the same user** can read the files and use
  the socket, as on every platform.
- **A port number is not the web monitor's alone.** No other program can
  listen on the web monitor's loopback addresses and port while it runs, and
  every connection to them reaches the web monitor. A program can still
  listen on the same port number at every address at once. It receives
  nothing sent to loopback. In one order the web monitor starts although a
  program of the same user already listens that way. ADR 0013 measured both
  on IPv4 and accepted them for the relay. Probe 1 has since measured both
  on IPv6 and for the two listeners together, with the same result. The
  owner accepted both for the web monitor on 2026-12-22, as ADR 0013
  accepted them for the relay.

#### Measured and not yet measured

The decisions rest on Windows facts. Those shared with monitor links were
measured for ADR 0013 on Windows 11 25H2:

- An IPv4 loopback listener raises no firewall prompt and gets no rule.
- No second socket can bind 127.0.0.1 on a port a socket already holds, and
  every dial to it reaches the first socket.
- The process started last in a console is told of a close first in conhost
  and Windows Terminal 1.25, and is ended 5 seconds later.
- A handed-on listener and a handed-on home lock stay exclusive. This was
  measured with inherited handles. Since
  [#1763](https://github.com/jackgeek/climon2/issues/1763) the hand-over's
  own tests show it for copied handles, on IPv4
  (`crates/climon2-platform/tests/handover_windows.rs`).

The facts that are new with the web monitor were measured on 2026-12-22
([#1431](https://github.com/jackgeek/climon2/issues/1431)), on Windows 11
25H2 for ARM64 and on Windows Server 2025 for x64, two machines hosted by
GitHub. None contradicts a decision here:

- `::1` behaves as 127.0.0.1 does, alone and with the two listeners
  together. No second socket can bind either address on the port, and every
  dial to 127.0.0.1, to `::1` and to `localhost` reaches the web monitor.
- A copy of each listener made as the hand-over makes it stays exclusive,
  on `::1` as on 127.0.0.1. Another account that asks for the listeners is
  refused.
- The two loopback listeners together raise no firewall prompt and get no
  rule.
- All 16 web views receive their Close and end in order, in conhost,
  Windows Terminal and VS Code, however the process then ends. Only a
  process that ends itself ends with 129; one that Windows ends has another
  status. So decision 7 holds when the web monitor ends itself after
  closing its web views.
- A reused PID comes with another creation time.
- The pairing QR code reads from a picture of conhost, Windows Terminal and
  VS Code when it is drawn with its own colours. Drawn in the console's own
  colours it reads only with dark and light exchanged.
- The HTTPS client builds on Windows with a C compiler alone, accepts each
  push service's certificate, and loads no certificate library of Windows.

**Not measured yet:** Windows 11 on x64, which the owner's VM is; a phone
reading the QR code; and a sign-out and a shutdown. On 2026-12-22 the owner
decided that the hosted measurements are enough to build on, and that the
x64 VM is measured, with the two checks by hand, before the web monitor's
feature branch goes to `main`.
[Windows web monitor probes](../research/windows-web-probes.md) holds every
result and what is left. A measurement that contradicts a decision here goes
to the owner, who decides again, as happened twice for ADR 0013.

#### Considered options

- **A named pipe for the command socket**, which tells the server who the
  client is. Rejected by the owner on 2026-12-18. It would be a second
  transport, for one program on one platform, where ADR 0003 chose one
  transport everywhere, and it adds no barrier against an administrator.
- **Asking Windows for the peer's process**
  (`SIO_AF_UNIX_GETPEERPID`). Rejected in ADR 0003: it is undocumented and a
  process number can be reused.
- **DPAPI or Credential Manager for the notification key, a wider access
  list, repairing a wrong descriptor, and keeping the files under
  `%LOCALAPPDATA%`.** Each was rejected for monitor links in ADR 0013, and
  the same reasons hold.

#### Evidence

- The Windows forms of the web monitor's scenarios, `WREQ-01-W`,
  `WREV-07-W`, `WCMD-07-W`, `WLIFE-02-W` and `WLIFE-03-W`, in the
  [acceptance documents](../for-humans/behaviour/web-monitor/acceptance.md#windows).
- Checklist items `WINM-21` and `WINM-22` of the
  [Windows qualification](../for-humans/windows/qualification.md#manual-checklist),
  run once for each release candidate.
- The key storage, home lock, socket and hand-over seams' contract suites,
  which already run on Windows for ADR 0013, cover the code the web monitor
  reuses. They hand on a relay's listener and lock. The web monitor's own
  restart, with both its listeners, is shown by `WLIFE-03-W`, which also
  looks at what the new process and those that wait really hold.
