//! Shared platform seams from ADR 0003.
pub mod clock;
pub mod command;
pub mod command_terminal;
pub mod connection;
pub mod daemon;
pub mod descriptor_limit;
pub mod enclosing;
pub mod handoff;
pub mod handover;
pub mod home;
pub mod home_lock;
#[cfg(feature = "test-hooks")]
pub mod hook_clock;
pub mod host_name;
pub mod key_storage;
pub mod library;
pub mod link_socket;
pub mod logging;
pub mod native_path;
pub mod notifier;
pub mod origin;
pub mod owner;
pub mod patience;
pub mod peer;
pub mod plugin_file;
pub mod plugin_process;
pub mod presentation;
pub mod private;
pub mod process;
pub mod pty;
pub mod randomness;
pub mod runtime;
mod syscall;
pub mod terminal;
#[cfg(unix)]
#[path = "lib.unix.rs"]
mod unix;
pub mod waiting;
#[cfg(windows)]
#[path = "lib.windows.rs"]
mod windows;
