//! Unix resolves no command: the exec helper's exec searches `PATH` and
//! reports a command it cannot find or run. Each string it passes ends at
//! its first NUL, so only a NUL cannot reach the program.
use super::Refusal;
use std::{
    ffi::{OsStr, OsString},
    path::Path,
};

/// The command as typed, which the exec resolves.
pub struct Launch;

pub(super) fn launch(
    command: &OsStr,
    arguments: &[OsString],
    _cwd: &Path,
) -> Result<Launch, Refusal> {
    let mut strings = std::iter::once(command).chain(arguments.iter().map(OsString::as_os_str));
    if strings.any(|string| string.as_encoded_bytes().contains(&0)) {
        return Err(Refusal::Unrepresentable);
    }
    Ok(Launch)
}
