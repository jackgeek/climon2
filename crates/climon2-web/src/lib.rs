//! The web monitor (spec #1300): started by `c2 web`, it runs in the
//! foreground, listens on TCP loopback only and stops on Ctrl+C or a
//! signal. One runs in a climon2 home at a time.
//!
//! So far it serves the files of its page, which are compiled into it
//! (`page.rs`, ADR 0021). Every request is checked first (`request.rs`):
//! the address it names, its path and method against a closed list, its
//! origin and its size. A request that fails a check gets one fixed
//! refusal, and every answer carries the fixed headers (`answers.rs`).
//! The page shows an empty terminal: pairing and sessions arrive with
//! later tickets of the specification.
//!
//! The web monitor runs on macOS and Linux. On Windows its executable only
//! says that it is not available there yet
//! (`climon2_platform::loopback::served`), until
//! [#1433](https://github.com/jackgeek/climon2/issues/1433).

mod answers;
mod clock;
mod listen;
mod log;
mod page;
mod records;
mod request;
mod run;
mod running;
mod serve;
mod settings;
mod start;
mod state;
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "the first text of a browser comes with pairing (#1300)"
    )
)]
mod supplied;
mod terminal;
mod visitors;

/// What owner-only means on each platform, as the platform's key storage
/// suites check it.
#[cfg(test)]
#[path = "../../climon2-platform/tests/support/key_files.rs"]
mod key_files;

/// The build of the page that is compiled into this program: a hash of the
/// page's files, which the document states. It tells any two versions of
/// the page apart.
pub use page::BUILD;

/// A one-line diagnostic that the thin main prints with its exit status.
pub use climon2_core::failure::Failure as Error;
pub use run::run;
