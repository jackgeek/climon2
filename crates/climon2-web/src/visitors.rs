//! The connections of visitors: everyone who reaches the web monitor
//! without a credential, which so far is everyone. A visitor's request for
//! a file of the page gets that file ([`crate::page`]), and any other
//! request gets one fixed refusal. The request checks and the fixed
//! headers arrive with
//! [#1331](https://github.com/jackgeek/climon2/issues/1331).
//!
//! No visitor can make the web monitor wait or hold more than a bounded
//! amount: a connection is only read when it has bytes, and for at most
//! [`TURN_MOST`] bytes before the others get their turn; a request's head
//! is at most [`HEAD_MOST`] bytes; an answer is written only as fast as
//! the visitor takes it, at most [`TURN_MOST`] bytes a turn, and its body
//! is the compiled-in file itself, never a copy; and at most [`MOST`]
//! visitors exist at once, the newest taking the place of the oldest.
use crate::page::{self, Accepts, Answer};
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
const HEADERS_MOST: usize = 64;
const READ_BYTES: usize = 4096;
/// The most reads of one visitor in one turn.
const TURN_READS: usize = 16;
/// The most bytes read from one visitor, and the most written to it,
/// before the others get their turn.
pub(crate) const TURN_MOST: usize = TURN_READS * READ_BYTES;

/// The one answer to every request that is not for a file of the page. It
/// repeats nothing from the request.
pub(crate) const REFUSAL: &[u8] = b"HTTP/1.1 404 Not Found\r\n\
    Content-Type: text/plain; charset=utf-8\r\n\
    Content-Length: 10\r\n\
    Connection: close\r\n\
    \r\n\
    Not found\n";

/// What the bytes read so far are of a request's first line and headers.
#[derive(Debug, Eq, PartialEq)]
enum Head {
    /// The whole head, and the answer to its request.
    Complete(Answer),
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
    let mut request = httparse::Request::new(&mut headers);
    match request.parse(bytes) {
        Ok(httparse::Status::Complete(length)) if length <= HEAD_MOST => {
            Head::Complete(answer(&request))
        }
        Ok(httparse::Status::Partial) if bytes.len() < HEAD_MOST => Head::Partial,
        _ => Head::Malformed,
    }
}

/// The answer to a request whose head is whole: the file of the page it
/// names, in a coding it accepts, or the fixed refusal.
fn answer(request: &httparse::Request<'_, '_>) -> Answer {
    let mut accepts = Accepts::default();
    let codings = request
        .headers
        .iter()
        .filter(|header| header.name.eq_ignore_ascii_case("Accept-Encoding"));
    for value in codings.filter_map(|header| std::str::from_utf8(header.value).ok()) {
        accepts.read(value);
    }
    let (method, path) = (request.method.unwrap_or(""), request.path.unwrap_or(""));
    page::answer(page::FILES, method, path, accepts).unwrap_or(Answer {
        head: REFUSAL.to_vec(),
        body: b"",
    })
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
    /// the connection is over.
    fn attend(&mut self) -> bool {
        let mut buffer = [u8::default(); READ_BYTES];
        turn(|| self.read(&mut buffer)) && self.send()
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
            return self.end();
        }
        let Stage::Asking(asked) = &mut self.stage else {
            return Step::More;
        };
        asked.extend_from_slice(bytes);
        match head(asked) {
            Head::Complete(answer) => {
                self.stage = Stage::Answering(Sending {
                    answer,
                    sent: 0,
                    ended: false,
                });
                Step::More
            }
            Head::Partial => Step::More,
            Head::Malformed => Step::Over,
        }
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
            Stage::Asking(_) | Stage::Answered => Interest::Read,
        }
    }

    /// Whether the visitor's answer is still on its way.
    #[cfg(test)]
    fn answering(&self) -> bool {
        matches!(self.stage, Stage::Answering(_))
    }
}

/// One visitor's turn: takes a `step` at a time until one is not
/// [`Step::More`], and [`TURN_READS`] of them at most. What is left after
/// that waits for the next turn. False when the connection is over.
fn turn(mut step: impl FnMut() -> Step) -> bool {
    let mut steps = (0..TURN_READS).map(|_| step());
    steps.find(|step| *step != Step::More) != Some(Step::Over)
}

/// What a read or a write that failed with `error` came to: a wait only
/// when the connection takes or gives nothing more for now.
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
            stage: Stage::Asking(Vec::new()),
        });
    }

    /// A wait slot for each visitor, in order: for bytes it sent, and,
    /// while its answer is on its way, for room to write more of it.
    pub(crate) fn watches(&self) -> impl Iterator<Item = Watch<'_>> {
        self.0
            .iter()
            .map(|visitor| Watch::new(&visitor.stream, visitor.interest()))
    }

    /// Attends to each visitor whose slot of `ready`, in the order of
    /// [`Self::watches`], says it has something to read or room for more
    /// of its answer, and drops those whose connections are over.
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
    use socket2::SockRef;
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

    /// Whether `bytes` are a whole head.
    fn whole(bytes: &[u8]) -> bool {
        matches!(head(bytes), Head::Complete(_))
    }

    /// A request's head is whole at its blank line, partial before it, and
    /// anything that is not HTTP is malformed.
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
        let many = "X: y\r\n".repeat(HEADERS_MOST + 1);
        let request = format!("GET / HTTP/1.1\r\n{many}\r\n");
        assert_eq!(head(request.as_bytes()), Head::Malformed);
        let most = "X: y\r\n".repeat(HEADERS_MOST);
        let request = format!("GET / HTTP/1.1\r\n{most}\r\n");
        assert!(whole(request.as_bytes()));
        // 32 KiB is read, and not one byte more, whole or not. A body
        // after it does not count.
        let sized = |bytes: usize| {
            let fixed = "GET / HTTP/1.1\r\nX: \r\n\r\n".len();
            format!("GET / HTTP/1.1\r\nX: {}\r\n\r\n", "a".repeat(bytes - fixed))
        };
        let exact = sized(HEAD_MOST);
        assert!(whole(exact.as_bytes()));
        assert!(whole(format!("{exact}a body").as_bytes()));
        assert_eq!(head(&exact.as_bytes()[..HEAD_MOST - 1]), Head::Partial);
        assert_eq!(head(sized(HEAD_MOST + 1).as_bytes()), Head::Malformed);
        assert_eq!(head(&vec![b'a'; HEAD_MOST - 1]), Head::Partial);
        assert_eq!(head(&vec![b'a'; HEAD_MOST]), Head::Malformed);
    }

    /// The answer to `request`, which is a whole head.
    fn answered(request: &str) -> Answer {
        match head(request.as_bytes()) {
            Head::Complete(answer) => answer,
            other => panic!("{request:?} is {other:?}"),
        }
    }

    /// The document's bytes in each form, as the page holds them.
    fn document() -> &'static page::File {
        page::FILES.iter().find(|file| file.path == "/").unwrap()
    }

    /// A request for a file of the page is answered with it. A request for
    /// anything else, or with another method, gets the fixed refusal and
    /// no body.
    #[test]
    fn a_request_for_a_file_of_the_page_is_answered_with_it() {
        let got = answered("GET / HTTP/1.1\r\nHost: localhost\r\n\r\n");
        assert!(got.head.starts_with(b"HTTP/1.1 200 OK\r\n"));
        assert_eq!(got.body, document().plain);
        let head = answered("HEAD / HTTP/1.1\r\n\r\n");
        assert_eq!((head.head, head.body), (got.head, &b""[..]));
        for refused in [
            "POST / HTTP/1.1\r\n\r\n",
            "GET /nothing HTTP/1.1\r\n\r\n",
            "GET /?x HTTP/1.1\r\n\r\n",
            "GET http://localhost/ HTTP/1.1\r\n\r\n",
            "OPTIONS * HTTP/1.1\r\n\r\n",
        ] {
            let answer = answered(refused);
            assert_eq!(
                (&answer.head[..], answer.body),
                (REFUSAL, &b""[..]),
                "{refused}"
            );
        }
    }

    /// The compressed copy a request gets is the one its `Accept-Encoding`
    /// headers accept, whatever the header's case and however many there
    /// are. A value that is not text accepts nothing.
    #[test]
    fn a_request_gets_the_copy_its_headers_accept() {
        let body = |headers: &str| answered(&format!("GET / HTTP/1.1\r\n{headers}\r\n")).body;
        let file = document();
        let (brotli, gzip) = (file.brotli.unwrap(), file.gzip.unwrap());
        assert_eq!(body(""), file.plain);
        assert_eq!(
            body("Accept: br\r\nX-Accept-Encoding: gzip\r\n"),
            file.plain
        );
        assert_eq!(body("Accept-Encoding: gzip, deflate, br\r\n"), brotli);
        assert_eq!(body("accept-encoding: gzip\r\n"), gzip);
        assert_eq!(
            body("ACCEPT-ENCODING: gzip\r\nAccept-Encoding: br\r\n"),
            brotli
        );
        assert_eq!(
            body("Accept-Encoding: br\r\nAccept-Encoding: br;q=0\r\n"),
            file.plain
        );
        let request = b"GET / HTTP/1.1\r\nAccept-Encoding: br\xff\r\nAccept-Encoding: gzip\r\n\r\n";
        let Head::Complete(answer) = head(request) else {
            panic!("not whole");
        };
        assert_eq!(answer.body, gzip);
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
        let mut visitors = Visitors::default();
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
        let request = format!("GET {} HTTP/1.1\r\n\r\n", file.path);
        visitor.write_all(request.as_bytes()).unwrap();
        // The visitor reads nothing: the web monitor writes until the
        // connection takes no more, and is then no further on.
        let sent = |visitors: &Visitors| match &visitors.0.front().expect("the visitor").stage {
            Stage::Asking(_) => None,
            Stage::Answering(sending) => Some(sending.sent),
            Stage::Answered => panic!("the connection took the whole answer unread"),
        };
        let mut before = None;
        let stalled = give_up::wait_for("the connection to take no more", || {
            let from = sent(&visitors);
            visitors.attend(&[true]);
            let now = sent(&visitors);
            // One turn writes 64 KiB at most.
            assert!(now.unwrap_or(0) - from.unwrap_or(0) <= TURN_MOST);
            let stalled = now.filter(|_| now == before);
            before = now;
            stalled
        });
        assert!(stalled > 0 && stalled < file.plain.len(), "{stalled}");
        assert!(visitors.0.front().unwrap().answering());
        // Now it reads, and gets the head and the whole file. Both ends
        // hold more from here on, so that the rest is not moved a few
        // kilobytes at a time.
        let roomy = file.plain.len();
        SockRef::from(&visitors.0.front().unwrap().stream)
            .set_send_buffer_size(roomy)
            .unwrap();
        SockRef::from(&visitor).set_recv_buffer_size(roomy).unwrap();
        let mut answer = Vec::new();
        visitor.set_nonblocking(true).unwrap();
        give_up::wait_for("the whole answer", || {
            visitors.attend(&[true]);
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
        assert!(!visitors.0.front().unwrap().answering());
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
        let request = format!("GET {} HTTP/1.1\r\n\r\n", file.path);
        visitor.write_all(request.as_bytes()).unwrap();
        visitor.shutdown(Shutdown::Write).unwrap();
        // The web monitor reads the request and the end, and writes until
        // the connection takes no more. Then it has nothing to do.
        give_up::wait_for("nothing more to do for the visitor", || {
            visitors.attend(&[true]);
            assert_eq!(visitors.len(), 1, "the visitor lost its answer");
            (!ready(&visitors)).then_some(())
        });
        assert!(visitors.0.front().unwrap().answering());
        let roomy = file.plain.len();
        SockRef::from(&visitors.0.front().unwrap().stream)
            .set_send_buffer_size(roomy)
            .unwrap();
        SockRef::from(&visitor).set_recv_buffer_size(roomy).unwrap();
        let mut answer = Vec::new();
        visitor.set_nonblocking(true).unwrap();
        give_up::wait_for("the whole answer", || {
            visitors.attend(&[true]);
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
        visitors.attend(&[true]);
        assert_eq!(visitors.len(), 0);
    }

    /// A visitor is watched for what it sends, and for room to write only
    /// while its answer is on its way.
    #[test]
    fn a_visitor_is_watched_for_room_only_while_its_answer_is_on_its_way() {
        let (mut visitor, mut visitors) = visited();
        // Nothing sent, nothing to write: an idle connection is not ready.
        assert!(!ready(&visitors));
        let request = format!("GET {} HTTP/1.1\r\n\r\n", script().path);
        visitor.write_all(request.as_bytes()).unwrap();
        give_up::wait_for("the request", || ready(&visitors).then_some(()));
        visitors.attend(&[true]);
        // The answer is on its way and the connection has room, or will
        // once the visitor reads.
        assert!(visitors.0.front().unwrap().answering());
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
        let request = format!("GET {} HTTP/1.1\r\n\r\n", script().path);
        visitor.write_all(request.as_bytes()).unwrap();
        // The visitor reads nothing, so the connection soon takes no more.
        let stalled = |visitors: &mut Visitors| {
            visitors.attend(&[true]);
            (visitors.0.front().unwrap().answering() && !ready(visitors)).then_some(())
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
        let visitor = visitors.0.front_mut().unwrap();
        // This side of the connection is ended already, so nothing can be
        // written to it.
        visitor.stream.shutdown(Shutdown::Write).unwrap();
        visitor.stage = Stage::Answering(Sending {
            answer: answered("GET / HTTP/1.1\r\n\r\n"),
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
        let stage = |visitors: &Visitors| match visitors.0.front().unwrap().stage {
            Stage::Asking(_) => "asking",
            Stage::Answering(_) => "answering",
            Stage::Answered => "answered",
        };
        assert_eq!(stage(&visitors), "asking");
        visitors.attend(&[true]);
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
