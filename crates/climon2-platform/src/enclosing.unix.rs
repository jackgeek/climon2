//! A Unix terminal is its device number. A process is on it when it's the
//! process's controlling terminal, or the one its standard output goes to: a
//! program started with no controlling terminal (`setsid`) still draws there.
use crate::process::unix::{self as process, Terminal};
use climon2_core::enclosing::SessionTerminal;
use std::{fs::File, io, os::fd::AsFd};

pub(super) use crate::process::unix::stable_start as started;

pub(super) fn is_on(terminal: &SessionTerminal) -> io::Result<bool> {
    let controlling = process::controlling_device(std::process::id())?;
    Ok(controlling == Some(terminal.device) || output_device() == Some(terminal.device))
}

/// The terminal standard output goes to, if it is one.
fn output_device() -> Option<u32> {
    let output = io::stdout().as_fd().try_clone_to_owned().ok()?;
    let terminal = Terminal::from_file(&File::from(output)).ok()?;
    Some(terminal.device())
}
