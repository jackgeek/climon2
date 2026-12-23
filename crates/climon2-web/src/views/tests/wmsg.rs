//! WMSG-02 and WMSG-03 of the web monitor acceptance documents, at
//! Contract: what every message of a web view is held to, whatever it
//! says, and that the message of each action of the monitor library is
//! read or still to come.
//! Each expectation is written from those rows and from the web view
//! protocol's Framing, Requests and Errors sections.
use super::{AT, FIRST, Frame, HERE, Hall, MILLI, SECOND, WALL, quiet, said, set, told};
use crate::{
    asked::tests::CODES,
    clock::Now,
    hello::tests::knows,
    key::tests::{BASE_POINT, text as key_text},
    library::actions::{Asked, messages},
    pairing::Starter,
    request::{Post, Posting},
    signin::tests::paired_at,
    site::Site,
    socket::{
        MESSAGE_MOST,
        tests::{closing, framed},
    },
};
use climon2_test_term::give_up;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    io::{Read, Write},
    net::TcpStream,
};
use tungstenite::WebSocket;

/// `message`, a JSON object, with spaces before its end until it is
/// `bytes` long. It says what it said.
fn padded(message: &Value, bytes: usize) -> String {
    let text = message.to_string();
    let body = text.strip_suffix('}').unwrap();
    format!("{body}{}}}", " ".repeat(bytes - text.len()))
}

/// The browser of the web view at `index` sends `messages`, and a turn
/// reads what that web view sent and no other's.
fn sends(hall: &mut Hall, index: usize, mut browser: &TcpStream, messages: Vec<Frame>) {
    browser.write_all(&framed(messages)).unwrap();
    give_up::wait_for("the messages to arrive", || {
        hall.arrived(index).then_some(())
    });
    let ready: Vec<bool> = (0..hall.views.len()).map(|at| at == index).collect();
    hall.turn(&ready, AT);
}

/// Two web views that said `hello`, and what the preferences are.
fn two(hall: &mut Hall) -> [WebSocket<TcpStream>; 2] {
    let first = hall.opened();
    let stream = hall.signs_in();
    sends(hall, 1, &stream, vec![Frame::text(super::HELLO)]);
    let mut second = super::browser(stream);
    assert_eq!(FIRST.map(|_| said(&mut second)), FIRST);
    [first, second]
}

/// WMSG-02 (W4, B): a message of 65,536 bytes is taken and does what it
/// says.
#[test]
fn wmsg_02_a_message_at_the_limit_is_accepted() {
    let mut hall = Hall::new();
    let mut browser = hall.opened();
    let request = json!({ "type": "preference_set", "id": 1, "name": "bell", "value": true });
    let most = padded(&request, MESSAGE_MOST);
    assert_eq!(most.len(), 65_536);
    hall.sent(browser.get_ref(), vec![Frame::text(most)], AT);
    assert_eq!(told(&mut browser)["id"], 1);
    assert_eq!(told(&mut browser)["bell"], true);
    assert_eq!(hall.views.len(), 1);
}

/// WMSG-02 (B, M21, W4): a message of one byte over 65,536, an unknown
/// type, an unknown and a missing field, a value out of range, invalid
/// JSON and a request number that does not rise each close the socket
/// with 4007. Nothing of the message takes effect, though it asks for
/// what an allowed one may. The other web view is told nothing of it,
/// stays, and is answered as before.
#[test]
fn wmsg_02_each_violation_closes_with_4007_takes_no_effect_and_leaves_others_alone() {
    // The request that each case is one change of.
    let ask =
        |id: &str| format!(r#"{{"type":"preference_set","id":{id},"name":"bell","value":true}}"#);
    let whole = ask("6");
    let with = |part: &str, other: &str| {
        assert!(whole.contains(part), "{part}");
        whole.replacen(part, other, 1)
    };
    let over = padded(&serde_json::from_str(&whole).unwrap(), MESSAGE_MOST + 1);
    let violations: Vec<(&str, String)> = vec![
        ("one byte over", over),
        ("an unknown type", with("preference_set", "preference_put")),
        ("no type", with(r#""type":"preference_set","#, "")),
        ("an unknown field", with("}", r#","session":null}"#)),
        ("a missing field", with(r#","value":true"#, "")),
        ("no number", with(r#""id":6,"#, "")),
        ("a value out of range", with("true", r#""on""#)),
        ("a number out of range", ask("-1")),
        ("a number past the largest", ask("18446744073709551616")),
        ("a number that is not whole", ask("6.5")),
        ("invalid JSON", with("}", "")),
        ("no object", format!("[{whole}]")),
        ("a number that stays", ask("5")),
        ("a number that goes backwards", ask("4")),
    ];
    for (name, violation) in violations {
        let mut hall = Hall::new();
        let [mut other, mut wrong] = two(&mut hall);
        let earlier = set(5, "sidebar", json!("closed"));
        sends(&mut hall, 1, wrong.get_ref(), vec![earlier]);
        assert_eq!(told(&mut wrong)["id"], 5, "{name}");
        assert_eq!(said(&mut wrong), "preferences", "{name}");
        hall.turn(&[false, false], AT);
        assert_eq!(said(&mut other), "preferences", "{name}");
        let before = hall.preferences.message().to_owned();

        // The browser sends it whole, reads the close, which is the
        // next thing it is told, and leaves.
        let sent = framed(vec![Frame::text(violation)]);
        let leaving = std::thread::spawn(move || {
            wrong.get_mut().write_all(&sent).unwrap();
            let mut closed = [0; 4];
            wrong.get_mut().read_exact(&mut closed).unwrap();
            closed
        });
        give_up::wait_for("the close", || {
            hall.turn(&[true, true], AT);
            leaving.is_finished().then_some(())
        });
        assert_eq!(leaving.join().unwrap()[..], closing(4007), "{name}");
        give_up::wait_for("the web view to be let go", || {
            hall.turn(&[true, true], AT);
            (hall.views.len() == 1).then_some(())
        });
        assert_eq!(hall.preferences.message(), before, "{name}");

        assert!(quiet(other.get_ref()), "{name}");
        hall.sent(other.get_ref(), vec![set(1, "bell", json!(true))], AT);
        assert_eq!(told(&mut other)["id"], 1, "{name}");
        assert_eq!(told(&mut other)["bell"], true, "{name}");
    }
}

/// WMSG-02 (W4): a browser that goes on sending after a message that was
/// too long, and never leaves, is told the close, has 10 seconds on the
/// web monitor's clock, and is let go then. Nothing it sends meanwhile is
/// read as a message.
#[test]
fn wmsg_02_a_browser_that_stays_after_a_message_too_long_is_let_go_at_10_seconds() {
    let mut hall = Hall::new();
    let mut browser = hall.opened();
    let ping = json!({ "type": "ping" });
    let long = Frame::text(padded(&ping, MESSAGE_MOST + 1));
    let after = set(1, "bell", json!(true));
    let before = hall.preferences.message().to_owned();
    let sent = framed(vec![long, after.clone()]);
    let mut stream = browser.get_ref().try_clone().unwrap();
    let sending = std::thread::spawn(move || stream.write_all(&sent).unwrap());
    give_up::wait_for("all of it to be taken", || {
        hall.turn(&[true], AT + SECOND);
        sending.is_finished().then_some(())
    });
    sending.join().unwrap();
    let Frame::Close(Some(frame)) = browser.read().unwrap() else {
        panic!("no close");
    };
    assert_eq!((u16::from(frame.code), frame.reason.as_str()), (4007, ""));
    hall.sent(browser.get_ref(), vec![after], AT + SECOND);
    hall.turn(&[true], AT + 11 * SECOND - MILLI);
    assert_eq!(hall.views.len(), 1, "a millisecond before");
    assert_eq!(hall.preferences.message(), before);
    hall.turn(&[true], AT + 11 * SECOND);
    assert_eq!(hall.views.len(), 0);
}

/// A way a request can fail: the code of its `result`, and what makes
/// it fail so.
type Fails = (&'static str, fn(&mut Hall));

/// One request that is built: its type, itself with the number `id`,
/// what must be so before it can be done, and each way it can fail, as
/// the code of its `result` and what makes it fail so.
struct Built {
    kind: &'static str,
    request: fn(u64) -> Value,
    before: fn(&mut Hall),
    fails: Vec<Fails>,
}

/// The paired browser of the web view that [`Hall::opened`] gives, as
/// the place that starts a pairing.
fn place() -> Starter {
    Starter::browser(&paired_at(HERE, "Phone").browser)
}

/// The paired browser of the one web view started a pairing, and a
/// browser entered its code.
fn a_browser_waits(hall: &mut Hall) {
    let now = Now {
        monotonic: AT,
        wall: WALL,
    };
    let started = hall.site.start(place(), None, HERE, now).unwrap();
    let (code, _) = started.expect("this address");
    let body = json!({ "code": code.text(), "key": key_text(BASE_POINT), "name": "New" });
    let body = body.to_string();
    let posting = Posting {
        post: Post::Pair,
        address: HERE.to_owned(),
        length: body.len(),
    };
    hall.site.post(&posting, body.as_bytes(), now);
}

/// Every request that is built so far. A ticket that builds one adds it
/// here: [`wmsg_03_every_request_has_exactly_one_result`] fails for one
/// that is read and is not listed.
fn built() -> Vec<Built> {
    vec![
        Built {
            kind: "preference_set",
            request: |id| json!({ "type": "preference_set", "id": id, "name": "bell", "value": true }),
            before: |_| {},
            fails: vec![("not_saved", |hall| {
                let file = hall.home.path().join(climon2_core::layout::WEB_PREFERENCES);
                std::fs::create_dir(file).unwrap();
            })],
        },
        Built {
            kind: "pairing_start",
            request: |id| json!({ "type": "pairing_start", "id": id, "address": HERE }),
            before: |_| {},
            // The system gives no randomness for a code.
            fails: vec![("unavailable", |hall| {
                let dry = |_: &mut [u8]| Err(std::io::Error::other("dry"));
                hall.site = Site::new(hall.home.path(), 7280, dry);
            })],
        },
        Built {
            kind: "pairing_approve",
            request: |id| json!({ "type": "pairing_approve", "id": id, "name": "Mine" }),
            before: a_browser_waits,
            fails: vec![
                // No browser waits, and the one that waits cannot be saved.
                ("unavailable", |hall| assert!(hall.site.cancel(&place()))),
                ("unavailable", |hall| {
                    std::fs::write(hall.home.path().join("browsers.json"), "damaged").unwrap();
                }),
            ],
        },
        Built {
            kind: "pairing_cancel",
            request: |id| json!({ "type": "pairing_cancel", "id": id }),
            before: a_browser_waits,
            fails: Vec::new(),
        },
    ]
}

/// The types in the first column of the table under `heading` of the
/// protocol's document, which ends at the next heading.
fn listed(heading: &str) -> Vec<&'static str> {
    let document = include_str!("../../../../../docs/for-humans/protocol/web-view/README.md");
    let (_, table) = document.split_once(heading).unwrap();
    let (table, _) = table.split_once("\n#").unwrap();
    let cells = table.lines().filter_map(|line| line.strip_prefix("| "));
    let cells = cells.filter_map(|row| row.split_once(" |"));
    let ticked = cells.flat_map(|(cell, _)| cell.split('`').skip(1).step_by(2));
    ticked.collect()
}

/// Everything `browser` was told that it has not read, by type, but
/// the answers to its own pings. It asks twice whether the web monitor
/// is there, a turn each, and what came before the second answer is
/// everything: a web view is told what waits for it in one turn.
fn all(hall: &mut Hall, browser: &mut WebSocket<TcpStream>) -> BTreeMap<String, Vec<Value>> {
    let mut all = BTreeMap::<String, Vec<Value>>::new();
    for _ in 0..2 {
        let ping = Frame::text(json!({ "type": "ping" }).to_string());
        hall.sent(browser.get_ref(), vec![ping], AT);
        loop {
            let message = told(browser);
            let kind = message["type"].as_str().unwrap().to_owned();
            if kind == "pong" {
                break;
            }
            all.entry(kind).or_default().push(message);
        }
    }
    all
}

/// WMSG-03 (B, W10): every request that is built is sent once with
/// success and once with each error it can have. Each time it gets
/// exactly one `result`, with its number and an error that is null or of
/// the closed list. A report gets none. Every request of the protocol
/// that the web monitor reads is among those sent.
#[test]
fn wmsg_03_every_request_has_exactly_one_result() {
    let codes = CODES.map(|(_, word)| word);
    let built = built();
    for Built {
        kind,
        request,
        before,
        fails,
    } in &built
    {
        let none: Fails = ("", |_| {});
        for (id, (code, fail)) in (3..).zip([none].iter().chain(fails)) {
            let mut hall = Hall::new();
            let mut browser = hall.opened();
            before(&mut hall);
            fail(&mut hall);
            let request = request(id);
            assert_eq!(request["type"], *kind);
            let sent = vec![Frame::text(request.to_string())];
            hall.sent(browser.get_ref(), sent, AT);
            let mut told = all(&mut hall, &mut browser);
            let results = told.remove("result").unwrap_or_default();
            assert_eq!(results.len(), 1, "{kind} {code}: {results:?}");
            let result = &results[0];
            assert_eq!(result["id"], id, "{kind} {code}");
            let error = &result["error"];
            if code.is_empty() {
                assert_eq!(*error, Value::Null, "{kind}");
            } else {
                assert_eq!(error["code"], *code, "{kind}");
                assert!(codes.contains(code), "{kind} {code}");
                let text = &error["text"];
                assert!(text.is_null() || text.is_string(), "{kind} {code}");
                assert_eq!(error.as_object().unwrap().len(), 2, "{kind} {code}");
            }
            assert_eq!(result.as_object().unwrap().len(), 3, "{kind} {code}");
            assert_eq!(hall.views.len(), 1, "{kind} {code}");
        }
    }

    let kinds: Vec<_> = built.iter().map(|built| built.kind).collect();
    let requests = listed("\n### Requests\n");
    assert_eq!(requests.len(), 30, "{requests:?}");
    let read: Vec<_> = requests.into_iter().filter(|kind| knows(kind)).collect();
    assert_eq!(read, kinds, "each request that is read is sent here");

    // A report has no `result`: here the two that are read after `hello`,
    // a `pong` and the pings that find out.
    let mut hall = Hall::new();
    let mut browser = hall.opened();
    let pong = Frame::text(json!({ "type": "pong" }).to_string());
    hall.sent(browser.get_ref(), vec![pong], AT);
    assert_eq!(all(&mut hall, &mut browser), BTreeMap::new());
}

/// The messages that carry an action and are still to come: the web
/// monitor reads none of them yet. A ticket that builds one takes it off
/// this list, and may add none: the list only gets shorter, and is gone
/// when the last request is built.
const TO_COME: [Asked; 17] = [
    Asked::Request("annotations_set"),
    Asked::Request("attention_jump"),
    Asked::Request("clipboard_pull"),
    Asked::Request("paste"),
    Asked::Request("relay_disconnect"),
    Asked::Request("relay_edit"),
    Asked::Request("relay_forget"),
    Asked::Request("relay_pair"),
    Asked::Request("relay_reconnect"),
    Asked::Request("session_acknowledge"),
    Asked::Request("session_delete"),
    Asked::Request("session_select"),
    Asked::Request("session_take_control"),
    Asked::Report("report"),
    Asked::Report("toast_blocked"),
    Asked::Report("toast_dismissed"),
    Asked::Bytes,
];

/// Whether the web monitor takes a binary message from a web view that
/// said `hello`.
fn takes_bytes() -> bool {
    let mut hall = Hall::new();
    let browser = hall.opened();
    let bytes = Frame::binary(vec![0, 0, 0, 1, b'a']);
    hall.sent(browser.get_ref(), vec![bytes], AT);
    hall.turn(&[true], AT + 10 * SECOND);
    hall.views.len() == 1
}

/// WMSG-03 (B, LB, W10): each message that carries an action of the
/// monitor library is a request or a report of the protocol, as the
/// library's own list says, and is either read by the web monitor or on
/// the list of those still to come, and never both, so that the list is
/// shortened as they are built.
#[test]
fn wmsg_03_every_message_of_an_action_is_read_or_still_to_come() {
    let requests = listed("\n### Requests\n");
    let reports = listed("\n### Reports\n");
    let mut to_come = Vec::new();
    for asked in messages() {
        let read = match asked {
            Asked::Request(kind) => {
                assert!(requests.contains(&kind), "{kind} is no request");
                knows(kind)
            }
            Asked::Report(kind) => {
                assert!(reports.contains(&kind), "{kind} is no report");
                knows(kind)
            }
            Asked::Bytes => takes_bytes(),
            Asked::Never => continue,
        };
        if !read {
            to_come.push(asked);
        }
    }
    assert_eq!(to_come, TO_COME, "what is read is taken off the list");
}
