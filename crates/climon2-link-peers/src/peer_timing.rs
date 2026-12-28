//! The timing of a real link peer, which a stand-in keeps against a release
//! archive (owner, Q15): the one file of the link peers that may read real
//! time, named in `xtask/tests/test_timing.rs`. A release monitor has no
//! hook clock and keeps real time, so a peer facing it must keep real time
//! too, or the monitor hears no keepalive and drops the link after 15 s of
//! silence. No test waits on this clock for an effect it would bound; it
//! stands for the time of the relay or hub monitor the stand-in plays.

use std::time::{Duration, Instant};

/// When a real-time link clock started.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Started(Instant);

impl Started {
    /// A real-time clock starting now.
    pub(crate) fn now() -> Self {
        Self(Instant::now())
    }

    /// How long since this clock started.
    pub(crate) fn running(self) -> Duration {
        self.0.elapsed()
    }
}
