//! #1364 (spec #1300): nothing a visitor can use up refuses or slows a
//! paired browser, at the Web layer: the packaged web monitor, the
//! packaged `c2 web pair` in a terminal, and stand-ins with no browser.
//! The scenarios are WLIM-04 and WLOG-03 of the web monitor acceptance
//! documents (`docs/for-humans/behaviour/web-monitor/`), which are the
//! evidence for the threat model's THR-13. Every expectation is written
//! here from those rows, from resolutions #1134 (items 27, 30 and 39) and
//! #1132 (items 5, 7 and 8) and from the web view protocol's HTTP paths
//! page.
//!
//! Time passes only on the clock the test moves. A visitor's connection
//! lasts 10 seconds on that clock at most, so moving it 10 seconds on is
//! also how a test knows that no earlier connection is still held.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_test_term::{
    browser::Request,
    browser_pairing::Browser,
    browser_signin::{Answering, Heard, NOT_PAIRED, PONG_MESSAGE, RELOAD, Socket, opening},
    give_up,
    web::{self, Answer, lines},
};
use nix::sys::signal::Signal;
use std::{
    io::{self, Read, Write},
    net::{SocketAddr, TcpStream},
};
use support::{
    Package,
    library::archive,
    web::{pair, stopped_clock, stopped_clock_logging},
};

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
    let local = browser.local();
    Request::new("POST", &format!("/pair?build={}", browser.build()))
        .host(local)
        .origin(&format!("http://{local}"))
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
/// does.
fn answered(view: &mut Socket) -> bool {
    view.say("{\"type\":\"ping\"}");
    loop {
        let message = view.message();
        match message["type"].as_str() {
            Some("ping") => view.say(PONG_MESSAGE),
            other => return other == Some("pong"),
        }
    }
}

/// The first messages a web view is sent once it has said `hello`.
fn greeted(view: &mut Socket) {
    let first = [
        "setup",
        "monitor",
        "sessions",
        "selection",
        "preferences",
        "pairing",
    ];
    assert_eq!(first.map(|_| view.message()["type"].clone()), first);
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
    web.stop(Signal::SIGTERM);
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
    for port in ports {
        assert!(!log.contains(&format!(":{port}")), "a visitor's own port");
    }
    // The terminal has one line for each summary, by reason.
    let output = web.stop(Signal::SIGTERM);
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
