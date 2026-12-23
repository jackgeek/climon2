//! What a turn of the loop does for the list of paired browsers (spec
//! #1300, WREV-05 and WCMD-04; resolutions #236, item 15, #1132, items
//! 2, 14, 15 and 17, and #1142, items 5 and 11). Each expectation is
//! written from those rows.
use super::{
    tests::{Place, START, Turns, challenged, sent_to, taken, turn_of},
    *,
};
use crate::socket::tests::framed;
use climon2_platform::loopback::Loopback;
use climon2_test_term::give_up;
use std::io::{Read, Write};
use tungstenite::Message;

/// What the web monitor of `hall` answers a command of its own build
/// that asks `question` on the command socket of `folder`.
fn answered(hall: &mut Hall<'_>, folder: &Path, question: &str) -> serde_json::Value {
    use climon2_platform::runtime::SocketStream;
    let mut command = SocketStream::connect(folder.join("web.sock")).unwrap();
    let hello = format!("{{\"type\":\"hello\",\"build\":\"{}\"}}", page::BUILD);
    writeln!(command, "{hello}\n{{\"type\":\"{question}\"}}").unwrap();
    command.set_nonblocking(true).unwrap();
    let mut said = Vec::new();
    give_up::wait_for("the command's answer", || {
        turn_of(hall);
        let mut buffer = [u8::default(); 4096];
        while let Ok(read @ 1..) = command.read(&mut buffer) {
            said.extend_from_slice(&buffer[..read]);
        }
        let lines: Vec<&[u8]> = said.split_inclusive(|byte| *byte == b'\n').collect();
        let answer = lines.get(1).filter(|line| line.ends_with(b"\n"))?;
        Some(serde_json::from_slice(answer).unwrap())
    })
}

/// WREV-05, WCMD-04 (P15, C5, C11, D15): a command that asks who is
/// connected is answered with the browsers and passkeys that the
/// files hold and each browser's web views as they are then. A web
/// view is told the same list after its `hello`. Once a command has
/// had the file read again, every web view knows its browser by the
/// name the file has, before that command is answered, and nobody is
/// disconnected.
#[test]
fn wrev_05_the_list_is_what_the_files_hold_and_who_is_connected() {
    use crate::{
        browsers,
        hello::tests::HELLO,
        signin::tests::{HERE, paired_at},
        socket::{Socket, tests::connected},
        supplied::Supplied,
        visitors::Signed,
    };
    let listener = Loopback::V4.listen(0).unwrap().expect("IPv4 loopback");
    let (listeners, mut place) = ([listener], Place::new());
    let folder = place.folder().to_owned();
    // One browser, paired at two addresses.
    let (phone, laptop) = (paired_at(HERE, "Phone"), paired_at("http://there", "Phone"));
    for paired in [&phone, &laptop] {
        browsers::add(&folder, &paired.browser, Duration::from_secs(5)).unwrap();
    }
    let mut hall = Hall::behind(place.doors(&listeners)).unwrap();
    let nobody = answered(&mut hall, &folder, "list");
    let rows = |list: &serde_json::Value| -> Vec<(String, u64)> {
        let rows = list["browsers"].as_array().unwrap().iter();
        let row = |row: &serde_json::Value| {
            let name = row["name"].as_str().unwrap().to_owned();
            (name, row["views"].as_u64().unwrap())
        };
        rows.map(row).collect()
    };
    let of = |views: u64, name: &str| vec![(name.to_owned(), views), (name.to_owned(), 0)];
    assert_eq!(nobody["type"], "list");
    assert_eq!(rows(&nobody), of(0, "Phone"));
    assert_eq!(nobody["passkeys"], serde_json::json!([]));
    assert_eq!(nobody.as_object().unwrap().len(), 3);

    let mut ends = Vec::new();
    for _ in 0..2 {
        let (end, stream) = connected();
        let signed = Signed {
            stream,
            socket: Socket::after(Vec::new()),
            browser: phone.clone(),
            since: START.monotonic,
        };
        hall.views.admit(vec![signed], START);
        ends.push(end);
    }
    let both = answered(&mut hall, &folder, "list");
    assert_eq!(rows(&both), of(2, "Phone"));
    assert_eq!(both["browsers"][0]["since"], 0);
    assert_eq!(both["browsers"][1]["since"], serde_json::Value::Null);

    // A web view is told the list that a command is.
    let mut view = &ends[0];
    view.set_nonblocking(true).unwrap();
    view.write_all(&framed(vec![Message::text(HELLO)])).unwrap();
    let mut told = sent_to(&mut hall, view, 1);
    for _ in 0..3 {
        turn_of(&mut hall);
        told.extend(taken(view));
    }
    let mut message = both.clone();
    message["type"] = "browsers".into();
    let message = framed_by_the_monitor(&message.to_string());
    let found = told.windows(message.len()).filter(|part| *part == message);
    assert_eq!(found.count(), 1, "{}", String::from_utf8_lossy(&told));

    let new = Supplied::name("Desk").unwrap();
    browsers::rename(&folder, &laptop.id(), &new).unwrap();
    let known = |hall: &Hall<'_>| -> Vec<String> {
        let viewing = hall.views.viewing();
        let names = viewing.iter().map(|view| view.browser.browser.name.text());
        names.map(str::to_owned).collect()
    };
    assert_eq!(known(&hall), ["Phone", "Phone"]);
    let renamed = answered(&mut hall, &folder, "list");
    assert_eq!(rows(&renamed), of(2, "Desk"), "the file is read each time");

    let mine = Supplied::name("Mine").unwrap();
    browsers::rename(&folder, &phone.id(), &mine).unwrap();
    assert_eq!(known(&hall), ["Phone", "Phone"]);
    let done = answered(&mut hall, &folder, "reread");
    assert_eq!(done, serde_json::json!({ "type": "reread_done" }));
    assert_eq!(known(&hall), ["Mine", "Mine"]);
    assert_eq!(hall.views.len(), 2);
}

/// The one frame in which the web monitor sends the text `text`.
fn framed_by_the_monitor(text: &str) -> Vec<u8> {
    let mut frame = vec![0x81];
    match text.len() {
        length @ ..126 => frame.push(u8::try_from(length).unwrap()),
        length => {
            frame.push(126);
            frame.extend(u16::try_from(length).unwrap().to_be_bytes());
        }
    }
    frame.extend_from_slice(text.as_bytes());
    frame
}

/// D2, D14, D17: a web view that signs in is recorded, and its
/// browser's first is a line on the terminal. The web view itself is
/// told nothing of it.
#[test]
fn a_web_view_that_signs_in_is_recorded_and_printed() {
    use crate::{
        log::tests::{Held, logged},
        terminal::tests::Printed,
    };
    challenged(|hall, mut stream, sign_in| {
        let (held, printed) = (Held::with_room(usize::MAX), Printed::default());
        logged(&held, |log| {
            let mut records = Records::since(START, log, printed.lines(|_| 0));
            stream
                .write_all(&framed(vec![Message::text(sign_in)]))
                .unwrap();
            give_up::wait_for("the sign-in", || {
                timed(hall, &mut Turns::default(), &mut records).unwrap();
                (hall.views.len() == 1).then_some(())
            });
            timed(hall, &mut Turns::default(), &mut records).unwrap();
        });
        let log = held.text();
        let connected: Vec<_> = log
            .lines()
            .filter(|line| line.contains("web view connected"))
            .collect();
        assert_eq!(connected.len(), 1, "{log}");
        assert!(connected[0].contains("browser=\"Mine\""), "{log}");
        assert!(connected[0].ends_with("views=1"), "{log}");
        let printed = printed.text();
        assert_eq!(printed.matches("\"Mine\" (").count(), 1, "{printed}");
        assert!(
            printed.contains(") connected at http://localhost:"),
            "{printed}"
        );
        assert_eq!(taken(stream), b"", "nothing is told before its hello");
    });
}
