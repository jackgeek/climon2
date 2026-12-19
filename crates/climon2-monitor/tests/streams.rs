//! #503 (STR-01, STR-02, STR-04, STR-05, LIM-07, LIM-10): the hub
//! monitor drives remote sessions through session streams, through the
//! monitor library's own interface. Relays made here from the link code
//! play a client of each session the monitor opens a stream to; the
//! monitor's registry, view and control logic treat what they deliver as a
//! local client's.

mod common;

use climon2_core::native;
use climon2_link::{Cause, HubRecord, HubStream, OpenStream, RelayStream, client};
use climon2_monitor::annotations::{Annotated, Change, Color};
use climon2_monitor::{
    Action, Canvas, Choice, Drive, Event, Look, Monitor, Recovery, SessionAt, System as Clock,
    Toasting, Verdict,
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
    let deadline = Instant::now() + GENEROUS;
    let mut events = Vec::new();
    while !done(monitor) {
        assert!(Instant::now() < deadline, "rows {:?}", monitor.rows());
        events.extend(round(monitor));
        thread::sleep(Duration::from_millis(10));
    }
    events
}

/// Types `bytes` into `monitor`'s selected session.
fn types(monitor: &mut Monitor, bytes: &[u8]) {
    let typed = Action::Drive(Drive::Input(bytes.to_vec()));
    monitor.act(typed, Instant::now(), &Fake);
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
    playing_beside(|_| {})
}

/// [`playing`], in a home `prepare` has prepared.
fn playing_beside(prepare: impl FnOnce(&std::path::Path)) -> Playing {
    playing_with(prepare, CONFIG)
}

/// [`playing_beside`], configured as `config` says.
fn playing_with(prepare: impl FnOnce(&std::path::Path), config: &str) -> Playing {
    playing_as(Streams::PLAY, prepare, config)
}

/// [`playing_with`], its relay answering as `streams` says.
fn playing_as(streams: Streams, prepare: impl FnOnce(&std::path::Path), config: &str) -> Playing {
    let (directory, root) = home();
    prepare(&root);
    let relay = TestRelay::answering(streams);
    let (stored, own) = record(&relay, "buildbox");
    remember(&root, &[stored]);
    let served = relay.serve(own.public());
    let monitor = started_with(&root, config);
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

/// Every log under `root`, whole.
fn every_log(root: &std::path::Path) -> String {
    let mut text = String::new();
    let mut folders = vec![root.join("logs")];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).into_iter().flatten() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else {
                text.push_str(&String::from_utf8_lossy(&std::fs::read(path).unwrap()));
            }
        }
    }
    text
}

/// LOG-07 (R18) through the library: text a remote session copies, offered
/// and then sent to the host's clipboard, appears in no log, with the
/// monitor logging at trace level.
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
    copying(&served, native::COPIED, b"COPY-SECRET-logged");
    toasted(&mut monitor);
    let sent = monitor.act(Action::Choose(Choice::Copy), Instant::now(), &Fake);
    assert_eq!(
        sent,
        [Event::Clipboard(b"COPY-SECRET-logged".to_vec().into())]
    );
    assert_eq!(leave(&mut monitor), Verdict::Clean);
    let logged = every_log(&root);
    assert!(logged.contains("relay linked"), "{logged}");
    assert!(!logged.contains("COPY-SECRET"), "{logged}");
}

fn running(monitor: &Monitor) -> bool {
    monitor.rows().iter().any(|row| row.status == "Running")
}

/// STR-01, STR-05 and LIM-10 through the library: an advertised session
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
    types(&mut monitor, b"ls\r");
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

/// STR-01 and COM-04 through the library (#1281): what is typed into a
/// remote session is cut to the lesser of the largest Input its relay says
/// the client accepts and what the hub monitor's own limits allow.
#[test]
fn str_01_typing_is_cut_to_what_both_the_relay_and_the_monitor_allow() {
    let own = format!("{CONFIG}\nmonitor.limits.transfer.chunk_bytes = 4");
    for (streams, config) in [(Streams::Narrow, CONFIG), (Streams::PLAY, &own)] {
        let mut playing = playing_as(streams, |_| {}, config);
        until(&mut playing.monitor, taking);
        types(&mut playing.monitor, b"typed here");
        let heard = playing
            .served
            .heard_until(|heard| inputs(heard).concat().len() >= 10);
        assert_eq!(inputs(&heard), [&b"type"[..], b"d he", b"re"], "{config}");
        assert_eq!(leave(&mut playing.monitor), Verdict::Clean);
    }
}

/// The bytes of each Input in `heard`, in order.
fn inputs(heard: &[HubRecord]) -> Vec<Vec<u8>> {
    let typed = requests(heard)
        .into_iter()
        .filter_map(|request| match request.arguments {
            client::Arguments::Input(input) => Some(input.bytes),
            _ => None,
        });
    typed.collect()
}

/// STR-02 and ADV-04 through the library: when the link drops, the stream
/// ends with it and the row says `Link lost` (#511); once the relay links again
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
        monitor.rows().iter().any(|row| row.status == "Link lost")
    });
    let again = relay.serve(own);
    again.say(session(1, "vim"));
    until(&mut monitor, running);
    let open = opened(&again.heard());
    assert_eq!(open.len(), 1, "{open:?}");
    assert_eq!((open[0].0, open[0].1.generation), (1, 2));
    assert_eq!(leave(&mut monitor), Verdict::Clean);
}

/// An event on stream 1 of `served`, the first generation's client.
fn event(served: &Served, data: client::Data) {
    served.send(
        1,
        RelayStream::Event(client::Event {
            generation: 1,
            data,
        }),
    );
}

/// STR-05 through the library (A): a remote session's status arrives
/// through its own stream, as a local client's does, and a notification
/// is read as a local client's is, changing no row and raising no toast.
/// After a link gap the row takes the status the new client's initial
/// metadata carries, not the one it had before the gap, and nothing from
/// before the gap is announced again.
#[test]
fn str_05_status_arrives_on_the_stream_and_a_reconnect_takes_the_current_one() {
    let Playing {
        _directory,
        mut monitor,
        relay,
        own,
        served,
        ..
    } = playing();
    until(&mut monitor, running);
    let attention = client::Status {
        state: native::NEEDS_ATTENTION,
        episode_present: 1,
        episode_id: 7,
        changed_at: *b"2026-11-28T10:05:00.000Z",
    };
    event(&served, client::Data::Status(attention));
    let needs = |monitor: &Monitor| {
        monitor
            .rows()
            .iter()
            .any(|row| row.status == "Needs attention")
    };
    until(&mut monitor, needs);
    let text = |kind: u32, value: &str| client::OptionalText {
        present: kind,
        value: value.to_owned(),
    };
    event(
        &served,
        client::Data::Notification(client::Notification {
            source: 2,
            episode_present: 1,
            episode_id: 7,
            source_id: text(1, "src"),
            title: text(1, "Build done"),
            body: text(0, ""),
        }),
    );
    settle(&mut monitor);
    assert!(needs(&monitor), "{:?}", monitor.rows());
    let toasted_before = monitor.toasts().shown().map(|toast| toast.label.clone());

    served.drop_link();
    until(&mut monitor, |monitor| {
        monitor.rows().iter().any(|row| row.status == "Link lost")
    });
    let again = relay.serve(own);
    again.say(session(1, "vim"));
    until(&mut monitor, running);
    settle(&mut monitor);
    assert!(!needs(&monitor), "{:?}", monitor.rows());
    let toasted_after = monitor.toasts().shown().map(|toast| toast.label.clone());
    assert!(
        toasted_after.is_none() || toasted_after == toasted_before,
        "{toasted_before:?} then {toasted_after:?}"
    );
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
        if retried {
            until(&mut monitor, |_| opened(&served.heard()).len() > 1);
        } else {
            settle(&mut monitor);
            let opened = opened(&served.heard()).len();
            assert_eq!(opened, 1, "{cause:?}");
        }
        assert_eq!(leave(&mut monitor), Verdict::Clean);
    }
}

/// LIM-09 through the library (LM7): a stream the relay refuses as out of
/// resources leaves the row `Awaiting resources`, saying why, and is
/// opened again at the monitor's admission rate (`retry.admission_ms`),
/// not after a passive retry's backoff, which is an hour here.
#[test]
fn lim_09_a_relay_out_of_resources_is_awaited_at_the_admission_rate() {
    let (_directory, root) = home();
    let relay = TestRelay::answering(Streams::Refuse(Cause::OutOfResources));
    let (stored, own) = record(&relay, "buildbox");
    remember(&root, &[stored]);
    let served = relay.serve(own.public());
    let config =
        "monitor.limits.retry = { initial_ms = 3600000, cap_ms = 3600000, admission_ms = 200 }";
    let mut monitor = started_with(&root, config);
    let since = Instant::now();
    served.say(session(1, "vim"));
    until_rows(&mut monitor, &["Awaiting resources|buildbox|vim"]);
    until(&mut monitor, |monitor| {
        let rows = monitor.rows();
        assert!(
            !rows.iter().any(|row| row.status == "Unavailable"),
            "{rows:?}"
        );
        opened(&served.heard()).len() >= 4
    });
    // Counted from before the first of the four streams, so however slow
    // the machine is, three admission waits have passed.
    let took = since.elapsed();
    assert!(took >= Duration::from_millis(600), "{took:?}");
    assert_eq!(leave(&mut monitor), Verdict::Clean);
}

/// What the monitor holds outside admission (its parser), one link (a read
/// and its largest record) and one stream (its queues and one frame) with
/// `queues.event_bytes` of 16 MiB, as LIM-07 counts them.
const PARSER: u64 = 2_097_152;
const LINK: u64 = 16_384 + 1_048_576;
const STREAM: u64 = 262_144 + 16_777_216 + 1_048_576;
/// One Session record of a 1,000-byte command with no arguments in
/// `/home/sam` from release 9.9.9, tag included, as the Session page lays
/// it out: tag, ID, encoding, command, argument count, working directory,
/// depth, creation time and release.
const LISTING: u64 = 1 + 16 + 4 + (4 + 1000) + 4 + (4 + 9) + 4 + 24 + (4 + 5);

/// The rows' statuses once both remote sessions have settled, with
/// `total_bytes` as the memory total.
fn settled(total_bytes: u64) -> Vec<String> {
    let (_directory, root) = home();
    let relay = TestRelay::answering(Streams::PLAY);
    let (stored, own) = record(&relay, "buildbox");
    remember(&root, &[stored]);
    let served = relay.serve(own.public());
    let config = format!(
        "[monitor.limits]
queues.event_bytes = 16_777_216
resources.release_bytes = 1_048_576
retry.admission_ms = 100

[monitor.limits.memory]
total_bytes = {total_bytes}
client_bytes = 36_200_000
history_bytes_total = 16_777_216
history_bytes_per_session = 16_777_216
"
    );
    let mut monitor = started_with(&root, &config);
    served.say(session(1, &"a".repeat(1000)));
    served.say(session(2, &"b".repeat(1000)));
    let statuses = |monitor: &Monitor| -> Vec<String> {
        let mut statuses: Vec<_> = monitor
            .rows()
            .iter()
            .map(|row| row.status.clone())
            .collect();
        statuses.sort();
        statuses
    };
    let settled = |statuses: &[String]| {
        statuses.len() == 2
            && statuses
                .iter()
                .all(|status| status == "Running" || status == "Awaiting resources")
    };
    until(&mut monitor, |monitor| settled(&statuses(monitor)));
    let settled = statuses(&monitor);
    assert_eq!(leave(&mut monitor), Verdict::Clean);
    settled
}

/// ADV-06 through the library (LM3): each advertised session's listing
/// data counts against the monitor's memory total. With room for the
/// parser, the link, two streams and both sessions' listings, both run;
/// with a byte less, the second waits as `Awaiting resources`.
///
/// LIM-07 (Monitor): remote sessions count in the one memory total.
#[test]
fn adv_06_advertised_listings_count_in_the_memory_total() {
    let exact = PARSER + LINK + 2 * STREAM + 2 * LISTING;
    assert_eq!(settled(exact), ["Running", "Running"]);
    assert_eq!(settled(exact - 1), ["Awaiting resources", "Running"]);
}

/// LIM-11 through the library (L4): a stream the relay ends as fallen
/// behind, its client's Leave confirmed and a passive retry in its run
/// report, is retried as a local client's passive end is: the monitor opens
/// a new stream for the session in the next generation and the row runs
/// again.
#[test]
fn lim_11_a_stream_fallen_behind_is_reopened_by_the_passive_retry() {
    let Playing {
        _directory,
        mut monitor,
        relay: _relay,
        served,
        ..
    } = playing();
    until(&mut monitor, running);
    let first = opened(&served.heard());
    assert_eq!(first.len(), 1);
    let generation = first[0].1.generation;
    served.send(
        first[0].0,
        climon2_link::RelayStream::Ended(climon2_link::StreamEnded {
            reason: climon2_link::EndReason::FellBehind,
            workers_cleanup: climon2_core::native::CLEANUP_COMPLETE,
            generation,
            client_outcome: climon2_core::native::CLIENT_STOPPED,
            retry: climon2_core::native::RETRY_PASSIVE,
            leave: climon2_core::native::LEAVE_CONFIRMED,
            attachment_detached: 1,
            connection_closed: 1,
            error: no_error(),
        }),
    );
    let heard = served.heard_until(|heard| opened(heard).len() >= 2);
    let again = opened(&heard);
    assert_eq!(again[1].1.generation, generation + 1, "{again:?}");
    until(&mut monitor, running);
    assert_eq!(leave(&mut monitor), Verdict::Clean);
}

/// A monitor with `limits` that remembers one relay, which answers no Open
/// stream and advertises `id(1)`, once it has opened a stream to it.
fn unanswered(limits: &str) -> Playing {
    let config = format!("[monitor.limits]\n{limits}");
    let mut playing = playing_as(Streams::Ignore, |_| {}, &config);
    until(&mut playing.monitor, |_| {
        !opened(&playing.served.heard()).is_empty()
    });
    playing
}

/// Where `heard` holds `stream`'s Close, if it does.
fn closed(heard: &[HubRecord], stream: u32) -> Option<usize> {
    let close = HubRecord {
        stream,
        record: HubStream::Close,
    };
    heard.iter().position(|record| *record == close)
}

/// A relay that has not answered Open stream keeps the stream while
/// `deadlines.start_ms`, an hour here, has not passed, and does not hold
/// the monitor's exit: a monitor that stops gives up the stream waiting.
///
/// Nothing here races a timer (#1236). The supervisor looks for late
/// streams each round before it opens any, and a link carries its records
/// in order, so a second session's Open stream shows that the supervisor
/// looked at the first stream and kept it. The moment of the deadline is
/// `an_unanswered_start_is_given_up_at_its_deadline_and_not_before`'s
/// (`src/supervisor.rs`).
#[test]
fn an_unanswered_stream_is_kept_before_its_start_deadline_and_given_up_at_exit() {
    // An exit that waits for the stream lasts five minutes, then fails.
    let Playing {
        _directory,
        mut monitor,
        served,
        ..
    } = unanswered("deadlines = { start_ms = 3600000, shutdown_ms = 300000 }");
    served.say(session(2, "top"));
    until(&mut monitor, |_| opened(&served.heard()).len() >= 2);
    let heard = served.heard();
    assert_eq!(closed(&heard, 1), None, "closed early: {heard:?}");
    assert_eq!(leave(&mut monitor), Verdict::Clean);
}

/// A relay that never answers Open stream does not hold a start slot: after
/// `deadlines.start_ms` the stream is closed, and the session is retried on
/// a new one.
#[test]
fn an_unanswered_stream_is_closed_and_retried_after_its_start_deadline() {
    let Playing {
        _directory,
        mut monitor,
        served,
        ..
    } = unanswered("deadlines.start_ms = 50\nretry = { initial_ms = 50, cap_ms = 50 }");
    until(&mut monitor, |_| opened(&served.heard()).len() >= 2);
    let heard = served.heard();
    let again = heard.iter().position(|record| record.stream == 2);
    let close = closed(&heard, 1);
    assert!(close.is_some() && close < again, "{heard:?}");
    let streams = opened(&heard);
    assert_eq!(streams[1].1.session, streams[0].1.session);
    assert_eq!(leave(&mut monitor), Verdict::Clean);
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
    let config = "[monitor.limits]
retry.initial_ms = 200
deadlines.shutdown_ms = 1500
";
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
    let heard = served.heard();
    assert!(heard.iter().any(|record| record.record == HubStream::Close));
}

/// LOSS-05 through the library (L8): when the link drops while the
/// monitor shows a remote session it controls, the row says `Link lost`
/// (#511) and keeps its history read-only under the overlay of a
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
                Canvas::Retained(_, Some(Recovery::Retrying(why))) if why == "buildbox: link lost"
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

/// Whether `heard` holds a take-control request.
fn takes_control(heard: &[HubRecord]) -> bool {
    requests(heard)
        .iter()
        .any(|request| matches!(request.arguments, client::Arguments::TakeControl(_)))
}

/// Whether the selected session shows the take control screen.
fn shows_take_control_screen(monitor: &Monitor) -> bool {
    let rows = monitor.rows();
    let session = monitor.session(&rows);
    session.is_some_and(|session| matches!(session.canvas, Canvas::TakeControlScreen(_)))
}

/// Whether the selected session is Disconnected, its history shown while
/// its relay is redialled.
fn redialled(monitor: &Monitor) -> bool {
    let rows = monitor.rows();
    let session = monitor.session(&rows);
    session.is_some_and(|session| {
        matches!(
            session.canvas,
            Canvas::Retained(_, Some(Recovery::Retrying(_)))
        )
    })
}

/// Rounds for a second more, so anything the monitor was going to do by
/// itself has been done.
fn settle(monitor: &mut Monitor) {
    let deadline = Instant::now() + Duration::from_secs(1);
    while Instant::now() < deadline {
        round(monitor);
        thread::sleep(Duration::from_millis(20));
    }
}

/// LOSS-06 through the library (L9): when the link drops while the
/// monitor controls its selected remote session, and the relay, linked
/// again, found the session with no controller, the monitor takes control
/// of it again by itself, once its new client is open.
#[test]
fn loss_06_control_held_at_the_drop_is_taken_back_after_the_reconnect() {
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
    until(&mut monitor, redialled);
    let again = relay.serve(own);
    again.say(session(1, "vim"));
    until(&mut monitor, taking);
    assert_eq!(monitor.selected(), Some(&remote));
    assert!(shows_view(&monitor));
    assert!(takes_control(&again.heard()));
    assert_eq!(leave(&mut monitor), Verdict::Clean);
}

/// After the reconnect, recovery is passive: the selected session shows
/// the take control screen, and nothing on the new link takes control.
fn passive(monitor: &mut Monitor, again: &Served) {
    until(monitor, running);
    settle(monitor);
    assert!(!taking(monitor));
    assert!(shows_take_control_screen(monitor));
    assert!(!takes_control(&again.heard()), "{:?}", again.heard());
}

/// LOSS-06 through the library: a session whose control was revoked
/// before the link dropped is not taken back.
#[test]
fn loss_06_a_session_not_controlled_at_the_drop_recovers_passively() {
    let Playing {
        _directory,
        mut monitor,
        relay,
        own,
        served,
        ..
    } = playing();
    until(&mut monitor, taking);
    let revoked = client::Revoked {
        period: 1,
        restoration_id: 1,
        reason: climon2_core::native::TAKEOVER,
    };
    let event = client::Event {
        generation: 1,
        data: client::Data::Revoked(revoked),
    };
    served.send(1, climon2_link::RelayStream::Event(event));
    until(&mut monitor, shows_take_control_screen);
    served.drop_link();
    until(&mut monitor, redialled);
    let again = relay.serve(own);
    again.say(session(1, "vim"));
    passive(&mut monitor, &again);
    assert_eq!(leave(&mut monitor), Verdict::Clean);
}

/// LOSS-06 through the library: a session the relay, linked again, found
/// with a controller, as when a local client took control during the gap,
/// is not taken back.
#[test]
fn loss_06_a_session_controlled_since_the_drop_recovers_passively() {
    let Playing {
        _directory,
        mut monitor,
        mut relay,
        own,
        served,
        ..
    } = playing();
    until(&mut monitor, taking);
    served.drop_link();
    until(&mut monitor, redialled);
    relay.answer(Streams::Play { controlled: true });
    let again = relay.serve(own);
    again.say(session(1, "vim"));
    passive(&mut monitor, &again);
    assert_eq!(leave(&mut monitor), Verdict::Clean);
}

/// LOSS-06 through the library: when another row is selected at the
/// drop, or the selection moves away and back during the gap, the
/// session is not taken back. The selection moves as soon as the row says
/// its link is lost, which can be before the session's client has ended
/// (#737). The other row is a local session whose daemon cannot be judged,
/// which Enter selects without acquiring.
#[test]
fn loss_06_a_selection_change_leaves_recovery_passive() {
    for away_and_back in [false, true] {
        let Playing {
            _directory,
            mut monitor,
            relay,
            own,
            served,
            remote,
        } = playing_beside(|root| uncertain(root, &id(2), "top"));
        until(&mut monitor, taking);
        assert_eq!(monitor.selected(), Some(&remote));
        let local = SessionAt::local(id(2));
        let select = |id: &SessionAt| Action::Choose(Choice::Select(id.clone()));
        if !away_and_back {
            monitor.act(select(&local), Instant::now(), &Fake);
        }
        served.drop_link();
        until(&mut monitor, |monitor| !running(monitor));
        if away_and_back {
            monitor.act(select(&local), Instant::now(), &Fake);
            monitor.act(select(&remote), Instant::now(), &Fake);
        }
        let again = relay.serve(own);
        again.say(session(1, "vim"));
        until(&mut monitor, running);
        settle(&mut monitor);
        assert!(!taking(&monitor), "{away_and_back}");
        assert!(!takes_control(&again.heard()), "{:?}", again.heard());
        assert_eq!(shows_take_control_screen(&monitor), away_and_back);
        assert_eq!(leave(&mut monitor), Verdict::Clean, "{away_and_back}");
    }
}

/// A Clipboard event on `generation` 1 for the stream 1 of `served`.
fn copying(served: &Served, kind: u32, bytes: &[u8]) {
    let data = client::Data::Clipboard(client::Clipboard {
        kind,
        bytes: bytes.to_vec(),
    });
    served.send(
        1,
        RelayStream::Event(client::Event {
            generation: 1,
            data,
        }),
    );
}

/// The shown toast's label and hint, once there is one.
fn toasted(monitor: &mut Monitor) -> (String, Option<String>) {
    let mut events = Vec::new();
    until(monitor, |monitor| monitor.toasts().shown().is_some());
    events.extend(round(monitor));
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, Event::Clipboard(_)))
    );
    let shown = monitor.toasts().shown().unwrap();
    (shown.label.clone(), shown.detail.clone())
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

/// STR-02 (C11) and STR-08 (AN1): a hub monitor asks for `clipboard-v1`
/// and `annotations-v1` over a link, as it does for a local session, so the
/// relay's client reports copies and annotations.
#[test]
fn str_02_the_monitor_open_asks_for_the_clipboard_and_annotations_families() {
    let Playing {
        _directory,
        mut monitor,
        served,
        ..
    } = playing();
    until(&mut monitor, running);
    let first = &requests(&served.heard())[0];
    let client::Arguments::Open(open) = &first.arguments else {
        panic!("{first:?}");
    };
    assert_eq!(
        open.optional,
        [
            "title-v1",
            "status-v1",
            "notification-v1",
            "progress-v1",
            "focus-v1",
            "clipboard-v1",
            "annotations-v1"
        ]
    );
    assert_eq!(leave(&mut monitor), Verdict::Clean);
}

/// ANN-06 (Library, #1203): saves still unanswered when their connection is
/// lost are told so, for an editor that waits for an answer: one whose
/// values came back was stored, and any other failed.
#[test]
fn ann_06_a_lost_connection_answers_the_saves_it_leaves() {
    let Playing {
        _directory,
        mut monitor,
        served,
        remote,
        ..
    } = playing_as(Streams::Annotating, |_| {}, CONFIG);
    until(&mut monitor, taking);
    let clock = Manual::new();
    let paint = |color| Change::new(None, Some(Some(color)), None).unwrap();
    for color in [Color::Red, Color::Green] {
        let save = Action::Annotate(remote.clone(), paint(color));
        monitor.act(save, climon2_monitor::Clock::now(&clock), &Fake);
    }
    let unset = client::AnnotationText {
        present: 0,
        value: Vec::new(),
    };
    let red = client::Annotations {
        color: Color::Red.number(),
        name: unset.clone(),
        note: unset,
    };
    event(&served, client::Data::Annotations(red));
    until(&mut monitor, |monitor| {
        monitor.rows()[0].annotations.color == Some(Color::Red)
    });
    served.drop_link();
    let events = until(&mut monitor, |monitor| !shows_view(monitor));
    let saved: Vec<_> = events
        .into_iter()
        .filter_map(|event| match event {
            Event::Annotations(id, annotated) => Some((id, annotated)),
            _ => None,
        })
        .collect();
    let lost = "the connection was lost".to_owned();
    let answered = [(Color::Red, Ok(())), (Color::Green, Err(lost))].map(|(color, result)| {
        let change = paint(color);
        (remote.clone(), Annotated::Saved { change, result })
    });
    assert_eq!(saved, answered);
    assert_eq!(leave(&mut monitor), Verdict::Clean);
}

/// STR-07 (C11, #476 item 5): a copy made in a remote session arrives as
/// an ordinary session-stream record and raises a toast that names the
/// session, its machine and the size, never the text. The hub monitor
/// applies its own 65,536-byte bound: the largest copy is offered and one
/// byte more is too large, with the previous copy kept. Nothing is sent to
/// the user's clipboard until the copy command (#851), which then sends
/// the copy exactly.
#[test]
fn str_07_a_remote_copy_is_offered_within_the_hub_monitors_bound() {
    let cases: [(&[u8], &str, bool); 4] = [
        (b"Hello", "remote-title on buildbox: copied 5 B", true),
        (
            &[b'x'; 65_536],
            "remote-title on buildbox: copied 64 KiB",
            true,
        ),
        (
            &[b'x'; 65_537],
            "remote-title on buildbox: copy too large to offer (over 64 KiB)",
            false,
        ),
        (&[0, 255, 7], "remote-title on buildbox: copied 3 B", true),
    ];
    for (bytes, label, held) in cases {
        let Playing {
            _directory,
            mut monitor,
            served,
            ..
        } = playing();
        until(&mut monitor, taking);
        copying(&served, native::COPIED, bytes);
        let (shown, hint) = toasted(&mut monitor);
        assert_eq!(shown, label);
        assert_eq!(hint, None, "the copy key is the consumer's to name");
        let copy = Action::Choose(Choice::Copy);
        let sent = monitor.act(copy, Instant::now(), &Fake);
        let expected: Vec<Event> = if held {
            vec![Event::Clipboard(bytes.into())]
        } else {
            Vec::new()
        };
        assert_eq!(sent, expected);
        assert_eq!(leave(&mut monitor), Verdict::Clean);
    }
}

/// STR-07: a too-large copy keeps the session's previous copy, which
/// prefix+c still sends.
#[test]
fn str_07_a_too_large_remote_copy_keeps_the_previous_one() {
    let Playing {
        _directory,
        mut monitor,
        served,
        ..
    } = playing();
    until(&mut monitor, taking);
    copying(&served, native::COPIED, b"first");
    toasted(&mut monitor);
    copying(&served, native::COPIED, &[b'x'; 65_537]);
    heard_all(&served, &mut monitor, "sent after the copies");
    let sent = monitor.act(Action::Choose(Choice::Copy), Instant::now(), &Fake);
    assert_eq!(sent, [Event::Clipboard(b"first"[..].into())]);
    assert_eq!(leave(&mut monitor), Verdict::Clean);
}

/// STR-07: a copy made while the link is down is lost: the relay cannot
/// send it, the new link's stream is a new client that reports none, and
/// prefix+c has nothing to send.
#[test]
fn str_07_a_copy_during_a_link_gap_is_lost() {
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
        monitor.rows().iter().any(|row| row.status == "Link lost")
    });
    let again = relay.serve(own);
    again.say(session(1, "vim"));
    until(&mut monitor, running);
    for _ in 0..20 {
        round(&mut monitor);
        thread::sleep(Duration::from_millis(10));
    }
    assert!(monitor.toasts().shown().is_none());
    let sent = monitor.act(Action::Choose(Choice::Copy), Instant::now(), &Fake);
    assert_eq!(sent, []);
    assert_eq!(leave(&mut monitor), Verdict::Clean);
}

/// HOS-03 (T9, C11): copy records sent repeatedly and at every size, an
/// empty one and unknown kinds among them, never reach the user's
/// clipboard without prefix+c and never show their text in a toast. No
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
    let now = Instant::now();
    let mut events = Vec::new();
    let mut sizes = vec![1, 2, 100, 65_535, 65_536, 65_537, 200_000];
    sizes.extend([1, 65_536]);
    for (turn, size) in sizes.into_iter().enumerate() {
        let mut bytes = vec![b'x'; size];
        bytes[..SECRET.len().min(size)].copy_from_slice(&SECRET[..SECRET.len().min(size)]);
        copying(&served, native::COPIED, &bytes);
        copying(&served, native::COPIED, b"");
        copying(&served, 3, SECRET);
        copying(&served, native::COPY_TOO_LARGE, SECRET);
        events.extend(heard_all(&served, &mut monitor, &format!("turn {turn}")));
        // The queue holds three toasts and drops what comes after, so each
        // turn's are read before the next: the copy and the too-large one.
        let (said, shown) = all_toasts(&mut monitor, now);
        events.extend(shown);
        assert_eq!(said.len(), 2, "{said:?}");
        let told = said.iter().any(|text| text.contains("SECRET"));
        assert!(!told, "{said:?}");
    }
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, Event::Clipboard(_))),
        "nothing is written unasked"
    );
    let sent = monitor.act(Action::Choose(Choice::Copy), now, &Fake);
    assert!(matches!(&sent[..], [Event::Clipboard(_)]), "{sent:?}");
    assert_eq!(leave(&mut monitor), Verdict::Clean);
}
