//! Why a link was lost, as far as its byte stream can say. [`drive`]
//! tells the end only that its byte stream closed, however it closed, and
//! an end that cannot authenticate a unit, or hears nothing for too long,
//! ends its link as lost too. [`Noted`] carries a [`Carrier`] and keeps the
//! first failure of its byte stream, so an end that logs a lost link can
//! say which it was: the other end closed the connection, the system
//! failed it, or the connection held and the link code ended it. It also
//! tells the thread's [`Doing`] when [`drive`] sends, waits and steps.
//!
//! [`drive`]: crate::drive

use crate::{Carrier, Doing, Time};
use std::{io, time::Duration};

/// Why a link with no failure of its byte stream was lost.
pub const UNFAILED: &str =
    "the connection did not fail: a unit did not authenticate, or nothing came for too long";
/// Why a link whose other end closed the byte stream was lost.
pub const CLOSED: &str = "the other end closed the connection";

/// A carrier, and the first failure of its byte stream.
pub struct Noted<'a, C: Carrier> {
    carrier: &'a mut C,
    doing: &'a Doing<'a>,
    failure: Option<String>,
}

impl<'a, C: Carrier> Noted<'a, C> {
    /// `carrier`, with no failure yet, driven by the thread of `doing`.
    pub fn new(carrier: &'a mut C, doing: &'a Doing<'a>) -> Self {
        Self {
            carrier,
            doing,
            failure: None,
        }
    }

    /// Why a link carried here was lost: its byte stream's first failure,
    /// or [`UNFAILED`].
    pub fn cause(&self) -> &str {
        self.failure.as_deref().unwrap_or(UNFAILED)
    }

    /// Keeps `failure` unless one came before it.
    fn failed(&mut self, failure: impl FnOnce() -> String) {
        if self.failure.is_none() {
            self.failure = Some(failure());
        }
    }
}

impl<C: Carrier> Carrier for Noted<'_, C> {
    fn now(&mut self) -> Time {
        self.doing.turn("stepping the link");
        self.carrier.now()
    }

    fn send(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.doing.turn("sending");
        let sent = self.carrier.send(bytes);
        if let Err(error) = &sent {
            self.failed(|| format!("sending failed: {error}"));
        }
        sent
    }

    fn receive(&mut self, buffer: &mut [u8], wait: Option<Duration>) -> io::Result<usize> {
        self.doing.turn("waiting for bytes");
        let received = self.carrier.receive(buffer, wait);
        match &received {
            Ok(0) => self.failed(|| CLOSED.to_owned()),
            Err(error) if error.kind() != io::ErrorKind::TimedOut => {
                self.failed(|| format!("receiving failed: {error}"));
            }
            _ => {}
        }
        received
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Lapse;
    use std::{cell::Cell, collections::VecDeque};

    /// A carrier that gives each send and receive the outcome queued for
    /// it, and counts the bytes it was given.
    #[derive(Default)]
    struct Scripted {
        sends: VecDeque<io::Result<()>>,
        receives: VecDeque<io::Result<usize>>,
        sent: usize,
        waits: Vec<Option<Duration>>,
    }

    impl Carrier for Scripted {
        fn now(&mut self) -> Time {
            Time::since_start(Duration::from_secs(7))
        }

        fn send(&mut self, bytes: &[u8]) -> io::Result<()> {
            self.sent += bytes.len();
            self.sends.pop_front().unwrap()
        }

        fn receive(&mut self, buffer: &mut [u8], wait: Option<Duration>) -> io::Result<usize> {
            buffer[0] = 9;
            self.waits.push(wait);
            self.receives.pop_front().unwrap()
        }
    }

    /// A clock standing still.
    fn clock() -> Time {
        Time::since_start(Duration::from_secs(7))
    }

    fn error(kind: io::ErrorKind, text: &str) -> io::Error {
        io::Error::new(kind, text)
    }

    /// Everything passes through unchanged: the time, what is sent, what
    /// is received and the wait it is given, and every outcome.
    #[test]
    fn a_noted_carrier_passes_everything_through() {
        let mut scripted = Scripted {
            sends: VecDeque::from([Ok(()), Err(error(io::ErrorKind::BrokenPipe, "gone"))]),
            receives: VecDeque::from([Ok(3), Err(error(io::ErrorKind::TimedOut, "late"))]),
            ..Scripted::default()
        };
        let doing = Doing::new(&clock, "nothing yet");
        let mut noted = Noted::new(&mut scripted, &doing);
        let mut buffer = [0; 4];

        assert_eq!(noted.now(), Time::since_start(Duration::from_secs(7)));
        assert!(noted.send(b"abc").is_ok());
        let failed = noted.send(b"de").unwrap_err();
        let wait = Some(Duration::from_millis(5));
        assert_eq!(noted.receive(&mut buffer, wait).unwrap(), 3);
        let late = noted.receive(&mut buffer, None).unwrap_err();

        assert_eq!(
            (failed.kind(), failed.to_string()),
            (io::ErrorKind::BrokenPipe, "gone".into())
        );
        assert_eq!(late.kind(), io::ErrorKind::TimedOut);
        assert_eq!(buffer[0], 9);
        assert_eq!(scripted.sent, 5);
        assert_eq!(scripted.waits, [wait, None]);
    }

    /// With no failure, or only waits that time out and bytes that
    /// arrive, the connection did not fail.
    #[test]
    fn a_connection_that_never_failed_says_so() {
        let mut scripted = Scripted {
            sends: VecDeque::from([Ok(())]),
            receives: VecDeque::from([Ok(1), Err(error(io::ErrorKind::TimedOut, "late"))]),
            ..Scripted::default()
        };
        let doing = Doing::new(&clock, "nothing yet");
        let mut noted = Noted::new(&mut scripted, &doing);
        assert_eq!(noted.cause(), UNFAILED);
        let mut buffer = [0; 4];

        noted.send(b"a").unwrap();
        noted.receive(&mut buffer, None).unwrap();
        let _ = noted.receive(&mut buffer, None);

        assert_eq!(noted.cause(), UNFAILED);
    }

    /// The cause once `sends` and then `receives` have each been tried in
    /// turn.
    fn cause(sends: Vec<io::Result<()>>, receives: Vec<io::Result<usize>>) -> String {
        let (sending, receiving) = (sends.len(), receives.len());
        let mut scripted = Scripted {
            sends: sends.into(),
            receives: receives.into(),
            ..Scripted::default()
        };
        let doing = Doing::new(&clock, "nothing yet");
        let mut noted = Noted::new(&mut scripted, &doing);
        let mut buffer = [0; 4];
        for _ in 0..sending {
            let _ = noted.send(b"a");
        }
        for _ in 0..receiving {
            let _ = noted.receive(&mut buffer, None);
        }
        noted.cause().to_owned()
    }

    /// The other end's close, a failed receive and a failed send are each
    /// named, and the first is kept.
    #[test]
    fn the_first_failure_is_the_cause() {
        let reset = || error(io::ErrorKind::ConnectionReset, "reset by peer");
        assert_eq!(cause(Vec::new(), vec![Ok(0), Err(reset())]), CLOSED);
        assert_eq!(
            cause(Vec::new(), vec![Err(reset()), Ok(0)]),
            "receiving failed: reset by peer"
        );
        assert_eq!(
            cause(vec![Err(reset())], vec![Ok(0)]),
            "sending failed: reset by peer"
        );
    }

    /// A carrier each of whose calls takes as long as the test says.
    struct Slow<'a> {
        at: &'a Cell<Duration>,
        step: Duration,
        send: Duration,
        receive: Duration,
    }

    impl Slow<'_> {
        fn take(&self, time: Duration) {
            self.at.set(self.at.get() + time);
        }
    }

    impl Carrier for Slow<'_> {
        fn now(&mut self) -> Time {
            self.take(self.step);
            Time::since_start(self.at.get())
        }

        fn send(&mut self, _: &[u8]) -> io::Result<()> {
            self.take(self.send);
            Ok(())
        }

        fn receive(&mut self, _: &mut [u8], _: Option<Duration>) -> io::Result<usize> {
            self.take(self.receive);
            Ok(1)
        }
    }

    /// What the record of a lapse says the thread did, after it stepped,
    /// sent and received once, each for so many seconds.
    fn did(step: u64, send: u64, receive: u64) -> (&'static str, u64) {
        let at = Cell::new(Duration::ZERO);
        let clock = || Time::since_start(at.get());
        let doing = Doing::new(&clock, "nothing yet");
        let mut slow = Slow {
            at: &at,
            step: Duration::from_secs(step),
            send: Duration::from_secs(send),
            receive: Duration::from_secs(receive),
        };
        let mut noted = Noted::new(&mut slow, &doing);
        noted.now();
        noted.send(b"a").unwrap();
        noted.receive(&mut [0], None).unwrap();
        doing.turn("logging");
        let lapsed = doing.lapsed(Lapse::Heard(Duration::from_secs(60)));
        (lapsed.doing, lapsed.took_ms)
    }

    /// #740: the thread is said to step the link, to send or to wait for
    /// bytes while it does.
    #[test]
    fn a_noted_carrier_says_what_the_thread_does() {
        assert_eq!(did(3, 1, 1), ("stepping the link", 3000));
        assert_eq!(did(1, 3, 1), ("sending", 3000));
        assert_eq!(did(1, 1, 3), ("waiting for bytes", 3000));
    }
}
