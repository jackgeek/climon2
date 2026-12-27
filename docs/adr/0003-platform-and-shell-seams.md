# Platform seams; shells only in tests

The runtime supports macOS 15+ on Apple Silicon and Intel, and x86_64
GNU/Linux with an Ubuntu 24.04/glibc 2.39 release baseline. Arch Linux is a
native development host. Windows (x86_64 MSVC, Windows 11 build 26100 or
newer) is built to these decisions; its I/O and transport decisions are under
[Windows I/O and transport](#windows-io-and-transport),
and its process lifecycle under
[Windows lifecycle](#windows-lifecycle). Each
platform-specific concern is a [platform seam](../../GLOSSARY.md#testing): one
interface, declared once and the same on every platform, over code written
for each operating system in its own [platform file](../../GLOSSARY.md#testing).
There are no trait objects or runtime platform dispatch. Unsupported targets hit `compile_error!` inside
the platform modules and runtime binaries. The product never knows which
shell it runs, because any PTY program is supported. Shells exist only in
the test harness as shell profiles.

## Platform seams

Amended on 2026-12-19 ([#1581](https://github.com/jackgeek/climon2/issues/1581));
see [Amended 2026-12-19](#amended-2026-12-19). A workspace test,
`cargo test -p xtask --test platform_files`, checks these rules.

### Platform files

A platform file holds the code that calls one operating system. Its suffix
names the system, and each suffix means one condition, written one way
everywhere:

| Suffix | Condition | Holds |
|---|---|---|
| `.linux.rs` | `target_os = "linux"` | Linux code |
| `.macos.rs` | `target_os = "macos"` | macOS code |
| `.windows.rs` | `windows` | Windows code |
| `.unix.rs` | `unix` | code Linux and macOS share |

- A platform file sits beside its neutral file: `terminal.rs` has
  `terminal.unix.rs`, `terminal.macos.rs` and `terminal.windows.rs` next to
  it. Only the neutral file includes them, each by a `cfg` line, a `#[path]`
  line and a module named after the suffix. That include block is the only
  place a platform condition is written.
- A platform file holds no platform condition. Where shared Unix code needs a
  Linux or macOS part, the neutral file gives the two one name (`use linux as
  os;`) and the Unix file calls `super::os::…`.
- Outside a platform file there is no platform condition, no path under
  `std::os`, and no use of an operating-system crate (`libc`, `windows-sys`,
  `signal-hook`, `nix`). This holds for every shipped package, inline tests
  and `build.rs` included, and there are no permanent exceptions.
- A suffix means "this code calls that operating system", not "only that
  operating system uses this code". Neutral code that one platform alone
  calls stays neutral and is built everywhere.
- A file that would pass about 1000 lines splits into parts named
  `<source>.<part>.<os>.rs`, included by `<source>.<os>.rs`.

### One interface on every platform

A seam's interface is the same items with the same signatures on Linux, macOS
and Windows.

- **Declared once.** Every item is declared in the neutral file, so the
  compiler on each platform checks that platform's body against it. A
  function is written once and calls `os::…`. A constant is `pub const X: T =
  os::X;`. A type is a neutral struct that wraps a private platform type.
  Nothing in a platform file is visible outside its seam, and no neutral file
  re-exports from a platform module.
- **Neutral types only.** A signature names no descriptor, handle or socket
  type. A number or text that crosses a process boundary stays a plain number
  or text, and the item's doc comment says what it means on each platform.
- **Meaning is the doc comment.** A difference a caller can observe is
  written in the neutral file's doc comment on the item. That comment is the
  item's contract.
- **No item on one platform only.** Where a platform has nothing to give, the
  item says so through its type (`Option`), never by a panic or an
  "unsupported" error.
- **One exception.** Code with no counterpart on the other family, which only
  platform code calls, lives in a public module of its seam named for its
  operating system, and only platform files of that suffix may use it. There
  is one: `process::unix`, which holds `before_fork` and `Terminal` for the
  test terminal.

### Where platform files live

Platform files live in `climon2-platform` only. Another crate's
operating-system work is split in two: the mechanism, which calls the
operating system, moves down into a seam of `climon2-platform`; the policy,
which is the crate's own, stays in that crate in a neutral file. So the
session daemon keeps one neutral `pty.rs` over the `pty` seam, and the CLI and
the relay keep no platform file.

Three things stand outside this rule:

- The client library keeps `library.linux.rs`: a link attribute must sit in
  the crate it links.
- The launcher and the installer keep their own layout. The launcher depends
  on no workspace crate (ADR 0002), and each holds one seam of its own: the
  launcher's hand-off, and the installer's default directory and same-version
  clobber.
- The first-party transport plugins may use no crate of climon2 but
  `climon2-plugin-base` (FP-09, ADR 0028), so that crate keeps the platform
  files they need, in the same form as `climon2-platform`'s. It has one so
  far, `process`, which starts and ends a provider's program
  ([#2417](https://github.com/jackgeek/climon2/issues/2417)).

### The seams

Each seam is a module of `climon2-platform`. A new seam needs a row here and
no amendment.

| Seam | What it is for |
|---|---|
| `clock` | Monotonic time for deadlines and wall time for dates |
| `command` | Whether a command, its arguments and its working directory can be started as given |
| `connection` | Sending on a session socket without a signal reaching the embedder |
| `daemon` | Starting a detached daemon with a bounded readiness pipe, and stopping one |
| `descriptor_limit` | Raising this process's own limit on open descriptors |
| `enclosing` | Whether this process runs inside the session its environment names |
| `handoff` | Replacing this process with another program, or on Windows starting it, waiting and exiting with its status |
| `handover` | What a relay restarting for an upgrade passes to the relay that takes its place: its listener and its home's lock |
| `home` | Where an executable finds the climon2 home and the install layout around its own path |
| `home_lock` | A lock one process at a time holds on a file in a climon2 home, released when its holder ends |
| `host_name` | The machine's host name, which each side of a pairing suggests as its name |
| `key_storage` | The owner-only `links/` folder, atomic writes, and a damaged file as an error |
| `library` | The one validated loader for client libraries |
| `link_socket` | Monitor link sockets: a TCP listener and dialler that keep connect, accept and read deadlines |
| `logging` | Log files, and capturing standard error into one |
| `native_path` | Paths as they cross the native client interface |
| `notifier` | The client library's notification handle and each instance's waker |
| `origin` | Where this process runs: its machine and, on Linux, its PID namespace (ADR 0014) |
| `owner` | The record of the one host a climon2 home belongs to (ADR 0014) |
| `patience` | Waiting out another program that has a file open |
| `peer` | Authenticating a connection before any hello byte is read |
| `plugin_file` | Whether a transport plugin's two files and their folder are ones no other user could have replaced |
| `plugin_process` | Starting a transport plugin's program with three pipes that never block and nothing else of its host, and ending everything it started: its process group, or its job on Windows (#2396, #2441) |
| `presentation` | How `list` shows a time and how wide its table may be, and what the host's keyboard calls its keys |
| `private` | Private files and folders, never opened through a link |
| `process` | PID liveness and identity, process start time, and exact exit statuses |
| `pty` | The pseudo-terminal a session's command runs in: starting the command, its input and output, hang-up and break |
| `randomness` | Bytes from the operating system's generator |
| `runtime` | The private runtime directory and its bounded AF_UNIX sockets, and the system's own limit on a socket path |
| `terminal` | The terminal a client bridges: raw mode, resize notification and deferred signals |
| `waiting` | Waiting for readiness over a set of handles: the one wait every tick loop and deadline shares |

The link code reaches none of them: its callers do, and pass time and
randomness in. [ADR 0013](0013-windows-link-security.md) governs the Windows
form of `link_socket`, `key_storage`, `home_lock`, `host_name` and
`handover`. How each seam is tested, and on which operating system, is
[ADR 0026](0026-platform-files-are-tested-on-their-own-operating-system.md).

Everything else counts as platform-neutral.

## Transport

Clients reach daemons over AF_UNIX stream sockets on every OS, Windows 11 included (through socket2; build 26100 or newer, per the [Windows platform contract](https://github.com/jackgeek/climon2/issues/212)). Named pipes are not used, so session metadata keeps a socket path.

## A runtime directory the user chooses

Requested in [Configure the runtime directory in config.toml](https://github.com/jackgeek/climon2/issues/134); the owner fixed its name, `runtime.directory`, and that it applies on every platform (2026-12-17). Without the setting each climon2 home has a runtime directory of its own, whose location is under [Linux implementation](#linux-implementation), which macOS shares, and [Windows I/O and transport](#windows-io-and-transport).

- **The directory itself, not a root to put one in.** Sockets go straight into
  the directory the user names, so what is checked is what they named, and the
  path keeps as many bytes as it can. Every home that names it shares it. A
  socket is named by its session's ID and is found, and cleaned up, only
  through the metadata in its own home; nothing lists the directory. So two
  homes never reach or remove each other's sockets.
- **The same checks as the default.** It is created private when missing, and
  otherwise must be a real directory, owned by the user and private: no group or
  other permissions on Unix, exactly the private descriptor on Windows. Anything else is
  refused, never repaired. `exec`, the monitor and the relay check it as they
  start, and the daemon checks it again before it binds.
- **The directories above it are not checked,** as those above `logs` and
  `sessions` are not, and a missing one is not created. The defaults sit where
  no other ordinary user can replace them; a chosen directory is only as safe
  as the place the user puts it, and the configuration guide says so. On Unix
  the peer check still refuses another user's process at either end of a
  connection. On Windows nothing stands behind the directory.
- **The path is checked with the rest of `config.toml`:** absolute, without
  `..`, and at most 61 bytes on every platform. That is the smallest system limit on
  a socket's path (103 bytes on Linux and macOS; Windows allows 107) less a
  separator, a session ID and `.sock`. One number keeps the rule in neutral
  code; the system's own limits belong to the `runtime` seam, which checks
  every path it binds against the real one. A trailing separator
  or `.` is dropped, so that a link in the directory's place is seen as a link.
- **Sessions keep the socket path in their metadata.** `attach`, `list` and
  `kill` never read the setting, so a session stays reachable after it
  changes, and a mistake in it never cuts the user off from a running session.

## Linux implementation

- Keep `/tmp/climon2-<uid>-<hash8>` as the default (see
  [A runtime directory the user chooses](#a-runtime-directory-the-user-chooses)),
  not `$XDG_RUNTIME_DIR`: the latter is
  optional and tied to login lifetime. Ubuntu 24.04's systemd-tmpfiles 255
  exempts live Unix sockets discovered through `/proc/net/unix`; the earlier
  claim that it unconditionally removes bound sockets after ten days was
  incorrect. The daemon additionally refreshes socket/directory timestamps
  hourly for age-based cleanup policies. Explicit removal by an administrator
  is not prevented.
- Use `SO_PEERCRED` for same-user peer authentication, in addition to private
  runtime-directory permissions. Retain the conservative 103-byte socket-path
  limit on both Unix platforms.
- Use procfs for process groups, controlling terminals and process identity.
  Exclude zombies from live candidates. A clock-independent boot ID and start
  ticks establish daemon identity; epoch start time remains a frozen metadata
  field, not Linux's stale-cleanup authority (ADR 0005).
- Procfs inspection errors are not evidence of process death. All participants
  sharing session metadata must share a PID namespace. **Superseded in part by
  [ADR 0014](0014-one-home-one-host.md):** a climon2 home belongs to one host,
  and climon2 refuses a home that another machine or container owns instead of
  leaving it unsupported.
- Hanging up closes the PTY master, as closing a terminal window does. Linux
  wakes terminal readers before it signals the session leader, so a leader
  blocked reading the terminal can end with its own status (an interactive
  shell's 0, `cat`'s 1) rather than SIGHUP's 129; under CPU contention this is
  the usual outcome. macOS signals first. climon2 relays the command's actual
  status and does not emulate the macOS order, which would send a surviving
  leader a second SIGHUP.
- Native process and peer implementations live in platform files so
  coverage-backed complexity and mutation run on the operating system that
  actually compiles them. Shared source is qualified on the Linux development
  host; native CI retains runtime and archive coverage on both platforms.

## Windows I/O and transport

Decided in [Define Windows I/O and transport architecture](https://github.com/jackgeek/climon2/issues/211) (owner, 2026-11-19). Linux and macOS behaviour does not change.

- **Seams.** The ADR 0003 seams in `climon2-platform` grow to cover socket
  streams and listeners, waiting for readiness, terminal handles and PTY I/O.
  Client `bridge`/`transport`, daemon `pty`/`session`/`connection` and CLI
  `list` stop calling `libc` directly. Unix bodies move unchanged. Windows
  bodies are platform files, so the tick-loop logic stays shared and
  qualified on the Linux development host.
- **Multiplexing.** One thread per blocking handle: ConPTY output and input,
  console input and console output. Sockets stay on `WSAPoll` inside the
  existing tick loops, which hear of a thread through a socket it raises: the
  daemon's output thread, and the thread that waits for its command's end,
  raise one the loop's wait watches ([#1926](https://github.com/jackgeek/climon2/issues/1926)).
  Thread channels are bounded to the byte limits the Unix
  loops already enforce, and a full channel behaves like a full Unix buffer.
  Nothing relies on `CancelSynchronousIo`: the console input thread waits on
  its handle with a timeout and a stop flag, the ConPTY reader ends on a broken
  pipe, and writers end when their channel closes.
- **ConPTY.** A pinned, bundled `conpty.dll` and `OpenConsole.exe` (Microsoft's
  `Microsoft.Windows.Console.ConPTY` package, stable releases only) live in
  each version folder beside `climon2-daemon.exe`. The inbox engine re-renders
  output and answers queries itself, which ADR 0007 forbids, so it is never
  used. Only the daemon loads `conpty.dll`, by full path from its own folder
  with `LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32`. If
  either file is missing, `exec` fails with 125, because `conpty.dll` would
  otherwise fall back silently to inbox `conhost.exe`. The daemon calls the DLL
  through `windows-sys`; portable-pty stays the Unix backend.
- **End of output.** The daemon releases the pseudoconsole
  (`ConptyReleasePseudoConsole`) after starting the command. `ERROR_BROKEN_PIPE`
  on the output pipe replaces Unix `EIO`.
- **Runtime directory.** By default
  `%LOCALAPPDATA%\c2\<hash8>\<uuid>.sock`, where
  `<hash8>` is the climon2 home hash as on Unix and there is no uid segment.
  `%TEMP%` is rejected because Disk Cleanup runs daily and deletes week-old
  files and directories there, and Storage Sense deletes temp files not in use.
  Nothing ages `%LOCALAPPDATA%`, so Windows has no freshness refresh. The path
  is 77 bytes plus the profile folder name, within AF_UNIX's 107 usable bytes.
  Over budget, `exec` fails with 125. Core's runtime layout takes the uid as
  optional, so Unix names do not change.
- **Access control.** The `<hash8>` directory, or the one the user chose, is created with the private
  descriptor (see Private files and folders): its owner is set explicitly to
  the current user's SID, and its protected DACL holds one ACE, that SID with
  full control. Setting the owner explicitly is an amendment from
  [Define secure creation of Windows log and metadata files](https://github.com/jackgeek/climon2/issues/307):
  an administrator's full token makes `BUILTIN\Administrators` the owner of
  anything it creates without naming an owner, and the folder would then fail
  the owner check (see *Why the owner is explicit* below). Before each use it
  must not be a reparse point, its owner must be that SID, and its DACL must be
  exactly that. Otherwise preparation fails with the Unix "unsafe runtime
  directory" error. The socket file inherits the DACL. Windows AF_UNIX has no
  peer credentials, so the per-connection peer check is a no-op. **This is
  weaker than Unix:** `SO_PEERCRED` rejects root, while a Windows
  administrator can bypass the DACL with `SeRestorePrivilege`. That is
  accepted, because an administrator can already read the daemon's memory.
- **Private files and folders.** Decided in
  [Define secure creation of Windows log and metadata files](https://github.com/jackgeek/climon2/issues/307)
  (owner, 2026-11-21), after measurements on a Windows 11 VM. Windows has no
  `O_NOFOLLOW` and no file modes, so `0700`, `0600` and `O_NOFOLLOW` map as
  follows. Unix rules do not change.
  - *Scope.* Every file climon2 creates: all logs, including the client
    library's log at its caller's path; session metadata and its temporary
    file; the monitor preference file and its temporary file. Every folder it
    manages: `logs`, `logs\general`, `logs\<id>` and `sessions`. The climon2
    home itself is treated as on Unix: created when missing, canonicalised and
    not checked.
  - *Private descriptor.* Each managed folder and created file gets an explicit
    security descriptor at creation: owner set to the process token's user
    SID, and a protected DACL with one ACE, that SID with full control
    (inheritable on folders). SYSTEM and Administrators are not listed; an
    administrator can still bypass the DACL, as accepted above.
  - *Why the owner is explicit.* A new file or folder is owned by the SID its
    descriptor names or, when it names none, by the creating token's default
    owner. Inheritance never supplies the owner. Measured on 2026-11-22 with
    [the owner probe](https://github.com/jackgeek/climon2/blob/0feb0122cb217396b715ea15c849ee2be6d61d12/probes/elevated-owner/probe.ps1)
    ([CI run](https://github.com/jackgeek/climon2/actions/runs/45003024593)):
    every administrator token at high integrity defaults to
    `BUILTIN\Administrators`. That covers the elevated half of a UAC split
    token, any administrator while UAC is off (as on the owner's Windows 11
    VM), and the built-in Administrator (RID 500) that the `windows-2022` and
    `windows-2025` runners use, whose token UAC does not filter. Only a
    filtered, medium-integrity token defaults to its user. A descriptor that
    carries a DACL but no owner still gets `BUILTIN\Administrators`. Setting
    `nodefaultadminowner` ("System objects: Default owner for objects created
    by members of the Administrators group") to 0 or 1 without a reboot
    changed no fresh logon's default owner. With the owner named in the
    descriptor, every token tested got its user's SID.
  - *Final component.* Every create goes through one `climon2-platform` helper
    that calls `CreateFileW` with `CREATE_NEW | FILE_FLAG_OPEN_REPARSE_POINT`
    and the private descriptor. Plain std `create_new` is never used: it follows
    a dangling symbolic link and creates the link's target, wherever that is.
    With the flag, any existing name, including a dangling link, fails. Readers
    follow links, as on Unix, relying on the private folders. Metadata and the
    preference file are still published by renaming a temporary file, which
    replaces a link at the destination rather than writing through it.
  - *Parent folders.* Check, then use, as on Unix. Before each use a managed
    folder must not be a reparse point of any tag (symbolic link, junction,
    mount point, cloud placeholder), must be a directory, must be owned by the
    user's SID and must hold exactly the private DACL. Folders above `logs` and
    `sessions` are not checked. Handle-relative creation (`NtCreateFile` with
    a root directory handle) was rejected: only the user and administrators can
    write into an owner-only folder, which is the guarantee Unix relies on too.
  - *Unsafe existing folders.* Refused without repair, with the Unix "unsafe
    runtime directory" error naming the path and the problem. A folder made by
    hand, or by an elevated tool, inherits the profile's ACL and is refused
    until the user deletes it.
  - *Client library log.* The final-component rule applies at the caller's
    path; the caller's folder is not checked. A refusal is the existing
    "log_path cannot be created as a new file" failure.
  - *Evidence.* Tests in `.windows.rs` platform files: a dangling file link
    at the final name is refused and nothing appears at its target; an
    existing file is refused; a junction or directory link standing in for
    `logs` is refused and pruning leaves its target alone; a folder with the
    inherited descriptor (owned by Administrators on the elevated CI runner)
    and one with an extra ACE are each refused and left unrepaired; created
    files and folders carry exactly the private descriptor; the client
    library refuses a dangling link at its log path. Cross-account denial and
    the log-privacy scenario are in the Windows quality and qualification
    documents.
- **Stale sockets.** The Unix rule applies: a NotFound or ConnectionRefused
  connect plus proven-dead daemon identity permits cleanup. A socket is
  recognised by its reparse tag `IO_REPARSE_TAG_AF_UNIX`, since std reports it
  as a regular file. A stale file is deleted before re-binding.
- **Client console.** `exec` and `attach` require stdin and stdout to be
  console handles; redirected stdio and mintty are refused like a missing TTY.
  Input is plain VT: the console is put in
  `ENABLE_VIRTUAL_TERMINAL_INPUT | ENABLE_WINDOW_INPUT` with processed input
  off, and `ReadConsoleInputW` supplies key characters and
  `WINDOW_BUFFER_SIZE_EVENT` resizes. Keys VT cannot express, such as
  Shift+Enter, are a documented limitation. Ctrl+Break reaches the session
  through a console control handler instead, and a Break request to the
  daemon ([#326](https://github.com/jackgeek/climon2/issues/326))
  ([Windows lifecycle](#windows-lifecycle)). Output enables
  `ENABLE_VIRTUAL_TERMINAL_PROCESSING | DISABLE_NEWLINE_AUTO_RETURN` and the
  UTF-8 code page, and writes raw bytes with `WriteFile`, never splitting a
  UTF-8 character across writes (a pure `climon2-core` boundary function, used
  only on Windows). Every exit path restores both console modes and code pages.

## Windows lifecycle

Decided in [Define Windows platform support and lifecycle contract](https://github.com/jackgeek/climon2/issues/212) (owner, 2026-11-21), after measurements on a Windows 11 VM. The full contract and its exceptions are in [Windows platform and lifecycle contract](../for-humans/windows/lifecycle.md).

- **Platform.** Windows 11 build 26100 or newer, documented and not checked at
  run time. Windows 10 is not supported.
- **Daemon spawn and detach.** A raw `CreateProcessW` with `DETACHED_PROCESS`
  and, inside a job, `CREATE_BREAKAWAY_FROM_JOB`. If the daemon is still in a
  job afterwards, `exec` exits 125; there is no fallback route.
- **Hanging up.** One job object per session, allowing breakaway and killing
  on close. Hang-up closes the pseudoconsole, waits the full five seconds, then
  terminates the job with `0xC000013A`.
- **Launcher hand-off.** Every Unix `exec` hand-off, including the monitor's,
  becomes spawn and wait, passing the child's raw `u32` status through.
- **Exit-status mapping.** Statuses are full-width; there is no
  128 + signal on Windows.
- **Process start time.** `GetProcessTimes` creation time in the frozen
  `daemon_start_time`.
- **Origin.** The machine's `MachineGuid`, which a climon2 home's owner
  record holds, so a home on a network share used from another machine is
  refused there (ADR 0014).

## Notes for future ports

- **Windows peer check and runtime directory:** superseded by [Windows I/O and transport](#windows-io-and-transport).
- **Windows hang-up, launcher and exit status:** superseded by [Windows lifecycle](#windows-lifecycle). The launcher's contract freezes when Windows first ships (ADR 0002).

## Shell profiles

Adding zsh, sh, pwsh, powershell or cmd is purely a test-harness change: a new shell profile. Known controlled-startup flags: bash `--norc --noprofile`; zsh `-f`; sh with `ENV` unset (macOS `/bin/sh` is bash 3.2 in POSIX mode, Ubuntu's is dash); pwsh and powershell `-NoProfile`; cmd `/D`.

The Windows shell profiles, the host models and the scenarios they run are specified in [Windows host and shell qualification](../for-humans/windows/qualification.md).

## Considered options

- **Platform traits with runtime dispatch:** rejected. They add speculative abstraction for implementations that don't exist yet.
- **Named pipes on Windows:** rejected in favour of one transport everywhere.
- **Inbox ConPTY on Windows:** rejected; it re-renders output and answers terminal queries, so ADR 0007 could not hold, and it differs per Windows build.
- **A Windows per-connection peer check through `SIO_AF_UNIX_GETPEERPID`:** rejected; it is undocumented, exposed to PID reuse, and adds no boundary against administrators.
- **`WSAEventSelect`, IOCP or the `polling` crate as the Windows waiter:** rejected; every option still needs ConPTY threads, and these add edge-triggered semantics, a pipe rewrite or undocumented AFD calls.
- **Windows sibling files in each crate:** rejected in favour of `climon2-platform` seams, which keep one copy of the loop logic. The 2026-12-19 amendment carries this further: no shipped crate but `climon2-platform` holds a platform file.
- **A crate per platform:** rejected. Code stays in its crates, so the package table of ADR 0004 is not reopened.
- **A folder per seam (`terminal/windows.rs`):** rejected for files beside the neutral file, so that a file's name alone says which operating system it is for.
- **A static trait per seam:** rejected. It gives functions the same guarantee, but callers would still see each platform's own types.
- **Re-exporting platform items by name, with a test comparing each platform's documentation:** rejected. It needs all three targets built on Linux and checks after the fact; one neutral declaration is checked by the compiler.
- **win32-input-mode input on Windows:** rejected; it adds a Windows-only input dialect for clients and the monitor.
- **`%TEMP%` as the Windows runtime root:** rejected; Windows cleans it automatically.
- **Shell awareness in the product:** rejected. climon2 runs any PTY program.

## Consequences

- Which tests run on which operating system, and what the quality gate
  measures there, is
  [ADR 0026](0026-platform-files-are-tested-on-their-own-operating-system.md).
- Local full quality gates must pass for the exact release commit before
  tagging; this maintainer-owned check is not duplicated or certified by CI.
- One release publishes the Linux, macOS and Windows archives only after every
  native gate passes (#330); see [distribution](../for-humans/distribution.md).

## Amended 2026-12-19

Decided on the map
[#1581](https://github.com/jackgeek/climon2/issues/1581) and specified in
[#1619](https://github.com/jackgeek/climon2/issues/1619). Before it, a seam was a module with `#[cfg(target_os = …)]`
bodies, in a folder of its own or inline, and the session daemon, the CLI and
the relay each kept native files. The amendment:

- names platform files by suffix, beside their neutral file, and allows a
  platform condition nowhere else;
- has every item of a seam declared once, in the neutral file;
- puts every platform file in `climon2-platform`, bar the client library's
  link attribute;
- replaces the numbered list of 17 seams with the table of seams by module
  name;
- makes the rule for a chosen runtime directory 61 bytes on every platform,
  which narrows it on Windows from 65.

It was made so that macOS and Windows runners, which are slow, need test and
mutate only their own platform files (ADR 0026).
