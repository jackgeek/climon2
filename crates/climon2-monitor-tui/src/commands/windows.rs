//! `c2 monitor edit`, `disconnect`, `reconnect` and `list` on Windows.
//! Monitor links are specified for macOS and Linux only (spec #488), so
//! here they refuse at once, as `pair` and `forget` do.
use climon2_core::monitor::Edit;
use climon2_monitor::Error;

/// Refuses, whatever the relay and the edit, with the climon2 error code.
pub(crate) fn edit(_relay: &str, _edit: &Edit) -> Result<u32, Error> {
    Err(refused("edit"))
}

/// Refuses, whatever the relay, with the climon2 error code.
pub(crate) fn disconnect(_relay: &str) -> Result<u32, Error> {
    Err(refused("disconnect"))
}

/// Refuses, whatever the relay, with the climon2 error code.
pub(crate) fn reconnect(_relay: &str) -> Result<u32, Error> {
    Err(refused("reconnect"))
}

/// Refuses, with or without `--json`, with the climon2 error code.
pub(crate) fn list(_json: bool) -> Result<u32, Error> {
    Err(refused("list"))
}

fn refused(verb: &str) -> Error {
    Error::new(
        climon2_core::exit::CLIMON2_ERROR,
        format!("c2 monitor {verb} runs on macOS and Linux only"),
    )
}
