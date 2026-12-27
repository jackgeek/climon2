//! Platform-neutral session contracts: parsing and policy, never platform I/O.

pub mod calendar;
pub mod cli;
pub mod commands;
pub mod config;
pub mod diagnostics;
pub mod enclosing;
pub mod exit;
pub mod failure;
pub mod fit;
pub mod hello;
mod identity;
mod json;
pub mod keys;
pub mod layout;
pub mod lifetime;
pub mod metadata;
pub mod monitor;
pub mod monitor_status;
mod names;
pub mod native;
pub mod owner;
pub mod pairing;
pub mod preferences;
pub mod protocol;
pub mod relay;
pub mod selector;
pub mod session;
pub mod startup_envelope;
pub mod state;
pub mod title;
pub mod utf8;
pub mod web;
pub mod web_preferences;
pub mod wire;
pub use identity::{ContractError, SessionId, Timestamp, VersionName};

/// Keep hook instrumentation local to each binary's own feature selection (ADR 0004).
#[macro_export]
macro_rules! test_hook_marker {
    () => {
        #[cfg(feature = "test-hooks")]
        {
            static MARKER: &[u8] = b"CLIMON2_TEST_HOOKS_ENABLED";
            std::hint::black_box(MARKER);
        }
    };
}
