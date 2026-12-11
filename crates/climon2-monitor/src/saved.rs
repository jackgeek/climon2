//! How the monitor writes a file it saves in a climon2 home
//! (docs/for-humans/behaviour/monitor/saved-files.md, "Writing"): the
//! preferences file and the saved key bindings file (#849, #853). A new
//! file that only the user can read is written beside it, then renamed
//! over it, so it is never seen half written.
use climon2_platform::{private, process};
use std::{
    ffi::{OsStr, OsString},
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

/// Replaces the file at `path` with `bytes`: written to a private temporary
/// file beside it, then renamed over it. What interrupted saves left there
/// is removed first, and a failed save removes what it wrote.
pub fn replace(path: &Path, bytes: &[u8]) -> io::Result<()> {
    remove_leftovers(path);
    let temporary = temporary(path);
    let saved = write_private(&temporary, bytes).and_then(|()| fs::rename(&temporary, path));
    if saved.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    saved
}

/// This process's temporary file for `path`, so two monitors saving in one
/// home never write the same one.
fn temporary(path: &Path) -> PathBuf {
    let mut name = OsString::from(path);
    name.push(format!(".{}.tmp", std::process::id()));
    PathBuf::from(name)
}

/// Removes the temporary files that saves interrupted before their rename
/// left beside `path`: those of processes no longer running, and this
/// process's own, which only an earlier process with its pid can have left.
/// Those of running processes may still be saving, so they stay.
fn remove_leftovers(path: &Path) {
    let Some(name) = path.file_name().and_then(OsStr::to_str) else {
        return;
    };
    let Some(entries) = path.parent().and_then(|home| fs::read_dir(home).ok()) else {
        return;
    };
    for entry in entries.flatten() {
        let leftover = temporary_pid(name, &entry.file_name())
            .is_some_and(|pid| pid == std::process::id() || ended(pid));
        if leftover {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// The pid in `name`, if it names a temporary file of the file `saved`.
fn temporary_pid(saved: &str, name: &OsStr) -> Option<u32> {
    name.to_str()?
        .strip_prefix(saved)?
        .strip_prefix('.')?
        .strip_suffix(".tmp")?
        .parse()
        .ok()
}

/// Whether no process runs as `pid` any more. A failed check, as for another
/// user's process, is no evidence that it ended.
fn ended(pid: u32) -> bool {
    matches!(process::start_time(pid), Ok(None))
}

/// A new private file: on Unix readable and writable by its owner alone
/// whatever the umask, on Windows with the private descriptor; an existing
/// file or link at `path` is refused.
fn write_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = private::create_private_file(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}
