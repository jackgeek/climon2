//! How `list` shows a time and how wide its table may be, and how far the
//! system's local time is from UTC at an instant, which the relay's events
//! pane shows its lines in (#515).
pub use native::{columns, local_datetime, utc_offset};

#[cfg(any(target_os = "macos", target_os = "linux"))]
use unix as native;

#[cfg(windows)]
#[path = "presentation/windows.rs"]
mod native;

#[cfg(any(target_os = "macos", target_os = "linux"))]
mod unix {
    use climon2_core::Timestamp;
    use std::io;

    pub fn local_datetime(timestamp: &Timestamp) -> io::Result<String> {
        let created = time::OffsetDateTime::parse(
            timestamp.as_str(),
            &time::format_description::well_known::Rfc3339,
        )
        .map_err(io::Error::other)?;
        let seconds: libc::time_t = created.unix_timestamp();
        let mut local = std::mem::MaybeUninit::<libc::tm>::uninit();
        // localtime_r writes to this exclusively owned buffer.
        if unsafe { libc::localtime_r(&seconds, local.as_mut_ptr()) }.is_null() {
            return Err(io::Error::last_os_error());
        }
        let local = unsafe { local.assume_init() };
        Ok(format!(
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
            local.tm_year + 1900,
            local.tm_mon + 1,
            local.tm_mday,
            local.tm_hour,
            local.tm_min,
            local.tm_sec
        ))
    }

    /// How many seconds the system's local time is ahead of UTC at
    /// `wall`, in seconds since the Unix epoch; behind is negative. An
    /// instant the system cannot convert is shown in UTC.
    pub fn utc_offset(wall: u64) -> i64 {
        let Ok(seconds) = libc::time_t::try_from(wall) else {
            return 0;
        };
        let mut local = std::mem::MaybeUninit::<libc::tm>::uninit();
        // localtime_r writes to this exclusively owned buffer.
        if unsafe { libc::localtime_r(&seconds, local.as_mut_ptr()) }.is_null() {
            return 0;
        }
        // `c_long` is 64 bits on every supported macOS and Linux target.
        unsafe { local.assume_init() }.tm_gmtoff
    }

    pub fn columns() -> usize {
        let mut size = std::mem::MaybeUninit::<libc::winsize>::uninit();
        // Only the stdout terminal determines table width; redirected output defaults to 80.
        if unsafe { libc::ioctl(libc::STDOUT_FILENO, libc::TIOCGWINSZ, size.as_mut_ptr()) } == 0 {
            let columns = unsafe { size.assume_init() }.ws_col;
            if columns != 0 {
                return columns.into();
            }
        }
        80
    }
}
