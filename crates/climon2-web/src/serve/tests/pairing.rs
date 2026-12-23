//! WSIGN-08 of the web monitor acceptance documents, in the loop's own
//! turns: a pairing that a paired browser started in a web view is
//! cancelled five minutes after the last turn in which that browser had
//! a web view connected (resolution #1015, item 34).
use super::{START, challenged, port, ready, taken, turn, unread};
use crate::{
    clock::Now,
    hello::tests::HELLO,
    key::tests::{BASE_POINT, text as key_text},
    request::{Post, Posting},
    serve::Hall,
    socket::tests::framed,
};
use climon2_test_term::give_up;
use serde_json::{Value, json};
use std::{io::Write, net::Shutdown, time::Duration};
use tungstenite::Message;

fn after(millis: u64) -> Now {
    Now {
        monotonic: START.monotonic + Duration::from_millis(millis),
        ..START
    }
}

/// A turn at `now`, once `enough` says that it did what was waited for.
/// Each turn acts on what has arrived by then.
fn turns(hall: &mut Hall<'_>, now: Now, what: &str, mut enough: impl FnMut(&mut Hall<'_>) -> bool) {
    give_up::wait_for(what, || {
        let ready = ready(hall).unwrap();
        turn(hall, &ready, now, &mut unread(START)).unwrap();
        enough(hall).then_some(())
    });
}

/// What the browser with the key [`BASE_POINT`] is answered at `now` for
/// the pairing request `post` with `body`.
fn posts(hall: &mut Hall<'_>, post: Post, body: &Value, now: Now) -> String {
    let body = body.to_string();
    let posting = Posting {
        post,
        address: format!("http://localhost:{}", port(hall.listeners).unwrap()),
        length: body.len(),
    };
    let answer = hall.site.post(&posting, body.as_bytes(), now);
    let sent = [&answer.head[..], answer.body].concat();
    let sent = String::from_utf8(sent).unwrap();
    sent.split_once("\r\n\r\n").unwrap().1.to_owned()
}

fn status(hall: &mut Hall<'_>, now: Now) -> String {
    let key = json!({ "key": key_text(BASE_POINT) });
    posts(hall, Post::Status, &key, now)
}

/// WSIGN-08 (L34): a web view starts a pairing and goes. Five minutes
/// after the last turn that had it connected, and not a millisecond
/// before, the pairing is cancelled. A web view that was still there 14
/// seconds on moves those five minutes on by as much.
#[test]
fn wsign_08_a_pairing_is_cancelled_five_minutes_after_its_browsers_last_turn() {
    for last in [0, 14_000] {
        challenged(|hall, mut stream, sign_in| {
            let here = format!("http://localhost:{}", port(hall.listeners).unwrap());
            let start = json!({ "type": "pairing_start", "id": 1, "address": here });
            let all = [sign_in, HELLO.to_owned(), start.to_string()];
            let all = framed(all.map(Message::text).to_vec());
            stream.write_all(&all).unwrap();
            let mut sent = String::new();
            turns(hall, START, "the pairing to be shown", |_| {
                sent += &String::from_utf8_lossy(&taken(stream));
                sent.contains("\"state\":\"code\"")
            });
            let (_, code) = sent.split_once("\"code\":\"").expect("a code");
            let code = &code[..8];

            // It says something at `last`, so that it is there then.
            let pong = framed(vec![Message::text("{\"type\":\"pong\"}")]);
            stream.write_all(&pong).unwrap();
            give_up::wait_for("the pong to arrive", || {
                ready(hall).unwrap().contains(&true).then_some(())
            });
            let found = ready(hall).unwrap();
            turn(hall, &found, after(last), &mut unread(START)).unwrap();
            assert_eq!(hall.views.len(), 1);
            stream.shutdown(Shutdown::Both).unwrap();
            turns(hall, after(last), "the web view to be let go", |hall| {
                hall.views.len() == 0
            });

            // A browser enters the code a second later: its own five
            // minutes end a second after the paired browser's.
            let entered = json!({ "code": code, "key": key_text(BASE_POINT), "name": "New" });
            let waiting = posts(hall, Post::Pair, &entered, after(last + 1000));
            assert_eq!(waiting, "{\"result\":\"waiting\",\"started_by\":\"Mine\"}");
            let end = last + 300_000;
            turns(hall, after(end - 1), "a turn", |_| true);
            assert_eq!(status(hall, after(end - 1)), "{\"result\":\"waiting\"}");
            turns(hall, after(end), "a turn", |_| true);
            assert_eq!(status(hall, after(end)), "{\"result\":\"ended\"}");
        });
    }
}
