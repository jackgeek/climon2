//! #1364 (spec #1300): nothing a visitor can use up refuses or slows a
//! paired browser, at the Web layer: the packaged web monitor, the
//! packaged `c2 web pair` in a terminal, and stand-ins with no browser.
//! The scenarios are WLIM-04, WLIM-08 and WLOG-03 of the web monitor
//! acceptance documents (`docs/for-humans/behaviour/web-monitor/`), which are the
//! evidence for the threat model's THR-13. Every expectation is written
//! here from those rows, from resolutions #1134 (items 2, 8, 13, 14, 27 to
//! 30, 37, 39 and 40) and #1132 (items 5, 7 and 8) and from the web view protocol's HTTP paths
//! page.
//!
//! Time passes only on the clock the test moves. A visitor's connection
//! lasts 10 seconds on that clock at most, so moving it 10 seconds on is
//! also how a test knows that no earlier connection is still held.

#[cfg(unix)]
#[allow(dead_code)]
mod support;
#[cfg(windows)]
#[allow(dead_code)]
#[path = "windows/mod.rs"]
mod support;

use climon2_test_term::{
    browser::{Request, Visitor},
    browser_pairing::Browser,
    browser_signin::{
        Answering, CLOSE, GREETING, Heard, NOT_PAIRED, PONG_MESSAGE, RELOAD, Socket, opening,
    },
    give_up,
    web::{self, Answer, lines},
};
use climon2_transport_stand_in::{Headers, Transport};
use serde_json::{Value, json};
use std::{
    io::{self, Read, Write},
    net::{SocketAddr, TcpStream},
};
use support::{
    Package,
    library::archive,
    scripted,
    web::{announced, listing, pair, pair_at, stopped_clock, stopped_clock_logging},
};

#[cfg(windows)]
climon2_test_term::console_interrupter!();

/// The most connections that have not signed in (M30).
const MOST: usize = 64;
/// How long each of them has, in milliseconds (M30).
const WITHIN: u64 = 10_000;

/// A connection that has not finished what it began.
enum Unfinished {
    /// It sent this much of a request, and nothing more.
    Request(TcpStream),
    /// It opened the socket, has its challenge and has not answered.
    Challenged(Socket),
}

impl Unfinished {
    /// A connection to `address` that sent `sent` and nothing more.
    fn after(address: SocketAddr, sent: &[u8]) -> Self {
        let mut stream = TcpStream::connect(address).expect("connect");
        give_up::limit_tcp_reads(&stream);
        stream.write_all(sent).expect("send");
        Self::Request(stream)
    }

    /// Waits until the web monitor has ended the connection, having sent
    /// nothing more on it.
    fn ended(&mut self) {
        match self {
            Self::Request(stream) => match stream.read(&mut [0]) {
                Ok(0) => {}
                Err(error) if error.kind() == io::ErrorKind::ConnectionReset => {}
                other => panic!("the connection did not end: {other:?}"),
            },
            Self::Challenged(socket) => assert_eq!(socket.hear(), Heard::Ended),
        }
    }

    /// Sends `rest`, which finishes its request, and gives the status
    /// line of the answer.
    fn finished(self, rest: &[u8]) -> String {
        let Self::Request(mut stream) = self else {
            panic!("a socket has no request to finish");
        };
        stream.write_all(rest).expect("send the rest");
        let mut answer = Vec::new();
        stream.read_to_end(&mut answer).expect("the answer");
        Answer::parse(&answer).expect("an HTTP answer").status
    }
}

/// The head of a pairing request from `browser`'s page that declares 64
/// bytes of body.
fn pairing_head(browser: &Browser) -> Vec<u8> {
    Request::new("POST", &format!("/pair?build={}", browser.build()))
        .host(browser.local())
        .origin(&browser.origin())
        .header("Content-Type: application/json")
        .header("Content-Length: 64")
        .bytes()
}

/// 64 connections that never finish, of four kinds in turn: one that
/// sends nothing, one that stops within its headers, one that stops
/// within its body, and one that opened the socket and does not sign
/// in. All of them are accepted when this returns: the last has its
/// challenge, and the web monitor accepts connections in their order.
fn unfinished(browser: &Browser) -> Vec<Unfinished> {
    let address = browser.address();
    let headers = format!("GET / HTTP/1.1\r\nHost: {}\r\n", browser.local());
    let body = [pairing_head(browser), b"{\"code\":".to_vec()].concat();
    let one = |kind: usize| match kind % 4 {
        0 => Unfinished::after(address, b""),
        1 => Unfinished::after(address, headers.as_bytes()),
        2 => Unfinished::after(address, &body),
        _ => {
            let mut socket = browser.socket();
            socket.challenge();
            Unfinished::Challenged(socket)
        }
    };
    (0..MOST).map(one).collect()
}

/// Whether the web monitor still holds `view`'s socket and answers it:
/// the answer to a `ping` of the web view's own comes, after no message
/// but the web monitor's `ping`s, each of which is answered as a page
/// does, and the list of paired browsers, which is told whenever a
/// browser is paired, connects or leaves.
fn answered(view: &mut Socket) -> bool {
    view.say("{\"type\":\"ping\"}");
    loop {
        let message = view.message();
        match message["type"].as_str() {
            Some("ping") => view.say(PONG_MESSAGE),
            Some("browsers") => {}
            other => return other == Some("pong"),
        }
    }
}

/// The first messages a web view is sent once it has said `hello`.
fn greeted(view: &mut Socket) {
    let told = GREETING.map(|_| view.message()["type"].clone());
    assert_eq!(told, GREETING);
}

/// WLIM-04 (M27, M30), evidence for THR-13: with all 64 connections that
/// have not signed in held by visitors that never finish, the newest
/// takes the place of the oldest and of no other. Each unfinished
/// connection ends at 10 seconds on the test's clock and not a
/// millisecond before. While every place is taken, the page loads, a new
/// browser is paired, a paired browser connects, and the web view that
/// was connected before is still answered. A release archive has no
/// clock to move, so this does not run against one.
#[test]
fn wlim_04_visitors_that_never_finish_refuse_no_paired_browser() {
    if archive() {
        return;
    }
    let package = Package::new();
    let (mut web, clock) = stopped_clock(&package, "");
    let phone = pair(&package, &web, "Phone");
    let mut view = phone.view();
    greeted(&mut view);
    // Ten seconds on, no connection of the pairing is still held.
    let start = WITHIN;
    web.move_clock(&clock, start);
    assert!(answered(&mut view));

    // All 64 places are taken, and one more connection comes: the page
    // is loaded, and the oldest connection is ended for it.
    let mut held = unfinished(&phone).into_iter();
    let local = phone.local().to_owned();
    let page = Request::new("GET", "/").host(&local).bytes();
    let loaded = Answer::parse(&web::ask(phone.address(), &page)).expect("an answer");
    assert_eq!(loaded.status, "HTTP/1.1 200 OK");
    held.next().expect("the oldest").ended();
    // The second oldest was not ended: it finishes its request and is
    // answered. So is the third, a millisecond before its 10 seconds.
    let second = held.next().expect("the second oldest");
    assert_eq!(second.finished(b"\r\n"), "HTTP/1.1 200 OK");
    web.move_clock(&clock, start + WITHIN - 1);
    let third = held.next().expect("the third oldest");
    assert_eq!(third.finished(&[b' '; 56]), "HTTP/1.1 400 Bad Request");
    let mut rest: Vec<Unfinished> = held.collect();
    for socket in &mut rest {
        if let Unfinished::Challenged(socket) = socket {
            assert!(socket.is_open_and_quiet(), "a millisecond before");
        }
    }
    assert!(answered(&mut view));
    // At 10 seconds every unfinished connection is ended.
    web.move_clock(&clock, start + WITHIN);
    rest.iter_mut().for_each(Unfinished::ended);
    assert!(answered(&mut view), "the web view is not closed");

    // With every place taken again, a paired browser is never refused:
    // the page loads, a new browser is paired, and both connect.
    let mut held = unfinished(&phone);
    let tablet = pair(&package, &web, "Tablet");
    let paired = format!(
        "Paired \"Tablet\" ({}) at {}, with a pairing code",
        tablet.browser_id(),
        tablet.origin()
    );
    announced(&mut view, &paired);
    let mut second = phone.view();
    greeted(&mut second);
    let mut third = tablet.view();
    greeted(&mut third);
    assert!(answered(&mut view), "the web view connected before");
    // The visitors' own 10 seconds still run: the newest of them is held
    // a millisecond before, and ended then.
    let newest = held.last_mut().expect("the newest");
    web.move_clock(&clock, start + 2 * WITHIN - 1);
    let Unfinished::Challenged(socket) = newest else {
        panic!("the newest opened the socket");
    };
    assert!(socket.is_open_and_quiet(), "a millisecond before");
    web.move_clock(&clock, start + 2 * WITHIN);
    newest.ended();
    for view in [&mut view, &mut second, &mut third] {
        assert!(answered(view), "no web view is closed");
    }
    web.stopped();
    package.isolation.assert_clean();
}

/// How often each kind of refusal is caused in WLOG-03.
const TIMES: usize = 20;
/// What a visitor says of where it is and what it is, which no record
/// holds (D8).
const FORWARDED: &str = "203.0.113.77";
const DESCRIPTION: &str = "Visitor-Describes-Itself/9";

/// `request` as a visitor sends it that also says where it comes from and
/// what it is.
fn described(request: Request) -> Request {
    request
        .header(&format!("X-Forwarded-For: {FORWARDED}"))
        .header(&format!("Forwarded: for={FORWARDED}"))
        .header(&format!("User-Agent: {DESCRIPTION}"))
}

/// Causes [`TIMES`] refusals of every kind that gets an answer, or none,
/// at once: ten kinds. Each answer is the one the protocol states.
fn refused_of_every_kind(stranger: &Browser) {
    let address = stranger.address();
    let local = stranger.local().to_owned();
    let origin = format!("http://{local}");
    let own = format!("?build={}", stranger.build());
    let status = |request: Request| {
        let sent = web::ask(address, &described(request).bytes());
        Answer::parse(&sent).expect("an HTTP answer").status
    };
    let post = |target: &str| Request::new("POST", target).host(&local);
    for _ in 0..TIMES {
        // An address that is not served.
        let other = Request::new("GET", "/").host("example.com");
        assert_eq!(status(other), "HTTP/1.1 421 Misdirected Request");
        // A path that is not on the closed list.
        let nothing = Request::new("GET", "/nothing").host(&local);
        assert_eq!(status(nothing), "HTTP/1.1 404 Not Found");
        // A pairing request that is not from the page.
        let foreign = post(&format!("/pair{own}")).origin("http://example.com");
        assert_eq!(status(foreign), "HTTP/1.1 403 Forbidden");
        // Headers over their cap.
        let large = Request::new("GET", "/")
            .host(&local)
            .header(&format!("X-Filler: {}", "a".repeat(33 * 1024)));
        let large = status(large);
        assert_eq!(large, "HTTP/1.1 431 Request Header Fields Too Large");
        // A body where none is read.
        let bodied = Request::new("GET", "/")
            .host(&local)
            .header("Content-Length: 1");
        assert_eq!(status(bodied), "HTTP/1.1 413 Content Too Large");
        // A body that is not the object its path expects.
        let empty = post(&format!("/pair{own}"))
            .origin(&origin)
            .header("Content-Length: 2")
            .body(b"{}");
        assert_eq!(status(empty), "HTTP/1.1 400 Bad Request");
        // What is no HTTP request gets no answer.
        assert_eq!(web::ask(address, b"\x16\x03\x01\x02\x00\x01\x00"), b"");
        // A good signature by a key that is not paired.
        let mut socket = stranger.socket();
        let nonce = socket.challenge();
        socket.say(&stranger.answer(&socket, &nonce, Answering::Rightly));
        assert_eq!(socket.closed().close_code(), Some(NOT_PAIRED));
        // A code while no pairing is under way.
        assert_eq!(stranger.enter("2345 6789", "Stranger")["result"], "refused");
    }
    // A page of another build: half ask to pair, half open the socket.
    for _ in 0..TIMES / 2 {
        let stale = post("/pair?build=0000000000000000").origin(&origin);
        assert_eq!(status(stale), "HTTP/1.1 409 Conflict");
        let request = opening(&local, "0000000000000000");
        let mut socket = Socket::open(address, &local, &request).expect("the upgrade");
        assert_eq!(socket.closed().close_code(), Some(RELOAD));
    }
}

/// The summary records in `log`, each as its fields in order.
fn summaries(log: &str) -> Vec<Vec<(String, u64)>> {
    let records = log.lines().filter_map(|line| {
        let (before, fields) = line.split_once("visitors refused ")?;
        assert!(before.contains(" INFO "), "{line}");
        Some(fields)
    });
    let numbers = |fields: &str| {
        let pairs = fields.split(' ').map(|field| {
            let (name, value) = field.split_once('=').expect("a field");
            (name.to_owned(), value.parse().expect("a number"))
        });
        pairs.collect()
    };
    records.map(numbers).collect()
}

/// The single refusals in `log`, each as its reason.
fn singles(log: &str) -> Vec<String> {
    let records = log.lines().filter_map(|line| {
        let (before, reason) = line.split_once("visitor refused reason=")?;
        assert!(before.contains(" DEBUG "), "{line}");
        Some(reason.trim_matches('"').to_owned())
    });
    records.collect()
}

/// What the first minute of WLOG-03 comes to, by reason.
fn first_minute() -> Vec<(String, u64)> {
    let times = TIMES as u64;
    let by_reason = [
        ("total", 10 * times + times + MOST as u64),
        ("address", times),
        ("path", times),
        ("origin", times),
        ("headers", times),
        ("body", times),
        ("build", times),
        ("request", times),
        ("not_http", times),
        ("not_paired", times),
        ("no_pairing", times),
        ("displaced", times),
        ("deadline", MOST as u64),
    ];
    by_reason
        .map(|(name, count)| (name.to_owned(), count))
        .to_vec()
}

/// Asserts that no record of `log` names one of the visitors' own `ports`.
/// The start record is made before any visitor comes, and holds numbers,
/// such as a limit of 524288 bytes, whose digits a port may have.
fn assert_names_no_port(log: &str, ports: &[u16]) {
    let records = log
        .lines()
        .filter(|line| !line.contains("web monitor started"));
    for record in records {
        for port in ports {
            let named = record.contains(&format!(":{port}"));
            assert!(!named, "a visitor's own port, {port}: {record}");
        }
    }
}

/// One run of WLOG-03, with a log that takes the records passing `filter`.
/// Gives the log at the end.
fn counted_in_one_summary(filter: Option<&str>) -> String {
    let package = Package::new();
    let (mut web, clock) = stopped_clock_logging(&package, "", filter);
    let stranger = Browser::open(web.addresses()[0]);
    refused_of_every_kind(&stranger);
    // Ten seconds on, none of those connections is still held.
    web.move_clock(&clock, WITHIN);
    // 64 connections that never finish, then 20 more: the oldest 20 make
    // room. The last of them has its challenge, so all were accepted.
    let address = stranger.address();
    let silent = || Unfinished::after(address, b"");
    let mut held: Vec<Unfinished> = (0..MOST + TIMES - 1).map(|_| silent()).collect();
    let mut last = stranger.socket();
    last.challenge();
    held.iter_mut().take(TIMES).for_each(Unfinished::ended);
    let ports: Vec<u16> = held
        .iter()
        .map(|unfinished| match unfinished {
            Unfinished::Request(stream) => stream.local_addr().expect("its address").port(),
            Unfinished::Challenged(_) => unreachable!("all are silent"),
        })
        .collect();
    // The 64 that are left reach their 10 seconds.
    web.move_clock(&clock, 2 * WITHIN);
    held.iter_mut().skip(TIMES).for_each(Unfinished::ended);
    assert_eq!(last.hear(), Heard::Ended);

    // Nothing is told before the minute is over, and all of it then, once.
    web.move_clock(&clock, 59_999);
    assert_eq!(summaries(&web.log()), Vec::<Vec<_>>::new());
    web.move_clock(&clock, 60_000);
    assert_eq!(summaries(&web.log()), [first_minute()]);
    // One refusal in the second minute is told at its end, and a minute
    // with none is not told at all.
    let nothing = Request::new("GET", "/nothing").host(stranger.local());
    let sent = web::ask(address, &described(nothing).bytes());
    assert!(sent.starts_with(b"HTTP/1.1 404 "));
    web.move_clock(&clock, 119_999);
    assert_eq!(summaries(&web.log()).len(), 1);
    web.move_clock(&clock, 120_000);
    web.move_clock(&clock, 180_000);
    let told = summaries(&web.log());
    assert_eq!(told.len(), 2);
    let counted: Vec<_> = told[1].iter().filter(|(_, count)| *count != 0).collect();
    assert_eq!(counted, [&("total".to_owned(), 1), &("path".to_owned(), 1)]);

    let log = web.log();
    // No record names where a visitor was or what it called itself (D8).
    for told in [FORWARDED, DESCRIPTION] {
        assert!(!log.contains(told), "{told}");
    }
    assert_names_no_port(&log, &ports);
    // The terminal has one line for each summary, by reason.
    let output = web.stopped();
    let printed = lines(&output.stdout);
    let summaries: Vec<&String> = printed
        .iter()
        .filter(|line| line.starts_with("c2 web: visitors refused"))
        .collect();
    assert_eq!(
        summaries,
        [
            "c2 web: visitors refused: 284 (20 at an address not served, 20 not found, \
             20 not from the page, 20 with headers too large, \
             20 with a body too large or not allowed, 20 from another version's page, \
             20 malformed, 20 not HTTP, 20 not paired, 20 pairing with no code outstanding, \
             20 displaced by newer connections, 64 unfinished after 10 seconds)",
            "c2 web: visitors refused: 1 (1 not found)",
        ]
    );
    for told in [FORWARDED, DESCRIPTION] {
        assert!(!printed.iter().any(|line| line.contains(told)), "{told}");
    }
    package.isolation.assert_clean();
    log
}

/// WLOG-03 (D5, D7, D8, M39), evidence for THR-13: hundreds of refusals
/// of every kind in a minute leave one summary record and one terminal
/// line for that minute, by reason. At the normal level the log holds no
/// record of a single refusal. At the most detailed level each has one
/// record, which holds its reason alone, and a failed credential check
/// has none. No record and no line names a network address or what a
/// browser called itself. A release archive has no clock to move, so
/// this does not run against one.
#[test]
fn wlog_03_visitors_are_counted_in_one_summary_a_minute() {
    if archive() {
        return;
    }
    let normal = counted_in_one_summary(Some("info"));
    assert_eq!(singles(&normal), Vec::<String>::new());

    let detailed = counted_in_one_summary(None);
    let single = singles(&detailed);
    let expected: Vec<(String, u64)> = first_minute()
        .into_iter()
        .filter(|(name, _)| !["total", "not_paired"].contains(&name.as_str()))
        .map(|(name, count)| match name.as_str() {
            "path" => (name, count + 1),
            _ => (name, count),
        })
        .collect();
    let counted: Vec<(String, u64)> = expected
        .iter()
        .map(|(name, _)| {
            let times = single.iter().filter(|reason| *reason == name).count();
            (name.clone(), times as u64)
        })
        .collect();
    assert_eq!(counted, expected);
    let listed: u64 = expected.iter().map(|(_, count)| count).sum();
    assert_eq!(single.len() as u64, listed, "no other single record");
    // A failed credential check is named only in the two summaries.
    assert_eq!(detailed.matches("not_paired").count(), 2);
}

/// The field `name` of the record `record`.
fn field<'a>(record: &'a str, name: &str) -> &'a str {
    let (_, rest) = record
        .split_once(&format!(" {name}="))
        .unwrap_or_else(|| panic!("no {name} in {record}"));
    rest.split(' ').next().unwrap_or_default()
}

/// What `c2 web status -j` says of `package`'s web monitor, which runs.
fn status(package: &Package) -> Value {
    let done = scripted(package, "c2", &["web", "status", "-j"]);
    assert_eq!(done.status.code(), Some(0), "{done:?}");
    serde_json::from_slice(&done.stdout).expect("JSON")
}

/// WLIM-08 (M2, M37, M39-40), on the test's clock: the start record holds
/// every effective setting and every limit that the release fixes, with
/// the values of the resolutions. `c2 web status` counts web views and
/// paired browsers against their limits. Each cap that a visitor can reach
/// is then reached once or more: the number of connections, their 10
/// seconds, the size of the headers, how many there are, and the size of a
/// body. None is listed by itself: the minute's one summary counts them,
/// by reason, and what status shows is as it was. A release archive has no
/// clock to move, so this does not run against one.
#[test]
fn wlim_08_the_limits_are_recorded_shown_and_counted_when_reached() {
    if archive() {
        return;
    }
    let package = Package::new();
    let set = "web.pairing_days = 7\nweb.limits.show_bytes = 1048576";
    let (mut web, clock) = stopped_clock_logging(&package, set, Some("info"));
    // The record is written once the web monitor serves, which is after
    // it can be found.
    let log = give_up::wait_for("the start record", || {
        Some(web.log()).filter(|log| log.contains("web monitor started"))
    });
    let started: Vec<&str> = log
        .lines()
        .filter(|line| line.contains("web monitor started"))
        .collect();
    let [started] = started[..] else {
        panic!("one start record: {log}");
    };
    let settings: Value = serde_json::from_str(field(started, "settings")).expect("JSON");
    assert_eq!(settings["web.pairing_days"], 7);
    assert_eq!(settings["web.limits.show_bytes"], 1_048_576);
    for (name, limit) in [
        ("visitors_most", 64),
        ("visitor_ms_most", 10_000),
        ("visitors_summary_ms", 60_000),
        ("request_head_bytes_most", 32_768),
        ("request_headers_most", 64),
        ("request_body_bytes_most", 16_384),
        ("pairing_code_ms_most", 120_000),
        ("pairing_wrong_codes_most", 5),
        ("pairing_approval_ms_most", 300_000),
        ("commands_most", 16),
        ("command_message_bytes_most", 65_536),
        ("policy_cases_most", 8),
        ("policy_records_minute_most", 16),
        ("web_views_most", 16),
        ("hello_ms_most", 10_000),
        ("ping_ms", 5_000),
        ("silence_ms_most", 15_000),
    ] {
        assert_eq!(field(started, name), limit.to_string(), "{name}");
    }
    let limits: Value = serde_json::from_str(field(started, "limits")).expect("JSON");
    let expected = json!({
        "close_ms_most": 10_000,
        "stop_ms_most": 2_000,
        "paired_browsers_most": 32,
        "passkeys_most": 32,
        "passkey_challenge_ms_most": 120_000,
        "pairing_away_ms_most": 300_000,
        "session_grace_ms": 15_000,
        "message_bytes_most": 65_536,
        "unacknowledged_bytes_most": 524_288,
        "unacknowledged_parts_most": 8,
        "paste_bytes_most": 1_048_576,
        "notification_hold_seconds_most": 3_600,
        "notification_send_ms_most": 10_000,
        "notification_retries_ms": [5_000, 30_000],
        "notifications_a_minute_most": 5,
        "notifications_at_once_most": 4,
        "notifications_waiting_most": 9,
    });
    assert_eq!(limits, expected);

    let phone = pair(&package, &web, "Phone");
    let mut view = phone.view();
    greeted(&mut view);
    // Ten seconds on, no connection of the pairing is still held.
    web.move_clock(&clock, WITHIN);
    assert!(answered(&mut view));
    let counted = |package: &Package| {
        let status = status(package);
        [
            "web_views",
            "web_views_most",
            "paired_browsers",
            "paired_browsers_most",
        ]
        .map(|name| status[name].as_u64())
    };
    let gauges = [Some(1), Some(16), Some(1), Some(32)];
    assert_eq!(counted(&package), gauges);

    // One connection over the 64: the oldest is ended for it. The other
    // 64 reach their 10 seconds.
    let address = phone.address();
    let mut held: Vec<Unfinished> = (0..MOST).map(|_| Unfinished::after(address, b"")).collect();
    let mut last = phone.socket();
    last.challenge();
    held[0].ended();
    web.move_clock(&clock, 2 * WITHIN);
    held.iter_mut().skip(1).for_each(Unfinished::ended);
    assert_eq!(last.hear(), Heard::Ended);
    let request = || Request::new("GET", "/").host(phone.local());
    let refused = |request: Request| {
        let sent = web::ask(address, &request.bytes());
        Answer::parse(&sent).expect("an HTTP answer").status
    };
    let too_large = "HTTP/1.1 431 Request Header Fields Too Large";
    let filler = "a".repeat(32 * 1024);
    assert_eq!(
        refused(request().header(&format!("X-Filler: {filler}"))),
        too_large
    );
    let many = (0..65).fold(request(), |request, one| {
        request.header(&format!("X-{one}: 1"))
    });
    assert_eq!(refused(many), too_large);
    let body = Request::new("POST", &format!("/pair?build={}", phone.build()))
        .host(phone.local())
        .origin(&phone.origin())
        .header("Content-Type: application/json")
        .header("Content-Length: 16385");
    assert_eq!(refused(body), "HTTP/1.1 413 Content Too Large");
    assert!(answered(&mut view));
    assert_eq!(counted(&package), gauges);

    web.move_clock(&clock, 59_999);
    assert_eq!(summaries(&web.log()), Vec::<Vec<_>>::new());
    web.move_clock(&clock, 60_000);
    let log = web.log();
    let [summary] = &summaries(&log)[..] else {
        panic!("one summary: {log}");
    };
    let reached: Vec<(&str, u64)> = summary
        .iter()
        .filter(|(_, count)| *count != 0)
        .map(|(name, count)| (name.as_str(), *count))
        .collect();
    let expected = [
        ("total", 68),
        ("headers", 2),
        ("body", 1),
        ("displaced", 1),
        ("deadline", 64),
    ];
    assert_eq!(reached, expected);
    assert_eq!(singles(&log), Vec::<String>::new(), "none is listed");
    web.stopped();
    package.isolation.assert_clean();
}

/// The host name the transport stand-in answers for.
const NAME: &str = "web.climon2.example";
/// How often each kind of refusal is caused through the transport.
const EACH: u64 = 2;
/// A name a visitor sends that the web monitor is not served at.
const NOT_SERVED: &str = "a-visitor-named-this.example";

/// Causes [`EACH`] refusals of each kind a request at the public address
/// of `stranger`'s page can get, through the transport. Each answer is
/// the one the protocol states.
fn refused_at_a_public_address(stranger: &Browser) {
    let visitor = Visitor::at(stranger.address());
    let host = stranger.local().to_owned();
    let origin = stranger.origin();
    let own = format!("/pair?build={}", stranger.build());
    let status = |request: Request| visitor.ask(&described(request)).status;
    let post = |target: &str, origin: &str| Request::new("POST", target).host(&host).origin(origin);
    for _ in 0..EACH {
        let other = Request::new("GET", "/").host(NOT_SERVED);
        assert_eq!(status(other), "421 Misdirected Request");
        let nothing = Request::new("GET", "/nothing").host(&host);
        assert_eq!(status(nothing), "404 Not Found");
        // The public address over plain HTTP is not the page's address.
        let plain = post(&own, &format!("http://{host}"));
        assert_eq!(status(plain), "403 Forbidden");
        let large = Request::new("GET", "/")
            .host(&host)
            .header(&format!("X-Filler: {}", "a".repeat(33 * 1024)));
        assert_eq!(status(large), "431 Request Header Fields Too Large");
        let bodied = Request::new("GET", "/")
            .host(&host)
            .header("Content-Length: 1");
        assert_eq!(status(bodied), "413 Content Too Large");
        let empty = post(&own, &origin).header("Content-Length: 2").body(b"{}");
        assert_eq!(status(empty), "400 Bad Request");
        let stale = post("/pair?build=0000000000000000", &origin);
        assert_eq!(status(stale), "409 Conflict");
        let mut socket = stranger.socket();
        let nonce = socket.challenge();
        socket.say(&stranger.answer(&socket, &nonce, Answering::Rightly));
        assert_eq!(socket.closed().close_code(), Some(NOT_PAIRED));
        assert_eq!(stranger.enter("2345 6789", "Stranger")["result"], "refused");
    }
}

/// WLIM-04 (M27, M30) and WLOG-03 (D5, D7, D8) at a public address,
/// evidence for THR-13: what reaches the web monitor through a transport
/// is bound and counted as at `localhost`. The transport stand-in here
/// connects to the web monitor for each connection it accepts, before
/// anything has come over TLS. A visitor that never begins TLS, one that
/// stops within its handshake, within its headers or within its body,
/// and one that opened the socket and does not sign in each hold one of
/// the 64 places, for 10 seconds on the test's clock at most and not a
/// millisecond less, while a web view at the public address stays. Each
/// refusal is counted once, by its reason, and no record names anything
/// a visitor sent: an address in a record is one the web monitor is
/// served at. A release archive has no clock to move, so this does not
/// run against one.
#[test]
fn visitors_through_a_transport_are_bound_and_counted_as_at_localhost() {
    if archive() {
        return;
    }
    let package = Package::new();
    let transport = Transport::open_connecting_first(NAME, Headers::UNCHANGED);
    let public = transport.address();
    let listed = listing(std::slice::from_ref(&public));
    let (mut web, clock) = stopped_clock_logging(&package, &listed, None);
    transport.forward_to(web.addresses()[0]);
    let (front, door, host) = (transport.front(), transport.door(), transport.host());
    let phone = Browser::open_public(door, &host);
    pair_at(&package, &phone, "Phone", &public);
    let mut view = phone.view();
    greeted(&mut view);
    web.move_clock(&clock, WITHIN);
    assert!(answered(&mut view));

    refused_at_a_public_address(&Browser::open_public(door, &host));
    // Ten seconds on, none of those connections is still held.
    let start = 2 * WITHIN;
    web.move_clock(&clock, start);
    assert!(answered(&mut view));

    // All 64 places are taken by visitors that never finish. Those that
    // stop before or within the TLS handshake came first; the last has
    // its challenge, so the web monitor accepted them all.
    let headers = format!("GET / HTTP/1.1\r\nHost: {host}\r\n");
    let body = [pairing_head(&phone), b"{\"code\":".to_vec()].concat();
    let mut held: Vec<Unfinished> = (0..MOST / 2)
        .map(|kind| match kind % 2 {
            0 => Unfinished::after(front, b""),
            _ => Unfinished::after(front, &[0x16, 0x03, 0x01]),
        })
        .collect();
    let challenged = || {
        let mut socket = phone.socket();
        socket.challenge();
        Unfinished::Challenged(socket)
    };
    held.extend((1..MOST / 2).map(|kind| match kind % 3 {
        1 => Unfinished::after(door, headers.as_bytes()),
        2 => Unfinished::after(door, &body),
        _ => challenged(),
    }));
    held.push(challenged());
    assert_eq!(held.len(), MOST);
    // One more comes, and is served: the oldest is ended for it, which
    // never began TLS.
    let page = Request::new("GET", "/").host(&host);
    assert_eq!(Visitor::at(door).ask(&page).status, "200 OK");
    let mut held = held.into_iter();
    held.next().expect("the oldest").ended();
    // A millisecond before its 10 seconds one finishes its request and
    // is answered, and the sockets are still open.
    web.move_clock(&clock, start + WITHIN - 1);
    let mut rest: Vec<Unfinished> = held.collect();
    let within_body = rest.remove(MOST / 2);
    assert_eq!(
        within_body.finished(&[b' '; 56]),
        "HTTP/1.1 400 Bad Request"
    );
    for socket in &mut rest {
        if let Unfinished::Challenged(socket) = socket {
            assert!(socket.is_open_and_quiet(), "a millisecond before");
        }
    }
    assert!(answered(&mut view));
    // At 10 seconds every one of them is ended, the handshakes that
    // never finished included.
    web.move_clock(&clock, start + WITHIN);
    rest.iter_mut().for_each(Unfinished::ended);
    assert!(answered(&mut view), "the web view is not closed");
    assert!(view.send(CLOSE, &1000_u16.to_be_bytes()));
    while view.hear() != Heard::Ended {}

    // The minute's summary: each refusal once, by its reason.
    web.move_clock(&clock, 60_000);
    let unfinished = MOST as u64 - 2;
    let expected = [
        ("total", 9 * EACH + 2 + unfinished),
        ("address", EACH),
        ("path", EACH),
        ("origin", EACH),
        ("headers", EACH),
        ("body", EACH),
        ("build", EACH),
        ("request", EACH + 1),
        ("not_paired", EACH),
        ("no_pairing", EACH),
        ("displaced", 1),
        ("deadline", unfinished),
    ];
    let log = web.log();
    let told = summaries(&log);
    assert_eq!(told.len(), 1, "{told:?}");
    let counted: Vec<(&str, u64)> = told[0]
        .iter()
        .filter(|(_, count)| *count != 0)
        .map(|(name, count)| (name.as_str(), *count))
        .collect();
    assert_eq!(counted, expected);
    let single = singles(&log);
    for (reason, count) in expected {
        let times = single.iter().filter(|one| *one == reason).count() as u64;
        let listed = !["total", "not_paired"].contains(&reason);
        assert_eq!(times, if listed { count } else { 0 }, "{reason}");
    }

    // No record names what a visitor sent, and the one address in the
    // records is the public one, which the pairing was started for and
    // the browser used.
    let output = web.stopped();
    let printed = lines(&output.stdout).join("\n");
    for told in [FORWARDED, DESCRIPTION, NOT_SERVED] {
        assert!(!log.contains(told) && !printed.contains(told), "{told}");
    }
    let named = log
        .split(" address=")
        .skip(1)
        .map(|rest| rest.split_whitespace().next().expect("a value"))
        .filter(|value| value.parse::<u64>().is_err());
    let mut addresses: Vec<&str> = named.collect();
    addresses.sort_unstable();
    addresses.dedup();
    assert_eq!(addresses, [public.as_str()]);
    package.isolation.assert_clean();
}
