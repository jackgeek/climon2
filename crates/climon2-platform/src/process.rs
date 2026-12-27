//! Which process a PID names, how this process ends, and its descriptor
//! limit. A PID alone names no process for long, so a process is its PID
//! plus when it started: on Linux its boot ID and start in clock ticks
//! (`process.linux.rs`), on macOS and Windows its start time
//! (`process.macos.rs`, `process.windows.rs`). What Linux and macOS share
//! is `process.unix.rs`.
//!
//! [`unix`] is the one exception module (ADR 0003): Unix code with no
//! counterpart on Windows, which only Unix platform files, the test terminal
//! and tests reach.

use climon2_core::metadata::{LinuxProcessIdentity, SessionMetadata};
use std::io;

/// The Linux identity of the running process `pid`: its boot ID and its
/// start in clock ticks since boot. `None` when the process is gone, or a
/// zombie. macOS and Windows have no such identity and always answer
/// `None`: there a process is identified by [`start_time`] alone.
pub fn linux_identity(pid: u32) -> io::Result<Option<LinuxProcessIdentity>> {
    os::linux_identity(pid)
}

/// Whether the daemon `metadata` records is still running: the process
/// with its PID is the one that wrote the record, not a later one given the
/// same PID. Linux compares the recorded Linux identity, and fails when
/// the record holds none; macOS and Windows compare the recorded start
/// time. A failure to look, such as a process this user may not read, is
/// an error and never evidence that the daemon is gone.
pub fn is_same_daemon(metadata: &SessionMetadata) -> io::Result<bool> {
    os::is_same_daemon(metadata)
}

/// Whether the running process `pid` started at `expected_start`, as
/// [`start_time`] reads it. A failure to look is an error and never
/// evidence that the process is gone.
pub fn is_same_process(pid: u32, expected_start: u64) -> io::Result<bool> {
    os::is_same_process(pid, expected_start)
}

/// When the running process `pid` started, in microseconds since the Unix
/// epoch; `None` when no process has that PID, or it has ended. PID 0 is
/// an error on Unix, where it names no single process.
pub fn start_time(pid: u32) -> io::Result<Option<u64>> {
    os::start_time(pid)
}

/// The limit admission counts this process's descriptors against, read
/// afresh. On Unix it is the soft limit on open descriptors, and a limit
/// that cannot be read reads as none left. Windows has no soft limit, so
/// it is the size of the process's handle table.
pub fn descriptor_limit() -> u64 {
    os::descriptor_limit()
}

/// Whether `error` says the process, or on Unix the system, ran out of
/// descriptors: `EMFILE` or `ENFILE` on Unix, `WSAEMFILE` or
/// `ERROR_TOO_MANY_OPEN_FILES` on Windows.
pub fn out_of_descriptors(error: &io::Error) -> bool {
    os::out_of_descriptors(error)
}

/// Ends the process with `status`. Unix keeps its low eight bits, as an
/// exit status holds no more, and runs exit handlers. Windows keeps all 32
/// bits and ends at once, without flushing standard output, so that a
/// close event arriving meanwhile cannot replace the status.
pub fn exit(status: u32) -> ! {
    os::exit(status)
}

/// Ends the process with `code` at once: no exit handlers and no flushing,
/// so whatever must be seen is flushed first. Windows keeps all 32 bits of
/// `code`; a Unix exit status holds its low eight.
pub fn exit_immediately(code: i32) -> ! {
    os::exit_immediately(code)
}

#[cfg(target_os = "linux")]
#[path = "process.linux.rs"]
mod linux;
#[cfg(unix)]
#[path = "process.unix.rs"]
pub mod unix;
#[cfg(target_os = "linux")]
use linux as os;
#[cfg(target_os = "macos")]
#[path = "process.macos.rs"]
mod macos;
#[cfg(target_os = "macos")]
use macos as os;
#[cfg(windows)]
#[path = "process.windows.rs"]
pub(crate) mod windows;
#[cfg(windows)]
use windows as os;
