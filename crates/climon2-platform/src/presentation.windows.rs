//! How `list` shows a time and how wide its table may be, on Windows (#316).
//! The time is the system's local time for that instant; the width is the
//! console window's, and redirected output has none. Windows keyboards have
//! a Delete key.
use climon2_core::Timestamp;
use std::io;
use time::{OffsetDateTime, UtcOffset, format_description::well_known::Rfc3339, macros};
use windows_sys::Win32::{
    Foundation::FALSE,
    System::Console::{
        CONSOLE_SCREEN_BUFFER_INFO, GetConsoleScreenBufferInfo, GetStdHandle, STD_OUTPUT_HANDLE,
    },
};

/// Windows keyboards send Forward Delete with a Delete key of its own.
pub(super) const FORWARD_DELETE_NEEDS_FN: bool = false;

pub(super) fn local_datetime(timestamp: &Timestamp) -> io::Result<String> {
    let created = OffsetDateTime::parse(timestamp.as_str(), &Rfc3339).map_err(io::Error::other)?;
    let offset = UtcOffset::local_offset_at(created).map_err(io::Error::other)?;
    created
        .to_offset(offset)
        .format(macros::format_description!(
            "[year]-[month]-[day] [hour]:[minute]:[second]"
        ))
        .map_err(io::Error::other)
}

pub(super) fn utc_offset(wall: u64) -> i64 {
    let at = i64::try_from(wall)
        .ok()
        .and_then(|wall| OffsetDateTime::from_unix_timestamp(wall).ok());
    at.and_then(|at| UtcOffset::local_offset_at(at).ok())
        .map_or(0, |offset| i64::from(offset.whole_seconds()))
}

/// The console window's width; none when stdout is not a console.
pub(super) fn columns() -> Option<usize> {
    let mut info = CONSOLE_SCREEN_BUFFER_INFO::default();
    // The standard handle needs no closing, and `info` is writable.
    if unsafe { GetConsoleScreenBufferInfo(GetStdHandle(STD_OUTPUT_HANDLE), &mut info) } == FALSE {
        return None;
    }
    Some(window_width(&info))
}

/// The visible window, not the screen buffer behind it, which can be wider.
fn window_width(info: &CONSOLE_SCREEN_BUFFER_INFO) -> usize {
    usize::from((info.srWindow.Right - info.srWindow.Left + 1).unsigned_abs())
}

#[cfg(test)]
mod tests {
    use windows_sys::Win32::System::Console::{CONSOLE_SCREEN_BUFFER_INFO, COORD, SMALL_RECT};

    /// A console's own report cannot be arranged in a test, so the window
    /// it reports is: columns 10 to 139 inclusive of a 300-column buffer.
    #[test]
    fn the_width_is_the_visible_windows_inclusive_column_span() {
        let info = CONSOLE_SCREEN_BUFFER_INFO {
            dwSize: COORD { X: 300, Y: 9000 },
            srWindow: SMALL_RECT {
                Left: 10,
                Top: 0,
                Right: 139,
                Bottom: 29,
            },
            ..Default::default()
        };
        assert_eq!(super::window_width(&info), 130);
    }

    /// An instant past what a calendar can say is shown in UTC.
    #[test]
    fn an_instant_the_system_cannot_convert_has_no_offset() {
        assert_eq!(super::utc_offset(u64::MAX), 0);
        assert_eq!(super::utc_offset(i64::MAX as u64), 0);
    }

    /// The Delete key is named "Del" alone on Windows.
    #[test]
    fn forward_delete_needs_no_fn_on_windows() {
        assert!(!crate::presentation::forward_delete_needs_fn());
    }
}
