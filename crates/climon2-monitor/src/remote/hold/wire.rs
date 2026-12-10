//! What a relay's link is driven over: one TCP connection and the links'
//! clock, and the operating system's generator.
use climon2_link::{Carrier, Randomness, Time};
use climon2_platform::{link_socket::LinkStream, randomness};
use std::{
    io,
    time::{Duration, Instant},
};

use super::TICK;

/// One TCP connection and the links' clock, as the link code is driven
/// over them.
pub(super) struct Wire<'a> {
    pub(super) stream: LinkStream,
    pub(super) clock: &'a (dyn crate::monitor::Clock + Send + Sync),
    pub(super) base: Instant,
    /// The bytes sent and received over it (R15).
    pub(super) sent: u64,
    pub(super) received: u64,
}

impl Carrier for Wire<'_> {
    fn now(&mut self) -> Time {
        let now = self.clock.now();
        #[cfg(feature = "test-hooks")]
        crate::hooks::stepped(now);
        Time::since_start(now.saturating_duration_since(self.base))
    }

    fn send(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.stream.write_all(bytes)?;
        self.sent += bytes.len() as u64;
        Ok(())
    }

    fn receive(&mut self, buffer: &mut [u8], wait: Option<Duration>) -> io::Result<usize> {
        let wait = wait.map_or(TICK, |wait| wait.min(TICK));
        let received = self.stream.read(buffer, wait)?;
        self.received += received as u64;
        Ok(received)
    }
}

/// The operating system's generator, which is all the link code draws
/// on.
pub(super) struct System;

impl Randomness for System {
    fn fill(&mut self, bytes: &mut [u8]) {
        randomness::fill(bytes).expect("the operating system's generator gives bytes");
    }
}
