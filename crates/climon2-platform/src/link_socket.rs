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
//!
//! Every expired deadline is a `TimedOut` error, and a zero deadline is
//! refused as `InvalidInput` by `dial` and `read`.
//!
//! The deadline rules are shared. Binding a listener, watching a socket and
//! limiting unsent bytes are each platform's: on Windows the listener claims
//! its port with `SO_EXCLUSIVEADDRUSE` before it binds (ADR 0013), sockets
//! are watched through `WSAPoll`, and unsent bytes are left as Windows
//! buffers them (`link_socket/windows.rs`).

use crate::waiting::{self, Interest};
use std::{
    io::{self, Read, Write},
    net::{SocketAddr, TcpListener, TcpStream, ToSocketAddrs},
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
    time::{Duration, Instant},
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
        if !self.2.load(Ordering::Relaxed) || self.0.shutdown(std::net::Shutdown::Write).is_err() {
            return;
        }
        discard(&mut self.0, Instant::now() + LINGER);
    }
}

/// Reads and discards what `stream`'s peer sends until the peer ends, the
/// stream fails or `end` passes.
fn discard(stream: &mut TcpStream, end: Instant) {
    // Spelled `0u8`: what is read is never looked at, so any first value
    // would do, an equivalent mutant.
    let mut discarded = [0u8; 4096];
    let remaining = || end.checked_duration_since(Instant::now());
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

/// Listens on `address`. Port 0 takes any free port, which
/// [`LinkListener::local_address`] then reports.
pub fn listen(address: SocketAddr) -> io::Result<LinkListener> {
    let listener = native::bind(address)?;
    // A connection that is reset, or taken by another caller, between
    // becoming ready and being accepted must not leave `accept` waiting
    // past its deadline.
    listener.set_nonblocking(true)?;
    Ok(LinkListener(listener))
}

/// Connects to `address`, giving up with `TimedOut` when no answer comes
/// within `deadline`.
pub fn dial(address: SocketAddr, deadline: Duration) -> io::Result<LinkStream> {
    whole(deadline, |left| TcpStream::connect_timeout(&address, left)).map(LinkStream::from)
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
            .map(|listener| native::watch(&listener.0, Interest::Read))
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
        whole(deadline, |left| {
            let mut watches = [native::watch(&self.0, Interest::Read)];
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
        native::limit_unsent(&self.0, bytes)
    }

    /// Waits no longer than `deadline` until bytes have arrived or the
    /// connection can take more, and says whether bytes have arrived. With
    /// neither, the wait is `TimedOut`.
    pub fn wait_to_send_or_read(&self, deadline: Duration) -> io::Result<bool> {
        let mut watches = [native::watch(&self.0, Interest::ReadWrite)];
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
        let mut watches = [native::watch(&self.0, Interest::Write)];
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

/// Runs `attempt` with what is left of `deadline` until it does anything but
/// time out, or the whole deadline has passed. A system's timer can end a
/// socket's wait up to a tick early, as Windows' does by about 8 ms, and a
/// deadline is never given up on sooner than it says.
fn whole<T>(
    deadline: Duration,
    mut attempt: impl FnMut(Duration) -> io::Result<T>,
) -> io::Result<T> {
    let end = Instant::now() + deadline;
    let mut left = deadline;
    loop {
        match attempt(left) {
            Err(error) if error.kind() == io::ErrorKind::TimedOut => {
                left = end
                    .checked_duration_since(Instant::now())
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
    use std::cell::RefCell;

    fn timed_out() -> io::Error {
        io::ErrorKind::TimedOut.into()
    }

    #[test]
    fn a_wait_that_ends_early_waits_out_the_rest_of_its_deadline() {
        let deadline = Duration::from_millis(60);
        let given = RefCell::new(Vec::new());
        let started = Instant::now();

        let outcome = whole(deadline, |left| -> io::Result<()> {
            given.borrow_mut().push(left);
            Err(timed_out())
        });

        assert_eq!(outcome.unwrap_err().kind(), io::ErrorKind::TimedOut);
        assert!(started.elapsed() >= deadline);
        let given = given.into_inner();
        assert_eq!(given[0], deadline);
        assert!(given.len() > 1);
        assert!(given.windows(2).all(|pair| pair[1] <= pair[0]));
        assert!(given.iter().all(|left| !left.is_zero()));
    }

    #[test]
    fn anything_but_a_timeout_ends_the_wait_at_once() {
        let attempts = RefCell::new(0);
        let refused = whole(Duration::from_secs(5), |_| -> io::Result<()> {
            *attempts.borrow_mut() += 1;
            Err(io::ErrorKind::ConnectionRefused.into())
        });
        assert_eq!(
            refused.unwrap_err().kind(),
            io::ErrorKind::ConnectionRefused
        );
        assert_eq!(attempts.into_inner(), 1);

        assert_eq!(whole(Duration::from_secs(5), |_| Ok(7)).unwrap(), 7);
    }

    /// A stream on loopback, and its peer as a plain socket.
    fn with_peer() -> (LinkStream, TcpStream) {
        let listener = listen(SocketAddr::from(([127, 0, 0, 1], 0))).unwrap();
        let peer = TcpStream::connect(listener.local_address().unwrap()).unwrap();
        (listener.accept(Duration::from_secs(10)).unwrap(), peer)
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

    /// A stream that wrote only what the connection took at once has
    /// written, and waits [`LINGER`] for a silent peer as any other.
    #[test]
    fn a_dropped_stream_that_wrote_some_waits_for_a_silent_peer() {
        let (mut closing, _peer) = with_peer();
        assert_eq!(closing.write_some(b"goodbye", LINGER).unwrap(), 7);
        let started = Instant::now();
        drop(closing);
        let waited = started.elapsed();
        assert!(waited >= LINGER, "waited only {waited:?}");
    }

    /// A dropped stream that has written waits [`LINGER`] for a peer that
    /// neither sends nor ends.
    #[test]
    fn a_dropped_stream_that_wrote_waits_for_a_silent_peer() {
        let (mut closing, _peer) = with_peer();
        closing.write_all(b"goodbye").unwrap();
        let started = Instant::now();
        drop(closing);
        let waited = started.elapsed();
        assert!(waited >= LINGER, "waited only {waited:?}");
    }

    /// Discarding goes on while the peer still sends, until the time is up.
    #[test]
    fn discarding_goes_on_while_the_peer_sends() {
        let (mut stream, mut peer) = with_peer();
        peer.write_all(b"still talking").unwrap();
        let started = Instant::now();
        let wait = Duration::from_millis(300);
        discard(&mut stream.0, started + wait);
        let waited = started.elapsed();
        assert!(waited >= wait, "gave up after {waited:?}");
    }

    /// Discarding ends as soon as the peer ends, long before its time is up,
    /// once what the peer sent first is read.
    #[test]
    fn discarding_ends_once_the_peer_ends() {
        let (mut stream, mut peer) = with_peer();
        peer.write_all(b"last words").unwrap();
        drop(peer);
        // An hour, which no slow machine reaches: only a discard that waits
        // out its time takes half of it.
        let started = Instant::now();
        discard(&mut stream.0, started + Duration::from_secs(3600));
        let waited = started.elapsed();
        assert!(waited < Duration::from_secs(1800), "waited {waited:?}");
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

#[cfg(unix)]
#[path = "link_socket/unix.rs"]
mod native;

#[cfg(windows)]
#[path = "link_socket/windows.rs"]
mod native;
