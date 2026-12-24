//! What a web view asks and is told of the session it shows (web view
//! protocol, `session_select`, `report`, `ack`, `show` and Terminal
//! bytes). What it asks goes to the thread that owns the monitor library,
//! and what that thread answers is said here ([`crate::showing`]).
//!
//! Here a message is only held to what the web view can know. It can have
//! drawn no more bytes than it was sent, and can have typed on no `show`
//! that it was not sent. A message that says otherwise is a protocol
//! violation. Whether what the user typed reaches the session is decided
//! where the session is ([`crate::library`]).
use super::Open;
use crate::{
    hello::Message,
    showing::{Ask, Line, Said},
    typed,
};
use std::cmp::Ordering;

/// What a web view was sent of its latest `show`, and what it drew.
#[derive(Debug, Eq, PartialEq)]
struct Drawing {
    /// The restoration number of the `show`.
    number: u32,
    /// How many of the bytes after the `show` are its restoration.
    restoration: u64,
    /// How many bytes it was sent after the `show`.
    sent: u64,
    /// How many of them it says that it drew.
    drawn: u64,
}

impl Drawing {
    /// The web view says that it drew `bytes` bytes since the `show`.
    /// Gives whether that made its restoration whole. None for a
    /// violation: more than it was sent, or fewer than it said before.
    fn draws(&mut self, bytes: u64) -> Option<bool> {
        if bytes > self.sent || bytes < self.drawn {
            return None;
        }
        let whole = |drawn| drawn >= self.restoration;
        let completes = !whole(self.drawn) && whole(bytes);
        self.drawn = bytes;
        Some(completes)
    }
}

/// One web view's session: its line to the library's thread, and what it
/// drew of the latest `show`.
#[derive(Debug)]
pub(super) struct Shows {
    line: Line,
    /// None until its first `show`.
    drawing: Option<Drawing>,
}

impl Shows {
    pub(super) fn on(line: Line) -> Self {
        Self {
            line,
            drawing: None,
        }
    }

    /// The web view's line to the library's thread.
    pub(super) fn line(&self) -> &Line {
        &self.line
    }

    /// Takes an `ack` of `bytes` bytes for the `show` with the number
    /// `restoration`. One for an older `show` says nothing any more. False
    /// for a violation: a `show` the web view was not sent, or what
    /// [`Drawing::draws`] refuses.
    fn acked(&mut self, restoration: u32, bytes: u64) -> bool {
        let Some(drawing) = &mut self.drawing else {
            return false;
        };
        match restoration.cmp(&drawing.number) {
            Ordering::Greater => false,
            Ordering::Less => true,
            Ordering::Equal => drawing.draws(bytes).is_some_and(|completes| {
                if completes {
                    self.line.ask(Ask::Painted(restoration));
                }
                true
            }),
        }
    }

    /// Takes the binary message `message`: what the user typed, or the
    /// mouse reported, on a `show` the web view was sent. False for a
    /// violation: a message that is not as the protocol has it, or one for
    /// a `show` that the web view was not sent.
    pub(super) fn typed(&mut self, message: &[u8]) -> bool {
        let latest = self.drawing.as_ref().map(|drawing| drawing.number);
        let sent = |typed: &Ask| matches!(typed, Ask::Typed { restoration, .. } if latest.is_some_and(|latest| *restoration <= latest));
        let typed = typed::read(message).filter(sent);
        typed.is_some_and(|typed| {
            self.line.ask(typed);
            true
        })
    }

    /// The next of its session to say to the web view, which it was sent
    /// from now on.
    pub(super) fn next(&mut self) -> Option<Said> {
        let said = self.line.next()?;
        match &said {
            Said::Show {
                number,
                restoration,
                ..
            } => {
                self.drawing = Some(Drawing {
                    number: *number,
                    restoration: *restoration as u64,
                    sent: 0,
                    drawn: 0,
                });
            }
            Said::Bytes(bytes) => {
                if let Some(drawing) = &mut self.drawing {
                    drawing.sent += bytes.len() as u64;
                }
            }
        }
        Some(said)
    }
}

impl Open {
    /// Takes `message` when it is about the session the web view shows: a
    /// `session_select`, whose `result` comes once the library's thread
    /// has answered, a `report` or an `ack`. Gives whether it was taken,
    /// as an error, and otherwise the message back.
    pub(super) fn shows(&mut self, message: Message) -> Result<Message, bool> {
        match message {
            Message::SessionSelect { id, session } => Err(self.selects(id, session)),
            Message::Report(report) => {
                self.shows.line.ask(Ask::Report(report.shown()));
                Err(true)
            }
            Message::Ack { restoration, bytes } => Err(self.shows.acked(restoration, bytes)),
            other => Ok(other),
        }
    }

    /// Takes the `session_select` with the number `id` for `session`:
    /// the library's thread is asked, and its answer is awaited. False
    /// for a number that does not rise, which asks nothing.
    fn selects(&mut self, id: u64, session: String) -> bool {
        let taken = self.requests.awaits(id);
        if taken {
            self.shows.line.ask(Ask::Select(session));
        }
        taken
    }

    /// The answer of the library's thread to the web view's
    /// `session_select`, when it waits for one and the answer is there, is
    /// its `result` from now on.
    pub(super) fn answered(&mut self) {
        if self.requests.is_awaiting()
            && let Some(answer) = self.shows.line.answer()
        {
            self.requests.settles(&answer);
        }
    }
}

#[cfg(test)]
mod tests {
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
        socket::{MESSAGE_MOST, tests::framed},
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
        };
        assert_eq!(first.asks, [Ask::Report(report)]);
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
        assert_eq!(asked(&hall).asks, [Ask::Painted(1)]);
        sends(&mut hall, &browser, ack(8));
        sends(&mut hall, &browser, ack(12));
        assert_eq!(asked(&hall).asks, [], "it is said once");
        assert_eq!(hall.views.len(), 1);

        // All at once, and with what followed.
        shown(&mut hall, &mut browser, view, 2, b"again");
        let ack = text(&json!({ "type": "ack", "restoration": 2, "bytes": 5 }));
        sends(&mut hall, &browser, ack);
        assert_eq!(asked(&hall).asks, [Ask::Painted(2)]);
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
        let typed = |restoration, kind, bytes: &[u8]| Ask::Typed {
            restoration,
            kind,
            bytes: bytes.to_vec(),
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
    /// `result` when that thread has answered, whatever the answer is.
    /// Until then nothing more is read from the web view, and the others
    /// are served.
    #[test]
    fn wmsg_03_a_session_select_has_its_result_once_the_librarys_thread_answered() {
        let mut hall = Hall::new();
        let (mut browser, view) = opened(&mut hall);
        let select =
            |id: u64| text(&json!({ "type": "session_select", "id": id, "session": "0b7c" }));
        sends(&mut hall, &browser, select(3));
        assert_eq!(asked(&hall).asks, [Ask::Select("0b7c".to_owned())]);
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

    /// A web view whose connection is over, or whose socket was closed, is
    /// gone for the library's thread from that turn.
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
        assert!(asked(&hall).gone);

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
        let many: Vec<Frame> = (0..40).map(|_| keys(1, b"k")).collect();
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
