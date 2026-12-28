//! How long a relay that stops, or restarts for an upgrade, waits for what
//! its links still run, and how its process ends once it gave up (#1275).
//!
//! A link's connection ends once no client library is loading for it and
//! every client of its streams has left. Neither can be interrupted, and
//! nothing bounds a load. So the relay waits for one limited time, for all
//! its links together, then logs what had not ended and ends anyway. What
//! still ran then ends as it does when a relay is killed: with the process,
//! or, on Windows, where a relay that restarts waits for the new one,
//! whenever it is done.
//!
//! Only a relay that stops gives up. A link that ends while the relay goes
//! on is waited for without a limit: its memory, its descriptors and its
//! clients are still in use, so admission still counts them.

use crate::wire::{LinkClock, TICK};
use climon2_core::native;
use std::{
    process::ExitCode,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread::JoinHandle,
    time::Duration,
};

/// The shortest limit: a chosen default. The slowest start of a program or
/// library the project has seen took 24 seconds, the first on a Windows
/// machine that checks new programs (#740).
const LEAST: Duration = Duration::from_secs(30);
/// What a client's end may take besides its Yield, its Leave and its
/// cleanup: a handshake under way, 2 seconds, and its link's own close
/// before it, little more than 1.
const BESIDES: Duration = Duration::from_secs(5);

/// Whether this process gave up on something that still runs in it.
static GAVE_UP: AtomicBool = AtomicBool::new(false);

/// How long the relay waits: [`LEAST`], or as long as `limits` let a
/// healthy client take to end, if that is longer. A client that controls
/// its session may first wait `operation_ms` for the answer to the Yield
/// it parts with (#1312), then leaves and cleans up.
pub(crate) fn limit(limits: &native::Limits) -> Duration {
    let ending =
        u64::from(limits.operation_ms) + u64::from(limits.leave_ms) + u64::from(limits.cleanup_ms);
    LEAST.max(Duration::from_millis(ending) + BESIDES)
}

/// What one link's connection still waits for, as its thread last said.
#[derive(Clone, Default)]
pub(crate) struct StillRunning(Arc<[AtomicUsize; 2]>);

impl StillRunning {
    /// The connection waits for `loads` client libraries to load and for
    /// `clients` clients to leave.
    pub(crate) fn still(&self, [loads, clients]: [usize; 2]) {
        self.0[0].store(loads, Ordering::Relaxed);
        self.0[1].store(clients, Ordering::Relaxed);
    }

    fn count(&self, which: usize) -> usize {
        self.0[which].load(Ordering::Relaxed)
    }
}

/// One accepted connection's thread, and what it still waits for.
pub(crate) struct Connected {
    pub(crate) thread: JoinHandle<()>,
    pub(crate) running: StillRunning,
}

impl Connected {
    pub(crate) fn ended(&self) -> bool {
        self.thread.is_finished()
    }
}

/// One stop's wait: everything waited for with it ends within one limit.
pub(crate) struct Patience<'a> {
    clock: &'a LinkClock,
    began: Duration,
    limit: Duration,
}

impl<'a> Patience<'a> {
    /// A wait of at most `limit` on `clock`, from now on.
    pub(crate) fn new(clock: &'a LinkClock, limit: Duration) -> Self {
        Self {
            clock,
            began: clock.stopping(),
            limit,
        }
    }

    /// Waits until `done`, and says whether it was within the limit. If it
    /// was not, this process has given up.
    pub(crate) fn wait(&self, mut done: impl FnMut() -> bool) -> bool {
        loop {
            // Read first, so that what is done in time is never given up on.
            let late = self.clock.stopping().saturating_sub(self.began) >= self.limit;
            if done() {
                return true;
            }
            if late {
                GAVE_UP.store(true, Ordering::Relaxed);
                return false;
            }
            self.clock.rest(TICK);
        }
    }

    /// Waits until every one of `connections` has ended, or gives up on
    /// those that have not. None is joined: on Windows a thread that is
    /// over still waits for a load under way before its join returns.
    pub(crate) fn end(&self, mut connections: Vec<Connected>) {
        let (links, limit_ms) = (connections.len(), self.limit.as_millis());
        tracing::info!(links, limit_ms, "relay waits for its links to end");
        let ended = self.wait(|| {
            connections.retain(|connection| !connection.ended());
            connections.is_empty()
        });
        if !ended {
            self.give_up(&connections);
        }
    }

    /// Records that the relay ends while `connections` have not.
    fn give_up(&self, connections: &[Connected]) {
        let sum = |which| -> usize {
            let running = connections.iter().map(|one| &one.running);
            running.map(|running| running.count(which)).sum()
        };
        tracing::warn!(
            limit_ms = self.limit.as_millis(),
            links = connections.len(),
            loads = sum(0),
            clients = sum(1),
            "relay ends without waiting longer for its links: \
             client libraries still loading, or clients that have not left"
        );
    }
}

/// Ends the relay's process with `status`. One that gave up ends at once,
/// with no exit handlers: the system's would wait for the load under way.
pub fn leave(status: u8) -> ExitCode {
    let at_once = |status: u8| climon2_platform::process::exit_immediately(status.into());
    left(GAVE_UP.load(Ordering::Relaxed), status, at_once)
}

/// Ends with `status`, by `at_once` if the relay gave up.
fn left<Never>(gave_up: bool, status: u8, at_once: impl FnOnce(u8) -> Never) -> ExitCode {
    if gave_up {
        at_once(status);
    }
    ExitCode::from(status)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    const SECOND: Duration = Duration::from_secs(1);

    fn limits(operation_ms: u32, leave_ms: u32, cleanup_ms: u32) -> native::Limits {
        let defaults = climon2_core::config::RelayLimits::default().library();
        native::Limits {
            operation_ms,
            leave_ms,
            cleanup_ms,
            ..defaults
        }
    }

    /// The relay waits 30 seconds, and longer once its settings let a
    /// client take longer to end: to have its Yield answered, to leave
    /// and to clean up, each counted once.
    #[test]
    fn the_limit_outlasts_a_slow_load_and_every_healthy_client() {
        let defaults = climon2_core::config::RelayLimits::default().library();
        assert_eq!(limit(&defaults), 30 * SECOND);
        assert_eq!(limit(&limits(5_000, 10_000, 10_000)), 30 * SECOND);
        for ending in [
            (5_001, 10_000, 10_000),
            (0, 15_000, 10_001),
            (0, 15_001, 10_000),
        ] {
            let (operation_ms, leave_ms, cleanup_ms) = ending;
            let longer = limit(&limits(operation_ms, leave_ms, cleanup_ms));
            assert_eq!(longer, Duration::from_millis(30_001), "{ending:?}");
        }
        let longest = limit(&limits(u32::MAX, u32::MAX, u32::MAX));
        assert_eq!(
            longest,
            Duration::from_millis(3 * u64::from(u32::MAX)) + 5 * SECOND
        );
    }

    /// Everything waited for shares one limit: a wait goes on until exactly
    /// then, and the next has only what is left.
    #[test]
    fn one_limit_holds_for_every_wait_of_a_stop() {
        let clock = LinkClock::default();
        clock.stand_still();
        clock.move_on(7 * SECOND);
        let patience = Patience::new(&clock, 10 * SECOND);
        let looks = Cell::new(0);
        let look = |by: Duration| {
            looks.set(looks.get() + 1);
            clock.move_on(by);
        };
        assert!(patience.wait(|| {
            look(SECOND);
            looks.get() == 9
        }));
        looks.set(0);
        assert!(!patience.wait(|| {
            look(Duration::from_millis(500));
            false
        }));
        assert_eq!(looks.get(), 3, "the second left, and a last look");
        assert!(patience.wait(|| true), "what is done is never given up on");
    }

    /// A relay that gave up ends at once, with its status; any other
    /// returns it.
    #[test]
    fn only_a_relay_that_gave_up_ends_at_once() {
        for gave_up in [false, true] {
            let at_once = Cell::new(None);
            let code = left(gave_up, 143, |status| at_once.set(Some(status)));
            assert_eq!(at_once.get(), gave_up.then_some(143));
            assert_eq!(format!("{code:?}"), format!("{:?}", ExitCode::from(143)));
        }
    }
}
