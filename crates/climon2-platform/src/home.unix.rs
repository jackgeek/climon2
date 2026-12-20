//! The Unix names of the two homes (#155, #313): the climon2 home is
//! `$HOME/.climon2` unless `CLIMON2_HOME` overrides it, and the default
//! executable home is `$HOME/.local/share/climon2`.

/// The variable naming the user's home, which holds `.climon2`.
pub(super) const USER_HOME: &str = "HOME";
/// The variable naming the directory that holds the default executable home.
pub(super) const EXECUTABLE_HOME_BASE: &str = "HOME";
/// The default executable home within that directory.
pub(super) const EXECUTABLE_HOME: &str = ".local/share/climon2";
