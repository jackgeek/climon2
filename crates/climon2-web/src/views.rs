//! The connections of web views: each a socket on which a paired browser
//! signed in ([`crate::visitors`]). They are no visitors' any more: they
//! do not count among the visitors, and no visitor takes one's place.
//!
//! A web view has [`HELLO_WITHIN`] from its sign-in to say `hello`, and is
//! told nothing before. From then on it is told what the monitor shows
//! ([`crate::telling`]) and pinged ([`crate::heartbeat`]). What the
//! protocol does not allow, or not yet, closes its socket with 4007
//! and takes no effect: a message that is not as the protocol has it
//! ([`crate::hello`]), one that is too long ([`crate::socket`]), and a
//! request that breaks the rule of all requests ([`crate::asked`]). One
//! that is late or silent is let go without a close code, which its page
//! takes for a lost connection.
//!
//! No web view makes the web monitor wait or hold more than a bounded
//! amount. A message is made only once the one before it has been handed
//! to the connection, so at most one waits, of
//! [`crate::socket::MESSAGE_MOST`] bytes at most, with a pointer to each
//! row the web view was told of. What is left to
//! [#1382](https://github.com/jackgeek/climon2/issues/1382) is a session's
//! own bytes, with their window and queue, and that a browser that takes
//! little but is there is never let go: so far one that takes a message
//! more slowly than its silence lasts may be. How many web views there may
//! be is [#1383](https://github.com/jackgeek/climon2/issues/1383)'s.
//!
//! A web view starts, approves and cancels the pairing of its own paired
//! browser and of no other place, and is shown that pairing alone
//! ([`crate::pairing`]). Only a connection that signed in and said `hello`
//! is read for a request, so one that is no paired browser starts
//! nothing.
use crate::{
    asked::{Answer, Code, Refusal, Requests},
    board::Shown,
    browsers::Paired,
    clock::Now,
    heartbeat::Heartbeat,
    hello::{self, Message, PreferenceSet},
    pairing::Starter,
    preferences::{Choice, Preferences},
    setup::Setup,
    site::Site,
    socket::{Heard, Socket, close},
    standing,
    telling::Told,
    visitors::Signed,
};
use climon2_platform::waiting::{Interest, Watch};
use serde_json::Value;
use std::{iter::repeat_n, net::TcpStream, sync::Arc, time::Duration};

/// The most messages read from one web view, and the most written to it,
/// before the others get their turn.
const TURN_MESSAGES: usize = 16;

/// How long a web view has from its sign-in to say `hello` (resolution
/// #1134, M25).
pub(crate) const HELLO_WITHIN: Duration = Duration::from_secs(10);

/// How long a browser has to answer the close of its socket.
const CLOSE_WITHIN: Duration = Duration::from_secs(10);

const PING: &str = "{\"type\":\"ping\"}";
const PONG: &str = "{\"type\":\"pong\"}";

/// What every web view of a turn is told, and when, and what it may
/// change.
pub(crate) struct News<'a> {
    /// The turn's time.
    pub(crate) now: Now,
    /// The newest state of the monitor.
    pub(crate) shown: &'a Arc<Shown>,
    pub(crate) setup: &'a Setup,
    pub(crate) preferences: &'a mut Preferences,
    /// The pairing under way, which a web view may start, approve and
    /// cancel for its own paired browser.
    pub(crate) site: &'a mut Site,
}

/// The paired browser of a web view.
#[derive(Debug)]
struct Member {
    paired: Paired,
    /// It as the place that starts a pairing.
    place: Starter,
}

/// How far a web view's connection has come.
#[derive(Debug)]
enum Stage {
    /// It signed in, and has until then to say `hello`.
    Greeting(Duration),
    /// It said `hello`.
    Open(Open),
    /// Its socket was closed, and its browser has until then to answer.
    Closing(Duration),
}

/// A web view that said `hello`.
#[derive(Debug)]
struct Open {
    heartbeat: Heartbeat,
    /// Whether its last `ping` is still to be answered. Several before the
    /// answer are one.
    asked: bool,
    /// Its requests. Nothing more is read from the web view until the
    /// last one's `result` is said.
    requests: Requests,
    told: Told,
}

/// One web view's connection.
#[derive(Debug)]
struct View {
    stream: TcpStream,
    socket: Socket,
    browser: Member,
    stage: Stage,
}

impl Stage {
    /// Whether the time it has is up at `now`.
    fn late(&self, now: Duration) -> bool {
        matches!(self, Self::Greeting(until) | Self::Closing(until) if now >= *until)
    }

    /// Whether it has given nothing for too long at `now`.
    fn silent(&self, now: Duration) -> bool {
        matches!(self, Self::Open(open) if open.heartbeat.silent(now))
    }

    /// Something came at `now`.
    fn heard(&mut self, now: Duration) {
        if let Self::Open(open) = self {
            open.heartbeat.heard(now);
        }
    }

    /// Whether the web view has a `result` to come.
    fn owes(&self) -> bool {
        matches!(self, Self::Open(open) if open.requests.owes())
    }

    /// Takes the message `text`, which came in the turn of `news`. False
    /// when the protocol does not allow it now.
    fn takes(&mut self, text: &str, browser: &Member, news: &mut News<'_>) -> bool {
        match (self, hello::read(text)) {
            // What a browser sent before it read the close is discarded.
            (Self::Closing(_), _) => true,
            (stage @ Self::Greeting(_), Some(Message::Hello(_))) => {
                *stage = Self::Open(Open::at(news.now.monotonic));
                true
            }
            (Self::Open(open), Some(message)) => open.takes(message, browser, news),
            _ => false,
        }
    }

    /// Whether the protocol allows what was `heard` from a web view of
    /// `browser` in the turn of `news`. What it allows is done.
    fn allows(&mut self, heard: &Heard, browser: &Member, news: &mut News<'_>) -> bool {
        match heard {
            Heard::Said(text) => self.takes(text, browser, news),
            Heard::TooLong => false,
            _ => true,
        }
    }
}

/// Makes the choice of `value` for the preference `name`, and says
/// whether it is saved. None when there is no such choice: then nothing
/// is changed.
fn chooses(name: &str, value: Value, preferences: &mut Preferences) -> Option<Answer> {
    let saved = preferences.choose(Choice::of(name, value)?);
    Some(saved.map_err(|text| Refusal {
        code: Code::NotSaved,
        text: Some(text),
    }))
}

/// Starts a pairing for `address` in the name of `browser`, in the turn
/// of `news`. None when the web monitor is not served at `address`:
/// nothing is started then. A pairing that took another's place leaves
/// that to be said in `told`.
fn starts(address: &str, browser: &Member, news: &mut News<'_>, told: &mut Told) -> Option<Answer> {
    let by = Some(browser.paired.browser.name.clone());
    let started = news
        .site
        .start(browser.place.clone(), by, address, news.now);
    let begun = match started {
        Ok(started) => started?.1,
        Err(error) => return Some(unavailable(&error.to_string())),
    };
    if begun.replaced {
        told.notice(standing::TOOK_PLACE);
    }
    Some(Ok(()))
}

/// Approves, under `name`, the browser that waits for the approval of
/// `browser`, in the turn of `news`.
fn approves(name: &str, browser: &Member, news: &mut News<'_>) -> Answer {
    match news.site.approve(&browser.place, name, news.now) {
        Some(true) => Ok(()),
        Some(false) => unavailable(standing::NOT_SAVED),
        None => unavailable(standing::NONE_WAITS),
    }
}

/// A request that cannot be done now, for the reason `text` gives.
fn unavailable(text: &str) -> Answer {
    Err(Refusal {
        code: Code::Unavailable,
        text: Some(text.to_owned()),
    })
}

impl Open {
    /// A web view that said `hello` at `now`.
    fn at(now: Duration) -> Self {
        Self {
            heartbeat: Heartbeat::from(now),
            asked: false,
            requests: Requests::default(),
            told: Told::default(),
        }
    }

    /// Takes `message` of a web view of `browser`. False when it is not
    /// allowed after `hello`, and for a request that is a protocol
    /// violation: then nothing is changed. Every request is answered
    /// through [`Requests::answers`], which holds what all requests share.
    fn takes(&mut self, message: Message, browser: &Member, news: &mut News<'_>) -> bool {
        let told = &mut self.told;
        match message {
            Message::Ping {} => self.asked = true,
            Message::Pong {} => {}
            Message::Hello(_) => return false,
            Message::PreferenceSet(PreferenceSet { id, name, value }) => {
                let chooses = || chooses(&name, value, news.preferences);
                return self.requests.answers(id, chooses);
            }
            Message::PairingStart { id, address } => {
                let starts = || starts(&address, browser, news, told);
                return self.requests.answers(id, starts);
            }
            Message::PairingApprove { id, name } => {
                let approves = || Some(approves(&name, browser, news));
                return self.requests.answers(id, approves);
            }
            // With none of its own under way it is as the request wants.
            Message::PairingCancel { id } => {
                return self.requests.answers(id, || {
                    news.site.cancel(&browser.place);
                    Some(Ok(()))
                });
            }
        }
        true
    }

    /// The next message for the web view of `browser`. None when there is
    /// nothing to say.
    fn next(&mut self, browser: &Member, news: &News<'_>) -> Option<String> {
        if std::mem::take(&mut self.asked) {
            return Some(PONG.to_owned());
        }
        if self.heartbeat.pings(news.now.monotonic) {
            return Some(PING.to_owned());
        }
        let result = self.requests.result();
        result.or_else(|| {
            let setup = || news.setup.message(&browser.paired);
            let pairing = news.site.standing(&browser.place, news.now);
            let preferences = news.preferences.message();
            self.told.next(news.shown, preferences, &pairing, setup)
        })
    }
}

impl View {
    /// The web view of a connection that signed in at `now`.
    fn of(signed: Signed, now: Duration) -> Self {
        let Signed {
            stream,
            socket,
            browser,
            ..
        } = signed;
        let place = Starter::browser(&browser.browser);
        Self {
            stream,
            socket,
            browser: Member {
                paired: browser,
                place,
            },
            stage: Stage::Greeting(now + HELLO_WITHIN),
        }
    }

    /// A turn: lets a late one go, reads what it sent when it is `ready`,
    /// and says what there is to say. False when its connection is over.
    fn attended(&mut self, ready: bool, news: &mut News<'_>) -> bool {
        !self.stage.late(news.now.monotonic) && self.is_there(ready, news) && self.speaks(news)
    }

    /// Reads what it sent when it is `ready`. False when its connection is
    /// over or was silent for too long. One that seems silent is read
    /// first, so that a web monitor that stood still for a while finds what
    /// came meanwhile.
    fn is_there(&mut self, ready: bool, news: &mut News<'_>) -> bool {
        let now = news.now.monotonic;
        let read = ready || self.stage.silent(now);
        (!read || self.listens(news)) && !self.stage.silent(now)
    }

    /// Reads what it sent, a turn's worth at most and nothing after a
    /// request until that has its `result`. False when its connection is
    /// over.
    fn listens(&mut self, news: &mut News<'_>) -> bool {
        for _ in 0..TURN_MESSAGES {
            match self.hear() {
                Heard::Over => return false,
                Heard::Nothing => return true,
                heard => self.hears(&heard, news),
            }
        }
        true
    }

    /// What it sent next: nothing while it has a `result` to come.
    fn hear(&mut self) -> Heard {
        if self.stage.owes() {
            return Heard::Nothing;
        }
        self.socket.hear(&self.stream)
    }

    /// Something came in the turn of `news`: what the protocol does not
    /// allow closes the socket.
    fn hears(&mut self, heard: &Heard, news: &mut News<'_>) {
        self.stage.heard(news.now.monotonic);
        if !self.stage.allows(heard, &self.browser, news) {
            // One whose close cannot be written is over at its next write.
            self.socket.close(&self.stream, close::VIOLATION);
            self.stage = Stage::Closing(news.now.monotonic + CLOSE_WITHIN);
        }
    }

    /// Writes what waits, then what there is to say, one message at a time
    /// and no more than the browser takes. False when its connection is
    /// over.
    fn speaks(&mut self, news: &News<'_>) -> bool {
        self.socket.flush(&self.stream) && repeat_n((), TURN_MESSAGES).all(|()| self.says(news))
    }

    /// Says the next message, if there is one and the one before it is
    /// written. False when its connection is over.
    fn says(&mut self, news: &News<'_>) -> bool {
        let Stage::Open(open) = &mut self.stage else {
            return true;
        };
        if self.socket.unsent() {
            return true;
        }
        let next = open.next(&self.browser, news);
        next.is_none_or(|next| self.socket.say(&self.stream, next))
    }

    /// What it is waited on for: what it sends, and room while something
    /// waits to be written to it. Nothing it sends is waited for while it
    /// has a `result` to come.
    fn interest(&self) -> Interest {
        if self.stage.owes() {
            Interest::Write
        } else if self.socket.unsent() {
            Interest::ReadWrite
        } else {
            Interest::Read
        }
    }

    /// Whether its socket may hold a message that is to be read now.
    fn held(&self) -> bool {
        self.socket.may_hold_more() && !self.stage.owes()
    }
}

/// Every web view's connection, in the order they signed in.
#[derive(Debug, Default)]
pub(crate) struct Views {
    views: Vec<View>,
}

impl Views {
    /// Takes the connections that signed in at `now`.
    pub(crate) fn admit(&mut self, signed: Vec<Signed>, now: Duration) {
        self.views
            .extend(signed.into_iter().map(|signed| View::of(signed, now)));
    }

    /// A wait slot for each web view, in order: for what it sends, and
    /// for room to write what waits to be written to it.
    pub(crate) fn watches(&self) -> impl Iterator<Item = Watch<'_>> {
        self.views
            .iter()
            .map(|view| Watch::new(&view.stream, view.interest()))
    }

    /// For each web view, in the order of [`Self::watches`]: whether it
    /// is to be attended to without waiting for its connection, because
    /// its socket may hold a message that was read already.
    pub(crate) fn held(&self) -> impl Iterator<Item = bool> {
        self.views.iter().map(View::held)
    }

    /// Gives each web view its turn: one whose slot of `ready`, in the
    /// order of [`Self::watches`], says so is read, and each is told what
    /// is new in `news`. A preference that one changes is told to those
    /// after it in the same turn, and to those before it in the next. Lets
    /// go of those whose connections are over.
    pub(crate) fn attend(&mut self, ready: &[bool], news: &mut News<'_>) {
        let mut ready = ready.iter().copied();
        self.views
            .retain_mut(|view| view.attended(ready.next().unwrap_or_default(), news));
    }

    /// How many web views are connected.
    pub(crate) fn len(&self) -> usize {
        self.views.len()
    }

    /// The paired browser of each connection, as the place that starts
    /// a pairing: one that signed in is there, whatever it said since.
    pub(crate) fn places(&self) -> impl Iterator<Item = &Starter> {
        self.views.iter().map(|view| &view.browser.place)
    }
}

#[cfg(test)]
mod tests {
    // Each expectation is written from the web view protocol, its close
    // codes and the acceptance documents' WMSG-01 and WLOSS-01.
    use super::*;
    use crate::{
        board::tests::{row, shown},
        hello::tests::HELLO,
        preferences::tests::preferences_in,
        signin::tests::{HERE, paired_at},
        site::tests::zeros,
        socket::{
            MESSAGE_MOST,
            tests::{browser, closing, connected, framed, rest},
        },
    };
    use climon2_core::config::web::WebConfig;
    use climon2_test_term::give_up;
    use serde_json::json;
    use std::io::{Read, Write};
    use tungstenite::{Message as Frame, WebSocket};

    mod pairing;
    mod wmsg;

    /// When these tests' web views sign in.
    const AT: Duration = Duration::from_secs(50);
    const MILLI: Duration = Duration::from_millis(1);
    const SECOND: Duration = Duration::from_secs(1);

    /// Web views, and what the monitor shows them.
    struct Hall {
        views: Views,
        shown: Arc<Shown>,
        setup: Setup,
        preferences: Preferences,
        site: Site,
        home: tempfile::TempDir,
    }

    /// The date of these tests' turns.
    const WALL: Duration = Duration::from_secs(1_797_498_720);

    impl Hall {
        fn new() -> Self {
            let home = tempfile::tempdir().unwrap();
            Self {
                preferences: preferences_in(home.path()),
                site: Site::new(home.path(), 7280, zeros),
                home,
                views: Views::default(),
                shown: shown(0, &[]),
                setup: Setup::of(&WebConfig::parse(b"").unwrap()),
            }
        }

        /// A web view that signs in at [`AT`]: its browser's end.
        fn signs_in(&mut self) -> TcpStream {
            self.signs_in_as(paired_at(HERE, "Phone"), AT)
        }

        /// A web view of `paired` that signs in at `now`: its browser's
        /// end.
        fn signs_in_as(&mut self, paired: Paired, now: Duration) -> TcpStream {
            let (browser, stream) = connected();
            let signed = Signed {
                stream,
                socket: Socket::after(Vec::new()),
                browser: paired,
                since: now,
            };
            self.views.admit(vec![signed], now);
            browser
        }

        /// A turn as the web monitor's loop makes it: what is due of a
        /// pairing, then the web views, then whether a pairing's paired
        /// browser is still there.
        fn turn(&mut self, ready: &[bool], now: Duration) {
            let now = Now {
                monotonic: now,
                wall: WALL,
            };
            self.site.turn(now);
            let mut news = News {
                now,
                shown: &self.shown,
                setup: &self.setup,
                preferences: &mut self.preferences,
                site: &mut self.site,
            };
            self.views.attend(ready, &mut news);
            self.site.attended(self.views.places(), now);
        }

        /// Whether the web view at `index` has something to read.
        fn arrived(&self, index: usize) -> bool {
            let mut watches: Vec<_> = self.views.watches().collect();
            let waited = climon2_platform::waiting::wait(&mut watches, Duration::ZERO);
            waited.is_ok() && watches[index].ready()
        }

        /// The one web view's browser sends `messages`, and a turn at `now`
        /// reads them.
        fn sent(&mut self, mut browser: &TcpStream, messages: Vec<Frame>, now: Duration) {
            browser.write_all(&framed(messages)).unwrap();
            give_up::wait_for("the messages to arrive", || self.arrived(0).then_some(()));
            self.turn(&[true], now);
        }

        /// A web view that said `hello` at [`AT`] and has read everything
        /// it was told at once: its browser's side of the socket.
        fn opened(&mut self) -> WebSocket<TcpStream> {
            let stream = self.signs_in();
            self.sent(&stream, vec![Frame::text(HELLO)], AT);
            let mut browser = browser(stream);
            assert_eq!(FIRST.map(|_| said(&mut browser)), FIRST);
            browser
        }
    }

    /// What a web view is told after its `hello`, in this order.
    const FIRST: [&str; 6] = [
        "setup",
        "monitor",
        "sessions",
        "selection",
        "preferences",
        "pairing",
    ];

    /// The type of the next message the web monitor sent.
    fn said(browser: &mut WebSocket<TcpStream>) -> String {
        told(browser)["type"].as_str().unwrap().to_owned()
    }

    /// The next message the web monitor sent.
    fn told(browser: &mut WebSocket<TcpStream>) -> serde_json::Value {
        let message = browser.read().unwrap();
        serde_json::from_str(message.to_text().unwrap()).unwrap()
    }

    /// The request `id` to set the preference `name` to `value`.
    fn set(id: u64, name: &str, value: serde_json::Value) -> Frame {
        let set = json!({ "type": "preference_set", "id": id, "name": name, "value": value });
        Frame::text(set.to_string())
    }

    /// Nothing has been sent to `browser` that it has not read.
    fn quiet(browser: &TcpStream) -> bool {
        browser.set_nonblocking(true).unwrap();
        let read = browser.peek(&mut [0]);
        browser.set_nonblocking(false).unwrap();
        matches!(read, Err(error) if error.kind() == std::io::ErrorKind::WouldBlock)
    }

    /// WMSG-01 (B, M25): a web view is told nothing before its `hello`,
    /// then every state message once, and then only what changes.
    #[test]
    fn wmsg_01_a_web_view_is_told_the_state_after_its_hello_and_then_what_changes() {
        let mut hall = Hall::new();
        assert_eq!(hall.views.len(), 0);
        let stream = hall.signs_in();
        hall.turn(&[true], AT);
        hall.turn(&[false], AT + 9 * SECOND);
        assert!(quiet(&stream), "nothing before hello");
        assert_eq!(hall.views.len(), 1);
        drop(stream);

        let mut hall = Hall::new();
        let mut browser = hall.opened();
        hall.turn(&[true], AT + SECOND);
        assert!(quiet(browser.get_ref()), "each once");
        // What changes is told though the web view sent nothing.
        hall.shown = shown(1, &[row("a", "A")]);
        hall.turn(&[false], AT + SECOND);
        assert_eq!(
            [(); 2].map(|()| said(&mut browser)),
            ["monitor", "sessions"]
        );
        assert!(quiet(browser.get_ref()));
    }

    /// WMSG-01 (M25): a web view has 10 seconds from its sign-in to say
    /// `hello`. A millisecond before, it is taken. At 10 seconds the
    /// connection has ended, with no close code, and a `hello` that has
    /// arrived by then is not read.
    #[test]
    fn wmsg_01_a_web_view_has_10_seconds_to_say_hello() {
        let mut hall = Hall::new();
        let stream = hall.signs_in();
        hall.turn(&[false], AT + 10 * SECOND - MILLI);
        hall.sent(&stream, vec![Frame::text(HELLO)], AT + 10 * SECOND - MILLI);
        assert_eq!(said(&mut browser(stream)), "setup");
        // It has said hello: that time no longer runs.
        hall.turn(&[false], AT + 10 * SECOND);
        assert_eq!(hall.views.len(), 1);

        for ready in [true, false] {
            let mut hall = Hall::new();
            let mut stream = hall.signs_in();
            stream.write_all(&framed(vec![Frame::text(HELLO)])).unwrap();
            give_up::wait_for("the hello to arrive", || hall.arrived(0).then_some(()));
            hall.turn(&[ready], AT + 10 * SECOND);
            assert_eq!(hall.views.len(), 0, "ready: {ready}");
            assert_eq!(rest(&stream), b"", "ready: {ready}");
        }
    }

    /// WMSG-01 (B): a message out of turn closes the socket with 4007: any
    /// but `hello` first, a second `hello`, a `sign_in` again, one that is
    /// no message and a binary one. Nothing follows the close, and what
    /// the browser sent after it is discarded.
    #[test]
    fn wmsg_01_a_message_out_of_turn_closes_with_4007() {
        let before = ["{\"type\":\"ping\"}", "{\"type\":\"pong\"}", "hello", ""];
        for message in before {
            let mut hall = Hall::new();
            let stream = hall.signs_in();
            let sent = vec![Frame::text(message), Frame::text(HELLO)];
            hall.sent(&stream, sent, AT);
            hall.shown = shown(1, &[]);
            hall.turn(&[true], AT + 9 * SECOND);
            assert_eq!(hall.views.len(), 1, "it may still answer the close");
            hall.turn(&[true], AT + 10 * SECOND);
            assert_eq!(hall.views.len(), 0);
            assert_eq!(rest(&stream), closing(4007), "{message}");
        }
        let after = [
            Frame::text(HELLO),
            Frame::text("{\"type\":\"sign_in\"}"),
            Frame::text("{\"type\":\"ping\",\"more\":1}"),
            Frame::binary(HELLO.as_bytes().to_vec()),
        ];
        for message in after {
            let mut hall = Hall::new();
            let mut browser = hall.opened();
            hall.sent(browser.get_ref(), vec![message.clone()], AT + SECOND);
            let closed = browser.read().unwrap();
            let Frame::Close(Some(frame)) = closed else {
                panic!("{message:?}: {closed:?}");
            };
            assert_eq!((u16::from(frame.code), frame.reason.as_str()), (4007, ""));
            // The browser answers the close, and is let go at once.
            let _ = browser.flush();
            give_up::wait_for("the answer to the close", || {
                hall.turn(&[true], AT + SECOND);
                (hall.views.len() == 0).then_some(())
            });
        }
    }

    /// WLOSS-01 (L11-13): a web view is pinged at 5, 10 and 15 seconds
    /// after its `hello`, and not a millisecond before, whatever else it is
    /// told. One that answers stays, with no traffic but that.
    #[test]
    fn wloss_01_a_web_view_is_pinged_every_5_seconds_and_stays_while_it_answers() {
        let mut hall = Hall::new();
        let mut browser = hall.opened();
        for seconds in [5, 10, 15, 20, 25] {
            let at = AT + seconds * SECOND;
            hall.turn(&[false], at - MILLI);
            assert!(quiet(browser.get_ref()), "{seconds} seconds");
            hall.turn(&[false], at);
            assert_eq!(said(&mut browser), "ping");
            let pong = vec![Frame::text("{\"type\":\"pong\"}")];
            hall.sent(browser.get_ref(), pong, at);
            assert!(quiet(browser.get_ref()), "a pong has no answer");
        }
        assert_eq!(hall.views.len(), 1);
    }

    /// WLOSS-01 (L12): a web view that gives nothing for 15 seconds is let
    /// go without a close code, and not at 14.999. Anything it sends
    /// counts, a frame that is no message among it.
    #[test]
    fn wloss_01_a_web_view_is_given_up_at_15_seconds_of_silence() {
        let pong = Frame::text("{\"type\":\"pong\"}");
        for last in [pong, Frame::Pong(vec![].into())] {
            let mut hall = Hall::new();
            let browser = hall.opened();
            let heard = AT + 7 * SECOND;
            hall.sent(browser.get_ref(), vec![last], heard);
            hall.turn(&[false], heard + 15 * SECOND - MILLI);
            assert_eq!(hall.views.len(), 1);
            hall.turn(&[false], heard + 15 * SECOND);
            assert_eq!(hall.views.len(), 0);
            // Two pings and no close.
            let ping = framed_ping();
            assert_eq!(rest(browser.get_ref()), [&ping[..], &ping].concat());
        }
    }

    /// The `ping` message as a server frames it.
    fn framed_ping() -> Vec<u8> {
        let text = b"{\"type\":\"ping\"}";
        [&[0x81, text.len() as u8][..], text].concat()
    }

    /// A web monitor that stood still past the bound finds what came
    /// meanwhile before it judges: a web view that did answer stays, even
    /// when the turn's wait did not say so.
    #[test]
    fn a_web_view_that_answered_while_the_web_monitor_stood_still_stays() {
        let mut hall = Hall::new();
        let mut browser = hall.opened();
        browser.send(Frame::text("{\"type\":\"pong\"}")).unwrap();
        give_up::wait_for("the pong to arrive", || hall.arrived(0).then_some(()));
        hall.turn(&[false], AT + 60 * SECOND);
        assert_eq!(hall.views.len(), 1);
        assert_eq!(said(&mut browser), "ping", "one, though many were due");
        assert!(quiet(browser.get_ref()));
        hall.turn(&[false], AT + 75 * SECOND);
        assert_eq!(hall.views.len(), 0);
    }

    /// The web view's own `ping` is answered with a `pong`, several before
    /// the answer with one.
    #[test]
    fn a_web_views_ping_is_answered() {
        let mut hall = Hall::new();
        let mut browser = hall.opened();
        let ping = || Frame::text("{\"type\":\"ping\"}");
        hall.sent(browser.get_ref(), vec![ping(), ping()], AT);
        assert_eq!(said(&mut browser), "pong");
        assert!(quiet(browser.get_ref()));
        hall.sent(browser.get_ref(), vec![ping()], AT);
        assert_eq!(said(&mut browser), "pong");
    }

    /// WPREF-01 (C28): a request has its `result` and then every web view
    /// has the new preferences, once. One that changes nothing has its
    /// `result` alone.
    #[test]
    fn wpref_01_a_changed_preference_is_told_to_every_web_view() {
        let mut hall = Hall::new();
        let mut other = hall.opened();
        let stream = hall.signs_in();
        let mut changing = &stream;
        let asked = vec![Frame::text(HELLO), set(0, "bell", json!(true))];
        changing.write_all(&framed(asked)).unwrap();
        give_up::wait_for("the request to arrive", || hall.arrived(1).then_some(()));
        hall.turn(&[false, true], AT);
        let mut changing = browser(stream);
        let result = json!({ "type": "result", "id": 0, "error": null });
        assert_eq!(told(&mut changing), result);
        assert_eq!(FIRST.map(|_| said(&mut changing)), FIRST);
        assert!(quiet(other.get_ref()), "it was attended to before");
        hall.turn(&[false, false], AT);
        let preferences = told(&mut other);
        assert_eq!(preferences["type"], "preferences");
        assert_eq!(preferences["bell"], true);
        assert!(quiet(other.get_ref()) && quiet(changing.get_ref()));

        hall.sent(other.get_ref(), vec![set(9, "bell", json!(true))], AT);
        assert_eq!(told(&mut other)["id"], 9);
        assert!(quiet(other.get_ref()));
    }

    /// WPREF-03 (F19): a choice that cannot be saved is answered with
    /// `not_saved` and why, and every web view has it all the same.
    #[test]
    fn wpref_03_a_choice_that_cannot_be_saved_is_answered_not_saved() {
        let mut hall = Hall::new();
        let mut browser = hall.opened();
        let home = hall.home.path();
        std::fs::create_dir(home.join(climon2_core::layout::WEB_PREFERENCES)).unwrap();
        hall.sent(browser.get_ref(), vec![set(1, "bell", json!(true))], AT);
        let result = told(&mut browser);
        assert_eq!(
            (&result["type"], &result["id"]),
            (&json!("result"), &json!(1))
        );
        assert_eq!(result["error"]["code"], "not_saved");
        let why = result["error"]["text"].as_str().unwrap();
        assert!(
            why.starts_with("cannot read web-preferences.toml: "),
            "{why}"
        );
        assert_eq!(told(&mut browser)["bell"], true);
    }

    /// Requests sent at once are answered in their order, one a turn, so
    /// that one web view has one write a turn at most. While one is owed
    /// its `result` nothing it sent is waited for, and the turn after does
    /// not wait either.
    #[test]
    fn requests_sent_at_once_are_answered_one_a_turn() {
        let mut hall = Hall::new();
        let mut browser = hall.opened();
        let widths = |ids: std::ops::Range<u64>| {
            let one = |id| set(id, "sidebar_width", json!(100 + id));
            ids.map(one).collect::<Vec<_>>()
        };
        hall.sent(browser.get_ref(), widths(1..4), AT);
        for id in 1..4 {
            assert_eq!(told(&mut browser)["id"], id);
            assert_eq!(told(&mut browser)["sidebar_width"], 100 + id);
            assert!(quiet(browser.get_ref()), "{id}");
            assert_eq!(hall.views.held().collect::<Vec<_>>(), [true]);
            hall.turn(&[true], AT);
        }
        assert_eq!(hall.views.held().collect::<Vec<_>>(), [false]);
        assert!(quiet(browser.get_ref()));
    }

    /// A request that names no preference or a value it may not have, or
    /// whose number does not rise, closes the socket and changes nothing.
    #[test]
    fn a_request_the_protocol_does_not_allow_closes_and_changes_nothing() {
        for wrong in [
            set(6, "version", json!(2)),
            set(6, "bell", json!("on")),
            set(5, "bell", json!(true)),
            set(4, "bell", json!(true)),
        ] {
            let mut hall = Hall::new();
            let mut browser = hall.opened();
            hall.sent(
                browser.get_ref(),
                vec![set(5, "sidebar", json!("closed"))],
                AT,
            );
            assert_eq!(
                [(); 2].map(|()| said(&mut browser)),
                ["result", "preferences"]
            );
            let before = hall.preferences.message().to_owned();
            hall.sent(browser.get_ref(), vec![wrong], AT);
            hall.turn(&[false], AT + 10 * SECOND);
            assert_eq!(rest(browser.get_ref()), closing(close::VIOLATION));
            assert_eq!(hall.preferences.message(), before);
        }
    }

    /// A browser that takes nothing holds one message at most, however
    /// much changes: it is waited on for room, others are told meanwhile,
    /// and once it takes what waited it is told the newest state alone.
    #[test]
    fn a_browser_that_takes_nothing_holds_one_message_and_slows_no_other() {
        let mut hall = Hall::new();
        let slow = hall.signs_in();
        hall.sent(&slow, vec![Frame::text(HELLO)], AT);
        let mut slow = browser(slow);
        assert_eq!(FIRST.map(|_| said(&mut slow)), FIRST);
        let quick = hall.signs_in();
        let mut other = &quick;
        other.write_all(&framed(vec![Frame::text(HELLO)])).unwrap();
        give_up::wait_for("the hello to arrive", || hall.arrived(1).then_some(()));
        hall.turn(&[false, true], AT);
        let mut quick = browser(quick);
        assert_eq!(FIRST.map(|_| said(&mut quick)), FIRST);

        let long = |says: usize| says.to_string().repeat(MESSAGE_MOST / 8);
        // Changes until the slow one takes no more, and three after that.
        let mut change = 0;
        let mut stuck = None;
        while stuck.is_none_or(|stuck| change < stuck + 3) {
            change += 1;
            hall.shown = shown(change, &[row("a", &long(change))]);
            let reading = std::thread::spawn(move || {
                let types = [(); 2].map(|()| said(&mut quick));
                (quick, types)
            });
            give_up::wait_for("the quick one to be told", || {
                hall.turn(&[false, false], AT);
                reading.is_finished().then_some(())
            });
            let (back, types) = reading.join().unwrap();
            quick = back;
            assert_eq!(types, ["monitor", "sessions"]);
            assert!(matches!(hall.views.views[1].interest(), Interest::Read));
            if matches!(hall.views.views[0].interest(), Interest::ReadWrite) {
                stuck = stuck.or(Some(change));
            }
        }
        assert_eq!(hall.views.len(), 2);

        // It is told what it took and the one message that waited, then
        // the newest, and nothing of the two changes between.
        let last = long(change);
        let reading = std::thread::spawn(move || {
            let mut counts = Vec::new();
            loop {
                let message = slow.read().unwrap();
                let message = serde_json::from_str(message.to_text().unwrap());
                let message: serde_json::Value = message.unwrap();
                counts.extend(message["attention"].as_u64());
                if message["rows"][0]["name"] == last.as_str() {
                    return counts;
                }
            }
        });
        give_up::wait_for("the slow one to be told", || {
            hall.turn(&[false, false], AT);
            reading.is_finished().then_some(())
        });
        let stuck = stuck.unwrap() as u64;
        let told = (1..=stuck).chain([stuck + 3]).collect::<Vec<_>>();
        assert_eq!(reading.join().unwrap(), told);
    }

    /// The web views are attended to in their order: one that is not ready
    /// is not read, and one that closes its socket or leaves is let go
    /// while the others stay.
    #[test]
    fn a_web_view_that_leaves_is_let_go_and_the_others_stay() {
        let mut hall = Hall::new();
        let first = hall.signs_in();
        let mut second = hall.signs_in();
        let third = hall.signs_in();
        second.write_all(&framed(vec![Frame::Close(None)])).unwrap();
        give_up::wait_for("the close to arrive", || hall.arrived(1).then_some(()));
        hall.turn(&[true, false, true], AT);
        assert_eq!(hall.views.len(), 3, "it is not ready");
        hall.turn(&[false, true, false], AT);
        assert_eq!(hall.views.len(), 2);
        drop(first);
        give_up::wait_for("the end to arrive", || hall.arrived(0).then_some(()));
        hall.turn(&[true, false], AT);
        assert_eq!(hall.views.len(), 1);
        // The one that stays is the third.
        drop(hall);
        assert_eq!(rest(&third), b"");
    }

    /// A web view that sends what is no WebSocket is let go: here a frame
    /// of a kind that does not exist.
    #[test]
    fn a_web_view_that_sends_no_websocket_is_let_go() {
        let mut hall = Hall::new();
        let mut browser = hall.opened();
        browser
            .get_mut()
            .write_all(&[0x83, 0x80, 0, 0, 0, 0])
            .unwrap();
        give_up::wait_for("the frame to arrive", || hall.arrived(0).then_some(()));
        hall.turn(&[true], AT);
        assert_eq!(hall.views.len(), 0);
    }

    /// A web view whose browser is gone is over at the next thing said to
    /// it, whatever it was, and at what is left of the last.
    #[test]
    fn a_web_view_that_cannot_be_written_to_is_over() {
        let mut hall = Hall::new();
        let browser = hall.opened();
        let view = &hall.views.views[0];
        view.stream.shutdown(std::net::Shutdown::Write).unwrap();
        hall.shown = shown(1, &[]);
        hall.turn(&[false], AT);
        assert_eq!(hall.views.len(), 0);
        drop(browser);
    }

    /// More messages than a turn reads are read in the next turns, and a
    /// socket that may hold more says so.
    #[test]
    fn a_turn_reads_16_messages_at_most() {
        let mut hall = Hall::new();
        let mut browser = hall.opened();
        let ping = |at: u8| Frame::Ping(vec![at].into());
        hall.sent(browser.get_ref(), (0..20).map(ping).collect(), AT);
        assert_eq!(hall.views.held().collect::<Vec<_>>(), [true]);
        let mut pongs = [0; 48];
        browser.get_mut().read_exact(&mut pongs).unwrap();
        assert!(quiet(browser.get_ref()));
        hall.turn(&[true], AT);
        assert_eq!(hall.views.held().collect::<Vec<_>>(), [false]);
        browser.get_mut().read_exact(&mut [0; 12]).unwrap();
    }
}
