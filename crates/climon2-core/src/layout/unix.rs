//! What a runtime directory's path may be on Linux and macOS.

/// The most bytes a socket's path may have: the conservative limit of both
/// systems (ADR 0003).
pub const SOCKET_PATH_MAX: usize = 103;

/// A runtime directory a user might choose, written as TOML.
pub(crate) const EXAMPLE_DIRECTORY: &str = "\"/home/you/.c2-run\"";
