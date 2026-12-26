//! A visitor whose request opened the socket: its challenge, the answer
//! that signs it in, and the close that every other answer gets. The
//! rules are the parent module's.
use super::{Attended, Desk, Stage, TURN_READS, Visitor};
use crate::{
    browsers::Paired,
    refused::Reason,
    request::Opening,
    signin::Challenge,
    socket::{Heard, Socket, close},
};
use std::{
    mem,
    net::{Shutdown, TcpStream},
    time::Duration,
};

/// A connection that signed in: a paired browser's web view, from here on
/// ([`crate::views`]).
#[derive(Debug)]
pub(crate) struct Signed {
    pub(crate) stream: TcpStream,
    pub(crate) socket: Socket,
    /// The paired browser it signed in as, with the address it signed in
    /// at.
    pub(crate) browser: Paired,
    /// When its connection was accepted, on the monotonic clock.
    pub(crate) since: Duration,
    /// Which challenge of this web monitor's it answered, counted from the
    /// first. It says which of a page's connections is the newer one
    /// (`crate::views::seats`).
    pub(crate) challenge: u64,
}

/// The paired browser that `answer` signs in on the connection that was
/// sent `challenge`, as `desk` judges it. An answer that signs nobody in is
/// counted.
fn judged(desk: &mut dyn Desk, challenge: &Challenge, answer: &str) -> Option<Paired> {
    let admitted = desk.admits(challenge, answer);
    if admitted.is_none() {
        desk.refused(Reason::NotPaired);
    }
    admitted
}

/// The answer to a challenge that `heard` holds: its text, and none for
/// anything that is no text.
fn said(heard: &Heard) -> &str {
    match heard {
        Heard::Said(answer) => answer,
        _ => "",
    }
}

/// A socket that `heard` its visitor leave, or begin a message that is too
/// long, is over. One that is too long is no answer of a paired browser's,
/// and is counted as one that signs nobody in.
fn gone(heard: &Heard, desk: &mut dyn Desk) -> Attended {
    if *heard == Heard::TooLong {
        desk.refused(Reason::NotPaired);
    }
    Attended::Over
}

impl Visitor {
    /// Opens the socket once the answer that upgrades the connection is
    /// all written.
    pub(super) fn upgraded(&mut self, desk: &mut dyn Desk) -> Attended {
        match mem::replace(&mut self.stage, Stage::Answered) {
            Stage::Upgrading(sending, opening, early) if sending.done() => {
                self.opened(&opening, early, desk)
            }
            stage => {
                self.stage = stage;
                Attended::Stays
            }
        }
    }

    /// The socket is open, and `early` came after the request. A page of
    /// another build is told to reload, before anything else is sent. A
    /// page of this build is sent a challenge of its own, and what it
    /// sent already is read.
    fn opened(&mut self, opening: &Opening, early: Vec<u8>, desk: &mut dyn Desk) -> Attended {
        let mut socket = Socket::after(early);
        if !opening.current {
            desk.refused(Reason::Build);
            return self.part(socket, close::RELOAD);
        }
        let Ok(challenge) = desk.challenge(&opening.address) else {
            return Attended::Over;
        };
        if !socket.say(&self.stream, challenge.message()) {
            return Attended::Over;
        }
        self.stage = Stage::Signing(socket, challenge);
        self.converse(desk)
    }

    /// Closes `socket` with `code`. The connection then stays, as after
    /// an answer, until the visitor ends its side.
    fn part(&mut self, mut socket: Socket, code: u16) -> Attended {
        if !socket.close(&self.stream, code) {
            return Attended::Over;
        }
        self.stage = Stage::Closing(socket);
        self.converse_closing()
    }

    /// Writes what is left of a close. When all of it is written, ends
    /// this side of the connection.
    fn converse_closing(&mut self) -> Attended {
        let Stage::Closing(socket) = &mut self.stage else {
            return Attended::Stays;
        };
        if !socket.flush(&self.stream) {
            return Attended::Over;
        }
        if socket.unsent() {
            return Attended::Stays;
        }
        self.stage = Stage::Answered;
        Attended::while_it(self.stream.shutdown(Shutdown::Write).is_ok())
    }

    /// Attends to a socket: writes what waits to be written, and reads
    /// the first message a browser that has its challenge sends, which
    /// either signs it in or closes the socket with "not paired".
    pub(super) fn converse(&mut self, desk: &mut dyn Desk) -> Attended {
        let Stage::Signing(socket, challenge) = &mut self.stage else {
            return self.converse_closing();
        };
        if !socket.flush(&self.stream) {
            return Attended::Over;
        }
        let stream = &self.stream;
        let mut heard = (0..TURN_READS).map(|_| socket.hear(stream));
        match heard.find(|heard| *heard != Heard::Quiet) {
            // A binary message answers the challenge as no text does.
            Some(heard @ (Heard::Said(_) | Heard::Bytes(_))) => {
                let admitted = judged(desk, challenge, said(&heard));
                self.answered(admitted)
            }
            Some(heard @ (Heard::Over | Heard::TooLong)) => gone(&heard, desk),
            _ => Attended::Stays,
        }
    }

    /// The browser answered its challenge, and signs in as `admitted`.
    /// When that is nobody, its socket closes with "not paired".
    fn answered(&mut self, admitted: Option<Paired>) -> Attended {
        if let Some(browser) = admitted {
            return Attended::SignedIn(browser);
        }
        match mem::replace(&mut self.stage, Stage::Answered) {
            Stage::Signing(socket, _) => self.part(socket, close::NOT_PAIRED),
            _ => Attended::Over,
        }
    }

    /// Counts its challenge among the `challenges` sent before, in the turn
    /// in which it was sent.
    pub(super) fn counts(&mut self, challenges: &mut u64) {
        if self.challenge.is_none() && matches!(self.stage, Stage::Signing(..)) {
            *challenges += 1;
            self.challenge = Some(*challenges);
        }
    }

    /// The connection of this visitor, which signed in as `browser`.
    pub(super) fn signed(self, browser: Paired) -> Option<Signed> {
        let Stage::Signing(socket, _) = self.stage else {
            return None;
        };
        Some(Signed {
            stream: self.stream,
            socket,
            browser,
            since: self.since,
            challenge: self.challenge?,
        })
    }
}

#[cfg(test)]
mod tests {
    // Each expectation is written from the web view protocol's sign-in
    // page and its close codes.
    use super::{super::*, *};
    use crate::{answers::Refusal, page};
    use crate::{
        signin::tests::{HERE, NONCE, answer, paired_at},
        socket::tests::{ACCEPT, browser, closing, connected, framed, rest, upgrade},
    };
    use climon2_test_term::give_up;
    use tungstenite::Message;

    /// When these tests' visitors are accepted.
    const AT: Duration = Duration::from_secs(50);
    /// The last moment at which a visitor accepted at [`AT`] may sign in, and
    /// the first at which it may not.
    const JUST_BEFORE: Duration = Duration::from_millis(59_999);
    const TOO_LATE: Duration = Duration::from_millis(60_000);
    /// What `Host` names in these tests: the address [`HERE`].
    const HOST: &str = "localhost:7280";

    /// A desk that is asked for no pairing. Every challenge has the nonce
    /// [`NONCE`], and the one paired browser is the example key at [`HERE`].
    #[derive(Default)]
    struct Door {
        /// Whether the web monitor's randomness fails.
        dry: bool,
        /// The address of each challenge that was asked for.
        challenges: Vec<String>,
        /// Each answer that was judged.
        judged: Vec<String>,
        /// What it was told of refusals, in order.
        refused: Vec<Reason>,
    }

    impl Desk for Door {
        fn post(&mut self, posting: &Posting, _: &[u8]) -> Answer {
            panic!("{posting:?} was posted")
        }

        fn challenge(&mut self, address: &str) -> io::Result<Challenge> {
            if self.dry {
                return Err(io::Error::other("dry"));
            }
            self.challenges.push(address.to_owned());
            Ok(Challenge::new(NONCE, address))
        }

        fn admits(&mut self, challenge: &Challenge, answer: &str) -> Option<Paired> {
            self.judged.push(answer.to_owned());
            challenge.admits(answer, &[paired_at(HERE, "Mine")])
        }

        fn refused(&mut self, reason: Reason) {
            self.refused.push(reason);
        }
    }

    /// A browser's end of a connection that the visitors accepted at [`AT`].
    fn visited() -> (TcpStream, Visitors) {
        let (browser, monitor) = connected();
        let mut visitors = Visitors::of(Addresses::new(7280, &[]));
        visitors.admit(monitor, AT, &mut Door::default());
        (browser, visitors)
    }

    /// Sends `request` and gives the head of its answer, byte for byte.
    fn asked(
        mut stream: &TcpStream,
        request: &[u8],
        visitors: &mut Visitors,
        door: &mut Door,
    ) -> Vec<u8> {
        stream.write_all(request).unwrap();
        stream.set_nonblocking(true).unwrap();
        let mut head = Vec::new();
        give_up::wait_for("the answer's head", || {
            assert!(visitors.attend(&[true], AT, door).is_empty());
            let mut byte = [0];
            while !head.ends_with(b"\r\n\r\n") && stream.read(&mut byte).is_ok_and(|read| read == 1)
            {
                head.push(byte[0]);
            }
            head.ends_with(b"\r\n\r\n").then_some(())
        });
        stream.set_nonblocking(false).unwrap();
        head
    }

    /// Opens the socket as the page of this build at [`HOST`], and gives the
    /// browser's side of it once it has its challenge.
    fn challenged(
        stream: TcpStream,
        visitors: &mut Visitors,
        door: &mut Door,
    ) -> tungstenite::WebSocket<TcpStream> {
        let request = upgrade(HOST, page::BUILD);
        let head = asked(&stream, request.as_bytes(), visitors, door);
        assert_eq!(head, answers::switching(ACCEPT).head);
        let mut browser = browser(stream);
        let challenge = Challenge::new(NONCE, HERE).message();
        assert_eq!(browser.read().unwrap(), Message::text(challenge));
        browser
    }

    /// Attends to the one visitor until it has signed in.
    fn signed_in(visitors: &mut Visitors, door: &mut Door, now: Duration) -> Signed {
        give_up::wait_for("the browser to sign in", || {
            visitors.attend(&[true], now, door).pop()
        })
    }

    /// Whether the one visitor has something to read.
    fn arrived(visitors: &Visitors) -> bool {
        let mut watches: Vec<_> = visitors.watches().collect();
        climon2_platform::waiting::wait(&mut watches, Duration::ZERO).unwrap();
        watches[0].ready()
    }

    /// WSIGN-01: a visitor that asks for the socket gets the upgrade it asked
    /// for and a challenge made for the address its request came to. Its
    /// signature over that challenge signs it in as the browser that was
    /// paired there, and its connection is a visitor's no more.
    #[test]
    fn a_paired_browser_that_signs_its_challenge_is_signed_in() {
        let (stream, mut visitors) = visited();
        let mut door = Door::default();
        let mut browser = challenged(stream, &mut visitors, &mut door);
        assert_eq!(door.challenges, [HERE]);
        assert_eq!(visitors.len(), 1);
        assert!(door.judged.is_empty());

        let sent = answer(&NONCE, HERE);
        browser.send(Message::text(sent.clone())).unwrap();
        let signed = signed_in(&mut visitors, &mut door, AT);
        assert_eq!(signed.browser, paired_at(HERE, "Mine"));
        assert_eq!(signed.since, AT);
        assert_eq!(door.judged, [sent]);
        assert_eq!(door.refused, []);
        assert_eq!(visitors.len(), 0);
        // The connection is open, and is handed on with its socket.
        let Signed {
            stream: monitor,
            mut socket,
            ..
        } = signed;
        assert!(socket.say(&monitor, "{\"type\":\"setup\"}".to_owned()));
        assert_eq!(
            browser.read().unwrap(),
            Message::text("{\"type\":\"setup\"}")
        );
    }

    /// Two connections that were challenged one after the other sign in in
    /// the other order: each says which of the challenges it answered, so
    /// that the later one is known for the newer.
    #[test]
    fn a_connection_that_signs_in_says_which_challenge_it_answered() {
        let (first, mut visitors) = visited();
        let mut door = Door::default();
        let mut first = challenged(first, &mut visitors, &mut door);
        let (second, monitor) = connected();
        visitors.admit(monitor, AT, &mut door);
        let request = upgrade(HOST, page::BUILD);
        (&second).write_all(request.as_bytes()).unwrap();
        let mut second = browser(second);
        give_up::wait_for("the second challenge", || {
            assert!(visitors.attend(&[true; 2], AT, &mut door).is_empty());
            (door.challenges.len() == 2).then_some(())
        });
        second.send(Message::text(answer(&NONCE, HERE))).unwrap();
        let mut signs_in = || {
            give_up::wait_for("the browser to sign in", || {
                visitors.attend(&[true; 2], AT, &mut door).pop()
            })
        };
        assert_eq!(signs_in().challenge, 2);
        first.send(Message::text(answer(&NONCE, HERE))).unwrap();
        assert_eq!(signs_in().challenge, 1);
    }

    /// WSIGN-01, W6: every answer that does not sign the browser in closes
    /// the socket with 4003 and no reason, and the bytes sent are the same
    /// whatever was wrong: a signature for another connection or address, a
    /// damaged one, a message of another type, one that is no JSON, an empty
    /// one and a binary one. The connection then stays, as after any answer,
    /// until the visitor ends its side. Each is counted once, as "not
    /// paired".
    #[test]
    fn every_other_answer_closes_the_socket_with_not_paired() {
        let damaged = answer(&NONCE, HERE).replace("\"signature\":\"", "\"signature\":\"A");
        let refused = [
            Message::text(answer(&[8; 32], HERE)),
            Message::text(answer(&NONCE, "http://localhost:9000")),
            Message::text(damaged),
            Message::text("{\"type\":\"hello\"}"),
            Message::text("sign_in"),
            Message::text(""),
            Message::binary(answer(&NONCE, HERE).into_bytes()),
        ];
        for message in refused {
            let (stream, mut visitors) = visited();
            let mut door = Door::default();
            let mut browser = challenged(stream, &mut visitors, &mut door);
            let said = match &message {
                Message::Text(text) => text.as_str().to_owned(),
                _ => String::new(),
            };
            browser.send(message.clone()).unwrap();
            give_up::wait_for("the answer to be judged", || {
                assert!(visitors.attend(&[true], AT, &mut door).is_empty());
                (!door.judged.is_empty()).then_some(())
            });
            assert_eq!(door.judged, [said], "{message:?}");
            assert_eq!(rest(browser.get_ref()), closing(4003), "{message:?}");
            assert_eq!(visitors.len(), 1, "it stays until the visitor leaves");
            drop(browser);
            give_up::wait_for("the visitor to be let go", || {
                visitors.attend(&[true], AT, &mut door);
                (visitors.len() == 0).then_some(())
            });
            assert_eq!(door.judged.len(), 1, "judged once");
            assert_eq!(door.refused, [Reason::NotPaired], "{message:?}");
        }
    }

    /// W1: a page of another build, or one that states none, is accepted and
    /// closed with 4000 before anything else is sent: it gets no challenge.
    /// It is counted as another build's.
    #[test]
    fn a_page_of_another_build_is_told_to_reload_before_any_challenge() {
        for request in [
            upgrade(HOST, "0000000000000000"),
            upgrade(HOST, "").replace("?build=", ""),
        ] {
            let (stream, mut visitors) = visited();
            let mut door = Door::default();
            let head = asked(&stream, request.as_bytes(), &mut visitors, &mut door);
            assert_eq!(head, answers::switching(ACCEPT).head);
            assert_eq!(rest(&stream), closing(4000));
            assert!(door.challenges.is_empty() && door.judged.is_empty());
            assert_eq!(door.refused, [Reason::Build]);
        }
    }

    /// A connection whose challenge cannot be made is over: it is never sent
    /// one that is not random.
    #[test]
    fn a_connection_whose_challenge_cannot_be_made_is_over() {
        let (stream, mut visitors) = visited();
        let mut door = Door {
            dry: true,
            ..Door::default()
        };
        let request = upgrade(HOST, page::BUILD);
        asked(&stream, request.as_bytes(), &mut visitors, &mut door);
        assert_eq!(visitors.len(), 0);
        assert_eq!(rest(&stream), b"");
    }

    /// What a browser sends with its request is read once the socket is
    /// open, and a ping before its answer is answered and changes nothing.
    #[test]
    fn what_came_with_the_request_is_read_once_the_socket_is_open() {
        let (mut stream, mut visitors) = visited();
        let mut door = Door::default();
        let early = framed(vec![
            Message::Ping(vec![1].into()),
            Message::text(answer(&NONCE, HERE)),
        ]);
        let request = [upgrade(HOST, page::BUILD).into_bytes(), early].concat();
        stream.write_all(&request).unwrap();
        let signed = signed_in(&mut visitors, &mut door, AT);
        assert_eq!(signed.browser, paired_at(HERE, "Mine"));
        let mut head = vec![0; answers::switching(ACCEPT).head.len()];
        stream.read_exact(&mut head).unwrap();
        let mut browser = browser(stream);
        assert!(browser.read().unwrap().is_text(), "the challenge");
        assert_eq!(browser.read().unwrap(), Message::Pong(vec![1].into()));
    }

    /// One turn reads 16 times from a socket and no more: an answer behind
    /// 15 pings is judged in the turn that reads them, and one behind 16
    /// waits for the next.
    #[test]
    fn a_turn_reads_a_socket_16_times() {
        let behind = |pings: u8| {
            let ping = |ping| Message::Ping(vec![ping].into());
            let mut early: Vec<_> = (0..pings).map(ping).collect();
            early.push(Message::text(answer(&NONCE, HERE)));
            let signing = Stage::Signing(Socket::after(framed(early)), Challenge::new(NONCE, HERE));
            staged(signing)
        };
        let mut door = Door::default();
        let (_browser, mut visitor) = behind(15);
        let signed = Attended::SignedIn(paired_at(HERE, "Mine"));
        assert_eq!(visitor.converse(&mut door), signed);
        assert_eq!(door.judged.len(), 1);

        let mut door = Door::default();
        let (_browser, mut visitor) = behind(16);
        assert_eq!(visitor.converse(&mut door), Attended::Stays);
        assert_eq!(door.judged.len(), 0, "the 17th read is the next turn's");
        assert_eq!(visitor.converse(&mut door), signed);
    }

    /// A browser that closes its socket, or leaves, before it has signed in
    /// holds no place, and was refused nothing.
    #[test]
    fn a_browser_that_leaves_before_signing_in_holds_no_place() {
        for closes in [true, false] {
            let (stream, mut visitors) = visited();
            let mut door = Door::default();
            let mut browser = challenged(stream, &mut visitors, &mut door);
            if closes {
                browser.send(Message::Close(None)).unwrap();
            } else {
                drop(browser);
            }
            give_up::wait_for("the visitor to be let go", || {
                assert!(visitors.attend(&[true], AT, &mut door).is_empty());
                (visitors.len() == 0).then_some(())
            });
            assert!(door.judged.is_empty());
            assert_eq!(door.refused, []);
        }
    }

    /// WMSG-02 (W4): a browser that begins a message of more than 65,536
    /// bytes before it has signed in holds no place from then on, though
    /// it stays, and nobody judges what it sent. It is counted as "not
    /// paired".
    #[test]
    fn a_browser_that_sends_a_message_too_long_before_signing_in_holds_no_place() {
        let (stream, mut visitors) = visited();
        let mut door = Door::default();
        let mut browser = challenged(stream, &mut visitors, &mut door);
        let length = (crate::socket::MESSAGE_MOST as u64 + 1).to_be_bytes();
        let start = [&[0x81, 0xff][..], &length, &[0; 4]].concat();
        browser.get_mut().write_all(&start).unwrap();
        give_up::wait_for("the visitor to be let go", || {
            assert!(visitors.attend(&[true], AT, &mut door).is_empty());
            (visitors.len() == 0).then_some(())
        });
        assert!(door.judged.is_empty());
        assert_eq!(door.refused, [Reason::NotPaired]);
    }

    /// M25: a connection has 10 seconds to sign in from the moment it was
    /// accepted. A millisecond before, its answer signs it in.
    #[test]
    fn an_answer_a_millisecond_before_10_seconds_signs_in() {
        let (stream, mut visitors) = visited();
        let mut door = Door::default();
        let mut browser = challenged(stream, &mut visitors, &mut door);
        assert!(
            visitors.attend(&[false], JUST_BEFORE, &mut door).is_empty(),
            "it has not answered"
        );
        assert_eq!(visitors.len(), 1);
        browser.send(Message::text(answer(&NONCE, HERE))).unwrap();
        let signed = signed_in(&mut visitors, &mut door, JUST_BEFORE);
        assert_eq!(signed.since, AT);
    }

    /// M25: at 10 seconds the connection is closed without a word, and the
    /// answer that had already arrived is not read. It gets no close code:
    /// being late says nothing about whether the browser is paired. It is
    /// counted as a connection that reached its time.
    #[test]
    fn at_10_seconds_the_connection_is_closed_and_its_answer_is_not_read() {
        for ready in [true, false] {
            let (stream, mut visitors) = visited();
            let mut door = Door::default();
            let mut browser = challenged(stream, &mut visitors, &mut door);
            browser.send(Message::text(answer(&NONCE, HERE))).unwrap();
            give_up::wait_for("the answer to arrive", || arrived(&visitors).then_some(()));
            assert!(visitors.attend(&[ready], TOO_LATE, &mut door).is_empty());
            assert_eq!(visitors.len(), 0, "ready: {ready}");
            assert!(door.judged.is_empty(), "ready: {ready}");
            assert_eq!(rest(browser.get_ref()), b"", "ready: {ready}");
            assert_eq!(door.refused, [Reason::Deadline], "ready: {ready}");
        }
    }

    /// A visitor in `stage`, accepted at [`AT`], with the browser's end of
    /// its connection.
    fn staged(stage: Stage) -> (TcpStream, Visitor) {
        let (browser, stream) = connected();
        let since = AT;
        (
            browser,
            Visitor {
                stream,
                stage,
                since,
                challenge: None,
            },
        )
    }

    fn opening() -> Opening {
        Opening {
            address: HERE.to_owned(),
            accept: ACCEPT.to_owned(),
            current: true,
        }
    }

    /// The stage of a visitor whose upgrade is not written yet.
    fn upgrading() -> Stage {
        let sending = Sending::of(answers::switching(ACCEPT));
        Stage::Upgrading(sending, opening(), Vec::new())
    }

    /// M30: every visitor's connection has 10 seconds from the moment it
    /// was accepted, whatever it has done by then, and not a millisecond
    /// less. One that is ended then is counted, unless it had all of its
    /// answer. A clock that reads earlier than the connection was accepted
    /// closes nobody.
    #[test]
    fn every_visitor_has_10_seconds_whatever_it_has_done() {
        let later = TOO_LATE + Duration::from_secs(3600);
        let stages: [fn() -> Stage; 7] = [
            || Stage::Asking(Vec::new()),
            || Stage::Posting(posting(), Vec::new()),
            || Stage::Answering(Sending::of(Refusal::PATH.answer(true))),
            upgrading,
            || Stage::Signing(Socket::after(Vec::new()), Challenge::new(NONCE, HERE)),
            || Stage::Closing(Socket::after(Vec::new())),
            || Stage::Answered,
        ];
        for stage in stages {
            let shown = format!("{:?}", stage());
            let over = |now: Duration| {
                let mut door = Door::default();
                let (_browser, mut visitor) = staged(stage());
                let over = visitor.attended(false, now, &Addresses::new(7280, &[]), &mut door)
                    == Attended::Over;
                (over, door.refused)
            };
            assert_eq!(over(JUST_BEFORE), (false, vec![]), "{shown}");
            assert_eq!(over(Duration::ZERO), (false, vec![]), "{shown}");
            let counted = if stage().answered() {
                vec![]
            } else {
                vec![Reason::Deadline]
            };
            assert_eq!(over(TOO_LATE), (true, counted.clone()), "{shown}");
            assert_eq!(over(later), (true, counted), "{shown}");
        }
    }

    /// A pairing request that waits for a body.
    fn posting() -> Posting {
        Posting {
            post: crate::request::Post::Pair,
            address: HERE.to_owned(),
            length: 9,
        }
    }

    /// While the upgrade is being answered nothing is read: what the visitor
    /// sends then is the socket's. A visitor is waited on for what it must
    /// do next: to take its upgrade or its close, or to send its answer, and
    /// also to take what is not yet written of its challenge.
    #[test]
    fn a_visitor_is_waited_on_for_what_it_must_do_next() {
        let mut door = Door::default();
        let (mut browser, mut visitor) = staged(upgrading());
        browser.write_all(b"not read yet").unwrap();
        let mut buffer = [0; 64];
        assert_eq!(
            visitor.read(&mut buffer, &Addresses::new(7280, &[]), &mut door),
            Step::Wait
        );
        assert!(matches!(visitor.interest(), Interest::Write));

        let signing = Stage::Signing(Socket::after(Vec::new()), Challenge::new(NONCE, HERE));
        let (_browser, mut visitor) = staged(signing);
        assert!(matches!(visitor.interest(), Interest::Read));
        let Stage::Signing(socket, _) = &mut visitor.stage else {
            unreachable!()
        };
        assert!(socket.say(&visitor.stream, "a".repeat(65_536)));
        assert!(matches!(visitor.interest(), Interest::ReadWrite));

        let (_browser, visitor) = staged(Stage::Closing(Socket::after(Vec::new())));
        assert!(matches!(visitor.interest(), Interest::Write));
    }

    /// A close that the visitor does not take at once is written as it takes
    /// more, behind what was already on its way, and only then is this side
    /// of the connection ended.
    #[test]
    fn a_close_is_written_as_the_visitor_takes_it() {
        let (stream, mut visitor) = staged(Stage::Answered);
        let mut socket = Socket::after(Vec::new());
        let large = "a".repeat(65_536);
        assert!(socket.say(&visitor.stream, large.clone()));
        assert_eq!(visitor.part(socket, close::NOT_PAIRED), Attended::Stays);
        assert!(matches!(visitor.stage, Stage::Closing(_)));
        assert_eq!(visitor.converse_closing(), Attended::Stays);
        let reading = std::thread::spawn(move || rest(&stream));
        let mut door = Door::default();
        give_up::wait_for("the close to be written", || {
            assert_eq!(
                visitor.attend(&Addresses::new(7280, &[]), &mut door),
                Attended::Stays
            );
            matches!(visitor.stage, Stage::Answered).then_some(())
        });
        // The message as a server frames it (RFC 6455, section 5.2: a
        // length over 65,535 takes eight bytes), then the close.
        let mut expected = vec![0x81, 127, 0, 0, 0, 0, 0, 1, 0, 0];
        expected.extend(large.as_bytes());
        expected.extend(closing(4003));
        assert!(reading.join().unwrap() == expected, "what the visitor read");
    }

    /// A socket whose visitor is gone is over at whatever is written next:
    /// its close, what is left of one, its challenge, or what is left of
    /// that. Nothing it might have sent is judged.
    #[test]
    fn a_socket_whose_visitor_is_gone_is_over() {
        let (stream, mut visitor) = staged(Stage::Answered);
        let mut socket = Socket::after(Vec::new());
        drop(stream);
        give_up::wait_for("the write to fail", || {
            (!socket.say(&visitor.stream, "a".repeat(65_536))).then_some(())
        });
        assert_eq!(visitor.part(socket, close::NOT_PAIRED), Attended::Over);
        visitor.stage = Stage::Closing(Socket::after(Vec::new()));
        let _ = visitor.stream.shutdown(Shutdown::Both);
        assert_eq!(visitor.converse_closing(), Attended::Over);
        let mut door = Door::default();
        let opened = visitor.opened(&opening(), Vec::new(), &mut door);
        assert_eq!(opened, Attended::Over, "its challenge");
        let mut socket = Socket::after(Vec::new());
        assert!(!socket.say(&visitor.stream, "a".repeat(65_536)));
        visitor.stage = Stage::Signing(socket, Challenge::new(NONCE, HERE));
        assert_eq!(
            visitor.converse(&mut door),
            Attended::Over,
            "the rest of it"
        );
        assert_eq!(door.judged, Vec::<String>::new());
        visitor.stage = Stage::Answered;
        assert_eq!(visitor.converse_closing(), Attended::Stays, "no socket");
        assert_eq!(visitor.answered(None), Attended::Over, "no socket");
        assert!(visitor.signed(paired_at(HERE, "Mine")).is_none());
    }
}
