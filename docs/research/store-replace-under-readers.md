# Replacing a file while readers hold it open: what Windows and Unix guarantee

Research for [Find what Windows and Unix guarantee when a file is replaced while readers hold it open](https://github.com/jackgeek/climon2/issues/777),
a child of the map [Chart the hub side of monitors sharing a home, after the design review](https://github.com/jackgeek/climon2/issues/774).
Read on 2026-12-07. Nothing was run: every finding is from documentation, from
the source of other projects, or from this repository's earlier Windows
measurements ([Windows link probes](windows-link-probes.md), probe 3).

The subject is `links/relays.json`: many monitor processes each open, check and
read it about four times a second per relay, and a few processes replace it by
writing a temporary file beside it and renaming that over the name
(`crates/climon2-platform/src/key_storage.rs`, `key_storage/windows.rs`,
`key_storage/unix.rs` at `origin/feature/monitor-links` 3a766903).

## How to read this

Each finding carries one of these marks.

| Mark | Meaning |
| --- | --- |
| **Documented** | Stated by the platform's owner: Microsoft Learn, the Microsoft open specifications, The Open Group, the Linux man-pages project, Apple's XNU man pages. |
| **Source** | Read in the source code of a well-known project, at the commit named in [Sources](#sources). It shows what that project does or saw, not what the platform promises. |
| **Measured here** | From this repository's own probes on Windows 11 25H2 and the `windows-2025` runner. |
| **Inferred** | My reasoning from the marked facts. Not stated anywhere I found. |
| **Not established** | I looked and found no primary source. |

## Summary for the decision

1. **A climon2 reader never sees a half-written file, on any platform.** The
   contents are complete and flushed before the rename, and a handle or file
   descriptor that is already open stays on the file it opened (Documented on
   Windows, Linux, macOS and in POSIX). So an empty file, a wrong owner, a wrong
   descriptor or a wrong kind is never an effect of a climon2 replace. Those
   stay damage (Inferred from the documented facts).
2. **On Unix nothing about a replace makes an open or a read fail, on a local
   file system.** POSIX requires the name to stay visible throughout and to
   refer to the old file or the new one. Unix has no sharing modes, so no reader
   can refuse a rename and no holder can refuse an open. What is left is not
   about the replace: `EINTR` (which Rust's standard library already retries),
   descriptor or memory exhaustion, real I/O errors, and NFS (`ESTALE`).
3. **On Windows, climon2's own readers and writers cannot make each other
   fail** when the file system supports the POSIX-semantics rename: Microsoft
   documents that the replace goes through under open handles, that those
   handles stay valid, and that later opens get the new file. Every failure in
   that case comes from a handle climon2 did not open.
4. **Windows error codes, sorted.**
   - `ERROR_SHARING_VIOLATION` (32) always means another handle is open in a
     conflicting mode. It is never damage. It lasts as long as that handle does,
     and nothing bounds that.
   - `ERROR_LOCK_VIOLATION` (33) on a read means another process holds a
     byte-range lock. Never damage, same unbounded duration.
   - `ERROR_ACCESS_DENIED` (5) is ambiguous. Transient causes: the file is
     pending deletion, or (fallback `MoveFileExW` path only) the target is open
     in any other process. Lasting causes: a read-only target, a directory at
     the name, a DACL that denies the access. The Win32 code alone cannot tell
     them apart. The NT status can: `RtlGetLastNtStatus()` returns
     `STATUS_DELETE_PENDING` for the transient case, and Git for Windows uses
     exactly that.
   - `ERROR_FILE_NOT_FOUND` (2) on an open during a replace: Go's toolchain
     treats it as possibly spurious under a `MoveFileExW` replace. Whether the
     name can be briefly absent on Windows is Not established. It matters,
     because `KeyStore::load` turns "not found" into "no such file", not into an
     error.
5. **An outside holder can also make an open or a rename wait instead of
   fail.** An oplock holder (how well-behaved indexers and scanners get out of
   the way) blocks the conflicting open or rename until it acknowledges, and
   Windows sets no timeout on that.
6. **Nobody documents how long a scanner or indexer holds a file.** Comparable
   software retries for between 71 ms (Git, before it asks the user) and 60 s
   (npm's graceful-fs); most choose 0.5 s to 2 s, on error codes 5 and 32, with
   a growing delay. On Unix none of them retries, except Go on macOS for
   `ENOENT` from the rename itself. climon2's 1 s at 10 ms intervals is inside
   that range. The measured Defender figure here is 0 holds in 220 tries.

## Windows

### What climon2 does today

Read from the code, so these are facts about climon2.

- A reader opens with `GENERIC_READ | READ_CONTROL`, sharing read, write and
  delete, with `FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS`. It
  then checks the attributes and the security descriptor through that handle
  and reads to the end.
- A writer creates `.<name>.<random>.tmp` with the private descriptor (sharing
  read, write and delete), writes, flushes, opens a second handle with `DELETE`
  access and full sharing, closes the first, and calls
  `SetFileInformationByHandle(FileRenameInfoEx, REPLACE_IF_EXISTS |
  POSIX_SEMANTICS)`. On `ERROR_INVALID_PARAMETER`, `ERROR_NOT_SUPPORTED` or
  `ERROR_INVALID_FUNCTION` it falls back to `MoveFileExW(MOVEFILE_REPLACE_EXISTING
  | MOVEFILE_WRITE_THROUGH)`.
- Only the rename is retried, on codes 5 and 32, every 10 ms for 1 s. The open
  of the `DELETE` handle is outside the retry. Opens and reads by readers are
  not retried at all, and every failure except "not found" becomes `InvalidData`
  ("damaged").

### The replace, with the POSIX-semantics rename

- **Documented.** `FILE_RENAME_POSIX_SEMANTICS`: "If
  FILE_RENAME_REPLACE_IF_EXISTS is also specified, allow replacing a file even
  if there are existing handles to it. Existing handles to the replaced file
  continue to be valid for operations such as read and write. Any subsequent
  opens of the target name will open the renamed file, not the replaced file."
  ([FILE_RENAME_INFORMATION][rename-info])
- **Documented.** The union with the `Flags` member exists from Windows 10 RS1
  (`_WIN32_WINNT_WIN10_RS1`) in the structure's declaration. The page does not
  say which release first honoured `FILE_RENAME_POSIX_SEMANTICS`, nor which file
  systems support it. ([FILE_RENAME_INFORMATION][rename-info])
- **Documented.** Renaming needs `DELETE` access on the source handle. Even
  with replace requested, the rename "will still fail if a file with the same
  name already exists and is a directory, a read-only file, or a currently
  executing file", unless `FILE_RENAME_IGNORE_READONLY_ATTRIBUTE` is given for
  the read-only case. ([FILE_RENAME_INFORMATION][rename-info])
- **Documented, for the sibling operation.** POSIX-semantics *delete* "does not
  change any of the other rules about file deletion, such as requiring DELETE
  access, and that all other open handles be opened with FILE_SHARE_DELETE
  sharing mode. All it affects is when the work of deletion happens."
  ([The Old New Thing, 2026-12-03][ont-posix]) The replaced file's data stays
  reachable through handles already open
  ([FILE_DISPOSITION_INFORMATION_EX][disp-ex]).
- **Measured here.** The POSIX rename replaced the file at once under a holder
  that shares delete, and failed with 32 under a holder that does not. The old
  file stayed in every failure. (Probe 3.)
- **Inferred.** The two above agree: the POSIX rename removes the target's name
  as a POSIX delete would, so it needs every other handle on the *target* to
  share delete, and reports a holder that does not as a sharing violation. I
  found no Microsoft page that states the status code for the rename case. The
  32 is this repository's measurement.
- **Not established.** Whether the swap of the name is atomic to a concurrent
  open, in the sense POSIX requires (no instant at which the name is absent).
  The documentation says later opens get the new file and says nothing about an
  instant between. Microsoft's algorithmic specification of rename
  ([MS-FSA 2.1.5.15.12][fsa-rename]) describes only the classic rename and has
  no POSIX flag in it.

### The replace, on the fallback path (`MoveFileExW`, classic rename)

- **Documented.** In the classic rename, when the target exists and is a
  different file: the operation fails with `STATUS_ACCESS_DENIED` if the target
  is a directory, if it is read-only, or if the caller has neither `DELETE` on
  it nor `FILE_DELETE_CHILD` on the folder; with `STATUS_DELETE_PENDING` if the
  target is already deleted and waiting for its handles; and with
  `STATUS_ACCESS_DENIED` if any open of the target's stream exists and there was
  no oplock to break. ([MS-FSA 2.1.5.15.12][fsa-rename]; the same rule in prose:
  "A file cannot be renamed if a file with the same name exists and has open
  handles (except in the batch-oplock case described earlier)",
  [FILE_RENAME_INFORMATION][rename-info])
- **Measured here.** `MoveFileExW(MOVEFILE_REPLACE_EXISTING)` fails with 5
  whenever any other process has the target open, whatever it shares. (Probe 3.)
  This matches the specification.
- **Inferred.** On the fallback path every poll by another monitor is a holder.
  With several monitors each opening the file four times a second per relay,
  a replace there succeeds only in a gap between reads, so 5 on that path is
  ordinary contention from climon2 itself, not damage and not an outside
  program.
- **Documented.** The specification's pseudocode deletes the target's link and
  later adds the new link as separate steps. ([MS-FSA 2.1.5.15.12][fsa-rename])
- **Not established.** Whether a concurrent open can fall between those steps
  on NTFS or on another file system and get `ERROR_FILE_NOT_FOUND`. Go's
  toolchain lists `ERROR_FILE_NOT_FOUND` among the errors it retries around a
  `MoveFileEx` rename, and says of reads that it "can occur as a spurious error"
  (Source, [robustio][go-flaky]). That is one project's field observation, not a
  platform statement.

### What a reader's open can return

- **Documented.** A sharing conflict at open is `ERROR_SHARING_VIOLATION`: "You
  cannot request a sharing mode that conflicts with the access mode that is
  specified in an existing request that has an open handle." Sharing is checked
  both ways: the new open's access against what existing handles share, and the
  new open's share mode against the access existing handles hold.
  ([CreateFileW][createfile]; the status is `STATUS_SHARING_VIOLATION` in
  [MS-FSA 2.1.5.1.2][fsa-open])
- **Inferred.** A climon2 reader asks for read access and shares everything, so
  the only handle that can refuse it is one that holds data access and does not
  share read: an exclusive open by a backup tool, an editor, a scanner that does
  not use oplocks. climon2's own handles all share everything, the writer's
  `DELETE` handle included, so they never refuse a reader. Therefore 32 on a
  reader's open always names an outside holder, and says nothing about the
  file's contents.
- **Documented.** Opening a file that is pending deletion fails, and
  "GetLastError returns ERROR_ACCESS_DENIED". ([CreateFileW][createfile]) The
  status underneath is `STATUS_DELETE_PENDING`
  ([MS-FSA 2.1.5.1][fsa-open-root]; [The Old New Thing][ont-posix]).
- **Source.** Git for Windows tells that case from a real refusal by asking for
  the NT status: `GetLastError() == ERROR_ACCESS_DENIED &&
  RtlGetLastNtStatus() == STATUS_DELETE_PENDING`, with the comment that this
  happens "when one process has a lock that it is about to commit or release
  while another process wants to acquire it". ([mingw.c][git-mingw], `mingw_open`)
- **Inferred.** With the POSIX rename, a replace does not put `relays.json`
  into the pending-deletion state: the old file leaves the name at once and the
  new one takes it. Pending deletion at that name needs a classic delete by
  someone (a `DeleteFileW` while a monitor has the file open), so 5 from that
  cause is possible but not produced by climon2's normal replace. 5 can also be
  a lasting refusal: the file's DACL no longer grants read, which is the same
  condition the descriptor check would call damage if the open succeeded.
- **Documented.** An open can also *wait*. If another program holds a Batch,
  Filter or handle-caching oplock on the file, the conflicting open is pended
  until the holder acknowledges the break: "The system would wait forever to
  receive the acknowledgment as there's no timeout." If the holder acknowledges
  without closing its handle and the handle conflicts, the open then fails with
  `ERROR_SHARING_VIOLATION` "just as if there had been no oplock in the first
  place". ([Breaking Oplocks][oplock-break]; [Types of Opportunistic
  Locks][oplock-types])

### What a reader's checks and read can return, once the file is open

- **Documented.** The handle stays valid across a POSIX-semantics replace, and
  reads on it return the replaced file's data. ([FILE_RENAME_INFORMATION][rename-info];
  [FILE_DISPOSITION_INFORMATION_EX][disp-ex])
- **Inferred.** The attribute check, the descriptor check and the read all go
  through one handle, so they describe one file: the old one or the new one,
  never a mix. The new file had its descriptor from creation and its whole
  contents before the rename, so none of the damage tests can fail because of a
  replace in progress.
- **Documented.** "If part of a file is locked by another process and the read
  operation overlaps the locked portion, this function fails."
  ([ReadFile][readfile]; an exclusive `LockFileEx` lock "denies all other
  processes both read and write access to the specified region",
  [LockFileEx][lockfileex]) The page does not name the code. SQLite retries
  `ERROR_LOCK_VIOLATION` for this case (Source, [os_win.c][sqlite-win]).
  climon2 takes no byte-range locks on key files, so only an outside program can
  cause this.
- **Documented.** The other `ReadFile` failures on a synchronous disk handle
  are resource or device errors (`ERROR_NOT_ENOUGH_MEMORY`,
  `ERROR_NOT_ENOUGH_QUOTA`, `ERROR_OPERATION_ABORTED` for cancelled I/O). None
  is tied to a replace. ([ReadFile][readfile])

### Antivirus, the indexer, backup tools

- **Documented.** Windows gives such programs two ways not to disturb others.
  One is an oplock: a Filter or Read-Handle oplock "allows an application to
  access a stream without causing other accessors of the stream to receive
  sharing violations", by being told to close its handle when a conflicting
  open arrives. ([Requesting and Granting Oplocks][oplock-grant]; Microsoft's own
  example of the user is "a search indexer",
  [The Old New Thing, 2013-04-15][ont-oplock]) The other, for kernel
  minifilters, is `IO_IGNORE_SHARE_ACCESS_CHECK`: "the file system does not
  track the current open's desired access or shared access. Because of this,
  subsequent open calls on the same file may succeed."
  ([FltCreateFileEx][flt-create])
- **Documented.** Oplocks are broken by renames as well as opens: the classic
  rename checks for an oplock break on the target before it refuses an open
  target. ([MS-FSA 2.1.5.15.12][fsa-rename]) The break makes the operation wait
  for the holder, with no timeout ([Breaking Oplocks][oplock-break]).
- **Inferred.** So a well-behaved scanner or indexer costs a reader or a
  replace a delay and no error. A program that opens the file with data access,
  without sharing delete (for a replace) or without sharing read (for a reader),
  and without an oplock, causes 32 for as long as it keeps the handle. On the
  fallback path any handle at all on the target causes 5.
- **Inferred.** A user-mode scanner cannot lock the writer out of its
  *temporary* file once the writer holds its `DELETE` handle: the scanner's own
  open must share delete or it is the one refused (sharing is checked both
  ways). The exposed moments are the open of that `DELETE` handle, which
  climon2 does not retry, and any handle on the *target* name.
- **Not established.** Whether Microsoft Defender's real-time scan or the
  Windows Search indexer, as shipped, use oplocks or share-check bypass on a
  file like this one, and how long either holds a file. I found no Microsoft
  page that says. What exists is this repository's measurement (Defender held
  none of 220 fresh files; real-time protection was off on the runner image, so
  only the VM counts) and other projects' field experience:
  - Chromium: "a race with other software that may open the temp file (e.g., an
    A/V scanner doing its job without oplocks)", which "gets hit on a regular
    basis on some systems". ([important_file_writer.cc][chromium-ifw])
  - npm's graceful-fs: "some Windows Anti-Virus, such as Parity bit9, may lock
    files for up to a minute". ([polyfills.js][graceful])
  - LLVM: "Retry this a few times to defeat badly behaved file system
    scanners." ([Path.inc][llvm-path])
  - SQLite: retries "following a locking error - probably caused by antivirus
    software". ([os_win.c][sqlite-win])
- **Documented, for a different API.** Microsoft's guidance for the WinRT file
  write methods lists both `ERROR_ACCESS_DENIED` ("The original file might be
  marked for deletion, possibly from a previous operation") and
  `ERROR_SHARING_VIOLATION` with the advice "Retry the operation", and its
  sample retries five times on exactly those two codes. It gives no wait.
  ([Best practices for writing to files][best-practices]) It is about
  `StorageFile`, not `SetFileInformationByHandle`, so it shows Microsoft's
  stance on the two codes and nothing more.

### Windows error codes for the decision

| Code | Where | Meaning | Mark |
| --- | --- | --- | --- |
| 32 `ERROR_SHARING_VIOLATION` | open, POSIX rename | Another handle is open in a conflicting mode. Busy. Lasts while that handle is open. | Documented (open); Measured here (rename) |
| 33 `ERROR_LOCK_VIOLATION` | read | Another process holds a byte-range lock over the bytes. Busy. | Documented that the read fails; the code from SQLite's source |
| 5 `ERROR_ACCESS_DENIED`, status `STATUS_DELETE_PENDING` | open, rename | The file at the name is deleted and waiting for its last handle. Busy. | Documented |
| 5 `ERROR_ACCESS_DENIED`, target open | `MoveFileExW` fallback only | Any handle on the target. Busy, and climon2's own readers cause it. | Documented and Measured here |
| 5 `ERROR_ACCESS_DENIED`, other | open, rename | Read-only target, a directory at the name, a DACL that denies the access, a source handle without `DELETE`. Lasting: retrying does not help. | Documented |
| 87, 50, 1 | POSIX rename | The file system has no such rename: fall back, as climon2 does. Git for Windows uses the same three codes. | Source ([mingw.c][git-mingw]) |
| 2 `ERROR_FILE_NOT_FOUND` | open during a replace | Possibly spurious under a classic replace (Go). Never reported for the POSIX rename in anything I read. | Source for the classic case; Not established otherwise |
| No error, a wait | open, rename | An oplock holder has not yet acknowledged. No timeout. | Documented |

## Unix: Linux and macOS

### The replace

- **Documented (POSIX).** "if the directory entry named by new exists, it
  shall be removed and old renamed to new. In this case, a directory entry
  named new shall remain visible to other threads throughout the renaming
  operation and refer either to the file referred to by new or old before the
  operation began." The rationale adds that the specification "requires that
  the action of the function be atomic". ([rename, POSIX.1-2024][posix-rename])
- **Documented (POSIX).** "If one or more processes have the file open when the
  last link is removed, the link shall be removed before rename() returns, but
  the removal of the file contents shall be postponed until all references to
  the file are closed." ([rename, POSIX.1-2024][posix-rename])
- **Documented (Linux).** "If newpath already exists, it will be atomically
  replaced, so that there is no point at which another process attempting to
  access newpath will find it missing." Open file descriptors are unaffected.
  ([rename(2)][linux-rename])
- **Documented (macOS).** "The rename() system call guarantees that an instance
  of new will always exist, even if the system should crash in the middle of the
  operation." ([rename(2), XNU][xnu-rename])
- **Documented.** No error of `rename` is caused by a reader holding the
  target: `EBUSY` is only for a directory "in use by the system or another
  process". ([rename, POSIX.1-2024][posix-rename])
- **Inferred.** A reader that opens during a replace gets the old file or the
  new one, whole. A reader that opened before keeps reading the old one to the
  end. Readers cannot delay or refuse a writer, and a writer cannot make a
  reader's open fail.
- **Source, against the macOS guarantee.** Go's toolchain saw `rename` itself
  fail with `ENOENT` on macOS 10.14 under concurrent readers and writers of one
  name ([golang/go#33041][go-33041]), and since then retries `ENOENT` from
  `rename` on macOS for up to 2 s: "The macOS filesystem seems to have gotten
  significantly flakier as of macOS 10.14". In the failing run every read
  succeeded, and Go's `readFile` deliberately does not retry `ENOENT`.
  ([robustio][go-flaky], [robustio_darwin.go][go-darwin])
- **Not established.** Whether current macOS still does this, and whether it
  needs several concurrent writers of the same name as Go's test has. Apple
  documents no such failure.

### What an open or a read can return

- **Documented.** `open` fails with `EINTR` only while blocked on a slow device
  such as a FIFO. "a (local) disk is not a slow device according to this
  definition; I/O operations on disk devices are not interrupted by signals."
  ([open(2)][linux-open], [signal(7)][linux-signal]) macOS lists `EINTR` for
  `open` and, for `read`, "A read from a slow device was interrupted"
  ([open(2), XNU][xnu-open], [read(2), XNU][xnu-read]).
- **Source and Documented (Rust).** Rust's standard library already retries
  `EINTR` on `open` (`cvt_r` around `open64`, [fs/unix.rs][rust-unix]) and
  `Read::read_to_end` ignores `ErrorKind::Interrupted` and continues
  ([std::io::Read][rust-read]). So `EINTR` cannot reach climon2 from these two
  calls.
- **Documented.** `EMFILE`, `ENFILE` and `ENOMEM` on `open` are the process's
  or the system's limits ([open(2)][linux-open], [open(2), XNU][xnu-open]).
  They pass when the pressure does, and have nothing to do with a replace.
- **Documented.** `EIO` on `read` is an I/O error. On macOS `read` can also
  fail with `ESTALE`, "An attempt to read a remote file through NFS that has
  already been deleted in the server", and with `ETIMEDOUT` on a soft-mounted
  NFS volume. ([read(2)][linux-read], [read(2), XNU][xnu-read])
- **Inferred.** `ESTALE` is the one way a replace can break a reader on Unix:
  with the home on NFS, the server does not keep a replaced file alive for a
  client that has it open, so a read through a descriptor opened just before
  the replace can fail. A fresh open then succeeds. Homes on NFS are otherwise
  outside what climon2 tests.
- **Inferred.** On a local file system, then, no failure of `open`, `fstat` or
  `read` on this file is caused by a replace. `EACCES`, `ELOOP` (from
  `O_NOFOLLOW`), a wrong owner or mode, or an empty file all describe the file
  as it lastingly is.

## What comparable software does

All from source, at the commits in [Sources](#sources). "Codes" are the errors
that trigger a retry.

| Project | Operation | Codes | Retries and waits | On Unix |
| --- | --- | --- | --- | --- |
| Go toolchain, `cmd/internal/robustio` | rename, read whole file, remove tree | Windows: 5, 32, 2 (2 not for reads). macOS: `ENOENT` (not for reads) | Until 2 s have passed ("arbitraryTimeout"). First sleep 1 ms; each next sleep grows by a random amount up to doubling. Returns the lowest-numbered error seen. | No retry on Linux. |
| Git for Windows, `mingw_rename`, `mingw_unlink` | POSIX rename, then `MoveFileExW` when unsupported | 5, 32 | Five retries after sleeps of 0, 1, 10, 20, 40 ms (71 ms), then asks the user "Should I try again?" when it has a terminal, else fails with `EACCES`. | Plain `rename`. |
| SQLite, `os_win.c` | `CreateFileW`, `ReadFile`, `WriteFile`, `DeleteFileW`, `GetFileAttributesExW` | 5, 32, 33, and four network codes | 10 retries; sleeps 25 ms × attempt number (25, 50, … 250 ms; 1.375 s in all). Both numbers are compile-time settings. Logs "delayed %dms for lock/sharing conflict". | No retry of this kind. |
| LLVM, `sys::fs::rename` | open source for `DELETE`, then rename by handle | Open: any error but "not found". Rename: access denied | Open: 200 tries, 10 ms apart (2 s). Rename: up to 200 rounds, each moving the open target aside to a `.tmpN` name marked delete-on-close, with no sleep. "If it requires more than 200 tries, it's more likely that the failures are due to a true error". | Plain `rename`. |
| Chromium, `ImportantFileWriter` | `ReplaceFile` of a small settings file | Any failure | 5 retries, 100 ms apart (0.5 s), with the thread's priority raised while it closes the temporary file and replaces. Records how many retries each replace took. Deleting a leftover temporary file is retried every 250 ms for 2 s. | No retry: "We only retry on Windows". |
| npm, `graceful-fs` | rename | `EACCES`, `EPERM`, `EBUSY` | For 60 s; wait starts at 0 and grows 10 ms a try to 100 ms. Retries only while the destination does not exist. | No retry. |
| Rust standard library, `fs::rename` | `MoveFileExW`, then POSIX rename on 5 | None | No retry. | Plain `rename`. |
| Microsoft's WinRT guidance (sample, not shipped code) | whole-file write | 5, 32 | 5 attempts, no wait stated. | Not applicable. |

What they share:

- Every one that retries does so on Windows and treats 5 and 32 alike, without
  asking which cause of 5 it is. Only Git for Windows looks at the NT status,
  and only when opening.
- The readers among them (Go's `ReadFile`, SQLite's open and read) retry opens
  and reads with the same budget as writes. None treats a failed open as
  proof of a bad file.
- The budgets are 0.5 s to 2 s for programs that must not hang, with delays
  that grow; the 60 s is from a package installer.
- None retries on Linux. Go alone retries on macOS, for `ENOENT` from the
  writer's `rename`.
- Chromium measures its retries in the field. It is the only one that says its
  numbers come from data.

## Not established, in one place

1. Whether a POSIX-semantics rename on NTFS is atomic to a concurrent open of
   the name. Documented: later opens get the new file. Not documented: that no
   open can fall between.
2. The exact status a POSIX-semantics rename returns for each kind of holder on
   the target. The 32 for a holder without delete sharing is measured here, not
   documented.
3. Whether an open can get "not found" during a `MoveFileExW` replace, on NTFS
   or on the file systems that force the fallback (FAT32, exFAT, some network
   shares).
4. How Microsoft Defender and the Windows Search indexer open a file like this
   one, and for how long. Third-party scanners and backup tools vary, and their
   vendors' documents were outside the sources allowed here.
5. Which Windows release and which file systems honour
   `FILE_RENAME_POSIX_SEMANTICS`. The declaration says Windows 10 RS1 for the
   `Flags` member; the page gives no more.
6. Whether macOS still fails `rename` with `ENOENT` under concurrent writers.
7. The Win32 code `ReadFile` returns for a byte-range lock conflict is not
   named on its own page.

Items 1 to 4 could be settled by probes on the Windows VM, as probe 3 was.

## Sources

Platform documentation:

- [FILE_RENAME_INFORMATION (ntifs.h)][rename-info], Microsoft Learn.
- [FILE_DISPOSITION_INFORMATION_EX (ntddk.h)][disp-ex], Microsoft Learn.
- [CreateFileW][createfile], [ReadFile][readfile], [LockFileEx][lockfileex], Microsoft Learn.
- [FltCreateFileEx][flt-create], Microsoft Learn.
- [MS-FSA 2.1.5.15.12 FileRenameInformation][fsa-rename], [MS-FSA 2.1.5.1 Server Requests an Open of a File][fsa-open-root], [MS-FSA 2.1.5.1.2 Open of an Existing File][fsa-open], Microsoft open specifications.
- [Breaking Oplocks][oplock-break], [Requesting and Granting Oplocks][oplock-grant], [Types of Opportunistic Locks][oplock-types], Microsoft Learn.
- [Best practices for writing to files][best-practices], Microsoft Learn.
- [What does Windows "posix-style delete" mean, and how do I get it?][ont-posix] and [Using opportunistic locks to get out of the way if somebody wants the file][ont-oplock], The Old New Thing, Microsoft.
- [rename, POSIX.1-2024][posix-rename], The Open Group.
- [rename(2)][linux-rename], [open(2)][linux-open], [read(2)][linux-read], [signal(7)][linux-signal], Linux man-pages.
- [rename(2)][xnu-rename], [open(2)][xnu-open], [read(2)][xnu-read], Apple XNU.
- [std::io::Read::read_to_end][rust-read], Rust.

Source code, with the commit read:

- Go `d05932a6`: [robustio_flaky.go][go-flaky], [robustio_windows.go][go-windows], [robustio_darwin.go][go-darwin], [robustio_other.go][go-other]; [golang/go#33041][go-33041] and the commit that added macOS, `81c6bac0`.
- Git `dbf0ae4b`: [compat/mingw.c][git-mingw] (`retry_ask_yes_no`, `is_file_in_use_error`, `mingw_open`, `mingw_rename`).
- SQLite `65ceee7c`: [src/os_win.c][sqlite-win] (`SQLITE_WIN32_IOERR_RETRY`, `winIoerrCanRetry1`, `winRetryIoerr`, `winOpen`).
- LLVM `74285827`: [llvm/lib/Support/Windows/Path.inc][llvm-path] (`rename_handle`, `rename`).
- Chromium `cc4a14ee`: [base/files/important_file_writer.cc][chromium-ifw].
- graceful-fs `87955ac7`: [polyfills.js][graceful].
- Rust `c4a68fcc`: [library/std/src/sys/fs/windows.rs][rust-windows] (`rename_inner`), [library/std/src/sys/fs/unix.rs][rust-unix].

This repository: [Windows link probes](windows-link-probes.md), probe 3, and
[ADR 0013](../adr/0013-windows-link-security.md), decision 4.

[rename-info]: https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/ntifs/ns-ntifs-_file_rename_information
[disp-ex]: https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/ntddk/ns-ntddk-_file_disposition_information_ex
[createfile]: https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-createfilew
[readfile]: https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-readfile
[lockfileex]: https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-lockfileex
[flt-create]: https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/fltkernel/nf-fltkernel-fltcreatefileex
[fsa-rename]: https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-fsa/87f86c9b-6c2a-4803-84b7-131a74a434fa
[fsa-open-root]: https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-fsa/8ada5fbe-db4e-49fd-aef6-20d54b748e40
[fsa-open]: https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-fsa/41f3734a-5bba-4c3b-9d04-7baafc9b7bfe
[oplock-break]: https://learn.microsoft.com/en-us/windows-hardware/drivers/ifs/breaking-oplocks
[oplock-grant]: https://learn.microsoft.com/en-us/windows-hardware/drivers/ifs/granting-oplocks
[oplock-types]: https://learn.microsoft.com/en-us/windows/win32/fileio/types-of-opportunistic-locks
[best-practices]: https://learn.microsoft.com/en-us/windows/apps/develop/files/best-practices-writing-files
[ont-posix]: https://devblogs.microsoft.com/oldnewthing/20261203-00/?p=112918
[ont-oplock]: https://devblogs.microsoft.com/oldnewthing/20130415-00/?p=4663
[posix-rename]: https://pubs.opengroup.org/onlinepubs/9799919799/functions/rename.html
[linux-rename]: https://man7.org/linux/man-pages/man2/rename.2.html
[linux-open]: https://man7.org/linux/man-pages/man2/open.2.html
[linux-read]: https://man7.org/linux/man-pages/man2/read.2.html
[linux-signal]: https://man7.org/linux/man-pages/man7/signal.7.html
[xnu-rename]: https://github.com/apple-oss-distributions/xnu/blob/f6217f891ac0bb64f3d375211650a4c1ff8ca1ea/bsd/man/man2/rename.2
[xnu-open]: https://github.com/apple-oss-distributions/xnu/blob/f6217f891ac0bb64f3d375211650a4c1ff8ca1ea/bsd/man/man2/open.2
[xnu-read]: https://github.com/apple-oss-distributions/xnu/blob/f6217f891ac0bb64f3d375211650a4c1ff8ca1ea/bsd/man/man2/read.2
[rust-read]: https://doc.rust-lang.org/std/io/trait.Read.html#method.read_to_end
[go-flaky]: https://github.com/golang/go/blob/d05932a667aa3c2e0e1bd5f93f108cc10b2edf30/src/cmd/internal/robustio/robustio_flaky.go
[go-windows]: https://github.com/golang/go/blob/d05932a667aa3c2e0e1bd5f93f108cc10b2edf30/src/cmd/internal/robustio/robustio_windows.go
[go-darwin]: https://github.com/golang/go/blob/d05932a667aa3c2e0e1bd5f93f108cc10b2edf30/src/cmd/internal/robustio/robustio_darwin.go
[go-other]: https://github.com/golang/go/blob/d05932a667aa3c2e0e1bd5f93f108cc10b2edf30/src/cmd/internal/robustio/robustio_other.go
[go-33041]: https://github.com/golang/go/issues/33041
[git-mingw]: https://github.com/git/git/blob/dbf0ae4b031f87a2770f0f1c1d9c7db24354236f/compat/mingw.c
[sqlite-win]: https://github.com/sqlite/sqlite/blob/65ceee7c97b1ec3db2c2e76a78f3c254abc1d473/src/os_win.c
[llvm-path]: https://github.com/llvm/llvm-project/blob/742858279df62f3134fee493457292e7bb18cfdc/llvm/lib/Support/Windows/Path.inc
[chromium-ifw]: https://github.com/chromium/chromium/blob/cc4a14eea155f8672c9446582e5a1b3215dc522e/base/files/important_file_writer.cc
[graceful]: https://github.com/isaacs/node-graceful-fs/blob/87955ac7932b193f1b1896d7cb8a2fddaad9a933/polyfills.js
[rust-windows]: https://github.com/rust-lang/rust/blob/c4a68fcc7ee8a8672cf3417e4b061422e440f733/library/std/src/sys/fs/windows.rs
[rust-unix]: https://github.com/rust-lang/rust/blob/c4a68fcc7ee8a8672cf3417e4b061422e440f733/library/std/src/sys/fs/unix.rs
