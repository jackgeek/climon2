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
([#545](https://github.com/jackgeek/climon2/issues/545)).

**Two decisions are open.** The measurements contradicted the replace of a
key file (4) and the hand-on of the home lock (5). Each is written below as
agreed, with what was measured and the options. The owner re-decides them
before this ADR is accepted.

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
4. **Replacing a key file (open).** As agreed: the contents go to a new
   private temporary file beside it (`.<name>.<random>.tmp`), which is flushed
   (`FlushFileBuffers`) and moved over the old name with
   `MoveFileExW(MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH)`. A reader
   or a crash finds the old contents or the new ones. Windows cannot flush a
   directory, so write-through on the move stands in for the Unix folder
   `fsync`; the owner accepted this on 2026-11-28. climon2's own readers open
   key files with read, write and delete sharing, so they never block a
   replace. A replace that fails with a sharing violation or access denied is
   retried for up to one second, then fails with the error naming the file.
   The temporary file is removed on every failure.

   **Measured:** `MoveFileExW` with `MOVEFILE_REPLACE_EXISTING` fails with
   access denied (5) whenever any other process has the target open, **even
   when that process shares delete**. It failed for a full second of retries
   in every run, with or without write-through. So climon2's own readers
   would block a replace, and a relay reading its identity key while
   `c2 relay` rotates it would fail the rotation. What does work under a
   reader that shares delete is `SetFileInformationByHandle(FileRenameInfoEx,
   FILE_RENAME_FLAG_REPLACE_IF_EXISTS | FILE_RENAME_FLAG_POSIX_SEMANTICS)` on
   a handle to the temporary file opened with `DELETE` access. It replaced
   the file at once, and the reader kept reading the old contents. Under a
   reader without delete sharing it fails with a sharing violation (32).
   `FileRenameInfoEx` has no write-through flag, and NTFS does not
   document how durable a rename is. Defender never held a freshly written
   key file (0 of 220 tries), so the one-second retry is enough for it. Other
   scanners were not tested. The options are:

   - **(a) POSIX rename** in place of `MoveFileExW`. Readers keep delete
     sharing and never block a replace. The temporary file is flushed
     before the rename, but there is no write-through on the rename itself.
   - **(b) Keep `MoveFileExW`**, and make every climon2 reader of a key file
     close it before any replace can run: read the file whole and close it
     at once, and retry the replace for the second already agreed. Any
     concurrent reader still blocks it.
   - **(c) POSIX rename, then `MoveFileExW` as the fallback** where the
     file system refuses `FileRenameInfoEx` (FAT32, some network shares).

5. **The home locks (open).** As agreed: the relay's lock and the hub
   monitor's link lock are private files in `links/`, held with
   `LockFileEx(LOCKFILE_EXCLUSIVE_LOCK | LOCKFILE_FAIL_IMMEDIATELY)`. Windows
   releases the lock when the process ends, however it ends, so no stale
   lock survives a crash. No child inherits the lock's handle, with one
   exception: the relay's upgrade restart hands its lock and its open
   listening socket to the new version's relay, through a handle list that
   names only those, so the port never closes and no second relay can start
   in the home during the restart.

   **Measured:** the release holds. A lock was free 0.02 ms after a normal
   exit and about 1 ms after `TerminateProcess`. **The hand-on does not
   hold.** A `LockFileEx` lock belongs to the process that took it, not to
   the handle. While the old relay holds it, the new relay cannot use the
   range or take the lock through the inherited handle (33). As soon as the
   old relay closes its copy, Windows releases the lock, although the new
   relay still has the handle. A third process then won it in every case. The
   new relay can lock again only after that release, so there is always a gap
   in which a second `c2 relay` can take the home. The options are:

   - **(a) The lock is an open with no sharing.** The lock file is opened
     with share mode 0, and that open is the lock; there is no
     `LockFileEx`. Sharing belongs to the file object, so the handle carries
     it to the new relay. Measured: a third process's open was refused (32)
     while the child held the handle, whether the old relay waited or
     exited. It was won 0.2–0.35 ms after the holder ended normally and 1–4
     ms after `TerminateProcess`. The lock file can no longer be read
     while it is held, which nothing needs.
   - **(b) Keep `LockFileEx` and accept the gap:** the old relay closes, the
     new one locks at once, and a second `c2 relay` that wins in between
     owns the home while the restarted relay fails to start.
   - **(c) Release and rebind**, which the owner already rejected for the
     port (see Considered options).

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
- **Releasing the port and the lock for the upgrade restart and binding
  again:** rejected by the owner on 2026-11-28. A dial in the gap would be
  refused, a second `c2 relay` could start, and with `SO_EXCLUSIVEADDRUSE`
  the rebind can wait for connections in `TIME_WAIT`.

#### Evidence

- The key storage, home lock and socket seams' shared contract suites
  (`crates/climon2-platform/tests/seam_*.rs`, ONE-03) run unchanged on
  Windows in the Windows Test job.
- Tests in registered `windows.rs` files (WLNK-01, WLNK-02, WLNK-03): a
  `links/` with the inherited descriptor, with an extra ACE, owned by
  `BUILTIN\Administrators`, or replaced by a junction is refused and left
  alone; a key file that is a reparse point, a folder, foreign-owned, has an
  extra ACE or is empty is damaged; a replace while another climon2 process
  reads the file succeeds; a replace while an outside handle without delete
  sharing is open fails after its retry and leaves the old file; a second
  socket cannot bind the relay's port; the lock and the socket a restart
  hands on still exclude every other process.
- The cross-account test (`cross_account_windows.rs`) gains `links/`, each
  file in it, the relay's log and the links status file: a second,
  non-administrator account is denied every one (SEC-07's Windows form).
- After every Relay and Pair scenario on Windows, the blanket permission
  check reads each descriptor instead of a mode.
- The Windows facts these decisions rest on: [Windows link
  probes](../research/windows-link-probes.md), measured on the owner's
  Windows 11 25H2 VM (build 26200.9974) and the `windows-2025` runner image.
