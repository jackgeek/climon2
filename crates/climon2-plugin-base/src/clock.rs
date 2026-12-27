//! The clock a plugin's loop runs on: the system's in a plugin, and one its
//! test moves in a test. Only the loop holds one. A plugin's logic is told
//! the time.
use std::{
    sync::mpsc::{Receiver, RecvTimeoutError},
    time::{Duration, Instant},
};

/// Tells the time, and waits on it for a message.
pub trait Clock {
    /// The time since a moment of the clock's own.
    fn now(&self) -> Duration;

    /// The next message of `inbox`, waited for until the time `until`, or
    /// for as long as it takes where there is none.
    ///
    /// # Errors
    ///
    /// `Timeout` once it is `until`, and `Disconnected` when no message can
    /// come any more.
    fn wait<M>(&self, inbox: &Receiver<M>, until: Option<Duration>) -> Result<M, RecvTimeoutError>;
}

/// The system's monotonic clock.
pub struct System {
    started: Instant,
}

impl System {
    /// A clock that starts from zero now.
    pub fn start() -> Self {
        Self {
            started: Instant::now(),
        }
    }
}

impl Clock for System {
    fn now(&self) -> Duration {
        self.started.elapsed()
    }

    fn wait<M>(&self, inbox: &Receiver<M>, until: Option<Duration>) -> Result<M, RecvTimeoutError> {
        match until {
            Some(until) => inbox.recv_timeout(until.saturating_sub(self.now())),
            None => inbox.recv().map_err(RecvTimeoutError::from),
        }
    }
}
