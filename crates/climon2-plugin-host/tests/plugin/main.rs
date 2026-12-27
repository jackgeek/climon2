//! The Plugin layer of transport plugins (spec #2370; #2396): the host's
//! plugin code starts the plugin stand-in as a real program, with real
//! pipes, a real file check and a real process group. The test is the
//! host's loop: it takes the turns and supplies the time, so no deadline
//! here waits on a real timer. After every scenario the blanket checks
//! are made (`support.rs`). `first_party.rs`, `devtunnel.rs` and
//! `ngrok.rs` start climon2's own packaged plugins the same way, with a provider stand-in in
//! their provider's place (`packaged.rs`).
//!
//! No plugin starts on Windows yet (#2441), so these are Unix scenarios.
#![cfg(unix)]

mod blanket;
mod deadlines;
mod devtunnel;
mod files;
mod first_party;
mod host_gone;
mod ngrok;
mod options;
mod packaged;
mod started;
mod stderr;
mod stopping;
mod support;
