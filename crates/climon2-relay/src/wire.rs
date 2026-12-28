//! One link connection's socket as the link code is driven over it (#514;
//! the owner's decisions of 2026-11-29 on #488). The relay never waits for
//! a hub monitor that reads nothing, and keeps what the link holds ahead of
//! its next record short: the socket keeps at most
//! [`turns::UNSENT`](crate::streams::turns::UNSENT) bytes unsent, and the
//! streams give the link events only while nothing waits here.
use crate::unsent::Unsent;
use climon2_link::{Carrier, Time};
use climon2_platform::{clock, link_socket::LinkStream};
use std::{
    io,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

/// The longest one wait for bytes lasts, so that what discovery found and
/// what a session's client delivered go out within it.
pub(crate) const TICK: Duration = Duration::from_millis(10);
/// The longest one send waits for the socket to take bytes.
const WRITE_WAIT: Duration = Duration::from_millis(1);
/// How long what a connection has still to send may take once its link
/// is over.
const FINISH: Duration = Duration::from_secs(1);

/// Now on the relay's wall clock, since the Unix epoch: this process's, or
/// in a test build where `hooks::wall` puts it. It dates what the relay
/// shows, remembers and logs.
pub(crate) fn wall() -> Duration {
    let system = clock::wall();
    #[cfg(feature = "test-hooks")]
    let system = crate::hooks::wall(system);
    system
}

/// The clock a relay's link connections run on: this process's, which
/// stands still in a test build while `hooks::link_time` says so. A unit
/// test moves it on, to pass a wait the link code makes without waiting it
/// out, or makes it stand still, so that no slow machine passes one. It is
/// also where the relay's loops rest between looks (#1701).
#[derive(Clone, Default)]
pub(crate) struct LinkClock {
    /// How far a test moved it on, in milliseconds.
    #[cfg(test)]
    on: Arc<std::sync::atomic::AtomicU64>,
    /// Where a test made this process's clock stand still, if it did.
    #[cfg(test)]
    still: Arc<std::sync::OnceLock<Duration>>,
    /// Where a test put the wall clock, in seconds since the Unix epoch;
    /// 0 while it has not.
    #[cfg(test)]
    put: Arc<std::sync::atomic::AtomicU64>,
    /// How many times the wall clock was read.
    #[cfg(test)]
    walls: Arc<std::sync::atomic::AtomicU64>,
}

impl LinkClock {
    fn now(&self) -> Time {
        let system = clock::monotonic();
        #[cfg(feature = "test-hooks")]
        let system = crate::hooks::link_time(system);
        self.moved(system)
    }

    /// The time now as the work between a link's steps is timed (#740):
    /// what the links run on but for `hooks::link_time`, as asking that is
    /// a step of the link.
    pub(crate) fn working(&self) -> Time {
        self.moved(clock::monotonic())
    }

    /// The time now as a stopping relay's wait for its links is timed
    /// (#1275): what the relay's long timers run on, so that a packaged
    /// scenario can wait it out.
    pub(crate) fn stopping(&self) -> Duration {
        let system = clock::monotonic();
        #[cfg(feature = "test-hooks")]
        let system = crate::hooks::long_time(system);
        self.moved(system).elapsed()
    }

    /// `system` as a unit test moved it.
    fn moved(&self, system: Duration) -> Time {
        #[cfg(test)]
        let system = *self.still.get().unwrap_or(&system)
            + Duration::from_millis(self.on.load(Ordering::Relaxed));
        Time::since_start(system)
    }

    /// Now, as a link's streams time how long their events wait for credit
    /// or room: the links' clock, as an instant, so that a test build's
    /// streams stand still with their links and a packaged scenario moves
    /// them past `deadlines.delivery_stall_ms` to the millisecond.
    pub(crate) fn instant(&self) -> Instant {
        clock::epoch() + self.now().elapsed()
    }

    /// Rests `period` before a loop looks again at what it waits on: a
    /// pace, never a deadline. What the loop waits for is read from this
    /// clock or comes from elsewhere.
    pub(crate) fn rest(&self, period: Duration) {
        std::thread::sleep(period);
    }

    /// Now on the wall clock, in seconds since the Unix epoch, as the relay
    /// records and shows the moments of its links: this process's, or
    /// where a unit test put it.
    pub(crate) fn wall(&self) -> u64 {
        let wall = wall().as_secs();
        #[cfg(test)]
        let wall = {
            self.walls.fetch_add(1, Ordering::Relaxed);
            match self.put.load(Ordering::Relaxed) {
                0 => wall,
                put => put,
            }
        };
        wall
    }

    /// Puts the wall clock at `seconds` since the Unix epoch for every
    /// connection, as far as the links read it, until it is put again.
    #[cfg(test)]
    pub(crate) fn put_wall(&self, seconds: u64) {
        self.put.store(seconds, Ordering::Relaxed);
    }

    /// How many times the wall clock has been read so far.
    #[cfg(test)]
    pub(crate) fn walls(&self) -> u64 {
        self.walls.load(Ordering::Relaxed)
    }

    #[cfg(test)]
    pub(crate) fn move_on(&self, by: Duration) {
        let by = u64::try_from(by.as_millis()).unwrap();
        self.on.fetch_add(by, Ordering::Relaxed);
    }

    /// Makes this process's clock stand still for every connection from
    /// now on, as far as the links see it, so that no link's timer runs out
    /// unless the test moves it on.
    #[cfg(test)]
    pub(crate) fn stand_still(&self) {
        let _ = self.still.set(clock::monotonic());
    }
}

/// One TCP connection and its relay's clock, as the link code is
/// driven over them, and the bytes sent and received over it (R11).
/// What it sends goes to the socket as far as the socket takes it at once,
/// and the rest waits in [`Unsent`], sent before each wait for bytes, so a
/// hub monitor that reads nothing never holds the connection's thread.
pub(crate) struct Wire {
    stream: LinkStream,
    unsent: Unsent,
    /// Whether nothing waits in `unsent`, as the streams see it: they hand
    /// the link events only then.
    clear: Arc<AtomicBool>,
    /// Whether a send has failed: the socket refused bytes, or more would
    /// wait than the wire holds. Nothing more is handed to the socket
    /// then, so a receive still gives what had already arrived: a hub
    /// monitor's Close ahead of the failure (#1992).
    broken: bool,
    clock: LinkClock,
    pub(crate) sent: u64,
    pub(crate) received: u64,
}

impl Wire {
    /// `stream` on `clock`, holding at most `most` bytes it has not sent,
    /// and saying in `clear` whether it holds any: none yet.
    pub(crate) fn new(
        stream: LinkStream,
        most: u64,
        clear: Arc<AtomicBool>,
        clock: LinkClock,
    ) -> Self {
        let most = usize::try_from(most).unwrap_or(usize::MAX);
        clear.store(true, Ordering::Relaxed);
        Self {
            stream,
            unsent: Unsent::new(most),
            clear,
            broken: false,
            clock,
            sent: 0,
            received: 0,
        }
    }

    /// Once the link is over, what still waits goes out within
    /// [`FINISH`], so that a hub monitor still reading gets the relay's
    /// Close; to one that reads nothing, nothing more.
    pub(crate) fn finish(&mut self) {
        self.finish_on(clock::monotonic);
    }

    /// [`Wire::finish`] on the clock `now` reads: it hands the socket what
    /// waits until nothing does or `now` has moved [`FINISH`] on.
    fn finish_on(&mut self, mut now: impl FnMut() -> Duration) {
        let deadline = now() + FINISH;
        while !self.unsent.waiting().is_empty() && now() < deadline {
            if self.flush().is_err() {
                return;
            }
        }
    }

    /// Hands the socket everything that waits, however long it takes: a
    /// test's stand-in hub monitor, which reads nothing, still sends all it
    /// said before it lingers.
    #[cfg(test)]
    pub(crate) fn send_waiting(&mut self) {
        climon2_test_term::give_up::wait_for("the socket to take what waits", || {
            self.flush().unwrap();
            self.unsent.waiting().is_empty().then_some(())
        });
    }

    /// Hands the socket what waits, as far as it takes it at once.
    fn flush(&mut self) -> io::Result<()> {
        let stream = &mut self.stream;
        let flushed = self
            .unsent
            .send(|bytes| stream.write_some(bytes, WRITE_WAIT));
        let clear = self.unsent.waiting().is_empty();
        self.clear.store(clear, Ordering::Relaxed);
        self.broken |= flushed.is_err();
        flushed
    }

    /// While bytes wait for the socket, waits no longer than `wait` for
    /// it to take more or for bytes to arrive, and hands it what waits.
    /// Once the socket takes more and no bytes have arrived, the wait is
    /// over, `TimedOut` as a wait for bytes is, so the streams can give the
    /// link more.
    fn ready(&mut self, wait: Duration) -> io::Result<()> {
        if self.clear.load(Ordering::Relaxed) {
            return Ok(());
        }
        let readable = self.stream.wait_to_send_or_read(wait)?;
        self.flush()?;
        arrived(readable)
    }

    /// Hands the socket what waits, then waits as [`Wire::ready`] does.
    /// Once a send has failed the socket is handed nothing, and nothing
    /// is waited for to go.
    fn sending(&mut self, wait: Duration) -> io::Result<()> {
        if self.broken {
            return Ok(());
        }
        self.flush()?;
        self.ready(wait)
    }
}

/// A wait that ended with bytes `readable`, or, with none, because the
/// socket took more: `TimedOut`, as a wait for bytes that found none is.
fn arrived(readable: bool) -> io::Result<()> {
    if readable {
        return Ok(());
    }
    Err(io::Error::new(
        io::ErrorKind::TimedOut,
        "the socket took more",
    ))
}

/// How long one wait for bytes lasts when the link code would wait `wait`,
/// or as long as it likes: a [`TICK`] at most.
fn ticked(wait: Option<Duration>) -> Duration {
    wait.map_or(TICK, |wait| wait.min(TICK))
}

impl Carrier for Wire {
    fn now(&mut self) -> Time {
        self.clock.now()
    }

    fn send(&mut self, bytes: &[u8]) -> io::Result<()> {
        let held = self.unsent.hold(bytes);
        self.broken |= held.is_err();
        held?;
        self.sent += bytes.len() as u64;
        self.flush()
    }

    fn receive(&mut self, buffer: &mut [u8], wait: Option<Duration>) -> io::Result<usize> {
        let wait = ticked(wait);
        self.sending(wait)?;
        let received = self.stream.read(buffer, wait)?;
        self.received += received as u64;
        Ok(received)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use climon2_platform::link_socket;

    const WAIT: Duration = Duration::from_secs(10);
    /// A wait far longer than a test runs: a wire asked to wait it waits
    /// a tick at most ([`ticked`]).
    const LONG: Duration = Duration::from_secs(3600);
    /// More than a socket here takes while its peer reads nothing, or
    /// after the peer reads a megabyte. The limit on unsent bytes bounds
    /// only what the sending side holds; macOS grows the peer's receive
    /// buffer as bytes arrive, read or not, up to
    /// `net.inet.tcp.autorcvbufmax` (4 MiB by default), and once took all
    /// of a 1 MiB send at once (#1091, #1124).
    const PAST_THE_SOCKET: usize = 8 << 20;

    /// The streams' instant is the links' clock: standing still with it,
    /// and moved on by exactly what moves it, from where it stands past
    /// this process's first reading.
    #[test]
    fn the_streams_instant_is_the_links_clock() {
        let clock = LinkClock::default();
        clock.stand_still();
        let stood = clock.instant();
        assert_eq!(clock.instant(), stood);
        clock.move_on(Duration::from_millis(1499));
        assert_eq!(clock.instant() - stood, Duration::from_millis(1499));
    }

    /// A wire over one end of a loopback connection whose socket keeps
    /// 16 KiB unsent, and the other end, which reads only when told.
    fn wired() -> (Wire, LinkStream, Arc<AtomicBool>) {
        let listener = link_socket::listen("127.0.0.1:0".parse().unwrap()).unwrap();
        let address = listener.local_address().unwrap();
        let peer = link_socket::dial(address, WAIT).unwrap();
        let stream = listener.accept(WAIT).unwrap();
        stream.limit_unsent(16_384).unwrap();
        let clear = Arc::default();
        let wire = Wire::new(stream, u64::MAX, Arc::clone(&clear), LinkClock::default());
        (wire, peer, clear)
    }

    /// Sends on `wire` a little at a time until its socket takes no more
    /// at once, so that bytes wait however much room the socket has, and
    /// gives how many it sent.
    fn filled(wire: &mut Wire, clear: &AtomicBool) -> usize {
        let some = vec![b'x'; 64 << 10];
        let mut sent = 0;
        while clear.load(Ordering::Relaxed) {
            assert!(sent < PAST_THE_SOCKET, "the socket took {sent} bytes");
            wire.send(&some).unwrap();
            sent += some.len();
        }
        sent
    }

    fn timed_out(received: io::Result<usize>) -> bool {
        received.is_err_and(|error| error.kind() == io::ErrorKind::TimedOut)
    }

    /// What the socket does not take waits on the wire, which says so; a
    /// wait for bytes then ends as soon as the socket takes more, and once
    /// it has taken everything the wire is clear again. Bytes that arrive
    /// meanwhile are read.
    #[test]
    fn a_wire_holds_what_its_socket_does_not_take_and_says_so() {
        let (mut wire, mut peer, clear) = wired();
        let mut buffer = [0; 64];
        wire.send(b"hello").unwrap();
        assert!(clear.load(Ordering::Relaxed));
        assert_eq!(peer.read(&mut buffer, WAIT).unwrap(), 5);
        wire.send(&vec![b'x'; PAST_THE_SOCKET]).unwrap();
        assert!(!clear.load(Ordering::Relaxed), "the socket took it all");
        assert_eq!(wire.sent, 5 + PAST_THE_SOCKET as u64);
        assert!(timed_out(wire.receive(&mut buffer, Some(LONG))));
        assert!(!clear.load(Ordering::Relaxed));
        let mut drained = vec![0; 1 << 20];
        let waiting = wire.unsent.waiting().len();
        let mut taken = peer.read(&mut drained, WAIT).unwrap();
        // Two waits of a tick at most, however long its caller would wait.
        assert!(timed_out(wire.receive(&mut buffer, Some(LONG))));
        assert!(
            wire.unsent.waiting().len() < waiting,
            "the socket took more"
        );
        assert!(!clear.load(Ordering::Relaxed), "8 MiB do not go at once");

        peer.write_all(b"hi").unwrap();
        let read = climon2_test_term::give_up::wait_for("the peer's bytes", || {
            wire.receive(&mut buffer, Some(WAIT)).ok()
        });
        assert_eq!((read, wire.received), (2, 2));

        while !clear.load(Ordering::Relaxed) {
            taken += peer.read(&mut drained, WAIT).unwrap();
            let _ = wire.receive(&mut buffer, Some(Duration::from_millis(1)));
        }
        assert!(taken > 0);
    }

    /// A wire whose bytes wait for the socket stops waiting as soon as the
    /// socket takes more, and says so: at its deadline the error would be
    /// the socket's own.
    #[test]
    fn a_waiting_wire_stops_waiting_once_its_socket_takes_more() {
        let (mut wire, mut peer, clear) = wired();
        filled(&mut wire, &clear);
        let reader = std::thread::spawn(move || {
            let mut drained = vec![0; 1 << 20];
            peer.read(&mut drained, WAIT).unwrap();
            peer
        });
        let error = wire.ready(WAIT).unwrap_err();
        assert_eq!(error.to_string(), "the socket took more");
        drop(reader.join().unwrap());
    }

    /// One wait for bytes lasts a tick, or less when the link code would
    /// wait less: never what a caller that waits longer asks.
    #[test]
    fn a_wait_for_bytes_lasts_a_tick_at_most() {
        let short = Duration::from_millis(1);
        assert_eq!(ticked(None), TICK);
        assert_eq!(ticked(Some(LONG)), TICK);
        assert_eq!(ticked(Some(TICK)), TICK);
        assert_eq!(ticked(Some(short)), short);
    }

    /// A clear wire waits for bytes and, with none, says the wait timed
    /// out, holding nothing.
    #[test]
    fn a_clear_wire_times_out_with_no_bytes() {
        let (mut wire, _peer, clear) = wired();
        assert!(clear.load(Ordering::Relaxed), "a new wire holds nothing");
        let mut buffer = [0; 64];
        assert!(timed_out(wire.receive(&mut buffer, None)));
        assert!(clear.load(Ordering::Relaxed));
    }

    /// Once the link is over, a hub monitor that reads nothing is given
    /// up on once the clock has moved `FINISH` on, what waits unsent: here
    /// a clock that each reading moves a tenth of it, read once as the
    /// finish begins and once before each try until the last.
    #[test]
    fn a_finished_wire_gives_up_on_a_peer_that_reads_nothing() {
        let (mut wire, _peer, clear) = wired();
        wire.send(&vec![b'x'; PAST_THE_SOCKET]).unwrap();
        let mut readings = 0_u32;
        wire.finish_on(|| {
            readings += 1;
            FINISH / 10 * (readings - 1)
        });
        assert_eq!(readings, 11, "the begin, nine tries, the give-up");
        assert!(!clear.load(Ordering::Relaxed));
    }

    /// Once the link is over, what still waits goes to a hub monitor that
    /// reads it.
    #[test]
    fn a_finished_wire_sends_what_waits_to_a_reader() {
        let (mut wire, mut peer, clear) = wired();
        let sent = filled(&mut wire, &clear);
        let reader = std::thread::spawn(move || {
            let mut drained = vec![0; 1 << 20];
            let mut taken = 0;
            while taken < sent {
                taken += peer.read(&mut drained, WAIT).unwrap();
            }
            taken
        });
        // On a clock that stands still, so no slow reader is given up on.
        wire.finish_on(|| Duration::ZERO);
        assert!(clear.load(Ordering::Relaxed));
        assert_eq!(reader.join().unwrap(), sent);
    }

    /// #1992: once a send has failed, a receive hands the socket nothing
    /// and still gives what the hub monitor had sent. Here more would wait
    /// than the wire holds; what waited before still waits.
    #[test]
    fn a_wire_whose_send_failed_still_reads_and_sends_nothing_more() {
        let (mut wire, mut peer, clear) = wired();
        let sent = filled(&mut wire, &clear);
        let waiting = wire.unsent.waiting().len();
        wire.unsent = Unsent::new(waiting);
        wire.unsent.hold(&vec![b'x'; waiting]).unwrap();
        assert!(wire.send(b"one more").is_err());
        assert_eq!(wire.sent, sent as u64, "a refused send is not counted");

        // The hub monitor reads, so the socket would take more.
        let mut drained = vec![0; 1 << 20];
        assert!(peer.read(&mut drained, WAIT).unwrap() > 0);
        peer.write_all(b"bye").unwrap();
        let mut buffer = [0; 64];
        let read = climon2_test_term::give_up::wait_for("the peer's bytes", || {
            wire.receive(&mut buffer, Some(Duration::ZERO)).ok()
        });
        assert_eq!((read, &buffer[..3]), (3, &b"bye"[..]));
        assert_eq!(wire.unsent.waiting().len(), waiting, "nothing more went");
    }

    /// A socket that refuses bytes fails the send, and the wire then hands
    /// it nothing more: a receive is the socket's own answer, never the
    /// failure of another send.
    #[test]
    fn a_wire_whose_socket_refused_bytes_hands_it_nothing_more() {
        let (mut wire, peer, _clear) = wired();
        drop(peer);
        climon2_test_term::give_up::wait_for("the socket to refuse bytes", || {
            wire.send(b"x").is_err().then_some(())
        });
        assert!(wire.broken);
        wire.unsent = Unsent::new(usize::MAX);
        wire.unsent.hold(b"more").unwrap();
        let _ = wire.receive(&mut [0; 8], Some(Duration::ZERO));
        assert_eq!(wire.unsent.waiting(), b"more");
    }

    /// A wire that holds nothing and whose sends go is not broken.
    #[test]
    fn a_wire_whose_sends_go_is_not_broken() {
        let (mut wire, mut peer, _clear) = wired();
        wire.send(b"hello").unwrap();
        assert_eq!(peer.read(&mut [0; 8], WAIT).unwrap(), 5);
        assert!(timed_out(wire.receive(&mut [0; 8], Some(Duration::ZERO))));
        assert!(!wire.broken);
    }
}
