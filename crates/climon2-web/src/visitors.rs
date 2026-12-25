//! The connections of visitors: everyone who reaches the web monitor and
//! has not signed in. A visitor's request is checked ([`crate::request`])
//! and gets a file of the page, the redirect to `localhost` or one fixed
//! refusal, each with the fixed headers ([`crate::answers`]).
//!
//! No visitor can make the web monitor wait or hold more than a bounded
//! amount: a connection has [`WITHIN`] from the moment it was accepted,
//! whatever it has done by then, and is then closed without a word; it is
//! only read when it has bytes, and for at most
//! [`TURN_MOST`] bytes before the others get their turn; a request's head
//! is at most [`HEAD_MOST`] bytes; an answer is written only as fast as
//! the visitor takes it, at most [`TURN_MOST`] bytes a turn, and its body
//! is the compiled-in file itself, never a copy; and at most [`MOST`]
//! visitors exist at once, the newest taking the place of the oldest. A
//! pairing request's body is read for no more than the bytes it declared,
//! [`request::BODY_MOST`] at most, and answered once those have arrived.
//!
//! A visitor that asks for the socket is still a visitor: it is sent a
//! challenge, and stays one until it has signed in ([`crate::signin`]),
//! within the same [`WITHIN`]. A good answer makes it a web view's
//! connection, which leaves this module ([`Signed`]). Any other message
//! closes the socket with "not paired", and so does every answer that
//! does not sign a browser in: none is told what was wrong. A page of
//! another build is told to reload before any challenge.
//!
//! What a visitor is refused is told to the [`Desk`], which counts it by
//! reason ([`crate::refused`]): each refusal, a connection that made room
//! for a newer one and one that reached its time without its answer.
use crate::{
    answers::{self, Answer},
    browsers::Paired,
    refused::Reason,
    request::{Addresses, Opening, Posting},
    signin::Challenge,
    socket::Socket,
};
use climon2_core::config::web::Origin;
use climon2_platform::waiting::{Interest, Watch};
use head::{Head, head};
pub(crate) use signing::Signed;
use std::{
    collections::VecDeque,
    io::{self, IoSlice, Read, Write},
    mem,
    net::{Shutdown, TcpStream},
    time::Duration,
};

mod head;
mod signing;

/// The most visitors at once (resolution #1134, item 30).
pub(crate) const MOST: usize = 64;
/// How long a visitor's connection lasts at most, from the moment it was
/// accepted (resolution #1134, items 25 and 30).
pub(crate) const WITHIN: Duration = Duration::from_secs(10);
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
    /// `answer`, of which nothing is written yet.
    fn of(answer: Answer) -> Self {
        Self {
            answer,
            sent: 0,
            ended: false,
        }
    }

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
    /// The answer that opens the socket, not yet all written, and what
    /// the visitor sent after its request. Nothing more is read from it
    /// until the answer is written.
    Upgrading(Sending, Opening, Vec<u8>),
    /// The socket of a browser that was sent its challenge and has not
    /// signed in.
    Signing(Socket, Challenge),
    /// A socket whose close is not all written yet.
    Closing(Socket),
    /// It has its answer; what it sends after that is discarded.
    Answered,
}

impl Stage {
    /// Whether the visitor is on its way to signing in: it asked for the
    /// socket and has neither signed in nor been refused.
    fn signing_in(&self) -> bool {
        matches!(self, Self::Upgrading(..) | Self::Signing(..))
    }

    /// Whether the visitor has all of its answer, so that the end of its
    /// connection takes nothing from it.
    fn answered(&self) -> bool {
        matches!(self, Self::Answered)
    }

    /// Whether the connection is a socket now: frames are read from it.
    fn socket(&self) -> bool {
        matches!(self, Self::Signing(..) | Self::Closing(_))
    }
}

/// One visitor's connection.
#[derive(Debug)]
struct Visitor {
    stream: TcpStream,
    stage: Stage,
    /// When the connection was accepted, on the monotonic clock.
    since: Duration,
    /// Which challenge it was sent ([`Signed::challenge`]), once it was.
    challenge: Option<u64>,
}

/// What attending to a visitor came to.
#[derive(Debug, Eq, PartialEq)]
enum Attended {
    /// It is still a visitor.
    Stays,
    /// Its connection is over.
    Over,
    /// It signed in as this paired browser.
    SignedIn(Paired),
}

impl Attended {
    /// A visitor that stays while `stays`, and is over otherwise.
    fn while_it(stays: bool) -> Self {
        if stays { Self::Stays } else { Self::Over }
    }
}

impl Visitor {
    /// What a turn at `now` comes to for the visitor: over when its time
    /// is up, attended to when it is `ready`, and otherwise as it was.
    fn attended(
        &mut self,
        ready: bool,
        now: Duration,
        addresses: &Addresses,
        desk: &mut dyn Desk,
    ) -> Attended {
        if now.saturating_sub(self.since) >= WITHIN {
            self.cut(Reason::Deadline, desk);
            Attended::Over
        } else if ready {
            self.attend(addresses, desk)
        } else {
            Attended::Stays
        }
    }

    /// The connection is ended for `reason`, which is none of the
    /// visitor's own doing now. It is counted unless the visitor has all
    /// of its answer.
    fn cut(&self, reason: Reason, desk: &mut dyn Desk) {
        if !self.stage.answered() {
            desk.refused(reason);
        }
    }

    /// Reads what the visitor has sent, without waiting for more and for
    /// no more than a turn's worth, answers its request once the head is
    /// whole, and writes what the visitor takes of the answer. Once its
    /// connection is a socket, its messages are read instead. `desk`
    /// answers a pairing request and judges an answer to a challenge.
    fn attend(&mut self, addresses: &Addresses, desk: &mut dyn Desk) -> Attended {
        if self.stage.socket() {
            return self.converse(desk);
        }
        let mut buffer = [u8::default(); READ_BYTES];
        if turn(|| self.read(&mut buffer, addresses, desk)) && self.send() {
            self.upgraded(desk)
        } else {
            Attended::Over
        }
    }

    /// Reads once, without waiting, and takes what was read. Nothing is
    /// read while the answer that opens the socket is on its way: what
    /// the visitor sends then is the socket's to read.
    fn read(&mut self, buffer: &mut [u8], addresses: &Addresses, desk: &mut dyn Desk) -> Step {
        if matches!(self.stage, Stage::Upgrading(..)) {
            return Step::Wait;
        }
        match self.stream.read(buffer) {
            Ok(read) => self.take(&buffer[..read], addresses, desk),
            Err(error) => failed(&error),
        }
    }

    /// Takes `bytes` the visitor sent: none when it ended its side.
    fn take(&mut self, bytes: &[u8], addresses: &Addresses, desk: &mut dyn Desk) -> Step {
        if bytes.is_empty() {
            return self.end();
        }
        match &mut self.stage {
            Stage::Asking(asked) => {
                asked.extend_from_slice(bytes);
                let head = head(asked, addresses);
                return self.headed(head, desk);
            }
            Stage::Posting(_, body) => {
                body.extend_from_slice(bytes);
                self.posted(desk);
            }
            // What it sends once it is answered is discarded.
            _ => {}
        }
        Step::More
    }

    /// Acts on what the bytes read so far are of the request's `head`. A
    /// refusal is counted, and so is what is no request, which ends the
    /// connection.
    fn headed(&mut self, head: Head, desk: &mut dyn Desk) -> Step {
        let head = match head {
            Head::Malformed => {
                desk.refused(Reason::NotHttp);
                return Step::Over;
            }
            Head::Refused(reason, answer) => {
                desk.refused(reason);
                Head::Complete(answer)
            }
            head => head,
        };
        self.begin(head, desk);
        Step::More
    }

    /// Begins what the request's `head` asks for, once it is whole.
    fn begin(&mut self, head: Head, desk: &mut dyn Desk) {
        match head {
            Head::Complete(answer) | Head::Refused(_, answer) => self.answer(answer),
            Head::Post(posting, body) => {
                self.stage = Stage::Posting(posting, body);
                self.posted(desk);
            }
            Head::Socket(opening, early) => {
                let sending = Sending::of(answers::switching(&opening.accept));
                self.stage = Stage::Upgrading(sending, opening, early);
            }
            Head::Partial | Head::Malformed => {}
        }
    }

    /// Answers a pairing request once the body it declared has arrived.
    /// What it sent beyond that is not read.
    fn posted(&mut self, desk: &mut dyn Desk) {
        let Stage::Posting(posting, body) = &mut self.stage else {
            return;
        };
        if body.len() < posting.length {
            return;
        }
        let answer = desk.post(posting, &body[..posting.length]);
        self.answer(answer);
    }

    /// `answer` is on its way to the visitor from now on.
    fn answer(&mut self, answer: Answer) {
        self.stage = Stage::Answering(Sending::of(answer));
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
    /// while it still sends, it could lose the answer. The answer that
    /// opens the socket ends nothing. False when the answer could not be
    /// written.
    fn send(&mut self) -> bool {
        let (Stage::Answering(sending) | Stage::Upgrading(sending, ..)) = &mut self.stage else {
            return true;
        };
        match self
            .stream
            .write_vectored(&sending.next().map(IoSlice::new))
        {
            Ok(written) => sending.sent += written,
            Err(error) => return failed(&error) == Step::Wait,
        }
        if !sending.done() || self.stage.signing_in() {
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
            Stage::Answering(Sending { ended: true, .. })
            | Stage::Upgrading(..)
            | Stage::Closing(_) => Interest::Write,
            Stage::Answering(_) => Interest::ReadWrite,
            Stage::Signing(socket, _) if socket.unsent() => Interest::ReadWrite,
            Stage::Asking(_) | Stage::Posting(..) | Stage::Signing(..) | Stage::Answered => {
                Interest::Read
            }
        }
    }

    /// Whether its socket may hold a message that is to be read, which
    /// the connection gives no sign of. Only a visitor that has its
    /// challenge is read from its socket.
    fn held(&self) -> bool {
        matches!(&self.stage, Stage::Signing(socket, _) if socket.may_hold_more())
    }

    /// Whether the visitor's answer is still on its way.
    #[cfg(test)]
    fn answering(&self) -> bool {
        matches!(self.stage, Stage::Answering(_))
    }
}

/// What the visitors are attended with: the pairing and the paired
/// browsers of the web monitor.
pub(crate) trait Desk {
    /// The answer to a pairing request that passed every check, given
    /// its body: exactly the bytes it declared.
    fn post(&mut self, posting: &Posting, body: &[u8]) -> Answer;

    /// A new challenge for a connection whose request came to `address`.
    fn challenge(&mut self, address: &str) -> io::Result<Challenge>;

    /// The paired browser that the message `answer` signs in on the
    /// connection that was sent `challenge`.
    fn admits(&mut self, challenge: &Challenge, answer: &str) -> Option<Paired>;

    /// A visitor was refused, or its connection ended, for `reason`.
    fn refused(&mut self, reason: Reason);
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
    /// The addresses the web monitor is served at, which every request is
    /// held to.
    addresses: Addresses,
    /// How many of them were sent a challenge so far.
    challenges: u64,
}

impl Visitors {
    /// No visitors yet, of the web monitor that is served at `addresses`.
    pub(crate) fn of(addresses: Addresses) -> Self {
        Self {
            visitors: VecDeque::new(),
            addresses,
            challenges: 0,
        }
    }

    /// The public address `address` is not served any more: a request that
    /// names it is refused from now on.
    pub(crate) fn withdraws(&mut self, address: &Origin) {
        self.addresses.withdraws(address);
    }

    /// Takes a connection that was accepted at `now`, on the monotonic
    /// clock. With [`MOST`] already there, the oldest is closed to make
    /// room, which `desk` is told unless that one had its answer.
    pub(crate) fn admit(&mut self, stream: TcpStream, now: Duration, desk: &mut dyn Desk) {
        if stream.set_nonblocking(true).is_err() {
            return;
        }
        if self.visitors.len() >= MOST
            && let Some(oldest) = self.visitors.pop_front()
        {
            oldest.cut(Reason::Displaced, desk);
        }
        self.visitors.push_back(Visitor {
            stream,
            stage: Stage::Asking(Vec::new()),
            since: now,
            challenge: None,
        });
    }

    /// A wait slot for each visitor, in order: for bytes it sent, and,
    /// while its answer is on its way, for room to write more of it.
    pub(crate) fn watches(&self) -> impl Iterator<Item = Watch<'_>> {
        let visitors = self.visitors.iter();
        visitors.map(|visitor| Watch::new(&visitor.stream, visitor.interest()))
    }

    /// For each visitor, in the order of [`Self::watches`]: whether it
    /// is to be attended to without waiting for its connection, because
    /// its socket may hold a message that was read already.
    pub(crate) fn held(&self) -> impl Iterator<Item = bool> {
        self.visitors.iter().map(Visitor::held)
    }

    /// Attends to each visitor whose slot of `ready`, in the order of
    /// [`Self::watches`], says it has something to read or room for more
    /// of its answer, and drops those whose connections are over. `desk`
    /// answers each pairing request whose body has arrived and judges
    /// each answer to a challenge. Gives the connections that signed in,
    /// which are no visitors' any more.
    ///
    /// First, a connection that is still a visitor's [`WITHIN`] after it
    /// was accepted, at `now` on the monotonic clock, is closed without a
    /// word, whatever it has sent.
    pub(crate) fn attend(
        &mut self,
        ready: &[bool],
        now: Duration,
        desk: &mut dyn Desk,
    ) -> Vec<Signed> {
        let mut ready = ready.iter().copied();
        let addresses = &self.addresses;
        let mut signed = Vec::new();
        for mut visitor in mem::take(&mut self.visitors) {
            let ready = ready.next().unwrap_or(false);
            let attended = visitor.attended(ready, now, addresses, desk);
            visitor.counts(&mut self.challenges);
            match attended {
                Attended::Stays => self.visitors.push_back(visitor),
                Attended::Over => {}
                Attended::SignedIn(browser) => signed.extend(visitor.signed(browser)),
            }
        }
        signed
    }

    /// How many visitors are held.
    pub(crate) fn len(&self) -> usize {
        self.visitors.len()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::{
        head::tests::{answered, pairing},
        *,
    };
    use crate::signin::tests::{HERE, NONCE, paired_at};
    use crate::{answers::Refusal, page};
    use climon2_test_term::give_up;
    use socket2::SockRef;
    use std::net::TcpListener;

    /// The port of the web monitor these tests ask.
    pub(crate) const PORT: u16 = 7280;

    /// When these tests' visitors are accepted, and when they are
    /// attended to unless a test says otherwise.
    const AT: Duration = Duration::from_secs(50);

    /// A desk whose pairing requests `posts` answers. Every challenge has
    /// the nonce [`NONCE`], and the one paired browser is the example key
    /// at [`HERE`].
    pub(crate) struct Posts<F>(F, pub(crate) Vec<Reason>);

    impl<F: FnMut(&Posting, &[u8]) -> Answer> Desk for Posts<F> {
        fn post(&mut self, posting: &Posting, body: &[u8]) -> Answer {
            (self.0)(posting, body)
        }

        fn challenge(&mut self, address: &str) -> io::Result<Challenge> {
            Ok(Challenge::new(NONCE, address))
        }

        fn admits(&mut self, challenge: &Challenge, answer: &str) -> Option<Paired> {
            challenge.admits(answer, &[paired_at(HERE, "Mine")])
        }

        fn refused(&mut self, reason: Reason) {
            self.1.push(reason);
        }
    }

    /// A pairing request that no test here expects.
    fn unposted(posting: &Posting, _: &[u8]) -> Answer {
        panic!("{posting:?} was posted")
    }

    /// A desk that is asked for no pairing, which keeps what it is told of
    /// refusals, in order.
    pub(crate) fn desk() -> Posts<fn(&Posting, &[u8]) -> Answer> {
        Posts(unposted, Vec::new())
    }

    /// Attends to the one visitor, which sends no pairing request.
    fn attend(visitors: &mut Visitors) {
        let signed = visitors.attend(&[true], AT, &mut desk());
        assert!(signed.is_empty());
    }

    /// What the web monitor sent the visitor, once it has ended its side.
    fn sent(visitor: &mut TcpStream, visitors: &mut Visitors, desk: &mut dyn Desk) -> Vec<u8> {
        visitor.set_nonblocking(true).unwrap();
        let mut answer = Vec::new();
        give_up::wait_for("the answer and its end", || {
            visitors.attend(&[true], AT, &mut *desk);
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
            let posting = |posting: &Posting, body: &[u8]| {
                posted.push((posting.clone(), body.to_vec()));
                Refusal::OBJECT.answer(true)
            };
            let mut posts = Posts(posting, Vec::new());
            for piece in request.as_bytes().chunks(pieces) {
                visitor.write_all(piece).unwrap();
                visitors.attend(&[true], AT, &mut posts);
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
        let posting = |_: &Posting, body: &[u8]| {
            bodies.borrow_mut().push(body.to_vec());
            Refusal::OBJECT.answer(true)
        };
        let mut posts = Posts(posting, Vec::new());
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
        assert_eq!(posts.1, [], "the desk counts what it refuses itself");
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
        let mut visitors = Visitors::of(Addresses::new(PORT, &[]));
        visitors.admit(stream, AT, &mut desk());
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
                stage => panic!("the connection took the whole answer unread: {stage:?}"),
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

    /// M30, M39: 64 visitors are held at once and no more: the 65th closes
    /// the oldest, and only the oldest, which is counted as displaced. One
    /// that had all of its answer is displaced without being counted.
    #[test]
    fn at_most_64_visitors_are_held_and_the_newest_displaces_the_oldest() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let mut visitors = Visitors::of(Addresses::new(PORT, &[]));
        let mut desk = desk();
        let mut connect = |visitors: &mut Visitors| {
            let visitor = TcpStream::connect(address).unwrap();
            give_up::limit_tcp_reads(&visitor);
            visitors.admit(listener.accept().unwrap().0, AT, &mut desk);
            (visitor, visitors.len(), desk.1.clone())
        };
        let mut held: Vec<_> = (1..=MOST)
            .map(|count| {
                let (visitor, len, counted) = connect(&mut visitors);
                assert_eq!((len, counted), (count, vec![]));
                visitor
            })
            .collect();
        visitors.visitors[1].stage = Stage::Answered;
        let (_newest, len, counted) = connect(&mut visitors);
        assert_eq!((len, counted), (MOST, vec![Reason::Displaced]));
        // The oldest was closed: its read ends. The second oldest was not:
        // its read finds nothing yet.
        assert_eq!(held[0].read(&mut [0]).unwrap(), 0);
        held[1].set_nonblocking(true).unwrap();
        let open = held[1].read(&mut [0]).unwrap_err();
        assert_eq!(open.kind(), io::ErrorKind::WouldBlock);
        // The second oldest has its answer, and is not counted.
        let (_newer, len, counted) = connect(&mut visitors);
        assert_eq!((len, counted), (MOST, vec![Reason::Displaced]));
        held[1].set_nonblocking(false).unwrap();
        assert_eq!(held[1].read(&mut [0]).unwrap(), 0);
    }

    /// D5: a request that is refused is counted as the check it failed,
    /// what is no HTTP request is counted too, and a request that is
    /// answered is counted as nothing.
    #[test]
    fn a_refused_request_is_counted_by_its_reason() {
        for (request, counted) in [
            (
                &b"GET /nothing HTTP/1.1\r\nHost: localhost\r\n\r\n"[..],
                vec![Reason::Path],
            ),
            (
                b"GET / HTTP/1.1\r\nHost: example.com\r\n\r\n",
                vec![Reason::Address],
            ),
            (b"\x16\x03\x01\x02\x00\x01\x00", vec![Reason::NotHttp]),
            (b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n", vec![]),
            (b"GET / HTTP/1.1\r\nHost: localhost\r\n", vec![]),
        ] {
            let (mut visitor, mut visitors) = visited();
            visitor.write_all(request).unwrap();
            visitor.shutdown(Shutdown::Write).unwrap();
            let mut desk = desk();
            sent(&mut visitor, &mut visitors, &mut desk);
            assert_eq!(desk.1, counted, "{:?}", String::from_utf8_lossy(request));
        }
    }

    /// A visitor that sends without end is read for a turn's worth and no
    /// more, so it cannot keep the web monitor from the others or from its
    /// stop. The rest is still there for the next turn.
    #[test]
    fn a_visitor_is_read_for_one_turns_worth_at_a_time() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut sender = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let mut visitors = Visitors::of(Addresses::new(PORT, &[]));
        visitors.admit(listener.accept().unwrap().0, AT, &mut desk());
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
        visitors.attend(&[], AT, &mut desk());
        visitors.attend(&[false], AT, &mut desk());
        let stage = |visitors: &Visitors| match visitors.visitors.front().unwrap().stage {
            Stage::Asking(_) | Stage::Posting(..) => "asking",
            Stage::Answering(_) => "answering",
            Stage::Answered => "answered",
            _ => "a socket",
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
