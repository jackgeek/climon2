//! One relay's session streams as its link thread and the client
//! supervisor see them (#503): what goes out on the link, what the
//! supervisor is told and what each drain gives. Expected records come
//! from the protocol's record pages.
use super::*;
use climon2_link::{
    EndReason, RequestRefused, StreamOpened,
    client::{Barrier, Data, Display, Error},
};
use std::{sync::mpsc, time::Duration};

/// What a stream's owner said, as the supervisor would hear it.
#[derive(Debug, PartialEq, Eq)]
enum Heard {
    Published,
    Stopped(Result<(), (String, Retry)>, Result<(), String>),
    Done,
}

struct Told {
    heard: mpsc::Receiver<(Heard, Option<Remote>)>,
    tell: Tell,
}

fn told() -> Told {
    let (send, heard) = mpsc::channel();
    let send = Mutex::new(send);
    let tell: Tell = Arc::new(move |said| {
        let heard = match said {
            Said::Published(remote) => (Heard::Published, Some(remote)),
            Said::Stopped(ran, workers) => (Heard::Stopped(ran, workers), None),
            Said::Done => (Heard::Done, None),
        };
        send.lock().unwrap().send(heard).unwrap();
    });
    Told { heard, tell }
}

impl Told {
    fn next(&self) -> Heard {
        self.heard.try_recv().expect("something was said").0
    }

    fn published(&self) -> Remote {
        let (heard, remote) = self.heard.try_recv().expect("published");
        assert_eq!(heard, Heard::Published);
        remote.unwrap()
    }

    fn quiet(&self) -> bool {
        self.heard.try_recv().is_err()
    }
}

/// What the supervisor's reader makes of a record, here: its tag.
fn tags(_: &SessionId, record: &native::Record) -> Vec<ClientEvent> {
    vec![ClientEvent::Unavailable(record.tag.to_string())]
}

const SESSION: [u8; 16] = [9; 16];

fn opening(told: &Told, kill_only: bool) -> Opening {
    Opening {
        session: SESSION,
        generation: 3,
        credit: 4096,
        kill_only,
        read: tags,
        tell: Arc::clone(&told.tell),
    }
}

fn relayed() -> Arc<Relayed> {
    Arc::new(Relayed::new().unwrap())
}

fn id() -> SessionId {
    SessionId::from_bytes(SESSION)
}

fn display(bytes: &[u8]) -> Event {
    Event {
        generation: 3,
        data: Data::Display(Display {
            authority: Barrier {
                period: 1,
                restoration_id: 1,
            },
            bytes: bytes.to_vec(),
        }),
    }
}

fn no_error() -> Error {
    Error {
        origin: 0,
        code: String::new(),
        message: String::new(),
    }
}

fn ended(retry: u32, cleanup: u32) -> StreamEnded {
    StreamEnded {
        reason: EndReason::ClientEnded,
        workers_cleanup: cleanup,
        generation: 3,
        client_outcome: native::CLIENT_FAILED,
        retry,
        leave: native::LEAVE_CONFIRMED,
        attachment_detached: 1,
        connection_closed: 1,
        error: Error {
            origin: native::ORIGIN_DAEMON,
            code: "io_error".into(),
            message: "reset".into(),
        },
    }
}

fn record(stream: u32, record: HubStream) -> HubRecord {
    HubRecord { stream, record }
}

fn opened() -> RelayStream {
    RelayStream::Opened(StreamOpened {
        capabilities: vec!["status-v1".into()],
    })
}

const NOT_CONNECTED: &str = "the session's client is not connected";

/// Whether the relay's notifier is raised now.
fn raised(relayed: &Relayed) -> bool {
    let descriptor = relayed.notifier.descriptor();
    // SAFETY: the notifier outlives the wait.
    let mut table = [unsafe { climon2_platform::notifier::watch_raised(descriptor) }];
    climon2_platform::waiting::wait(&mut table, Duration::ZERO).unwrap() > 0
}

/// STR-02: no stream opens while the relay is not linked; once it is,
/// streams number from 1 on each connection, Open stream carries the
/// session, the generation and the first credit, and Stream opened
/// publishes the client and sends monitor Open as request 1, with the
/// families a local monitor asks for, or a Kill-only client's Kill.
#[test]
fn str_02_streams_open_on_a_link_and_number_from_one_on_each_connection() {
    let relayed = relayed();
    let relay = PublicKey::from_bytes([1; 32]);
    let relays = Relays::new(BTreeMap::from([(relay, Arc::clone(&relayed))]));
    let told = told();
    let unknown = PublicKey::from_bytes([2; 32]);
    let unlinked = Some(UNLINKED.to_owned());
    assert_eq!(relays.open(&unknown, opening(&told, false)).err(), unlinked);
    assert_eq!(relays.open(&relay, opening(&told, false)).err(), unlinked);
    let first = relayed.linked();
    relays.open(&relay, opening(&told, false)).unwrap();
    relays.open(&relay, opening(&told, true)).unwrap();
    let open = |number| {
        record(
            number,
            HubStream::Open(OpenStream {
                session: SESSION,
                generation: 3,
                credit: 4096,
            }),
        )
    };
    assert_eq!(relayed.outgoing(), [open(1), open(2)]);
    relayed.heard(first, 1, opened());
    let remote = told.published();
    relayed.heard(first, 2, opened());
    told.published();
    let monitor_open = client::Request {
        id: OPEN_ID,
        arguments: Arguments::Open(client::Open {
            mode: native::MONITOR,
            geometry: client::Geometry {
                columns: 0,
                rows: 0,
            },
            required: vec!["daemon-wire-v1".into(), "monitor-v1".into()],
            optional: [
                "title-v1",
                "status-v1",
                "notification-v1",
                "progress-v1",
                "focus-v1",
            ]
            .map(String::from)
            .to_vec(),
        }),
    };
    let kill = client::Request {
        id: KILL_ID,
        arguments: Arguments::Kill(Vec::new()),
    };
    assert_eq!(
        relayed.outgoing(),
        [
            record(1, HubStream::Request(monitor_open)),
            record(2, HubStream::Request(kill)),
        ]
    );
    assert_eq!(remote.notification(), Ok(relayed.notifier.descriptor()));

    relayed.lost(first);
    let second = relayed.linked();
    assert_ne!(first, second);
    relays.open(&relay, opening(&told, false)).unwrap();
    assert_eq!(relayed.outgoing(), [open(1)]);
    assert_eq!(
        remote.submit(5, &Request::Acquire),
        Err(NOT_CONNECTED.into())
    );
}

/// STR-04: a refused stream is a create that failed, with its cause and
/// the relay's words, retried passively unless its revision is not
/// supported; then its owner is done. A record on a stream nobody opened
/// is ignored.
#[test]
fn str_04_a_refused_stream_is_a_failed_start() {
    let cases = [
        (
            Cause::NotAdvertised,
            "",
            "the relay does not advertise the session",
            Retry::Passive,
        ),
        (
            Cause::VersionMissing,
            "gone",
            "the session's release is not installed on the relay: gone",
            Retry::Passive,
        ),
        (
            Cause::LibraryFailed,
            "bad",
            "the relay cannot load the session's client library: bad",
            Retry::Passive,
        ),
        (
            Cause::UnsupportedRevision,
            "",
            "the relay does not support its client interface",
            Retry::Permanent,
        ),
        (
            Cause::OutOfResources,
            "",
            "relay out of resources",
            Retry::Passive,
        ),
        (
            Cause::ClientFailed,
            "no room",
            "the relay cannot start the session's client: no room",
            Retry::Passive,
        ),
    ];
    for (cause, message, why, retry) in cases {
        let relayed = relayed();
        let connection = relayed.linked();
        let told = told();
        relayed.open(opening(&told, false)).unwrap();
        relayed.heard(connection, 9, opened());
        assert!(told.quiet());
        let refused = StreamRefused {
            cause,
            error: Error {
                message: message.into(),
                ..no_error()
            },
        };
        relayed.heard(connection, 1, RelayStream::Refused(refused));
        let stopped = Heard::Stopped(Err((why.into(), retry)), Ok(()));
        assert_eq!(told.next(), stopped);
        assert_eq!(told.next(), Heard::Done);
        assert!(relayed.state().streams.is_empty());
    }
}

/// LIM-04 (#412, item 10): each Event drained is read as its record and
/// grants back the credit it used, its record's length; a request the
/// relay refused is answered refused, and monitor Open's makes the client
/// unavailable. The notifier is raised while anything waits and cleared
/// once nothing does.
#[test]
fn lim_04_each_event_drained_grants_its_credit_back() {
    let relayed = relayed();
    let connection = relayed.linked();
    let told = told();
    relayed.open(opening(&told, false)).unwrap();
    relayed.heard(connection, 1, opened());
    let remote = told.published();
    relayed.outgoing();
    assert!(matches!(remote.drain(&id()), Drain::Stop(Stop::Empty)));
    assert!(!raised(&relayed));
    relayed.heard(connection, 1, RelayStream::Event(display(b"hi")));
    let refused = |id| {
        RelayStream::RequestRefused(RequestRefused {
            request_id: id,
            code: native::FULL,
            error: Error {
                code: "full".into(),
                message: "queue full".into(),
                ..no_error()
            },
        })
    };
    relayed.heard(connection, 1, refused(7));
    relayed.heard(connection, 1, refused(OPEN_ID));
    assert!(raised(&relayed));
    let Drain::Events(events) = remote.drain(&id()) else {
        panic!("an event");
    };
    let display_tag = native::DISPLAY.to_string();
    assert_eq!(events, [ClientEvent::Unavailable(display_tag)]);
    assert_eq!(relayed.outgoing(), [record(1, HubStream::Credit(31))]);
    let Drain::Events(events) = remote.drain(&id()) else {
        panic!("a refusal");
    };
    let rejected = crate::registry::Answer {
        verdict: crate::registry::Verdict::Rejected("full: queue full".into()),
        ended: None,
    };
    assert_eq!(events, [ClientEvent::Answer(7, rejected)]);
    assert!(raised(&relayed), "one more waits");
    let Drain::Events(events) = remote.drain(&id()) else {
        panic!("a refusal");
    };
    let unavailable = ClientEvent::Unavailable("full: queue full".into());
    assert_eq!(events, [unavailable]);
    assert!(relayed.outgoing().is_empty(), "a refusal used no credit");
    assert!(!raised(&relayed));
}

/// STR-02 and STR-01: requests and Kills go out on the stream; shutdown
/// sends Close stream once, after which nothing more is sent and no
/// credit is granted. Stream ended is the client's run report, read as a
/// local client's terminal evidence is, and its workers' cleanup; then
/// the drain is empty and releasing forgets the stream.
#[test]
fn str_02_close_stream_then_stream_ended_is_the_run_report() {
    let relayed = relayed();
    let connection = relayed.linked();
    let told = told();
    relayed.open(opening(&told, false)).unwrap();
    relayed.heard(connection, 1, opened());
    let remote = told.published();
    relayed.outgoing();
    remote.submit(5, &Request::Acquire).unwrap();
    remote.kill(6).unwrap();
    let take = client::Request {
        id: 5,
        arguments: Arguments::TakeControl(3),
    };
    let kill = client::Request {
        id: 6,
        arguments: Arguments::Kill(Vec::new()),
    };
    assert_eq!(
        relayed.outgoing(),
        [
            record(1, HubStream::Request(take)),
            record(1, HubStream::Request(kill))
        ]
    );
    relayed.heard(connection, 1, RelayStream::Event(display(b"late")));
    remote.shutdown();
    remote.shutdown();
    assert_eq!(relayed.outgoing(), [record(1, HubStream::Close)]);
    let refused = Err(NOT_CONNECTED.to_owned());
    assert_eq!(remote.submit(7, &Request::Acquire), refused);
    assert!(matches!(remote.drain(&id()), Drain::Events(_)));
    assert!(
        relayed.outgoing().is_empty(),
        "no credit after Close stream"
    );

    let report = ended(native::RETRY_PASSIVE, native::CLEANUP_INCOMPLETE);
    relayed.heard(connection, 1, RelayStream::Ended(report));
    let incomplete = Err("worker cleanup incomplete".to_owned());
    assert_eq!(told.next(), Heard::Stopped(Ok(()), incomplete));
    assert!(raised(&relayed));
    let Drain::Stop(Stop::Terminal(message, retry, terminal)) = remote.drain(&id()) else {
        panic!("the run report");
    };
    assert_eq!((message.as_str(), retry), ("reset", Retry::Passive));
    assert_eq!(terminal.failed.as_deref(), Some("io_error: reset"));
    assert_eq!(terminal.leave, instance::Leave::Confirmed);
    assert!(terminal.detached && terminal.closed);
    assert_eq!(terminal.generation, 3);
    assert!(matches!(remote.drain(&id()), Drain::Stop(Stop::Empty)));
    assert!(!raised(&relayed));
    remote.clone().release(&id()).unwrap();
    assert!(relayed.state().streams.is_empty());
    assert!(matches!(remote.drain(&id()), Drain::Stop(Stop::Empty)));
    remote.shutdown();
    assert!(relayed.outgoing().is_empty());
}

/// An ended stream is not closed, and an event drained after its end
/// grants no credit.
#[test]
fn an_ended_stream_is_not_closed_and_grants_no_credit() {
    let relayed = relayed();
    let connection = relayed.linked();
    let told = told();
    relayed.open(opening(&told, false)).unwrap();
    relayed.heard(connection, 1, opened());
    let remote = told.published();
    relayed.outgoing();
    relayed.heard(connection, 1, RelayStream::Event(display(b"x")));
    let report = ended(native::RETRY_NONE, native::CLEANUP_COMPLETE);
    relayed.heard(connection, 1, RelayStream::Ended(report));
    remote.shutdown();
    assert!(matches!(remote.drain(&id()), Drain::Events(_)));
    assert!(relayed.outgoing().is_empty());
}

/// LIM-06: a stream the relay broke is closed by the link code: nothing
/// more is sent on it, and no credit is granted.
#[test]
fn a_broken_stream_sends_nothing_more() {
    let relayed = relayed();
    let connection = relayed.linked();
    let told = told();
    relayed.open(opening(&told, false)).unwrap();
    relayed.heard(connection, 1, opened());
    let remote = told.published();
    relayed.outgoing();
    relayed.heard(connection, 1, RelayStream::Event(display(b"x")));
    relayed.broken(connection, 1);
    relayed.broken(connection, 2);
    assert!(remote.submit(5, &Request::Acquire).is_err());
    assert!(matches!(remote.drain(&id()), Drain::Events(_)));
    remote.shutdown();
    assert!(relayed.outgoing().is_empty());
}

/// LOSS-02 (#198): when the link ends every stream ends with it: one not
/// yet answered never started; an open one's drain ends as a lost
/// connection that proves nothing of its Leave. Neither is retried: the
/// relay's next advertisement opens the next stream. A stream already ended keeps its report, and
/// another connection's end changes nothing. Nothing is sent once the
/// link is gone.
#[test]
fn every_stream_ends_with_its_link() {
    let relayed = relayed();
    let connection = relayed.linked();
    let (waiting, open, over) = (told(), told(), told());
    relayed.open(opening(&waiting, false)).unwrap();
    relayed.open(opening(&open, false)).unwrap();
    relayed.open(opening(&over, false)).unwrap();
    relayed.heard(connection, 2, opened());
    relayed.heard(connection, 3, opened());
    let remote = open.published();
    let ended_first = over.published();
    let report = ended(native::RETRY_NONE, native::CLEANUP_COMPLETE);
    relayed.heard(connection, 3, RelayStream::Ended(report));
    assert_eq!(over.next(), Heard::Stopped(Ok(()), Ok(())));
    relayed.lost(connection + 1);
    assert!(waiting.quiet());
    assert!(!relayed.outgoing().is_empty(), "still linked");
    relayed.lost(connection);
    let lost = Heard::Stopped(Err((LOST.into(), Retry::None)), Ok(()));
    assert_eq!(waiting.next(), lost);
    assert_eq!(waiting.next(), Heard::Done);
    assert_eq!(open.next(), Heard::Stopped(Ok(()), Ok(())));
    assert!(over.quiet());
    assert!(relayed.outgoing().is_empty());
    let refused = Err(NOT_CONNECTED.into());
    assert_eq!(remote.submit(5, &Request::Acquire), refused);
    let Drain::Stop(Stop::Terminal(message, retry, terminal)) = remote.drain(&id()) else {
        panic!("a lost connection");
    };
    assert_eq!((message.as_str(), retry), (LOST, Retry::None));
    assert_eq!(terminal.failed.as_deref(), Some(LOST));
    assert_eq!(terminal.leave, instance::Leave::Indeterminate);
    assert!(!terminal.closed && !terminal.detached);
    assert_eq!(terminal.error.origin, native::ORIGIN_TRANSPORT);
    let Drain::Stop(Stop::Terminal(_, retry, _)) = ended_first.drain(&id()) else {
        panic!("its own report");
    };
    assert_eq!(retry, Retry::None);
}

/// A remote client's owner is done once its handles are released.
/// Abandoning a stream the relay has not answered sends Close stream on
/// its connection and ends it as a start that failed, with why and its
/// retry; once answered, or on a connection that has ended, nothing more
/// is sent, and an answer that comes after is ignored.
#[test]
fn an_unanswered_stream_can_be_abandoned_and_a_released_one_is_done() {
    let relayed = relayed();
    let relay = PublicKey::from_bytes([1; 32]);
    let relays = Relays::new(BTreeMap::from([(relay, Arc::clone(&relayed))]));
    let connection = relayed.linked();
    let told = told();
    let owner = relays.open(&relay, opening(&told, false)).unwrap();
    relayed.outgoing();
    owner.abandon("too slow", Retry::Passive);
    assert_eq!(relayed.outgoing(), [record(1, HubStream::Close)]);
    let gave_up = Heard::Stopped(Err(("too slow".into(), Retry::Passive)), Ok(()));
    assert_eq!(told.next(), gave_up);
    assert_eq!(told.next(), Heard::Done);
    owner.abandon("again", Retry::None);
    relayed.heard(connection, 1, opened());
    assert!(told.quiet());
    assert!(relayed.outgoing().is_empty());

    let answered = relays.open(&relay, opening(&told, false)).unwrap();
    relayed.heard(connection, 2, opened());
    told.published();
    answered.abandon("too late", Retry::None);
    assert!(told.quiet());
    answered.release();
    assert_eq!(told.next(), Heard::Done);

    let stranded = relays.open(&relay, opening(&told, false)).unwrap();
    relayed.lost(connection + 1);
    let _ = relayed.linked();
    relayed.outgoing();
    stranded.abandon("stopping", Retry::None);
    assert!(relayed.outgoing().is_empty(), "its connection is gone");
    assert_eq!(
        told.next(),
        Heard::Stopped(Err(("stopping".into(), Retry::None)), Ok(()))
    );
}
