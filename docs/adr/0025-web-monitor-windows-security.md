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

This is a plan. No Windows code of the web monitor exists yet: tickets
[#1432](https://github.com/jackgeek/climon2/issues/1432) to
[#1442](https://github.com/jackgeek/climon2/issues/1442) build it.

#### What protects the web monitor on Windows

1. **Its files and their folders.** Every file the web monitor keeps (paired
   browsers, passkeys, subscriptions, web view preferences, the state file
   and the log) and the folders that hold them carry the private descriptor.
   Each file is created through the one `climon2-platform` creation helper.
   Before each use a folder must be a directory, no reparse point, owned by
   the user and holding exactly the private access list. Otherwise it is
   refused with the "unsafe runtime directory" error, naming the path and
   the problem, and left as it is. Nothing is repaired (ADR 0013, decisions
   1 and 2).
2. **The key that signs notifications** is a key file under ADR 0013's
   decisions 3 and 4. It is read only if it is a regular file, owned by the
   user, with exactly the private access list and not empty. It is replaced
   through a private temporary file and a rename that a reader never sees
   half done. A read or a replace that another program holds up waits for up
   to one second. It stays a plain file: no DPAPI and no Credential Manager,
   for ADR 0013's reasons.
3. **The home lock and the state file.** The web monitor holds a home lock
   of ADR 0013's kind (decision 5) for its life: an open of the lock file
   that lets others only read it, released by Windows when the process ends,
   however it ends. The state file names the process that serves by its PID
   together with its creation time, which is how climon2 already tells a
   process from a later one with the same PID
   ([Windows lifecycle](../for-humans/windows/lifecycle.md#identity-and-liveness)).
4. **The command socket** is a Unix domain socket in the private
   [runtime directory](../../GLOSSARY.md#sessions), the transport climon2
   uses on every platform (ADR 0003, "Transport"). There is no named pipe.
   Windows reports no peer for such a socket, so the web monitor checks none
   there. The directory's private descriptor is the only barrier, as it is
   for a session daemon's socket.
5. **The listeners.** The web monitor listens on 127.0.0.1 and on `::1`, and
   sets `SO_EXCLUSIVEADDRUSE` on each socket before it binds (ADR 0013,
   decision 6). It listens on no other address, and climon2 changes no
   firewall rule for it.
6. **The upgrade restart.** Windows cannot replace a running process. The
   web monitor starts the new version in the same console and waits for it.
   It hands on its two open listeners and its home lock through a handle
   list that names only those, then closes its own copies. So the port never
   closes, and no second web monitor can start in the home meanwhile (ADR
   0013, decision 5). Each upgrade leaves one more old process waiting, as a
   relay's does. The state file names the process that serves, and
   `c2 web status` and `c2 web revoke --all` act on that one.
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
  on IPv4 and accepted them for the relay. For the web monitor the owner has
  not been asked yet: the question waits for probe 1, which measures the
  same on IPv6.

#### Measured and not yet measured

The decisions rest on Windows facts. Those shared with monitor links were
measured for ADR 0013 on Windows 11 25H2:

- An IPv4 loopback listener raises no firewall prompt and gets no rule.
- No second socket can bind 127.0.0.1 on a port a socket already holds, and
  every dial to it reaches the first socket.
- The process started last in a console is told of a close first in conhost
  and Windows Terminal 1.25, and is ended 5 seconds later.
- A handed-on listener and a handed-on home lock stay exclusive.

The facts that are new with the web monitor are **not measured yet**: the
same for `::1` and for the two listeners together, whether the Close sent to
each web view arrives however the process then ends, that a reused PID comes
with another creation time, whether the pairing QR code draws in Windows
Terminal and VS Code, and the HTTPS client on Windows.
[Windows web monitor probes](../research/windows-web-probes.md) holds the
probes and their state. A measurement that contradicts a decision here goes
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
- The key storage, home lock and socket seams' contract suites, which
  already run on Windows for ADR 0013, cover the code the web monitor
  reuses.
