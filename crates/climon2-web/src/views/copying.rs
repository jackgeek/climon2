//! The copy panel's snapshot as a web view is sent it (web view protocol,
//! `snapshot_take`, `part` and `part_ack`). The library's thread takes it
//! ([`crate::library`]), and from then on it is there for the web view
//! ([`crate::showing`]). Here it goes in parts, each made as it is sent, no
//! more than [`UNACKNOWLEDGED_MOST`] of them before the web view has taken
//! the first, and its `result` follows the last.
//!
//! Other messages pass between the parts: a part goes when there is no other
//! text to tell, and its session's bytes go while the parts wait to be
//! acknowledged. A web view has one snapshot at a time. When the session
//! goes from the web view, the snapshot goes too, and its request is
//! answered with an error.
use super::Open;
use crate::{
    asked::{Answer, Code, Refusal, Requests},
    hello::Message,
    parts::UNACKNOWLEDGED_MOST,
    showing::{Act, Ask, Request},
    snapshot::{self, Place, Plain},
};
use serde_json::Value;

/// How far the snapshot of a request has come.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Stage {
    /// The library's thread is asked for it.
    Asked,
    /// It is there, and goes in parts.
    Goes,
    /// Its last part was sent, and its `result` is to follow: whether older
    /// history was left out.
    Sent(bool),
    /// It was answered.
    Over,
}

/// The latest snapshot that a web view asked for.
#[derive(Debug)]
pub(super) struct Run {
    /// The number of its request.
    id: u64,
    stage: Stage,
    /// What of it goes next.
    place: Place,
    /// How many parts that are not the last were sent, and how many of them
    /// the web view has taken.
    sent: u32,
    taken: u32,
}

impl Run {
    fn asked(id: u64) -> Self {
        Self {
            id,
            stage: Stage::Asked,
            place: Place::default(),
            sent: 0,
            taken: 0,
        }
    }

    /// The web view took the part `number`, and every one before it. False
    /// for a violation: a part that was not sent, that was acknowledged
    /// before, or the last, which its `result` follows.
    fn takes(&mut self, number: u32) -> bool {
        let owed = (self.taken..self.sent).contains(&number);
        if owed {
            self.taken = number + 1;
        }
        owed
    }

    /// Whether another part may go before the web view takes one.
    fn has_room(&self) -> bool {
        ((self.sent - self.taken) as usize) < UNACKNOWLEDGED_MOST
    }

    /// The next part of `snapshot`.
    fn part(&mut self, snapshot: &dyn Plain) -> String {
        let (part, last) = snapshot::part(snapshot, &mut self.place, self.id, self.sent);
        if last {
            self.stage = Stage::Sent(snapshot.older_omitted());
        } else {
            self.sent += 1;
        }
        part
    }

    /// Its `result`, which ends it: that it was `sent`, with whether older
    /// history was left out, or that its session went from the web view.
    fn ends(&mut self, sent: Option<bool>) -> String {
        self.stage = Stage::Over;
        let came = sent.map(|omitted| ("older_omitted", Value::from(omitted)));
        let gone = Refusal {
            code: Code::Unavailable,
            text: None,
        };
        Requests::finished(self.id, came.ok_or(gone))
    }
}

impl Open {
    /// Takes `message` when it is of a snapshot. Gives whether it was
    /// taken, as an error, and otherwise the message back.
    pub(super) fn copies(&mut self, message: Message) -> Result<Message, bool> {
        match message {
            Message::SnapshotTake { id, session } => Err(self.takes_snapshot(id, session)),
            Message::PartAck { id, number } => {
                let run = self.copying.as_mut().filter(|run| run.id == id);
                Err(run.is_some_and(|run| run.takes(number)))
            }
            other => Ok(other),
        }
    }

    /// Takes the request `id` for a snapshot of `session`: it is refused
    /// while one is under way. False for a number that does not rise.
    fn takes_snapshot(&mut self, id: u64, session: String) -> bool {
        let last = self.copying.as_ref();
        if last.is_some_and(|run| run.stage != Stage::Over) {
            let busy = Refusal {
                code: Code::Busy,
                text: None,
            };
            return self.requests.answers(id, || Some(Err(busy)));
        }
        let taken = self.asks(id, Ask::Request(Request::OfSelected(Act::Copy, session)));
        if taken {
            self.copying = Some(Run::asked(id));
        }
        taken
    }

    /// The library's thread gave `answer`. Whether that is to a snapshot
    /// which is there: it goes from now on, and other requests may come.
    pub(super) fn sends_copy(&mut self, answer: &Answer) -> bool {
        let run = self.copying.as_mut();
        let Some(run) = run.filter(|run| run.stage == Stage::Asked) else {
            return false;
        };
        run.stage = Stage::Over;
        if answer.is_ok() {
            run.stage = Stage::Goes;
            self.requests.goes_on();
        }
        answer.is_ok()
    }

    /// The next message of the snapshot under way, when it may go now: a
    /// part, or the `result` after the last one.
    pub(super) fn copied(&mut self) -> Option<String> {
        let run = self.copying.as_mut()?;
        if let Stage::Sent(omitted) = run.stage {
            self.shows.line().copied();
            return Some(run.ends(Some(omitted)));
        }
        if run.stage != Stage::Goes {
            return None;
        }
        let Some(snapshot) = self.shows.line().snapshot() else {
            return Some(run.ends(None));
        };
        run.has_room().then(|| run.part(&*snapshot))
    }
}

#[cfg(test)]
mod tests {
    // WMSG-05 and WTERM-08 of the web monitor acceptance documents, in the
    // crate. Each expectation is written from the web view protocol's Parts
    // and its pages of `snapshot_take`, `part` and `part_ack`.
    use super::super::tests::{AT, Frame, Hall};
    use super::*;
    use crate::{
        snapshot::{
            Snapshot,
            tests::{Rows, rows},
        },
        socket::tests::roomy,
    };
    use climon2_test_term::give_up;
    use serde_json::json;
    use std::{io::ErrorKind, net::TcpStream, ops::Range, sync::Arc};
    use tungstenite::{Error, WebSocket};

    /// Rows of which one part has [`IN_A_PART`].
    const ROW: usize = 960;
    const IN_A_PART: usize = 66;

    /// `parts` parts of rows, the last one full too.
    fn long(parts: usize) -> Rows {
        rows(parts * IN_A_PART, &"x".repeat(ROW))
    }

    /// A web view as [`Hall::opened`], whose browser has room for its parts.
    fn opened(hall: &mut Hall) -> WebSocket<TcpStream> {
        let browser = hall.opened();
        roomy(browser.get_ref());
        browser
    }

    fn sends(hall: &mut Hall, browser: &WebSocket<TcpStream>, messages: &[Value]) {
        let messages = messages
            .iter()
            .map(|message| Frame::text(message.to_string()));
        hall.sent(browser.get_ref(), messages.collect(), AT);
    }

    fn take(id: u64) -> Value {
        json!({ "type": "snapshot_take", "id": id, "session": "0b7c" })
    }

    fn ack(id: u64, number: u32) -> Value {
        json!({ "type": "part_ack", "id": id, "number": number })
    }

    /// The error of a request that came to `code`.
    fn error(id: u64, code: &str) -> Value {
        json!({ "type": "result", "id": id, "error": { "code": code, "text": null } })
    }

    fn done(id: u64, omitted: bool) -> Value {
        json!({ "type": "result", "id": id, "error": null, "older_omitted": omitted })
    }

    /// The library's thread was asked for one snapshot, and answers with
    /// `rows`, which the web view is told of in a turn.
    fn gives(hall: &mut Hall, rows: Rows) {
        let asked = hall.lines.asked().pop().expect("a web view");
        let snapshot = Ask::Request(Request::OfSelected(Act::Copy, "0b7c".to_owned()));
        assert_eq!(asked.asks.last(), Some(&snapshot));
        let rows: Snapshot = Arc::new(rows);
        hall.lines.copy(asked.view, "0b7c", rows);
        hall.lines.answer(asked.view, Ok(()));
        turns(hall);
    }

    fn turns(hall: &mut Hall) {
        hall.turn(&[false], AT);
    }

    /// The next message that `browser` was sent, if there is one.
    fn reads(browser: &mut WebSocket<TcpStream>) -> Option<Frame> {
        browser.get_ref().set_nonblocking(true).unwrap();
        let read = browser.read();
        browser.get_ref().set_nonblocking(false).unwrap();
        match read {
            Err(Error::Io(error)) if error.kind() == ErrorKind::WouldBlock => None,
            read => Some(read.unwrap()),
        }
    }

    /// The next message that `browser` is sent. The web monitor's end has
    /// room for less than one part, so it has its turns meanwhile.
    fn hears(hall: &mut Hall, browser: &mut WebSocket<TcpStream>) -> Frame {
        give_up::wait_for("a message", || {
            turns(hall);
            reads(browser)
        })
    }

    fn told(hall: &mut Hall, browser: &mut WebSocket<TcpStream>) -> Value {
        serde_json::from_str(hears(hall, browser).to_text().unwrap()).unwrap()
    }

    /// Nothing more goes to `browser`, and nothing waits to.
    fn quiet(hall: &mut Hall, browser: &mut WebSocket<TcpStream>) {
        turns(hall);
        assert!(!hall.views.views[0].socket.unsent());
        assert_eq!(reads(browser), None);
    }

    /// `browser` is told the parts `numbers` of the request `id`, of which
    /// the last is the last there is when it `ends`.
    fn parts(
        hall: &mut Hall,
        browser: &mut WebSocket<TcpStream>,
        id: u64,
        numbers: Range<u32>,
        ends: bool,
    ) {
        for number in numbers.clone() {
            let part = told(hall, browser);
            assert_eq!(part["type"], "part", "{number}: {part}");
            let last = ends && number + 1 == numbers.end;
            let of = [&part["id"], &part["number"], &part["last"]];
            assert_eq!(of, [&json!(id), &json!(number), &json!(last)]);
            assert_eq!(part["rows"].as_array().unwrap().len(), IN_A_PART);
        }
    }

    /// The socket of `browser` was closed as for a violation.
    fn closed(hall: &mut Hall, browser: &mut WebSocket<TcpStream>) {
        let Frame::Close(Some(frame)) = hears(hall, browser) else {
            panic!("no close");
        };
        assert_eq!(u16::from(frame.code), 4007);
    }

    /// WMSG-05: eight parts go and no ninth before one is acknowledged. One
    /// acknowledgement is of every part before it too. Other messages and
    /// other requests pass between them, and the `result` follows the last
    /// part at once, which is not acknowledged. Nothing of the snapshot is
    /// kept then.
    #[test]
    fn wmsg_05_no_more_than_eight_parts_go_before_the_first_is_taken() {
        let mut hall = Hall::new();
        let mut browser = opened(&mut hall);
        sends(&mut hall, &browser, &[take(3)]);
        quiet(&mut hall, &mut browser);
        gives(&mut hall, long(12));
        parts(&mut hall, &mut browser, 3, 0..8, false);
        turns(&mut hall);
        quiet(&mut hall, &mut browser);

        let cancel = json!({ "type": "pairing_cancel", "id": 5 });
        sends(&mut hall, &browser, &[json!({ "type": "ping" }), cancel]);
        assert_eq!(told(&mut hall, &mut browser)["type"], "pong");
        assert_eq!(told(&mut hall, &mut browser)["id"], 5);
        quiet(&mut hall, &mut browser);

        sends(&mut hall, &browser, &[ack(3, 0)]);
        parts(&mut hall, &mut browser, 3, 8..9, false);
        quiet(&mut hall, &mut browser);
        sends(&mut hall, &browser, &[ack(3, 4)]);
        parts(&mut hall, &mut browser, 3, 9..12, true);
        assert_eq!(told(&mut hall, &mut browser), done(3, false));
        // Those that were under way are taken all the same.
        sends(&mut hall, &browser, &[ack(3, 10), take(6)]);
        quiet(&mut hall, &mut browser);
        gives(&mut hall, long(1));
        parts(&mut hall, &mut browser, 6, 0..1, true);
        assert_eq!(told(&mut hall, &mut browser), done(6, false));
        let view = hall.lines.asked()[0].view;
        let kept = Arc::new(long(1));
        let snapshot: Snapshot = kept.clone();
        hall.lines.copy(view, "0b7c", snapshot);
        sends(&mut hall, &browser, &[take(7)]);
        hall.lines.answer(view, Ok(()));
        parts(&mut hall, &mut browser, 7, 0..1, true);
        assert_eq!(told(&mut hall, &mut browser), done(7, false));
        assert_eq!(Arc::strong_count(&kept), 1, "nothing holds it");
    }

    /// WTERM-08: the `result` says whether older history was left out.
    #[test]
    fn wterm_08_a_snapshot_says_whether_older_history_was_left_out() {
        for older_omitted in [true, false] {
            let mut hall = Hall::new();
            let mut browser = opened(&mut hall);
            sends(&mut hall, &browser, &[take(3)]);
            let rows = Rows {
                older_omitted,
                ..long(1)
            };
            gives(&mut hall, rows);
            parts(&mut hall, &mut browser, 3, 0..1, true);
            assert_eq!(told(&mut hall, &mut browser), done(3, older_omitted));
        }
    }

    /// WTERM-08: one at a time for each web view. A second is refused while
    /// parts of the first are to go, which goes on. Once it is over, and
    /// once one was refused, another may be asked for.
    #[test]
    fn wterm_08_a_second_snapshot_is_refused_while_one_is_under_way() {
        let mut hall = Hall::new();
        let mut browser = opened(&mut hall);
        sends(&mut hall, &browser, &[take(3)]);
        gives(&mut hall, long(9));
        parts(&mut hall, &mut browser, 3, 0..8, false);
        hall.lines.asked();
        sends(&mut hall, &browser, &[take(4)]);
        assert_eq!(told(&mut hall, &mut browser), error(4, "busy"));
        assert_eq!(hall.lines.asked()[0].asks, []);
        sends(&mut hall, &browser, &[ack(3, 7)]);
        parts(&mut hall, &mut browser, 3, 8..9, true);
        assert_eq!(told(&mut hall, &mut browser), done(3, false));

        for id in [5, 6] {
            sends(&mut hall, &browser, &[take(id)]);
            let view = hall.lines.asked()[0].view;
            let refused = Refusal {
                code: Code::NoRoom,
                text: None,
            };
            hall.lines.answer(view, Err(refused));
            turns(&mut hall);
            assert_eq!(told(&mut hall, &mut browser), error(id, "no_room"));
        }
        quiet(&mut hall, &mut browser);
    }

    /// WTERM-08: the session goes from the web view while its snapshot goes
    /// to it: that is over at once, though no part was acknowledged, and no
    /// part comes after it.
    #[test]
    fn wterm_08_a_snapshot_is_over_when_its_session_goes() {
        let mut hall = Hall::new();
        let mut browser = opened(&mut hall);
        sends(&mut hall, &browser, &[take(3)]);
        gives(&mut hall, long(12));
        parts(&mut hall, &mut browser, 3, 0..8, false);
        let view = hall.lines.asked()[0].view;
        hall.lines.copies_of(view, None);
        turns(&mut hall);
        assert_eq!(told(&mut hall, &mut browser), error(3, "unavailable"));
        sends(&mut hall, &browser, &[ack(3, 7)]);
        quiet(&mut hall, &mut browser);
        assert_eq!(hall.views.len(), 1);
    }

    /// WMSG-05: an acknowledgement of a part that was not sent, that was
    /// acknowledged before or that is the last, or for another request,
    /// closes the socket, and so does a request whose number does not rise.
    #[test]
    fn wmsg_05_an_acknowledgement_is_of_a_part_that_was_sent() {
        for (rows, wrong) in [
            (12, vec![ack(3, 8)]),
            (12, vec![ack(2, 0)]),
            (12, vec![ack(3, 3), ack(3, 3)]),
            (12, vec![ack(3, 3), ack(3, 2)]),
            (1, vec![ack(3, 0)]),
            (1, vec![take(3)]),
            (12, vec![take(3)]),
        ] {
            let mut hall = Hall::new();
            let mut browser = opened(&mut hall);
            sends(&mut hall, &browser, &[take(3)]);
            gives(&mut hall, long(rows));
            parts(&mut hall, &mut browser, 3, 0..rows.min(8) as u32, rows == 1);
            if rows == 1 {
                assert_eq!(told(&mut hall, &mut browser), done(3, false));
            }
            sends(&mut hall, &browser, &wrong);
            closed(&mut hall, &mut browser);
        }
        let mut hall = Hall::new();
        let mut browser = opened(&mut hall);
        sends(&mut hall, &browser, &[ack(0, 0)]);
        closed(&mut hall, &mut browser);
    }
}
