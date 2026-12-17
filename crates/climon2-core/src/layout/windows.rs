//! What a runtime directory's path may be on Windows.

/// The most bytes a socket's path may have: `sun_path` holds 108 bytes of
/// UTF-8 with its NUL.
pub const SOCKET_PATH_MAX: usize = 107;

/// A runtime directory a user might choose, written as TOML.
pub(crate) const EXAMPLE_DIRECTORY: &str = r"'C:\Users\you\c2-run'";
