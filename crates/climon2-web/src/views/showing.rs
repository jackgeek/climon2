//! What a web view asks and is told of the session it shows (web view
//! protocol, `session_select`, `attention_jump`, `session_take_control`, `session_acknowledge`,
//! `report`, `ack`, `break`, `show` and Terminal bytes). What it asks goes to the thread that owns the monitor library,
//! and what that thread answers is said here ([`crate::showing`]).
//!
//! Here a message is only held to what the web view can know. It can have
//! drawn no more bytes than it was sent, and can have typed on no `show`
//! that it was not sent. A message that says otherwise is a protocol
//! violation. Whether what the user typed reaches the session is decided
//! where the session is ([`crate::library`]).
use super::{Member, News, Open, ending::Drawn, window::Window};
use crate::{
    hello::Message,
    showing::{Act, Ask, Drew, Line, Request, Said, Typed},
    typed,
};

/// One web view's session: its line to the library's thread, and what it
/// was sent and drew.
#[derive(Debug)]
pub(super) struct Shows {
    line: Line,
    window: Window,
    /// The session that its user chose, or asked for control of, until the
    /// library's thread has answered.
    chosen: Option<String>,
    /// How many `show` messages it was sent.
    restorations: usize,
    /// How often its window had no room for what waited, and whether it
    /// has none now.
    stalls: usize,
    stalled: bool,
}

impl Shows {
    pub(super) fn on(line: Line) -> Self {
        Self {
            line,
            window: Window::default(),
            chosen: None,
            restorations: 0,
            stalls: 0,
            // A window that nothing was sent through has room.
            stalled: bool::default(),
        }
    }

    /// The web view's line to the library's thread.
    pub(super) fn line(&self) -> &Line {
        &self.line
    }

    /// The line alone, of a web view whose connection is over.
    pub(super) fn into_line(self) -> Line {
        self.line
    }

    /// Whether something of its session waits that may be sent now.
    pub(super) fn waits(&self) -> bool {
        self.line.waits(self.window.room())
    }

    /// Takes an `ack` of `bytes` bytes for the `show` with the number
    /// `restoration`. False for a violation, which is what
    /// [`Window::acked`] refuses.
    fn acked(&mut self, restoration: u32, bytes: u64) -> bool {
        let Some(acked) = self.window.acked(restoration, bytes) else {
            return false;
        };
        if acked.whole {
            self.line.ask(Ask::Drew(Drew::Whole(restoration)));
        }
        if acked.frees {
            self.line.resumes();
        }
        true
    }

    /// Whether the web view was sent the `show` with the number
    /// `restoration`, or a later one.
    pub(super) fn was_sent(&self, restoration: u32) -> bool {
        let latest = self.window.latest();
        latest.is_some_and(|latest| restoration <= latest)
    }

    /// Takes the binary message `message`: what the user typed, or the
    /// mouse reported, on a `show` the web view was sent. False for a
    /// violation: a message that is not as the protocol has it, or one for
    /// a `show` that the web view was not sent.
    pub(super) fn typed(&mut self, message: &[u8]) -> bool {
        let sent = |typed: &Typed| self.was_sent(typed.restoration);
        let typed = typed::read(message).filter(sent);
        typed.is_some_and(|typed| {
            self.line.ask(Ask::Typed(typed));
            true
        })
    }

    /// Takes a `break`, which the user pressed on the `show` with the number
    /// `restoration`. False for a violation: a `show` that the web view was
    /// not sent.
    fn breaks(&self, restoration: u32) -> bool {
        let sent = self.was_sent(restoration);
        if sent {
            self.line.ask(Ask::Break(restoration));
        }
        sent
    }

    /// The next of its session to say to the web view, which it was sent
    /// from now on. One that fell behind with nothing left to acknowledge
    /// will send no `ack`, so it is due its new `show` at once.
    pub(super) fn next(&mut self) -> Option<Said> {
        if self.window.is_clear() {
            self.line.resumes();
        }
        let said = self.line.next(self.window.room());
        self.stalls(said.is_none());
        let said = said?;
        match &said {
            Said::Show {
                number,
                restoration,
                ..
            } => {
                self.restorations += 1;
                self.window.shows(*number, *restoration);
            }
            Said::Bytes(bytes) => self.window.sends(bytes.len()),
        }
        Some(said)
    }

    /// Counts a stall of the acknowledged window: `held` says that
    /// nothing was given to send, and it is a stall when something of the
    /// session waits all the same. One stall lasts until something is
    /// sent again.
    fn stalls(&mut self, held: bool) {
        let stalled = held && self.line.waits(usize::MAX);
        self.stalls += usize::from(stalled && !self.stalled);
        self.stalled = stalled;
    }
}

impl Open {
    /// What the web view was sent of its sessions until now.
    pub(super) fn drawn(&self) -> Drawn {
        Drawn {
            restorations: self.shows.restorations,
            stalls: self.shows.stalls,
            discarded: self.discarded,
        }
    }

    /// Takes `message` when it is about the session the web view shows: a
    /// request about a session ([`Self::asked_of_a_session`]), a `report`, an
    /// `ack` or a `break`. Gives whether it was taken, as an error, and otherwise the
    /// message back.
    pub(super) fn shows(&mut self, message: Message) -> Result<Message, bool> {
        let message = self.jumps(message)?;
        let message = self.asked_of_a_session(message)?;
        self.told(message)
    }

    /// Takes `message` when it is a `report`, an `ack` or a `break`, and otherwise gives
    /// it back, as [`Self::shows`] does.
    fn told(&mut self, message: Message) -> Result<Message, bool> {
        match message {
            Message::Report(report) => {
                self.shows.line.ask(Ask::Report(report.shown()));
                Err(true)
            }
            Message::Ack { restoration, bytes } => Err(self.shows.acked(restoration, bytes)),
            Message::Break { restoration } => Err(self.shows.breaks(restoration)),
            other => Ok(other),
        }
    }

    /// Takes `message` when it is an `attention_jump`, whose `result` comes
    /// once the library's thread has answered. That thread says which
    /// session it went to. Gives whether it was taken, as an error, and
    /// otherwise the message back.
    fn jumps(&mut self, message: Message) -> Result<Message, bool> {
        if let Message::AttentionJump { id } = message {
            return Err(self.asks(id, Ask::Request(Request::Jump)));
        }
        Ok(message)
    }

    /// Takes `message` when it is a `session_select`, a
    /// `session_take_control` or a `session_acknowledge`, whose `result`
    /// comes once the library's thread has answered. The first two choose
    /// the session, and the last one does not. Gives whether it was taken,
    /// as an error, and otherwise the message back.
    fn asked_of_a_session(&mut self, message: Message) -> Result<Message, bool> {
        let (id, session, request) = match message {
            Message::SessionSelect { id, session } => {
                (id, session.clone(), Request::Select(session))
            }
            Message::SessionTakeControl { id, session } => {
                let takes = Request::OfSelected(Act::TakeControl, session.clone());
                (id, session, takes)
            }
            Message::SessionAcknowledge { id, session } => {
                let back = Request::OfSelected(Act::Acknowledge, session);
                return Err(self.asks(id, Ask::Request(back)));
            }
            other => return Ok(other),
        };
        self.shows.chosen = Some(session);
        Err(self.asks(id, Ask::Request(request)))
    }

    /// Takes the request with the number `id` that asks `ask` about a
    /// session, a `session_select`, a `session_take_control`, an
    /// `annotations_set` or a `session_delete`: the library's thread is asked, and its answer
    /// is awaited. False for a number that does not rise, which asks
    /// nothing.
    pub(super) fn asks(&mut self, id: u64, ask: Ask) -> bool {
        let taken = self.requests.awaits(id);
        if taken {
            self.shows.line.ask(ask);
        }
        taken
    }

    /// The answer of the library's thread to the web view's
    /// `session_select`, `attention_jump`, `session_take_control`, `paste`,
    /// `annotations_set`, `session_delete` or `snapshot_take`, when it waits for one and the answer is there,
    /// is its `result` from now on, but for a snapshot that is there, which goes first. A session that its user has so is the
    /// one that its `browser` showed last, before the web view is told.
    pub(super) fn answered(&mut self, browser: &Member, news: &News<'_>) {
        if self.requests.is_awaiting()
            && let Some(answer) = self.shows.line.answer()
        {
            let jumped = self.shows.line.jumped();
            let chosen = self.shows.chosen.take().filter(|_| answer.is_ok());
            let chosen = chosen.or(jumped);
            news.revoking.remembers(&browser.paired, chosen);
            if !self.sends_copy(&answer) {
                self.requests.settles(&answer);
            }
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    // WTERM-04 of the web monitor acceptance documents, in the crate: what
    // a web view may say of what it drew and typed. Each expectation is
    // written from the web view protocol's "Terminal bytes" and its pages
    // for `ack`, `report`, `session_select` and `show`.
    use super::super::tests::{AT, Frame, Hall, said, told};
    use super::*;
    use crate::{
        asked::{Code, Refusal},
        showing::{
            Asked, Kind, Presence, Report,
            tests::{VIEWED, show},
        },
        socket::{
            MESSAGE_MOST,
            tests::{framed, roomy},
        },
    };
    use climon2_test_term::give_up;
    use serde_json::json;
    use std::{io::Write, net::TcpStream};
    use tungstenite::{Message, WebSocket};

    /// What the one web view asked since this was last read, with whether
    /// it is gone.
    fn asked(hall: &Hall) -> Asked {
        let mut asked = hall.lines.asked();
        assert_eq!(asked.len(), 1, "{asked:?}");
        asked.remove(0)
    }

    /// The web view of `hall`, which said `hello`, and its number.
    fn opened(hall: &mut Hall) -> (WebSocket<TcpStream>, crate::showing::Viewing) {
        let browser = hall.opened();
        let first = asked(hall);
        // The report of the protocol's own `hello`.
        let report = Report {
            presence: Presence::Viewed,
            focused: true,
            size: Some((120, 40)),
            visible: true,
        };
        assert_eq!(first.asks[0], Ask::Report(report));
        assert!(matches!(first.asks[1..], [Ask::Page(_)]), "{first:?}");
        assert!(!first.gone);
        (browser, first.view)
    }

    /// The web view's browser sends `message`, and a turn reads it.
    fn sends(hall: &mut Hall, browser: &WebSocket<TcpStream>, message: Frame) {
        hall.sent(browser.get_ref(), vec![message], AT);
    }

    fn text(message: &serde_json::Value) -> Frame {
        Frame::text(message.to_string())
    }

    /// The binary message for `bytes` typed on the `show` `restoration`.
    fn keys(restoration: u32, bytes: &[u8]) -> Frame {
        Frame::binary([&restoration.to_be_bytes()[..], &[0], bytes].concat())
    }

    /// Whether the web view's socket was closed for a violation: the next
    /// thing its browser reads is the close with 4007.
    fn violated(browser: &mut WebSocket<TcpStream>) -> bool {
        match browser.read() {
            Ok(Message::Close(Some(frame))) => u16::from(frame.code) == 4007,
            other => panic!("{other:?}"),
        }
    }

    /// The web view is shown `restoration` under the number `number`, and
    /// has read all of it.
    fn shown(
        hall: &mut Hall,
        browser: &mut WebSocket<TcpStream>,
        view: crate::showing::Viewing,
        number: u32,
        restoration: &[u8],
    ) {
        hall.lines.show(view, show(number, restoration));
        hall.turn(&[false], AT);
        assert_eq!(
            browser.read().unwrap(),
            Message::text(format!("show {number}"))
        );
        for part in restoration.chunks(MESSAGE_MOST) {
            assert_eq!(browser.read().unwrap(), Message::binary(part.to_vec()));
        }
    }

    /// The `ack` of `bytes` bytes for the `show` `restoration`.
    pub(in crate::views) fn acks(restoration: u32, bytes: usize) -> Frame {
        text(&json!({ "type": "ack", "restoration": restoration, "bytes": bytes }))
    }

    /// Reads messages until `bytes` bytes of the session came, and has the
    /// web monitor turn meanwhile, as often as it says that it needs no
    /// wait.
    pub(in crate::views) fn draws(
        hall: &mut Hall,
        browser: WebSocket<TcpStream>,
        bytes: usize,
    ) -> WebSocket<TcpStream> {
        let mut browser = browser;
        let reading = std::thread::spawn(move || {
            let mut drawn = 0;
            while drawn < bytes {
                drawn += browser.read().unwrap().into_data().len();
            }
            assert_eq!(drawn, bytes);
            browser
        });
        give_up::wait_for("the session's bytes", || {
            hall.turn(&[false], AT);
            reading.is_finished().then_some(())
        });
        reading.join().unwrap()
    }

    /// Whether the web view is attended to without a wait.
    fn is_held(hall: &Hall) -> bool {
        hall.views.held().any(|held| held)
    }

    /// WLIM-07 (M17, M20): a restoration larger than the window is sent as
    /// far as 512 KiB are unacknowledged and not a byte more, whatever
    /// waits. The web view is told everything else meanwhile, stays while
    /// it answers pings, and what waits for it wakes no wait. An `ack`
    /// that leaves a byte less room than the next message needs sends
    /// nothing, and one more byte sends it.
    #[test]
    fn wlim_07_a_restoration_larger_than_the_window_is_sent_as_it_is_acknowledged() {
        let mut hall = Hall::new();
        let (mut browser, view) = opened(&mut hall);
        roomy(browser.get_ref());
        hall.lines.show(view, show(1, &vec![b'r'; 589_829]));
        hall.turn(&[false], AT);
        assert_eq!(browser.read().unwrap(), Message::text("show 1"));
        let mut browser = draws(&mut hall, browser, 524_288);
        hall.turn(&[false], AT);
        assert!(super::super::tests::quiet(browser.get_ref()));
        assert!(!is_held(&hall), "it waits for an ack");

        for seconds in [5, 10, 15, 20] {
            let now = AT + std::time::Duration::from_secs(seconds);
            hall.turn(&[false], now);
            assert_eq!(said(&mut browser), "ping");
            let pong = text(&json!({ "type": "pong" }));
            hall.sent(browser.get_ref(), vec![pong], now);
        }
        let selected = json!({ "type": "selection", "session": "0b7c" });
        hall.lines.select(view, selected.to_string());
        hall.turn(&[false], AT);
        assert_eq!(told(&mut browser), selected);

        sends(&mut hall, &browser, acks(1, 65_535));
        assert!(super::super::tests::quiet(browser.get_ref()));
        assert!(!is_held(&hall));
        sends(&mut hall, &browser, acks(1, 65_536));
        let browser = draws(&mut hall, browser, 65_536);
        assert!(super::super::tests::quiet(browser.get_ref()));
        assert_eq!(asked(&hall).asks, []);
        sends(&mut hall, &browser, acks(1, 65_541));
        let browser = draws(&mut hall, browser, 5);
        sends(&mut hall, &browser, acks(1, 589_829));
        assert_eq!(asked(&hall).asks, [Ask::Drew(Drew::Whole(1))]);
        assert_eq!(hall.views.len(), 1);
    }

    /// WLIM-07 (M18, M20): a web view that fell behind is asked for a new
    /// `show` once, at its next `ack` that says it drew more, and not by
    /// one that says nothing new. One that has acknowledged everything
    /// sends no `ack` any more, and is due its `show` at once.
    #[test]
    fn wlim_07_one_new_show_is_asked_for_when_acknowledgements_resume() {
        let mut hall = Hall::new();
        let (mut browser, view) = opened(&mut hall);
        shown(&mut hall, &mut browser, view, 1, b"restored");
        assert!(hall.lines.live(view, &vec![b'l'; 1_048_577]));
        assert!(!is_held(&hall));
        hall.turn(&[false], AT);
        sends(&mut hall, &browser, acks(1, 0));
        assert_eq!(asked(&hall).asks, [], "it drew nothing yet");
        sends(&mut hall, &browser, acks(1, 1));
        assert_eq!(asked(&hall).asks, [Ask::Drew(Drew::Again)]);
        sends(&mut hall, &browser, acks(1, 8));
        assert_eq!(
            asked(&hall).asks,
            [Ask::Drew(Drew::Whole(1))],
            "it asks once"
        );

        shown(&mut hall, &mut browser, view, 2, b"again");
        sends(&mut hall, &browser, acks(2, 5));
        assert_eq!(asked(&hall).asks, [Ask::Drew(Drew::Whole(2))]);
        assert!(hall.lines.live(view, &vec![b'l'; 1_048_577]));
        hall.turn(&[false], AT);
        hall.turn(&[false], AT);
        assert_eq!(asked(&hall).asks, [Ask::Drew(Drew::Again)]);
        assert!(super::super::tests::quiet(browser.get_ref()));
        assert_eq!(hall.views.len(), 1);
    }

    /// WLIM-07 (M17): what is on its way of an older `show` takes room in
    /// the window until the new one is acknowledged, for which an `ack` of
    /// no bytes is enough. The new `show` itself waits for nothing.
    #[test]
    fn wlim_07_a_new_show_waits_for_no_ack_and_its_bytes_do() {
        let mut hall = Hall::new();
        let (mut browser, view) = opened(&mut hall);
        roomy(browser.get_ref());
        hall.lines.show(view, show(1, &vec![b'r'; 524_288]));
        hall.turn(&[false], AT);
        assert_eq!(browser.read().unwrap(), Message::text("show 1"));
        let mut browser = draws(&mut hall, browser, 524_288);
        hall.lines.show(view, show(2, b"new"));
        hall.turn(&[false], AT);
        assert_eq!(browser.read().unwrap(), Message::text("show 2"));
        hall.turn(&[false], AT);
        sends(&mut hall, &browser, acks(1, 524_288));
        assert!(super::super::tests::quiet(browser.get_ref()));
        sends(&mut hall, &browser, acks(2, 0));
        assert_eq!(browser.read().unwrap(), Message::binary(b"new".to_vec()));
        assert_eq!(asked(&hall).asks, []);
        assert_eq!(hall.views.len(), 1);
    }

    /// What a web view drew is whole once it says that it drew as many
    /// bytes as its restoration has, in one `ack` or in several, and the
    /// library's thread hears that once. Bytes that followed the
    /// restoration count for nothing more.
    #[test]
    fn wterm_04_a_restoration_is_painted_once_all_of_it_is_acknowledged() {
        let mut hall = Hall::new();
        let (mut browser, view) = opened(&mut hall);
        shown(&mut hall, &mut browser, view, 1, b"restored");
        hall.lines.live(view, b"live");
        hall.turn(&[false], AT);
        assert_eq!(browser.read().unwrap(), Message::binary(b"live".to_vec()));
        let ack = |bytes: u64| text(&json!({ "type": "ack", "restoration": 1, "bytes": bytes }));
        sends(&mut hall, &browser, ack(0));
        sends(&mut hall, &browser, ack(7));
        assert_eq!(asked(&hall).asks, [], "one byte is not drawn yet");
        sends(&mut hall, &browser, ack(7));
        sends(&mut hall, &browser, ack(8));
        assert_eq!(asked(&hall).asks, [Ask::Drew(Drew::Whole(1))]);
        sends(&mut hall, &browser, ack(8));
        sends(&mut hall, &browser, ack(12));
        assert_eq!(asked(&hall).asks, [], "it is said once");
        assert_eq!(hall.views.len(), 1);

        // All at once, and with what followed.
        shown(&mut hall, &mut browser, view, 2, b"again");
        let ack = text(&json!({ "type": "ack", "restoration": 2, "bytes": 5 }));
        sends(&mut hall, &browser, ack);
        assert_eq!(asked(&hall).asks, [Ask::Drew(Drew::Whole(2))]);
        // An `ack` for the `show` before says nothing any more.
        let late = text(&json!({ "type": "ack", "restoration": 1, "bytes": 99 }));
        sends(&mut hall, &browser, late);
        assert_eq!(asked(&hall).asks, []);
        assert_eq!(hall.views.len(), 1);

        // A restoration of no bytes is whole when the web view says so.
        shown(&mut hall, &mut browser, view, 3, b"");
        assert_eq!(asked(&hall).asks, []);
        let ack = text(&json!({ "type": "ack", "restoration": 3, "bytes": 0 }));
        sends(&mut hall, &browser, ack.clone());
        assert_eq!(asked(&hall).asks, [], "nothing became whole by it");
        hall.lines.live(view, b"x");
        hall.turn(&[false], AT);
        browser.read().unwrap();
        sends(
            &mut hall,
            &browser,
            text(&json!({ "type": "ack", "restoration": 3, "bytes": 1 })),
        );
        assert_eq!(asked(&hall).asks, []);
    }

    /// An `ack` is a violation when it names a `show` the web view was not
    /// sent, more bytes than it was sent, or fewer than it said before.
    /// Nothing of it is passed on.
    #[test]
    fn wterm_04_an_ack_of_what_was_not_sent_is_a_violation() {
        let ack = |restoration: u32, bytes: u64| {
            text(&json!({ "type": "ack", "restoration": restoration, "bytes": bytes }))
        };
        // Before any `show`.
        let mut hall = Hall::new();
        let (mut browser, _) = opened(&mut hall);
        sends(&mut hall, &browser, ack(0, 0));
        assert!(violated(&mut browser));

        for (wrong, why) in [
            (ack(2, 0), "a show it was not sent"),
            (ack(1, 9), "a byte more than it was sent"),
        ] {
            let mut hall = Hall::new();
            let (mut browser, view) = opened(&mut hall);
            shown(&mut hall, &mut browser, view, 1, b"restored");
            sends(&mut hall, &browser, wrong);
            assert!(violated(&mut browser), "{why}");
            assert_eq!(asked(&hall).asks, [], "{why}");
        }

        let mut hall = Hall::new();
        let (mut browser, view) = opened(&mut hall);
        shown(&mut hall, &mut browser, view, 1, b"restored");
        sends(&mut hall, &browser, ack(1, 3));
        assert_eq!(hall.views.len(), 1);
        sends(&mut hall, &browser, ack(1, 2));
        assert!(violated(&mut browser), "fewer than before");
        assert_eq!(asked(&hall).asks, []);
    }

    /// What the user typed and what the mouse reported go to the
    /// library's thread with the number of the `show` they were made on,
    /// the latest or one before it. A binary message is a violation
    /// before any `show`, for a `show` that the web view was not sent,
    /// and when it is not as the protocol has it.
    #[test]
    fn wterm_04_input_is_passed_on_with_its_restoration_number() {
        let mut hall = Hall::new();
        let (mut browser, view) = opened(&mut hall);
        shown(&mut hall, &mut browser, view, 4, b"restored");
        sends(&mut hall, &browser, keys(4, b"ls\r"));
        sends(&mut hall, &browser, keys(3, b"old"));
        let report = Frame::binary(vec![0, 0, 0, 4, 1, 0x1b, b'[', b'M']);
        sends(&mut hall, &browser, report);
        let typed = |restoration, kind, bytes: &[u8]| {
            Ask::Typed(Typed {
                restoration,
                kind,
                bytes: bytes.to_vec(),
            })
        };
        assert_eq!(
            asked(&hall).asks,
            [
                typed(4, Kind::Keys, b"ls\r"),
                typed(3, Kind::Keys, b"old"),
                typed(4, Kind::Pointer, b"\x1b[M"),
            ]
        );
        assert_eq!(hall.views.len(), 1);
        sends(&mut hall, &browser, keys(5, b"early"));
        assert!(violated(&mut browser));
        assert_eq!(asked(&hall).asks, []);

        for (wrong, why) in [
            (keys(4, b""), "no bytes"),
            (Frame::binary(vec![0, 0, 0, 4, 2, b'a']), "no such kind"),
            (Frame::binary(vec![0, 0, 4]), "no head"),
        ] {
            let mut hall = Hall::new();
            let (mut browser, view) = opened(&mut hall);
            shown(&mut hall, &mut browser, view, 4, b"restored");
            sends(&mut hall, &browser, wrong);
            assert!(violated(&mut browser), "{why}");
            assert_eq!(asked(&hall).asks, [], "{why}");
        }
        let mut hall = Hall::new();
        let (mut browser, _) = opened(&mut hall);
        sends(&mut hall, &browser, keys(0, b"a"));
        assert!(violated(&mut browser), "before any show");
    }

    /// The `break` for the `show` `restoration`.
    fn breaks(restoration: u32) -> Frame {
        text(&json!({ "type": "break", "restoration": restoration }))
    }

    /// WMSG-03, WTERM-04 (#2373): Ctrl+Break goes to the library's thread
    /// between the keys that its user pressed around it, with the number of
    /// its `show`, and has no answer. It is a violation as input is: before
    /// any `show`, and for one that the web view was not sent.
    #[test]
    fn wterm_04_ctrl_break_is_passed_on_between_the_keys_around_it() {
        let mut hall = Hall::new();
        let (mut browser, view) = opened(&mut hall);
        shown(&mut hall, &mut browser, view, 4, b"restored");
        let around = [keys(4, b"a"), breaks(4), breaks(3), keys(4, b"b")];
        hall.sent(browser.get_ref(), around.to_vec(), AT);
        let typed = |bytes: &[u8]| {
            Ask::Typed(Typed {
                restoration: 4,
                kind: Kind::Keys,
                bytes: bytes.to_vec(),
            })
        };
        assert_eq!(
            asked(&hall).asks,
            [typed(b"a"), Ask::Break(4), Ask::Break(3), typed(b"b")]
        );
        assert!(super::super::tests::quiet(browser.get_ref()), "no answer");
        sends(&mut hall, &browser, breaks(5));
        assert!(violated(&mut browser));
        assert_eq!(asked(&hall).asks, []);

        let mut hall = Hall::new();
        let (mut browser, _) = opened(&mut hall);
        sends(&mut hall, &browser, breaks(0));
        assert!(violated(&mut browser), "before any show");
    }

    /// A `report` goes to the library's thread as what it says, and has
    /// no answer.
    #[test]
    fn a_report_is_passed_on() {
        let mut hall = Hall::new();
        let (browser, _) = opened(&mut hall);
        let report = json!({
            "type": "report", "visible": true, "focused": false, "presence": "glanced",
            "size": { "columns": 80, "rows": 24 }, "scrolled": false, "highlighted": null,
        });
        sends(&mut hall, &browser, text(&report));
        let reported = Report {
            presence: Presence::Glanced,
            focused: false,
            size: Some((80, 24)),
            visible: true,
        };
        assert_eq!(asked(&hall).asks, [Ask::Report(reported)]);
        assert_ne!(reported, VIEWED);
        assert!(super::super::tests::quiet(browser.get_ref()));
    }

    /// A web view whose session has something to say that its connection
    /// has room for is attended to without waiting, and not once that is
    /// said.
    #[test]
    fn what_waits_of_a_session_is_said_without_waiting_for_the_connection() {
        let mut hall = Hall::new();
        let (mut browser, view) = opened(&mut hall);
        assert_eq!(hall.views.held().collect::<Vec<_>>(), [false]);
        hall.lines.show(view, show(1, b"restored"));
        assert_eq!(hall.views.held().collect::<Vec<_>>(), [true]);
        hall.turn(&[false], AT);
        assert_eq!(browser.read().unwrap(), Message::text("show 1"));
        assert_eq!(
            browser.read().unwrap(),
            Message::binary(b"restored".to_vec())
        );
        assert_eq!(hall.views.held().collect::<Vec<_>>(), [false]);
    }

    /// A `session_select` goes to the library's thread and has its one
    /// `result` when that thread has answered, whatever the answer is, and
    /// so does a `session_take_control`.
    /// Until then nothing more is read from the web view, and the others
    /// are served.
    #[test]
    fn wmsg_03_a_request_about_a_session_has_its_result_once_the_librarys_thread_answered() {
        let mut hall = Hall::new();
        let (mut browser, view) = opened(&mut hall);
        let select =
            |id: u64| text(&json!({ "type": "session_select", "id": id, "session": "0b7c" }));
        sends(&mut hall, &browser, select(3));
        assert_eq!(
            asked(&hall).asks,
            [Ask::Request(Request::Select("0b7c".to_owned()))]
        );
        // What it sends meanwhile waits, and wakes no wait: the loop does
        // not turn for a message that it does not read yet.
        let ping = framed(vec![text(&json!({ "type": "ping" }))]);
        browser.get_ref().write_all(&ping).unwrap();
        give_up::wait_for("the ping to arrive", || hall.reached(0).then_some(()));
        for _ in 0..3 {
            assert!(!hall.arrived(0), "what waits unread wakes no wait");
            hall.turn(&[false], AT);
        }
        assert!(super::super::tests::quiet(browser.get_ref()));
        // The answer is found in a turn that nothing woke, and then what
        // waited is read.
        hall.lines.answer(view, Ok(()));
        hall.turn(&[false], AT);
        assert_eq!(
            told(&mut browser),
            json!({ "type": "result", "id": 3, "error": null })
        );
        assert!(hall.arrived(0), "what waited is waited on again");
        hall.turn(&[true], AT);
        assert_eq!(said(&mut browser), "pong");

        sends(&mut hall, &browser, select(4));
        let gone = Refusal {
            code: Code::Gone,
            text: None,
        };
        hall.lines.answer(view, Err(gone));
        hall.turn(&[true], AT);
        let error = json!({ "code": "gone", "text": null });
        assert_eq!(
            told(&mut browser),
            json!({ "type": "result", "id": 4, "error": error })
        );
        // `session_take_control` is asked and answered the same way.
        asked(&hall);
        let take = json!({ "type": "session_take_control", "id": 5, "session": "0b7c" });
        sends(&mut hall, &browser, text(&take));
        assert_eq!(
            asked(&hall).asks,
            [Ask::Request(Request::OfSelected(
                Act::TakeControl,
                "0b7c".to_owned()
            ))]
        );
        hall.turn(&[false], AT);
        assert!(
            super::super::tests::quiet(browser.get_ref()),
            "no answer yet"
        );
        hall.lines.answer(view, Ok(()));
        hall.turn(&[false], AT);
        assert_eq!(
            told(&mut browser),
            json!({ "type": "result", "id": 5, "error": null })
        );
        // So is `session_acknowledge`.
        let back = json!({ "type": "session_acknowledge", "id": 6, "session": "0b7c" });
        sends(&mut hall, &browser, text(&back));
        assert_eq!(
            asked(&hall).asks,
            [Ask::Request(Request::OfSelected(
                Act::Acknowledge,
                "0b7c".to_owned()
            ))]
        );
        hall.lines.answer(view, Ok(()));
        hall.turn(&[false], AT);
        assert_eq!(
            told(&mut browser),
            json!({ "type": "result", "id": 6, "error": null })
        );
        // A number that does not rise is a violation, and asks nothing.
        asked(&hall);
        sends(&mut hall, &browser, select(4));
        assert!(violated(&mut browser));
        assert_eq!(asked(&hall).asks, []);
    }

    /// A web view is told its `selection` again whenever the library's
    /// thread gives it another, and a `show` only after everything else
    /// that it is told.
    #[test]
    fn wterm_04_a_selection_is_told_when_it_changes_and_a_show_after_the_state() {
        let mut hall = Hall::new();
        assert_eq!(hall.lines.asked(), [], "no web view before a hello");
        let (mut browser, view) = opened(&mut hall);
        // The `show` is there first, and is said last.
        hall.lines.show(view, show(1, b"restored"));
        let selected = json!({ "type": "selection", "session": "0b7c" });
        hall.lines.select(view, selected.to_string());
        hall.turn(&[false], AT);
        assert_eq!(told(&mut browser), selected);
        assert_eq!(browser.read().unwrap(), Message::text("show 1"));
        assert_eq!(
            browser.read().unwrap(),
            Message::binary(b"restored".to_vec())
        );
        hall.lines
            .select(view, crate::showing::NO_SELECTION.to_owned());
        hall.turn(&[false], AT);
        assert_eq!(told(&mut browser)["view"], "none");
        hall.turn(&[false], AT);
        assert!(
            super::super::tests::quiet(browser.get_ref()),
            "it is told once"
        );
    }

    /// A web view whose socket was closed is gone for the library's
    /// thread from that turn. One whose connection is over is away from
    /// that turn, for its grace (`lingering`).
    #[test]
    fn a_web_view_that_is_closed_or_left_is_gone_for_the_librarys_thread() {
        let mut hall = Hall::new();
        let (browser, _) = opened(&mut hall);
        drop(browser);
        crate::socket::tests::connected();
        climon2_test_term::give_up::wait_for("the web view to be let go", || {
            hall.turn(&[true], AT);
            (hall.views.len() == 0).then_some(())
        });
        let left = asked(&hall);
        assert!(left.away && !left.gone);

        let mut hall = Hall::new();
        let (mut browser, _) = opened(&mut hall);
        sends(&mut hall, &browser, Frame::text("no message"));
        assert!(violated(&mut browser));
        assert!(asked(&hall).gone, "a closed socket shows nothing");
    }

    /// While 16 asks of a web view wait for the library's thread, nothing
    /// more is read from it. Once they are taken the rest is read.
    #[test]
    fn a_web_view_whose_asks_wait_is_read_no_further() {
        let mut hall = Hall::new();
        let (mut browser, view) = opened(&mut hall);
        shown(&mut hall, &mut browser, view, 1, b"restored");
        // Keys and mouse reports in turn, which never wait as one.
        let typed = |at: u8| Frame::binary(vec![0, 0, 0, 1, at % 2, b'k']);
        let many: Vec<Frame> = (0..40).map(typed).collect();
        hall.sent(browser.get_ref(), many, AT);
        for _ in 0..3 {
            hall.turn(&[true], AT);
        }
        assert_eq!(asked(&hall).asks.len(), 16);
        hall.turn(&[true], AT);
        assert_eq!(asked(&hall).asks.len(), 16);
        hall.turn(&[true], AT);
        hall.turn(&[true], AT);
        assert_eq!(asked(&hall).asks.len(), 8);
        assert_eq!(hall.views.len(), 1);
    }
}
