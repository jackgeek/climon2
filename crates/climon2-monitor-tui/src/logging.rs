//! Where the monitor's records go (#515): its log is every thread's
//! default, process-wide, as the relay's is, not only the default of the
//! threads that set it. With one dispatcher registered, tracing decides a
//! callsite's interest by the dispatcher of the thread that first meets it
//! and keeps that decision, so a callsite first met on a thread with no log
//! of its own would lose its records on every thread for good.

/// Runs `work` with `dispatch` as the default of every thread.
pub(crate) fn everywhere<T>(dispatch: &tracing::Dispatch, work: impl FnOnce() -> T) -> T {
    // One monitor or command runs in a process, so nothing else has set it.
    let _ = tracing::dispatcher::set_global_default(dispatch.clone());
    tracing::dispatcher::with_default(dispatch, work)
}

/// Keeps tracing from deciding a callsite's interest by one thread's
/// dispatcher alone: while only one is registered, a callsite another
/// test's thread meets first takes that thread's interest, none, and
/// keeps it; with two registered, every one is asked.
#[cfg(test)]
pub(crate) fn apart() {
    static SECOND: std::sync::OnceLock<tracing::Dispatch> = std::sync::OnceLock::new();
    SECOND.get_or_init(|| tracing::Dispatch::new(tracing::subscriber::NoSubscriber::default()));
    tracing::callsite::rebuild_interest_cache();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A record made on a thread that set no log of its own, the first
    /// time its callsite is met, reaches the monitor's log, and so does
    /// the next one from that callsite on the starting thread.
    #[test]
    fn a_thread_with_no_log_of_its_own_writes_to_the_monitors_log() {
        let directory = tempfile::tempdir().unwrap();
        let log = climon2_platform::logging::LogFile::monitor(directory.path()).unwrap();
        let dispatch = log.dispatch(Some("info")).unwrap();
        let record = |from: &str| tracing::info!(from, "a record from a thread");
        everywhere(&dispatch, || {
            std::thread::spawn(move || record("elsewhere"))
                .join()
                .unwrap();
            record("here");
        });
        let logged = std::fs::read_to_string(log.path()).unwrap();
        for from in ["elsewhere", "here"] {
            let line = format!("a record from a thread from=\"{from}\"");
            assert!(logged.contains(&line), "{line}:\n{logged}");
        }
    }
}
