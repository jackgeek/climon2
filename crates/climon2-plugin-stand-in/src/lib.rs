//! The plugin stand-in (#2396; transport plugin acceptance, Evidence
//! policy): a test-only program that is a transport plugin, exact or with
//! the one defect its test names. It is never shipped. It is written from
//! the contract, and depends on no workspace crate.
//!
//! - [`PluginStandIn`] is what a test holds: it installs the program under
//!   a plugin's name, says what each start does ([`Behaviour`]), and hands
//!   out each [`Run`] with its record: how it was run, what its host
//!   wrote, and the process it started.
//! - [`PluginStandIn::check`] makes the blanket checks that follow every
//!   Plugin-layer scenario.
//! - [`program`] is the installed program itself.
//! - [`wait_for`] is how a test that plays the host takes turns until
//!   what it waits for shows.
//!
//! The program and the test talk over a loopback connection. Neither side
//! has a timer, and a program whose test is gone ends.

mod behaviour;
mod console;
mod give_up;
pub mod program;
mod stand_in;
mod wire;

pub use behaviour::{Behaviour, ByHand, Defect, Hello, Resolve, Start, Stop};
pub use console::PRIED;
pub use give_up::{GiveUp, wait_for};
pub use stand_in::{Child, EVERYTHING, PluginStandIn, Run};
pub use wire::{Console, Started};
