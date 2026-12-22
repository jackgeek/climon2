//! The times the logging suites state, and how they make a log look old and
//! written by a process that has ended (#482). `seam_logging.rs`,
//! `logging_unix.rs` and `logging_linux.rs` share them.
#![allow(dead_code, reason = "each logging suite uses some of these")]

use climon2_core::SessionId;
use std::{
    fs,
    path::Path,
    time::{Duration, SystemTime},
};

/// When the logs of a retention test were last written.
pub fn written() -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(1_793_232_245)
}

pub const SEVEN_DAYS: Duration = Duration::from_secs(604_800);

/// The system clock's smallest step: the least of a nanosecond and 100 ns
/// that a time does not lose when it is added. Windows counts in 100 ns
/// ticks, so a nanosecond added to a time there is lost.
pub fn tick() -> Duration {
    [1, 100]
        .map(Duration::from_nanos)
        .into_iter()
        .find(|step| written() + *step != written())
        .expect("the system clock counts in 100 ns or less")
}

/// The log at `path` was last written at [`written`].
pub fn quiet(path: &Path) {
    filetime::set_file_mtime(path, filetime::FileTime::from_system_time(written())).unwrap();
}

/// The log at `path`, last written at [`written`] by a process whose header
/// said `to` where this process's says `field`.
pub fn rewritten(path: &Path, field: &str, to: impl FnOnce(&str) -> String) {
    let text = fs::read_to_string(path).unwrap();
    let start = text.find(&format!(" {field}=")).expect(field) + 1;
    let length = text[start..].find([' ', '\n']).unwrap();
    let (_, value) = text[start..start + length].split_once('=').unwrap();
    let text = [&text[..start], &*to(value), &text[start + length..]].concat();
    fs::write(path, text).unwrap();
    quiet(path);
}

/// The log at `path`, last written at [`written`] by a process that has
/// ended, whose pid this process has now: one that started a moment before.
pub fn ended(path: &Path) {
    rewritten(path, "started", |started| {
        format!("started={}", started.parse::<u64>().unwrap() - 1)
    });
}

pub fn id() -> SessionId {
    "12345678-1234-4234-8234-123456789abc".parse().unwrap()
}
