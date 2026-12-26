//! The web monitor (spec #1300): started by `c2 web`, it runs in the
//! foreground, listens on TCP loopback only and stops on Ctrl+C or a
//! signal. One runs in a climon2 home at a time.
//!
//! So far it serves the files of its page, which are compiled into it
//! (`page.rs`, ADR 0021). Every request is checked first (`request.rs`):
//! the address it names, its path and method against a closed list, its
//! origin and its size. A request that fails a check gets one fixed
//! refusal, and every answer carries the fixed headers (`answers.rs`).
//! A paired browser signs in on a socket (`visitors.rs`) and becomes a web
//! view (`views.rs`), which is told what the monitor shows: one thread
//! owns the monitor library (`library.rs`, ADR 0011) and puts the newest
//! state where the loop reads it (`board.rs`). A web view shows the
//! session its user selects (`library/viewers.rs`, ADR 0012, ADR 0019):
//! what it asks and what it draws crosses between the two threads
//! (`showing.rs`), and every byte of a session passes the browser filter
//! first (`filter.rs`). The page itself still shows an empty terminal
//! (#1340).
//!
//! When it starts it says who can read the traffic of each address it is
//! served at (`described.rs`). A transport plugin's address would reach
//! it through one seam (`transport.rs`), which no shipped build drives
//! yet.
//!
//! The web monitor runs on macOS and Linux. On Windows its executable only
//! says that it is not available there yet
//! (`climon2_platform::loopback::served`), until
//! [#1433](https://github.com/jackgeek/climon2/issues/1433).

mod access;
mod annotating;
mod answers;
mod asked;
mod board;
mod browsers;
mod clock;
mod code;
mod control;
mod copy;
mod deleting;
mod described;
mod edit;
mod filter;
mod heartbeat;
mod hello;
mod holder;
mod json;
mod key;
mod library;
mod limits;
mod linking;
mod list;
mod listen;
mod listing;
mod lock;
mod log;
mod page;
mod pair;
mod pairing;
mod parts;
mod passkeys;
mod pasted;
mod policy;
mod preferences;
mod push;
mod question;
mod records;
mod refused;
mod remembered;
mod request;
mod restart;
mod revoke;
mod revoke_all;
mod run;
mod running;
mod serve;
mod settings;
mod setup;
mod showing;
mod signin;
mod site;
mod snapshot;
mod socket;
mod standing;
mod start;
mod state;
mod status;
mod supplied;
mod telling;
mod terminal;
mod transport;
mod typed;
mod upgrade;
mod uses;
mod views;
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
