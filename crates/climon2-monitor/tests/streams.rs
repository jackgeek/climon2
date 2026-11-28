//! #503 (STR-01, STR-02, STR-04, STR-05, LIM-01, LIM-04): the hub
//! monitor drives remote sessions through session streams, through the
//! monitor library's own interface. Relays made here from the link code
//! play a client of each session the monitor opens a stream to; the
//! monitor's registry, view and control logic treat what they deliver as a
//! local client's.
#![cfg(unix)]

mod common;

use climon2_link::{Cause, HubRecord, HubStream, OpenStream, client};
use climon2_monitor::{
    Action, Canvas, Choice, Drive, Event, Monitor, Recovery, SessionAt, System as Clock, Verdict,
};
use common::*;
use std::{
    thread,
    time::{Duration, Instant},
};

/// One round of a consumer: a step, then a painted frame.
fn round(monitor: &mut Monitor) -> Vec<Event> {
    let mut events = monitor.step(&Clock, &Fake);
    monitor.frame(Instant::now(), &Fake);
    events.extend(monitor.painted(&Fake));
    events
}

/// Runs rounds until `done` holds of `monitor`, gathering their events.
fn until(monitor: &mut Monitor, done: impl Fn(&Monitor) -> bool) -> Vec<Event> {
    let deadline = Instant::now() + WAIT;
    let mut events = Vec::new();
    while !done(monitor) {
        assert!(Instant::now() < deadline, "rows {:?}", monitor.rows());
        events.extend(round(monitor));
        thread::sleep(Duration::from_millis(10));
    }
    events
}

/// Whether `monitor` takes input for its selected session: it controls
/// it, restored and ready.
fn taking(monitor: &Monitor) -> bool {
    monitor.taking(&Fake).is_some()
}

/// Whether the selected session's canvas shows its view.
fn shows_view(monitor: &Monitor) -> bool {
    let rows = monitor.rows();
    let session = monitor.session(&rows);
    session.is_some_and(|session| matches!(session.canvas, Canvas::View(_)))
}

/// The streams the monitor opened in `heard`, by number, with what each
/// Open stream asked.
fn opened(heard: &[HubRecord]) -> Vec<(u32, OpenStream)> {
    heard
        .iter()
        .filter_map(|record| match &record.record {
            HubStream::Open(open) => Some((record.stream, open.clone())),
            _ => None,
        })
        .collect()
}

fn requests(heard: &[HubRecord]) -> Vec<client::Request> {
    heard
        .iter()
        .filter_map(|record| match &record.record {
            HubStream::Request(request) => Some(request.clone()),
            _ => None,
        })
        .collect()
}

/// A monitor that remembers one relay that plays its sessions' clients,
/// linked and advertising `id(1)`.
struct Playing {
    /// The monitor's home, which must outlive it.
    _directory: tempfile::TempDir,
    monitor: Monitor,
    relay: TestRelay,
    /// The monitor's key for the relay.
    own: climon2_link::PublicKey,
    served: Served,
    remote: SessionAt,
}

fn playing() -> Playing {
    let (directory, root) = home();
    let relay = TestRelay::answering(Streams::Play);
    let (stored, own) = record(&relay, "buildbox");
    remember(&root, &[stored]);
    let served = relay.serve(own.public());
    let monitor = started(&root);
    served.say(session(1, "vim"));
    let remote = SessionAt::remote(relay.identity.public(), id(1));
    Playing {
        _directory: directory,
        monitor,
        relay,
        own: own.public(),
        served,
        remote,
    }
}

fn running(monitor: &Monitor) -> bool {
    monitor.rows().iter().any(|row| row.status == "Running")
}

/// STR-01, STR-05 and LIM-04 through the library: an advertised session
/// gets one stream, credited the session's whole event queue
/// (`queues.event_bytes`); monitor Open goes out as request 1 with a local
/// monitor's families, and the row shows the title and status its stream
/// delivers. The initial selection acquires it, its restored screen is
/// shown and its input crosses as Requests; every event drained grants its
/// length back as credit. Delete crosses as a Kill, after which the stream
/// is closed and the row dismissed, and the monitor leaves cleanly.
#[test]
fn str_01_a_remote_session_is_listed_acquired_typed_into_and_deleted() {
    let Playing {
        _directory,
        mut monitor,
        served,
        remote,
        ..
    } = playing();
    until(&mut monitor, running);
    let row = monitor.rows().remove(0);
    assert_eq!((row.id, row.label.as_str()), (remote.clone(), TITLE));
    let open = opened(&served.heard());
    assert_eq!(open.len(), 1);
    assert_eq!(open[0].0, 1);
    assert_eq!(open[0].1.session, id(1).bytes());
    assert_eq!(open[0].1.generation, 1);
    assert_eq!(open[0].1.credit, 1_048_576);
    let first = &requests(&served.heard())[0];
    assert_eq!(first.id, 1);
    let client::Arguments::Open(open) = &first.arguments else {
        panic!("{first:?}");
    };
    assert_eq!(open.required, ["daemon-wire-v1", "monitor-v1"]);

    until(&mut monitor, taking);
    assert_eq!(monitor.selected(), Some(&remote));
    assert!(shows_view(&monitor));
    let typed = Action::Drive(Drive::Input(b"ls\r".to_vec()));
    monitor.act(typed, Instant::now(), &Fake);
    served.heard_until(|heard| {
        requests(heard).iter().any(|request| {
            matches!(&request.arguments, client::Arguments::Input(input) if input.bytes == b"ls\r")
        })
    });
    let heard = served.heard();
    let granted: u32 = heard
        .iter()
        .filter_map(|record| match record.record {
            HubStream::Credit(amount) => Some(amount),
            _ => None,
        })
        .sum();
    assert!(granted > 0, "credit is granted back as events are drained");

    let delete = Action::Choose(Choice::Delete(remote.clone()));
    monitor.act(delete, Instant::now(), &Fake);
    let events = until(&mut monitor, |monitor| !monitor.listed(&remote));
    assert!(
        events
            .iter()
            .any(|event| matches!(event, Event::Removed { id, .. } if *id == remote)),
        "{events:?}"
    );
    let heard = served.heard();
    let kill = requests(&heard)
        .into_iter()
        .find(|request| matches!(request.arguments, client::Arguments::Kill(_)));
    assert!(kill.is_some(), "{heard:?}");
    assert!(heard.iter().any(|record| record.record == HubStream::Close));
    assert_eq!(leave(&mut monitor), Verdict::Clean);
}

/// STR-02 and ADV-04 through the library: when the link drops, the stream
/// ends with it and the row is Disconnected; once the relay links again
/// and advertises the session afresh, a new stream, again stream 1 of the
/// new connection, opens in the next generation.
#[test]
fn str_02_a_dropped_link_ends_its_streams_and_a_new_link_opens_new_ones() {
    let Playing {
        _directory,
        mut monitor,
        relay,
        own,
        served,
        ..
    } = playing();
    until(&mut monitor, running);
    served.drop_link();
    until(&mut monitor, |monitor| {
        monitor
            .rows()
            .iter()
            .any(|row| row.status == "Disconnected")
    });
    let again = relay.serve(own);
    again.say(session(1, "vim"));
    until(&mut monitor, running);
    let open = opened(&again.heard());
    assert_eq!(open.len(), 1, "{open:?}");
    assert_eq!((open[0].0, open[0].1.generation), (1, 2));
    assert_eq!(leave(&mut monitor), Verdict::Clean);
}

/// STR-04 through the library: a stream the relay refuses for a cause
/// that never changes, an unsupported revision, is a failed start that is
/// never retried; one refused for any other cause is retried passively.
#[test]
fn str_04_a_refused_stream_is_a_failed_start_retried_as_its_cause_says() {
    for (cause, retried) in [
        (Cause::UnsupportedRevision, false),
        (Cause::LibraryFailed, true),
    ] {
        let (_directory, root) = home();
        let relay = TestRelay::answering(Streams::Refuse(cause));
        let (stored, own) = record(&relay, "buildbox");
        remember(&root, &[stored]);
        let served = relay.serve(own.public());
        let mut monitor = started(&root);
        served.say(session(1, "vim"));
        until_rows(&mut monitor, &["Unavailable|buildbox|vim"]);
        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline {
            round(&mut monitor);
            thread::sleep(Duration::from_millis(20));
        }
        let opened = opened(&served.heard()).len();
        assert_eq!(opened > 1, retried, "{cause:?}: {opened} streams");
        assert_eq!(leave(&mut monitor), Verdict::Clean);
    }
}

/// A relay that never answers Open stream holds neither a start slot nor
/// the monitor's exit: after `deadlines.start_ms` the stream is closed and
/// retried, and a monitor that stops gives up the one waiting.
#[test]
fn an_unanswered_stream_is_given_up_after_the_start_deadline_and_at_exit() {
    let (_directory, root) = home();
    let relay = TestRelay::answering(Streams::Ignore);
    let (stored, own) = record(&relay, "buildbox");
    remember(&root, &[stored]);
    let served = relay.serve(own.public());
    let config = r#"{"monitor": {"limits": {
        "retry": {"initial_ms": 200, "cap_ms": 200},
        "deadlines": {"start_ms": 1500}}}}"#;
    let mut monitor = started_with(&root, config);
    served.say(session(1, "vim"));
    let deadline = Instant::now() + WAIT;
    while opened(&served.heard()).is_empty() {
        assert!(Instant::now() < deadline, "no stream was opened");
        round(&mut monitor);
        thread::sleep(Duration::from_millis(20));
    }
    let opened_at = Instant::now();
    while opened_at.elapsed() < Duration::from_millis(1000) {
        round(&mut monitor);
        thread::sleep(Duration::from_millis(20));
    }
    let early = served.heard();
    assert!(
        !early.iter().any(|record| record.record == HubStream::Close),
        "closed before the deadline: {early:?}"
    );
    let deadline = Instant::now() + WAIT;
    while opened(&served.heard()).len() < 2 {
        assert!(Instant::now() < deadline, "{:?}", served.heard());
        round(&mut monitor);
        thread::sleep(Duration::from_millis(20));
    }
    let heard = served.heard();
    let first_close = heard
        .iter()
        .position(|record| record.stream == 1 && record.record == HubStream::Close);
    assert!(first_close.is_some(), "{heard:?}");
    let started = Instant::now();
    assert_eq!(leave(&mut monitor), Verdict::Clean);
    assert!(started.elapsed() < Duration::from_secs(5));
}

/// A relay that never answers Close stream with Stream ended holds the
/// exit only until `deadlines.shutdown_ms`: then its stream is given up,
/// as an unanswered Open is, and the exit fails naming that session's
/// Leave as unconfirmed, and nothing else (owner decision on #516). The
/// monitor has nothing of the session's to clean up, so it is no
/// fail-stop.
#[test]
fn a_stream_its_relay_never_ends_is_given_up_at_the_shutdown_deadline() {
    let (_directory, root) = home();
    let relay = TestRelay::answering(Streams::Withhold);
    let (stored, own) = record(&relay, "buildbox");
    remember(&root, &[stored]);
    let served = relay.serve(own.public());
    let config = r#"{"monitor": {"limits": {
        "retry": {"initial_ms": 200},
        "deadlines": {"shutdown_ms": 1500}}}}"#;
    let mut monitor = started_with(&root, config);
    served.say(session(1, "vim"));
    until(&mut monitor, running);
    let remote = SessionAt::remote(relay.identity.public(), id(1));
    let started = Instant::now();
    let verdict = leave(&mut monitor);
    let took = started.elapsed();
    let why = format!("monitor shutdown unconfirmed: session {remote}: Leave unconfirmed");
    assert_eq!(verdict, Verdict::Failed(why));
    assert!(took >= Duration::from_millis(1500), "{took:?}");
    assert!(took < Duration::from_millis(2500), "{took:?}");
    let heard = served.heard();
    assert!(heard.iter().any(|record| record.record == HubStream::Close));
}

/// LOSS-05 through the library (L8): when the link drops while the
/// monitor shows a remote session it controls, the row becomes
/// Disconnected and keeps its history read-only under the overlay of a
/// retry while the relay is redialled. Input typed and a Delete's Kill
/// sent as it drops are never replayed: the new stream of the next link
/// hears neither.
#[test]
fn loss_05_a_dropped_link_keeps_history_read_only_and_replays_nothing() {
    let Playing {
        _directory,
        mut monitor,
        relay,
        own,
        served,
        remote,
    } = playing();
    until(&mut monitor, taking);
    served.drop_link();
    let typed = Action::Drive(Drive::Input(b"in the gap\r".to_vec()));
    monitor.act(typed, Instant::now(), &Fake);
    let delete = Action::Choose(Choice::Delete(remote.clone()));
    monitor.act(delete, Instant::now(), &Fake);
    until(&mut monitor, |monitor| {
        let rows = monitor.rows();
        let shown = monitor.session(&rows);
        shown.is_some_and(|session| {
            matches!(
                session.canvas,
                Canvas::Retained(_, Some(Recovery::Retrying(why))) if why == "link lost"
            )
        })
    });
    assert!(monitor.listed(&remote), "the row stays");

    let again = relay.serve(own);
    again.say(session(1, "vim"));
    until(&mut monitor, running);
    let deadline = Instant::now() + Duration::from_secs(1);
    while Instant::now() < deadline {
        round(&mut monitor);
        thread::sleep(Duration::from_millis(20));
    }
    for request in requests(&again.heard()) {
        let replayed = match &request.arguments {
            client::Arguments::Input(input) => input.bytes == b"in the gap\r",
            client::Arguments::Kill(_) => true,
            _ => false,
        };
        assert!(!replayed, "{request:?}");
    }
    assert_eq!(leave(&mut monitor), Verdict::Clean);
}
