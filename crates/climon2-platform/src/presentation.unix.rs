//! How `list` shows a time and how wide its table may be, and the offset
//! from UTC, on macOS and Linux: the local time is `localtime_r`'s, so it
//! follows `TZ`, and the width is the standard output terminal's.
use climon2_core::Timestamp;
use std::io;

pub(super) fn local_datetime(timestamp: &Timestamp) -> io::Result<String> {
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

pub(super) fn utc_offset(wall: u64) -> i64 {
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

/// The stdout terminal's width; none when stdout is redirected or the
/// terminal reports no width.
pub(super) fn columns() -> Option<usize> {
    let mut size = std::mem::MaybeUninit::<libc::winsize>::uninit();
    if unsafe { libc::ioctl(libc::STDOUT_FILENO, libc::TIOCGWINSZ, size.as_mut_ptr()) } != 0 {
        return None;
    }
    let columns = unsafe { size.assume_init() }.ws_col;
    (columns != 0).then(|| columns.into())
}
