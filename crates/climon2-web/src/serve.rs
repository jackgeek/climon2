//! The web monitor's one loop: it takes connections on its listeners and
//! attends to its visitors until it is told to stop. Nothing in it waits
//! on one connection, so no visitor holds up another or the stop.
use crate::{
    clock::Clock,
    records::Records,
    visitors::{MOST, Visitors},
};
use climon2_platform::waiting::{self, Interest, Watch};
use std::{
    io,
    net::{TcpListener, TcpStream},
    time::Duration,
};

/// How long one wait for a connection or for bytes lasts before the stop
/// is checked again.
const TICK: Duration = Duration::from_millis(20);

/// Serves on `listeners` until `stopped` names the signal that stops the
/// web monitor, and returns that signal. Each turn reads `clock` once, at
/// its start, and `records` records what is due then.
pub(crate) fn until_stopped(
    listeners: &[TcpListener],
    clock: &mut dyn Clock,
    records: &mut Records,
    stopped: impl FnMut() -> Option<u32>,
) -> io::Result<u32> {
    let visitors = Visitors::of(port(listeners)?);
    turns(listeners, visitors, records, clock, stopped)
}

/// Takes turns until `stopped` names a signal, and returns it.
fn turns(
    listeners: &[TcpListener],
    mut visitors: Visitors,
    records: &mut Records,
    clock: &mut dyn Clock,
    mut stopped: impl FnMut() -> Option<u32>,
) -> io::Result<u32> {
    loop {
        if let Some(signal) = stopped() {
            return Ok(signal);
        }
        records.turn(clock.now());
        turn(listeners, &mut visitors)?;
        clock.turn_ended()?;
    }
}

/// The web monitor's own port: the one its listeners are bound to, which
/// is one port on every address (`listen.rs`).
fn port(listeners: &[TcpListener]) -> io::Result<u16> {
    let Some(listener) = listeners.first() else {
        return Err(io::Error::other("the web monitor has no listener"));
    };
    Ok(listener.local_addr()?.port())
}

/// One turn: waits a tick for a new connection or a visitor's bytes, then
/// attends to the visitors that sent some and admits the new connections.
fn turn(listeners: &[TcpListener], visitors: &mut Visitors) -> io::Result<()> {
    let ready = ready(listeners, visitors)?;
    let (accepting, visiting) = ready.split_at(listeners.len());
    visitors.attend(visiting);
    for (listener, _) in listeners.iter().zip(accepting).filter(|(_, ready)| **ready) {
        admit(|| waiting_on(listener), visitors);
    }
    Ok(())
}

/// Whether each listener, then each visitor, has something to act on,
/// after waiting a tick for any. A wait that a signal interrupted finds
/// nothing, and the caller checks for a stop before it waits again.
fn ready(listeners: &[TcpListener], visitors: &Visitors) -> io::Result<Vec<bool>> {
    let listening = listeners
        .iter()
        .map(|listener| Watch::new(listener, Interest::Read));
    let mut watches: Vec<_> = listening.chain(visitors.watches()).collect();
    // An interrupted wait leaves every watch as it was made: not ready.
    if let Err(error) = waiting::wait(&mut watches, TICK)
        && error.kind() != io::ErrorKind::Interrupted
    {
        return Err(error);
    }
    Ok(watches.iter().map(Watch::ready).collect())
}

/// Admits the connections that `waiting` gives until it has none: at most
/// as many in a turn as are held at once, so connections that keep coming
/// cannot keep the web monitor from its visitors or from its stop. The
/// next turn admits the rest.
fn admit(mut waiting: impl FnMut() -> Option<TcpStream>, visitors: &mut Visitors) {
    for _ in 0..MOST {
        let Some(stream) = waiting() else {
            return;
        };
        visitors.admit(stream);
    }
}

/// A connection that waits on `listener`, which never waits for one. A
/// failed accept is none: the next turn tries again.
fn waiting_on(listener: &TcpListener) -> Option<TcpStream> {
    listener.accept().ok().map(|(stream, _)| stream)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        answers::{self, Refusal},
        clock::Now,
        records::tests::{printing, unread},
        terminal::tests::stopped,
        visitors::HEAD_MOST,
    };
    use climon2_platform::loopback::Loopback;
    use climon2_test_term::give_up;
    use std::{
        io::{Read, Write},
        net::SocketAddr,
        sync::atomic::{AtomicU32, Ordering},
        thread,
    };

    /// The bytes of `answer` as they are sent.
    fn sent(answer: answers::Answer) -> Vec<u8> {
        [&answer.head[..], answer.body].concat()
    }

    /// The fixed refusal of what is not on the closed list.
    fn not_found() -> Vec<u8> {
        sent(Refusal::PATH.answer(true))
    }

    /// A request for what is no file of the page.
    const REQUEST: &[u8] = b"GET /nothing HTTP/1.1\r\nHost: localhost\r\n\r\n";

    /// Serves on a loopback listener until `visit` returns, then stops
    /// with signal 15 and gives what `visit` returned.
    fn served<T>(visit: impl FnOnce(SocketAddr) -> T) -> T {
        let listener = Loopback::V4.listen(0).unwrap().expect("IPv4 loopback");
        let address = listener.local_addr().unwrap();
        let stop = AtomicU32::new(0);
        thread::scope(|scope| {
            let serving = scope.spawn(|| {
                until_stopped(
                    &[listener],
                    &mut Turns::default(),
                    &mut unread(START),
                    || Some(stop.load(Ordering::SeqCst)).filter(|signal| *signal != 0),
                )
            });
            let visited = visit(address);
            stop.store(15, Ordering::SeqCst);
            assert_eq!(serving.join().unwrap().unwrap(), 15);
            visited
        })
    }

    fn visitor(address: SocketAddr) -> TcpStream {
        let stream = TcpStream::connect(address).unwrap();
        give_up::limit_tcp_reads(&stream);
        stream
    }

    /// Everything the web monitor sends `stream` until it ends the
    /// connection. A connection it reset sent nothing more.
    fn answer(mut stream: &TcpStream) -> Vec<u8> {
        let mut answer = Vec::new();
        match stream.read_to_end(&mut answer) {
            Err(error) if error.kind() != io::ErrorKind::ConnectionReset => panic!("{error}"),
            _ => answer,
        }
    }

    /// Every file of the page is answered whole, with the head and the
    /// body that the page gives, and then the connection ends. Several
    /// visitors asking at once each get their own file.
    #[test]
    fn every_file_of_the_page_is_answered_whole() {
        use crate::page::{self, Accepts};
        served(|address| {
            let asked: Vec<_> = page::FILES
                .iter()
                .map(|file| {
                    let mut stream = visitor(address);
                    let request = format!("GET {} HTTP/1.1\r\nHost: localhost\r\n\r\n", file.path);
                    stream.write_all(request.as_bytes()).unwrap();
                    (file, stream)
                })
                .collect();
            for (file, stream) in asked.iter().rev() {
                let expected = file.answer(Accepts::default(), true);
                assert_eq!(expected.body, file.plain);
                let answer = answer(stream);
                assert_eq!(
                    answer,
                    [&expected.head[..], file.plain].concat(),
                    "{}",
                    file.path
                );
            }
        });
    }

    /// A stopped terminal holds up neither the visitors nor the stop, with
    /// a line being written, as many waiting as may and more said.
    #[test]
    fn a_stopped_terminal_holds_up_neither_the_visitors_nor_the_stop() {
        let (lines, hold) = stopped();
        let mut records = printing(START, lines);
        records.stopped(START, 15);
        hold.wait_for_a_write();
        for _ in 0..40 {
            records.stopped(START, 15);
        }
        let listener = Loopback::V4.listen(0).unwrap().expect("IPv4 loopback");
        let address = listener.local_addr().unwrap();
        let asking = thread::spawn(move || {
            let mut stream = visitor(address);
            stream.write_all(REQUEST).unwrap();
            answer(&stream)
        });
        let stopped = until_stopped(&[listener], &mut Turns::default(), &mut records, || {
            asking.is_finished().then_some(15)
        });
        assert_eq!(stopped.unwrap(), 15);
        assert_eq!(asking.join().unwrap(), not_found());
        records.stopped(START, 15);
        drop(records);
        assert_eq!(hold.printed.text(), "");
        hold.let_go();
    }

    /// A visitor that asks for the page's largest file and reads none of
    /// it holds up nobody: others are answered meanwhile, and it gets the
    /// whole file once it reads.
    #[test]
    fn a_visitor_that_does_not_read_its_answer_holds_up_nobody() {
        use crate::page;
        let largest = page::FILES
            .iter()
            .max_by_key(|file| file.plain.len())
            .unwrap();
        served(|address| {
            let mut slow = visitor(address);
            let request = format!("GET {} HTTP/1.1\r\nHost: localhost\r\n\r\n", largest.path);
            slow.write_all(request.as_bytes()).unwrap();
            for _ in 0..3 {
                let mut stream = visitor(address);
                stream.write_all(REQUEST).unwrap();
                assert_eq!(answer(&stream), not_found());
                let mut stream = visitor(address);
                stream
                    .write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n")
                    .unwrap();
                assert!(answer(&stream).starts_with(b"HTTP/1.1 200 OK\r\n"));
            }
            assert!(answer(&slow).ends_with(largest.plain));
        });
    }

    /// Over a real connection, each request gets the answer its checks
    /// give, however its bytes arrive, and then the connection ends: a
    /// refusal for the first check it fails, or the redirect to
    /// `localhost` on the port the web monitor listens on.
    #[test]
    fn every_request_gets_its_checked_answer() {
        served(|address| {
            let requests: [(&[u8], Vec<u8>); 9] = [
                (REQUEST, not_found()),
                (
                    b"GET /index.html HTTP/1.1\r\nHost: localhost\r\n\r\n",
                    not_found(),
                ),
                (b"DELETE / HTTP/1.1\r\nHost: localhost\r\n\r\n", not_found()),
                (
                    b"GET / HTTP/1.1\r\nHost: example.com\r\n\r\n",
                    sent(Refusal::ADDRESS.answer(true)),
                ),
                (
                    b"GET / HTTP/1.0\r\n\r\n",
                    sent(Refusal::ADDRESS.answer(true)),
                ),
                (
                    b"GET /socket?build=1 HTTP/1.1\r\nHost: localhost\r\n\r\n",
                    sent(Refusal::ORIGIN.answer(true)),
                ),
                (
                    b"GET / HTTP/1.1\r\nHost: localhost\r\nContent-Length: 4\r\n\r\nbody",
                    sent(Refusal::BODY.answer(true)),
                ),
                (
                    b"GET /x HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n",
                    sent(answers::redirect(address.port(), true)),
                ),
                (
                    b"HEAD /x HTTP/1.1\r\nHost: [::1]:1\r\n\r\n",
                    sent(answers::redirect(address.port(), false)),
                ),
            ];
            for (request, expected) in &requests {
                let mut stream = visitor(address);
                stream.write_all(request).unwrap();
                assert_eq!(&answer(&stream), expected, "{}", request.escape_ascii());
                // A byte at a time.
                let mut stream = visitor(address);
                for byte in *request {
                    stream.write_all(&[*byte]).unwrap();
                }
                assert_eq!(&answer(&stream), expected, "{}", request.escape_ascii());
            }
        });
    }

    /// The port is the listeners' own, and a web monitor with no listener
    /// does not serve.
    #[test]
    fn the_port_is_the_listeners_own() {
        let listener = Loopback::V4.listen(0).unwrap().expect("IPv4 loopback");
        let bound = listener.local_addr().unwrap().port();
        assert_eq!(port(&[listener]).unwrap(), bound);
        let none = port(&[]).unwrap_err();
        assert_eq!(none.to_string(), "the web monitor has no listener");
        let stopped = until_stopped(&[], &mut Turns::default(), &mut unread(START), || Some(15));
        assert_eq!(stopped.unwrap_err().to_string(), none.to_string());
    }

    /// What follows a request on its connection is discarded, and gets no
    /// second answer.
    #[test]
    fn a_connection_gets_one_answer() {
        served(|address| {
            let mut stream = visitor(address);
            stream.write_all(REQUEST).unwrap();
            let mut first = vec![0; not_found().len()];
            stream.read_exact(&mut first).unwrap();
            assert_eq!(first, not_found());
            stream.write_all(REQUEST).unwrap();
            assert_eq!(answer(&stream), b"");
        });
    }

    /// What is not an HTTP request, and a visitor that leaves before its
    /// request is whole, get no answer. The web monitor goes on serving.
    #[test]
    fn what_is_no_request_gets_no_answer() {
        served(|address| {
            let mut stream = visitor(address);
            stream
                .write_all(b"\x16\x03\x01\x02\x00\x01\x00\x01\xfc")
                .unwrap();
            assert_eq!(answer(&stream), b"");
            let mut left = visitor(address);
            left.write_all(b"GET / HTTP/1.1\r\n").unwrap();
            drop(left);
            let mut stream = visitor(address);
            stream.write_all(REQUEST).unwrap();
            assert_eq!(answer(&stream), not_found());
        });
    }

    /// A request's head of exactly 32 KiB is answered as any other, and
    /// one byte more is refused as too large, even when the visitor
    /// sends on.
    #[test]
    fn a_head_over_32_kib_is_refused_as_too_large() {
        let head_of = |bytes: usize| {
            let fixed = "GET /x HTTP/1.1\r\nHost: localhost\r\nX: \r\n\r\n".len();
            let filler = "a".repeat(bytes - fixed);
            format!("GET /x HTTP/1.1\r\nHost: localhost\r\nX: {filler}\r\n\r\n")
        };
        let too_large = sent(Refusal::HEADERS.answer(true));
        served(|address| {
            let mut stream = visitor(address);
            stream.write_all(head_of(HEAD_MOST).as_bytes()).unwrap();
            assert_eq!(answer(&stream), not_found());
            let mut stream = visitor(address);
            stream.write_all(head_of(HEAD_MOST + 1).as_bytes()).unwrap();
            assert_eq!(answer(&stream), too_large);
            let mut stream = visitor(address);
            stream.write_all(head_of(3 * HEAD_MOST).as_bytes()).unwrap();
            assert_eq!(answer(&stream), too_large);
        });
    }

    /// The 65th visitor takes the place of the oldest, which gets no
    /// answer. The others are still answered.
    #[test]
    fn the_65th_visitor_takes_the_place_of_the_oldest() {
        served(|address| {
            let mut visitors: Vec<_> = (0..=MOST).map(|_| visitor(address)).collect();
            assert_eq!(answer(&visitors[0]), b"");
            for visitor in &mut visitors[1..] {
                visitor.write_all(REQUEST).unwrap();
                assert_eq!(answer(visitor), not_found());
            }
        });
    }

    /// An answered visitor's connection stays until the visitor ends its
    /// side, and is dropped then, so it holds no place.
    #[test]
    fn a_visitor_that_left_holds_no_place() {
        let listener = Loopback::V4.listen(0).unwrap().expect("IPv4 loopback");
        let address = listener.local_addr().unwrap();
        let listeners = [listener];
        let mut visitors = Visitors::of(7280);
        let mut stream = TcpStream::connect(address).unwrap();
        stream.write_all(REQUEST).unwrap();
        stream.set_nonblocking(true).unwrap();
        let mut answer = Vec::new();
        give_up::wait_for("the answer and its end", || {
            turn(&listeners, &mut visitors).unwrap();
            let mut buffer = [0; 256];
            match stream.read(&mut buffer) {
                Ok(0) => Some(()),
                Ok(read) => {
                    answer.extend_from_slice(&buffer[..read]);
                    None
                }
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => None,
                Err(error) => panic!("{error}"),
            }
        });
        assert_eq!(answer, not_found());
        assert_eq!(visitors.len(), 1);
        drop(stream);
        give_up::wait_for("the connection to be dropped", || {
            turn(&listeners, &mut visitors).unwrap();
            (visitors.len() == 0).then_some(())
        });
    }

    /// One turn admits at most 64 of the connections that wait, so none
    /// of them displaces another in the turn that admitted it. The rest
    /// are admitted on later turns, and displace the oldest then.
    #[test]
    fn a_turn_admits_at_most_64_connections() {
        let listener = Loopback::V4.listen(0).unwrap().expect("IPv4 loopback");
        let address = listener.local_addr().unwrap();
        let listeners = [listener];
        let mut visitors = Visitors::of(7280);
        let waiting: Vec<_> = (0..MOST + 6)
            .map(|_| {
                let stream = TcpStream::connect(address).unwrap();
                stream.set_nonblocking(true).unwrap();
                stream
            })
            .collect();
        let open = |mut stream: &TcpStream| match stream.read(&mut [0]) {
            Ok(_) => false,
            Err(error) => error.kind() == io::ErrorKind::WouldBlock,
        };
        turn(&listeners, &mut visitors).unwrap();
        assert!(open(&waiting[0]), "the first was displaced in its own turn");
        give_up::wait_for("the last six to be admitted", || {
            turn(&listeners, &mut visitors).unwrap();
            (!open(&waiting[5])).then_some(())
        });
        assert_eq!(visitors.len(), MOST);
        assert!(open(&waiting[6]), "more were displaced than came");
    }

    /// A turn's admissions from one listener end at 64, with more waiting,
    /// and sooner when no more wait.
    #[test]
    fn a_turns_admissions_end_at_64() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let connected = || {
            let client = TcpStream::connect(address).unwrap();
            (client, listener.accept().unwrap().0)
        };
        let (_clients, mut waiting): (Vec<_>, Vec<_>) = (0..70).map(|_| connected()).unzip();
        let mut visitors = Visitors::of(7280);
        admit(|| waiting.pop(), &mut visitors);
        assert_eq!((waiting.len(), visitors.len()), (6, 64));
        let mut asked = 0;
        admit(
            || {
                asked += 1;
                None
            },
            &mut visitors,
        );
        assert_eq!((asked, visitors.len()), (1, 64));
    }

    /// The stop is checked before anything else, and a stopped web monitor
    /// returns its signal.
    #[test]
    fn a_stop_is_checked_first() {
        let listener = Loopback::V4.listen(0).unwrap().expect("IPv4 loopback");
        let mut clock = Turns::default();
        let stopped = until_stopped(&[listener], &mut clock, &mut unread(START), || Some(2));
        assert_eq!(stopped.unwrap(), 2);
        assert_eq!((clock.read, clock.ended), (0, 0));
    }

    /// Each turn reads the clock once, at its start, and tells it when the
    /// turn ends. A turn's end that fails stops the loop with that failure.
    #[test]
    fn each_turn_reads_the_clock_once_and_ends_it() {
        let listener = Loopback::V4.listen(0).unwrap().expect("IPv4 loopback");
        let mut clock = Turns::default();
        let checks = std::cell::Cell::new(0);
        let stopped = until_stopped(&[listener], &mut clock, &mut unread(START), || {
            checks.set(checks.get() + 1);
            (checks.get() > 3).then_some(15)
        });
        assert_eq!(stopped.unwrap(), 15);
        assert_eq!((clock.read, clock.ended), (3, 3));

        let listener = Loopback::V4.listen(0).unwrap().expect("IPv4 loopback");
        let mut failing = Turns {
            failing: true,
            ..Turns::default()
        };
        let failed = until_stopped(&[listener], &mut failing, &mut unread(START), || None);
        assert_eq!(failed.unwrap_err().to_string(), "turn not ended");
        assert_eq!((failing.read, failing.ended), (1, 1));
    }

    const START: Now = Now {
        monotonic: Duration::ZERO,
        wall: Duration::ZERO,
    };

    /// A clock that stands still at the start and counts what it is told.
    #[derive(Default)]
    struct Turns {
        read: u32,
        ended: u32,
        failing: bool,
    }

    impl Clock for Turns {
        fn now(&mut self) -> Now {
            self.read += 1;
            START
        }

        fn turn_ended(&mut self) -> io::Result<()> {
            self.ended += 1;
            match self.failing {
                true => Err(io::Error::other("turn not ended")),
                false => Ok(()),
            }
        }
    }
}
