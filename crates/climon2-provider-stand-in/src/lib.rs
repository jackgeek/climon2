//! The provider stand-in (#2415; transport plugin acceptance, Evidence
//! policy and Provider scripts): a test-only program that takes the name of
//! the command-line tool a transport plugin drives, plays scripted runs of
//! it and records how it was called and stopped. It is never shipped.
//!
//! - [`ProviderStandIn`] is what a test holds: it installs the program in a
//!   folder under a provider's name, says which [`Script`] answers which
//!   call, and hands out each [`Call`] with its record.
//! - [`Script`] is one provider script, read from JSON. `README.md` in this
//!   crate describes the format.
//! - [`play`] is the installed program itself, and [`record`] the
//!   command that records a script from a real provider program, which no
//!   test and no gate runs on one.
//!
//! The program and the test talk over a loopback connection: the program
//! says what happens to it before it acts on it, and the test releases the
//! script's waits. Neither side has a timer, and a program whose test is
//! gone ends.

mod give_up;
pub mod play;
mod program;
mod provider;
pub mod record;
mod script;
#[cfg_attr(windows, path = "signals.windows.rs")]
mod signals;
mod wire;

pub use program::Program;
pub use provider::{Call, ProviderStandIn};
pub use script::{Script, Signal};
pub use wire::End;
