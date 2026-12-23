//! The connections of web views: each a socket on which a paired browser
//! signed in ([`crate::visitors`]). They are no visitors' any more: they
//! do not count among the visitors, and no visitor takes one's place.
//!
//! A web view has [`HELLO_WITHIN`] from its sign-in to say `hello`, and is
//! told nothing before. From then on it is told what the monitor shows
//! ([`crate::telling`]) and pinged ([`crate::heartbeat`]). What the
//! protocol does not allow, or not yet, closes its socket with 4007
//! ([`crate::hello`]). One that is late or silent is let go without a
//! close code, which its page takes for a lost connection.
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
use crate::{
    board::Shown,
    browsers::Paired,
    heartbeat::Heartbeat,
    hello::{self, Message},
    setup::Setup,
    socket::{Heard, Socket, close},
    telling::Told,
    visitors::Signed,
};
use climon2_platform::waiting::{Interest, Watch};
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

/// What every web view of a turn is told, and when.
pub(crate) struct News<'a> {
    /// The turn's time on the monotonic clock.
    pub(crate) now: Duration,
    /// The newest state of the monitor.
    pub(crate) shown: &'a Arc<Shown>,
    pub(crate) setup: &'a Setup,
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
    told: Told,
}

/// One web view's connection.
#[derive(Debug)]
struct View {
    stream: TcpStream,
    socket: Socket,
    browser: Paired,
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

    /// Takes the message `text`, which came at `now`. False when the
    /// protocol does not allow it now.
    fn takes(&mut self, text: &str, now: Duration) -> bool {
        match (self, hello::read(text)) {
            // What a browser sent before it read the close is discarded.
            (Self::Closing(_), _) => true,
            (stage @ Self::Greeting(_), Some(Message::Hello(_))) => {
                *stage = Self::Open(Open::at(now));
                true
            }
            (Self::Open(open), Some(message)) => open.takes(&message),
            _ => false,
        }
    }
}

impl Open {
    /// A web view that said `hello` at `now`.
    fn at(now: Duration) -> Self {
        Self {
            heartbeat: Heartbeat::from(now),
            asked: false,
            told: Told::default(),
        }
    }

    /// Takes `message`. False when it is not allowed after `hello`.
    fn takes(&mut self, message: &Message) -> bool {
        match message {
            Message::Ping {} => self.asked = true,
            Message::Pong {} => {}
            Message::Hello(_) => return false,
        }
        true
    }

    /// The next message for the web view of `browser`. None when there is
    /// nothing to say.
    fn next(&mut self, browser: &Paired, news: &News<'_>) -> Option<String> {
        if std::mem::take(&mut self.asked) {
            return Some(PONG.to_owned());
        }
        if self.heartbeat.pings(news.now) {
            return Some(PING.to_owned());
        }
        self.told.next(news.shown, || news.setup.message(browser))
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
        Self {
            stream,
            socket,
            browser,
            stage: Stage::Greeting(now + HELLO_WITHIN),
        }
    }

    /// A turn: lets a late one go, reads what it sent when it is `ready`,
    /// and says what there is to say. False when its connection is over.
    fn attended(&mut self, ready: bool, news: &News<'_>) -> bool {
        !self.stage.late(news.now) && self.is_there(ready, news.now) && self.speaks(news)
    }

    /// Reads what it sent when it is `ready`. False when its connection is
    /// over or was silent for too long. One that seems silent is read
    /// first, so that a web monitor that stood still for a while finds what
    /// came meanwhile.
    fn is_there(&mut self, ready: bool, now: Duration) -> bool {
        let read = ready || self.stage.silent(now);
        (!read || self.listens(now)) && !self.stage.silent(now)
    }

    /// Reads what it sent, a turn's worth at most. False when its
    /// connection is over.
    fn listens(&mut self, now: Duration) -> bool {
        for _ in 0..TURN_MESSAGES {
            match self.socket.hear(&self.stream) {
                Heard::Over => return false,
                Heard::Nothing => return true,
                heard => self.hears(&heard, now),
            }
        }
        true
    }

    /// Something came at `now`: what the protocol does not allow closes
    /// the socket.
    fn hears(&mut self, heard: &Heard, now: Duration) {
        self.stage.heard(now);
        if let Heard::Said(text) = heard
            && !self.stage.takes(text, now)
        {
            // One whose close cannot be written is over at its next write.
            self.socket.close(&self.stream, close::VIOLATION);
            self.stage = Stage::Closing(now + CLOSE_WITHIN);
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
    /// waits to be written to it.
    fn interest(&self) -> Interest {
        if self.socket.unsent() {
            Interest::ReadWrite
        } else {
            Interest::Read
        }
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
        self.views.iter().map(|view| view.socket.may_hold_more())
    }

    /// Gives each web view its turn: one whose slot of `ready`, in the
    /// order of [`Self::watches`], says so is read, and each is told what
    /// is new in `news`. Lets go of those whose connections are over.
    pub(crate) fn attend(&mut self, ready: &[bool], news: &News<'_>) {
        let mut ready = ready.iter().copied();
        self.views
            .retain_mut(|view| view.attended(ready.next().unwrap_or_default(), news));
    }

    /// How many web views are connected.
    pub(crate) fn len(&self) -> usize {
        self.views.len()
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
        signin::tests::{HERE, paired_at},
        socket::{
            MESSAGE_MOST,
            tests::{browser, closing, connected, framed, rest},
        },
    };
    use climon2_core::config::web::WebConfig;
    use climon2_test_term::give_up;
    use std::io::{Read, Write};
    use tungstenite::{Message as Frame, WebSocket};

    /// When these tests' web views sign in.
    const AT: Duration = Duration::from_secs(50);
    const MILLI: Duration = Duration::from_millis(1);
    const SECOND: Duration = Duration::from_secs(1);

    /// Web views, and what the monitor shows them.
    struct Hall {
        views: Views,
        shown: Arc<Shown>,
        setup: Setup,
    }

    impl Hall {
        fn new() -> Self {
            Self {
                views: Views::default(),
                shown: shown(0, &[]),
                setup: Setup::of(&WebConfig::parse(b"").unwrap()),
            }
        }

        /// A web view that signs in at [`AT`]: its browser's end.
        fn signs_in(&mut self) -> TcpStream {
            let (browser, stream) = connected();
            let signed = Signed {
                stream,
                socket: Socket::after(Vec::new()),
                browser: paired_at(HERE, "Phone"),
                since: AT,
            };
            self.views.admit(vec![signed], AT);
            browser
        }

        fn turn(&mut self, ready: &[bool], now: Duration) {
            let news = News {
                now,
                shown: &self.shown,
                setup: &self.setup,
            };
            self.views.attend(ready, &news);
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
            let first = ["setup", "monitor", "sessions", "selection"];
            assert_eq!(first.map(|_| said(&mut browser)), first);
            browser
        }
    }

    /// The type of the next message the web monitor sent.
    fn said(browser: &mut WebSocket<TcpStream>) -> String {
        let message = browser.read().unwrap();
        let message = message.to_text().unwrap();
        let message: serde_json::Value = serde_json::from_str(message).unwrap();
        message["type"].as_str().unwrap().to_owned()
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

    /// A browser that takes nothing holds one message at most, however
    /// much changes: it is waited on for room, others are told meanwhile,
    /// and once it takes what waited it is told the newest state alone.
    #[test]
    fn a_browser_that_takes_nothing_holds_one_message_and_slows_no_other() {
        let mut hall = Hall::new();
        let slow = hall.signs_in();
        hall.sent(&slow, vec![Frame::text(HELLO)], AT);
        let mut slow = browser(slow);
        assert_eq!([(); 4].map(|()| said(&mut slow))[3], "selection");
        let quick = hall.signs_in();
        let mut other = &quick;
        other.write_all(&framed(vec![Frame::text(HELLO)])).unwrap();
        give_up::wait_for("the hello to arrive", || hall.arrived(1).then_some(()));
        hall.turn(&[false, true], AT);
        let mut quick = browser(quick);
        assert_eq!([(); 4].map(|()| said(&mut quick))[3], "selection");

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
