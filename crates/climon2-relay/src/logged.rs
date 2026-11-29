//! What a piece of the relay writes to its log, for its tests (#515): the
//! records a closure makes on this thread, at every level, as the relay's
//! log file would hold them.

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
