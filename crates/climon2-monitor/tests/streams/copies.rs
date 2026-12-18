//! A remote session's clipboard copy through the library (ADR 0023,
//! #1273): its notices cross a link as ordinary session-stream records and
//! raise toasts, the copy command pulls the copy as an ordinary request,
//! and the hub monitor applies its own limit to what a relay says and
//! sends. The relay here answers no Pull clipboard itself: each test
//! answers as its case needs.
use super::*;
use common::give_up::wait_for;

/// The notices the copy command ends with.
const NO_COPY: &str = "This session has no copy";
const UNREACHABLE: &str = "Cannot reach the session";
const LOST: &str = "The copy did not arrive";
const OVERRAN: &str = "Copy too large: more arrived than its size";
const FETCHING: &str = "Fetching the copy…";

/// A Clipboard event of `kind` for the stream 1 of `served`, in
/// `generation`.
fn copying(served: &Served, generation: u64, kind: u32, named: (u64, u64), bytes: &[u8]) {
    let data = client::Data::Clipboard(client::Clipboard {
        kind,
        number: named.0,
        size: named.1,
        bytes: bytes.to_vec(),
    });
    served.send(1, RelayStream::Event(client::Event { generation, data }));
}

/// The notice that the session's command made copy `number` of `size`
/// bytes.
fn made(served: &Served, number: u64, size: u64) {
    copying(served, 1, native::COPIED, (number, size), b"");
}

/// Bytes of a pulled copy, each of `chunks` as one record, and their end.
fn bytes(served: &Served, chunks: &[&[u8]]) {
    for chunk in chunks {
        copying(served, 1, native::COPY_CHUNK, (0, 0), chunk);
    }
    copying(served, 1, native::COPY_END, (0, 0), b"");
}

/// Now, on the clock the monitor is stepped by.
fn current() -> Instant {
    climon2_monitor::Clock::now(&Clock)
}

/// The copy command, at `now`.
fn copy(monitor: &mut Monitor, now: Instant) -> Vec<Event> {
    monitor.act(Action::Choose(Choice::Copy), now, &Fake)
}

/// The Pull clipboard requests `served` heard.
fn pulls(served: &Served) -> Vec<client::Request> {
    let pull = |request: &client::Request| request.arguments == client::Arguments::PullClipboard;
    let mut requests = requests(&served.heard());
    requests.retain(pull);
    requests
}

/// Runs rounds until `served` has heard `count` Pull clipboard requests,
/// then answers the last: it holds `named`, a copy's number and size, or
/// no copy.
fn answer(served: &Served, monitor: &mut Monitor, count: usize, named: Option<(u64, u64)>) {
    let asked = wait_for("each run's Pull clipboard", || {
        round(monitor);
        Some(pulls(served)).filter(|asked| asked.len() >= count)
    });
    assert_eq!(asked.len(), count, "one request for each run");
    let (number, size) = named.unwrap_or_default();
    let result = client::CopyResult {
        held: u8::from(named.is_some()),
        number,
        size,
    };
    let data = accepted(&asked[count - 1], client::Answer::Clipboard(result));
    event(served, data);
}

/// Runs rounds until `monitor`'s copy command says how it ended, and
/// returns the events until then.
fn said(monitor: &mut Monitor, notice: &str) -> Vec<Event> {
    until(monitor, |monitor| monitor.notice(current()) == Some(notice))
}

/// Runs rounds until `monitor` hands over a copy, which it returns.
fn written(monitor: &mut Monitor) -> Box<[u8]> {
    wait_for("the copy", || {
        round(monitor).into_iter().find_map(|event| match event {
            Event::Clipboard(bytes) => Some(bytes),
            _ => None,
        })
    })
}

/// The shown toast's label and hint, once there is one.
fn toasted(monitor: &mut Monitor) -> (String, Option<String>) {
    let mut events = until(monitor, |monitor| monitor.toasts().shown().is_some());
    events.extend(round(monitor));
    assert_eq!(copies(&events), 0);
    let shown = monitor.toasts().shown().unwrap();
    (shown.label.clone(), shown.detail.clone())
}

/// How many of `events` hand over a copy.
fn copies(events: &[Event]) -> usize {
    let copy = |event: &&Event| matches!(event, Event::Clipboard(_));
    events.iter().filter(copy).count()
}

/// Runs rounds until `monitor` has heard every record sent to it so far,
/// gathering their events. A link keeps its records in order, so once the
/// title sent here shows, everything sent before it was heard.
fn heard_all(served: &Served, monitor: &mut Monitor, title: &str) -> Vec<Event> {
    let state = native::VALUE;
    let value = title.as_bytes().to_vec();
    event(served, client::Data::Title(client::Title { state, value }));
    until(monitor, |monitor| monitor.rows()[0].label == title)
}

/// What every toast queued in `monitor` says, in turn, and the events of
/// showing them. Each is dismissed at `now`, a time before it began, so it
/// goes at once and the next one begins: no real time passes.
fn all_toasts(monitor: &mut Monitor, now: Instant) -> (Vec<String>, Vec<Event>) {
    let (mut said, mut events) = (Vec::new(), Vec::new());
    while let Some(toast) = monitor.toasts().shown() {
        said.push(format!("{} {:?}", toast.label, toast.detail));
        assert!(said.len() < 5, "more than a queue holds: {said:?}");
        let dismiss = Action::Look(Look::Toast(Toasting::Dismiss));
        events.extend(monitor.act(dismiss, now, &Fake));
        monitor.frame(now, &Fake);
    }
    (said, events)
}

/// STR-07 (C11, ADR 0023): a copy made in a remote session is announced
/// by an ordinary session-stream record and raises a toast that names the
/// session, its machine and the size, never the text. Nothing is asked of
/// the relay and nothing is sent to the user's clipboard until the copy
/// command, which asks for the copy as an ordinary request and hands over
/// exactly the bytes that arrive, once they are all there. Every run asks
/// again: the monitor keeps no copy. While a pull is still arriving after
/// a second, the notice says so.
#[test]
fn str_07_a_remote_copy_is_announced_and_pulled_by_the_copy_command() {
    let Playing {
        _directory,
        mut monitor,
        served,
        ..
    } = playing();
    until(&mut monitor, taking);
    made(&served, 1, 5);
    let (shown, hint) = toasted(&mut monitor);
    assert_eq!(shown, "remote-title on buildbox: copied 5 B");
    assert_eq!(hint, None, "the copy key is the consumer's to name");
    assert_eq!(pulls(&served), [], "nothing is pulled ahead of the command");

    let now = current();
    assert_eq!(copy(&mut monitor, now), [], "the copy is not here yet");
    assert_eq!(monitor.notice(now), None);
    let almost = now + Duration::from_millis(999);
    assert_eq!(monitor.notice(almost), None);
    assert_eq!(monitor.notice(now + Duration::from_secs(1)), Some(FETCHING));
    answer(&served, &mut monitor, 1, Some((1, 5)));
    bytes(&served, &[b"He", b"llo"]);
    assert_eq!(&*written(&mut monitor), b"Hello");
    assert_eq!(monitor.notice(now + Duration::from_secs(1)), None);

    made(&served, 2, 3);
    heard_all(&served, &mut monitor, "sent after copy 2");
    assert_eq!(copy(&mut monitor, current()), []);
    answer(&served, &mut monitor, 2, Some((2, 3)));
    bytes(&served, &[&[0, 255, 7]]);
    assert_eq!(&*written(&mut monitor), [0, 255, 7]);
    assert_eq!(leave(&mut monitor), Verdict::Clean);
}

/// STR-07 (ADR 0023): the monitor knows from a session's notices whether
/// it holds a copy, so the copy command for a session that gave none says
/// so without asking its relay. A relay that then answers a pull with no
/// copy is believed.
#[test]
fn str_07_a_session_with_no_copy_is_answered_without_asking() {
    let Playing {
        _directory,
        mut monitor,
        served,
        ..
    } = playing();
    until(&mut monitor, taking);
    let now = current();
    assert_eq!(copy(&mut monitor, now), []);
    assert_eq!(monitor.notice(now), Some(NO_COPY));
    made(&served, 1, 5);
    toasted(&mut monitor);
    assert_eq!(pulls(&served), []);

    assert_eq!(copy(&mut monitor, current()), []);
    answer(&served, &mut monitor, 1, None);
    assert_eq!(copies(&said(&mut monitor, NO_COPY)), 0);
    assert_eq!(leave(&mut monitor), Verdict::Clean);
}

/// The hub monitor's limit, set to 1 KiB.
const ONE_KIB: &str = "monitor.limits.retry.initial_ms = 200
monitor.limits.payload.clipboard_kib = 1";

/// STR-07 (ADR 0023): a session may hold a copy larger than this monitor
/// accepts. Its notice states the size, so the toast and the copy command
/// both say the copy is too large for this monitor, with the copy's size
/// and the monitor's limit, and the relay is never asked. A copy of
/// exactly the limit is pulled.
#[test]
fn str_07_a_copy_larger_than_the_hub_monitors_limit_is_refused_without_asking() {
    let Playing {
        _directory,
        mut monitor,
        served,
        ..
    } = playing_with(|_| {}, ONE_KIB);
    until(&mut monitor, taking);
    made(&served, 1, 1025);
    let (shown, _) = toasted(&mut monitor);
    let toast = "remote-title on buildbox: copy too large for this monitor (1.1 KiB, limit 1 KiB)";
    assert_eq!(shown, toast);
    let now = current();
    assert_eq!(copy(&mut monitor, now), []);
    let notice = "Copy too large for this monitor (1.1 KiB, limit 1 KiB)";
    assert_eq!(monitor.notice(now), Some(notice));
    heard_all(&served, &mut monitor, "sent after the run");
    assert_eq!(pulls(&served), []);

    made(&served, 2, 1024);
    heard_all(&served, &mut monitor, "sent after copy 2");
    assert_eq!(copy(&mut monitor, current()), []);
    answer(&served, &mut monitor, 1, Some((2, 1024)));
    let whole = [b'x'; 1024];
    bytes(&served, &[&whole[..1000], &whole[1000..]]);
    assert_eq!(&*written(&mut monitor), whole);
    assert_eq!(leave(&mut monitor), Verdict::Clean);
}

/// STR-07 and HOS-03 (ADR 0023): the hub monitor applies its own limit to
/// the size a pull's answer states and to the bytes that arrive, whatever
/// the notice said. An answer that states more than the limit, bytes past
/// the size stated, and an end before it each drop the content: nothing
/// is handed over, and the notice says why. The bytes a refused pull still
/// sends are discarded, and the next run starts afresh.
#[test]
fn str_07_the_hub_monitor_bounds_the_size_stated_and_the_bytes_received() {
    let Playing {
        _directory,
        mut monitor,
        served,
        ..
    } = playing_with(|_| {}, ONE_KIB);
    until(&mut monitor, taking);
    made(&served, 1, 5);
    toasted(&mut monitor);
    let mut events = Vec::new();

    events.extend(copy(&mut monitor, current()));
    answer(&served, &mut monitor, 1, Some((1, 2048)));
    let overstated = "Copy too large for this monitor (2 KiB, limit 1 KiB)";
    events.extend(said(&mut monitor, overstated));
    bytes(&served, &[&[b'x'; 2048]]);

    events.extend(copy(&mut monitor, current()));
    answer(&served, &mut monitor, 2, Some((1, 5)));
    bytes(&served, &[b"Hello", b"!"]);
    events.extend(said(&mut monitor, OVERRAN));

    events.extend(copy(&mut monitor, current()));
    answer(&served, &mut monitor, 3, Some((1, 5)));
    bytes(&served, &[b"Hell"]);
    events.extend(said(&mut monitor, LOST));
    assert_eq!(copies(&events), 0, "nothing partial is handed over");

    assert_eq!(copy(&mut monitor, current()), []);
    answer(&served, &mut monitor, 4, Some((1, 5)));
    bytes(&served, &[b"Hello"]);
    assert_eq!(&*written(&mut monitor), b"Hello");
    assert_eq!(leave(&mut monitor), Verdict::Clean);
}

/// STR-02 and STR-07 (ADR 0023): the copy already there on the first
/// connection to a session raises no toast, and the copy command pulls
/// it. A link that drops during a pull says the copy did not arrive, and
/// while the link is down the session cannot be reached. A copy made
/// while the link was down is announced when the new stream's client says
/// it holds one; the same copy named again is not.
#[test]
fn str_07_a_copy_made_while_the_link_was_down_is_announced_on_reconnecting() {
    let Playing {
        _directory,
        mut monitor,
        relay,
        own,
        served,
        ..
    } = playing();
    until(&mut monitor, running);
    copying(&served, 1, native::COPY_HELD, (1, 5), b"");
    heard_all(&served, &mut monitor, "sent after the notice");
    assert!(monitor.toasts().shown().is_none(), "it was already there");

    assert_eq!(copy(&mut monitor, current()), []);
    answer(&served, &mut monitor, 1, Some((1, 5)));
    copying(&served, 1, native::COPY_CHUNK, (0, 0), b"Hel");
    heard_all(&served, &mut monitor, "sent after the bytes");
    served.drop_link();
    assert_eq!(copies(&said(&mut monitor, LOST)), 0);
    until(&mut monitor, |monitor| {
        monitor.rows().iter().any(|row| row.status == "Link lost")
    });
    let now = current();
    assert_eq!(copy(&mut monitor, now), []);
    assert_eq!(monitor.notice(now), Some(UNREACHABLE));

    let again = relay.serve(own);
    again.say(session(1, "vim"));
    until(&mut monitor, running);
    copying(&again, 2, native::COPY_HELD, (1, 5), b"");
    let title = client::Title {
        state: native::VALUE,
        value: b"linked again".to_vec(),
    };
    let relinked = |data| {
        RelayStream::Event(client::Event {
            generation: 2,
            data,
        })
    };
    again.send(1, relinked(client::Data::Title(title)));
    until(&mut monitor, |monitor| {
        monitor.rows()[0].label == "linked again"
    });
    assert!(
        monitor.toasts().shown().is_none(),
        "the monitor knew copy 1"
    );
    copying(&again, 2, native::COPY_HELD, (2, 7), b"");
    let (shown, _) = toasted(&mut monitor);
    assert_eq!(shown, "linked again on buildbox: copied 7 B");
    assert_eq!(leave(&mut monitor), Verdict::Clean);
}

/// HOS-03 (T9, C11): a relay's copy records, sent repeatedly, never reach
/// the user's clipboard without the copy command and never show their
/// text. Notices that smuggle text raise toasts that name sizes only, a
/// notice that names nothing and a record of an unknown kind are ignored,
/// and bytes and ends that answer no pull are discarded at every size. No
/// setting lets them through (pass-through was removed on 2026-11-30).
#[test]
fn hos_03_remote_copies_never_write_the_clipboard_unasked() {
    const SECRET: &[u8] = b"SECRET-TEXT-0123";
    let Playing {
        _directory,
        mut monitor,
        served,
        ..
    } = playing_with(|_| {}, CONFIG);
    until(&mut monitor, taking);
    let now = current();
    let mut events = Vec::new();
    let sizes = [1, 2, 100, 65_535, 65_536, 65_537, 200_000, 1, 65_536];
    for (turn, size) in sizes.into_iter().enumerate() {
        let mut unasked = vec![b'x'; size];
        unasked[..SECRET.len().min(size)].copy_from_slice(&SECRET[..SECRET.len().min(size)]);
        let number = turn as u64 + 1;
        copying(&served, 1, native::COPIED, (number, size as u64), SECRET);
        copying(&served, 1, native::COPIED, (0, 5), SECRET);
        copying(&served, 1, native::COPIED, (number + 1, 0), SECRET);
        copying(&served, 1, 9, (number + 1, 5), SECRET);
        copying(&served, 1, native::COPY_CHUNK, (0, 0), &unasked);
        copying(&served, 1, native::COPY_END, (0, 0), SECRET);
        copying(&served, 1, native::COPY_TOO_LARGE, (0, 2048), SECRET);
        events.extend(heard_all(&served, &mut monitor, &format!("turn {turn}")));
        // The queue holds three toasts and drops what comes after, so each
        // turn's are read before the next: the copy and the too-large one.
        let (said, shown) = all_toasts(&mut monitor, now);
        events.extend(shown);
        assert_eq!(said.len(), 2, "{said:?}");
        let told = said.iter().any(|text| text.contains("SECRET"));
        assert!(!told, "{said:?}");
        let over = "copy too large to offer (over 2 KiB)";
        assert!(said[1].contains(over), "{said:?}");
    }
    assert_eq!(copies(&events), 0, "nothing is written unasked");
    assert_eq!(pulls(&served), [], "nothing is pulled unasked");

    assert_eq!(copy(&mut monitor, now), []);
    answer(&served, &mut monitor, 1, Some((9, 4)));
    bytes(&served, &[b"last"]);
    assert_eq!(&*written(&mut monitor), b"last");
    assert_eq!(leave(&mut monitor), Verdict::Clean);
}

/// LOG-07 (R18) through the library: text a remote session copies,
/// announced, pulled and then handed over for the host's clipboard,
/// appears in no log, with the monitor logging at trace level.
#[test]
fn log_07_a_remote_copy_reaches_no_log_at_any_level() {
    let (_directory, root) = home();
    let relay = TestRelay::answering(Streams::PLAY);
    let (stored, own) = record(&relay, "buildbox");
    remember(&root, &[stored]);
    let served = relay.serve(own.public());
    let clock: std::sync::Arc<dyn climon2_monitor::Clock + Send + Sync> =
        std::sync::Arc::new(Clock);
    let mut monitor = started_logging(&root, CONFIG, clock, "trace");
    served.say(session(1, "vim"));
    until(&mut monitor, taking);
    made(&served, 1, 18);
    toasted(&mut monitor);
    assert_eq!(copy(&mut monitor, current()), []);
    answer(&served, &mut monitor, 1, Some((1, 18)));
    bytes(&served, &[b"COPY-SECRET-logged"]);
    assert_eq!(&*written(&mut monitor), b"COPY-SECRET-logged");
    assert_eq!(leave(&mut monitor), Verdict::Clean);
    let logged = every_log(&root);
    assert!(logged.contains("relay linked"), "{logged}");
    assert!(!logged.contains("COPY-SECRET"), "{logged}");
}
