//! How `list` shows a time and how wide its table may be, how far the
//! system's local time is from UTC at an instant, which the relay's events
//! pane shows its lines in (#515), and whether a keyboard needs Fn to send
//! Forward Delete, which the terminal interface names its Delete key by
//! (#117).
//!
//! Each platform asks its own system. On Unix (`presentation.unix.rs`) the
//! local time is `localtime_r`'s, so it follows `TZ`, and the width is the
//! standard output terminal's. On Windows (`presentation.windows.rs`) the
//! local time is the system's offset for the instant, and the width is the
//! visible console window's. On macOS (`presentation.macos.rs`) most
//! keyboards send Forward Delete only as Fn+Backspace; on Linux
//! (`presentation.linux.rs`) and Windows they have a Delete key.
use climon2_core::Timestamp;
use std::io;

/// The width of output that is not a terminal, or one of no width.
const REDIRECTED_COLUMNS: usize = 80;

/// `timestamp` in the system's local time, as `YYYY-MM-DD HH:MM:SS`.
pub fn local_datetime(timestamp: &Timestamp) -> io::Result<String> {
    os::local_datetime(timestamp)
}

/// How many seconds the system's local time is ahead of UTC at `wall`, in
/// seconds since the Unix epoch; behind is negative. An instant the system
/// cannot convert is shown in UTC.
pub fn utc_offset(wall: u64) -> i64 {
    os::utc_offset(wall)
}

/// How many columns `list`'s table may use: the width of the terminal
/// standard output shows on, or 80 when it shows on none.
pub fn columns() -> usize {
    os::columns().unwrap_or(REDIRECTED_COLUMNS)
}

/// Whether this platform's keyboards send Forward Delete only with Fn held,
/// so the Delete key is named by how it is pressed (owner decision on #117).
pub const fn forward_delete_needs_fn() -> bool {
    os::FORWARD_DELETE_NEEDS_FN
}

#[cfg(target_os = "linux")]
#[path = "presentation.linux.rs"]
mod linux;
#[cfg(unix)]
#[path = "presentation.unix.rs"]
mod unix;
#[cfg(target_os = "linux")]
use linux as os;
#[cfg(target_os = "macos")]
#[path = "presentation.macos.rs"]
mod macos;
#[cfg(target_os = "macos")]
use macos as os;
#[cfg(windows)]
#[path = "presentation.windows.rs"]
mod windows;
#[cfg(windows)]
use windows as os;
