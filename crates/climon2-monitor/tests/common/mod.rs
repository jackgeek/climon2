//! What the hub monitor's contract tests share (#502, #503): relays made
//! from the link code that listen on loopback, advertise what each test
//! scripts and answer the session streams the monitor opens as the test
//! chose, and a monitor started in a home of its own that remembers them.
#![allow(dead_code)]

pub mod give_up;

use climon2_core::{
    SessionId,
    config::MonitorConfig,
    layout::{ExecutableHome, HomeLayout},
    metadata::SessionMetadata,
    native,
    pairing::{self, Pairings, PrivateKey, PublicKey as StoredKey, Relay},
    protocol::TerminalSize,
};
use climon2_link::{
    Advertisement, Carrier, Cause, End, EndReason, Hello, HubRecord, HubStream, Input,
    Introduction, Invitations, Link, MonitorInstance, Next, Opening, Output, PublicKey, Randomness,
    RelayClose, RelayEnd, RelayLink, RelayRecord, RelayStream, Revisions, Session, StaticKey,
    StreamEnded, StreamOpened, StreamRefused, Time,
    client::{self, Answer, Arguments, Data, Event as Record, Response},
    drive,
};
use climon2_monitor::SessionState;
use climon2_monitor::{
    Consumer, Inputs, LinkState, Monitor, System as Clock, Verdict, load, toast::Toast,
};
use climon2_platform::{
    key_storage::KeyStore,
    link_socket::{self, LinkListener, LinkStream},
    randomness,
};
use climon2_test_home::{TempHome, temp_home};
use std::{
    collections::BTreeMap,
    fs, io,
    net::SocketAddr,
    num::NonZeroU32,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver, Sender},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

pub const WAIT: Duration = Duration::from_secs(20);
/// How long a wait for an effect goes on before a test gives up: a slow
/// machine never fails one.
pub const GENEROUS: Duration = Duration::from_secs(300);
pub const LARGEST_RECORD: u32 = 1_048_576;
/// The redial wait the monitors here are configured with.
pub const CONFIG: &str = "monitor.limits.retry.initial_ms = 200";

pub struct System;

impl Randomness for System {
    fn fill(&mut self, bytes: &mut [u8]) {
        randomness::fill(bytes).unwrap();
    }
}

/// One connection, and the bytes the relay sent and received over it.
struct Wire(LinkStream, Arc<Mutex<(u64, u64)>>);

impl Carrier for Wire {
    fn now(&mut self) -> Time {
        Time::since_start(Duration::ZERO)
    }

    fn send(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.0.write_all(bytes)?;
        self.1.lock().unwrap().0 += bytes.len() as u64;
        Ok(())
    }

    fn receive(&mut self, buffer: &mut [u8], wait: Option<Duration>) -> io::Result<usize> {
        let tick = Duration::from_millis(5);
        let received = self
            .0
            .read(buffer, wait.map_or(tick, |wait| wait.min(tick)))?;
        self.1.lock().unwrap().1 += received as u64;
        Ok(received)
    }
}

pub fn key() -> StaticKey {
    let mut private = [0; 32];
    randomness::fill(&mut private).unwrap();
    StaticKey::from_private(private)
}

pub fn id(last: u8) -> SessionId {
    format!("0d5c0000-0000-4000-8000-0000000000{last:02x}")
        .parse()
        .unwrap()
}

/// A session a relay advertises: `id(last)` running `command`.
pub fn session(last: u8, command: &str) -> Advertisement {
    Advertisement::Session(Session {
        id: id(last).bytes(),
        encoding: 1,
        command: command.as_bytes().to_vec(),
        arguments: Vec::new(),
        working_directory: b"/home/sam".to_vec(),
        depth: 1,
        created_at: *b"2026-11-27T09:30:00.000Z",
        release: "9.9.9".to_owned(),
    })
}

/// What a test tells one of its relay's link connections.
enum Script {
    /// Advertise this.
    Say(Advertisement),
    /// Send this on a session stream.
    Send(u32, RelayStream),
    /// End the connection by closing its byte stream.
    Drop,
    /// End the link with a Close that gives this reason.
    Close(RelayClose),
}

/// How a test relay answers the session streams the monitor opens.
#[derive(Clone, Copy, Debug)]
pub enum Streams {
    /// Refuses each with this cause, as a relay that cannot start a client.
    Refuse(Cause),
    /// Answers none: a relay that is slow, or hostile.
    Ignore,
    /// Plays a client of a running session titled `remote-title`
    /// ([`answers`]), whose Stream opened says the relay found the
    /// session `controlled` or not (#505).
    Play { controlled: bool },
    /// Plays as [`Streams::PLAY`] does, but never answers Close stream
    /// with Stream ended: a relay that withholds a session's departure.
    Withhold,
    /// Plays as [`Streams::PLAY`] does, selecting application focus
    /// (`focus-v1`) too.
    Focusing,
    /// Plays as [`Streams::PLAY`] does, its clients accepting at most four
    /// bytes in one Input (#1281).
    Narrow,
    /// Plays as [`Streams::PLAY`] does, selecting `annotations-v1` too, but
    /// never answers Set annotations: its link is lost first.
    Annotating,
    /// Plays as [`Streams::Focusing`] does up to the grant of control,
    /// selecting `annotations-v1` too, and answers nothing after it by itself: the test sends each answer
    /// ([`accepting`], or a Request refused).
    Holding,
}

impl Streams {
    /// Plays clients of sessions the relay found with no controller.
    pub const PLAY: Self = Self::Play { controlled: false };
}

/// A relay made from the link code that serves link connections from one
/// hub monitor key, one after another, each advertising what the test
/// scripts once it is established and answering session streams as
/// `streams` says.
pub struct TestRelay {
    pub identity: StaticKey,
    listener: Arc<LinkListener>,
    pub address: SocketAddr,
    streams: Streams,
}

/// One link connection a test relay accepted, which the test scripts, and
/// what the hub monitor sent on its session streams.
pub struct Served {
    script: Sender<Script>,
    ended: JoinHandle<RelayLink>,
    heard: Arc<Mutex<Vec<HubRecord>>>,
    /// The bytes the relay sent and received over the connection.
    carried: Arc<Mutex<(u64, u64)>>,
    /// The monitor instance the hub monitor's Hello stated, once linked.
    greeted: Arc<Mutex<Option<MonitorInstance>>>,
}

impl TestRelay {
    /// A relay that refuses every stream, as one that cannot start a
    /// client does.
    pub fn new() -> Self {
        Self::answering(Streams::Refuse(Cause::ClientFailed))
    }

    pub fn answering(streams: Streams) -> Self {
        let listener = link_socket::listen("127.0.0.1:0".parse().unwrap()).unwrap();
        Self {
            identity: key(),
            address: listener.local_address().unwrap(),
            listener: Arc::new(listener),
            streams,
        }
    }

    /// Answers the session streams of the connections it serves from now
    /// on as `streams` says.
    pub fn answer(&mut self, streams: Streams) {
        self.streams = streams;
    }

    /// On a fresh port, with the same identity: the relay restarted
    /// elsewhere.
    pub fn moved(&self) -> Self {
        Self {
            identity: self.identity.clone(),
            ..Self::answering(self.streams)
        }
    }

    /// Accepts the next link connection from `hub` and holds it.
    pub fn serve(&self, hub: PublicKey) -> Served {
        self.serve_as(hub, Revisions::published(), None)
    }

    /// [`TestRelay::serve`], stating `release` in its Hello.
    pub fn serve_release(&self, release: &str, hub: PublicKey) -> Served {
        self.serving(release, hub, Revisions::published(), None)
    }

    /// Accepts the next link connection from `hub` and refuses it with
    /// `reason` in place of its Hello; how the link ended.
    pub fn refuse(&self, hub: PublicKey, reason: RelayClose) -> RelayLink {
        self.serve_as(hub, Revisions::published(), Some(reason))
            .ended()
    }

    /// Accepts the next link connection from `hub` as a relay that shares
    /// no link revision with it; how the link ended.
    pub fn incompatible(&self, hub: PublicKey) -> RelayLink {
        let revisions = Revisions::new(&[2]).unwrap();
        self.serve_as(hub, revisions, None).ended()
    }

    /// Accepts the next link connection from `hub` as a relay of
    /// `revisions`, refusing it with `refusal` if one is given.
    fn serve_as(
        &self,
        hub: PublicKey,
        revisions: Revisions,
        refusal: Option<RelayClose>,
    ) -> Served {
        self.serving("9.9.9", hub, revisions, refusal)
    }

    /// [`TestRelay::serve_as`], stating `release` in its Hello.
    fn serving(
        &self,
        release: &str,
        hub: PublicKey,
        revisions: Revisions,
        refusal: Option<RelayClose>,
    ) -> Served {
        let release = release.to_owned();
        let listener = Arc::clone(&self.listener);
        let identity = self.identity.clone();
        let (script, scripted) = mpsc::channel();
        let heard = Arc::new(Mutex::new(Vec::new()));
        let book = Arc::clone(&heard);
        let streams = self.streams;
        let carried = Arc::new(Mutex::new((0, 0)));
        let counted = Arc::clone(&carried);
        let greeted = Arc::new(Mutex::new(None));
        let stated = Arc::clone(&greeted);
        let ended = thread::spawn(move || {
            let stream = next_dial(&listener);
            let introduction = Introduction::new(*identity.public().as_bytes(), "relay").unwrap();
            let hello = Hello::new(&release, "relay", LARGEST_RECORD).unwrap();
            let mut end = RelayEnd::new(revisions, Invitations::new(introduction)).linking(
                identity,
                vec![hub],
                hello,
            );
            if let Some(reason) = refusal {
                end = end.admitting(move |_, _| Some(reason));
            }
            let mut generations = BTreeMap::new();
            let between = |end: &mut RelayEnd| {
                if let Link::Established(peer) = end.link() {
                    *stated.lock().unwrap() = Some(peer.hello.monitor_instance());
                }
                let answered = answer(end, streams, &book, &mut generations);
                Ok(follow(end, &scripted, answered))
            };
            drive(&mut end, &mut Wire(stream, counted), &mut System, between).unwrap();
            end.link().clone()
        });
        Served {
            script,
            ended,
            heard,
            carried,
            greeted,
        }
    }

    /// Accepts the next connection as a relay of `revisions` would, and
    /// gives how its opening ended: refused, when it shares none with the
    /// hub monitor.
    pub fn refuse_opening(&self, revisions: Revisions) -> JoinHandle<Opening> {
        let listener = Arc::clone(&self.listener);
        let identity = self.identity.clone();
        thread::spawn(move || {
            let stream = listener.accept(WAIT).unwrap();
            let introduction = Introduction::new(*identity.public().as_bytes(), "relay").unwrap();
            let hello = Hello::new("9.9.9", "relay", LARGEST_RECORD).unwrap();
            let mut end = RelayEnd::new(revisions, Invitations::new(introduction)).linking(
                identity,
                Vec::new(),
                hello,
            );
            let mut wire = Wire(stream, Arc::default());
            drive(&mut end, &mut wire, &mut System, |_| Ok(Next::Wait)).unwrap();
            end.opening().clone()
        })
    }

    /// Takes the next connection a hub monitor makes and answers nothing
    /// on it, as a relay that does not answer: the dial stays under way
    /// for as long as the hub monitor's clock lets it.
    pub fn unanswered(&self) -> Unanswered {
        let mut stream = next_dial(&self.listener);
        let read = Unanswered::read(&mut stream);
        assert!(read > 0, "the hub monitor sent nothing");
        Unanswered(stream)
    }

    /// Waits for a hub monitor to dial this relay. A connection
    /// whose handshake was meant for another relay's key is not a dial of
    /// this one: another test's monitor redialling a port this relay was
    /// given since (#821). Every other connection is, and is dropped once
    /// that is known, so a hub monitor finds its dial lost.
    pub fn dialled(&self) {
        give_up::wait_for("a hub monitor's dial of this relay", || {
            let stream = self.listener.accept(Duration::from_millis(50)).ok()?;
            self.meant(stream).then_some(())
        });
    }

    /// Waits for the next connection a hub monitor makes to this relay,
    /// and says whether it was a dial of this relay, as
    /// [`TestRelay::dialled`] counts one.
    pub fn next_dial_meant(&self) -> bool {
        self.meant(next_dial(&self.listener))
    }

    /// Whether a hub monitor has dialled this relay by now, as
    /// [`TestRelay::dialled`] counts a dial: it waits for none. A test
    /// asks once something it waited for shows the monitor chose not to
    /// dial: a wait kept at the time it set ([`Manual::waits`]), or a
    /// state that dials no more.
    pub fn dialled_yet(&self) -> bool {
        while let Ok(stream) = self.listener.accept(Duration::ZERO) {
            if self.meant(stream) {
                return true;
            }
        }
        false
    }

    /// Whether the connection over `stream` was meant for this relay: all
    /// but one whose handshake fails with this relay's key.
    fn meant(&self, stream: LinkStream) -> bool {
        let introduction = Introduction::new(*self.identity.public().as_bytes(), "relay").unwrap();
        let hello = Hello::new("9.9.9", "relay", LARGEST_RECORD).unwrap();
        let end = RelayEnd::new(Revisions::published(), Invitations::new(introduction)).linking(
            self.identity.clone(),
            Vec::new(),
            hello,
        );
        let mut judged = Judged { end, meant: None };
        let between = |judged: &mut Judged| match judged.meant {
            Some(_) => Err(io::Error::other("judged")),
            None if matches!(judged.end.link(), Link::Ended(_)) => Ok(Next::Stop),
            None => Ok(Next::Wait),
        };
        let _ = drive(
            &mut judged,
            &mut Wire(stream, Arc::default()),
            &mut System,
            between,
        );
        judged.meant.unwrap_or(true)
    }
}

/// A relay's end that judges whom the handshake it receives is for: this
/// relay when it answers it, another when the handshake fails on what
/// arrived.
struct Judged {
    end: RelayEnd,
    meant: Option<bool>,
}

impl End for Judged {
    fn step(&mut self, now: Time, input: Input<'_>, randomness: &mut dyn Randomness) -> Output {
        let linking = matches!(self.end.opening(), Opening::Opened(_));
        let arrived = matches!(input, Input::Bytes(_));
        let output = self.end.step(now, input, randomness);
        let failed = *self.end.link() == Link::Ended(climon2_link::Ended::Failed);
        if linking && !output.bytes.is_empty() {
            self.meant = Some(true);
        } else if linking && arrived && failed {
            self.meant = Some(false);
        }
        output
    }
}

/// A connection a hub monitor made that the relay never answers.
pub struct Unanswered(LinkStream);

impl Unanswered {
    /// What the hub monitor sends next: how many bytes, and none once it
    /// has left the connection.
    fn read(stream: &mut LinkStream) -> usize {
        let mut buffer = [0; 4096];
        give_up::wait_for("the hub monitor to send or leave", || {
            match stream.read(&mut buffer, Duration::from_millis(50)) {
                Ok(read) => Some(read),
                Err(error) if error.kind() == io::ErrorKind::TimedOut => None,
                Err(_) => Some(0),
            }
        })
    }

    /// Waits until the hub monitor has left the connection.
    pub fn left(mut self) {
        while Self::read(&mut self.0) > 0 {}
    }
}

/// The next connection made to `listener`. Two monitors
/// of one home are served at once (#709), each by a thread of its own
/// waiting here: a connection wakes both, one takes it, and the other
/// goes on waiting for the next.
fn next_dial(listener: &LinkListener) -> LinkStream {
    give_up::wait_for("a hub monitor's dial", || {
        listener.accept(Duration::from_millis(50)).ok()
    })
}

/// Answers what the hub monitor sent on session streams, as `streams`
/// says, keeping a copy of each record; whether that gave it something to
/// send.
fn answer(
    end: &mut RelayEnd,
    streams: Streams,
    heard: &Mutex<Vec<HubRecord>>,
    generations: &mut BTreeMap<u32, u64>,
) -> bool {
    if !matches!(end.link(), Link::Established(_)) {
        return false;
    }
    let records = end.records();
    // Heard before it is answered: a monitor that has its answer finds it
    // here (#1704).
    heard.lock().unwrap().extend(records.iter().cloned());
    let mut sent = false;
    for record in &records {
        for answer in answers(streams, record, generations) {
            let answer = RelayRecord::Stream {
                stream: record.stream,
                record: answer,
            };
            sent |= end.send(&answer).is_ok();
        }
    }
    sent
}

/// What a test relay answers to `record` on its stream.
fn answers(
    streams: Streams,
    record: &HubRecord,
    generations: &mut BTreeMap<u32, u64>,
) -> Vec<RelayStream> {
    match (streams, &record.record) {
        (Streams::Withhold, HubStream::Close) => Vec::new(),
        (Streams::Withhold, _) => answers(Streams::PLAY, record, generations),
        (Streams::Focusing, _) => {
            let mut answered = answers(Streams::PLAY, record, generations);
            let select = |answer| selecting(answer, "focus-v1");
            answered.iter_mut().for_each(select);
            answered
        }
        (Streams::Holding, HubStream::Request(request))
            if !matches!(
                request.arguments,
                Arguments::Open(_) | Arguments::TakeControl(_)
            ) =>
        {
            Vec::new()
        }
        (Streams::Holding, _) => {
            let mut answered = answers(Streams::Focusing, record, generations);
            let select = |answer| selecting(answer, "annotations-v1");
            answered.iter_mut().for_each(select);
            answered
        }
        (Streams::Annotating, HubStream::Request(request))
            if matches!(request.arguments, Arguments::SetAnnotations(_)) =>
        {
            Vec::new()
        }
        (Streams::Annotating, _) => {
            let mut answered = answers(Streams::PLAY, record, generations);
            let select = |answer| selecting(answer, "annotations-v1");
            answered.iter_mut().for_each(select);
            answered
        }
        (Streams::Narrow, _) => {
            let mut answered = answers(Streams::PLAY, record, generations);
            for answer in &mut answered {
                if let RelayStream::Opened(opened) = answer {
                    opened.largest_input = NonZeroU32::new(4).unwrap();
                }
            }
            answered
        }
        (Streams::Refuse(cause), HubStream::Open(_)) => vec![RelayStream::Refused(StreamRefused {
            cause,
            error: client::Error {
                origin: 1,
                code: String::new(),
                message: "no client here".into(),
            },
        })],
        (Streams::Play { controlled }, HubStream::Open(open)) => {
            generations.insert(record.stream, open.generation);
            vec![RelayStream::Opened(StreamOpened {
                capabilities: vec!["status-v1".into()],
                controlled,
                largest_input: NonZeroU32::MAX,
            })]
        }
        (Streams::Play { .. }, HubStream::Request(request)) => {
            accepting(request, generations[&record.stream])
        }
        (Streams::Play { .. }, HubStream::Close) => vec![RelayStream::Ended(StreamEnded {
            reason: EndReason::ClientEnded,
            workers_cleanup: native::CLEANUP_COMPLETE,
            generation: generations[&record.stream],
            client_outcome: native::CLIENT_STOPPED,
            retry: native::RETRY_NONE,
            leave: native::LEAVE_CONFIRMED,
            attachment_detached: 0,
            connection_closed: 1,
            error: no_error(),
        })],
        _ => Vec::new(),
    }
}

/// What a played client of `generation` answers to `request`, for a test
/// whose relay holds its answers ([`Streams::Holding`]).
pub fn accepting(request: &client::Request, generation: u64) -> Vec<RelayStream> {
    let event = |data| RelayStream::Event(Record { generation, data });
    played(request, generation).into_iter().map(event).collect()
}

/// Selects `family` too, in an answer that opens a client.
fn selecting(answer: &mut RelayStream, family: &str) {
    if let RelayStream::Event(Record {
        data:
            Data::Response(Response {
                answer: Answer::Opened(opened),
                ..
            }),
        ..
    }) = answer
    {
        opened.selected.push(family.into());
    }
}

pub fn no_error() -> client::Error {
    client::Error {
        origin: 0,
        code: String::new(),
        message: String::new(),
    }
}

/// An accepted request's Response with `answer`.
pub fn accepted(request: &client::Request, answer: Answer) -> Data {
    Data::Response(Response {
        request_id: request.id,
        outcome: native::OK,
        error: no_error(),
        answer,
    })
}

/// The screen a played client shows once it is restored.
pub const SHOWN: &[u8] = b"remote screen";
/// The title a played client's session has.
pub const TITLE: &str = "remote-title";

/// What a played client delivers for each request: monitor Open opens it,
/// selecting `status-v1`, with its title and a running status; taking
/// control grants it, in period 1, and restores [`SHOWN`]; every other
/// request is accepted, and a Kill ends the command with status 0.
fn played(request: &client::Request, generation: u64) -> Vec<Data> {
    let authority = client::AuthorityResult {
        changed: 1,
        period: 1,
        restoration_id: 1,
    };
    let geometry = client::Geometry {
        columns: 80,
        rows: 23,
    };
    match &request.arguments {
        Arguments::Open(_) => vec![
            accepted(
                request,
                Answer::Opened(client::Opened {
                    connection_id: [generation as u8; 16],
                    selected: vec![
                        "daemon-wire-v1".into(),
                        "monitor-v1".into(),
                        "status-v1".into(),
                    ],
                }),
            ),
            Data::InitialMetadata(client::Metadata {
                title: client::Title {
                    state: native::VALUE,
                    value: TITLE.as_bytes().to_vec(),
                },
                status: client::AvailableStatus {
                    available: 1,
                    status: client::Status {
                        state: native::RUNNING,
                        episode_present: 0,
                        episode_id: 0,
                        changed_at: *b"2026-11-28T10:00:00.000Z",
                    },
                },
                progress: client::AvailableProgress {
                    available: 0,
                    progress: client::Progress {
                        state: 0,
                        percent_present: 0,
                        percent: 0,
                    },
                },
                command: client::OptionalCommand {
                    present: 0,
                    command: exited(0),
                },
            }),
        ],
        Arguments::TakeControl(_) => vec![
            accepted(request, Answer::Acquired(authority.clone())),
            Data::Granted(client::Granted {
                period: 1,
                restoration_id: 1,
                geometry: geometry.clone(),
                reason: native::TAKE_CONTROL,
            }),
            Data::RestorationStart(client::Restoration {
                period: 1,
                restoration_id: 1,
                geometry,
            }),
            Data::Display(client::Display {
                authority: client::Barrier {
                    period: 1,
                    restoration_id: 1,
                },
                bytes: SHOWN.to_vec(),
            }),
            Data::RestorationComplete(client::Barrier {
                period: 1,
                restoration_id: 1,
            }),
        ],
        Arguments::Ready(_) => vec![accepted(request, Answer::Ready(authority))],
        Arguments::Input(input) => {
            let length = u32::try_from(input.bytes.len()).unwrap();
            vec![accepted(request, Answer::InputAccepted(length))]
        }
        Arguments::Resize(_) => vec![accepted(request, Answer::ResizeAccepted)],
        Arguments::Viewing(flag) | Arguments::Focus(flag) => {
            let result = client::FlagResult {
                changed: 1,
                value: flag.value,
                accepted_bytes: 0,
            };
            let answer = [Answer::Viewing(result.clone()), Answer::Focus(result)]
                [usize::from(matches!(request.arguments, Arguments::Focus(_)))]
            .clone();
            vec![accepted(request, answer)]
        }
        Arguments::Acknowledge(_) => vec![accepted(request, Answer::Acknowledgement(1))],
        Arguments::Kill(_) => vec![accepted(
            request,
            Answer::Termination(client::Termination {
                command: client::OptionalCommand {
                    present: 1,
                    command: exited(0),
                },
                cleanup: native::CLEANUP_COMPLETE,
            }),
        )],
        Arguments::Leave(_) | Arguments::Break(_) => vec![accepted(request, Answer::None)],
        Arguments::SetAnnotations(_) => vec![accepted(request, Answer::Annotations(1))],
        // A test answers each pull itself, as its case needs.
        Arguments::PullClipboard => Vec::new(),
        // ADR 0019: a Yield takes effect, and a Retake is declined, as
        // when another client controlled the session meanwhile.
        Arguments::Yield(_) => vec![accepted(request, Answer::Yielded(1))],
        Arguments::Retake(_) => vec![accepted(request, Answer::RetakeDeclined)],
    }
}

fn exited(code: u32) -> client::CommandResult {
    client::CommandResult {
        kind: native::EXIT,
        value: code,
        signal_name: client::OptionalText {
            present: 0,
            value: String::new(),
        },
    }
}

/// Between two steps of a test relay's link: once it is established, what
/// the test scripted is sent, or the connection dropped.
fn follow(end: &mut RelayEnd, scripted: &Receiver<Script>, answered: bool) -> Next {
    if !matches!(end.link(), Link::Established(_)) {
        return Next::Wait;
    }
    let next = [Next::Wait, Next::Step][usize::from(answered)];
    match scripted.try_recv() {
        Ok(Script::Say(advertisement)) => {
            end.send(&RelayRecord::Advertisement(advertisement))
                .unwrap();
            Next::Step
        }
        Ok(Script::Send(stream, record)) => {
            let _ = end.send(&RelayRecord::Stream { stream, record });
            Next::Step
        }
        Ok(Script::Drop) => Next::Stop,
        Ok(Script::Close(reason)) => {
            end.close(reason).unwrap();
            Next::Step
        }
        Err(_) => next,
    }
}

impl Served {
    pub fn say(&self, advertisement: Advertisement) {
        self.script.send(Script::Say(advertisement)).unwrap();
    }

    /// Sends `record` on session stream `stream`.
    pub fn send(&self, stream: u32, record: RelayStream) {
        self.script.send(Script::Send(stream, record)).unwrap();
    }

    /// What the hub monitor has sent on session streams so far.
    pub fn heard(&self) -> Vec<HubRecord> {
        self.heard.lock().unwrap().clone()
    }

    /// Waits until what the hub monitor sent on session streams satisfies
    /// `done`, and gives it.
    pub fn heard_until(&self, done: impl Fn(&[HubRecord]) -> bool) -> Vec<HubRecord> {
        let heard = give_up::poll_for(|| Some(self.heard()).filter(|heard| done(heard)));
        heard.unwrap_or_else(|| panic!("heard {:?}", self.heard()))
    }

    /// Ends the link with a Close that gives `reason`, and waits until its
    /// thread has.
    pub fn close(self, reason: RelayClose) {
        self.script.send(Script::Close(reason)).unwrap();
        self.ended.join().unwrap();
    }

    /// The monitor instance the hub monitor's Hello stated, once the link
    /// is established.
    pub fn instance(&self) -> MonitorInstance {
        give_up::wait_for("a link to be established", || *self.greeted.lock().unwrap())
    }

    /// Drops the connection and waits until its thread has.
    pub fn drop_link(self) {
        self.dropped();
    }

    /// [`Served::drop_link`] of a link the hub monitor may have closed
    /// already, as it does once it sees its relay disconnected in the store
    /// (#1193).
    pub fn drop_link_if_up(self) {
        let _ = self.script.send(Script::Drop);
        self.ended.join().unwrap();
    }

    /// [`Served::drop_link`], giving the bytes the relay sent and received
    /// over the connection.
    pub fn dropped(self) -> (u64, u64) {
        self.script.send(Script::Drop).unwrap();
        self.ended.join().unwrap();
        *self.carried.lock().unwrap()
    }

    /// How the hub monitor ended the link.
    pub fn ended(self) -> RelayLink {
        self.ended.join().unwrap()
    }
}

/// A hub monitor's record of `relay`, named `name`, at its address, with
/// a key of its own for the pairing.
pub fn record(relay: &TestRelay, name: &str) -> (Relay, StaticKey) {
    let mut private = [0; 32];
    randomness::fill(&mut private).unwrap();
    let own = StaticKey::from_private(private);
    let relay = Relay {
        name: name.to_owned(),
        address: relay.address.to_string(),
        relay_public_key: StoredKey::new(*relay.identity.public().as_bytes()),
        public_key: StoredKey::new(*own.public().as_bytes()),
        private_key: PrivateKey::new(private),
        paired_at: 1,
        last_linked_at: Some(1),
        disconnected: false,
        forgotten_by_relay: false,
        reconnects: 0,
    };
    (relay, own)
}

/// Writes `relays` as the relays `home` remembers, holding the store's
/// lock as a monitor's change of it does: a monitor that marks a record
/// meanwhile (`links::change_relays`) writes before or after, never over
/// this write with what it read before it.
pub fn remember(home: &Path, relays: &[Relay]) {
    let store = KeyStore::open(&HomeLayout::at(home).unwrap().links()).unwrap();
    let _alone = climon2_platform::home_lock::wait(&store.directory().join("relays.lock")).unwrap();
    let mut pairings = Pairings::default();
    for relay in relays {
        pairings.insert(relay.clone()).unwrap();
    }
    pairing::save_relays(&store, &pairings).unwrap();
}

/// Everything the monitors started in `home` wrote to their general logs.
pub fn monitor_log(home: &Path) -> String {
    let logs = fs::read_dir(home.join("logs/general")).unwrap();
    let path = |entry: io::Result<fs::DirEntry>| entry.unwrap().path();
    logs.map(path)
        .map(|path| fs::read_to_string(path).unwrap())
        .collect()
}

/// The records of the relays `home` remembers.
pub fn records(home: &Path) -> Vec<Relay> {
    let store = KeyStore::open(&HomeLayout::at(home).unwrap().links()).unwrap();
    pairing::load_relays(&store).unwrap().records().to_vec()
}

/// The relays `home` remembers, each as its name, address and key.
pub fn remembered(home: &Path) -> Vec<(String, String, [u8; 32])> {
    let store = KeyStore::open(&HomeLayout::at(home).unwrap().links()).unwrap();
    let relays = pairing::load_relays(&store).unwrap();
    let held = |relay: &Relay| {
        let key = *relay.relay_public_key.as_bytes();
        (relay.name.clone(), relay.address.clone(), key)
    };
    relays.records().iter().map(held).collect()
}

/// Shuts `monitor` down, a round at a time, and gives its verdict: the
/// relays' links close once its supervisor has reported.
pub fn leave(monitor: &mut Monitor) -> Verdict {
    leave_on(monitor, &climon2_monitor::Shutdown)
}

/// [`leave`], the shutdown's deadline on `clock`, the clock `monitor` was
/// given for it.
pub fn leave_on(monitor: &mut Monitor, clock: &dyn climon2_monitor::Clock) -> Verdict {
    monitor.shut_down();
    left_on(monitor, clock)
}

/// The rest of [`leave_on`] once `monitor` has begun its shutdown.
pub fn left_on(monitor: &mut Monitor, clock: &dyn climon2_monitor::Clock) -> Verdict {
    // Each round after the first is waited, as a terminal consumer waits
    // its tick, on the clock the shutdown's deadline runs on.
    let mut rounds = 0;
    give_up::wait_for("the monitor's shutdown", || {
        if rounds > 0 {
            monitor.waited();
        }
        rounds += 1;
        let waiting = monitor.waiting(clock.now());
        waiting.is_none().then_some(())
    });
    monitor.left()
}

/// A consumer with room for 80 by 24 that views the selected session.
pub struct Fake;

impl Consumer for Fake {
    fn presence(&self) -> climon2_monitor::Presence {
        climon2_monitor::Presence::Viewed
    }

    fn focused(&self) -> bool {
        true
    }

    fn highlighted(
        &self,
        _: &[climon2_monitor::View],
    ) -> Option<Option<climon2_monitor::SessionAt>> {
        None
    }

    fn size(&self) -> Option<TerminalSize> {
        Some(TerminalSize { cols: 80, rows: 24 })
    }

    fn fits(&self, _: &Toast) -> bool {
        true
    }

    fn obscures(&self, _: &Toast, _: Option<(u16, u16)>) -> bool {
        false
    }
}

pub fn home() -> (TempHome, PathBuf) {
    let directory = temp_home();
    let root = fs::canonicalize(directory.path()).unwrap();
    (directory, root)
}

/// A monitor in `root`, configured as [`CONFIG`] says.
pub fn started(root: &Path) -> Monitor {
    started_with(root, CONFIG)
}

/// The time on the monitor's own clock, which the monitors here run on:
/// what a consumer hands their `act` and `frame`.
pub fn now() -> Instant {
    climon2_monitor::Clock::now(&Clock)
}

/// A clock the test moves by hand: it stands still until advanced, its
/// date with it. Where it stands at first it reads once from the monitor's
/// own clock; no time passes on it but what the test adds.
/// It keeps a record of each wait the monitor looked at, at a reading it
/// gave, and kept ([`climon2_monitor::Clock::kept`]).
#[derive(Clone)]
pub struct Manual(Arc<ManualTimes>);

type ManualTimes = (
    Instant,
    std::time::SystemTime,
    Mutex<Duration>,
    Mutex<Vec<(&'static str, Duration)>>,
);

impl Manual {
    pub fn new() -> Self {
        Self::dated(climon2_monitor::Clock::wall(&Clock))
    }

    /// A clock whose date reads `wall` until advanced.
    pub fn dated(wall: std::time::SystemTime) -> Self {
        let made = climon2_monitor::Clock::now(&Clock);
        Self(Arc::new((
            made,
            wall,
            Mutex::new(Duration::ZERO),
            Mutex::default(),
        )))
    }

    /// Waits until the monitor has looked at a wait for `what` at the
    /// clock's present reading and kept it: whatever that wait holds back
    /// was not done at this time.
    pub fn waits(&self, what: &'static str) {
        let at = *self.0.2.lock().unwrap();
        give_up::wait_for(&format!("a {what} kept at {at:?}"), || {
            self.0.3.lock().unwrap().contains(&(what, at)).then_some(())
        });
    }

    /// Moves the clock on by `by`.
    pub fn advance(&self, by: Duration) {
        *self.0.2.lock().unwrap() += by;
    }
}

impl climon2_monitor::Clock for Manual {
    fn now(&self) -> Instant {
        self.0.0 + *self.0.2.lock().unwrap()
    }

    fn wall(&self) -> std::time::SystemTime {
        self.0.1 + *self.0.2.lock().unwrap()
    }

    fn kept(&self, what: &'static str, now: Instant) {
        let at = now.saturating_duration_since(self.0.0);
        let mut kept = self.0.3.lock().unwrap();
        if !kept.contains(&(what, at)) {
            kept.push((what, at));
        }
    }
}

/// Steps `monitor` until its link to `relay` is `state`.
pub fn until_link_state(monitor: &mut Monitor, relay: &PublicKey, state: LinkState) {
    let reached = give_up::poll_for(|| {
        if monitor.link_state(relay) == Some(state) {
            return Some(());
        }
        monitor.step(&Clock, &Fake);
        None
    });
    assert!(reached.is_some(), "{:?}", monitor.link_state(relay));
}

/// A monitor in `root`, configured with `config`.
pub fn started_with(root: &Path, config: &str) -> Monitor {
    started_on(root, config, Arc::new(Clock))
}

/// A monitor in `root`, configured with `config`, whose links run on
/// `clock`.
pub fn started_on(
    root: &Path,
    config: &str,
    clock: Arc<dyn climon2_monitor::Clock + Send + Sync>,
) -> Monitor {
    started_logging(root, config, clock, "info")
}

/// [`started_on`], logging what `filter` lets through.
pub fn started_logging(
    root: &Path,
    config: &str,
    clock: Arc<dyn climon2_monitor::Clock + Send + Sync>,
    filter: &str,
) -> Monitor {
    started_looking(root, config, (clock, Arc::new(Clock)), filter)
}

/// [`started_logging`], the monitor's links running on the first of
/// `clocks` and its looks at the store on the second.
pub fn started_looking(
    root: &Path,
    config: &str,
    clocks: (
        Arc<dyn climon2_monitor::Clock + Send + Sync>,
        Arc<dyn climon2_monitor::Clock + Send + Sync>,
    ),
    filter: &str,
) -> Monitor {
    let (link, look) = clocks;
    let system = || -> SharedClock { Arc::new(Clock) };
    let clocks = Clocks {
        link,
        look,
        schedule: system(),
        shutdown: Arc::new(climon2_monitor::Shutdown),
    };
    started_clocked(root, config, clocks, filter)
}

/// A clock a monitor and its test share.
pub type SharedClock = Arc<dyn climon2_monitor::Clock + Send + Sync>;

/// The clocks a monitor runs on: its links', its looks at the store, its
/// client supervisor's scheduling and its shutdown deadline's.
pub struct Clocks {
    pub link: SharedClock,
    pub look: SharedClock,
    pub schedule: SharedClock,
    pub shutdown: SharedClock,
}

/// A monitor in `root`, configured with `config`, running on `clocks` and
/// logging what `filter` lets through.
pub fn started_clocked(root: &Path, config: &str, clocks: Clocks, filter: &str) -> Monitor {
    let home = HomeLayout::at(root).unwrap();
    let executables = root.join("executables");
    fs::create_dir_all(&executables).unwrap();
    let executable = ExecutableHome::new(&executables).unwrap();
    let log = climon2_platform::logging::LogFile::monitor(root).unwrap();
    Monitor::start(Inputs {
        home,
        load: load::loader(executable),
        config: MonitorConfig::parse(config.as_bytes()).unwrap(),
        own: None,
        filter: filter.to_owned(),
        dispatch: log.dispatch(Some(filter)).unwrap(),
        link_clock: clocks.link,
        look_clock: clocks.look,
        schedule_clock: clocks.schedule,
        shutdown_clock: clocks.shutdown,
        toasts: climon2_monitor::toast::Timings::default(),
    })
    .unwrap()
}

/// Runs `round` on `monitor` until two rounds in a row end with every
/// request answered and the same count of commands given
/// ([`Monitor::answered`]): the second gave nothing new and took in every
/// answer to what came before, so everything the rounds caused has been
/// written, heard by its relay and answered, and taken in (#1704).
pub fn quiet(monitor: &mut Monitor, mut round: impl FnMut(&mut Monitor)) {
    let mut last = None;
    let reached = give_up::poll_for(|| {
        round(monitor);
        let answered = monitor.answered();
        if answered.is_some() && answered == last {
            return Some(());
        }
        last = answered;
        None
    });
    assert!(reached.is_some(), "a request stayed unanswered");
}

/// Steps `monitor` until its rows, as `status|machine|label`, are `rows`,
/// in any order. Rows waiting for a client order by when each entered
/// its condition, which these tests do not pin.
pub fn until_rows(monitor: &mut Monitor, rows: &[&str]) {
    let mut rows = rows.to_vec();
    rows.sort_unstable();
    let mut stayed = Vec::new();
    let found = give_up::poll_for(|| {
        monitor.step(&Clock, &Fake);
        stayed = monitor.rows().into_iter().map(shown).collect();
        stayed.sort();
        (stayed == rows).then_some(())
    });
    assert!(found.is_some(), "the rows stayed {stayed:?}");
}

/// A row as `status|machine|label`, once its status is checked against
/// the state value it carries (#848).
pub fn shown(row: climon2_monitor::View) -> String {
    assert!(labels(row.state, &row.status), "{row:?}");
    let machine = row.machine.unwrap_or_else(|| "-".to_owned());
    format!("{}|{machine}|{}", row.status, row.label)
}

/// Whether `label` is one the state table
/// (docs/for-humans/behaviour/session-status.md) gives `state`.
pub fn labels(state: SessionState, label: &str) -> bool {
    let numbered = |start: &str| {
        let number = label
            .strip_prefix(start)
            .and_then(|rest| rest.strip_suffix(')'));
        number.is_some_and(|number| number.parse::<u32>().is_ok())
    };
    let table = [
        (SessionState::NeedsAttention, "Needs attention"),
        (SessionState::Acknowledged, "Acknowledged"),
        (SessionState::Running, "Running"),
        (SessionState::Idle, "Idle"),
        (SessionState::Succeeded, "Succeeded"),
        (SessionState::Starting, "Starting"),
        (SessionState::AwaitingResources, "Awaiting resources"),
        (SessionState::Unavailable, "Unavailable"),
        (SessionState::Disconnected, "Disconnected"),
        (SessionState::LinkLost, "Link lost"),
        (SessionState::OnHold, "On hold"),
        (SessionState::Upgrade, "Upgrade"),
        (SessionState::LinkDisconnected, "Disconnected"),
        (SessionState::Dialling, "Dialling"),
        (SessionState::Terminating, "Terminating"),
        (SessionState::Removing, "Removing"),
        (SessionState::RelayFull, "Relay full"),
        (SessionState::PairAgain, "Pair again"),
    ];
    match state {
        SessionState::FailedExit => numbered("Failed (exit "),
        SessionState::FailedSignal => numbered("Failed (signal "),
        _ => table.contains(&(state, label)),
    }
}

/// Local session metadata that discovery cannot judge, so its row is
/// Unavailable and no client starts.
pub fn uncertain(home: &Path, id: &SessionId, command: &str) {
    let sessions = home.join("sessions");
    fs::create_dir_all(&sessions).unwrap();
    let socket = home.join("absent.sock");
    // Unix cannot judge pid 0 without a Linux identity. Windows judges a
    // daemon by its pid and start time alone, and cannot prove this live
    // process dead.
    let (pid, start) = if cfg!(unix) {
        (0, 0)
    } else {
        let pid = std::process::id();
        let start = climon2_platform::process::start_time(pid).unwrap();
        (pid, start.expect("this process runs"))
    };
    let metadata: SessionMetadata = serde_json::from_value(serde_json::json!({
        "format_version": 1, "session_id": id.as_str(), "socket_path": socket,
        "daemon_pid": pid, "daemon_start_time": start, "command": command, "args": [],
        "cwd": home, "depth": 1, "created_at": "2026-11-28T10:00:00.000Z",
        "climon2_version": "0.1.0"
    }))
    .unwrap();
    fs::write(
        sessions.join(format!("{id}.pty")),
        metadata.to_json().unwrap(),
    )
    .unwrap();
}
