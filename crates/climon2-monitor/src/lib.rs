//! The monitor library (ADR 0011): a whole monitor with no interface of
//! its own. It discovers sessions, keeps one passive client per live
//! session through client embedding, and decides selection, control,
//! viewing, acknowledgement, the attention jump, Kill and Delete, each
//! session's terminal model, memory relief, the selector's rows and search
//! matching, the toast queue, and client shutdown with its verdict.
//!
//! A consumer (the terminal interface, `climon2-monitor-tui`) owns one
//! [`Monitor`] on one thread and steps it. It sends [`Action`]s, delivers
//! [`Event`]s its own way, answers what a [`Consumer`] reports, and reads
//! rows, toasts and the selected session's read-only views. The library
//! never reads or writes the process's terminal, and takes the time, the
//! client library loader and the climon2 home as inputs.

/// The test support that unit tests share with the tests beside the crate
/// names it from outside.
#[cfg(test)]
extern crate self as climon2_monitor;

mod action;
pub mod annotations;
mod attention;
mod cadence;
mod clipboard;
pub mod command;
mod consumer;
mod delete;
mod discovery;
mod down;
mod greeting;
#[cfg(feature = "test-hooks")]
pub mod hooks;
mod initial;
mod installed;
pub mod links;
pub mod listing;
mod machine;
mod monitor;
pub mod plain_prompt;
mod pressure;
mod reacquire;
mod redial;
mod registry;
mod relayed;
mod relays;
pub mod remembered;
mod remote;
pub mod saved;
pub mod search;
mod session;
mod shutdown;
mod snapshot;
mod startup;
mod state;
mod status;
mod subject;
mod supervisor;
mod terminal;
pub mod toast;
mod transport_line;
mod transports;
mod unconfirmed;

pub use action::{Action, Change, Choice, Drive, Linking, Look, Paste, Toasting};
pub use attention::NO_ATTENTION;
/// A one-line diagnostic for a consumer to print with the climon2 error
/// code.
pub use climon2_core::failure::Failure as Error;
/// What a [`TransportView`] is made of.
pub use climon2_core::{monitor_status::Through, plugin::Condition};
/// The client library loader a monitor is given.
pub use climon2_embed::load;
/// A relay's public key, by which a consumer names it, and the PIN of a
/// relay's link invitation (spec #488).
pub use climon2_link::{Pin, PublicKey};
/// What a transport plugin asks its user, and the box a consumer draws it
/// in (#2406).
pub use climon2_plugin_host::{Prompt, PromptBox, PromptNumber, Replied, Reply, Room, Stroke};
/// Read-only views of a session's terminal model: all of `climon2-vt` a
/// consumer sees (ADR 0011, rule 4).
pub use climon2_vt::view;
pub use consumer::{Consumer, Presence};
pub use delete::fallback;
pub use greeting::Greeting;
pub use installed::Installed;
pub use machine::{Machine, SessionAt};
pub use monitor::{
    Clock, Event, HolderId, Inputs, LinkNews, Monitor, Returning, System, TICK, Taking, Target,
};
pub use registry::{LOCAL, News, Offer, Recovery, View, truncate};
pub use relays::{Offers, Paired, RelayView};
pub use remote::LinkState;
pub use session::{Canvas, GONE, Session, TakeControlScreen, diagnostic};
pub use shutdown::{Shutdown, Verdict, now as shutdown_now};
pub use snapshot::{Line, Refused, Snapshot};
pub use startup::{Startup, baseline, descriptors_needed, own_session};
pub use state::SessionState;
pub use terminal::{Authority, Control, Restoration, Unrestored};
pub use transport_line::TransportView;
pub use transports::Transports;

/// The integration tests' give-up code, for the unit tests' waits: the one
/// place they touch real time (`xtask/tests/test_timing.rs`).
#[cfg(test)]
#[path = "../tests/common/give_up.rs"]
#[allow(dead_code)]
mod give_up;

/// What a piece of the monitor writes to its log, for its tests (#515): the
/// records a closure makes on this thread, at every level, as the monitor's
/// log file would hold them.
#[cfg(test)]
mod tests {
    use climon2_core::diagnostics::{CappedWriter, Filter, dispatch};
    use std::{
        io,
        sync::{Arc, Mutex, OnceLock, PoisonError},
    };

    /// A log held in memory.
    #[derive(Clone, Default)]
    struct Held(Arc<Mutex<Vec<u8>>>);

    impl io::Write for Held {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            let mut held = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            held.extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    /// Keeps tracing from deciding a callsite's interest by one thread's
    /// dispatcher alone. While only one dispatcher is registered, a callsite
    /// another test's thread meets first takes that thread's interest, none,
    /// and keeps it; with two registered, every one is asked.
    fn apart() {
        static SECOND: OnceLock<tracing::Dispatch> = OnceLock::new();
        SECOND.get_or_init(|| tracing::Dispatch::new(tracing::subscriber::NoSubscriber::default()));
        tracing::callsite::rebuild_interest_cache();
    }

    /// A log another thread may write to while the test reads it: the
    /// dispatch to log to, and what it holds so far.
    pub(crate) fn shared_log() -> (tracing::Dispatch, impl Fn() -> String) {
        let held = Held::default();
        let filter = Filter::parse("trace").expect("a valid filter");
        let dispatch = dispatch(CappedWriter::new(held.clone()), filter);
        apart();
        let read = move || {
            let bytes = held.0.lock().unwrap_or_else(PoisonError::into_inner);
            String::from_utf8(bytes.clone()).expect("the log is text")
        };
        (dispatch, read)
    }

    /// Runs `work`, and gives what it logged.
    pub(crate) fn logged(work: impl FnOnce()) -> String {
        let held = Held::default();
        let filter = Filter::parse("trace").expect("a valid filter");
        let dispatch = dispatch(CappedWriter::new(held.clone()), filter);
        tracing::dispatcher::with_default(&dispatch, || {
            apart();
            work();
        });
        let bytes = held
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        String::from_utf8(bytes).expect("the log is text")
    }
}
