//! The relay's upgrade restart on Windows, which #551 builds: Windows cannot
//! replace a running process, so the relay will start the new version's
//! relay, hand it the listener and the home's lock, and wait for it. Until
//! then a Windows relay watches for no new current version, so it never
//! restarts, and nothing hands a Windows relay anything.
use crate::{host::Ending, start, upgrade::Restart};
use climon2_core::layout::ExecutableHome;
use climon2_platform::{home_lock::Held, link_socket::LinkListener};
use std::{ffi::OsString, io, path::Path};

/// No installation is watched for an upgrade until #551.
pub(crate) fn watched(_executables: Option<&ExecutableHome>) -> Option<&ExecutableHome> {
    None
}

/// A restart, which comes only from a watched installation: never, until
/// #551.
pub(crate) fn restarted(
    _serving: start::Serving,
    _release: impl FnOnce() -> Option<Ending>,
    _restart: Restart,
) -> io::Result<Ending> {
    Err(unsupported())
}

/// Nothing is handed over to a Windows relay until #551.
pub(crate) fn handed(_environment: &[(OsString, OsString)]) -> Option<&OsString> {
    None
}

/// Taking over, which nothing hands a Windows relay until #551.
pub(crate) fn take_over(_value: &OsString, _lock: &Path) -> io::Result<(LinkListener, Held)> {
    Err(unsupported())
}

fn unsupported() -> io::Error {
    io::Error::other("a Windows relay restarts for an upgrade from #551")
}
