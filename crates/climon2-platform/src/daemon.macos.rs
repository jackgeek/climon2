//! macOS starts the daemon as `daemon.unix.rs` says.
pub(super) use super::unix::{PendingDaemon, inherited, pipe, spawn, stop};
