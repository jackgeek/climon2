//! The connections of visitors: everyone who reaches the web monitor
//! without a credential, which so far is everyone. A visitor's request gets
//! one fixed refusal, whatever it asks for. Nothing is served yet: the
//! closed list of paths, the request checks and the fixed headers arrive
//! with [#1331](https://github.com/jackgeek/climon2/issues/1331).
//!
//! No visitor can make the web monitor wait or hold more than a bounded
//! amount: a connection is only read when it has bytes, and for at most
//! [`TURN_MOST`] bytes before the others get their turn; a request's head
//! is at most [`HEAD_MOST`] bytes; and at most [`MOST`] visitors exist at
//! once, the newest taking the place of the oldest.
use climon2_platform::waiting::{Interest, Watch};
use std::{
    collections::VecDeque,
    io::{self, Read, Write},
    net::{Shutdown, TcpStream},
    os::fd::AsFd,
};

/// The most visitors at once (resolution #1134).
pub(crate) const MOST: usize = 64;
/// The most bytes of a request's first line and headers (web view
/// protocol, HTTP paths, Refusals).
pub(crate) const HEAD_MOST: usize = 32 * 1024;
/// The most headers a request is read with.
const HEADERS_MOST: usize = 64;
const READ_BYTES: usize = 4096;
/// The most reads of one visitor in one turn.
const TURN_READS: usize = 16;
/// The most bytes read from one visitor before the others get their turn.
#[cfg(test)]
pub(crate) const TURN_MOST: usize = TURN_READS * READ_BYTES;

/// The one answer every request gets. It repeats nothing from the request.
pub(crate) const REFUSAL: &[u8] = b"HTTP/1.1 404 Not Found\r\n\
    Content-Type: text/plain; charset=utf-8\r\n\
    Content-Length: 10\r\n\
    Connection: close\r\n\
    \r\n\
    Not found\n";

/// What the bytes read so far are of a request's first line and headers.
#[derive(Debug, Eq, PartialEq)]
enum Head {
    Complete,
    /// More bytes are needed to tell.
    Partial,
    /// Not an HTTP request this web monitor reads: not HTTP, or with a
    /// first line and headers longer than [`HEAD_MOST`].
    Malformed,
}

/// Reads `bytes` as the start of an HTTP request. What follows the first
/// line and headers does not count toward their length.
fn head(bytes: &[u8]) -> Head {
    let mut headers = [httparse::EMPTY_HEADER; HEADERS_MOST];
    match httparse::Request::new(&mut headers).parse(bytes) {
        Ok(httparse::Status::Complete(length)) if length <= HEAD_MOST => Head::Complete,
        Ok(httparse::Status::Partial) if bytes.len() < HEAD_MOST => Head::Partial,
        _ => Head::Malformed,
    }
}

/// What one read of a visitor's connection came to.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Step {
    /// There may be more to read at once.
    More,
    /// Nothing more to read for now: the connection stays.
    Wait,
    /// The connection is over: the visitor left, it failed, or what it
    /// sent is no request this web monitor reads.
    Over,
}

/// One visitor's connection.
#[derive(Debug)]
struct Visitor {
    stream: TcpStream,
    /// What it has sent of its request's head, until it is answered.
    head: Vec<u8>,
    /// Whether it has its answer; what it sends after that is discarded.
    answered: bool,
}

impl Visitor {
    /// Reads what the visitor has sent, without waiting for more and for
    /// no more than a turn's worth, and answers its request once the head
    /// is whole. False when the connection is over.
    fn attend(&mut self) -> bool {
        let mut buffer = [u8::default(); READ_BYTES];
        turn(|| self.read(&mut buffer))
    }

    /// Reads once, without waiting, and takes what was read.
    fn read(&mut self, buffer: &mut [u8]) -> Step {
        match self.stream.read(buffer) {
            Ok(read) => self.take(&buffer[..read]),
            Err(error) => failed(&error),
        }
    }

    /// Takes `bytes` the visitor sent: none when it ended its side.
    fn take(&mut self, bytes: &[u8]) -> Step {
        if bytes.is_empty() {
            return Step::Over;
        }
        if self.answered {
            return Step::More;
        }
        self.request(bytes)
    }

    /// Adds `bytes` to the request's head, and answers once it is whole.
    fn request(&mut self, bytes: &[u8]) -> Step {
        self.head.extend_from_slice(bytes);
        match head(&self.head) {
            Head::Complete => self.refuse(),
            Head::Partial => Step::More,
            Head::Malformed => Step::Over,
        }
    }

    /// Sends the fixed refusal and ends this side of the connection, which
    /// stays until the visitor ends its side: closed while it still sends,
    /// it could lose the answer. Over when the answer could not be sent.
    fn refuse(&mut self) -> Step {
        self.answered = true;
        self.head = Vec::new();
        let sent = self.stream.write_all(REFUSAL);
        match sent.and_then(|()| self.stream.shutdown(Shutdown::Write)) {
            Ok(()) => Step::More,
            Err(_) => Step::Over,
        }
    }
}

/// One visitor's turn: takes a `step` at a time until one is not
/// [`Step::More`], and [`TURN_READS`] of them at most. What is left after
/// that waits for the next turn. False when the connection is over.
fn turn(mut step: impl FnMut() -> Step) -> bool {
    let mut steps = (0..TURN_READS).map(|_| step());
    steps.find(|step| *step != Step::More) != Some(Step::Over)
}

/// What a read that failed with `error` came to: a wait only when the
/// connection has nothing more to read for now.
fn failed(error: &io::Error) -> Step {
    if error.kind() == io::ErrorKind::WouldBlock {
        Step::Wait
    } else {
        Step::Over
    }
}

/// Every visitor's connection, oldest first.
#[derive(Debug, Default)]
pub(crate) struct Visitors(VecDeque<Visitor>);

impl Visitors {
    /// Takes a newly accepted connection. With [`MOST`] already there, the
    /// oldest is closed to make room.
    pub(crate) fn admit(&mut self, stream: TcpStream) {
        if stream.set_nonblocking(true).is_err() {
            return;
        }
        if self.0.len() >= MOST {
            self.0.pop_front();
        }
        self.0.push_back(Visitor {
            stream,
            head: Vec::new(),
            answered: false,
        });
    }

    /// A wait slot for each visitor, in order.
    pub(crate) fn watches(&self) -> impl Iterator<Item = Watch<'_>> {
        self.0
            .iter()
            .map(|visitor| Watch::new(visitor.stream.as_fd(), Interest::Read))
    }

    /// Attends to each visitor whose slot of `ready`, in the order of
    /// [`Self::watches`], says it has something to read, and drops those
    /// whose connections are over.
    pub(crate) fn attend(&mut self, ready: &[bool]) {
        let mut ready = ready.iter().copied();
        self.0
            .retain_mut(|visitor| !ready.next().unwrap_or(false) || visitor.attend());
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.0.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use climon2_test_term::give_up;
    use std::net::TcpListener;

    /// The refusal is a whole HTTP answer whose stated length is its
    /// body's, and it closes the connection.
    #[test]
    fn the_refusal_is_a_whole_answer_that_closes_the_connection() {
        let text = std::str::from_utf8(REFUSAL).unwrap();
        let (top, body) = text.split_once("\r\n\r\n").unwrap();
        let mut lines = top.split("\r\n");
        assert_eq!(lines.next(), Some("HTTP/1.1 404 Not Found"));
        let headers: Vec<_> = lines.collect();
        assert_eq!(
            headers,
            [
                "Content-Type: text/plain; charset=utf-8",
                &format!("Content-Length: {}", body.len()),
                "Connection: close",
            ]
        );
        assert_eq!(body, "Not found\n");
    }

    /// A request's head is whole at its blank line, partial before it, and
    /// anything that is not HTTP is malformed.
    #[test]
    fn a_head_is_whole_at_its_blank_line() {
        assert_eq!(
            head(b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n"),
            Head::Complete
        );
        assert_eq!(head(b"POST /pair HTTP/1.1\r\n\r\nbody"), Head::Complete);
        assert_eq!(head(b""), Head::Partial);
        assert_eq!(
            head(b"GET / HTTP/1.1\r\nHost: localhost\r\n"),
            Head::Partial
        );
        assert_eq!(head(b"\x16\x03\x01\x02\x00\x01\x00"), Head::Malformed);
        assert_eq!(head(b"GET / HTTP/1.1\r\nno colon\r\n\r\n"), Head::Malformed);
        let many = "X: y\r\n".repeat(HEADERS_MOST + 1);
        let request = format!("GET / HTTP/1.1\r\n{many}\r\n");
        assert_eq!(head(request.as_bytes()), Head::Malformed);
        let most = "X: y\r\n".repeat(HEADERS_MOST);
        let request = format!("GET / HTTP/1.1\r\n{most}\r\n");
        assert_eq!(head(request.as_bytes()), Head::Complete);
        // 32 KiB is read, and not one byte more, whole or not. A body
        // after it does not count.
        let sized = |bytes: usize| {
            let fixed = "GET / HTTP/1.1\r\nX: \r\n\r\n".len();
            format!("GET / HTTP/1.1\r\nX: {}\r\n\r\n", "a".repeat(bytes - fixed))
        };
        let whole = sized(HEAD_MOST);
        assert_eq!(head(whole.as_bytes()), Head::Complete);
        assert_eq!(head(format!("{whole}a body").as_bytes()), Head::Complete);
        assert_eq!(head(&whole.as_bytes()[..HEAD_MOST - 1]), Head::Partial);
        assert_eq!(head(sized(HEAD_MOST + 1).as_bytes()), Head::Malformed);
        assert_eq!(head(&vec![b'a'; HEAD_MOST - 1]), Head::Partial);
        assert_eq!(head(&vec![b'a'; HEAD_MOST]), Head::Malformed);
    }

    /// 64 visitors are held at once and no more: the 65th closes the
    /// oldest, and only the oldest.
    #[test]
    fn at_most_64_visitors_are_held_and_the_newest_displaces_the_oldest() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let mut visitors = Visitors::default();
        let mut connect = || {
            let visitor = TcpStream::connect(address).unwrap();
            give_up::limit_tcp_reads(&visitor);
            visitors.admit(listener.accept().unwrap().0);
            (visitor, visitors.len())
        };
        let mut held: Vec<_> = (1..=MOST)
            .map(|count| {
                let (visitor, len) = connect();
                assert_eq!(len, count);
                visitor
            })
            .collect();
        let (_newest, len) = connect();
        assert_eq!(len, MOST);
        // The oldest was closed: its read ends. The second oldest was not:
        // its read finds nothing yet.
        assert_eq!(held[0].read(&mut [0]).unwrap(), 0);
        held[1].set_nonblocking(true).unwrap();
        let open = held[1].read(&mut [0]).unwrap_err();
        assert_eq!(open.kind(), io::ErrorKind::WouldBlock);
    }

    /// A visitor that sends without end is read for a turn's worth and no
    /// more, so it cannot keep the web monitor from the others or from its
    /// stop. The rest is still there for the next turn.
    #[test]
    fn a_visitor_is_read_for_one_turns_worth_at_a_time() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut sender = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let mut visitors = Visitors::default();
        visitors.admit(listener.accept().unwrap().0);
        sender.write_all(b"GET / HTTP/1.1\r\n\r\n").unwrap();
        // Then as much as the connection takes without being read.
        sender.set_nonblocking(true).unwrap();
        let mut sent = 0;
        while let Ok(more) = sender.write(&[b'a'; READ_BYTES]) {
            sent += more;
        }
        assert!(sent > TURN_MOST, "the connection took only {sent} bytes");
        let arrived = |visitors: &Visitors| {
            let visitor = visitors.0.front().expect("the visitor");
            visitor.stream.peek(&mut [0]).ok()
        };
        give_up::wait_for("the request", || arrived(&visitors));
        // Only a visitor said to have something to read is read.
        visitors.attend(&[]);
        visitors.attend(&[false]);
        assert!(!visitors.0.front().unwrap().answered);
        visitors.attend(&[true]);
        // Answered, and still there with more to discard.
        assert_eq!(visitors.len(), 1);
        assert!(visitors.0.front().unwrap().answered);
        let more = give_up::wait_for("more to discard", || arrived(&visitors));
        assert_eq!(more, 1);
    }

    /// A turn is 16 reads at most. It ends sooner at the first read that
    /// finds nothing more, or that finds the connection over.
    #[test]
    fn a_turn_is_at_most_16_reads() {
        let mut reads = 0;
        let stays = turn(|| {
            reads += 1;
            Step::More
        });
        assert!(stays);
        assert_eq!(reads, 16);
        for (last, stays) in [(Step::Wait, true), (Step::Over, false)] {
            let mut steps = [Step::More, Step::More, last, Step::More].into_iter();
            assert_eq!(turn(|| steps.next().unwrap()), stays, "{last:?}");
            assert_eq!(steps.len(), 1, "{last:?}");
        }
    }

    /// Only a read that found nothing yet leaves a connection open.
    #[test]
    fn only_an_empty_read_leaves_a_connection_open() {
        let failed = |kind| failed(&io::Error::from(kind));
        assert_eq!(failed(io::ErrorKind::WouldBlock), Step::Wait);
        assert_eq!(failed(io::ErrorKind::ConnectionReset), Step::Over);
        assert_eq!(failed(io::ErrorKind::Interrupted), Step::Over);
    }
}
