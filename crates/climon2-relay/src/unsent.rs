//! What a link connection has handed its socket and the socket has not yet
//! taken (#514; the owner's decision of 2026-11-29). The relay never waits
//! for a hub monitor that reads nothing: it hands the socket what it takes
//! at once and holds the rest here, so its own timers (a stream's fall
//! behind, the link's silence) keep running. What it holds is bounded by
//! `relay.limits.memory.queue_bytes_total`: it is the clients' events, and
//! the link's other records, on their way out. A connection that would
//! hold more is over.
use std::io;

/// The bytes a connection has still to send, in order.
pub(crate) struct Unsent {
    bytes: Vec<u8>,
    /// How many of `bytes` the socket has taken.
    taken: usize,
    /// The most bytes held at once.
    most: usize,
}

impl Unsent {
    /// Nothing held yet, at most `most` bytes from now on.
    pub(crate) fn new(most: usize) -> Self {
        Self {
            bytes: Vec::new(),
            taken: 0,
            most,
        }
    }

    /// Holds `bytes` behind what is still to send; an error, holding
    /// nothing more, once that would take it past the most it holds.
    pub(crate) fn hold(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.bytes.drain(..self.taken);
        self.taken = 0;
        if self.bytes.len().saturating_add(bytes.len()) > self.most {
            return Err(io::Error::other(format!(
                "the hub monitor has not taken {} bytes the relay sent",
                self.most
            )));
        }
        self.bytes.extend_from_slice(bytes);
        Ok(())
    }

    /// What is still to send, in order.
    pub(crate) fn waiting(&self) -> &[u8] {
        &self.bytes[self.taken..]
    }

    /// Hands `write` what is still to send until it takes nothing or all
    /// of it has gone; `write` gives how much it took.
    pub(crate) fn send(
        &mut self,
        mut write: impl FnMut(&[u8]) -> io::Result<usize>,
    ) -> io::Result<()> {
        while !self.waiting().is_empty() {
            let taken = write(self.waiting())?;
            if taken == 0 {
                return Ok(());
            }
            self.taken += taken;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A socket that takes at most `room` bytes a write, `writes` times,
    /// keeping what it took.
    struct Socket {
        taken: Vec<u8>,
        room: usize,
        writes: usize,
    }

    impl Socket {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            if self.writes == 0 {
                return Ok(0);
            }
            self.writes -= 1;
            let taken = bytes.len().min(self.room);
            self.taken.extend_from_slice(&bytes[..taken]);
            Ok(taken)
        }
    }

    /// What the socket does not take waits, in order, and goes out first
    /// once it takes more; nothing is lost or sent twice.
    #[test]
    fn what_the_socket_does_not_take_waits_and_goes_first() {
        let mut unsent = Unsent::new(100);
        let mut socket = Socket {
            taken: Vec::new(),
            room: 3,
            writes: 2,
        };
        unsent.hold(b"abcdefgh").unwrap();
        unsent.send(|bytes| socket.write(bytes)).unwrap();
        assert_eq!(socket.taken, b"abcdef");
        assert_eq!(unsent.waiting(), b"gh");
        unsent.hold(b"ij").unwrap();
        socket.writes = 10;
        unsent.send(|bytes| socket.write(bytes)).unwrap();
        assert_eq!(socket.taken, b"abcdefghij");
        assert_eq!(unsent.waiting(), b"");
    }

    /// At most `most` bytes are held at once, counting only what the
    /// socket has not taken; one more is an error that holds nothing.
    #[test]
    fn at_most_most_bytes_are_held() {
        let mut unsent = Unsent::new(4);
        unsent.hold(b"abcd").unwrap();
        let error = unsent.hold(b"e").unwrap_err();
        assert_eq!(
            error.to_string(),
            "the hub monitor has not taken 4 bytes the relay sent"
        );
        assert_eq!(unsent.waiting(), b"abcd");
        let mut socket = Socket {
            taken: Vec::new(),
            room: 2,
            writes: 1,
        };
        unsent.send(|bytes| socket.write(bytes)).unwrap();
        unsent.hold(b"ef").unwrap();
        assert_eq!(unsent.waiting(), b"cdef");
    }

    /// A socket that fails ends the sending with its error.
    #[test]
    fn a_failing_socket_ends_the_sending() {
        let mut unsent = Unsent::new(10);
        unsent.hold(b"ab").unwrap();
        let failed = unsent.send(|_| Err(io::Error::other("reset")));
        assert_eq!(failed.unwrap_err().to_string(), "reset");
        assert_eq!(unsent.waiting(), b"ab");
    }
}
