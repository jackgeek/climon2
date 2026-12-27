//! The socket seam for monitor links (ADR 0003): one TCP connection per
//! link, which the relay listens for and the hub monitor dials. What crosses
//! it is the link code's business; this seam only moves bytes and keeps the
//! deadlines.
//!
//! - [`listen`] binds a [`LinkListener`], whose `accept` waits no longer
//!   than its deadline for a connection.
//! - [`dial`] connects a [`LinkStream`] within its deadline, and
//!   [`dial_named`] does the same for an address its user typed.
//! - [`LinkStream::read`] waits no longer than its deadline for bytes, and
//!   [`LinkStream::write_some`] no longer than its deadline to send them.
//! - [`LinkStream::limit_unsent`] keeps the system's buffer of written but
//!   unsent bytes short (`TCP_NOTSENT_LOWAT`), and one write no longer
//!   than the limit, and [`LinkStream::wait_to_send_or_read`] waits until
//!   the stream can take more or has bytes. Windows has no
//!   `TCP_NOTSENT_LOWAT` and takes a whole write while its buffer has any
//!   room, so there the short writes alone keep it short (#548).
//! - [`firewall_may_block`] says whether the system's own firewall may
//!   block a listener on an address, which only Windows' may, and never on
//!   loopback.
//!
//! Every expired deadline is a `TimedOut` error. A zero deadline is refused
//! as `InvalidInput` by `dial`; a `read` with one takes what has already
//! arrived and waits for nothing.
//!
//! What a connection had received when it is reset is still read on Linux
//! and macOS, and discarded by Windows, where every later read is the
//! reset's error (#1992).
//!
//! The deadline rules are shared, and are what a caller sees on every
//! platform. Two Windows facts shape them, and no caller sees either:
//!
//! - A blocking receive or send that times out leaves a Windows socket in
//!   no known state: a later receive on a healthy link failed with error
//!   997 (#718), and a timed-out send may have sent some of its bytes
//!   (#548). So no read or write here blocks with a timeout: each waits for
//!   the socket to be ready, then reads or writes without blocking.
//! - A Windows timeout can fire about 8 ms before the time it was given. So
//!   a wait that ends early is waited out to its deadline, by `waiting::wait`
//!   for every wait on a socket, and here, on the monotonic clock
//!   (`clock.rs`), for a dial and a read: none is given up on sooner than it
//!   says.
//!
//! Binding a listener, watching a socket, limiting unsent bytes and reading
//! whether a handed socket listens are each platform's: on Unix
//! (`link_socket.unix.rs`) with Linux's and macOS's own option numbers and
//! listening checks (`link_socket.linux.rs`, `link_socket.macos.rs`); on
//! Windows (`link_socket.windows.rs`) the listener claims its port with
//! `SO_EXCLUSIVEADDRUSE` before it binds (ADR 0013), sockets are watched
//! through `WSAPoll`, and unsent bytes are left as Windows buffers them.

use crate::waiting::{self, Interest};
use std::{
    io::{self, Read, Write},
    net::{SocketAddr, TcpListener, TcpStream, ToSocketAddrs},
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
    time::Duration,
};

/// A bound, listening TCP socket.
#[derive(Debug)]
pub struct LinkListener(TcpListener);

/// One end of a connected TCP stream, the most one write gives it, and
/// whether it has written anything.
#[derive(Debug)]
pub struct LinkStream(TcpStream, AtomicUsize, AtomicBool);

/// How long a dropped stream that has written waits for its peer to end
/// too (#549).
const LINGER: Duration = Duration::from_millis(250);

/// A dropped stream that has written ends its side first, so what it wrote
/// goes out ahead of its end, then reads and discards what its peer still
/// sends until the peer ends too or [`LINGER`] passes. A socket closed with
/// bytes it never read is reset (always on Windows, and on Linux too), and
/// the peer then loses what it had not read yet, such as a link's Close
/// (#549). A stream that never wrote has nothing to deliver, and closes at
/// once: a relay turning a connection away waits for nothing (SEC-05).
impl Drop for LinkStream {
    fn drop(&mut self) {
        self.close(crate::clock::monotonic);
    }
}

impl LinkStream {
    /// Ends a stream that has written as [`Drop`] says, with `now` the
    /// time; a stream that never wrote, or was closed already, is left as
    /// it is.
    fn close(&mut self, now: impl Fn() -> Duration) {
        let wrote = self.2.swap(false, Ordering::Relaxed);
        if !wrote || self.0.shutdown(std::net::Shutdown::Write).is_err() {
            return;
        }
        discard(&mut self.0, now() + LINGER, now);
    }
}

/// Reads and discards what `stream`'s peer sends until the peer ends, the
/// stream fails or `now` reads `end`.
fn discard(stream: &mut TcpStream, end: Duration, now: impl Fn() -> Duration) {
    // Spelled `0u8`: what is read is never looked at, so any first value
    // would do, an equivalent mutant.
    let mut discarded = [0u8; 4096];
    let remaining = || end.checked_sub(now());
    while let Some(left) = remaining().filter(|left| !left.is_zero()) {
        let read = stream
            .set_read_timeout(Some(left))
            .and_then(|()| stream.read(&mut discarded));
        if !goes_on(&read) {
            return;
        }
    }
}

/// Whether discarding goes on after a read that gave `read`: it read
/// bytes, or its timeout fired. Windows can fire a read timeout a little
/// before the time it was given, so a timeout goes back to the deadline,
/// which decides; the peer's end or any other error ends it.
fn goes_on(read: &io::Result<usize>) -> bool {
    match read {
        Ok(count) => *count > 0,
        Err(error) => matches!(
            error.kind(),
            io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
        ),
    }
}

impl From<TcpStream> for LinkStream {
    /// A stream whose writes are as long as they are given.
    fn from(stream: TcpStream) -> Self {
        Self(stream, AtomicUsize::new(usize::MAX), AtomicBool::new(false))
    }
}

/// A listener bound to `address` as every listener of climon2 is: on
/// Windows holding its port exclusively.
pub(crate) fn bind(address: SocketAddr) -> io::Result<TcpListener> {
    os::bind(address)
}

/// Listens on `address`. Port 0 takes any free port, which
/// [`LinkListener::local_address`] then reports.
pub fn listen(address: SocketAddr) -> io::Result<LinkListener> {
    let listener = bind(address)?;
    // A connection that is reset, or taken by another caller, between
    // becoming ready and being accepted must not leave `accept` waiting
    // past its deadline.
    listener.set_nonblocking(true)?;
    Ok(LinkListener(listener))
}

/// Whether a firewall that comes with the system may block a listener on
/// `address` by default, so the relay's screen warns of it. climon2
/// changes no firewall rule. On macOS and Linux none climon2 knows of
/// does; on Windows, Windows Defender Firewall may, but never on loopback
/// (ADR 0013, decision 8; WLNK-05).
pub fn firewall_may_block(address: SocketAddr) -> bool {
    os::firewall_may_block(address)
}

/// Connects to `address`, giving up with `TimedOut` when no answer comes
/// within `deadline`.
pub fn dial(address: SocketAddr, deadline: Duration) -> io::Result<LinkStream> {
    whole(crate::clock::monotonic, deadline, |left| {
        TcpStream::connect_timeout(&address, left)
    })
    .map(LinkStream::from)
}

/// Connects to `address` as its user typed it: a host name or an IP literal,
/// then a colon and a port, such as `buildbox:7222` or `[::1]:7222`. The
/// name is resolved now, and each address it resolves to is tried in turn,
/// each within `deadline`. An address without a host or a port is
/// `InvalidInput`; otherwise the last attempt's error is returned.
pub fn dial_named(address: &str, deadline: Duration) -> io::Result<LinkStream> {
    let (host, port) = host_and_port(address)?;
    let candidates = (host, port).to_socket_addrs()?;
    first_dialled(candidates, deadline, host)
}

/// The first of `candidates`, the addresses `host` resolved to, that
/// connects within `deadline`; otherwise the last one's error.
fn first_dialled(
    candidates: impl Iterator<Item = SocketAddr>,
    deadline: Duration,
    host: &str,
) -> io::Result<LinkStream> {
    let mut failure = io::Error::new(
        io::ErrorKind::NotFound,
        format!("{host} resolves to no address"),
    );
    for candidate in candidates {
        match dial(candidate, deadline) {
            Ok(stream) => return Ok(stream),
            Err(error) => failure = error,
        }
    }
    Err(failure)
}

/// The host and the port of a typed address; an IPv6 literal may be
/// bracketed.
fn host_and_port(address: &str) -> io::Result<(&str, u16)> {
    let invalid = || {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{address:?} is not a host and a port"),
        )
    };
    let (host, port) = address.rsplit_once(':').ok_or_else(invalid)?;
    let host = host
        .strip_prefix('[')
        .and_then(|host| host.strip_suffix(']'))
        .unwrap_or(host);
    let port = port.parse().map_err(|_| invalid())?;
    match host.is_empty() {
        true => Err(invalid()),
        false => Ok((host, port)),
    }
}

impl LinkListener {
    /// The address this listener is bound to.
    pub fn local_address(&self) -> io::Result<SocketAddr> {
        self.0.local_addr()
    }

    /// The next connection made to this listener, in the order they were
    /// made, or `TimedOut` when none arrives within `deadline`.
    pub fn accept(&self, deadline: Duration) -> io::Result<LinkStream> {
        Self::accept_any(std::slice::from_ref(self), deadline)
    }

    /// The next connection made to any of `listeners`, each listener's in
    /// the order they were made, or `TimedOut` when none arrives within
    /// `deadline`: one wait for every address a relay listens on.
    pub fn accept_any(listeners: &[Self], deadline: Duration) -> io::Result<LinkStream> {
        let mut watches: Vec<_> = listeners
            .iter()
            .map(|listener| os::watch(&listener.0, Interest::Read))
            .collect();
        if waiting::wait(&mut watches, deadline)? == 0 {
            return Err(expired(io::ErrorKind::TimedOut.into()));
        }
        let ready = watches.iter().position(|watch| watch.ready());
        drop(watches);
        let ready = ready.ok_or_else(|| expired(io::ErrorKind::TimedOut.into()))?;
        listeners[ready].accepted()
    }

    /// The connection waiting on this listener.
    fn accepted(&self) -> io::Result<LinkStream> {
        let (stream, _) = self.0.accept().map_err(expired)?;
        // Some systems hand an accepted socket its listener's non-blocking
        // mode; a stream waits for its deadlines.
        stream.set_nonblocking(false)?;
        Ok(LinkStream::from(stream))
    }
}

/// A listener can be handed to the relay that takes this one's place
/// (`handover.rs`, #509; on Windows `handover.windows.rs`, #551): it stays
/// bound for as long as any process keeps it open. A handed socket is named
/// in an error by its descriptor on Unix and by its handle on Windows.
impl LinkListener {
    /// The listening socket, which stays bound for as long as it stays
    /// open, in this process or in one it is handed to.
    pub(crate) fn into_socket(self) -> TcpListener {
        self.0
    }

    /// The listener that `socket` is: one that is bound and listens
    /// already, as it stands.
    pub(crate) fn of_socket(socket: TcpListener) -> Self {
        Self(socket)
    }

    /// Whether `socket`, a socket this process was handed, is a bound,
    /// listening TCP socket. Nothing about it is changed.
    pub(crate) fn check_handed(socket: &TcpListener) -> io::Result<()> {
        if socket.local_addr().is_err() || !os::listening(socket)? {
            return Err(io::Error::other(format!(
                "{} is not a listening TCP socket",
                os::named(socket)
            )));
        }
        Ok(())
    }

    /// The listener `socket` is, once it has passed [`Self::check_handed`].
    pub(crate) fn from_handed(socket: TcpListener) -> io::Result<Self> {
        socket.set_nonblocking(true)?;
        Ok(Self(socket))
    }
}

impl LinkStream {
    /// The address of the other end.
    pub fn peer_address(&self) -> io::Result<SocketAddr> {
        self.0.peer_addr()
    }

    /// Reads what has arrived, up to the buffer's length, waiting no longer
    /// than `deadline` for the first byte. `Ok(0)` is the end of the stream;
    /// `TimedOut` leaves the stream usable.
    ///
    /// It waits for bytes, then reads without blocking: a blocking receive
    /// that times out leaves a Windows socket in no known state, and a
    /// later receive on a healthy link failed there with error 997 (#718).
    pub fn read(&mut self, buffer: &mut [u8], deadline: Duration) -> io::Result<usize> {
        whole(crate::clock::monotonic, deadline, |left| {
            let mut watches = [os::watch(&self.0, Interest::Read)];
            if waiting::wait(&mut watches, left)? == 0 {
                return Err(expired(io::ErrorKind::TimedOut.into()));
            }
            self.read_now(buffer)
        })
    }

    /// Reads what has arrived now, without waiting, and leaves the stream
    /// waiting for its deadlines again. Bytes that another reader took
    /// first are an expired wait.
    fn read_now(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.0.set_nonblocking(true)?;
        let read = self.0.read(buffer);
        self.0.set_nonblocking(false)?;
        read.map_err(expired)
    }

    /// Sends all of `bytes`, waiting for the other end to take them.
    pub fn write_all(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.2.store(true, Ordering::Relaxed);
        self.0.write_all(bytes)
    }

    /// Keeps at most about `bytes` written but not yet sent in the
    /// system's buffer (`TCP_NOTSENT_LOWAT`). It limits nothing in flight,
    /// so a fast peer is not slowed; to a slow one, what the system does
    /// not take waits with the caller, who may still reorder or drop it.
    pub fn limit_unsent(&self, bytes: u32) -> io::Result<()> {
        let most = usize::try_from(bytes).unwrap_or(usize::MAX);
        self.1.store(most, Ordering::Relaxed);
        os::limit_unsent(&self.0, bytes)
    }

    /// Waits no longer than `deadline` until bytes have arrived or the
    /// connection can take more, and says whether bytes have arrived. With
    /// neither, the wait is `TimedOut`.
    pub fn wait_to_send_or_read(&self, deadline: Duration) -> io::Result<bool> {
        let mut watches = [os::watch(&self.0, Interest::ReadWrite)];
        if waiting::wait(&mut watches, deadline)? == 0 {
            return Err(expired(io::ErrorKind::TimedOut.into()));
        }
        Ok(watches[0].readable())
    }

    /// Sends what of `bytes` the connection takes within `deadline`, and
    /// gives how many it took: none when the other end has stopped taking
    /// any, so a caller is never held up by a peer that reads nothing.
    /// Every other failure is an error. It waits for room, then writes
    /// without blocking, so the count is exact: a blocking send that times
    /// out leaves a Windows socket in no known state, some of its bytes sent
    /// (#548).
    pub fn write_some(&mut self, bytes: &[u8], deadline: Duration) -> io::Result<usize> {
        let mut watches = [os::watch(&self.0, Interest::Write)];
        if waiting::wait(&mut watches, deadline)? == 0 {
            return Ok(0);
        }
        self.write_now(bytes)
    }

    /// Sends what of `bytes`, up to the most one write gives, the
    /// connection takes now, without waiting, and leaves the stream
    /// waiting for its deadlines again.
    fn write_now(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let most = bytes.len().min(self.1.load(Ordering::Relaxed));
        self.0.set_nonblocking(true)?;
        self.2.store(true, Ordering::Relaxed);
        let written = self.0.write(&bytes[..most]);
        self.0.set_nonblocking(false)?;
        taken(written)
    }
}

/// How many bytes a write that does not wait took: none when the
/// connection had no room after all.
fn taken(written: io::Result<usize>) -> io::Result<usize> {
    match written {
        Err(error) if error.kind() == io::ErrorKind::WouldBlock => Ok(0),
        written => written,
    }
}

/// Runs `attempt` with what is left of `deadline`, as `now` reads the
/// time, until it does anything but time out, or the whole deadline has
/// passed. A system's timer can end a socket's wait up to a tick early, as
/// Windows' does by about 8 ms, and a deadline is never given up on sooner
/// than it says.
fn whole<T>(
    now: impl Fn() -> Duration,
    deadline: Duration,
    mut attempt: impl FnMut(Duration) -> io::Result<T>,
) -> io::Result<T> {
    let end = now() + deadline;
    let mut left = deadline;
    loop {
        match attempt(left) {
            Err(error) if error.kind() == io::ErrorKind::TimedOut => {
                left = end
                    .checked_sub(now())
                    .filter(|rest| !rest.is_zero())
                    .ok_or(error)?;
            }
            outcome => return outcome,
        }
    }
}

/// An expired wait as every platform's caller sees it: systems report one
/// as `WouldBlock` or as `TimedOut`.
fn expired(error: io::Error) -> io::Error {
    match error.kind() {
        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut => {
            io::Error::new(io::ErrorKind::TimedOut, "socket deadline expired")
        }
        _ => error,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        cell::{Cell, RefCell},
        collections::VecDeque,
    };

    fn timed_out() -> io::Error {
        io::ErrorKind::TimedOut.into()
    }

    fn millis(millis: u64) -> Duration {
        Duration::from_millis(millis)
    }

    /// A clock the test moves: it reads `readings` in turn, then reads as
    /// late as a clock can, which ends every deadline.
    struct Moved {
        readings: RefCell<VecDeque<Duration>>,
        read: Cell<usize>,
    }

    impl Moved {
        fn reading(readings: impl IntoIterator<Item = Duration>) -> Self {
            Self {
                readings: RefCell::new(readings.into_iter().collect()),
                read: Cell::new(0),
            }
        }

        fn now(&self) -> Duration {
            self.read.set(self.read.get() + 1);
            self.readings
                .borrow_mut()
                .pop_front()
                .unwrap_or(Duration::MAX)
        }

        /// How many times it was read.
        fn read(&self) -> usize {
            self.read.get()
        }
    }

    /// A clock the attempts of a wait move, each by `step`, as if each
    /// waited that long.
    struct Stepped(Cell<Duration>);

    impl Stepped {
        fn now(&self) -> Duration {
            self.0.get()
        }

        fn pass(&self, step: Duration) {
            self.0.set(self.0.get() + step);
        }
    }

    /// Windows can end a wait about 8 ms early: what is left of the
    /// deadline is waited for again, each time no longer than what is left,
    /// until the clock reaches the deadline, and never with nothing left.
    #[test]
    fn a_wait_that_ends_early_waits_out_the_rest_of_its_deadline() {
        let clock = Stepped(Cell::new(millis(1000)));
        let given = RefCell::new(Vec::new());

        let outcome = whole(
            || clock.now(),
            millis(60),
            |left| -> io::Result<()> {
                given.borrow_mut().push(left);
                clock.pass(left.min(millis(25)));
                Err(timed_out())
            },
        );

        assert_eq!(outcome.unwrap_err().kind(), io::ErrorKind::TimedOut);
        assert_eq!(given.into_inner(), [millis(60), millis(35), millis(10)]);
        assert_eq!(clock.now(), millis(1060));
    }

    /// A wait that ends exactly at its deadline has nothing left to wait.
    #[test]
    fn a_wait_that_reaches_its_deadline_is_not_tried_again() {
        let clock = Stepped(Cell::new(Duration::ZERO));
        let given = RefCell::new(Vec::new());

        let outcome = whole(
            || clock.now(),
            millis(60),
            |left| -> io::Result<()> {
                given.borrow_mut().push(left);
                clock.pass(millis(30));
                Err(timed_out())
            },
        );

        assert_eq!(outcome.unwrap_err().kind(), io::ErrorKind::TimedOut);
        assert_eq!(given.into_inner(), [millis(60), millis(30)]);
    }

    #[test]
    fn anything_but_a_timeout_ends_the_wait_at_once() {
        let clock = Moved::reading([Duration::ZERO; 2]);
        let attempts = RefCell::new(0);
        let refused = whole(
            || clock.now(),
            Duration::from_secs(5),
            |_| -> io::Result<()> {
                *attempts.borrow_mut() += 1;
                Err(io::ErrorKind::ConnectionRefused.into())
            },
        );
        assert_eq!(
            refused.unwrap_err().kind(),
            io::ErrorKind::ConnectionRefused
        );
        assert_eq!(attempts.into_inner(), 1);

        assert_eq!(
            whole(|| clock.now(), Duration::from_secs(5), |_| Ok(7)).unwrap(),
            7
        );
    }

    /// A stream on loopback, and its peer as a plain socket.
    fn with_peer() -> (LinkStream, TcpStream) {
        let listener = listen(SocketAddr::from(([127, 0, 0, 1], 0))).unwrap();
        let peer = TcpStream::connect(listener.local_address().unwrap()).unwrap();
        (listener.accept(Duration::from_secs(10)).unwrap(), peer)
    }

    /// What a stream reads, without waiting, once its peer has written
    /// `bye` and closed the connection and a send of its own has failed
    /// (#1992): the peer's system answers the first send it cannot deliver
    /// with a reset, and a send after that fails.
    pub(super) fn read_after_a_failed_send() -> io::Result<Vec<u8>> {
        use std::io::Write;
        let (mut stream, mut peer) = with_peer();
        peer.write_all(b"bye").unwrap();
        drop(peer);
        // No send can go on succeeding: the peer is gone.
        while stream.write_all(b"x").is_ok() {}
        let mut buffer = [0; 8];
        let read = stream.read(&mut buffer, Duration::ZERO)?;
        Ok(buffer[..read].to_vec())
    }

    /// A read with no time to wait takes what has arrived, and with
    /// nothing arrived is an expired wait at once.
    #[test]
    fn a_read_with_no_wait_takes_what_has_arrived() {
        use std::io::Write;
        let (mut stream, mut peer) = with_peer();
        let mut buffer = [0; 8];
        let nothing = stream.read(&mut buffer, Duration::ZERO).unwrap_err();
        assert_eq!(nothing.kind(), io::ErrorKind::TimedOut);
        peer.write_all(b"bye").unwrap();
        // It has arrived once a read that waits has seen it.
        let mut watches = [os::watch(&stream.0, Interest::Read)];
        assert_eq!(
            waiting::wait(&mut watches, Duration::from_secs(60)).unwrap(),
            1
        );
        assert_eq!(stream.read(&mut buffer, Duration::ZERO).unwrap(), 3);
        assert_eq!(&buffer[..3], b"bye");
    }

    /// #718: a read's deadline is a wait for bytes, never a receive timeout
    /// on the socket. A blocking receive that times out leaves a Windows
    /// socket in no known state, and a later receive on a healthy link
    /// failed there with error 997.
    #[test]
    fn a_read_that_times_out_arms_no_receive_timeout() {
        let (mut stream, _peer) = with_peer();
        let error = stream
            .read(&mut [0; 8], Duration::from_millis(10))
            .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        assert_eq!(stream.0.read_timeout().unwrap(), None);
    }

    /// Nothing has arrived, so a read that does not wait has expired at
    /// once: one that waited would never return.
    #[test]
    fn reading_now_what_has_not_arrived_is_an_expired_wait() {
        let (mut stream, _peer) = with_peer();
        let error = stream.read_now(&mut [0; 8]).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
    }

    /// Fills the connection to a peer that reads nothing, and gives how
    /// many bytes it took: first until none is taken within a wait, as what
    /// is in flight settles, then until a write takes nothing.
    fn fill(stream: &mut LinkStream) -> usize {
        let filler = vec![0; 1 << 16];
        let mut filled = 0;
        loop {
            let took = stream
                .write_some(&filler, Duration::from_millis(10))
                .unwrap();
            let took = took + stream.write_now(&filler).unwrap();
            if took == 0 {
                return filled;
            }
            filled += took;
        }
    }

    /// With the connection full, `write_all` goes through once the peer
    /// reads; a stream that no longer waits would refuse those bytes.
    fn writes_whole_once_the_peer_reads(
        mut stream: LinkStream,
        mut peer: TcpStream,
        filled: usize,
    ) {
        use std::io::Read;
        let (go, started) = std::sync::mpsc::channel();
        let reading = std::thread::spawn(move || {
            started.recv().unwrap();
            let mut all = Vec::new();
            peer.read_to_end(&mut all).unwrap();
            all.len()
        });
        go.send(()).unwrap();
        stream
            .write_all(b"tail")
            .expect("a full connection is waited for");
        drop(stream);
        assert_eq!(reading.join().unwrap(), filled + 4);
    }

    /// After a read the stream waits again for what it writes whole.
    #[test]
    fn a_read_leaves_the_stream_waiting_for_what_it_writes_whole() {
        let (mut stream, mut peer) = with_peer();
        peer.write_all(b"x").unwrap();
        let filled = fill(&mut stream);
        let read = stream.read(&mut [0; 8], Duration::from_secs(300));
        assert_eq!(read.unwrap(), 1);
        writes_whole_once_the_peer_reads(stream, peer, filled);
    }

    /// After a write that does not wait, the stream waits again too.
    #[test]
    fn a_write_that_does_not_wait_leaves_the_stream_waiting_for_what_it_writes_whole() {
        let (mut stream, peer) = with_peer();
        let filled = fill(&mut stream);
        writes_whole_once_the_peer_reads(stream, peer, filled);
    }

    /// The clock a stream's close reads: when it closes, one moment before
    /// its linger ends, and as the linger ends.
    fn lingering() -> Moved {
        Moved::reading([Duration::ZERO, LINGER - millis(1), LINGER])
    }

    /// A stream that wrote only what the connection took at once has
    /// written, and waits out [`LINGER`] for a silent peer as any other.
    #[test]
    fn a_closed_stream_that_wrote_some_waits_for_a_silent_peer() {
        let (mut closing, _peer) = with_peer();
        assert_eq!(closing.write_some(b"goodbye", LINGER).unwrap(), 7);
        let clock = lingering();
        closing.close(|| clock.now());
        assert_eq!(clock.read(), 3);
    }

    /// A closed stream that has written waits out [`LINGER`] for a peer
    /// that neither sends nor ends, and only once.
    #[test]
    fn a_closed_stream_that_wrote_waits_for_a_silent_peer() {
        let (mut closing, _peer) = with_peer();
        closing.write_all(b"goodbye").unwrap();
        let clock = lingering();
        closing.close(|| clock.now());
        assert_eq!(clock.read(), 3);
        closing.close(|| clock.now());
        assert_eq!(clock.read(), 3);
    }

    /// A peer that is still sending when the stream closes still gets the
    /// stream's last words: the stream waits for the peer to end too,
    /// reading what it sends meanwhile, so nothing it sends resets the
    /// connection (#549). The peer talks after the stream's last words and
    /// before the close; whether some of it is still on its way as the
    /// close starts is up to the scheduler. It reads the last words only
    /// once it is done talking, so a reset would lose them. The clock the
    /// close reads stands still, so [`LINGER`] never passes, however long
    /// the scheduler keeps the peer waiting (#2603).
    #[test]
    fn a_stream_closed_while_its_peer_sends_still_delivers_what_it_sent() {
        use std::io::Read;
        let (mut closing, mut peer) = with_peer();
        closing.write_all(b"goodbye").unwrap();
        let (talking, talks) = std::sync::mpsc::channel();
        let sender = std::thread::spawn(move || {
            for said in 0..16 {
                peer.write_all(b"still talking").expect("the peer talks");
                if said == 0 {
                    talking.send(()).expect("the test listens");
                }
                std::thread::yield_now();
            }
            let mut words = [0; 7];
            peer.read_exact(&mut words).expect("the last words arrive");
            words
        });
        talks.recv().expect("the peer talks");
        closing.close(|| Duration::ZERO);
        assert_eq!(&sender.join().unwrap(), b"goodbye");
    }

    /// A stream that never wrote has nothing to deliver, and closes without
    /// waiting for anything, however its peer behaves: a relay turning a
    /// connection away waits for nothing (SEC-05).
    #[test]
    fn a_stream_that_never_wrote_closes_at_once() {
        let (mut closing, _peer) = with_peer();
        let clock = lingering();
        closing.close(|| clock.now());
        assert_eq!(clock.read(), 0);
    }

    /// Discarding goes on while the peer still sends, and while it is
    /// silent, until the time is up.
    #[test]
    fn discarding_goes_on_while_the_peer_sends_until_its_time_is_up() {
        let (mut stream, mut peer) = with_peer();
        peer.write_all(b"still talking").unwrap();
        let clock = Moved::reading([Duration::ZERO, millis(299), millis(300)]);
        discard(&mut stream.0, millis(300), || clock.now());
        assert_eq!(clock.read(), 3);
    }

    /// Discarding ends as soon as the peer ends, long before its time is up,
    /// once what the peer sent first is read.
    #[test]
    fn discarding_ends_once_the_peer_ends() {
        let (mut stream, mut peer) = with_peer();
        peer.write_all(b"last words").unwrap();
        drop(peer);
        let clock = Moved::reading([Duration::ZERO; 1000]);
        discard(&mut stream.0, Duration::from_secs(3600), || clock.now());
        assert!(clock.read() < 10, "read the clock {} times", clock.read());
    }

    /// Discarding goes on after bytes and after a timeout, which Windows
    /// can fire early, so the deadline alone ends the wait; the peer's end
    /// and any other error end it at once.
    #[test]
    fn discarding_goes_on_after_bytes_and_timeouts_only() {
        let error = |kind: io::ErrorKind| goes_on(&Err(kind.into()));
        assert!(goes_on(&Ok(1)));
        assert!(!goes_on(&Ok(0)));
        assert!(error(io::ErrorKind::TimedOut));
        assert!(error(io::ErrorKind::WouldBlock));
        assert!(!error(io::ErrorKind::ConnectionReset));
    }

    /// A write that does not wait and finds no room took nothing; what it
    /// took, and any other failure, are as the system gave them.
    #[test]
    fn a_write_that_finds_no_room_took_nothing() {
        assert_eq!(taken(Err(io::ErrorKind::WouldBlock.into())).unwrap(), 0);
        assert_eq!(taken(Ok(5)).unwrap(), 5);
        let reset = taken(Err(io::ErrorKind::ConnectionReset.into()));
        assert_eq!(reset.unwrap_err().kind(), io::ErrorKind::ConnectionReset);
    }
}

#[cfg(target_os = "linux")]
#[path = "link_socket.linux.rs"]
mod linux;
#[cfg(unix)]
#[path = "link_socket.unix.rs"]
mod unix;
#[cfg(target_os = "linux")]
use linux as os;
#[cfg(target_os = "macos")]
#[path = "link_socket.macos.rs"]
mod macos;
#[cfg(target_os = "macos")]
use macos as os;
#[cfg(windows)]
#[path = "link_socket.windows.rs"]
mod windows;
#[cfg(windows)]
use windows as os;
