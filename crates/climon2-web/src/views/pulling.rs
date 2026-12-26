//! A session's clipboard copy as a web view is sent it (web view protocol,
//! `clipboard_pull`, `part` and `part_ack`; ADR 0023). The library's
//! thread fetches the whole copy and checks it ([`crate::library`]), and
//! only then is it there for the web view that asked
//! ([`crate::showing`]). Here it goes in parts, each made as it is sent,
//! no more than [`crate::parts::UNACKNOWLEDGED_MOST`] of them before the
//! web view has taken the first, and its `result` follows the last. A
//! fetch that gives no copy sends no part: its `result` says why.
//!
//! Other requests may come while a copy is fetched and sent. A web view
//! has one `clipboard_pull` at a time: a later one takes the place of the
//! one before it, which is answered `abandoned` before anything more is
//! read from the web view. With its last part the copy is dropped, and
//! nothing of it is kept here.
use super::Open;
use crate::{
    asked::{Code, Refusal, Requests},
    copy::{self, Text},
    hello::Message,
    parts::Going,
    showing::{Ask, Line, Listed, Pulled, Request},
};

/// How far the answer to a `clipboard_pull` has come.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Stage {
    /// Its copy is fetched, or goes in parts.
    Awaited,
    /// Its last part was sent, and its `result` is to follow.
    Sent,
    /// It was answered.
    Over,
}

/// The latest `clipboard_pull` of a web view.
#[derive(Debug)]
pub(super) struct Run {
    /// The number of its request.
    id: u64,
    stage: Stage,
    /// How many bytes of its copy went.
    place: usize,
    /// Its parts that are not the last, as they went and were taken.
    parts: Going,
}

impl Run {
    fn asked(id: u64) -> Self {
        Self {
            id,
            stage: Stage::Awaited,
            place: 0,
            parts: Going::default(),
        }
    }

    /// The next part of `copy`, when the web view has room for one.
    fn part(&mut self, copy: &Text) -> Option<String> {
        if !self.parts.has_room() {
            return None;
        }
        let number = self.parts.next();
        let (part, last) = copy::part(copy, &mut self.place, self.id, number);
        if last {
            self.stage = Stage::Sent;
        } else {
            self.parts.went();
        }
        Some(part)
    }

    /// What it came to when another request takes its place: its copy
    /// went whole, or it is abandoned.
    fn left(&self) -> Result<(), Refusal> {
        match self.stage {
            Stage::Sent => Ok(()),
            _ => Err(Refusal {
                code: Code::Abandoned,
                text: None,
            }),
        }
    }

    /// Its `result`, which ends it: that its copy went whole, or why it
    /// has none.
    fn ends(&mut self, came: Result<(), Refusal>) -> String {
        self.stage = Stage::Over;
        Requests::finished(self.id, came.map(|()| Vec::new()))
    }
}

impl Open {
    /// Takes `message` when it is of a clipboard copy. Gives whether it
    /// was taken, as an error, and otherwise the message back: a
    /// `part_ack` of another request is not of a copy.
    pub(super) fn pulls(&mut self, message: Message) -> Result<Message, bool> {
        let run = self.pulling.as_mut();
        match (message, run) {
            (Message::ClipboardPull { id, session }, _) => Err(self.takes_pull(id, session)),
            (Message::PartAck { id, number }, Some(run)) if run.id == id => {
                Err(run.parts.takes(number))
            }
            (other, _) => Ok(other),
        }
    }

    /// Takes the request `id` for the copy of `session`, in place of the
    /// one before it: that one is answered first when it was not. False
    /// for a number that does not rise.
    fn takes_pull(&mut self, id: u64, session: String) -> bool {
        let taken = self.requests.begins(id);
        if taken {
            let earlier = self.pulling.replace(Run::asked(id));
            let unanswered = earlier.filter(|run| run.stage != Stage::Over);
            if let Some(earlier) = unanswered {
                let came = earlier.left().map(|()| Vec::new());
                self.requests.replaced(earlier.id, came);
            }
            let pull = Request::Listed(Listed::Pull { id, session });
            self.shows.line().ask(Ask::Request(pull));
        }
        taken
    }

    /// The next message of the `clipboard_pull` under way, when it may go
    /// now: a part of its copy, the `result` after the last one, or the
    /// `result` that says why there is no copy.
    pub(super) fn pulled(&mut self) -> Option<String> {
        let run = self.pulling.as_mut()?;
        match run.stage {
            Stage::Over => None,
            Stage::Sent => Some(run.ends(Ok(()))),
            Stage::Awaited => awaited(run, self.shows.line()),
        }
    }
}

/// The next message of `run`, when what its fetch came to is there on
/// `line`. The copy is let go of once its last part is made.
fn awaited(run: &mut Run, line: &Line) -> Option<String> {
    let part = sends(run, line.pulled(run.id)?);
    if run.stage == Stage::Sent {
        line.pulled_whole();
    }
    part
}

/// The next message of `run`, whose fetch came to `pulled`.
fn sends(run: &mut Run, pulled: Pulled) -> Option<String> {
    match pulled {
        Ok(copy) => run.part(&copy),
        Err(refusal) => Some(run.ends(Err(refusal))),
    }
}

#[cfg(test)]
mod tests {
    // WMSG-05, WCLIP-01, WCLIP-04, WCLIP-06 and WCLIP-08 of the web
    // monitor acceptance documents, in the crate. Each expectation is
    // written from those rows, from the web view protocol's Parts and its
    // pages of `clipboard_pull`, `part` and `part_ack`.
    use super::super::copying::tests::{ack, closed, error, opened, quiet, sends, told, turns};
    use super::super::tests::Hall;
    use super::*;
    use crate::{copy::tests::copy, showing::Viewing};
    use serde_json::{Value, json};
    use std::{net::TcpStream, ops::Range, sync::Arc};
    use tungstenite::WebSocket;

    /// The text of each part but the last of [`long`].
    const IN_A_PART: usize = 65_536 - 128;

    /// A copy of `parts` parts, the last of five bytes.
    fn long(parts: usize) -> String {
        "x".repeat((parts - 1) * IN_A_PART + 5)
    }

    fn pull(id: u64, session: &str) -> Value {
        json!({ "type": "clipboard_pull", "id": id, "session": session })
    }

    fn done(id: u64) -> Value {
        json!({ "type": "result", "id": id, "error": null })
    }

    /// The library's thread was asked for the copy of `session` by the
    /// request `id` and nothing else, by the one web view there is.
    fn asked(hall: &mut Hall, id: u64, session: &str) -> Viewing {
        let asked = hall.lines.asked().pop().expect("a web view");
        let session = session.to_owned();
        let pull = Ask::Request(Request::Listed(Listed::Pull { id, session }));
        assert_eq!(asked.asks.last(), Some(&pull));
        asked.view
    }

    /// The fetch for the request `id` gave `text`, which the web view is
    /// told of in a turn.
    fn gives(hall: &mut Hall, id: u64, text: &str) -> crate::copy::Copy {
        let view = asked(hall, id, "0b7c");
        let whole = copy(text);
        hall.lines.pulled(view, id, Ok(whole.clone()));
        turns(hall);
        whole
    }

    /// `browser` is told the parts `numbers` of the request `id`, of which
    /// the last is the last there is when it `ends`. Their text.
    fn parts(
        hall: &mut Hall,
        browser: &mut WebSocket<TcpStream>,
        id: u64,
        numbers: Range<u32>,
        ends: bool,
    ) -> String {
        let mut text = String::new();
        for number in numbers.clone() {
            let part = told(hall, browser);
            let last = ends && number + 1 == numbers.end;
            let piece = part["text"].as_str().expect("a part of a copy");
            let whole = json!({
                "type": "part", "id": id, "number": number, "text": piece, "last": last,
            });
            assert_eq!(part, whole, "{number}");
            text.push_str(piece);
        }
        text
    }

    /// WMSG-05 and WCLIP-01: nothing is sent before the whole copy is
    /// there. Then eight parts go and no ninth before one is acknowledged,
    /// and one acknowledgement is of every part before it too. Other
    /// messages and other requests pass between them. The `result` follows
    /// the last part at once, which is not acknowledged, and nothing of
    /// the copy is kept then.
    #[test]
    fn wmsg_05_a_copy_goes_in_parts_of_which_eight_are_on_their_way_at_most() {
        let mut hall = Hall::new();
        let mut browser = opened(&mut hall);
        sends(&mut hall, &browser, &[pull(3, "0b7c")]);
        quiet(&mut hall, &mut browser);
        let text = long(12);
        let whole = gives(&mut hall, 3, &text);
        let mut read = parts(&mut hall, &mut browser, 3, 0..8, false);
        quiet(&mut hall, &mut browser);

        let cancel = json!({ "type": "pairing_cancel", "id": 5 });
        sends(&mut hall, &browser, &[json!({ "type": "ping" }), cancel]);
        assert_eq!(told(&mut hall, &mut browser)["type"], "pong");
        assert_eq!(told(&mut hall, &mut browser)["id"], 5);
        quiet(&mut hall, &mut browser);

        sends(&mut hall, &browser, &[ack(3, 0)]);
        read += &parts(&mut hall, &mut browser, 3, 8..9, false);
        quiet(&mut hall, &mut browser);
        assert_eq!(hall.lines.copies(), 1, "it is still to go");
        sends(&mut hall, &browser, &[ack(3, 4)]);
        read += &parts(&mut hall, &mut browser, 3, 9..12, true);
        assert_eq!(told(&mut hall, &mut browser), done(3));
        assert_eq!(read, text);
        assert_eq!(hall.lines.copies(), 0);
        assert_eq!(Arc::strong_count(&whole), 1, "nothing holds it");
        // Those that were under way are taken all the same.
        sends(&mut hall, &browser, &[ack(3, 10)]);
        quiet(&mut hall, &mut browser);
        assert_eq!(hall.views.len(), 1);
    }

    /// WCLIP-05: a copy of one part is dropped once that part was made,
    /// whatever the web view takes of it.
    #[test]
    fn wclip_05_a_copy_is_dropped_with_its_last_part() {
        let mut hall = Hall::new();
        let mut browser = opened(&mut hall);
        sends(&mut hall, &browser, &[pull(3, "0b7c")]);
        let view = asked(&mut hall, 3, "0b7c");
        let whole = copy("a \"copy\"\r\n");
        hall.lines.pulled(view, 3, Ok(whole.clone()));
        turns(&mut hall);
        assert_eq!(Arc::strong_count(&whole), 1, "nothing holds it");
        assert_eq!(
            parts(&mut hall, &mut browser, 3, 0..1, true),
            "a \"copy\"\r\n"
        );
        assert_eq!(told(&mut hall, &mut browser), done(3));
        quiet(&mut hall, &mut browser);
    }

    /// WCLIP-06: a fetch that gave no copy sends no part. Its `result`
    /// names why, with the words that came with it, and the next request
    /// is taken.
    #[test]
    fn wclip_06_a_fetch_without_a_copy_is_answered_with_why_and_no_part() {
        let mut hall = Hall::new();
        let mut browser = opened(&mut hall);
        let codes = [
            (Code::NoCopy, "no_copy"),
            (Code::Ended, "ended"),
            (Code::Unreachable, "unreachable"),
            (Code::NotArrived, "not_arrived"),
            (Code::TooLarge, "too_large"),
            (Code::NotText, "not_text"),
            (Code::Abandoned, "abandoned"),
            (Code::Gone, "gone"),
        ];
        for (id, (code, word)) in (3..).zip(codes) {
            sends(&mut hall, &browser, &[pull(id, "0b7c")]);
            quiet(&mut hall, &mut browser);
            let view = asked(&mut hall, id, "0b7c");
            let text = Some(format!("why {word}"));
            hall.lines.pulled(view, id, Err(Refusal { code, text }));
            turns(&mut hall);
            let result = json!({
                "type": "result", "id": id,
                "error": { "code": word, "text": format!("why {word}") },
            });
            assert_eq!(told(&mut hall, &mut browser), result);
            quiet(&mut hall, &mut browser);
        }
    }

    /// WCLIP-04: a later request of the same web view takes the place of
    /// the one before it, which is answered `abandoned` first, whether its
    /// copy was still fetched or still sent, and is sent no part more. What
    /// the earlier one came to afterwards is not the later one's.
    #[test]
    fn wclip_04_a_later_request_abandons_the_earlier_of_the_same_web_view() {
        let mut hall = Hall::new();
        let mut browser = opened(&mut hall);
        sends(&mut hall, &browser, &[pull(3, "0b7c")]);
        asked(&mut hall, 3, "0b7c");
        sends(&mut hall, &browser, &[pull(4, "0b7d")]);
        assert_eq!(told(&mut hall, &mut browser), error(4 - 1, "abandoned"));
        let view = asked(&mut hall, 4, "0b7d");
        // The earlier fetch ends only now.
        hall.lines
            .pulled(view, 3, Ok(copy("of the earlier session")));
        turns(&mut hall);
        quiet(&mut hall, &mut browser);
        assert_eq!(hall.lines.copies(), 0, "it is dropped");

        hall.lines.pulled(view, 4, Ok(copy(&long(12))));
        turns(&mut hall);
        parts(&mut hall, &mut browser, 4, 0..8, false);
        sends(&mut hall, &browser, &[pull(6, "0b7c")]);
        assert_eq!(told(&mut hall, &mut browser), error(4, "abandoned"));
        // The library's thread drops the copy as it takes the request.
        let view = asked(&mut hall, 6, "0b7c");
        hall.lines.pulls(view);
        sends(&mut hall, &browser, &[ack(6, 0)]);
        closed(&mut hall, &mut browser);
    }

    /// WCLIP-04: a request whose copy went whole is not abandoned by the
    /// next one: it is answered as done. One whose copy is still fetched,
    /// or still goes, is abandoned.
    #[test]
    fn wclip_04_a_copy_that_went_whole_is_done_whatever_follows() {
        let abandoned = Refusal {
            code: Code::Abandoned,
            text: None,
        };
        let mut run = Run::asked(3);
        assert_eq!(run.left(), Err(abandoned));
        let long = copy(&long(2));
        assert!(run.part(&long).is_some());
        assert_eq!(
            run.left().map_err(|refusal| refusal.code),
            Err(Code::Abandoned)
        );
        assert!(run.part(&long).is_some());
        assert_eq!(run.left(), Ok(()));
        assert_eq!(run.ends(run.left()), done(3).to_string());
    }

    /// WCLIP-04: the copy that a web view is still being sent is abandoned
    /// by another web view's fetch: no part of it follows, and its
    /// `result` says so. Acknowledgements that were under way are taken.
    #[test]
    fn wclip_04_a_copy_that_another_web_view_abandons_ends_at_once() {
        let mut hall = Hall::new();
        let mut browser = opened(&mut hall);
        sends(&mut hall, &browser, &[pull(3, "0b7c")]);
        let whole = gives(&mut hall, 3, &long(12));
        parts(&mut hall, &mut browser, 3, 0..8, false);
        let other = hall.lines.line(crate::showing::tests::VIEWED);
        hall.lines
            .pulls(hall.lines.asked().last().expect("the other").view);
        assert_eq!(Arc::strong_count(&whole), 1, "nothing holds it");
        turns(&mut hall);
        assert_eq!(told(&mut hall, &mut browser), error(3, "abandoned"));
        sends(&mut hall, &browser, &[ack(3, 7)]);
        quiet(&mut hall, &mut browser);
        assert_eq!(hall.views.len(), 1);
        drop(other);
    }

    /// WMSG-05: an acknowledgement of a part that was not sent, that was
    /// acknowledged before or that is the last, or for no request that
    /// gives parts, closes the socket, and so does a request whose number
    /// does not rise. Nothing is asked for that request.
    #[test]
    fn wmsg_05_an_acknowledgement_is_of_a_part_of_the_copy_that_was_sent() {
        for (count, wrong) in [
            (12, vec![ack(3, 8)]),
            (12, vec![ack(2, 0)]),
            (12, vec![ack(3, 3), ack(3, 3)]),
            (12, vec![ack(3, 3), ack(3, 2)]),
            (1, vec![ack(3, 0)]),
            (1, vec![pull(3, "0b7c")]),
            (12, vec![pull(2, "0b7c")]),
        ] {
            let mut hall = Hall::new();
            let mut browser = opened(&mut hall);
            sends(&mut hall, &browser, &[pull(3, "0b7c")]);
            gives(&mut hall, 3, &long(count));
            parts(
                &mut hall,
                &mut browser,
                3,
                0..count.min(8) as u32,
                count == 1,
            );
            if count == 1 {
                assert_eq!(told(&mut hall, &mut browser), done(3));
            }
            sends(&mut hall, &browser, &wrong);
            closed(&mut hall, &mut browser);
            assert_eq!(hall.lines.asked()[0].asks, []);
        }
        let mut hall = Hall::new();
        let mut browser = opened(&mut hall);
        sends(&mut hall, &browser, &[ack(0, 0)]);
        closed(&mut hall, &mut browser);
    }

    /// WMSG-05: a snapshot and a copy go to one web view at the same time,
    /// and each acknowledgement is of the request it names.
    #[test]
    fn wmsg_05_a_copy_and_a_snapshot_go_side_by_side() {
        use crate::snapshot::{Snapshot, tests::rows};
        let mut hall = Hall::new();
        let mut browser = opened(&mut hall);
        let take = json!({ "type": "snapshot_take", "id": 2, "session": "0b7c" });
        sends(&mut hall, &browser, &[take]);
        let view = hall.lines.asked()[0].view;
        let snapshot: Snapshot = Arc::new(rows(12 * 66, &"x".repeat(960)));
        hall.lines.copy(view, "0b7c", snapshot);
        hall.lines.answer(view, Ok(()));
        turns(&mut hall);
        sends(&mut hall, &browser, &[pull(3, "0b7c")]);
        gives(&mut hall, 3, &long(10));
        let mut numbers = [Vec::new(), Vec::new()];
        for _ in 0..16 {
            let part = told(&mut hall, &mut browser);
            assert_eq!(part["type"], "part");
            let of = usize::from(part["id"] == 3);
            assert_eq!(part.get("text").is_some(), of == 1, "{}", part["id"]);
            numbers[of].push(part["number"].as_u64().unwrap());
        }
        let eight: Vec<u64> = (0..8).collect();
        assert_eq!(numbers, [eight.clone(), eight]);
        quiet(&mut hall, &mut browser);
        sends(&mut hall, &browser, &[ack(3, 7), ack(2, 0)]);
        // The copy goes first, to its end, and the snapshot goes on.
        let next: Vec<Value> = (0..4).map(|_| told(&mut hall, &mut browser)).collect();
        let of = |message: &Value| (message["id"].as_u64(), message["number"].as_u64());
        let numbers: Vec<_> = next.iter().map(of).collect();
        let (copy, snapshot) = (Some(3), Some(2));
        let expected = [
            (copy, Some(8)),
            (copy, Some(9)),
            (copy, None),
            (snapshot, Some(8)),
        ];
        assert_eq!(numbers, expected);
        assert_eq!(next[2], done(3));
        quiet(&mut hall, &mut browser);
    }

    /// WCLIP-08: a web view whose connection is lost while its copy goes is
    /// sent no more of it, and nothing of the copy is kept.
    #[test]
    fn wclip_08_a_copy_is_dropped_when_its_connection_is_lost() {
        let mut hall = Hall::new();
        let mut browser = opened(&mut hall);
        sends(&mut hall, &browser, &[pull(3, "0b7c")]);
        let whole = gives(&mut hall, 3, &long(12));
        parts(&mut hall, &mut browser, 3, 0..8, false);
        assert_eq!(hall.lines.copies(), 1);
        drop(browser);
        climon2_test_term::give_up::wait_for("the connection to be over", || {
            hall.turn(&[true], super::super::tests::AT);
            (hall.lines.copies() == 0).then_some(())
        });
        assert_eq!(Arc::strong_count(&whole), 1, "nothing holds it");
    }
}
