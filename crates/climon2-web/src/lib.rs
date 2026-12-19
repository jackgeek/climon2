//! The web monitor (spec #1300): started by `c2 web`, it runs in the
//! foreground, listens on TCP loopback only and stops on Ctrl+C or a
//! signal. One runs in a climon2 home at a time.
//!
//! So far it serves the files of its page, which are compiled into it
//! (`page.rs`, ADR 0021), and gives every other request one fixed refusal.
//! The page shows an empty terminal: pairing and sessions arrive with
//! later tickets of the specification.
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
mod page;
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

/// The build of the page that is compiled into this program: a hash of the
/// page's files, which the document states. It tells any two versions of
/// the page apart.
#[cfg(unix)]
pub use page::BUILD;

/// A one-line diagnostic that the thin main prints with its exit status.
pub use climon2_core::failure::Failure as Error;
pub use native::run;
