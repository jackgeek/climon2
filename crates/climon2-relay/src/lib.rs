//! The relay (spec #488): started by `c2 relay`, it binds its listener, owns
//! its terminal until it is stopped, and is the only thing that controls it.
//! Its pair key mints a link invitation, and it pairs with a hub monitor and
//! accepts the links of the hub monitors it remembers (#501), advertises
//! its home's sessions (#502) and runs a client for each session stream
//! (#503). One hub monitor is linked at a time, its user can cut the link
//! and hold, and every deliberate close carries its reason (#506).
//!
//! The relay runs on macOS and Linux (`unix.rs`). On Windows it refuses to
//! start (`windows.rs`).

#[cfg(unix)]
mod admit;
#[cfg(unix)]
mod advertise;
#[cfg(unix)]
mod authority;
#[cfg(unix)]
mod boxes;
#[cfg(unix)]
mod counters;
#[cfg(unix)]
mod dashboard;
#[cfg(unix)]
mod desk;
#[cfg(unix)]
mod discover;
#[cfg(unix)]
mod door;
#[cfg(all(unix, feature = "test-hooks"))]
mod hooks;
#[cfg(unix)]
mod host;
#[cfg(unix)]
mod keys;
#[cfg(unix)]
mod links;
#[cfg(test)]
mod logged;
#[cfg(unix)]
mod moments;
#[cfg(unix)]
#[path = "unix.rs"]
mod native;
#[cfg(windows)]
#[path = "windows.rs"]
mod native;
#[cfg(unix)]
mod panes;
// Built on every platform's tests too, which replay the content fixtures
// through it (#518).
#[cfg(any(unix, test))]
#[cfg_attr(not(unix), allow(dead_code))]
mod records;
#[cfg(unix)]
mod repeats;
#[cfg(unix)]
mod screen;
#[cfg(unix)]
mod start;
#[cfg(unix)]
mod streams;
#[cfg(unix)]
mod unsent;
#[cfg(unix)]
mod upgrade;

/// A one-line diagnostic that the thin main prints, after the terminal is
/// restored, with its exit status.
pub use climon2_core::failure::Failure as Error;
pub use native::run;
