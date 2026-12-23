//! The connections of visitors: everyone who reaches the web monitor
//! without a credential, which so far is everyone. A visitor's request is
//! checked ([`crate::request`]) and gets a file of the page, the redirect
//! to `localhost` or one fixed refusal, each with the fixed headers
//! ([`crate::answers`]).
//!
//! No visitor can make the web monitor wait or hold more than a bounded
//! amount: a connection is only read when it has bytes, and for at most
//! [`TURN_MOST`] bytes before the others get their turn; a request's head
//! is at most [`HEAD_MOST`] bytes; an answer is written only as fast as
//! the visitor takes it, at most [`TURN_MOST`] bytes a turn, and its body
//! is the compiled-in file itself, never a copy; and at most [`MOST`]
//! visitors exist at once, the newest taking the place of the oldest. A
//! pairing request's body is read for no more than the bytes it declared,
//! [`request::BODY_MOST`] at most, and answered once those have arrived.
use crate::{
    answers::{Answer, Refusal},
    page,
    request::{self, Asked, Posting, Request},
};
use climon2_platform::waiting::{Interest, Watch};
use std::{
    collections::VecDeque,
    io::{self, IoSlice, Read, Write},
    net::{Shutdown, TcpStream},
};

/// The most visitors at once (resolution #1134).
pub(crate) const MOST: usize = 64;
/// The most bytes of a request's first line and headers (web view
/// protocol, HTTP paths, Refusals).
pub(crate) const HEAD_MOST: usize = 32 * 1024;
/// The most headers a request is read with.
pub(crate) const HEADERS_MOST: usize = 64;
const READ_BYTES: usize = 4096;
/// The most reads of one visitor in one turn.
const TURN_READS: usize = 16;
/// The most bytes read from one visitor, and the most written to it,
/// before the others get their turn.
pub(crate) const TURN_MOST: usize = TURN_READS * READ_BYTES;

/// What the bytes read so far are of a request's first line and headers.
#[derive(Debug, Eq, PartialEq)]
enum Head {
    /// The answer to the request: its head is whole, or is already more
    /// than this web monitor reads.
    Complete(Answer),
    /// A pairing request whose head is whole, and what came of its body
    /// with the head.
    Post(Posting, Vec<u8>),
    /// More bytes are needed to tell.
    Partial,
    /// Not an HTTP request: it gets no answer.
    Malformed,
}

/// Reads `bytes` as the start of an HTTP request to the web monitor that
/// listens on `port`. A first line and headers longer than [`HEAD_MOST`],
/// or more than [`HEADERS_MOST`] headers, get the refusal for that, whole
/// or not. What follows the first line and headers does not count toward
/// their length.
fn head(bytes: &[u8], port: u16) -> Head {
    let mut headers = [httparse::EMPTY_HEADER; HEADERS_MOST];
    let mut parsed = httparse::Request::new(&mut headers);
    match parsed.parse(bytes) {
        Ok(httparse::Status::Complete(length)) if length <= HEAD_MOST => {
            let request = Request {
                method: parsed.method.unwrap_or(""),
                target: parsed.path.unwrap_or(""),
                headers: parsed.headers,
            };
            asked(&request, &bytes[length..], port)
        }
        Ok(httparse::Status::Partial) if bytes.len() < HEAD_MOST => Head::Partial,
        Ok(_) | Err(httparse::Error::TooManyHeaders) => Head::Complete(too_large(bytes)),
        Err(_) => Head::Malformed,
    }
}

/// The refusal of a request whose first line and headers are more than
/// this web monitor reads, without a body when the request is a `HEAD`.
fn too_large(bytes: &[u8]) -> Answer {
    Refusal::HEADERS.answer(!bytes.starts_with(b"HEAD "))
}

/// What one read of a visitor's connection came to.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Step {
    /// There may be more to read at once.
    More,
    /// Nothing more to read for now: the connection stays.
    Wait,
    /// The connection is over: the visitor left, it failed, or what it
    /// sent is no request this web monitor reads.
    Over,
}

/// An answer on its way to a visitor.
#[derive(Debug)]
struct Sending {
    answer: Answer,
    /// How many bytes of the head and then of the body are written.
    sent: usize,
    /// Whether the visitor has ended its side: nothing more comes from
    /// it, and it may still take its answer.
    ended: bool,
}

impl Sending {
    /// What is written next: the rest of the head and the rest of the
    /// body, [`TURN_MOST`] bytes of the two at most. Both are empty once
    /// all is written.
    fn next(&self) -> [&[u8]; 2] {
        let Answer { head, body } = &self.answer;
        let head = &head[self.sent.min(head.len())..];
        let head = &head[..head.len().min(TURN_MOST)];
        let body = &body[self.sent.saturating_sub(self.answer.head.len())..];
        [head, &body[..body.len().min(TURN_MOST - head.len())]]
    }

    /// Whether all of the answer is written.
    fn done(&self) -> bool {
        self.sent == self.answer.head.len() + self.answer.body.len()
    }
}

/// How far a visitor's one request has come.
#[derive(Debug)]
enum Stage {
    /// What it has sent of its request's head.
    Asking(Vec<u8>),
    /// A pairing request, and what it has sent of its body.
    Posting(Posting, Vec<u8>),
    /// Its answer, not yet all written. What it sends meanwhile is
    /// discarded.
    Answering(Sending),
    /// It has its answer; what it sends after that is discarded.
    Answered,
}

/// One visitor's connection.
#[derive(Debug)]
struct Visitor {
    stream: TcpStream,
    stage: Stage,
}

impl Visitor {
    /// Reads what the visitor has sent, without waiting for more and for
    /// no more than a turn's worth, answers its request once the head is
    /// whole, and writes what the visitor takes of the answer. False when
    /// the connection is over. `posts` answers a pairing request.
    fn attend(&mut self, port: u16, posts: Posts<'_>) -> bool {
        let mut buffer = [u8::default(); READ_BYTES];
        turn(|| self.read(&mut buffer, port, posts)) && self.send()
    }

    /// Reads once, without waiting, and takes what was read.
    fn read(&mut self, buffer: &mut [u8], port: u16, posts: Posts<'_>) -> Step {
        match self.stream.read(buffer) {
            Ok(read) => self.take(&buffer[..read], port, posts),
            Err(error) => failed(&error),
        }
    }

    /// Takes `bytes` the visitor sent: none when it ended its side.
    fn take(&mut self, bytes: &[u8], port: u16, posts: Posts<'_>) -> Step {
        if bytes.is_empty() {
            return self.end();
        }
        match &mut self.stage {
            Stage::Asking(asked) => {
                asked.extend_from_slice(bytes);
                let head = head(asked, port);
                return self.headed(head, posts);
            }
            Stage::Posting(_, body) => {
                body.extend_from_slice(bytes);
                self.posted(posts);
            }
            // What it sends once it is answered is discarded.
            _ => {}
        }
        Step::More
    }

    /// Acts on what the bytes read so far are of the request's `head`.
    fn headed(&mut self, head: Head, posts: Posts<'_>) -> Step {
        match head {
            Head::Complete(answer) => self.answer(answer),
            Head::Post(posting, body) => {
                self.stage = Stage::Posting(posting, body);
                self.posted(posts);
            }
            Head::Partial => {}
            Head::Malformed => return Step::Over,
        }
        Step::More
    }

    /// Answers a pairing request once the body it declared has arrived.
    /// What it sent beyond that is not read.
    fn posted(&mut self, posts: Posts<'_>) {
        let Stage::Posting(posting, body) = &mut self.stage else {
            return;
        };
        if body.len() < posting.length {
            return;
        }
        let answer = posts(posting, &body[..posting.length]);
        self.answer(answer);
    }

    /// `answer` is on its way to the visitor from now on.
    fn answer(&mut self, answer: Answer) {
        self.stage = Stage::Answering(Sending {
            answer,
            sent: 0,
            ended: false,
        });
    }

    /// The visitor ended its side. Its connection is over, unless an
    /// answer is still on its way to it: it may have asked and then ended
    /// its side to say that it asks nothing more.
    fn end(&mut self) -> Step {
        let Stage::Answering(sending) = &mut self.stage else {
            return Step::Over;
        };
        sending.ended = true;
        Step::Wait
    }

    /// Writes once, without waiting, what comes next of an answer that is
    /// on its way. When all of it is written, ends this side of the
    /// connection, which stays until the visitor ends its side: closed
    /// while it still sends, it could lose the answer. False when the
    /// answer could not be written.
    fn send(&mut self) -> bool {
        let Stage::Answering(sending) = &mut self.stage else {
            return true;
        };
        match self
            .stream
            .write_vectored(&sending.next().map(IoSlice::new))
        {
            Ok(written) => sending.sent += written,
            Err(error) => return failed(&error) == Step::Wait,
        }
        if !sending.done() {
            return true;
        }
        self.stage = Stage::Answered;
        self.stream.shutdown(Shutdown::Write).is_ok()
    }

    /// What the visitor is waited on for: what it sends, and, while its
    /// answer is on its way, room to write more of it. Once it has ended
    /// its side it sends nothing, and only the room is waited for.
    fn interest(&self) -> Interest {
        match &self.stage {
            Stage::Answering(Sending { ended: true, .. }) => Interest::Write,
            Stage::Answering(_) => Interest::ReadWrite,
            Stage::Asking(_) | Stage::Posting(..) | Stage::Answered => Interest::Read,
        }
    }

    /// Whether the visitor's answer is still on its way.
    #[cfg(test)]
    fn answering(&self) -> bool {
        matches!(self.stage, Stage::Answering(_))
    }
}

/// What answers a pairing request that passed every check, given its body:
/// exactly the bytes it declared.
pub(crate) type Posts<'a> = &'a mut dyn FnMut(&Posting, &[u8]) -> Answer;

/// What the whole head `request` is, with `body`, the bytes that came after
/// it so far.
fn asked(request: &Request<'_>, body: &[u8], port: u16) -> Head {
    match request::asked(request, port, page::FILES, page::BUILD) {
        Asked::Answer(answer) => Head::Complete(answer),
        Asked::Post(posting) => Head::Post(posting, body.to_vec()),
    }
}

/// One visitor's turn: takes a `step` at a time until one is not
/// [`Step::More`], and [`TURN_READS`] of them at most. What is left after
/// that waits for the next turn. False when the connection is over.
pub(crate) fn turn(mut step: impl FnMut() -> Step) -> bool {
    let mut steps = (0..TURN_READS).map(|_| step());
    steps.find(|step| *step != Step::More) != Some(Step::Over)
}

/// What a read or a write that failed with `error` came to: a wait only
/// when the connection takes or gives nothing more for now.
pub(crate) fn failed(error: &io::Error) -> Step {
    if error.kind() == io::ErrorKind::WouldBlock {
        Step::Wait
    } else {
        Step::Over
    }
}

/// Every visitor's connection, oldest first.
#[derive(Debug)]
pub(crate) struct Visitors {
    visitors: VecDeque<Visitor>,
    /// The web monitor's own port, which the redirect names.
    port: u16,
}

impl Visitors {
    /// No visitors yet, of the web monitor that listens on `port`.
    pub(crate) fn of(port: u16) -> Self {
        Self {
            visitors: VecDeque::new(),
            port,
        }
    }

    /// Takes a newly accepted connection. With [`MOST`] already there, the
    /// oldest is closed to make room.
    pub(crate) fn admit(&mut self, stream: TcpStream) {
        if stream.set_nonblocking(true).is_err() {
            return;
        }
        if self.visitors.len() >= MOST {
            self.visitors.pop_front();
        }
        self.visitors.push_back(Visitor {
            stream,
            stage: Stage::Asking(Vec::new()),
        });
    }

    /// A wait slot for each visitor, in order: for bytes it sent, and,
    /// while its answer is on its way, for room to write more of it.
    pub(crate) fn watches(&self) -> impl Iterator<Item = Watch<'_>> {
        let visitors = self.visitors.iter();
        visitors.map(|visitor| Watch::new(&visitor.stream, visitor.interest()))
    }

    /// Attends to each visitor whose slot of `ready`, in the order of
    /// [`Self::watches`], says it has something to read or room for more
    /// of its answer, and drops those whose connections are over. `posts`
    /// answers each pairing request whose body has arrived.
    pub(crate) fn attend(&mut self, ready: &[bool], posts: Posts<'_>) {
        let mut ready = ready.iter().copied();
        let port = self.port;
        self.visitors.retain_mut(|visitor| {
            !ready.next().unwrap_or(false) || visitor.attend(port, &mut *posts)
        });
    }

    /// How many visitors are held.
    pub(crate) fn len(&self) -> usize {
        self.visitors.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use climon2_test_term::give_up;
    use socket2::SockRef;
    use std::net::TcpListener;

    /// The port of the web monitor these tests ask.
    const PORT: u16 = 7280;

    fn head(bytes: &[u8]) -> Head {
        super::head(bytes, PORT)
    }

    /// Attends to the one visitor, which sends no pairing request.
    fn attend(visitors: &mut Visitors) {
        visitors.attend(&[true], &mut |posting, _| panic!("{posting:?} was posted"));
    }

    /// Whether `bytes` are a whole head.
    fn whole(bytes: &[u8]) -> bool {
        matches!(head(bytes), Head::Complete(_))
    }

    /// The refusal of a head that is more than is read.
    fn too_large() -> Head {
        Head::Complete(Refusal::HEADERS.answer(true))
    }

    /// A request's head is whole at its blank line, partial before it, and
    /// anything that is not HTTP is malformed. More than 64 headers are
    /// refused as too large.
    #[test]
    fn a_head_is_whole_at_its_blank_line() {
        assert!(whole(b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n"));
        assert!(whole(b"POST /pair HTTP/1.1\r\n\r\nbody"));
        assert_eq!(head(b""), Head::Partial);
        assert_eq!(
            head(b"GET / HTTP/1.1\r\nHost: localhost\r\n"),
            Head::Partial
        );
        assert_eq!(head(b"\x16\x03\x01\x02\x00\x01\x00"), Head::Malformed);
        assert_eq!(head(b"GET / HTTP/1.1\r\nno colon\r\n\r\n"), Head::Malformed);
        let many = "X: y\r\n".repeat(HEADERS_MOST);
        let request = format!("GET /x HTTP/1.1\r\nHost: localhost\r\n{many}\r\n");
        assert_eq!(head(request.as_bytes()), too_large());
        let most = "X: y\r\n".repeat(HEADERS_MOST - 1);
        let request = format!("GET /x HTTP/1.1\r\nHost: localhost\r\n{most}\r\n");
        assert_eq!(head(request.as_bytes()), not_found());
    }

    fn not_found() -> Head {
        Head::Complete(Refusal::PATH.answer(true))
    }

    /// A pairing request with a body of `length` bytes declared, from the
    /// page of this build.
    fn pairing(length: usize) -> String {
        format!(
            "POST /pair?build={} HTTP/1.1\r\nHost: localhost:{PORT}\r\n\
             Origin: http://localhost:{PORT}\r\nSec-Fetch-Site: same-origin\r\n\
             Content-Type: application/json\r\nContent-Length: {length}\r\n\r\n",
            page::BUILD
        )
    }

    /// The head of a pairing request that passed every check names the
    /// request and holds what followed the head, which begins its body.
    #[test]
    fn a_pairing_requests_head_says_where_its_body_begins() {
        let request = pairing(9);
        let posting = Posting {
            post: crate::request::Post::Pair,
            address: format!("http://localhost:{PORT}"),
            length: 9,
        };
        for body in ["", "{\"a\":1}", "{\"a\":12}", "{\"a\":12} and more"] {
            let whole = format!("{request}{body}");
            let expected = Head::Post(posting.clone(), body.as_bytes().to_vec());
            assert_eq!(head(whole.as_bytes()), expected, "{body}");
        }
    }

    /// What the web monitor sent the visitor, once it has ended its side.
    fn sent(visitor: &mut TcpStream, visitors: &mut Visitors, posts: Posts<'_>) -> Vec<u8> {
        visitor.set_nonblocking(true).unwrap();
        let mut answer = Vec::new();
        give_up::wait_for("the answer and its end", || {
            visitors.attend(&[true], &mut *posts);
            let mut buffer = [0; READ_BYTES];
            match visitor.read(&mut buffer) {
                Ok(0) => Some(()),
                Ok(read) => {
                    answer.extend_from_slice(&buffer[..read]);
                    None
                }
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => None,
                Err(error) => panic!("{error}"),
            }
        });
        visitor.set_nonblocking(false).unwrap();
        answer
    }

    /// A pairing request is answered once the body it declared has
    /// arrived, however its bytes come, with exactly those bytes: what
    /// follows them is not part of it. It is answered once.
    #[test]
    fn a_pairing_request_is_answered_once_its_declared_body_has_arrived() {
        let body = "{\"key\":\"k\"}";
        let request = format!("{}{body} and more", pairing(body.len()));
        let answer = Refusal::OBJECT.answer(true);
        let expected = [&answer.head[..], answer.body].concat();
        for pieces in [request.len(), 1, 7] {
            let (mut visitor, mut visitors) = visited();
            let mut posted = Vec::new();
            let mut posts = |posting: &Posting, body: &[u8]| {
                posted.push((posting.clone(), body.to_vec()));
                Refusal::OBJECT.answer(true)
            };
            for piece in request.as_bytes().chunks(pieces) {
                visitor.write_all(piece).unwrap();
                visitors.attend(&[true], &mut posts);
            }
            assert_eq!(sent(&mut visitor, &mut visitors, &mut posts), expected);
            assert_eq!(posted.len(), 1, "{pieces}");
            assert_eq!(posted[0].0.length, body.len());
            assert_eq!(posted[0].1, body.as_bytes(), "{pieces}");
        }
    }

    /// A pairing request with no body is answered at its head, and one
    /// whose visitor leaves before the declared body is whole is not
    /// answered and holds no place.
    #[test]
    fn a_pairing_request_cut_short_is_not_answered() {
        let (mut visitor, mut visitors) = visited();
        visitor.write_all(pairing(0).as_bytes()).unwrap();
        let bodies = std::cell::RefCell::new(Vec::new());
        let mut posts = |_: &Posting, body: &[u8]| {
            bodies.borrow_mut().push(body.to_vec());
            Refusal::OBJECT.answer(true)
        };
        assert!(!sent(&mut visitor, &mut visitors, &mut posts).is_empty());
        assert_eq!(*bodies.borrow(), [b""]);

        let (mut visitor, mut visitors) = visited();
        let request = format!("{}{{\"key\"", pairing(9));
        visitor.write_all(request.as_bytes()).unwrap();
        give_up::wait_for("the request", || ready(&visitors).then_some(()));
        attend(&mut visitors);
        assert_eq!(visitors.len(), 1);
        assert!(!ready(&visitors), "it waits for the rest of the body");
        visitor.shutdown(Shutdown::Write).unwrap();
        assert_eq!(sent(&mut visitor, &mut visitors, &mut posts), b"");
        assert_eq!(visitors.len(), 0);
        assert_eq!(bodies.borrow().len(), 1);
    }

    /// 32 KiB of first line and headers is read, and not one byte more,
    /// whole or not: one byte more gets the refusal for that, without a
    /// body when the request is a `HEAD`. A body after the head does not
    /// count.
    #[test]
    fn a_head_over_32_kib_is_refused_as_too_large() {
        let sized = |bytes: usize| {
            let fixed = "GET /x HTTP/1.1\r\nHost: localhost\r\nX: \r\n\r\n".len();
            let filler = "a".repeat(bytes - fixed);
            format!("GET /x HTTP/1.1\r\nHost: localhost\r\nX: {filler}\r\n\r\n")
        };
        let exact = sized(HEAD_MOST);
        assert_eq!(exact.len(), 32 * 1024);
        assert_eq!(head(exact.as_bytes()), not_found());
        assert_eq!(head(format!("{exact}a body").as_bytes()), not_found());
        assert_eq!(head(&exact.as_bytes()[..HEAD_MOST - 1]), Head::Partial);
        assert_eq!(head(sized(HEAD_MOST + 1).as_bytes()), too_large());
        let partial = format!("GET / HTTP/1.1\r\nX: {}", "a".repeat(HEAD_MOST));
        assert_eq!(head(&partial.as_bytes()[..HEAD_MOST - 1]), Head::Partial);
        assert_eq!(head(&partial.as_bytes()[..HEAD_MOST]), too_large());
        let headed = sized(HEAD_MOST + 1).replacen("GET ", "HEAD ", 1);
        assert_eq!(
            head(&headed.as_bytes()[..HEAD_MOST]),
            Head::Complete(Refusal::HEADERS.answer(false))
        );
        assert_eq!(head(&vec![b'a'; HEAD_MOST - 1]), Head::Partial);
        assert_eq!(head(&vec![b'a'; HEAD_MOST]), too_large());
    }

    /// The answer to `request`, which is a whole head.
    fn answered(request: &str) -> Answer {
        match head(request.as_bytes()) {
            Head::Complete(answer) => answer,
            other => panic!("{request:?} is {other:?}"),
        }
    }

    /// A whole head is answered as the request checks say, from the page
    /// that is compiled in and with the web monitor's own port: a file of
    /// the page, the redirect or a refusal.
    #[test]
    fn a_whole_head_gets_the_checked_answer() {
        let document = page::FILES.iter().find(|file| file.path == "/").unwrap();
        let got = answered("GET / HTTP/1.1\r\nHost: localhost\r\nAccept-Encoding: br\r\n\r\n");
        assert!(got.head.starts_with(b"HTTP/1.1 200 OK\r\n"));
        assert_eq!(Some(got.body), document.brotli);
        let headed = answered("HEAD / HTTP/1.1\r\nHost: localhost\r\n\r\n");
        assert!(headed.head.starts_with(b"HTTP/1.1 200 OK\r\n"));
        assert_eq!(headed.body, b"");
        assert_eq!(
            answered("GET /x HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n"),
            crate::answers::redirect(PORT, true)
        );
        assert_eq!(
            answered("GET / HTTP/1.1\r\n\r\n"),
            Refusal::ADDRESS.answer(true)
        );
        assert_eq!(
            answered("POST / HTTP/1.1\r\nHost: localhost\r\n\r\n"),
            Refusal::PATH.answer(true)
        );
    }

    /// An answer is written head first, then body, in pieces of 64 KiB at
    /// most, and nothing is left once all of it is written.
    #[test]
    fn an_answer_is_written_in_pieces_of_64_kib_at_most() {
        static BODY: [u8; 2 * TURN_MOST + 5] = [b'b'; 2 * TURN_MOST + 5];
        let mut sending = Sending {
            answer: Answer {
                head: b"head".to_vec(),
                body: &BODY,
            },
            sent: 0,
            ended: false,
        };
        let mut pieces = Vec::new();
        while !sending.done() {
            let [head, body] = sending.next();
            pieces.push((head.len(), body.len()));
            sending.sent += head.len() + body.len();
        }
        assert_eq!(
            pieces,
            [(4, TURN_MOST - 4), (0, TURN_MOST), (0, 9)],
            "the head, then the body"
        );
        assert_eq!(sending.next(), [b"", b""]);
        // Part of a piece written: the next piece starts where it ended.
        sending.sent = 1;
        assert!(!sending.done());
        let [head, body] = sending.next();
        assert_eq!((head, body.len()), (&b"ead"[..], TURN_MOST - 3));
        sending.sent = 4 + 2 * TURN_MOST + 2;
        assert_eq!(sending.next(), [&b""[..], b"bbb"]);
        // A head longer than a piece is cut too, and the body waits.
        static LONG: [u8; 3] = [b'b'; 3];
        let mut long = Sending {
            answer: Answer {
                head: vec![b'h'; TURN_MOST + 1],
                body: &LONG,
            },
            sent: 0,
            ended: false,
        };
        let [head, body] = long.next();
        assert_eq!((head.len(), body.len()), (TURN_MOST, 0));
        long.sent = TURN_MOST;
        assert_eq!(long.next(), [&b"h"[..], b"bbb"]);
        long.sent = TURN_MOST + 4;
        assert!(long.done());
    }

    /// A visitor with the web monitor's end of its connection, which
    /// holds little that the visitor has not read.
    fn visited() -> (TcpStream, Visitors) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let visitor = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        give_up::limit_tcp_reads(&visitor);
        SockRef::from(&visitor)
            .set_recv_buffer_size(READ_BYTES)
            .unwrap();
        let stream = listener.accept().unwrap().0;
        SockRef::from(&stream)
            .set_send_buffer_size(READ_BYTES)
            .unwrap();
        let mut visitors = Visitors::of(PORT);
        visitors.admit(stream);
        (visitor, visitors)
    }

    /// Whether the wait finds something to do for the one visitor: bytes
    /// it sent, or room for more of its answer.
    fn ready(visitors: &Visitors) -> bool {
        let mut watches: Vec<_> = visitors.watches().collect();
        climon2_platform::waiting::wait(&mut watches, std::time::Duration::ZERO).unwrap();
        watches[0].ready()
    }

    /// The page's largest file: its script.
    fn script() -> &'static page::File {
        let largest = page::FILES.iter().max_by_key(|file| file.plain.len());
        largest.filter(|file| file.path.ends_with(".js")).unwrap()
    }

    /// An answer larger than a connection takes at once is written only as
    /// fast as the visitor reads it, and arrives whole. While it is on its
    /// way the visitor is watched for room to write, and not after.
    #[test]
    fn a_large_answer_is_written_as_fast_as_the_visitor_takes_it() {
        let (mut visitor, mut visitors) = visited();
        let file = script();
        let request = format!("GET {} HTTP/1.1\r\nHost: localhost\r\n\r\n", file.path);
        visitor.write_all(request.as_bytes()).unwrap();
        // The visitor reads nothing: the web monitor writes until the
        // connection takes no more, and is then no further on.
        let sent =
            |visitors: &Visitors| match &visitors.visitors.front().expect("the visitor").stage {
                Stage::Asking(_) | Stage::Posting(..) => None,
                Stage::Answering(sending) => Some(sending.sent),
                Stage::Answered => panic!("the connection took the whole answer unread"),
            };
        let mut before = None;
        let stalled = give_up::wait_for("the connection to take no more", || {
            let from = sent(&visitors);
            attend(&mut visitors);
            let now = sent(&visitors);
            // One turn writes 64 KiB at most.
            assert!(now.unwrap_or(0) - from.unwrap_or(0) <= TURN_MOST);
            let stalled = now.filter(|_| now == before);
            before = now;
            stalled
        });
        assert!(stalled > 0 && stalled < file.plain.len(), "{stalled}");
        assert!(visitors.visitors.front().unwrap().answering());
        // Now it reads, and gets the head and the whole file. Both ends
        // hold more from here on, so that the rest is not moved a few
        // kilobytes at a time.
        let roomy = file.plain.len();
        SockRef::from(&visitors.visitors.front().unwrap().stream)
            .set_send_buffer_size(roomy)
            .unwrap();
        SockRef::from(&visitor).set_recv_buffer_size(roomy).unwrap();
        let mut answer = Vec::new();
        visitor.set_nonblocking(true).unwrap();
        give_up::wait_for("the whole answer", || {
            attend(&mut visitors);
            let mut buffer = [0; READ_BYTES];
            match visitor.read(&mut buffer) {
                Ok(0) => Some(()),
                Ok(read) => {
                    answer.extend_from_slice(&buffer[..read]);
                    None
                }
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => None,
                Err(error) => panic!("{error}"),
            }
        });
        let expected = answered(&request);
        assert_eq!(answer.len(), expected.head.len() + file.plain.len());
        assert!(answer.starts_with(&expected.head));
        assert!(answer.ends_with(file.plain));
        assert_eq!(visitors.len(), 1);
        assert!(!visitors.visitors.front().unwrap().answering());
    }

    /// A visitor that ends its side once it has asked still gets its whole
    /// answer. Nothing more comes from it, so while the answer is on its
    /// way it is watched for room to write alone: the end it sent does not
    /// keep the web monitor busy. Its connection is over once it has the
    /// answer.
    #[test]
    fn a_visitor_that_ends_its_side_after_asking_still_gets_its_answer() {
        let (mut visitor, mut visitors) = visited();
        let file = script();
        let request = format!("GET {} HTTP/1.1\r\nHost: localhost\r\n\r\n", file.path);
        visitor.write_all(request.as_bytes()).unwrap();
        visitor.shutdown(Shutdown::Write).unwrap();
        // The web monitor reads the request and the end, and writes until
        // the connection takes no more. Then it has nothing to do.
        give_up::wait_for("nothing more to do for the visitor", || {
            attend(&mut visitors);
            assert_eq!(visitors.len(), 1, "the visitor lost its answer");
            (!ready(&visitors)).then_some(())
        });
        assert!(visitors.visitors.front().unwrap().answering());
        let roomy = file.plain.len();
        SockRef::from(&visitors.visitors.front().unwrap().stream)
            .set_send_buffer_size(roomy)
            .unwrap();
        SockRef::from(&visitor).set_recv_buffer_size(roomy).unwrap();
        let mut answer = Vec::new();
        visitor.set_nonblocking(true).unwrap();
        give_up::wait_for("the whole answer", || {
            attend(&mut visitors);
            let mut buffer = [0; READ_BYTES];
            match visitor.read(&mut buffer) {
                Ok(0) => Some(()),
                Ok(read) => {
                    answer.extend_from_slice(&buffer[..read]);
                    None
                }
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => None,
                Err(error) => panic!("{error}"),
            }
        });
        let expected = answered(&request);
        assert_eq!(answer.len(), expected.head.len() + file.plain.len());
        assert!(answer.starts_with(&expected.head));
        assert!(answer.ends_with(file.plain));
        // Both sides have ended: the next turn finds the connection over.
        attend(&mut visitors);
        assert_eq!(visitors.len(), 0);
    }

    /// A visitor is watched for what it sends, and for room to write only
    /// while its answer is on its way.
    #[test]
    fn a_visitor_is_watched_for_room_only_while_its_answer_is_on_its_way() {
        let (mut visitor, mut visitors) = visited();
        // Nothing sent, nothing to write: an idle connection is not ready.
        assert!(!ready(&visitors));
        let request = format!("GET {} HTTP/1.1\r\nHost: localhost\r\n\r\n", script().path);
        visitor.write_all(request.as_bytes()).unwrap();
        give_up::wait_for("the request", || ready(&visitors).then_some(()));
        attend(&mut visitors);
        // The answer is on its way and the connection has room, or will
        // once the visitor reads.
        assert!(visitors.visitors.front().unwrap().answering());
        give_up::wait_for("room for more of the answer", || {
            let _ = visitor.set_nonblocking(true);
            let _ = visitor.read(&mut [0; READ_BYTES]);
            ready(&visitors).then_some(())
        });
    }

    /// A visitor that has not ended its side is still heard while its
    /// answer is on its way: with no room to write, what it sends makes
    /// the web monitor attend to it, and is read and discarded.
    #[test]
    fn a_visitor_is_still_heard_while_its_answer_is_on_its_way() {
        let (mut visitor, mut visitors) = visited();
        let request = format!("GET {} HTTP/1.1\r\nHost: localhost\r\n\r\n", script().path);
        visitor.write_all(request.as_bytes()).unwrap();
        // The visitor reads nothing, so the connection soon takes no more.
        let stalled = |visitors: &mut Visitors| {
            attend(visitors);
            (visitors.visitors.front().unwrap().answering() && !ready(visitors)).then_some(())
        };
        give_up::wait_for("the connection to take no more", || stalled(&mut visitors));
        visitor.write_all(b"more").unwrap();
        give_up::wait_for("what the visitor sent", || ready(&visitors).then_some(()));
        // It is read, and nothing is left to do until there is room.
        give_up::wait_for("nothing more to do", || stalled(&mut visitors));
        assert_eq!(visitors.len(), 1);
    }

    /// An answer that cannot be written ends the connection.
    #[test]
    fn an_answer_that_cannot_be_written_ends_the_connection() {
        let (_visitor, mut visitors) = visited();
        let visitor = visitors.visitors.front_mut().unwrap();
        // This side of the connection is ended already, so nothing can be
        // written to it.
        visitor.stream.shutdown(Shutdown::Write).unwrap();
        visitor.stage = Stage::Answering(Sending {
            answer: answered("GET / HTTP/1.1\r\nHost: localhost\r\n\r\n"),
            sent: 0,
            ended: false,
        });
        assert!(!visitor.send());
        // With nothing on its way there is nothing to write, and it stays.
        visitor.stage = Stage::Answered;
        assert!(visitor.send());
        visitor.stage = Stage::Asking(Vec::new());
        assert!(visitor.send());
    }

    /// 64 visitors are held at once and no more: the 65th closes the
    /// oldest, and only the oldest.
    #[test]
    fn at_most_64_visitors_are_held_and_the_newest_displaces_the_oldest() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let mut visitors = Visitors::of(PORT);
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
        let mut visitors = Visitors::of(PORT);
        visitors.admit(listener.accept().unwrap().0);
        sender
            .write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n")
            .unwrap();
        // Then as much as the connection takes without being read.
        sender.set_nonblocking(true).unwrap();
        let mut sent = 0;
        while let Ok(more) = sender.write(&[b'a'; READ_BYTES]) {
            sent += more;
        }
        assert!(sent > TURN_MOST, "the connection took only {sent} bytes");
        let arrived = |visitors: &Visitors| {
            let visitor = visitors.visitors.front().expect("the visitor");
            visitor.stream.peek(&mut [0]).ok()
        };
        give_up::wait_for("the request", || arrived(&visitors));
        // Only a visitor said to have something to read is read.
        visitors.attend(&[], &mut |_, _| panic!());
        visitors.attend(&[false], &mut |_, _| panic!());
        let stage = |visitors: &Visitors| match visitors.visitors.front().unwrap().stage {
            Stage::Asking(_) | Stage::Posting(..) => "asking",
            Stage::Answering(_) => "answering",
            Stage::Answered => "answered",
        };
        assert_eq!(stage(&visitors), "asking");
        attend(&mut visitors);
        // Answered, and still there with more to discard.
        assert_eq!(visitors.len(), 1);
        assert_eq!(stage(&visitors), "answered");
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

    /// Only a read that found nothing yet, or a write that found no room
    /// yet, leaves a connection open.
    #[test]
    fn only_an_empty_read_leaves_a_connection_open() {
        let failed = |kind| failed(&io::Error::from(kind));
        assert_eq!(failed(io::ErrorKind::WouldBlock), Step::Wait);
        assert_eq!(failed(io::ErrorKind::ConnectionReset), Step::Over);
        assert_eq!(failed(io::ErrorKind::Interrupted), Step::Over);
    }
}
