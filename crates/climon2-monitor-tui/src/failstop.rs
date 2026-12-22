//! The monitor's bounded fail-stop (spec #73, "Lifecycle and exit"; #118).
//! When cleanup cannot be confirmed, the monitor restores the host, sends
//! the root clear and prints its diagnostic within
//! `deadlines.final_host_ms`, then ends the whole process with the climon2
//! error code. It never kills a thread or unloads a library: `_exit` ends
//! the process without running exit handlers or library destructors, so
//! no client code still running is torn down under it, and nothing claims a
//! join or detach that did not happen.
use climon2_core::exit::CLIMON2_ERROR;
use climon2_monitor::Clock;
use climon2_platform::process;
use std::{
    io::{self, Write},
    path::Path,
    sync::{
        Arc,
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

/// Bounds the final host phase: unless disarmed within its allowance, it
/// ends the process with the climon2 error code, whatever the host is
/// doing.
pub(crate) struct Watchdog {
    _disarm: Sender<()>,
    thread: Option<JoinHandle<()>>,
}

impl Watchdog {
    /// Starts the allowance `within` now, on `clock`. A watchdog that
    /// cannot start leaves the phase unbounded, which the general log
    /// records.
    pub(crate) fn arm(
        within: Duration,
        clock: Arc<dyn Clock + Send + Sync>,
        dispatch: tracing::Dispatch,
    ) -> Self {
        let (disarm, disarmed) = mpsc::channel::<()>();
        let watched = move || {
            let lapsed =
                tracing::dispatcher::with_default(&dispatch, || lapsed(&*clock, within, &disarmed));
            if lapsed {
                tracing::dispatcher::with_default(&dispatch, || {
                    tracing::error!(
                        within_ms = within.as_millis(),
                        "final host restoration unfinished"
                    );
                });
                exit();
            }
        };
        let thread = thread::Builder::new()
            .name("final-host".into())
            .spawn(watched);
        let thread = thread
            .inspect_err(|error| tracing::warn!(%error, "final host phase unbounded"))
            .ok();
        Self {
            _disarm: disarm,
            thread,
        }
    }

    /// The final host phase finished in time.
    pub(crate) fn disarm(self) {
        let Self { _disarm, thread } = self;
        drop(_disarm);
        thread.map(JoinHandle::join);
    }
}

/// Waits on `clock` until `within` has passed since now, or the watchdog
/// is disarmed: whether the allowance lapsed. Each look at a clock that
/// stands still short of it says so in a test build's log.
fn lapsed(clock: &dyn Clock, within: Duration, disarmed: &Receiver<()>) -> bool {
    let until = clock.now() + within;
    loop {
        let now = clock.now();
        let left = until.saturating_duration_since(now);
        if left.is_zero() {
            return true;
        }
        clock.kept("final host", now);
        if disarmed.recv_timeout(clock.look(left)) != Err(RecvTimeoutError::Timeout) {
            return false;
        }
    }
}

/// Prints `error` as the thin main would, with the general log `log`, then
/// ends the whole process with the climon2 error code. The host is already
/// released.
pub(crate) fn stop(error: &io::Error, log: &Path) -> ! {
    tracing::error!(%error, "monitor failed");
    let failure = crate::Error::from(io::Error::other(error.to_string())).logged(log);
    let mut stderr = io::stderr().lock();
    let _ = writeln!(stderr, "climon2: error: {failure}");
    let _ = stderr.flush();
    exit()
}

/// The monitor's own output is flushed and its general log unbuffered.
fn exit() -> ! {
    process::exit_immediately(CLIMON2_ERROR as i32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        sync::Mutex,
        time::{Instant, SystemTime},
    };

    /// A clock that moves on a tenth of a second at each reading, kept
    /// with what each look at it kept and how long each wait was.
    #[derive(Default)]
    struct Stepping {
        readings: Mutex<Vec<Instant>>,
        kept: Mutex<Vec<(&'static str, Instant)>>,
        looks: Mutex<Vec<Duration>>,
    }

    impl Clock for Stepping {
        fn now(&self) -> Instant {
            let mut readings = self.readings.lock().unwrap();
            let start = climon2_platform::clock::epoch();
            let now = start + Duration::from_millis(100) * readings.len() as u32;
            readings.push(now);
            now
        }

        fn wall(&self) -> SystemTime {
            SystemTime::UNIX_EPOCH
        }

        fn kept(&self, what: &'static str, now: Instant) {
            self.kept.lock().unwrap().push((what, now));
        }

        fn look(&self, left: Duration) -> Duration {
            self.looks.lock().unwrap().push(left);
            Duration::ZERO
        }
    }

    /// #118: the allowance lapses at the first reading that reaches it,
    /// on the watchdog's clock: each reading short of it is kept, and each
    /// wait asks for what is left.
    #[test]
    fn the_allowance_lapses_once_the_clock_reaches_it() {
        let clock = Stepping::default();
        let (_disarm, disarmed) = mpsc::channel::<()>();
        assert!(lapsed(&clock, Duration::from_millis(300), &disarmed));
        let readings = clock.readings.lock().unwrap().clone();
        assert_eq!(readings.len(), 4, "the start, then 0.1 s to 0.3 s");
        let kept = clock.kept.lock().unwrap().clone();
        assert_eq!(
            kept,
            [("final host", readings[1]), ("final host", readings[2])]
        );
        let millis = |millis| Duration::from_millis(millis);
        assert_eq!(*clock.looks.lock().unwrap(), [millis(200), millis(100)]);
    }

    /// A watchdog armed on the system's clock and disarmed at once ends
    /// its thread without lapsing: the test process goes on.
    #[test]
    fn an_armed_watchdog_disarmed_at_once_ends_its_thread() {
        let clock: Arc<dyn Clock + Send + Sync> = Arc::new(climon2_monitor::System);
        let watchdog = Watchdog::arm(Duration::from_secs(600), clock, tracing::Dispatch::none());
        assert!(watchdog.thread.is_some(), "the watchdog started");
        watchdog.disarm();
    }

    /// A watchdog disarmed, or whose phase dropped it, never lapses.
    #[test]
    fn a_disarmed_watchdog_never_lapses() {
        let clock = Stepping::default();
        let (disarm, disarmed) = mpsc::channel::<()>();
        disarm.send(()).unwrap();
        assert!(!lapsed(&clock, Duration::from_secs(60), &disarmed));
        drop(disarm);
        assert!(!lapsed(&clock, Duration::from_secs(60), &disarmed));
    }
}
