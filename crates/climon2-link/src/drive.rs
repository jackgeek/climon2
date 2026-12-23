//! Running one [`End`] over a real byte stream. The caller hands over a
//! [`Carrier`]: its byte stream and its clock. The loop here steps the end,
//! sends what it asks, and waits for bytes no longer than the end's
//! deadline, so every caller keeps the deadlines the same way. It performs
//! no input or output of its own and reads no clock: the carrier does both.

use crate::{End, Input, Output, Randomness, Time};
use std::{io, time::Duration};

/// The most bytes one wait takes from the byte stream.
const READ_SIZE: usize = 16_384;
/// The most reads that take what had already arrived once the byte stream
/// has failed: with [`READ_SIZE`], one mebibyte.
const LEFT_READS: usize = 64;
/// The wait of a read that takes only what had already arrived.
const NO_WAIT: Duration = Duration::ZERO;

/// The caller's byte stream and clock, as [`drive`] uses them.
pub trait Carrier {
    /// The time now on the caller's clock.
    fn now(&mut self) -> Time;
    /// Sends all of `bytes`, in order.
    fn send(&mut self, bytes: &[u8]) -> io::Result<()>;
    /// Waits no longer than `wait`, or without limit when it is `None`, for
    /// bytes, and puts what arrived at the start of `buffer`. `Ok(0)` means
    /// the other end closed the byte stream, and a `TimedOut` error that
    /// nothing arrived in time. A `wait` of zero takes what had already
    /// arrived and waits for nothing, and [`drive`] asks it once a send or
    /// a receive has failed: a carrier whose receive also sends must then
    /// still give the bytes that arrived before the failure.
    fn receive(&mut self, buffer: &mut [u8], wait: Option<Duration>) -> io::Result<usize>;
}

/// What [`drive`] does after a step, as the caller decides between the
/// step and the sending of its bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    /// Sends the step's bytes, then waits for bytes or the deadline.
    Wait,
    /// Sends the step's bytes, then steps again at once: the caller has
    /// given the end something to send.
    Step,
    /// Sends the step's bytes and stops.
    Stop,
}

/// What arrived for the next step.
enum Arrived {
    Tick,
    Bytes(usize),
    Closed,
}

impl Arrived {
    fn input(self, buffer: &[u8]) -> Input<'_> {
        match self {
            Self::Tick => Input::Tick,
            Self::Bytes(count) => Input::Bytes(&buffer[..count]),
            Self::Closed => Input::Closed,
        }
    }
}

/// What one wait for bytes gave.
enum Waited {
    Arrived(Arrived),
    /// The byte stream failed.
    Failed,
}

/// Runs `end` over `carrier` until the end closes the byte stream or
/// `between` says to stop. After every step and before its bytes are sent,
/// `between` sees the end: it can act on how far the end has got, give it
/// something to send, or refuse to go on, and an error it gives stops the
/// run with nothing more sent.
///
/// A byte stream that fails to send or receive is closed, as far as the
/// end is told, but first the end is handed what had already arrived: the
/// other end may have sent its last record, a Close, before it closed the
/// connection. Those bytes are the byte stream's next bytes, and the end
/// judges them as it judges any others. Taking them waits for nothing
/// and reads at most one mebibyte (64 reads of 16 KiB), so an other end
/// that never stops sending is closed too. From the failure on nothing is
/// sent, whatever the end or `between` asks. A system that discards what
/// it had received when a connection is reset leaves nothing to hand
/// over.
pub fn drive<E: End>(
    end: &mut E,
    carrier: &mut impl Carrier,
    randomness: &mut dyn Randomness,
    mut between: impl FnMut(&mut E) -> io::Result<Next>,
) -> io::Result<()> {
    let mut stream = Stream {
        carrier,
        buffer: vec![u8::default(); READ_SIZE],
        left: None,
    };
    let mut arrived = Arrived::Tick;
    loop {
        let now = stream.carrier.now();
        let output = end.step(now, arrived.input(&stream.buffer), randomness);
        let next = between(end)?;
        match stream.after(now, &output, next) {
            Some(next_arrival) => arrived = next_arrival,
            None => return Ok(()),
        }
    }
}

/// The caller's byte stream as one run of [`drive`] has found it.
struct Stream<'a, C: Carrier> {
    carrier: &'a mut C,
    buffer: Vec<u8>,
    /// Once the byte stream has failed, how many more reads may take what
    /// had already arrived; nothing while it has not failed.
    left: Option<usize>,
}

impl<C: Carrier> Stream<'_, C> {
    /// Sends `output`'s bytes, then gives what the next step takes, or
    /// nothing when the run is over.
    fn after(&mut self, now: Time, output: &Output, next: Next) -> Option<Arrived> {
        self.send(&output.bytes);
        if output.close || next == Next::Stop {
            return None;
        }
        Some(self.following(now, output.deadline, next))
    }

    /// Sends `bytes`, if there are any and the byte stream has not
    /// failed. A send that fails is the byte stream's failure.
    fn send(&mut self, bytes: &[u8]) {
        let unsent = self.left.is_none() && !bytes.is_empty();
        if unsent && self.carrier.send(bytes).is_err() {
            self.left = Some(LEFT_READS);
        }
    }

    /// What the next step takes once a step's bytes are sent: what had
    /// already arrived, when the byte stream has failed; nothing at once,
    /// when the caller asked to step again; or what arrives by the
    /// deadline.
    fn following(&mut self, now: Time, deadline: Option<Time>, next: Next) -> Arrived {
        match (self.left, next) {
            (Some(_), _) => self.leftover(),
            (None, Next::Step) => Arrived::Tick,
            (None, _) => self.wait(now, deadline),
        }
    }

    /// Waits for bytes until `deadline`, which the end named at `now`. A
    /// deadline already reached steps the end at once.
    fn wait(&mut self, now: Time, deadline: Option<Time>) -> Arrived {
        match deadline.map(|deadline| remaining(now, deadline)) {
            Some(None) => Arrived::Tick,
            Some(Some(left)) => self.receive(Some(left)),
            None => self.receive(None),
        }
    }

    /// What one wait for bytes, no longer than `wait`, gives the end. A
    /// receive that fails is the byte stream's failure.
    fn receive(&mut self, wait: Option<Duration>) -> Arrived {
        match arrival(self.carrier.receive(&mut self.buffer, wait)) {
            Waited::Arrived(arrived) => arrived,
            Waited::Failed => {
                self.left = Some(LEFT_READS);
                self.leftover()
            }
        }
    }

    /// The next of what had already arrived when the byte stream failed,
    /// read without waiting, or the close once nothing is there, a read
    /// fails or the reads have run out.
    fn leftover(&mut self) -> Arrived {
        let reads = self.left.unwrap_or_default();
        self.left = Some(reads.saturating_sub(1));
        let read = match reads {
            0 => return Arrived::Closed,
            _ => self.carrier.receive(&mut self.buffer, Some(NO_WAIT)),
        };
        match read {
            Ok(count) if count > 0 => Arrived::Bytes(count),
            _ => {
                self.left = Some(0);
                Arrived::Closed
            }
        }
    }
}

/// The time from `now` to `deadline`, or nothing when it has come.
fn remaining(now: Time, deadline: Time) -> Option<Duration> {
    let left = deadline.elapsed().saturating_sub(now.elapsed());
    (!left.is_zero()).then_some(left)
}

/// What one wait for bytes gave the end.
fn arrival(received: io::Result<usize>) -> Waited {
    Waited::Arrived(match received {
        Ok(0) => Arrived::Closed,
        Ok(count) => Arrived::Bytes(count),
        Err(error) if error.kind() == io::ErrorKind::TimedOut => Arrived::Tick,
        Err(_) => return Waited::Failed,
    })
}
