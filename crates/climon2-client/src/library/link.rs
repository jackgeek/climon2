//! One daemon connection's bytes: a nonblocking Unix socket, the frame
//! being read and the bytes waiting to be written. A frame is read whole,
//! one at a time, after its length prefix has been admitted, so no frame is
//! larger than the ceiling it was read under.

use super::failure::Fault;
use climon2_core::wire::{FatalCode, Frame, FrameLimit};
use climon2_platform::{
    connection,
    notifier::Waker,
    process,
    runtime::SocketStream,
    waiting::{self, Interest, Watch},
};
use std::{
    io::{self, Read},
    mem,
    path::Path,
    time::{Duration, Instant},
};

/// The four-byte big-endian length prefix.
const PREFIX: usize = 4;

const UNREACHABLE: Fault = Fault::transport("io_error", "the session daemon cannot be reached");
const NO_DESCRIPTOR: Fault = Fault::library(
    "resource_limit",
    "no descriptor is left to reach the session",
);
pub(super) const CLOSED: Fault =
    Fault::transport("io_error", "the session daemon closed the connection");
const BROKEN: Fault = Fault::transport("io_error", "the connection to the session daemon failed");
const TRUNCATED: Fault = Fault::transport(
    "truncated_frame",
    "the session daemon closed the connection inside a frame",
);
pub(super) const TIMEOUT: Fault =
    Fault::library("timeout", "the session daemon did not answer in time");

/// `otherwise`, unless `error` is the process or the system running out of
/// descriptors: an exhausted resource, explicit as such (#99).
pub(super) fn exhausted(error: &io::Error, otherwise: Fault) -> Fault {
    if process::out_of_descriptors(error) {
        return NO_DESCRIPTOR;
    }
    otherwise
}

/// A connection-fatal code the library found in the daemon's traffic.
pub(super) fn fatal(code: FatalCode) -> Fault {
    Fault::transport(
        code.as_str(),
        "the session daemon's traffic breaks daemon wire revision 1",
    )
}

pub(super) struct Link {
    socket: SocketStream,
    incoming: Vec<u8>,
    outgoing: Vec<u8>,
}

impl Link {
    /// Connects to a same-UID peer within `timeout`.
    pub(super) fn connect(path: &Path, timeout: Duration) -> Result<Self, Fault> {
        let socket =
            connection::connect(path, timeout).map_err(|error| exhausted(&error, UNREACHABLE))?;
        climon2_platform::peer::authenticate(&socket).map_err(|_| UNREACHABLE)?;
        socket.set_nonblocking(true).map_err(|_| UNREACHABLE)?;
        connection::quiet(&socket).map_err(|_| UNREACHABLE)?;
        Ok(Self {
            socket,
            incoming: Vec::new(),
            outgoing: Vec::new(),
        })
    }

    pub(super) fn send(&mut self, frame: &[u8]) {
        self.outgoing.extend_from_slice(frame);
    }

    pub(super) fn writing(&self) -> bool {
        !self.outgoing.is_empty()
    }

    /// Writes what the socket takes now, without waiting, if anything waits.
    pub(super) fn flush(&mut self) -> Result<(), Fault> {
        if self.writing() {
            let sent = connection::send(&self.socket, &self.outgoing);
            let written = pending(sent).map_err(|_| BROKEN)?;
            self.outgoing.drain(..written.unwrap_or_default());
        }
        Ok(())
    }

    /// Drops what waits to be written: the peer will never read it.
    pub(super) fn abandon(&mut self) {
        self.outgoing.clear();
    }

    /// The next whole frame `limit` admits, once all its bytes are here.
    pub(super) fn receive(&mut self, limit: FrameLimit) -> Result<Option<Frame>, Fault> {
        while self.more(limit)? {}
        Ok(self.whole(limit)?.then(|| self.take()))
    }

    /// The first whole frame before `deadline`, writing what waits meanwhile.
    pub(super) fn exchange(
        &mut self,
        limit: FrameLimit,
        deadline: Instant,
    ) -> Result<Frame, Fault> {
        loop {
            if let Some(frame) = self.step(limit, deadline)? {
                return Ok(frame);
            }
        }
    }

    fn step(&mut self, limit: FrameLimit, deadline: Instant) -> Result<Option<Frame>, Fault> {
        self.flush()?;
        remaining(deadline).ok_or(TIMEOUT)?;
        wait(None, &[self], Some(deadline));
        self.receive(limit)
    }

    /// The length the current frame needs: its prefix, then all of it.
    fn wanted(&self, limit: FrameLimit) -> Result<usize, Fault> {
        match self.incoming.first_chunk::<PREFIX>() {
            None => Ok(PREFIX),
            Some(prefix) => limit
                .frame_length(*prefix)
                .map(|length| PREFIX + length)
                .map_err(fatal),
        }
    }

    fn whole(&self, limit: FrameLimit) -> Result<bool, Fault> {
        Ok(self.incoming.len() == self.wanted(limit)?)
    }

    /// Reads toward the current frame unless it is whole: whether to read on.
    fn more(&mut self, limit: FrameLimit) -> Result<bool, Fault> {
        let wanted = self.wanted(limit)?;
        let start = self.incoming.len();
        if start == wanted {
            return Ok(false);
        }
        self.incoming.resize_with(wanted, u8::default);
        let count = arrived(self.socket.read(&mut self.incoming[start..]), start)?;
        self.incoming.truncate(start + count.unwrap_or_default());
        Ok(count.is_some())
    }

    fn take(&mut self) -> Frame {
        let mut code = mem::take(&mut self.incoming).split_off(PREFIX);
        let body = code.split_off(1);
        Frame::new(code[0], body)
    }

    /// Reading, plus writing while bytes wait.
    fn interest(&self) -> Interest {
        if self.writing() {
            Interest::ReadWrite
        } else {
            Interest::Read
        }
    }
}

/// Waits until `waker` or one of `links`' sockets is ready, or `deadline`
/// passes. A signal or a spurious wake only makes the caller look again.
pub(super) fn wait(waker: Option<&Waker>, links: &[&Link], deadline: Option<Instant>) {
    let mut watches: Vec<_> = waker.map(Waker::watch).into_iter().collect();
    watches.extend(
        links
            .iter()
            .map(|link| Watch::stream(&link.socket, link.interest())),
    );
    // Rounded up by the wait, so a wait never ends early; no deadline
    // saturates at the longest wait.
    let timeout = deadline.map_or(Duration::MAX, |deadline| {
        let left = remaining(deadline).unwrap_or_default();
        // A test build's clock may stand still: the wait looks at it again
        // soon, so a test that moves it past the deadline is seen (#1608).
        #[cfg(feature = "test-hooks")]
        let left = super::clock::waited(left);
        left
    });
    let _ = waiting::wait(&mut watches, timeout);
}

/// The time left before `deadline`, if any.
pub(super) fn remaining(deadline: Instant) -> Option<Duration> {
    let now = super::clock::now();
    let left = deadline
        .checked_duration_since(now)
        .filter(|left| !left.is_zero());
    if left.is_some() {
        super::clock::kept("deadline", now);
    }
    left
}

/// Bytes a nonblocking call moved; none when it would block or was
/// interrupted.
fn pending(result: io::Result<usize>) -> io::Result<Option<usize>> {
    match result {
        Ok(count) => Ok(Some(count)),
        Err(error) if retryable(&error) => Ok(None),
        Err(error) => Err(error),
    }
}

fn retryable(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
    )
}

/// What a read toward the current frame, `start` bytes of it here,
/// returned: the end of the stream is closure between frames and truncation
/// inside one. A reset is such an end: the daemon closed with bytes the
/// library sent still unread, and everything it sent was read first (#292).
fn arrived(read: io::Result<usize>, start: usize) -> Result<Option<usize>, Fault> {
    match pending(read) {
        Ok(Some(0)) => Err(ended(start)),
        Ok(count) => Ok(count),
        Err(error) if error.kind() == io::ErrorKind::ConnectionReset => Err(ended(start)),
        Err(_) => Err(BROKEN),
    }
}

fn ended(start: usize) -> Fault {
    if start == 0 { CLOSED } else { TRUNCATED }
}

#[cfg(test)]
mod tests {
    use super::{BROKEN, CLOSED, TRUNCATED, arrived};
    use std::io::{Error, ErrorKind};

    /// A reset ends the stream where it met it, as a close does (#292); any
    /// other failed read breaks the connection.
    #[test]
    fn a_reset_ends_the_stream_and_any_other_failure_breaks_it() {
        let reset = || Err(Error::from(ErrorKind::ConnectionReset));
        assert_eq!(arrived(reset(), 0), Err(CLOSED));
        assert_eq!(arrived(reset(), 3), Err(TRUNCATED));
        let refused = Err(Error::from(ErrorKind::PermissionDenied));
        assert_eq!(arrived(refused, 0), Err(BROKEN));
    }
}
