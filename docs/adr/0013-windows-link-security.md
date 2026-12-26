# Windows link security

Monitor links keep their secrets in `links/` in climon2 home: the relay's
identity key, its remembered hub monitors, the hub monitor's record and
private key per relay, the home locks and the links status file. On macOS and
Linux these are owner-only by file mode (`0700` and `0600`), files are never
opened through a symbolic link (`O_NOFOLLOW`), and the key storage seam
refuses a key file another user owns or can reach. Windows has none of
those. We decided that on Windows `links/` and everything in it use the
**private descriptor** climon2 already gives its logs, metadata and runtime
directory ([ADR 0003](0003-platform-and-shell-seams.md), "Private files and
folders"), checked before each use and never repaired, and that keys stay
plain files: no DPAPI, no Credential Manager. This extends spec
[#488](https://github.com/jackgeek/climon2/issues/488) to Windows at both
ends without weakening the threat model it states. The owner agreed these
decisions on 2026-11-28. The measurements are in
[Windows link probes](../research/windows-link-probes.md)
([#545](https://github.com/jackgeek/climon2/issues/545)). The files of a
transport plugin hold no secret and get a looser check, which
[ADR 0028](0028-transport-plugins-are-separate-programs.md#windows) gives with
its reasons.

The measurements contradicted two of the decisions first agreed: replacing
a key file with `MoveFileExW` (4) and handing a `LockFileEx` home lock to the
restarted relay (5). The owner re-decided both on 2026-11-28, as written
below, and the rejected forms are under Considered options.

#### What protects `links/` on Windows

1. **The folder.** `links/` is a managed folder: created with the private
   descriptor (owner set explicitly to the process token's user SID; a
   protected DACL holding one inheritable ACE, that SID with full control),
   and before each use required to be a directory, not a reparse point of any
   tag, owned by that SID and holding exactly that DACL. Otherwise it is
   refused with the "unsafe runtime directory" error, naming the path and the
   problem, and left as it is. A `links/` made by hand, restored from a
   backup or copied by a tool that drops the descriptor is refused until the
   user deletes it, as a hand-made `logs` folder is.
2. **Each file.** Every file in `links/` is created through the one
   `climon2-platform` creation helper (`CreateFileW` with `CREATE_NEW`,
   `FILE_FLAG_OPEN_REPARSE_POINT` and the private descriptor), so no create
   follows a link and none lands on an existing name.
3. **Reading a key file.** The key storage seam opens the file with
   `FILE_FLAG_OPEN_REPARSE_POINT` and treats it as damaged (`InvalidData`,
   naming the file) unless it is a regular file, not a reparse point, owned by
   the user's SID, holding exactly the private DACL, and not empty. This is
   the Windows reading of the Unix rule "a link, a folder or other special
   file, a file another user owns or can reach, and an empty file are
   damage".

   Damage is what an opened file was found to be. An open, a check or a
   read that itself fails with an operating system error is not damage: the
   file is an
   [unreadable store](../../GLOSSARY.md#monitor-links), and the error is
   kept and names the file. One that fails with access denied (5), a
   sharing violation (32) or a lock violation (33) is tried again for up to
   one second, as a replace is in decision 4, for every caller. Then it
   fails with that error. Nothing classes a code as passing or lasting:
   access denied is both, and only time tells them apart. Unix has no
   retry, because nothing there holds a file against a reader. The owner
   agreed this on 2026-12-07
   ([#778](https://github.com/jackgeek/climon2/issues/778), items 1 and 2),
   on the findings of
   [#777](https://github.com/jackgeek/climon2/issues/777): 32 and 33 always
   mean a holder and never damage, and no climon2 reader or writer can make
   another fail, so every such failure comes from a handle climon2 did not
   open.

   The files the monitor saves beside its keys, `config.toml` when
   `c2 config set` or `unset` changes it, the relay's remembered listen
   addresses and a new session's metadata file wait by the same rule, in the
   same code, for their reads and their replaces. The owner agreed this on
   2026-12-17 ([#1259](https://github.com/jackgeek/climon2/issues/1259)).
   They are not key files: nothing else in this ADR applies to them, except
   that the remembered addresses are in `links/`.

   The open also uses `FILE_FLAG_BACKUP_SEMANTICS`, so that a folder opens
   as itself and is found to be damage. A process whose backup privilege
   (`SeBackupPrivilege`) is enabled, as it is in a service or a backup
   tool's context, therefore opens a key file past another program's share
   mode and past an access list that denies it. Such a process reads a held
   key file without a sharing violation. A key file whose access list
   denies it opens, fails the DACL check and is damaged, not unreadable.
   Either way the file is never trusted when it should not be. The owner
   accepted this on 2026-12-08, after it was found on the gate's runner
   ([#799](https://github.com/jackgeek/climon2/pull/799)): climon2 does not
   run as a service. For the same reason, a test that makes a key file
   unreadable holds a whole-file lock (33) or marks the file for deletion
   (5), never shares nothing or denies access, and no gate test proves a
   real sharing violation (32) on a read.
4. **Replacing a key file.** The contents go to a new private temporary
   file beside it (`.<name>.<random>.tmp`), created with `DELETE` access
   as well as write, then flushed (`FlushFileBuffers`). It is moved over the
   old name with `SetFileInformationByHandle(FileRenameInfoEx,
   FILE_RENAME_FLAG_REPLACE_IF_EXISTS | FILE_RENAME_FLAG_POSIX_SEMANTICS)`
   on that handle. Only when the file system refuses that call (FAT32, some
   network shares) does the replace fall back to
   `MoveFileExW(MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH)`. A
   reader or a crash finds the old contents or the new ones. climon2's own
   readers open key files with read, write and delete sharing, so they never
   block the POSIX rename. A reader that has the file open keeps reading
   the old contents. A replace that fails with access denied (5), a sharing
   violation (32) or a lock violation (33), as one can while an antivirus
   scanner, an indexer or a backup tool has the file open without delete
   sharing, is retried for up to one second. Then it fails with the error
   naming the file. A read and a replace wait on the same three codes for
   the same second: the owner added the lock violation to the replace on
   2026-12-08, so that one rule says what a holder is
   ([#787](https://github.com/jackgeek/climon2/issues/787)). The temporary file
   is removed on every failure.

   Windows cannot flush a directory, and `FileRenameInfoEx` has no
   write-through flag, so the rename itself is not forced to disk. The
   contents are, before the rename. The owner accepted this on 2026-11-28,
   as the earlier write-through on the move was accepted in place of the
   Unix folder `fsync`. What survives a power cut is not tested.

   Measured: `MoveFileExW` with `MOVEFILE_REPLACE_EXISTING` fails with
   access denied (5) whenever any other process has the target open, even
   when that process shares delete. So it cannot be the main path: a relay
   reading its identity key would block its own rotation. The POSIX rename
   replaced the file at once under a reader that shares delete, and failed
   with a sharing violation (32) under one that does not. Defender never
   held a freshly written key file (0 of 220 tries on the VM), so one second
   of retries is enough for it.

5. **The home locks.** The relay's lock and the hub monitor's link lock are
   private files in `links/`. Each lock is an open of its file for writing
   that lets others only read it: while one process holds that handle, every
   other taker, which asks for write access, fails with a sharing violation
   (32), which means the home is taken. It then opens the file for reading
   alone, which the holder allows, to read the note naming the running
   relay (WLNK-07). The owner's decision was share mode 0; sharing read
   access is what lets the note be read, and refuses every taker the same
   way (#547). `LockFileEx` is not used. The creation helper makes the lock file the
   first time. After that it is opened with `FILE_FLAG_OPEN_REPARSE_POINT`
   and checked as a key file is. Windows closes the handle when the process
   ends, however it ends, so no stale lock survives a crash. Every climon2
   process takes a home lock this same way. No child inherits the lock's
   handle. The relay's upgrade restart hands its lock and its open listening
   sockets to the new version's relay, so the port never closes and no second
   relay can start in the home during the restart.

   Amended 2026-12-21
   ([#1763](https://github.com/jackgeek/climon2/issues/1763)): the hand-over
   no longer uses inheritance. It first went through a handle list that named
   only the lock and the sockets. A handle list takes only handles that can
   be inherited, so for a moment any other program the old relay started
   with inheritance on would have got them too. Now the old relay names
   itself, by process ID and start time, and its handles in the new relay's
   environment. The new relay opens that process, checks its start time,
   copies each handle from it with `DuplicateHandle`, checks each copy, and
   closes the old relay's handles with `DUPLICATE_CLOSE_SOURCE`. No handle to
   the lock or a socket can be inherited in any process, so the promise no
   longer rests on what else the relay's process starts. The launcher and
   the CLI between the two relays pass the environment on as they always
   did, so the launcher contract is unchanged.

   Considered and not chosen:

   - The old relay copying the handles into the launcher it starts. The
     handles would then be inheritable in the launcher and the CLI, which
     pass them on, and the launcher would take on a part in the hand-over
     that an old installed launcher does not have.
   - `WSADuplicateSocketW` for the sockets. It must be called in the old
     relay with the new relay's process ID, which the old relay does not
     know: the launcher and the CLI are in between. `DuplicateHandle` works
     for a socket that is a kernel handle, as the sockets of Windows' own
     TCP provider are. Inheritance needed the same, so nothing is lost. A
     copy that Winsock does not recognise fails the listening-socket check
     and the hand-over is refused.

   Accepted with it: the old relay must still be running when the new one
   takes over, or the new relay refuses the hand-over and does not start.
   The start time is checked so that a reused process ID is never mistaken
   for the old relay. Opening the old relay needs the access every program
   of the same user has, and a same-user program is outside what this ADR
   protects against. The new relay trusts its environment for the names, as
   it does for everything else it reads there.

   Sharing is checked only when a file is opened, so the lock excludes
   processes that open the file after it is taken. A program that opened the
   lock file before the holder did is not refused. Only a same-user program
   could do that, because the file is in the private `links/`, and a
   same-user program is outside what this ADR protects against.

   Measured: the share-mode lock stayed exclusive (32) after the hand-on,
   whether the old relay then waited for the new one or exited. It was free
   0.17–0.35 ms after its holder ended normally and 1–4 ms after
   `TerminateProcess`, on the VM and on the runner.

6. **The listener.** The relay sets `SO_EXCLUSIVEADDRUSE` on its listening
   socket before it binds. Measured on the owner's VM:

   - On `0.0.0.0` with the option, every other bind of the port fails, by
     any account, on any address, with any option (10048 or 10013). Without
     it, a socket of the same user can bind 127.0.0.1 or a LAN address on
     the same port, with or without `SO_REUSEADDR`, and it takes every dial
     to that address. Another account is refused (10013) either way.
   - On a specific address, the option cannot stop a later bind of
     `0.0.0.0` on the same port, by any account, unless that socket also
     sets it. That socket only gets dials to the addresses the relay did not
     bind, so it takes nothing from the relay.
   - A port already in use is a start failure (RLY-01) in every order but
     one. A relay that binds a specific address while a same-user program
     holds `0.0.0.0` on that port without the option starts, because the
     earlier socket did not claim the port exclusively. It then takes dials
     to its own address from that program.

   No such socket could learn anything a link protects, because every link
   is authenticated end to end, but it could deny service. The upgrade
   restart passes the open socket on, so it never binds the port again.
   Measured: the handed-on listener kept `SO_EXCLUSIVEADDRUSE` and its
   address, accepted every dial after the old relay closed its copy or
   exited, and excluded every other bind exactly as before.
7. **What stays out.** The hub monitor dials with an ordinary socket.
   Nothing about a link registers with Windows: no service, no scheduled
   task, no firewall rule, no URL reservation. The installer stays
   per-user and needs no administrator.
8. **The firewall.** climon2 does not change Windows Defender Firewall. Each
   version's `climon2-relay.exe` has its own path, so a per-program rule
   would not survive an upgrade. While the relay listens on an address that
   is not loopback, its screen warns that the firewall may block it, and the
   user guide lists the firewall as a Windows limitation and gives a
   one-time, port-based allow rule, which an administrator must add, that
   covers every version.

   Measured: listening on loopback (the relay's default) never prompts.
   Listening on a LAN address or `0.0.0.0` prompts, for every identity. **As
   soon as the prompt appears, Windows adds Block rules for that program
   path**, and Cancel leaves them. Those Block rules override a port-based
   Allow rule, so the user guide gives two commands: the port rule, and the
   removal of every Block rule earlier prompts left for `climon2-relay.exe`.
   With the port rule in place first, a new version raised no prompt and
   was reachable. A per-program rule did not cover the next version. Both
   commands are in the research document.

#### What this does not protect against

- **Administrators, and holders of the backup and restore privileges.** A
  token with `SeBackupPrivilege` or `SeRestorePrivilege` bypasses the DACL,
  and an administrator can read any process's memory. The threat model (T7)
  already puts an administrator or root on either machine outside the
  threat model; on Windows that includes Backup Operators. This is the same
  acceptance ADR 0003 made for the runtime directory.
- **Another program running as the same user.** As on Unix, a same-user
  process can read `links/`. That is why keys may be plain files. It can also
  deny the relay service through the listener ordering in decision 6.
- **Copies of the home.** Copying climon2 home copies `links/` and clones its
  keys (spec #488, Further Notes). On Windows the climon2 home is
  `%USERPROFILE%\.climon2`, which a roaming profile copies to the domain's
  profile server at each sign-out, with the descriptor it has. That is a copy
  of the home, accepted (owner, 2026-11-28) and documented; the user guide
  names it.
- **The network path.** Unchanged: the link protocol, not the platform,
  protects every byte that crosses.

#### Considered options

- **DPAPI (`CryptProtectData`) around each private key:** rejected. It adds
  nothing against the attackers in scope: a same-user process can call
  `CryptUnprotectData` too, and an administrator can recover the user's
  master key. It ties the keys to the user's logon secret, so a password
  reset by an administrator destroys them, and it makes the Windows key
  file format differ from the Unix one for no gain. It is also exactly the
  "keychain" spec #488 puts out of scope.
- **Credential Manager:** rejected for the same reasons, plus a size limit
  per credential and a second store to keep consistent with `links/`.
- **A DACL that also grants SYSTEM and Administrators**, as Windows' own
  profile folders do: rejected. They can bypass the DACL anyway, and the
  check would then have to accept a wider DACL, which a hand-made folder
  could also have.
- **Repairing a folder or file with a wrong descriptor:** rejected, as for
  every managed folder (ADR 0003): a wrong descriptor is evidence of
  something climon2 did not do.
- **`links/` under `%LOCALAPPDATA%`, which never roams:** rejected by the
  owner on 2026-11-28. `links/` belongs to the climon2 home; moving it splits
  a home in two places and changes what `CLIMON2_HOME` means.
- **`MoveFileExW` as the only replace, with every climon2 reader closing a
  key file at once:** rejected by the owner on 2026-11-28, after the probes.
  `MoveFileExW` fails while any process has the file open, so a replace
  would depend on timing, and a relay rotating its identity key while
  another climon2 process read it would fail.
- **Reading a failed open or read as damage**, as decision 3 first did:
  rejected by the owner on 2026-12-07. A scanner or an indexer holding a
  key file for a moment then read as lasting harm to the store.
- **A longer read retry:** rejected by the owner on 2026-12-07. A holder is
  unbounded in time, so any bound still fails some reads; callers that
  look again (a running monitor) get their further retry from the next
  look.
- **Telling a passing access denied from a lasting one by NT status**
  (`STATUS_DELETE_PENDING`), as Git for Windows does: not taken. The retry
  and the kept error need no such classing.
- **`LockFileEx` for the home locks:** rejected by the owner on 2026-11-28,
  after the probes. The lock belongs to the process that took it, so it
  cannot be handed to the restarted relay. The old relay's close releases
  it, and a second `c2 relay` can take the home before the new relay locks
  again.
- **Releasing the port and the lock for the upgrade restart and binding
  again:** rejected by the owner on 2026-11-28. A dial in the gap would be
  refused, a second `c2 relay` could start, and with `SO_EXCLUSIVEADDRUSE`
  the rebind can wait for connections in `TIME_WAIT`.

#### Evidence

- The key storage, home lock and socket seams' shared contract suites
  (`crates/climon2-platform/tests/seam_*.rs`, ONE-03) run unchanged on
  Windows in the Windows Test job.
- Tests in `.windows.rs` platform files (WLNK-01, WLNK-02, WLNK-03): a
  `links/` with the inherited descriptor, with an extra ACE, owned by
  `BUILTIN\Administrators`, or replaced by a junction is refused and left
  alone; a key file that is a reparse point, a folder, foreign-owned, has an
  extra ACE or is empty is damaged; a replace while another climon2 process
  reads the file succeeds, and the reader keeps the old contents; a replace
  while an outside handle without delete sharing is open fails after its
  retry and leaves the old file; a read while an outside handle that shares
  nothing is open is unreadable after its retry, with the sharing violation
  kept, and never damage; a second socket cannot bind the relay's
  port; the lock and the socket a restart hands on still exclude every
  other process after the old relay has closed its copies or exited.
- The cross-account test (`cross_account_windows.rs`) gains `links/`, each
  file in it, the relay's log and the links status file: a second,
  non-administrator account is denied every one (SEC-07's Windows form).
- The retry's one-second bound, for a read and for a replace, is proven on
  every platform on a clock the tests move
  (`crates/climon2-platform/src/key_storage.retry.rs`): a read refused for
  less than a second succeeds, and one refused for longer fails with its
  own error.
- After every Relay and Pair scenario on Windows, the blanket permission
  check reads each descriptor instead of a mode.
- The Windows facts these decisions rest on: [Windows link
  probes](../research/windows-link-probes.md), measured on the owner's
  Windows 11 25H2 VM (build 26200.9974) and the `windows-2025` runner image.
