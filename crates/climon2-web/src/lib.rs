//! The web monitor (spec #1300): started by `c2 web`, it runs in the
//! foreground, listens on TCP loopback only and stops on Ctrl+C or a
//! signal. One runs in a climon2 home at a time.
//!
//! So far it serves nothing: every request gets one fixed refusal. The
//! page, pairing and sessions arrive with later tickets of the
//! specification.
//!
//! The web monitor runs on macOS and Linux (`run.rs`). On Windows its
//! executable only says that it is not available there yet (`windows.rs`),
//! until [#1433](https://github.com/jackgeek/climon2/issues/1433).

#[cfg(unix)]
mod clock;
#[cfg(unix)]
mod listen;
#[cfg(unix)]
#[path = "run.rs"]
mod native;
#[cfg(windows)]
#[path = "windows.rs"]
mod native;
#[cfg(unix)]
mod running;
#[cfg(unix)]
mod serve;
#[cfg(unix)]
mod start;
#[cfg(unix)]
mod state;
#[cfg(unix)]
mod visitors;

/// A one-line diagnostic that the thin main prints with its exit status.
pub use climon2_core::failure::Failure as Error;
pub use native::run;
