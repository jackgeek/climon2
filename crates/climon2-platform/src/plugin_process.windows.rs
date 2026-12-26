//! Windows has no plugin process start yet (#2441). Until it has, no
//! plugin is started there.
use super::Output;
use std::{io, path::Path};

pub(super) const ENDS_WITH_HOST: bool = false;

/// No value of it exists: nothing is ever started.
pub(super) enum Process {}

pub(super) fn start(_program: &Path, _home: &Path, _arguments: &[&str]) -> io::Result<Process> {
    Err(io::ErrorKind::Unsupported.into())
}

impl Process {
    pub(super) fn send(&mut self, _bytes: &[u8]) -> io::Result<usize> {
        match *self {}
    }

    pub(super) fn close(&mut self) {
        match *self {}
    }

    pub(super) fn output(&mut self) -> Output {
        match *self {}
    }

    pub(super) fn diagnostics(&mut self) -> Output {
        match *self {}
    }

    pub(super) fn left_running(&self) -> io::Result<usize> {
        match *self {}
    }

    pub(super) fn kill(&mut self) {
        match *self {}
    }
}
