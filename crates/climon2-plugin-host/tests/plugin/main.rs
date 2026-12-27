//! The Plugin layer of transport plugins (spec #2370; #2396): the host's
//! plugin code starts the plugin stand-in as a real program, with real
//! pipes, a real file check and a real process group or job. The test is the
//! host's loop: it takes the turns and supplies the time, so no deadline
//! here waits on a real timer. After every scenario the blanket checks
//! are made (`support.rs`). `first_party.rs` and `devtunnel.rs` start
//! climon2's own packaged plugins the same way, with a provider stand-in in
//! their provider's place (`packaged.rs`).
//!
//! The scenarios are the same on every system, but for those about file
//! modes and symbolic links (`files.rs`) and those of `windows.rs` and
//! `provider_windows.rs`. What
//! they ask of the machine is in `system`.

mod blanket;
mod deadlines;
mod devtunnel;
mod files;
mod first_party;
mod host_gone;
mod options;
mod packaged;
#[cfg(windows)]
mod provider_windows;
mod started;
mod stderr;
mod stopping;
mod support;
#[cfg_attr(unix, path = "system/unix.rs")]
#[cfg_attr(windows, path = "system/windows.rs")]
mod system;
#[cfg(windows)]
mod windows;
