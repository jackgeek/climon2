//! What climon2's own transport plugins are built from (spec #2370, "The
//! first-party plugins"; #2416): the plugin's side of the contract in
//! `docs/for-humans/protocol/transport-plugin/`. It uses nothing of climon2
//! but that contract (FP-09), so it depends on no other workspace crate.
//!
//! A plugin is three things:
//!
//! - a [`Plugin`], its name, roles, ends and one list of options, from which
//!   its metadata file is made ([`Plugin::metadata_file`]);
//! - a [`Transport`], what it does once started. It never reads a clock and
//!   never waits: it is told the time with each [`Event`] and says when it
//!   wants to be woken, so a test moves its time. It runs its provider's
//!   program through [`Host::run`], and [`Finder`] and [`Question`] are the
//!   parts of that every plugin needs. It speaks to its user through
//!   [`Host::show`] and [`Host::ask`] alone;
//! - a `main` that calls [`main`].
//!
//! [`Session`] is the exchange with the host as plain calls, for a plugin's
//! Contract tests, and [`serve`] the loop that runs one over pipes.
//!
//! `README.md` says how to add a plugin.

mod clock;
mod finder;
mod folder;
mod message;
mod options;
mod plugin;
mod process;
mod prompt;
mod question;
mod runs;
mod serve;
mod session;

pub use clock::{Clock, System};
pub use finder::{Finder, Found, Program};
pub use folder::Folder;
pub use message::{Candidate, Code, Host, RequestId, State, Trouble};
pub use options::{Fixed, Kind, Opt, Options, Shown};
pub use plugin::{End, Plugin, Serving};
pub use prompt::{Address, Passcode, Prompt, Reply, Show, Typed, Typing};
pub use question::{Answer, Question};
pub use runs::{Ask, Run, RunEnd, Stopping, Stream};
pub use serve::{main, serve};
pub use session::{Broken, Event, Next, Resolve, Session, Transport};
