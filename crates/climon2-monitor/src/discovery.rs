//! Discovery off the UI thread (#106): one pass at once, the first
//! immediately and each later one a second after the previous one finished,
//! so passes never overlap. Each batch and each pass's progress goes to the
//! UI thread as it happens. Monitor discovery never deletes metadata.
//!
//! The second is counted on discovery's clock: the system's, or in a test
//! build the hook clock `CLIMON2_MONITOR_DISCOVERY_CLOCK` names
//! (`hooks::discovery_clock`), so a test checks the cadence by moving that
//! clock instead of waiting for it.
use crate::Clock;
use climon2_core::{config::DiscoveryLimits, layout::HomeLayout};
use climon2_discovery::{Batch, Continuation, MetadataLimits, Progress, Scan};
use std::{
    num::NonZeroUsize,
    sync::{
        Arc,
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    thread,
    time::Duration,
};

/// The frozen discovery cadence: the pause between one pass's end and the
/// next pass's start.
const CADENCE: Duration = Duration::from_secs(1);

/// What discovery tells the UI thread.
pub(crate) enum Found {
    Batch(Batch),
    /// A pass ended.
    Pass(Progress),
}

/// The running discovery thread. Stopping it (or dropping it) ends
/// discovery once its current pass ends: a pass cannot be interrupted, and
/// it deletes nothing. Shutdown joins it once it has ended (#118).
pub(crate) struct Discovery {
    pub(crate) found: Receiver<Found>,
    stop: Option<Sender<()>>,
    thread: Option<thread::JoinHandle<()>>,
}

impl Discovery {
    pub(crate) fn start(home: HomeLayout, limits: DiscoveryLimits) -> std::io::Result<Self> {
        let (found, receiver) = mpsc::channel();
        let (stop, stopped) = mpsc::channel();
        let scan = scan(limits);
        let clock = clock();
        let thread = thread::Builder::new()
            .name("discovery".into())
            .spawn(move || passes(&home, &scan, &found, (&stopped, &*clock)))?;
        Ok(Self {
            found: receiver,
            stop: Some(stop),
            thread: Some(thread),
        })
    }

    /// No pass starts after the current one.
    pub(crate) fn stop(&mut self) {
        self.stop = None;
    }

    /// Joins the thread once it has ended; whether it has.
    pub(crate) fn join(&mut self) -> bool {
        if let Some(ended) = self.thread.take_if(|thread| thread.is_finished()) {
            let _ = ended.join();
        }
        self.thread.is_none()
    }
}

/// The clock the cadence runs on: the system's.
#[cfg(not(feature = "test-hooks"))]
fn clock() -> Arc<dyn Clock + Send + Sync> {
    Arc::new(crate::System)
}

/// The clock the cadence runs on: the system's, or the hook clock the file
/// `CLIMON2_MONITOR_DISCOVERY_CLOCK` names says.
#[cfg(feature = "test-hooks")]
fn clock() -> Arc<dyn Clock + Send + Sync> {
    crate::hooks::discovery_clock()
}

/// Passes until the UI thread has gone or discovery is stopped, a
/// [`CADENCE`] on `clock` apart.
fn passes(
    home: &HomeLayout,
    scan: &Scan,
    found: &Sender<Found>,
    (stopped, clock): (&Receiver<()>, &dyn Clock),
) {
    let mut continuation = Continuation::default();
    let pass = || {
        #[cfg(feature = "test-hooks")]
        crate::hooks::stall("discovery");
        let progress = continuation.pass(home, scan, |batch| {
            let _ = found.send(Found::Batch(batch));
        });
        found.send(Found::Pass(progress)).is_ok()
    };
    paced(pass, clock, |look| goes_on(stopped, look));
}

/// Runs `pass` at once, then again a [`CADENCE`] on `clock` after the
/// previous run ended, while `pass` says discovery goes on and each wait
/// (`wait`, given how long it may wait) ends with no stop.
fn paced(
    mut pass: impl FnMut() -> bool,
    clock: &dyn Clock,
    mut wait: impl FnMut(Duration) -> bool,
) {
    while pass() && rest(clock, &mut wait) {}
}

/// Waits with `wait` until `clock` has moved a [`CADENCE`] on from its
/// reading now, telling `clock` each time it looks too soon; whether no
/// wait ended with a stop.
fn rest(clock: &dyn Clock, wait: &mut impl FnMut(Duration) -> bool) -> bool {
    let until = clock.now() + CADENCE;
    loop {
        let now = clock.now();
        let left = until.saturating_duration_since(now);
        if left.is_zero() {
            return true;
        }
        clock.kept("discovery cadence", now);
        if !wait(clock.look(left)) {
            return false;
        }
    }
}

/// Waits `look` for a stop: whether none came and discovery goes on.
fn goes_on(stopped: &Receiver<()>, look: Duration) -> bool {
    stopped.recv_timeout(look) == Err(RecvTimeoutError::Timeout)
}

/// The configured bounds; every one is positive by configuration.
fn scan(limits: DiscoveryLimits) -> Scan {
    let positive = |value: u32| NonZeroUsize::new(value as usize).unwrap_or(NonZeroUsize::MIN);
    Scan {
        limits: MetadataLimits {
            file_bytes: Some(limits.metadata_file_bytes),
            json_depth: Some(limits.metadata_depth as usize),
        },
        probes: positive(limits.probes),
        batch_records: positive(limits.batch_records),
        batch_bytes: limits.batch_bytes,
        pass_time: Duration::from_millis(limits.pass_ms.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        cell::{Cell, RefCell},
        time::{Instant, SystemTime},
    };

    const SECOND: Duration = Duration::from_secs(1);

    /// A clock only the test moves, which records each wait it was told
    /// was kept, as how far past its start the reading was.
    struct Moved {
        start: Instant,
        at: Cell<Instant>,
        kept: RefCell<Vec<(&'static str, Duration)>>,
    }

    impl Moved {
        fn new() -> Self {
            let start = climon2_platform::clock::epoch();
            Self {
                start,
                at: Cell::new(start),
                kept: RefCell::default(),
            }
        }

        fn on(&self, by: Duration) {
            self.at.set(self.at.get() + by);
        }

        fn since(&self) -> Duration {
            self.at.get() - self.start
        }
    }

    impl Clock for Moved {
        fn now(&self) -> Instant {
            self.at.get()
        }

        fn wall(&self) -> SystemTime {
            SystemTime::UNIX_EPOCH
        }

        fn kept(&self, what: &'static str, now: Instant) {
            self.kept.borrow_mut().push((what, now - self.start));
        }
    }

    /// The first pass starts at once and each later one a second after the
    /// previous one ended, however long a pass takes: here five seconds,
    /// with each wait looking 400 ms at most, and each look that comes too
    /// soon is said to the clock at its reading.
    #[test]
    fn passes_start_at_once_then_a_second_after_the_previous_one_ended() {
        let clock = Moved::new();
        let starts = RefCell::new(Vec::new());
        let pass = || {
            starts.borrow_mut().push(clock.since());
            clock.on(SECOND * 5);
            starts.borrow().len() < 3
        };
        let looks = RefCell::new(Vec::new());
        let wait = |look: Duration| {
            looks.borrow_mut().push(look);
            clock.on(look.min(Duration::from_millis(400)));
            true
        };
        paced(pass, &clock, wait);
        let millis = |millis: [u64; 3]| millis.map(Duration::from_millis);
        assert_eq!(starts.into_inner(), millis([0, 6000, 12_000]));
        let each = millis([1000, 600, 200]);
        assert_eq!(looks.into_inner(), [each, each].concat());
        let kept = [5000, 5400, 5800, 11_000, 11_400, 11_800];
        let kept = kept.map(|at| ("discovery cadence", Duration::from_millis(at)));
        assert_eq!(clock.kept.into_inner(), kept);
    }

    /// A pass that finds the UI thread gone ends discovery with no wait.
    #[test]
    fn a_pass_that_finds_no_ui_thread_ends_discovery_at_once() {
        let clock = Moved::new();
        let passes = Cell::new(0);
        let waits = Cell::new(0);
        let pass = || {
            passes.set(passes.get() + 1);
            false
        };
        paced(pass, &clock, |_| {
            waits.set(waits.get() + 1);
            true
        });
        assert_eq!((passes.get(), waits.get()), (1, 0));
    }

    /// A stop during the wait after a pass ends discovery: no pass starts
    /// after it.
    #[test]
    fn a_stop_during_the_wait_ends_discovery() {
        let clock = Moved::new();
        let passes = Cell::new(0);
        let pass = || {
            passes.set(passes.get() + 1);
            true
        };
        let waits = Cell::new(0);
        paced(pass, &clock, |look| {
            waits.set(waits.get() + 1);
            clock.on(look / 2);
            waits.get() < 2
        });
        assert_eq!((passes.get(), waits.get()), (1, 2));
        assert_eq!(clock.since(), SECOND * 3 / 4);
    }

    /// A wait goes on while discovery's stop is held and nothing is sent
    /// on it; one that finds it sent or dropped stops discovery.
    #[test]
    fn a_wait_stops_discovery_only_when_stopped() {
        let (stop, stopped) = mpsc::channel();
        assert!(goes_on(&stopped, Duration::ZERO));
        stop.send(()).unwrap();
        assert!(!goes_on(&stopped, Duration::ZERO));
        drop(stop);
        assert!(!goes_on(&stopped, Duration::ZERO));
    }

    /// The system's clock waits all that is left at a look.
    #[test]
    fn a_wait_on_the_systems_clock_waits_all_that_is_left() {
        let left = SECOND * 3600;
        assert_eq!(crate::System.look(left), left);
    }
}
