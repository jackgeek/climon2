//! The web monitor (spec #1300): started by `c2 web`, it runs in the
//! foreground, listens on TCP loopback only and stops on Ctrl+C or a
//! signal. One runs in a climon2 home at a time.
//!
//! So far it serves nothing: every request gets one fixed refusal. The
//! page, pairing and sessions arrive with later tickets of the
//! specification.
//!
//! The web monitor runs on macOS and Linux. On Windows its executable only
//! says that it is not available there yet
//! (`climon2_platform::loopback::served`), until
//! [#1433](https://github.com/jackgeek/climon2/issues/1433).

mod clock;
mod listen;
mod run;
mod running;
mod serve;
mod start;
mod state;
mod visitors;

/// What owner-only means on each platform, as the platform's key storage
/// suites check it.
#[cfg(test)]
#[path = "../../climon2-platform/tests/support/key_files.rs"]
mod key_files;

/// A one-line diagnostic that the thin main prints with its exit status.
pub use climon2_core::failure::Failure as Error;
pub use run::run;
