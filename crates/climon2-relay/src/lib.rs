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
#[cfg(unix)]
mod wire;

/// A one-line diagnostic that the thin main prints, after the terminal is
/// restored, with its exit status.
pub use climon2_core::failure::Failure as Error;
pub use native::run;

/// What a piece of the relay writes to its log, for its tests (#515): the
/// records a closure makes on this thread, at every level, as the relay's
/// log file would hold them.
#[cfg(test)]
mod logged {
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

    /// Everything logged in this test process by threads with no log of their
    /// own, such as a relay's connection threads, from the first call on.
    pub(crate) fn everywhere() -> String {
        static HELD: OnceLock<Held> = OnceLock::new();
        let held = HELD.get_or_init(|| {
            let held = Held::default();
            let filter = Filter::parse("trace").expect("a valid filter");
            let dispatch = dispatch(CappedWriter::new(held.clone()), filter);
            let _ = tracing::dispatcher::set_global_default(dispatch);
            held
        });
        let bytes = held
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        String::from_utf8(bytes).expect("the log is text")
    }
}
