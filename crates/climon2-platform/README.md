# climon2-platform

Shared macOS, Linux and Windows seams (ADR 0003). `home`, `private`,
`logging`, `runtime`, `connection`, `waiting`, `process` (identity and `exit`),
`presentation`, `peer`, `daemon`, `pty`, `terminal`, `library`, `notifier`
`native_path` and `handoff` build on Windows, and `command` exists only
there (see [Windows](#windows)). Neutral contracts remain in `climon2-core`. No runtime
dispatch or shell-specific logic.

## Runtime and peers

- `runtime::canonical_home(&Path) -> io::Result<PathBuf>` creates and
  canonicalizes the resolved absolute home **once per invocation**.
- `home` is where every executable finds its homes (#155), so the CLI, the
  client executable and the monitor share one rule for each:
  `home::named()` is the climon2 home the environment names (`CLIMON2_HOME`,
  else `.climon2` in `HOME`; absolute; nothing touched), `home::canonical()`
  that home created and canonicalized through `canonical_home`,
  `home::default_executable_home()` the executable home an installer uses
  without `--dir` (`.local/share/climon2` in an absolute `HOME`; nothing
  touched), and
  `home::executable_layout(VersionBinary)` the install layout around the
  running executable's real path. Its outer error is the system failing to
  name the executable; its inner `ContractError`, a path outside any version
  folder, so a caller can word that refusal itself. The platform files name
  the variables: `src/home.unix.rs` reads `HOME` for both, and on Windows
  `src/home.windows.rs` (#313) names them: the climon2 home is `.climon2` in
  `USERPROFILE`, still overridden by `CLIMON2_HOME`, and the default
  executable home is `climon2` in `LOCALAPPDATA`.
- `RuntimeDirectory::configured(&canonical_home, &settings)` creates/checks the
  directory `runtime.directory` names (#134), or else the home's own, as
  `RuntimeDirectory::prepare(&canonical_home)` does: the core-derived
  `/tmp/climon2-<euid>-<hash8>`. Every program calls `configured`. `path()` and
  `socket_path(&SessionId)` expose its paths; the socket limit is 103 bytes
  (107 on Windows, where the home's own is `%LOCALAPPDATA%\c2\<hash8>`).
  The directory is never deleted.
- `private` (ADR 0003, "Private files and folders") holds every create of a
  file climon2 makes and every check of a folder it manages; `runtime`,
  logging, the PTY allocation lock, session metadata and the client
  library's log all go through it. `src/private.rs` declares each function
  once; the Unix bodies are in `src/private.unix.rs` and the Windows ones in
  `src/private.windows.rs`.
- `private::private_directory(&Path)` creates mode 0700, then checks with
  `symlink_metadata`: real directory, effective UID owner, no group/other bits.
  Existing unsafe directories are refused, never repaired.
- `private::create_new_file(&Path) -> io::Result<File>` is the one create for
  every file climon2 makes (#312): `create_new`, mode 0600 under the umask,
  and `O_NOFOLLOW`, so never over an existing file or through a symlink. Logs
  and the client library's log use it directly.
- `private::create_private_file(&Path) -> io::Result<File>` creates through
  `create_new_file`, then sets mode exactly 0600 whatever the umask. A file it
  cannot make private is removed again. The daemon publishes session
  metadata through it (#311).
- On Windows the platform file `src/private.windows.rs` (#339) gives the
  same functions their bodies. Every file and folder gets the
  private descriptor when it is created: owner the process token's user SID
  (set explicitly, since an administrator's full token otherwise makes
  `BUILTIN\Administrators` the owner; see ADR 0003, "Why the owner is
  explicit") and a protected DACL with one ACE, that SID with full
  control, inheritable on folders. `create_new_file` calls `CreateFileW` with
  `CREATE_NEW | FILE_FLAG_OPEN_REPARSE_POINT`, so any existing name,
  including a dangling link, is refused and nothing is created at a link's
  target; a name holding a NUL is refused. `create_private_file` is the same
  function, as Windows has no umask. Only the key store's new files are also
  opened with `DELETE` access, by `create_renamable_file`, which no other crate
  can call (#1277); on Unix, where a rename needs nothing of the file, it is
  `create_private_file`. `has_private_descriptor`, also for this crate
  alone, says whether an open file is private to its user: exactly the
  private descriptor on Windows, the effective user's with no group or other
  permission on Unix. `private_directory` creates the folder
  when missing, then opens the name itself and requires a directory that is
  not a reparse point of any tag and whose owner and DACL read back exactly as
  the private descriptor; otherwise it fails with the "unsafe runtime
  directory" error and changes nothing.
- `runtime::bind(&Path)` binds under umask 077 on Linux and macOS and puts
  the process's umask back. Bind before starting worker threads: umask is
  process-wide; the lock serializes only this helper's calls.
- `runtime::{SocketListener, SocketStream}` are neutral wrapper structs
  (#1585) over each platform's socket: std's `UnixListener` and `UnixStream`
  on Linux and macOS, `socket2::Socket` on Windows. They offer what std's
  types do that callers use: `connect`, `accept` (with an opaque
  `SocketAddress`), `incoming`, `set_nonblocking`, `set_read_timeout`,
  `shutdown`, and `Read` and `Write` on the stream and on a shared reference
  to it. The platform files give them `AsFd` and `AsRawFd`
  (`src/runtime.unix.rs`) or `AsSocket` (`src/runtime.windows.rs`), so
  only platform files see a descriptor or a socket handle; on Linux and
  macOS a std `UnixStream` (such as one of `UnixStream::pair`'s) converts
  `From` it.
- `runtime::SocketStream::may_close` says whether a stream can be closed with
  nothing it wrote lost (#2224). On Linux and macOS it always can. Windows
  resets a socket closed with bytes unread, or written to by its peer once it
  is closed, and discards what the peer had not read yet, so there the call
  ends the stream's own side, discards what the peer sends, and says yes only
  once the peer ended too. The caller asks again, for as long as it can wait.
- `runtime::SocketFreshness` keeps a live socket and its directory from
  looking abandoned to a cleaner of `/tmp`: on Linux
  (`src/runtime.linux.rs`) a refresh an hour or more after the last sets
  both timestamps to now; macOS (`src/runtime.macos.rs`) and Windows leave
  them alone. Its times are any one clock's readings the caller chooses:
  the daemon passes `Instant`, tests a `Duration` of their own.
- `runtime::temp_root()` (with `test-hooks`) is where tests put what needs
  a short path: the test run's own folder `CLIMON2_TEST_TMP` names, else
  `/tmp`, or on Windows the system's temporary folder. A Linux or macOS test
  build puts climon2's own runtime directories there too. The neutral
  `src/runtime.rs` holds the directory choice and the socket-path budget;
  `src/runtime.unix.rs` the Unix root, bind and stale-socket check.
- `connection::nobody_listening(&io::Error)` is true when a connect found the
  socket missing (ENOENT) or refusing (ECONNREFUSED), read as std's
  `NotFound` and `ConnectionRefused` kinds; on Windows a missing path and a
  stale socket both refuse with `WSAECONNREFUSED`. Only these can begin to
  prove a session stale (#311).
- `connection::send(&SocketStream, &[u8])` sends what a socket takes now and
  never raises `SIGPIPE` in the client library's embedder: Linux sends with
  `MSG_NOSIGNAL`, and macOS needs `connection::quiet(&SocketStream)` once per
  socket to set `SO_NOSIGPIPE` (a no-op on Linux and Windows, which has no
  `SIGPIPE`). Platform files `src/connection.{linux,macos,windows}.rs` (#312,
  #318).
- `peer::accept(&SocketListener)` returns only authenticated streams.
  `peer::authenticate` checks a stream already accepted or connected;
  authentication must happen before hello and callers must drop rejected
  streams. These two are the seam's whole interface, declared once in
  `src/peer.rs`.
- Linux authenticates with `SO_PEERCRED` (`src/peer.linux.rs`); macOS uses
  `getpeereid` (`src/peer.macos.rs`). Both require the effective user's UID,
  in shared code (`src/peer.unix.rs`) whose inline tests hold the refusal of
  any other user. `tests/seam_peer.rs` is the contract suite every platform
  runs: this user's own connection is accepted and authenticated from either
  end.

## Monitor links

Seven seams for monitor links (#491, #499, #501, #509), each with one contract suite that every
platform's implementation passes by itself (`tests/seam_*.rs`, ONE-03). The
link code uses none of them: its callers do, and pass time and randomness in.

- `link_socket::listen(SocketAddr)` binds a `LinkListener`;
  `accept(deadline)` returns the next connection as a `LinkStream`.
  `link_socket::dial(SocketAddr, deadline)` connects one, and
  `link_socket::dial_named(&str, deadline)` connects to an address as its
  user typed it: a host name or an IP literal (an IPv6 one bracketed), a
  colon and a port, resolved at each dial and each result tried in turn. An
  address with no host or port is `InvalidInput`.
  `link_socket::dialable(&str)` is that rule by itself, for a caller that
  must not dial an address of another kind, such as one only a transport
  plugin can use.
  `LinkStream::read(&mut [u8], deadline)` reads what has arrived, `Ok(0)` at
  the end of the stream; `write_all` sends. Every expired deadline is
  `TimedOut`, and `dial` and `read` refuse a zero deadline as `InvalidInput`.
  Every deadline is waited out whole, as a Windows timeout can fire about
  8 ms early; no read or write blocks with a timeout, as one that times out
  leaves a Windows socket in no known state. `src/link_socket.rs` holds
  these rules and the contract. Its own tests drive the countdown of a
  deadline and the linger of a closed stream on a clock they move; the
  contract suite checks that no wait gives up sooner than its deadline.
  On Unix (`src/link_socket.unix.rs`) unsent bytes are limited with
  `TCP_NOTSENT_LOWAT`, whose number, and how a handed socket is read as
  listening, are Linux's and macOS's own (`src/link_socket.linux.rs`,
  `src/link_socket.macos.rs`); `tests/link_socket_unix.rs` bounds what a
  limited stream takes. On Windows (`src/link_socket.windows.rs`, ADR 0013)
  a listener sets `SO_EXCLUSIVEADDRUSE` before it binds and is watched
  through `WSAPoll`, and unsent bytes are not limited.
  `tests/link_socket_windows.rs` checks WLNK-03 on loopback: no other socket
  of the account binds the listener's address, with any option, and a port
  another socket holds is a start failure; and that a limited stream's
  short writes alone keep what it takes short. The suite's connect deadline uses
  a listener that never answers, made each platform's way
  (`tests/support/silent_listener.rs`): a full queue on Unix, conditional
  accept on Windows, where a full queue refuses at once.
- `key_storage::KeyStore::open(&Path)` is the owner-only `links/` folder,
  through `private::private_directory`. `store(name, contents)` writes a new
  owner-only temporary file beside the target, flushes it and renames it into
  place, and refuses empty contents. `load(name)` is `Ok(None)` only for a
  missing file. A file that is there has three outcomes, told apart by what
  was observed and never by an error code. It is read. It is damaged
  (`InvalidData`) when it was opened and found wrong: a link, a special
  file, a file another user owns or can reach, or an empty file. It is
  unreadable when the open, a check or the read itself failed: the error is
  `climon2_core::pairing::Unreadable`, which names the file and keeps the
  operating system's error, and `pairing::unreadable` finds it in an
  `io::Error` (#787). A name is one
  plain file name. The rules are shared; each platform's body says how a key
  file is opened, what makes it reachable by others and how it is replaced.
  On Unix (`src/key_storage.unix.rs`) a key file is opened with
  `O_NOFOLLOW`, must be `0600` and owned by the user, is replaced by `rename`
  and made durable by flushing the folder. On Windows
  (`src/key_storage.windows.rs`, ADR 0013) it is opened as itself with
  `FILE_FLAG_OPEN_REPARSE_POINT`, must be a plain file, not a reparse point,
  holding exactly the private descriptor, and is replaced by a
  POSIX-semantics rename (`FileRenameInfoEx`) on the handle that created and
  wrote the new file, which goes through while climon2's readers hold the old
  one with delete sharing. Where the file system has no such rename the new
  file is closed and moved by `MoveFileExW` with write-through. A
  replace a holder refuses is retried for up to a second, then fails naming
  the file, and the temporary file is removed. A read a holder refuses is
  retried for the same second, for every caller. A holder's refusal is the
  same three codes for both: 5, 32 and 33.
  Unix never retries. The retry's rules are in `src/key_storage.retry.rs`,
  apart from the Windows calls, so its tests prove the one-second bound on
  every platform on a clock they move. In a test build on Windows,
  `key_storage::hook` stands a thread's retry clock still, so the tests of a
  real holder prove the same bound, and a holder that lets go within it,
  without measuring real time. With `test-hooks` only, a retry on any other
  thread lasts five minutes, in a test's own process and in every command it
  runs, so a scanner that holds a file for longer than a second fails no test
  about something else (#1258). A test that itself refuses a file keeps the
  second for it: `hook::refusing` says so in its own process, and
  `CLIMON2_KEY_FILE_REFUSED=<path>` (`hook::REFUSED`) in a command's
  environment. `make_unreadable` (`tests/support/unreadable.rs`) does the
  first and gives the second (`told`). A folder at a key file's name keeps it
  too. A binary of a release archive has the second alone.
  `patience::Patience` gives the same retry to files that are not key files
  (#1259): `attempt(path, …)` runs a read or a replace of `path` again while a
  holder refuses it, and all that is done with one `Patience` shares one
  second. On Unix it is one try. The test hooks above govern it too.
  `KeyStore` implements `climon2_core::pairing::KeyFiles`, so the pairing
  store (#500) reads and replaces its three files through it.
  `tests/seam_key_storage.rs` and `tests/pairing_store.rs` run on every
  platform with the same expectations; `tests/support/key_files.rs` says
  what owner-only is on each (a mode on Unix, the private descriptor on
  Windows) and makes each kind of damage. The inline tests of
  `src/key_storage.unix.rs` hold what only Unix has: the owner check
  against another user, the single look and the folder flush.
  `tests/key_storage_windows.rs` adds
  WLNK-01 and WLNK-02, and `tests/cross_account_windows.rs` checks that a
  second account is denied `links/` and every key file in it, and a hub
  monitor's `links/status/` folder, status file and held lock (SEC-07-W).
  `tests/pairing_store.rs` runs that store on a real folder (STO-01, STO-02):
  the three files are plain owner-only files in an owner-only folder with the
  specified fields, the next process reads them back, every way of damaging a
  file is an error naming it, a removed identity is made again only at a
  relay's start, and a killed writer's `.<name>.<random>.tmp` file is never
  read as a record, because the store reads its three names and never lists
  the folder.
- `host_name::get()` is the machine's host name, as `hostname` gives it,
  which each side of a pairing suggests as its name: `gethostname` on Unix,
  `GetComputerNameExW(ComputerNameDnsHostname)` on Windows (#545).
- `randomness::fill(&mut [u8])` fills from the operating system's generator
  through the `getrandom` crate, with no fallback.
- `clock::monotonic()` is the time since the process first asked, for
  deadlines; `clock::wall()` is the time since the Unix epoch, for dates.
  `clock::rest(period)` is the pause of a loop before it looks again, a pace
  and never a deadline.
- `home_lock::take(&Path)` takes a lock one process at a time holds (`flock`),
  creating its owner-only file when missing and never opening it through a
  link. It returns `Taken::Held`, or `Taken::Busy` with the note the holder
  left through `Held::note`. Dropping the `Held` frees the lock, and the
  operating system frees it for a holder that dies. The relay holds
  `links/relay.lock` this way. On Windows (`src/home_lock.windows.rs`,
  ADR 0013) the lock is the open itself: the holder opens the private file for
  writing and lets others only read it, so every other taker is refused with a
  sharing violation and then reads the note. `tests/home_lock_windows.rs`
  checks WLNK-07: the holder's child does not hold the lock, and it is free at
  once after `TerminateProcess`. For the monitors' status files (#712),
  `home_lock::open` and `Opened::take` take a lock in two steps;
  `Held::names(&Path)` tells whether the path still names the file locked
  (on Unix a file can be deleted between the steps, or while it is held,
  which `tests/home_lock_unix.rs` checks; on Windows the holder's open lets
  no one delete or replace it, and a file deleted between the steps is
  `NotFound` at `take`); and `Held::remove(&Path)` deletes the lock file,
  on Unix while the lock is held and on Windows just after it goes, since
  Windows deletes no file its holder has open. `home_lock::shared(&Path)`
  (#793) tries the lock shared, without making the file: `None` while a
  holder has it, `Some(Shared)` otherwise, and `NotFound` when there is no
  file. Any number share it at once, and while one does `take` finds it
  busy, so `c2 monitor list` can ask whether a monitor runs without ever
  looking like one. On Unix it is `flock(LOCK_SH)` on a read-only open; on
  Windows an open that reads and lets others read and delete but not
  write, which the holder's writing open bars.
- `handover::Handover` is a relay's listeners and its home's lock on their
  way to the relay that replaces it for an upgrade (#509). The seam is
  `src/handover.rs`, which declares every item once, over
  `handover.unix.rs` and `handover.windows.rs` (with its part
  `handover.handles.windows.rs`); `handover.value.rs` is the neutral shape
  of the value both platforms share. `Handover::restart(Command)` gives
  both up to the program the command runs, names them in its environment
  as `CLIMON2_RELAY_HANDOVER`, and hands this process's place to it; it
  returns only the reason the program could not be started.
  `handover::handed(environment)` finds that value in the new relay's
  environment, the last one set winning, and `Handover::take(value, lock
  path)` takes them there once each is a listening TCP socket or holds the
  lock on that file; any other value is an error that leaves everything it
  named open and untouched. The port never closes and the home stays
  locked throughout, and only that program gets them (#1742, #1763).
  `Handover::pass(&mut Command)`, with the `test-hooks` feature, does
  `restart`'s first step alone, so a test takes the value back in its own
  process.
  On Unix the value is `<listener>,…,<lock>`: each descriptor closes on
  exec in this process, the command opens them across exec as its last
  step before it becomes the program, and `restart` then calls
  `handoff::replace`; a name matches the variable exactly. On Windows the
  value is `<pid>:<start>:<listener>,…,<lock>` and no handle is ever
  inheritable: `restart` starts the program through a handle list of the
  standard handles alone and waits for it, and `take` opens the named
  process, checks its start time, copies each handle from it, checks each
  copy as on Unix, and closes the named process's handles; a name matches
  the variable in any case. Tests: `tests/seam_handover.rs` (the contract),
  `tests/handover_unix.rs` and `tests/handover_windows.rs`.

## Processes and startup

- The `process` seam is `src/process.rs`, which declares every item once,
  over `process.linux.rs` (procfs), `process.macos.rs` (libproc),
  `process.unix.rs` (what the two share) and `process.windows.rs`. Its
  neutral items are `linux_identity`, `is_same_daemon`, `is_same_process`,
  `start_time`, `descriptor_limit`, `out_of_descriptors`, `exit` and
  `exit_immediately`. `process::unix` is the one exception module (ADR
  0003): Unix code with no counterpart on Windows, which only Unix platform
  files, the test terminal and tests reach. It goes private, bar
  `before_fork` and `Terminal`, when the session daemon's PTY mechanism and
  the CLI's `stop_daemon` move into this crate.
- `process::linux_identity(pid)` is a process's boot ID and start ticks on
  Linux, and `None` on macOS and Windows, which have no such identity.
- `process::start_time(pid) -> io::Result<Option<u64>>` uses `proc_pidinfo` on
  macOS and procfs boot time/start ticks on Linux; timestamps are Unix-epoch
  microseconds. Permission/inspection errors are **not** death.
  Linux treats both a missing stat path and `ESRCH` during its read as absence:
  reaping can invalidate an already open procfs descriptor.
- `process::is_same_daemon(metadata)` uses epoch start time on macOS and
  `daemon_linux_identity` (boot ID plus start ticks) on Linux. Linux's epoch
  conversion is clock-sensitive and is not stale-cleanup authority.
  Missing stable identity makes Linux cleanup fail safely, retaining metadata.
  A kernel boot ID that is not a canonical GUID is an error (#178), as any other
  unreadable identity: a session does not start, and no process counts as gone.
- `origin::current() -> io::Result<SessionOrigin>`, declared once in
  `src/origin.rs` with a platform file per OS (`src/origin.linux.rs`,
  `src/origin.macos.rs`, `src/origin.windows.rs`), is where this
  process runs (#133): on Linux the PID namespace as the inode of
  `/proc/self/ns/pid` and the machine ID from `/etc/machine-id`, absent when
  it is not 32 hex digits (`uninitialized`, for one) or when it does not survive a reboot: the last mount holding it
  (at `/etc/machine-id`, `/etc` or `/`) is a tmpfs or an overlay, as for
  systemd's transient `/run/machine-id` or a live system's root;
  on macOS the hardware UUID from `gethostuuid`, as 32 lowercase hex digits;
  on Windows `MachineGuid`. It is read once per process; a failed read is not
  kept. The Linux file's private `Sources` and `current_at` read the same
  from injected paths, for its unit tests. A daemon records it as `daemon_origin` for diagnostics (ADR 0005).
- `owner::check(home) -> Result<(), Refusal>` is the home owner check of ADR
  0014, which every command that uses a home and the daemon make first: a
  home without an `owner` record is claimed for this host (an owner-only file
  of its own, hard-linked into place, so racing first claims agree); a home
  another host owns is `Refusal::Foreign`; a recorded home this host cannot
  read its own origin for is `Refusal::Unchecked`; a record that is not a
  plain, valid file is `Refusal::Unreadable` and left alone. Without its own
  origin, or when the record cannot be written, it claims nothing and warns.
  `owner::check_as` takes the origin, and `owner::check_linking` also the link
  function, for tests. A claim stages its record under a random name, so a
  leftover never blocks it, and where linking fails creates the record in place
  exclusively. `owner::read` names the recorded owner without checking or
  claiming (`c2 home`), and `owner::release` removes whatever record is there,
  naming it: a link itself, never its target, and an empty folder; another
  folder is left with a message to delete it by hand (`c2 home release`). Two origins are one host when
  their stable machine IDs match; only without one on either side does the PID
  namespace decide.
- `private::open_plain_file` opens a file to read only when it is a plain
  file: never through a symlink (`O_NOFOLLOW`) or reparse point, and not a
  directory or FIFO.
- `process::unix::{wait,try_wait}` own reaping by PID and return core `ExitStatus`
  without portable-pty's lossy signal mapping. Do not also wait through
  portable-pty or `std::process::Child`.
- `process::unix::signal_group(group, Signal)` supports Hangup, Interrupt, Terminate,
  Kill, rejects 0, 1 (launchd) and out-of-range IDs, so `kill(0)`/`kill(-1)`
  are unreachable, and tolerates a nonexistent group. A unit test checks the
  refusal without sending a signal: under a mutant it would reach `kill(-1)`.
- `enclosing::current() -> Option<Enclosing>` is the session this process runs
  inside (#681): the one check behind the monitor's hidden row, `c2 attach`'s
  refusal of its own session, `c2 exec`'s nesting and bare `c2`'s notice.
  `within(environment)` is the same for an environment in hand, and
  `terminal(device)` is how a daemon names its session's terminal in
  `CLIMON2_SESSION_TERMINAL`. The named daemon must still run (by PID and
  start ticks on Linux, by PID and start time elsewhere), so a reused terminal
  number proves nothing. Then, on macOS and Linux, the named device must be
  this process's controlling terminal or where its standard output goes; on
  Windows, a child of the daemon must be attached to this process's console.
  A check that fails is logged and counts as outside. On Linux, so does a
  process in another PID namespace, which cannot see the daemon.
- `process::unix::Terminal::from_path(path)` identifies a terminal (a PTY slave) by
  its character device number; anything else is refused.
- `process::unix::TerminalSession::new(leader, terminal)` is the session a command
  leads on its PTY. Candidates for a session kill come **only** from kernel
  lists: `proc_listpids` on macOS, or procfs filtered by terminal and recorded
  job group on Linux; every candidate must also satisfy
  `getsid == leader` and not be the caller, and is signalled through a
  non-zero-PID-only kill. macOS asks the kernel for scoped candidate lists;
  Linux must enumerate procfs, but filters both candidates and session
  membership before signaling. It asks `getsid` for every procfs entry and
  reads the stat file only of the session's own processes, which makes a look
  several times cheaper (#645). It does not walk only the leader's
  descendants: a job whose parent exited is reparented outside them yet stays
  on the terminal, and its group must still be recorded. Zombies are not live
  Linux candidates. macOS detaches the terminal from the session when the leader exits, so
  `observe()` records the members' job groups while the leader lives.
  `kill()` observes once more, then SIGKILLs members in bounded rounds until
  none remain; it works after the leader was reaped. Processes that started
  their own session (setsid/daemonize) left the terminal and are never
  candidates. Callers reap only their own children.
- `process::unix::hangup(&mut session, close_master, grace)` observes job groups,
  closes every PTY-master handle through the caller's closure, asks `grace` to
  let the five seconds pass, reaps an exited leader, kills the session, then
  returns exact status.
- `process::unix::validate_cwd(&Path)` must run immediately before portable-pty spawn,
  which otherwise silently falls back to HOME. As with ordinary `chdir`, a
  concurrent directory removal can still race validation.
- `process::unix::before_fork()` must run on the forking thread immediately before
  every fork (pre_exec spawns, portable-pty spawn). macOS runs libnotify's fork
  handler in the child, which traps (SIGILL) or hangs if another thread was
  initialising libnotify at the fork; this call waits that initialisation out.
  Linux needs no libnotify preparation. `daemon::spawn` calls it itself.
- `process::descriptor_limit() -> u64` is, on Unix, the soft `RLIMIT_NOFILE`,
  read afresh; one that cannot be read is 0. `process::out_of_descriptors(&io::Error)`
  is true for EMFILE and ENFILE. `process::exit_immediately(code) -> !` ends
  the process with `_exit`, running no exit handlers and flushing nothing
  (#312).
- `descriptor_limit::raise(needed)` raises this process's soft
  `RLIMIT_NOFILE` to `needed`, or as far as the hard limit and, on macOS,
  `kern.maxfilesperproc` allow, never lowers it, and logs the outcome; a
  failure is a warning and nothing more. `descriptor_limit::restore()`
  puts back the soft limit the process had before its first raise. Only the
  monitor and relay executables raise theirs, never a library. Every program a
  process starts or becomes inherits its limit, and one that uses `select()`
  breaks above 1,024, so a process that raised its limit must restore it
  before it starts or becomes another program. On Windows `raise` and
  `restore` do nothing (#1256). The shared Unix work is in
  `descriptor_limit.unix.rs`; `descriptor_limit.linux.rs` and
  `descriptor_limit.macos.rs` give it each kernel's bound.
- `handoff::replace(Command) -> io::Error` hands this process's place to a
  program, after `descriptor_limit::restore()`. On Unix (`handoff.unix.rs`)
  the program replaces the process, under the same process ID; on Windows
  (`handoff.windows.rs`) the process starts it, waits and exits with its
  status. On success the caller never runs again; it returns only why the
  limit could not be put back, and then the program was not started, or why
  the program could not start. `handoff::wait_through_console_events()` does
  nothing on Unix (see [Windows](#windows)).
- `daemon::spawn(Command, configure)` calls `configure(&mut Command, fd: u32)`
  so the caller can append its readiness descriptor argument. On Unix
  (`daemon.unix.rs`) it uses exec via `Command::pre_exec(setsid)`, inherited
  pipe, null stdin/stdout, and the caller's stderr configuration, and in the
  child closes every other descriptor past stdio on exec: `daemon.linux.rs`
  with one `close_range`, `daemon.macos.rs` one descriptor at a time. No
  PTY-command environment is changed.
- `PendingDaemon::{id,wait_ready}` exposes the PID and enforces an absolute
  five-second deadline, from just before the daemon is created, on the
  monotonic clock. With `test-hooks` only, `daemon::spawn_paced` reads the
  deadline on a `daemon::Pace` the test gives, which also does the waiting, so
  a test of the deadline moves its own clock. With `test-hooks` only,
  `daemon::spawn` reads the five seconds on the hook clock that
  `CLIMON2_DAEMON_STARTUP_CLOCK`, in the environment the `Command` gives the
  daemon, names (`daemon::STARTUP_CLOCK`, `daemon.hook.rs`, #1226), the clock
  the daemon's own start-up runs on too; `daemon::ATTACH_CLOCK` beside it
  names the session daemon's clock for its first client's five seconds
  (#1247).
  `wait_ready(&[metadata, socket])` returns
  `Readiness::{Ready,Failed { code, message }}`; failure/EOF/timeout kills and
  reaps the daemon, then removes the supplied paths in order. Dropping a pending
  startup also kills/reaps it; callers that want file cleanup must call
  `wait_ready`. Successful startup leaves the daemon running.
- `daemon::stop(pid)` ends a ready daemon this process started whose session
  must not outlive it, and waits until it has ended: on Unix `SIGTERM` to its
  group, six seconds on the monotonic clock, then `SIGKILL` and a reap; on
  Windows at once. A daemon already gone is left alone. The CLI calls it when
  an `exec` cannot start its client.
- Daemons exclusively adopt the inherited pipe through
  `unsafe ReadinessWriter::from_inherited(number)`: on Unix the number is a
  descriptor, at least 3, which it marks close-on-exec before PTY spawn; on
  Windows a handle value, whose inheritance it clears. `send(&Readiness)` uses a bounded internal binary protocol:
  Ready byte, or Failed byte + big-endian code/UTF-8 length + message (4096-byte
  maximum, codes 125/126/127). Failure messages must contain no command content.

## Logs

- `logging::LogFile` opens each general log and each session's role logs as a
  new private file, never reopened. Its first line is the header: the time,
  `role=`, `pid=`, `version=`, and which process that pid was (#482):
  `started=`, in clock ticks since boot on Linux and microseconds since the
  Unix epoch elsewhere, and on Linux `boot=`, the boot ID, and
  `pid_namespace=`. A process keeps all of these when it becomes another
  program by exec. What it cannot read about itself is left out.
- `logging::prune(home, now)` deletes the logs last written more than seven
  days before `now`, in a climon2 home this host owns. A general log goes
  only once its process has ended; a session's folder only once the session
  has no metadata, every file in it is that old and no process named in one
  still runs. Age alone cannot tell, because a sleeping machine or a quiet
  process writes nothing (`src/logging.writer.rs`):
  - a pid that another process has now, by its start, does not keep a log;
  - a log whose process cannot be looked up, or that cannot be read, is kept;
  - so is one from another PID namespace until the machine restarts;
  - a log that names no process, as the client library's does not, goes by
    its age.

  It never waits, and a failure is only logged.
- `LogFile::capture_stderr` sends the process's standard error, panic
  messages included, into the log until the `StderrCapture` it returns is
  dropped. On every platform standard error becomes the write end of a pipe
  whose reader thread copies into the log, and dropping the capture puts
  back the standard error the process had and waits for the thread to copy
  the rest. On Unix (`src/logging.unix.rs`) descriptor 2 is the pipe, and a
  failure to end the capture is written to the restored standard error. On
  Windows (`src/logging.windows.rs`) the standard error handle is the pipe,
  and such a failure is dropped: the daemon there has no standard handles.

## Terminal

- `terminal::require_ttys()` checks stdin/stdout; `input()` duplicates stdin
  into an owned `File`; `size(&File)` uses TIOCGWINSZ and core's 80x24 fallback.
- `RawModeGuard::new(&File)` enters raw mode only after Attached.
  Drop and a chained panic hook restore termios only. One raw-mode
  owner is permitted in a process. No screen reset sequences are emitted.
- `Signals::client()` defers HUP/INT/TERM and coalesces WINCH.
  `terminal::STOPPING_SIGNALS` names the signals a client's
  `termination_signal()` can report: HUP, INT and TERM on Unix; 1 (close,
  logoff, shutdown) and 2 (Ctrl+C) on Windows.
- `command_terminal::CommandTerminal` is the terminal of a command that runs a
  transport plugin (#2402, #2436): raw from `open` to `give_back`, when stdin
  and stdout both are terminals. `look` gives what was typed, or the exit status
  once Ctrl+C, a signal or a lost terminal ends the command. It is built on this
  seam alone and is the same on every platform
  (`tests/command_terminal_unix.rs`).
- `terminal::Prompt::new(input, output)` is the terminal while `exec` waits
  for an answer to its nested-start prompt (#139): raw, input typed before it
  discarded (`tcflush(TCIFLUSH)`, `FlushConsoleInputBuffer`), `show` writing
  to `output` (stdout, from `terminal::output()`). `read_input` gives one
  key at a time (one byte; one console record on Windows), a lost terminal
  (EOF or EIO; a broken pipe or invalid handle on Windows, any other failure
  being returned) as `Input::Gone`, and a signal that would end the process
  as `Input::Ended`: 128 + HUP, INT, QUIT or TERM on Unix, 129 after a close
  and `0xC000013A` after Ctrl+Break on Windows. On Unix it installs its own
  `sigaction` handler, without `SA_RESTART`, for each of those four not
  ignored on entry (an ignored one stays ignored), and dropping it puts back
  exactly the dispositions it replaced, default actions included, so they
  end the process again while the session starts. Dropping it restores the
  terminal first, then the dispositions; on Windows, the console's modes
  first, then it removes its console handler routine. `new` installs the
  dispositions or handler before going raw, so a signal in between still
  finds them, and a failure undoes raw mode, then them. On Windows a record
  is read whole: keys decoded from it beyond the answer (a held key's
  repeats, a surrogate half) are discarded. `terminal::ask(input, output,
  text)` opens a prompt, shows `text` and answers it, mapping a hang-up
  anywhere (`terminal::hung_up`: EIO; a broken pipe or invalid handle on
  Windows) to `Answer::Gone`, as `read_input` does. `answer(self)` reads the answer
  through core's `Answer::read`, restores both, and only then checks for a
  recorded signal or console event, which wins over the answer
  (`Answer::or_ended`), so one arriving with or after Enter still ends exec.
  `termination_signal()` and `take_resize()` are polled by the event loop,
  which must reread the size and suppress unchanged resizes.
  `Signals::daemon()` ignores HUP/INT/PIPE and defers TERM. TERM and CHLD
  also write to a self-pipe, which `watch()` watches and `take_wakes()`
  empties, so the session loop's wait never sleeps through a termination or
  the command's exit, even one that came just before the wait began (#1461).
  Registrations are unregistered on drop; no terminal operations run in
  signal handlers.
- On Unix, `Bridged` holds a private `Nonblocking` (`src/terminal.unix.rs`)
  that makes both terminal handles nonblocking. It saves both flags before
  changing either, because stdin and stdout may share one open-file
  description, and restores them on drop through owned duplicates. Then the
  platform lets each go: on macOS one left non-blocking waits for its unread
  output to drain (`src/terminal.macos.rs`, #1120); Linux keeps that output
  for its reader, so `src/terminal.linux.rs` waits for nothing.
- `terminal::hung_up(&io::Error)` is true for a read that failed because the
  terminal was lost (EIO). Callers treat it like end of file.
- `terminal::Bridged::new(input)` is the terminal a client bridges (#321):
  stdin and an owned duplicate of stdout made nonblocking, read and written
  through `Read` and `Write`, with `watch_input()` and `watch_output()` as
  their wait slots and `size()`. A read that fails with `hung_up` reads 0
  bytes, the hang-up.
- `pty::allocation()` serializes PTY pair allocation per user (Darwin's
  EREDRIVEOPEN), in `src/pty.unix.rs`: Linux takes the lock too, as tests
  hold it to keep a daemon from starting its command.
  `pty::set_nonblocking(BorrowedFd)` makes a PTY master nonblocking and keeps
  its other status flags. `pty::output_ended(&io::Error)`, declared in the
  neutral `src/pty.rs`, is true for a read that failed because the command's
  side is gone (EIO on Unix, a broken pipe on Windows), the end of its output
  (#311).

## Waiting for readiness

- `waiting::wait(&mut [Watch], Duration) -> io::Result<usize>` is the one wait
  every tick loop and deadline uses (#310). It waits until a watched handle is
  ready or the timeout passes, and returns how many are ready. On Unix
  (`src/waiting.unix.rs`, one `poll`) the timeout is rounded up to whole
  milliseconds, so a deadline's last fraction is waited rather than spun, and
  saturates at `i32::MAX` milliseconds. Every failure, EINTR included, is
  returned; each caller decides whether a signal ends its wait.
- `Watch::new(impl Into<Watched>, Interest)` watches one handle for `Read`,
  `Write` or `ReadWrite`. `Watched` is neutral: every platform converts a
  `&SocketStream`, and platform files convert their own handles through `From`
  (a `BorrowedFd` on Unix; a `BorrowedSocket` or a waitable `BorrowedHandle`
  on Windows). `Watch::idle()` keeps a slot's place and is never ready. After
  a wait, `ready()` reports anything (what was wanted, a hang-up or an error)
  and `readable()` reports readable data only.
- `connection::wait` and the daemon readiness pipe wait through it;
  `connection::Interest` is `waiting::Interest`.

## Client libraries

- `notifier::Notifier` is the client library's notification descriptor
  (`new`), raised and cleared by `set(bool)`, and `notifier::Waker` each
  instance's waker (`Notifier::waker`), raised and cleared by `raise` and
  `clear`; neither ever blocks. Both are neutral wrapper structs declared once
  in `src/notifier.rs`, and `watch()` is each one's slot in a wait. Linux
  uses one nonblocking, close-on-exec `eventfd` (`notifier.linux.rs`), macOS
  a nonblocking, close-on-exec pipe (`notifier.macos.rs`); on Unix a waker is
  one more notifier (`notifier.unix.rs`). `DESCRIPTORS` counts 1 on Linux and
  2 on macOS. `descriptor()` is the number the C ABI hands out;
  `notifier::watch_raised(i32)` and `notifier::wait_raised(i32, Duration)`
  watch and wait on a notification descriptor the library handed out (#312).
- `native_path::NativePath::new(&Path).native()` is a path as it crosses the
  native interface (`cm1_path`), and `native_path::parse(encoding, bytes)`
  reads one back; `encode` and `decode` are the two halves without the
  encoding. `native_path::ENCODING` is the platform's one encoding: native
  Unix bytes as `CM1_NATIVE_UNIX` (`src/native_path.unix.rs`), refusing NUL,
  relative paths and `PATH_MAX` bytes or more; on Windows UTF-16LE code units
  as `CM1_NATIVE_WINDOWS` (`src/native_path.windows.rs`, #318). Each refuses
  the other encoding, and `native_path::RULE` words the refusal.
  `tests/seam_native_path.rs` is the contract every platform runs;
  `tests/native_path_unix.rs` and `tests/native_path_windows.rs` state each
  platform's encoding, rule and limits.
- `library::Loader::new(ExecutableHome)` loads the client libraries of one
  climon2 executable home. `climon2_core::layout::ExecutableHome` is absolute
  and canonical by construction and owns each library's path,
  `<home>/<version>/<library file>`. `load(&VersionName)` opens that path with
  `dlopen(RTLD_NOW | RTLD_LOCAL)` on Linux and macOS (`src/library.unix.rs`;
  what the two differ in is in `src/library.linux.rs` and
  `src/library.macos.rs`), never `current`, another version or a
  search path, and never closes a handle, including one it then refuses. The
  first successful load of a version is shared: later loads return the same
  `&'static Library`; two first loads racing on different threads may both
  open and validate it.
- A refusal is not remembered, so a later load tries again. A library refused
  before the dynamic loader opened it (missing library or dependency,
  incompatible architecture) can load once the installation is repaired, and
  a contained bootstrap failure can pass. Once a file is open, the process
  keeps its image, so a later load repeats any refusal of its symbol or
  description.
- A refusal is a `LoadError` naming the requested file, with one `Failure`
  per explicit cause. After a failed `dlopen` the loader's own checks decide,
  never `dlerror()` text, which is only quoted: a file it cannot open,
  missing or unreadable, is a `MissingLibrary`; a file whose header is not an
  x86-64 ELF header on Linux (`library::is_x86_64_elf`, which xtask's release
  checks share), or that has no slice dyld would load on macOS
  (`macho_best_slice_in_fd`), is an `IncompatibleArchitecture`; otherwise a
  `MissingDependency`. Then, with the handle kept: on macOS, an image other
  than the requested file, found through `DYLD_LIBRARY_PATH`, is a
  `SubstitutedImage`, checked before anything else: `dladdr` names the image
  of the bootstrap, and without one the requested file must be among dyld's
  images. On Linux that cannot happen: an absolute path is never redirected,
  so the requested file is the one loaded. No `climon2_client_get_interface` is a `MissingSymbol`; a refused
  revision 1 is an `UnsupportedRevision`; a contained bootstrap failure
  (`CM1_INTERNAL_ERROR`) that cleared the output, which the loader sets to a
  value no bootstrap returns, is a recoverable `BootstrapFailure`, and one
  that did not is a `MalformedDescription`; a release text
  other than the version is a `WrongRelease`; and any other answer without a
  description, another revision or a nonzero reserved field, a release text
  that is null or longer than 255 bytes (no version folder name is longer), a
  missing requirement or an incomplete function table is a
  `MalformedDescription`.
- Requirements must be present: each one an instance needs is nonzero (its
  local allocation, owner stack and instance descriptors, and a worker stack
  whenever it needs workers), and the reserved field is zero. The loader sets
  no upper bound: admission (#120) refuses requirements incompatible with the
  admitted limits.
- `Library` exists only validated: `requirements()`, `functions()` (a
  `Functions` table whose eleven entries cannot be absent) and `bootstrap()`
  for observers of the C ABI itself. The monitor (#106), the client
  executable (#100, #101), the Library-layer host, xtask's release checks and
  the PERF-01 harness (`climon2-measure`, to read requirements) load through
  it. Environment variables such as `LD_PRELOAD`,
  `LD_AUDIT`, `LD_LIBRARY_PATH` and `GLIBC_TUNABLES` are neither cleared nor
  a reason to refuse.

## The plugin file check

A transport plugin is an optional program a climon2 host starts, with a
metadata file beside it (spec #2370). `plugin_file::Check` says whether a
plugin's two files are ones no other user could have replaced (#2389). A
host runs it before every start of a plugin, and `c2 plugin list` runs it
for every plugin it shows. It remembers nothing between runs and never
repairs what it finds.

- `Check::real()` is this platform's check of the real files, and
  `run(executable, metadata)` gives a `Refusal`, or `Checked`: the two paths
  the check resolved the files to and examined. A host reads and starts
  those, not the names it asked about.
- On Linux and macOS each file is first resolved through any symbolic link,
  and what it resolves to is checked. It must be a regular file, and the
  executable must be one the user may run (`NotRegular`): by the owner's
  execute bit when the file is the user's own, by the group's or the others'
  bit when it is root's, and by any of them when the user is root. It must be
  owned by the user or by root, and neither its group nor others may write it
  (`Replaceable`, with which of the two). The folder the file's name is in,
  the folder of every link on the way, up to 40 links, and the folder its
  target is in must be owned and kept the same way. A
  refusal names the part at fault: the executable, the metadata file or a
  folder. A file that is not there is `Missing`, and whatever cannot be
  examined is `Unchecked`, never passed.
- The check does not cover the folders above those, or a change made after
  it by the user or by root. It comes before the use and cannot bind what
  happens to a file afterwards: the program is started by the path that was
  checked, not from a file held open.
- `Check::unix(source)` runs the same rules over file facts a `Source`
  supplies: the user's ID, where a path resolves to, where a link at a path
  leads, and a path's kind, owner and permission bits. Tests use it, on every platform, for cases
  real files cannot make without a second account.
- On Windows (#2440) the executable, the metadata file and the folder each is
  in are examined as themselves, and one that is a link is refused: a symbolic
  link, a junction, a placeholder for a file kept online or any other reparse
  point. Each file must be a regular file; whether Windows can run the
  executable is only learnt at its start. The user, Administrators, SYSTEM or
  TrustedInstaller must own each of the three, and its access list may give
  nobody else more than read and execute. Entries that deny, and entries a
  folder only hands on to what is made in it, are ignored. An entry with a
  condition counts as if the condition were met. A file with no access list, as
  on a drive that keeps none, is refused. The refusal is `Exposed`, with the
  path at fault and the account's name, or its identifier when it has no name.
  A list with an entry the check cannot read is `Unchecked`.
- The Windows check is looser than the
  one [ADR 0013](../../docs/adr/0013-windows-link-security.md) makes of files that hold secrets:
  [ADR 0028](../../docs/adr/0028-transport-plugins-are-separate-programs.md#windows)
  says why. It has the same limits as the Unix one.
- `Check::windows(source)` runs the Windows rules over the facts an
  `AccessSource` supplies, on every platform.
- `looked_up_as(file_name)` gives the name a plugin's file is looked up by: in
  lower case on Windows, whose file system ignores case.

`tests/seam_plugin_file.rs` is the contract suite, over supplied facts:
acceptance scenario PLG-03's cases for each file and the folder (missing, a
directory, not executable, owned by another user, group-writable and
world-writable), which execute bit counts for which user, a link's target
and its folder, the folder of every link in a chain and a chain that does
not end, the paths a passing check gives, the order faults are named in, and
that every run reads the facts afresh. `tests/plugin_file_unix.rs`
makes the mode, directory and symbolic-link cases on real files on Linux and
macOS. The contract suite also holds acceptance scenario WPLG-02's cases for
the Windows form, and `tests/plugin_file_windows.rs` makes them on real files:
each owner, the entries that count and those that do not, no access list, each
kind of link, the user's profile and local application data untouched, a
folder every user may change, and that no owner or access list is changed.

## Starting a plugin

`plugin_process::start(program, home)` runs a transport plugin's program
(#2396), once [the plugin file check](#the-plugin-file-check) has passed it.
A plugin is a third party's program, so the start promises the following.

- **What is run.** The file at `program`, which must be a full path, with
  the one argument `serve`. No shell is involved and `PATH` is never
  searched. The environment is the host's own, with nothing added or
  removed, and `home` is the working directory.
  `start_by_hand` is the same start with no argument, for
  `c2 plugin check` alone (#2435).
- **What the plugin holds.** Three pipes as its standard input, output and
  error, and no other descriptor or handle of its host.
- **The host never waits.** `send` takes as many bytes as fit now and says
  how many; `output` and `diagnostics` give what is there now, at most
  `MOST_READ` bytes a call. The caller decides how much unsent input it
  keeps.
- **A group that ends whole.** On Linux and macOS the plugin runs in a
  process group of its own. `kill` ends every process of the group, and the plugin itself if it
  has left the group, and waits for the plugin; it
  is safe to call again, and after the plugin has exited. Dropping a
  `Process` kills too. `close` closes the plugin's standard input, which a
  plugin must take as a stop. `left_running` counts what the plugin started
  and has left in the group, without the plugin itself or its guard.
- **A job on Windows.** There the plugin runs in a job object of its own,
  inside its host's jobs if it has any, and is in it from its creation, so
  before any code of its own runs. No process in the job can be started
  outside it. `kill` ends the job, and so everything the plugin started.
  `output` ends once the plugin's own process has exited and what it had
  written by then is given, even while a process it started still holds the
  pipe: the host then ends the job. `left_running` leaves out the system's
  console host.
- **A hidden console.** On Windows the plugin has a console of its own with
  no window, which what it starts shares. It is never the host's, so the
  plugin has neither the user's keys nor the host's screen. A file Windows
  cannot run fails the start, and no error box is shown for it.
- **The host's own end.** On Linux a guard process, forked from the host,
  leads the group and ends it when the host is gone by any means.
  `ENDS_WITH_HOST` says whether the platform does this. It is `false` on
  macOS, where a plugin that ignores its standard input closing outlives a
  host that was killed. The guard needs Linux 5.9: on an older kernel it
  cannot let go of the host's files, so it leaves and the plugin runs as on
  macOS. On Windows the system ends the job when the host is gone by any
  means.
- **Limits.** On Linux and macOS, a process that a plugin moves into another group or session is
  not ended with it. A plugin that moves itself there ends by a kill, but not
  with a host that is gone. The host must ignore `SIGPIPE`, as every Rust program
  does, or a write to a plugin that has gone would end it. On Windows a
  program that a plugin asks another process to start, such as a service, is
  not in the job and does not end with it. There a program that the plugin
  starts can also inherit the plugin's own three pipes, as Windows lets every
  child do, unless the plugin prevents it.

`tests/seam_plugin_process.rs` is the neutral contract.
`tests/plugin_process_unix.rs` covers the start, the pipes and the kill on
Linux and macOS with small shell scripts as plugins,
`tests/plugin_process_linux.rs` the guard, with a host that is a process of
its own, and `tests/plugin_process_windows.rs` the start on Windows, its
job, handles and console, with that test program itself as the plugin.

## Windows

Platform files, named `.windows.rs`, give the Windows bodies (#316; ADR 0003, "Windows
I/O and transport"; docs/for-humans/windows/lifecycle.md, "Identity and liveness"):

- `src/runtime.windows.rs`: `RuntimeDirectory::prepare` uses
  `%LOCALAPPDATA%\c2` as its root (created when missing and not checked;
  `LOCALAPPDATA` must be absolute) and names the directory `<hash8>`, with no
  uid. The directory is prepared by `private::private_directory`, so an
  unsafe one fails with the "unsafe runtime directory" error; the socket file
  inherits its one ACE. The socket-path budget is 107 bytes; over it,
  `socket_path` and `bind` fail, and `exec`'s own failure is 125.
  `SocketStream` and `SocketListener` wrap a `socket2::Socket`; `connect`
  makes an AF_UNIX stream socket and connects it to the path.
  `SocketFreshness` does nothing: nothing ages
  `%LOCALAPPDATA%`. `validate_stale_socket` accepts a
  missing path and a reparse point tagged `IO_REPARSE_TAG_AF_UNIX` (std
  reports a socket as a regular file), and refuses anything else, links and
  junctions included.
- `src/waiting.windows.rs`: `Watch` and `wait`. A socket (a `&SocketStream`
  or a `BorrowedSocket`) is watched with `WSAPoll`; a waitable
  `BorrowedHandle`, such as a manual-reset event, with
  `WaitForMultipleObjects` (#321), ready while signalled whatever the
  interest; the notifier's event is watched through `Notifier::watch`. One
  wait watches sockets or handles, never both. `Watch::idle()` keeps a slot
  that is never ready, as on Unix. A Windows wait can return up to a clock
  tick early with nothing ready, so `wait` waits again until the timeout has
  passed, reading the time from a clock its unit tests move. One
  `WaitForMultipleObjects` takes at most 64 events, so a wait on more watches
  the first 64, and any event already signalled, beyond them too, ends it at
  once (#327, the monitor's instances).
- `src/origin.windows.rs`: `origin::current`, the machine's `MachineGuid`
  from `HKLM\SOFTWARE\Microsoft\Cryptography` in the 64-bit view (#133),
  which the home owner record holds.
- `src/process.windows.rs`: `start_time`, `is_same_process` and
  `is_same_daemon`. A daemon is its PID plus its `GetProcessTimes` creation
  time in epoch microseconds. Only "no such process"
  (`ERROR_INVALID_PARAMETER`) or a process that has exited while its object
  is still held reads as gone; any other failure, such as access denied, is
  an error and never evidence of death. `descriptor_limit` is the kernel's
  per-process handle table, 2^24 entries, as Windows has no soft limit.
  `exit(status)` ends the process at once with all 32 bits of `status`,
  through `TerminateProcess` (#323), as the client exits; on Unix it exits
  with the status's low eight bits. `exit_immediately` also ends it with
  `TerminateProcess` and all 32 bits (#327); on Unix it is `_exit`, which
  skips exit handlers.
- `src/presentation.windows.rs`: `local_datetime` uses the system's offset
  for the instant, as does `utc_offset`, which the relay's events pane
  stamps its lines by (#515); `columns` is the visible console window's
  width, or 80 when stdout is not a console.

For the session daemon and detached `exec` (#317; docs/for-humans/windows/lifecycle.md,
"Starting the daemon" and "Starting the command"):

- `src/daemon.windows.rs`: `spawn` starts the daemon with one
  `CreateProcessW`: detached, breaking away only when the caller is in a
  job, suspended until `IsProcessInJob` shows it left every job, with null
  standard handles, its own folder as working directory, exactly the
  variables set on the `Command`, and a one-entry handle list holding the
  readiness pipe, whose handle value it gets as `--readiness-fd`. A spawn
  refused in a job, or a daemon still in one, fails ("cannot leave the job")
  and the daemon is ended. The readiness reply is the same bytes as on Unix,
  read on a thread of its own until the same deadline.
  `ReadinessWriter::from_inherited` takes the handle value and clears its
  inheritance.
- `src/pty.windows.rs`: `ConPty::load` loads `conpty.dll` by full path from
  a folder, its imports limited to that folder and System32, and refuses a
  folder without `OpenConsole.exe`. `open` creates the session job
  (`BREAKAWAY_OK` and `KILL_ON_JOB_CLOSE`) and the pseudoconsole;
  `Opened::start` sets the given variables in this process, clears an
  inherited "ignore Ctrl+C", starts a `command::Launch` with one
  `CreateProcessW` carrying the pseudoconsole and the job, inheritance off
  and null standard handles, and releases the pseudoconsole. `Hosted` reads output and writes
  input through one thread each and a bounded channel; `output_ended` is
  `ERROR_BROKEN_PIPE`. `Hosted::wait` is one `WSAPoll` over the caller's
  sockets and a `notifier::Waker`, which the output thread raises after each
  chunk it queued and a third thread raises once the leader ended, so the
  daemon sleeps until something happens (#1926). The output side is
  `src/pty.output.windows.rs`. `try_wait` reads the leader's handle; `close`, `end`
  (the job terminated with `0xC000013A`, then the leader's status) and
  `finish` are hang-up's steps. The output thread drops the pseudoconsole's
  start-up negotiation from the start of the output (#325), and the input
  thread first answers its device attributes request, so the answer to the
  command's own request reaches the command (#328). From `close` on, the
  output thread drops what it reads and no output ends a wait: nothing
  reads the output during the grace, and a program writing as it ends on the
  close, as vim does, would otherwise block until the job ends it (#328).
- `src/command.rs` (#322; docs/for-humans/windows/lifecycle.md,
  "Command resolution and arguments") declares the seam on every platform:
  `launch(command, arguments, cwd)` returns the `Launch` the system's start
  call is given, or a `Refusal`; `representable(command, arguments, cwd)` is
  false only for `Refusal::Unrepresentable`, the check `c2 exec` makes before
  it starts a daemon. `src/command.windows.rs` searches with this process's
  `PATH` and `PATHEXT`: each absolute `PATH` folder in order and in each the
  `PATHEXT` extensions in order (`.COM;.EXE;.BAT;.CMD` when unset or empty),
  never the current directory or a relative entry; a name with an extension
  is tried as typed first; a command holding `\`, `/` or `:` is found from
  `cwd` instead. Its `Launch` is the resolved path as the application and the
  command as typed, then the arguments, quoted by the C runtime's rules; or,
  for a `.bat` or `.cmd`, the system folder's `cmd.exe` given
  `/e:ON /v:OFF /d /c ""<script>" <arguments>"` with Rust std 1.96.0's batch
  escaping. It refuses with `Refusal::NotFound`, or
  `Refusal::Unrepresentable` for a batch argument holding CR, LF or NUL.
  `src/command.unix.rs` resolves nothing, since the exec finds the command,
  and refuses only a NUL, which no exec can pass. The search's unit tests
  are inline in `src/command.windows.rs`. `tests/command_windows.rs` checks
  the refusals and `representable`, and runs a corpus of `cmd.exe`'s special
  characters through a real `.cmd` in the pinned ConPTY: `cmd.exe` gets the
  command line std gives it, and the arguments reach the program the script
  runs unchanged. `tests/command_unix.rs` checks the Unix refusal, and
  `tests/seam_command.rs` is the contract suite every platform runs.
- `src/peer.windows.rs`: `accept` and `authenticate` check nothing: Windows
  AF_UNIX has no peer credentials, and the private runtime directory keeps
  other users out.
- `src/terminal.windows.rs`: a detached daemon's `Signals`, which never
  report a termination signal.
- `src/logging.windows.rs`: `capture_stderr` makes a pipe the standard error
  handle and copies it into the log until dropped.

For the client library and `c2 kill` (#318; library embedding, "Windows"):

- `src/library.windows.rs`: the loader opens the library with
  `LoadLibraryExW` and `LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR |
  LOAD_LIBRARY_SEARCH_SYSTEM32`, never frees it, and refuses it as a
  `SubstitutedImage` when `GetModuleFileNameW` names another file. A failed
  load is a `MissingLibrary` when the file cannot be opened, an
  `IncompatibleArchitecture` for `ERROR_BAD_EXE_FORMAT` or a PE machine other
  than x86-64, and otherwise a `MissingDependency`; no bootstrap export is a
  `MissingSymbol`.
- `src/notifier.windows.rs`: the notification descriptor is an unnamed,
  non-inheritable manual-reset event whose handle travels in the `int32_t`
  output (ADR 0008); the waker is a loopback UDP socket connected to itself,
  the only kind of handle that can wake the instance's `WSAPoll`.
- `src/connection.windows.rs`: sends with no setup.
- `src/native_path.windows.rs`: `CM1_NATIVE_WINDOWS` paths, at most 32767
  code units, with unpaired surrogates kept.
- `src/process.windows.rs` adds `out_of_descriptors` (`WSAEMFILE` or
  `ERROR_TOO_MANY_OPEN_FILES`).

`tests/pty_windows.rs` proves the PTY seam against the pinned ConPTY that
`climon2-test-term` fetches and verifies. The unit tests in
`src/pty.windows.rs` prove, against the same ConPTY, that `Hosted::send_break`
and `break_console` end a program keeping the default handler while the
helper survives its own Ctrl+Break, that a break sent before the leader has
joined its console reaches it once it has, and ends with a leader that never
joins (#1788), and that a working directory over 260 characters fails to start
(`WIN-11`). Those in `src/pty.output.windows.rs` prove, on waits without a
timeout, that output queued after a wait looked and before it sleeps ends it,
that everything queued ends waits until it is read, that the output's end ends
one wait only (#1921), and that nothing does after a hang-up. Detached
`exec`'s tests in `climon2-cli` prove the daemon's start. `tests/notifier_windows.rs`,
`tests/native_path_windows.rs` and the new cases in `tests/connection_windows.rs`
and `tests/process_windows.rs` prove the client library's seams;
`tests/library_windows.rs` proves the loader against the client library
stand-in, which `climon2_fixtures::stand_in` compiles with MSVC, exact, with
one defect, or needing a library of its own (#1627, #1635): the exact path
and the module that stays loaded, two modules for two files of one name, each
refusal (a missing library, a missing export, a file that is no x86-64 DLL, a
missing dependency), no hard-error dialog, and a dependency found only
beside the library or in System32. `climon2-client`'s
`tests/library_windows.rs` proves the same against the built library and
altered copies of it.

For interactive `exec` and `attach` (#321; docs/for-humans/windows/lifecycle.md,
"Hand-offs" and "Client console"):

- `src/terminal.windows.rs`, with its parts `src/terminal.bridge.windows.rs`
  (`Bridged`, its threads and the decoding of key records) and
  `src/terminal.prompt.windows.rs` (`Prompt`): `require_ttys` needs console handles for stdin
  and stdout; `input` duplicates the console input; `size` is the console
  window's. `RawModeGuard` clears processed, line and echo input and quick
  edit, sets VT input, window input and the extended flags, adds VT
  processing and no automatic newline to output, and sets both code pages to
  UTF-8; its drop, or the panic hook, restores all four. `Bridged` reads
  console input on one thread and writes output on another, each through a
  bounded channel and each signalling an event that `watch_input` and
  `watch_output` return. Only key-down characters become input, as UTF-8,
  and a chunk ends with an Escape only when the console holds no more (#2316); a
  window-size record sets the resize `Signals::take_resize` reports; output
  is cut only between whole characters (`climon2_core::utf8`) and drained
  when the bridge ends. The client's `Signals` take Ctrl+C as signal 2 and
  close, logoff and shutdown as signal 1, whose handler holds the process
  until the client has exited 129; Ctrl+Break is a break,
  `Signals::take_break`, which the client sends to the session (#326).
  `LONE_ESCAPE` is 50 ms: how long the client's bridge holds a lone Escape
  before it passes it on (#328); on Unix it is `None`, and the Escape waits
  for the next byte.
- `src/pty.windows.rs` (#326): `Hosted::send_break` starts a helper, given
  the leader's PID, detached and unwaited; `break_console` is the helper's
  work: it attaches to the leader's console, once the leader has joined it
  (#1788), ignores Ctrl+Break itself and generates it there. On Unix,
  `Signals::take_break` is always false.
- `src/handoff.windows.rs`: `replace` starts a child, waits for it and exits
  with its raw status, as the launcher hands off to the CLI;
  `wait_through_console_events` is its handler routine alone: Ctrl+C and
  Ctrl+Break are the child's, and a close waits three seconds, then exits
  129. The wait passes on a clock its unit tests replace.
- `src/notifier.windows.rs` gives `Notifier::watch` and `watch_raised` the
  wait slots of a notifier's event and of a notification descriptor.

`tests/terminal_windows.rs` and `tests/handoff_windows.rs` host this crate's
test binary in the pinned ConPTY under the harness's Windows Terminal model:
the modes, code pages and their restoration after a drop and after a panic;
key-down-only UTF-8 input; resize; whole characters and drained output; the
console preflight; Ctrl+C, Ctrl+Break and close; and the hand-off's statuses,
console events and close wait. `tests/terminal_windows.rs` also runs under
the VS Code model: plain VT keys, resize, and its close reaching a client
under its shell as a hang-up. Under both models `WIN-04`'s key table reaches
a raw, bridged console as the bytes xterm sends, and a real Ctrl+C ends a
program waiting at a prompt with 130 once it called `end_on_interrupt`
(Ctrl+Break too, under Windows Terminal). A host that stops reading stalls
only the bridge's output, whose writes are refused, never waited in, and
everything arrives once it reads again (`LIM-06`).

## Behavioral evidence

`tests/seam_runtime.rs` is the `runtime` seam's contract suite, which every
platform runs: a chosen folder of 61 bytes holds a socket that binds
(`a_chosen_folder_of_61_bytes_holds_a_session_socket_that_binds`); a
connection carries bytes both ways
(`a_connected_stream_carries_bytes_both_ways`,
`incoming_gives_the_next_connection`); a stream shut for writing writes no
more (`a_stream_shut_for_writing_writes_no_more`); a stream closed once it
may be loses nothing it wrote (#2224,
`a_stream_closed_once_it_may_be_loses_nothing_it_wrote`); nonblocking reads and
accepts fail with `WouldBlock`
(`nonblocking_reads_and_accepts_fail_instead_of_waiting`); and only a socket
or nothing may be removed as a stale socket
(`only_a_socket_or_nothing_may_be_removed_as_a_stale_socket`).

`tests/runtime_unix.rs` (Linux and macOS):
`issue18_home_is_created_then_canonicalized_and_socket_is_private_and_authenticated`,
`bind_admits_a_103_byte_path_and_refuses_104_bytes`,
`binding_puts_the_process_umask_back`,
`a_link_to_a_socket_is_refused_as_a_stale_socket`,
`a_stream_may_be_closed_though_its_peer_stays` (#2224),
`production_runtime_isolates_homes_and_authenticates_real_sockets`, and the
chosen folder's checks (#134), such as
`a_folder_others_could_use_is_refused_and_never_repaired`.
`tests/runtime_linux.rs`:
`live_socket_and_directory_are_refreshed_before_tmp_cleanup`.
`tests/runtime_macos.rs`:
`a_refresh_leaves_the_socket_and_its_directory_as_they_were`.

`tests/seam_private.rs` is the `private` seam's contract suite, which every
platform runs with the same expectations (`tests/support/key_files.rs` says
what owner-only is on each): a file is created only where nothing is
(`an_existing_file_is_never_replaced_or_opened_by_a_creation`,
`a_dangling_link_at_a_new_files_name_is_refused_and_nothing_appears_at_its_target`,
`a_file_in_a_missing_folder_is_not_created_and_neither_is_the_folder`); a
folder is created owner-only and otherwise refused and never repaired
(`a_missing_folder_is_created_owner_only_and_passes_again_as_it_is`,
`a_folder_whose_parent_is_missing_is_refused_and_the_parent_is_not_created`,
`a_folder_others_could_use_is_refused_as_unsafe_and_never_repaired`,
`a_file_standing_in_for_a_folder_is_refused_as_unsafe_and_kept`); and a file
is read only when the name itself is a plain file
(`a_plain_file_is_opened_and_read`,
`a_link_to_a_plain_file_is_never_opened_for_its_target`,
`a_folder_is_not_opened_as_a_plain_file`).
`tests/private_unix.rs` (Unix only) holds the Unix facts:
`issue18_private_directory_refuses_symlink_file_and_permissive_mode_without_repair`,
`issue18_private_directory_refuses_existing_root_owned_directory_without_repair`,
`issue311_a_private_file_is_new_owner_only_and_never_a_symlink`,
`issue312_a_new_file_keeps_the_umask_and_never_replaces_a_file`, each
group or other permission bit refused by name
(`a_folder_with_any_group_or_other_permission_is_refused_and_left_as_it_was`),
a link, a file or a FIFO in a folder's place
(`a_link_a_file_or_a_fifo_standing_in_for_a_folder_is_refused_as_no_real_directory`),
and what `open_plain_file` refuses
(`a_link_to_a_plain_file_is_not_opened`,
`a_fifo_is_refused_as_not_a_plain_file_without_waiting_for_a_writer`).
Inline tests in `src/private.unix.rs` pin `has_private_descriptor`.

The logging suites set each log's time and the time `prune` is given
(#482), from `tests/support/log_times.rs`. `tests/seam_logging.rs`, the
contract suite every platform runs, holds the names, headers and links of
each log, `general_logs_are_pruned_only_after_exactly_seven_days`,
`a_running_process_keeps_its_logs_however_long_they_are_quiet`,
`a_log_is_kept_for_its_pid_alone_and_pruned_by_age_without_one`, and the
capture of standard error: `daemon_stderr_and_panics_are_captured` and
`ending_the_capture_restores_stderr_after_copying_into_the_log`, each in a
child of the test binary. `tests/logging_unix.rs` (Unix only) holds each
log's mode, the refusal of links, and
`a_process_keeps_the_logs_it_wrote_before_exec_until_it_ends`;
`tests/logging_linux.rs` (Linux only) the `boot=` and `pid_namespace=`
header fields and
`a_log_from_another_pid_namespace_is_kept_until_the_machine_restarts`.
Inline tests in `src/logging.unix.rs` pin what ending a capture reports.

The `presentation` seam (#37, #316, #515) says how `list` shows a time
and how wide its table may be, the offset from UTC the relay's events pane
stamps its lines by, and, with `forward_delete_needs_fn`, whether Forward
Delete needs Fn, which the terminal interface names its Delete key by (true
on macOS only; inline tests of `src/presentation.linux.rs`,
`src/presentation.macos.rs` and `src/presentation.windows.rs` pin it on
each). `tests/seam_presentation.rs`, the contract suite every platform runs:
`output_to_no_terminal_is_80_columns_wide`,
`a_shown_time_is_the_instant_moved_by_its_offset_from_utc` and
`an_instant_beyond_the_calendar_has_no_offset_from_utc`.
`tests/presentation_unix.rs` (Unix only) runs a child of the test binary
under each `TZ` and on a pseudoterminal of each width:
`issue37_created_time_uses_the_subprocess_local_timezone`,
`the_offset_from_utc_is_the_subprocess_local_timezones_at_each_instant` and
`issue37_table_width_follows_real_stdout_terminal_with_80_fallback`.

`tests/connection_unix.rs`: `issue19_socket_connection_waits_for_real_readiness_until_the_deadline`,
`issue311_only_a_missing_or_refusing_socket_says_nobody_listens` and
`issue312_a_send_to_a_closed_peer_fails_and_raises_no_sigpipe`, which sends
in a child of the test binary with `SIGPIPE`'s default action restored (test
binaries ignore it). `tests/connection_macos.rs`:
`issue312_quiet_reports_a_descriptor_that_is_not_a_socket`. The unit tests
in `src/pty.unix.rs` cover the allocation lock, `set_nonblocking` and
`output_ended` (#311). `tests/pty_unix.rs`:
`concurrent_processes_allocate_ptys_without_kernel_races`, 32 processes that
open a pair together on the test's go and hold it until all have.

The home suites (#155) run each case in a child of the test binary
(`tests/support/home_child.rs`), with the environment or path under test.
`tests/seam_home.rs`, the contract suite every platform runs:
`issue155_an_executable_finds_its_layout_from_its_own_path` (a hard link of
the test binary in a version folder) and
`issue155_an_executable_outside_a_version_folder_has_no_layout`.
`tests/home_unix.rs` (Unix only) proves the Unix names:
`issue155_the_environment_names_the_climon2_home`,
`issue155_the_canonical_climon2_home_is_created_and_resolved` and (#313)
`issue313_the_environment_names_the_default_executable_home`.
`tests/home_windows.rs` (#313, Windows only) proves the Windows names the
same way:
`issue313_the_profile_names_the_climon2_home_on_windows` and
`issue313_local_application_data_names_the_default_executable_home_on_windows`.

The `enclosing` suites (#681) stand in for a session's daemon and start the
test binary in the role `enclosing_role`, which reports whether
`enclosing::current` finds it inside the session its environment names.
`tests/seam_enclosing.rs`, the contract suite every platform runs:
`a_daemon_names_itself_and_the_device_it_gives`,
`an_environment_naming_no_session_is_inside_none` and
`a_terminal_whose_daemon_has_ended_is_no_ones`.
`tests/enclosing_unix.rs` (Unix only) runs the role in a new system session
on a pseudoterminal of its own:
`a_terminal_is_a_processs_own_by_controlling_it_or_showing_its_output`,
`a_process_on_no_terminal_is_outside_every_session` and
`a_process_on_another_terminal_is_outside_the_session_it_names`.
`tests/enclosing_windows.rs` (Windows only) hosts the role on a pseudoconsole
of the pinned ConPTY, or on no console:
`a_process_on_the_sessions_console_is_inside_it`,
`a_process_on_another_console_is_outside_the_session_it_names`,
`a_process_on_no_console_is_outside_every_session` and
`a_daemon_names_its_start_time`. The inline tests of `src/enclosing.windows.rs`
cover reading a console's whole process list and the errors that end it.
`climon2-cli`'s `tests/enclosing.rs` still proves the same through bare `c2`.

`tests/private_windows.rs` (#339, Windows only, run by CI's Windows Test job
and the Windows gate) reads descriptors back independently, with Windows
PowerShell's `Get-Acl`, and needs the right to create symbolic links (CI and
an elevated session have it):
`a_dangling_file_link_at_the_final_name_is_refused_and_nothing_appears_at_its_target`,
`an_existing_file_is_refused_and_kept`,
`a_name_holding_a_nul_is_refused_and_nothing_is_created_at_its_prefix`,
`a_created_file_carries_exactly_the_private_descriptor`,
`a_prepared_folder_carries_exactly_the_private_descriptor_and_preparing_again_keeps_it`,
`a_folder_whose_parent_is_missing_is_not_prepared`,
`a_folder_with_the_inherited_descriptor_is_refused_and_left_unrepaired`,
`a_folder_with_an_extra_ace_is_refused_and_left_unrepaired`,
`a_file_standing_in_for_a_folder_is_refused`,
`a_junction_or_directory_link_standing_in_for_a_folder_is_refused`,
`a_general_log_is_a_private_file_in_private_folders` and
`a_junction_or_directory_link_standing_in_for_logs_is_refused_and_pruning_leaves_its_target_alone`.
`open_plain_file` on Windows is proved there too:
`a_plain_file_is_opened_and_read`,
`a_file_link_is_refused_as_not_a_plain_file_whether_its_target_exists_or_not`,
`a_folder_or_a_link_to_one_is_not_opened_as_a_plain_file` and
`a_missing_file_is_not_found_and_not_created`.

The #316 tests are Windows only and run by CI's Windows Test job and the
Windows gate. Tests that need their own `LOCALAPPDATA` run their body again
in a child of the test binary.
`tests/runtime_windows.rs`:
`a_stream_may_be_closed_only_once_its_peer_ended` (#2224),
`the_runtime_directory_is_the_home_hash_in_c2_under_local_app_data_and_private`,
`an_unsafe_runtime_directory_is_refused_and_left_unrepaired`,
`a_relative_local_app_data_is_refused`,
`a_socket_path_over_107_bytes_is_refused_and_fails_with_125`,
`bind_admits_a_107_byte_path_and_refuses_108_bytes`,
`a_session_socket_binds_and_connects_in_the_real_runtime_directory`,
`a_stale_socket_or_a_missing_path_may_be_removed_as_a_socket`,
`anything_but_a_socket_file_is_refused_as_a_stale_socket` and
`a_refresh_leaves_the_socket_and_its_directory_as_they_were`.
`tests/connection_windows.rs`:
`a_bound_socket_accepts_a_connection_that_carries_bytes_both_ways`,
`a_connection_waits_for_real_readiness_until_the_deadline`,
`one_wait_reports_each_ready_socket_until_the_timeout`,
`a_hung_up_peer_is_ready`,
`a_listener_is_readable_once_a_connection_is_pending`,
`a_missing_or_stale_socket_is_refused_and_says_nobody_listens` (a missing
directory instead fails with `WSAENETDOWN`, which proves nothing),
`a_live_socket_file_can_be_deleted_and_then_refuses_new_connections` and
`binding_over_a_stale_socket_file_fails_until_it_is_deleted`
(`WSAEADDRINUSE`).
`tests/process_windows.rs`:
`a_live_process_has_its_creation_time_as_epoch_microseconds`,
`a_daemon_is_the_same_only_with_its_pid_and_its_creation_time`,
`a_gone_process_is_not_the_same_daemon`,
`an_exited_process_whose_handle_is_held_is_not_the_same_daemon` and
`a_process_the_caller_may_not_open_is_never_taken_for_a_gone_one` (an empty
process DACL, opened without `SeDebugPrivilege`) and
`the_origin_is_this_machines_machine_guid` (checked against `reg query`).
`tests/presentation_windows.rs`:
`a_creation_time_is_shown_in_the_systems_local_time` (checked against .NET),
`redirected_output_is_80_columns_wide` and
`a_table_on_a_console_is_as_wide_as_its_window` (a pseudoconsole of the
pinned ConPTY, 132 and then 57 columns wide).
`tests/cross_account_windows.rs`:
`a_second_account_is_denied_the_runtime_directory_logs_and_metadata` logs
on as a second, non-administrator account and finds it denied the runtime
directory, creating a file in it, a session log, a metadata file, the
`logs` folder, `links/` with its key files, and a hub monitor's
`links/status/` folder with its status file and held lock (SEC-07-W), while
it can read an ordinary file beside them. CI's Windows
jobs create that account; elsewhere the test is skipped with that reason,
and on CI it fails without the account.

`tests/descriptor_limit_unix.rs` (#1256), each limit read by a program the
raising process starts: `issue1256_a_raised_limit_is_put_back_for_the_next_program`,
`issue1256_the_hard_limit_bounds_a_raise`,
`issue1256_a_limit_high_enough_stays`. `tests/descriptor_limit_macos.rs`:
`issue1256_the_kernel_bounds_a_raise`, a real raise that stops at
`kern.maxfilesperproc`.

`tests/seam_handoff.rs`, on every platform, with a child of the test binary
handing off: `the_process_ends_with_the_programs_status_and_the_caller_never_runs_again`
and `a_program_that_cannot_start_is_the_reason_returned_to_a_caller_that_runs_on`.
`tests/handoff_unix.rs`, with the child started by a shell that sets its
limits: `the_program_runs_in_the_process_that_handed_off`,
`issue1256_a_raised_limit_is_put_back_for_the_program` and
`a_limit_that_cannot_be_put_back_stops_the_hand_off`.

`tests/seam_process.rs`, the contract suite every platform runs:
`issue26_a_running_process_is_the_same_only_at_its_own_start_time`,
`issue26_a_daemon_is_the_same_only_with_the_identity_its_record_holds`,
`issue26_a_process_that_ended_is_no_longer_the_same` (which also holds the
status `exit` leaves with) and
`issue312_there_is_a_descriptor_limit_and_another_error_is_not_running_out`.

`tests/process_unix.rs` (Linux and macOS):
`issue26_identity_uses_start_time_and_refuses_zero_or_pid_reuse`,
`issue19_waitpid_preserves_exit_and_real_signal_status`,
`issue19_hangup_escalates_group_after_real_five_seconds` (the five seconds
are a lower bound only, which no load can fail),
`issue19_signal_group_signals_the_group_and_tolerates_a_nonexistent_one`,
`issue19_kill_session_kills_every_job_but_not_new_sessions`,
`issue19_kill_session_spares_the_calling_process`,
`issue19_kill_session_only_signals_session_members_on_the_given_terminal`,
`issue19_kill_session_never_enumerates_beyond_terminal_and_observed_groups`,
`issue19_terminal_must_be_a_character_device`,
`issue15_bad_cwd_is_rejected_before_pty_can_fall_back`,
`issue312_the_descriptor_limit_is_the_soft_limit`,
`issue312_only_emfile_and_enfile_are_out_of_descriptors` and
`issue312_an_immediate_exit_ends_with_its_code_and_flushes_nothing`.
Inline in `src/process.unix.rs`, so that macOS runs them too (#681):
`a_processs_controlling_device_is_that_of_the_terminal_its_session_took` and
`a_processs_stable_start_holds_while_it_runs_and_is_none_once_it_is_gone`.
`tests/process_linux.rs`:
`linux_daemon_identity_does_not_depend_on_the_wall_clock_epoch`,
`linux_identity_handles_arbitrary_name_bytes_and_uses_epoch_microseconds`,
`issue645_kill_session_reaches_an_orphaned_job_that_is_not_the_leaders_descendant`
and `linux_origin_is_the_machine_id_and_the_pid_namespace`.
`tests/process_macos.rs`: `macos_origin_is_the_hardware_uuid`, checked
against `ioreg`. The fixture these suites start, and its helpers, are
`tests/support/owned_process.rs`.
The inline tests of `src/origin.linux.rs` (#133):
`issue133_only_a_stable_machine_id_is_part_of_the_origin`, through injected
sources, and `the_pid_namespace_is_this_processs_own`, against the link
`/proc/self/ns/pid` names. Those of `src/origin.macos.rs` and
`src/origin.windows.rs`: `the_origin_is_the_machine_alone`.
`tests/seam_origin.rs`, the contract suite every platform runs:
`issue133_this_processs_origin_is_one_place_at_every_read`.

`tests/seam_owner.rs` (the contract suite every platform runs, #133, ADR
0014), with injected origins:
`issue133_the_first_check_claims_the_home_and_its_host_passes`,
`issue133_another_machine_or_pid_namespace_is_refused`,
`issue133_an_unreadable_origin_claims_nothing_and_cannot_pass_an_owner`,
`issue133_a_concurrent_first_claim_has_one_owner`,
`issue133_a_bad_owner_record_is_refused_and_left_alone`,
`issue133_a_linked_owner_record_is_refused`,
`issue133_a_home_that_cannot_be_claimed_is_used_unclaimed`,
`issue133_check_claims_a_home_for_this_host`,
`issue133_read_names_the_owner_without_claiming`,
`issue133_release_removes_the_record_so_the_next_check_claims_afresh`,
`issue133_a_claim_without_links_creates_the_record_in_place` and
`issue133_a_leftover_temporary_record_does_not_block_a_claim`.
`tests/owner_unix.rs` and `tests/owner_windows.rs` each hold
`issue133_the_first_check_writes_an_owner_only_record`: mode 0600 on Unix,
the private descriptor on Windows.

`tests/process_hangup_unix.rs`:
`issue19_closing_real_controlling_pty_delivers_hangup`, in
its own test binary because a child another test forks would inherit the PTY
master it closes and hold the terminal open past the hang-up's 5 s grace
(#248).

On Linux x86_64, in `tests/process_linux.rs`,
`procfs_reaping::process_reaped_between_procfs_open_and_read_is_absent` traces
an owned helper to reap its target between the real procfs open and read.
It exercises the public identity API without replacing procfs or mocking I/O.
`issue178_a_kernel_boot_id_that_is_not_a_canonical_guid_is_an_error`, inline in
`src/process.linux.rs`, gives the parser other boot ID texts, which no kernel
writes.

`tests/daemon_unix.rs`: `issue19_an_inherited_readiness_pipe_closes_on_exec`,
`issue19_a_readiness_descriptor_that_is_not_open_is_refused`,
`issue19_descriptor_3_carries_readiness`,
`issue19_dropping_a_pending_daemon_kills_and_reaps_it`,
`issue19_the_longest_readiness_failure_message_arrives_whole`,
`issue19_daemon_exec_is_detached_and_readiness_preserves_launch_failure`,
`issue19_empty_readiness_kills_daemon_and_cleans_metadata_before_socket`,
`issue19_readiness_uses_a_five_second_absolute_deadline`,
`issue19_interrupted_readiness_wait_keeps_its_deadline` and
`issue158_a_daemon_holds_no_leaked_descriptor_of_its_starter`. Each daemon is
this test binary in a fixture role, reaped through `waitpid`; the deadline
tests read it on a clock they move. `tests/daemon_macos.rs`:
`issue19_daemon_spawn_survives_concurrent_libnotify_initialisation`. The
inline tests of `src/daemon.rs` prove the reply's bytes and the deadline's
wait; those of `src/daemon.unix.rs` the pipe reads and `stop`'s grace, on a
clock they move. `tests/daemon_windows.rs` (#317, `WIN-03`) runs a starter,
this test binary in a fixture role, outside the test's job through the relay,
in the jobs each test names, and proves start, the reply, `stop` and its
status, leaving a job that allows breakaway, and the refusal in one that does
not or in an outer job.

`tests/library_unix.rs` (Fault layer, #84) loads the
[client library stand-in](../../GLOSSARY.md#testing), compiled by each test
through `climon2_fixtures::stand_in` into a private executable home, exact or
with one defect, through `Loader`. Its calls abort, so a test that survives a
refusal proves nothing called them. It runs on Linux and macOS: `dlopen` is
shared Unix code (`src/library.unix.rs`). What one of the two alone decides
(`src/library.linux.rs`, `src/library.macos.rs`) is in
`tests/library_linux.rs` and `tests/library_macos.rs`; the three share
`tests/support/library_home.rs`.

| Scenario | Test |
|---|---|
| LIB-02 missing library, no substituted release: nothing loaded, not even the version `current` names | `missing_library_is_refused_without_substituting_another_release` |
| LIB-01 same-release instances share one load: two loads share one library; its requirements and table are its own | `two_loads_of_one_version_share_one_library` |
| LIB-02 missing symbol, handle kept | `library_without_the_bootstrap_is_refused_and_stays_loaded` |
| LIB-02 unsupported revision; a bootstrap answer without a description is malformed | `bootstrap_without_a_revision_one_description_is_refused` |
| LIB-02 contained bootstrap failure: refused, and a later load succeeds once it passes | `contained_bootstrap_failure_is_refused_and_recoverable` |
| LIB-02 contained bootstrap failure that leaves its output: a malformed description, handle stays loaded | `contained_bootstrap_failure_that_leaves_its_output_is_a_malformed_description` |
| LIB-02 wrong release at the release text's bounds (255 bytes wrong, 256 bytes or none malformed) | `library_describing_another_release_is_refused` |
| LIB-02 malformed description: revision, reserved, each missing requirement (a worker, even one, without a stack), incomplete table | `malformed_description_is_refused_before_any_instance` |
| LIB-02 requirements present at their limits: each nonzero minimum accepted at 1; no workers need no worker stack | `requirements_are_accepted_at_their_minimums` |
| LIB-02 missing dependency and incompatible architecture, decided by the loader's own checks; nothing loaded | `library_the_dynamic_loader_cannot_load_is_classified_by_the_loaders_checks` |

| Scenario, Linux | Test in `tests/library_linux.rs` |
|---|---|
| LIB-01 a library of the same name on `LD_LIBRARY_PATH` is never loaded instead: "another file was loaded" cannot happen | `a_library_of_the_same_name_on_a_search_path_is_never_loaded_instead` |
| LIB-02 incompatible architecture is "not an x86-64 ELF library" | `a_file_without_an_x86_64_elf_header_is_refused_as_no_x86_64_elf_library` |

| Scenario, macOS | Test in `tests/library_macos.rs` |
|---|---|
| LIB-01 a `DYLD_LIBRARY_PATH` decoy without the bootstrap is a substituted image, not a missing symbol | `library_substituted_through_dyld_library_path_is_refused_even_without_a_bootstrap` |
| LIB-01 a `DYLD_LIBRARY_PATH` substitute that has the bootstrap is refused, naming the file loaded; its bootstrap is never called | `library_substituted_through_dyld_library_path_is_refused_naming_the_file_loaded` |
| LIB-01 without a bootstrap to name the image, the refusal lists every loaded image of the library's file name, the main executable first | `a_substitute_without_a_bootstrap_is_refused_naming_every_loaded_image_of_its_name` |
| LIB-02 incompatible architecture is "not a Mach-O library with a slice for this process" | `a_file_without_a_slice_for_this_process_is_refused_as_no_mach_o_library_for_it` |

`tests/seam_terminal.rs` holds what every platform's terminal does: a
failure that is no hang-up is returned by `ask`, a client stops on a hang-up
and an interrupt, and a screen output writes all it is given.
`tests/terminal_unix.rs`: `issue20_real_pty_raw_mode_restores_on_drop_and_panic_without_screen_sequences`,
`issue20_real_pty_size_and_zero_fallback`,
`issue20_signals_coalesce_resize_and_report_exit_signal`,
`a_prompt_flushes_type_ahead_reads_bytes_singly_and_ends_on_signals`,
`a_prompt_reads_a_lost_terminal_as_gone`,
`a_prompt_keeps_ignored_signals_and_puts_back_each_disposition`,
`a_prompt_answers_with_a_recorded_signal_over_enter`,
`a_hang_up_anywhere_in_a_prompt_answers_gone` (#139). A panic on any thread
hands a raw terminal back, so a test that panics on purpose holds the raw
tests' lock, and the program runs no tests but its own
(`a_panic_on_another_thread_hands_back_the_prompts_terminal`,
`this_program_runs_only_this_files_tests`, #1818). `tests/terminal_windows.rs`
adds `a_prompt_discards_type_ahead_takes_keys_singly_and_ends_restored_on_ctrl_break`,
`a_hang_up_opening_a_prompt_answers_gone`
(#139).

`tests/seam_waiting.rs` is the waiting contract suite on every platform (#310):
`issue310_one_wait_reports_each_ready_handle_until_the_timeout`,
`issue310_a_hung_up_peer_is_ready`, `issue310_idle_slots_wait_out_the_timeout`.
The Windows wait's own unit tests, inline in `src/waiting.windows.rs`, move a
clock of their own.

`tests/notifier_unix.rs` (#312): `issue312_a_notifier_is_readable_from_a_raise_until_cleared`,
`issue312_a_waker_never_blocks`, `issue312_a_send_to_a_closed_peer_fails_with_epipe`,
and that a signal ends a wait on a notification descriptor as `Interrupted`.
`tests/seam_notifier.rs` is the notifier's contract suite on every platform.
`tests/notifier_linux.rs` and `tests/notifier_macos.rs` state `DESCRIPTORS`
and count the close-on-exec, nonblocking descriptors a notifier opens: one
on Linux, two on macOS.

Tests use isolated private directories. Direct socket fixtures use short `/tmp`
paths so mutation workers and long checkouts do not exceed the socket limit.
Ignored libtest functions are owned subprocess fixtures, executed by the
behavioral tests, not skipped requirements. A test starts each fixture with
the arguments of `fixture_args` (`climon2-test-term`'s `src/fixture.rs`, which
these tests include by path): one test thread and quiet output, so libtest
never prints a "has been running for over 60 seconds" line into a fixture's
output (#1592). Production `/tmp` naming and home
isolation are independently covered by core's layout tests.
