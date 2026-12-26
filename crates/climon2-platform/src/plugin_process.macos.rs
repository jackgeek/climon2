//! macOS has no way to end a plugin's group when its host is gone
//! (ADR 0028): the plugin leads its own group and nothing guards it.
pub(super) use super::unix::{Process, start};
use std::io;

pub(super) const ENDS_WITH_HOST: bool = false;

/// Nothing: macOS guards no plugin.
pub(super) struct Guard;

impl Guard {
    pub(super) fn new() -> io::Result<Self> {
        Ok(Self)
    }

    /// The plugin leads a group of its own.
    pub(super) fn group(&self) -> Option<libc::pid_t> {
        None
    }

    pub(super) fn dismiss(&mut self) {}

    pub(super) fn reap(&mut self) {}
}
