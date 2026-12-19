//! Shared platform seams from ADR 0003.
pub mod clock;
#[cfg(windows)]
#[path = "command/windows.rs"]
pub mod command;
pub mod connection;
pub mod daemon;
pub mod descriptor_limit;
pub mod enclosing;
#[cfg(windows)]
#[path = "handoff/windows.rs"]
pub mod handoff;
#[cfg(unix)]
pub mod handover;
#[cfg(windows)]
#[path = "handover/windows.rs"]
pub mod handover;
mod handover_value;
pub mod home;
pub mod home_lock;
#[cfg(feature = "test-hooks")]
pub mod hook_clock;
pub mod host_name;
pub mod key_storage;
pub mod library;
pub mod link_socket;
pub mod logging;
#[cfg(unix)]
pub mod loopback;
pub mod native_path;
pub mod notifier;
pub mod origin;
pub mod owner;
pub mod patience;
pub mod peer;
pub mod presentation;
pub mod private;
pub mod process;
pub mod pty;
pub mod randomness;
pub mod runtime;
#[cfg(unix)]
mod syscall;
pub mod terminal;
pub mod upgrade;
pub mod waiting;
