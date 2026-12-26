//! #1266 (CTL-05, LIM-02): a Ready, Resize, Focus or Set viewing that the
//! client library refuses because its operations are full goes to the
//! session once an answer frees room, as the latest one the session still
//! needs. A relay made from the link code plays the session's client and
//! its library: it holds every answer until the test gives it, so the test,
//! and no load, decides when the operations are full.

mod common;

use climon2_core::{native, protocol::TerminalSize};
use climon2_link::{HubStream, PublicKey, RelayStream, RequestRefused, client, client::Arguments};
use climon2_monitor::{
    Action, Canvas, Choice, Clock, Consumer, Drive, Event, Look, Monitor, Paste, Presence,
    SessionAt, Verdict, annotations::Change, toast::Toast,
};
use common::{give_up::wait_for, leaving::left_on, *};
use std::cell::Cell;

/// A consumer whose window has focus, presenting the selected session and
/// giving it room as the test sets them.
struct Presenting {
    presence: Cell<Presence>,
    size: Cell<(u16, u16)>,
}

impl Consumer for Presenting {
    fn presence(&self) -> Presence {
        self.presence.get()
    }

    fn focused(&self) -> bool {
        true
    }

    fn highlighted(&self, _: &[climon2_monitor::View]) -> Option<Option<SessionAt>> {
        None
    }

    fn size(&self) -> Option<TerminalSize> {
        let (cols, rows) = self.size.get();
        Some(TerminalSize { cols, rows })
    }

    fn fits(&self, _: &Toast) -> bool {
        true
    }

    fn obscures(&self, _: &Toast, _: Option<(u16, u16)>) -> bool {
        false
    }
}

/// A monitor, on a clock that stands still, that remembers one relay whose
/// played client holds its answers.
struct Held {
    /// The monitor's home, which must outlive it.
    _directory: climon2_test_home::TempHome,
    monitor: Monitor,
    consumer: Presenting,
    clock: Manual,
    relay: TestRelay,
    remote: SessionAt,
    /// The monitor's key for the relay.
    own: PublicKey,
    served: Served,
    /// How many requests the test has looked at.
    seen: usize,
    /// How many changes of title the session has made.
    laps: usize,
    /// How often the monitor said typed input may not have arrived.
    unconfirmed: usize,
    /// The restoration of the control period the session began last.
    restoration: u64,
}

impl Held {
    fn new() -> Self {
        let (directory, root) = home();
        let relay = TestRelay::answering(Streams::Holding);
        let (stored, own) = record(&relay, "buildbox");
        remember(&root, &[stored]);
        let served = relay.serve(own.public());
        let monitor = started_with(&root, CONFIG);
        served.say(session(1, "vim"));
        Self {
            _directory: directory,
            monitor,
            consumer: Presenting {
                presence: Cell::new(Presence::Viewed),
                size: Cell::new((80, 24)),
            },
            clock: Manual::new(),
            remote: SessionAt::remote(relay.identity.public(), id(1)),
            relay,
            own: own.public(),
            served,
            seen: 0,
            laps: 0,
            unconfirmed: 0,
            restoration: 1,
        }
    }

    /// One round of the consumer: a step, then a painted frame.
    fn round(&mut self) {
        let events = self.monitor.step(&self.clock, &self.consumer);
        let told = Event::Unconfirmed(self.remote.clone());
        self.unconfirmed += events.iter().filter(|event| **event == told).count();
        self.monitor.frame(self.clock.now(), &self.consumer);
        self.monitor.painted(&self.consumer);
    }

    /// Every request the relay has heard, in order.
    fn heard(&self) -> Vec<client::Request> {
        let request = |record: climon2_link::HubRecord| match record.record {
            HubStream::Request(request) => Some(request),
            _ => None,
        };
        self.served
            .heard()
            .into_iter()
            .filter_map(request)
            .collect()
    }

    /// Rounds until the relay has heard another request, which is
    /// `expected` ([`named`]).
    fn next(&mut self, expected: &str) -> client::Request {
        let request = wait_for(expected, || {
            self.round();
            self.heard().get(self.seen).cloned()
        });
        self.seen += 1;
        assert_eq!(named(&request), expected);
        request
    }

    /// The relay's library had no room for `request`.
    fn refuse(&self, request: &client::Request) {
        let refused = RequestRefused {
            request_id: request.id,
            code: native::FULL,
            error: client::Error {
                origin: native::ORIGIN_LIBRARY,
                code: "queue_full".into(),
                message: "the request does not fit".into(),
            },
        };
        self.served.send(1, RelayStream::RequestRefused(refused));
    }

    /// The session refused `request` without effect: a newer restoration
    /// had begun.
    fn overtaken(&self, request: &client::Request) {
        let response = client::Response {
            request_id: request.id,
            outcome: native::REJECTED,
            error: client::Error {
                origin: native::ORIGIN_DAEMON,
                code: "stale_restoration".into(),
                message: "a newer restoration has begun".into(),
            },
            answer: client::Answer::None,
        };
        self.data(client::Data::Response(response));
    }

    fn data(&self, data: client::Data) {
        let event = client::Event {
            generation: 1,
            data,
        };
        self.served.send(1, RelayStream::Event(event));
    }

    /// The session begins the next restoration of its control period,
    /// `columns` by `rows`: the credit its beginning takes.
    fn restores(&mut self, columns: u32, rows: u32) -> u32 {
        self.restoration += 1;
        let event = client::Event {
            generation: 1,
            data: client::Data::RestorationStart(client::Restoration {
                period: 1,
                restoration_id: self.restoration,
                geometry: client::Geometry { columns, rows },
            }),
        };
        let event = RelayStream::Event(event);
        let credit = u32::try_from(event.length()).unwrap();
        self.served.send(1, event);
        credit
    }

    /// The restoration begun is complete, and its Ready accepted.
    fn restored(&mut self) {
        let complete = client::Barrier {
            period: 1,
            restoration_id: self.restoration,
        };
        self.data(client::Data::RestorationComplete(complete));
        let ready = self.next("Ready");
        self.nothing_sent();
        self.accept(&ready);
    }

    /// The session accepted `request`, which frees its room.
    fn accept(&self, request: &client::Request) {
        for answer in accepting(request, 1) {
            self.served.send(1, answer);
        }
    }

    /// The monitor has applied everything the relay sent before this, and
    /// the relay has heard nothing new. On each lap the session changes its
    /// title, and the monitor shows it and grants its credit back. What the
    /// monitor sent on the first lap goes to its link at the latest with the
    /// second's commands, so before the third's credit.
    fn nothing_sent(&mut self) {
        for _ in 0..3 {
            self.lap();
        }
        let later = self.heard().split_off(self.seen);
        assert!(later.is_empty(), "sent before an answer: {later:?}");
    }

    /// One change of title, which the monitor shows and grants its credit
    /// back for.
    fn lap(&mut self) {
        let (title, credit) = self.retitle();
        wait_for("the title and its credit", || {
            self.round();
            let shown = self.monitor.rows()[0].label == title;
            (self.credited(credit) && shown).then_some(())
        });
        self.round();
    }

    /// The session changes its title, each longer than the last so that its
    /// credit is its own: the title and that credit.
    fn retitle(&mut self) -> (String, u32) {
        self.laps += 1;
        let title = "t".repeat(self.laps);
        let titled = client::Data::Title(client::Title {
            state: native::VALUE,
            value: title.as_bytes().to_vec(),
        });
        let event = RelayStream::Event(client::Event {
            generation: 1,
            data: titled,
        });
        let credit = u32::try_from(event.length()).unwrap();
        self.served.send(1, event);
        (title, credit)
    }

    /// Whether the monitor has granted `credit` back.
    fn credited(&self, credit: u32) -> bool {
        self.sent(&HubStream::Credit(credit))
    }

    /// Whether the monitor has closed the session's stream.
    fn closed(&self) -> bool {
        self.sent(&HubStream::Close)
    }

    /// Whether the relay has heard `record`.
    fn sent(&self, record: &HubStream) -> bool {
        let heard = self.served.heard();
        heard.iter().any(|heard| heard.record == *record)
    }

    /// Until the restoration is applied, with neither the Resize nor the
    /// Ready answered: gives both.
    fn granted(&mut self) -> (client::Request, client::Request) {
        self.next("Open");
        self.next("Take control");
        (self.next("Resize 80x24"), self.next("Ready"))
    }

    /// [`Held::granted`], then both answered: gives the Focus and the Set
    /// viewing that follow, unanswered.
    fn ready(&mut self) -> (client::Request, client::Request) {
        let (resize, ready) = self.granted();
        self.accept(&resize);
        self.accept(&ready);
        (self.next("Focus 1"), self.next("Viewing 1"))
    }

    /// [`Held::ready`], then everything answered.
    fn settled(&mut self) {
        let (focus, viewing) = self.ready();
        self.accept(&focus);
        self.accept(&viewing);
        self.nothing_sent();
    }

    /// The relay drops the link and takes the next one.
    fn relink(&mut self) {
        let next = self.relay.serve(self.own);
        std::mem::replace(&mut self.served, next).drop_link();
        self.served.say(session(1, "vim"));
        self.seen = 0;
    }

    /// Leaves, as a monitor whose sessions ended cleanly does. A shutdown
    /// first waits for the answer to typing the session has accepted, and
    /// here no time passes that would end that wait: the test has given
    /// each such answer.
    fn leave(mut self) {
        assert_eq!(leave(&mut self.monitor), Verdict::Clean);
    }

    fn act(&mut self, action: Action) {
        self.monitor.act(action, self.clock.now(), &self.consumer);
    }

    fn typed(&mut self, bytes: &[u8]) {
        self.act(Action::Drive(Drive::Input(bytes.to_vec())));
    }

    fn pointed(&mut self, bytes: &[u8]) {
        self.act(Action::Drive(Drive::Pointer(bytes.to_vec())));
    }

    /// How many rows back the selected session's view is scrolled.
    fn scrolled(&self) -> usize {
        let rows = self.monitor.rows();
        match self.monitor.session(&rows).unwrap().canvas {
            Canvas::View(view) => view.scrolled(),
            _ => panic!("the session is not shown"),
        }
    }

    /// The selected session's error slot.
    fn error(&self) -> Option<String> {
        let rows = self.monitor.rows();
        let session = self.monitor.session(&rows)?;
        session.error.map(str::to_owned)
    }

    /// The next request is `expected`, which the session accepts.
    fn accepts(&mut self, expected: &str) {
        let request = self.next(expected);
        self.accept(&request);
    }

    /// A resize restores the session again in its control period, from
    /// beginning to Ready, and the monitor views and focuses it again.
    fn restored_again(&mut self) {
        self.restores(80, 23);
        self.accepts("Viewing 0");
        self.restored();
        self.accepts("Focus 1");
        self.accepts("Viewing 1");
        self.nothing_sent();
    }

    /// As many keys typed as the monitor lets wait for their answers, none
    /// answered.
    fn filled(&mut self) -> Vec<client::Request> {
        let limits = climon2_core::config::Limits::default().library();
        let most = limits.request_records + limits.operations;
        let key = |_| {
            self.typed(b"k");
            self.next("Input k")
        };
        (0..most).map(key).collect()
    }

    /// A whole paste, in one part.
    fn pasted(&mut self, bytes: &[u8]) {
        self.act(Action::Drive(Drive::Paste(Paste {
            starts: true,
            bytes: bytes.to_vec(),
            ends: true,
        })));
    }

    /// Gives the session `cols` by `rows`.
    fn resize(&mut self, cols: u16, rows: u16) {
        self.consumer.size.set((cols, rows));
        self.act(Action::Drive(Drive::Resize));
    }
}

/// A request as `<name> <value>`.
fn named(request: &client::Request) -> String {
    match &request.arguments {
        Arguments::Open(_) => "Open".into(),
        Arguments::TakeControl(_) => "Take control".into(),
        Arguments::Ready(_) => "Ready".into(),
        Arguments::Resize(resize) => {
            format!(
                "Resize {}x{}",
                resize.geometry.columns, resize.geometry.rows
            )
        }
        Arguments::Focus(flag) => format!("Focus {}", flag.value),
        Arguments::Viewing(flag) => format!("Viewing {}", flag.value),
        Arguments::Input(input) => format!("Input {}", input.bytes.escape_ascii()),
        Arguments::Acknowledge(_) => "Acknowledge".into(),
        Arguments::Break(_) => "Break".into(),
        Arguments::SetAnnotations(_) => "Set annotations".into(),
        other => format!("{other:?}"),
    }
}

/// CTL-05 and LIM-02 (#1266): a Ready that finds the operations full waits
/// for an answer, and goes again once one frees room.
/// The tests' barrier (#1704): while the relay holds a request's answer,
/// however many rounds run, the monitor never says every request is
/// answered; once the relay answers it, two rounds agree that nothing is in
/// flight.
#[test]
fn the_barrier_waits_for_each_answer_the_relay_holds() {
    let mut held = Held::new();
    let (focus, viewing) = held.ready();
    held.accept(&focus);
    for _ in 0..3 {
        held.lap();
        assert_eq!(held.monitor.answered(), None, "Viewing 1 is held");
    }
    held.accept(&viewing);
    let clock = held.clock.clone();
    let consumer = &held.consumer;
    quiet(&mut held.monitor, |monitor| {
        monitor.step(&clock, consumer);
        monitor.frame(clock.now(), consumer);
        monitor.painted(consumer);
    });
    assert!(held.monitor.answered().is_some());
    held.leave();
}

#[test]
fn a_refused_ready_goes_again_once_an_answer_frees_room() {
    let mut held = Held::new();
    let (resize, ready) = held.granted();
    held.refuse(&ready);
    held.nothing_sent();
    held.accept(&resize);
    held.next("Ready");
    held.nothing_sent();
    held.leave();
}

/// FOC-01 and LIM-02 (#1266): so does a Focus.
#[test]
fn a_refused_focus_goes_again_once_an_answer_frees_room() {
    let mut held = Held::new();
    let (focus, viewing) = held.ready();
    held.refuse(&focus);
    held.nothing_sent();
    held.accept(&viewing);
    held.next("Focus 1");
    held.nothing_sent();
    held.leave();
}

/// STA-08 and LIM-02 (#1266): so does a Set viewing, here one that says the
/// session is no longer viewed.
#[test]
fn a_refused_set_viewing_goes_again_once_an_answer_frees_room() {
    let mut held = Held::new();
    held.settled();
    held.consumer.presence.set(Presence::Glanced);
    let focus = held.next("Focus 0");
    let viewing = held.next("Viewing 0");
    held.refuse(&viewing);
    held.nothing_sent();
    held.accept(&focus);
    held.next("Viewing 0");
    held.nothing_sent();
    held.leave();
}

/// CTL-05, COM-03 and LIM-02 (#1266): so does a Resize, as the size the
/// session has by then, never the one refused. Typing refused beside it is
/// shown as not sent, and does not go again by itself.
#[test]
fn a_refused_resize_goes_again_as_the_latest_size_and_typing_never_does() {
    let mut held = Held::new();
    held.settled();
    held.typed(b"a");
    let input = held.next("Input a");
    held.resize(100, 30);
    let resize = held.next("Resize 100x30");
    held.typed(b"b");
    let lost = held.next("Input b");
    held.refuse(&resize);
    held.refuse(&lost);
    held.nothing_sent();
    assert_eq!(
        held.error().as_deref(),
        Some(
            "Input not sent (1 bytes; earlier input was accepted): \
             queue_full: the request does not fit"
        )
    );
    held.resize(90, 20);
    held.nothing_sent();
    held.accept(&input);
    held.next("Resize 90x20");
    held.nothing_sent();
    held.leave();
}

/// LIM-02 (#2237): giving the session the focus back from the sessions
/// drawer sends a Focus, a Set viewing and an Acknowledge. A key typed
/// before they are answered, and refused because they fill the operations,
/// is shown as not sent, also once they are answered, and does not go again
/// by itself. The next key goes.
#[test]
fn a_key_refused_beside_what_a_return_from_the_drawer_sends_is_shown() {
    let mut held = Held::new();
    held.settled();
    held.consumer.presence.set(Presence::Glanced);
    for expected in ["Focus 0", "Viewing 0"] {
        let request = held.next(expected);
        held.accept(&request);
    }
    held.nothing_sent();

    held.act(Action::Look(Look::Acknowledge));
    held.consumer.presence.set(Presence::Viewed);
    let returned = ["Focus 1", "Viewing 1", "Acknowledge"].map(|name| held.next(name));
    held.typed(b"z");
    let lost = held.next("Input z");
    held.refuse(&lost);
    held.nothing_sent();
    for request in &returned {
        held.accept(request);
    }
    held.nothing_sent();
    let why = "Input not sent (1 bytes; earlier input was accepted): \
               queue_full: the request does not fit";
    assert_eq!(held.error().as_deref(), Some(why));
    held.typed(b"y");
    let next = held.next("Input y");
    held.accept(&next);
    held.leave();
}

/// LIM-02 (#1266): the answer to a save of the session's annotations frees
/// room too.
#[test]
fn the_answer_to_a_save_frees_room_for_a_refused_resize() {
    let mut held = Held::new();
    held.settled();
    let change = Change::new(None, Some(None), None).unwrap();
    held.act(Action::Annotate(held.remote.clone(), change));
    let save = held.next("Set annotations");
    held.resize(100, 30);
    let resize = held.next("Resize 100x30");
    held.refuse(&resize);
    held.nothing_sent();
    held.accept(&save);
    held.next("Resize 100x30");
    held.leave();
}

/// LIM-02 (#1266): with no other request unanswered, no answer is to come
/// that frees room, so a refused Resize does not wait: it is shown, and that
/// size does not go again by itself.
#[test]
fn a_refusal_with_nothing_unanswered_is_shown_and_does_not_wait() {
    let mut held = Held::new();
    held.settled();
    held.resize(100, 30);
    let resize = held.next("Resize 100x30");
    held.refuse(&resize);
    held.nothing_sent();
    let why = "queue_full: the request does not fit";
    assert_eq!(held.error().as_deref(), Some(why));
    held.resize(90, 20);
    held.next("Resize 90x20");
    held.leave();
}

/// CTL-05 (#1266): nothing goes again that the session no longer needs:
/// once its link has ended, the next one starts with Open and control.
#[test]
fn nothing_refused_goes_again_over_the_next_link() {
    let mut held = Held::new();
    let (_, ready) = held.granted();
    held.refuse(&ready);
    held.nothing_sent();
    held.relink();
    held.granted();
    held.nothing_sent();
    held.leave();
}

/// CTL-05 (#1919): a resize restores the session again in its control
/// period. A key the session refused because that restoration had begun and
/// one typed until it takes input go together under it, in order, once. A
/// mouse report refused so, or made meanwhile, never does. While a modal
/// covers the session, or before its period first takes input, no key is
/// for it.
#[test]
fn keys_a_resizes_restoration_overtakes_go_under_it_and_mouse_reports_do_not() {
    let mut held = Held::new();
    let (first, ready) = held.granted();
    assert!(held.monitor.typing(&held.consumer).is_none());
    held.typed(b"early");
    for request in [&first, &ready] {
        held.accept(request);
    }
    for expected in ["Focus 1", "Viewing 1"] {
        let request = held.next(expected);
        held.accept(&request);
    }
    held.nothing_sent();

    held.resize(100, 30);
    let resize = held.next("Resize 100x30");
    held.accept(&resize);
    held.typed(b"a");
    held.pointed(b"m");
    let (key, report) = (held.next("Input a"), held.next("Input m"));
    held.restores(100, 30);
    let hidden = held.next("Viewing 0");
    held.accept(&hidden);
    held.nothing_sent();
    assert!(held.monitor.taking(&held.consumer).is_none());
    assert!(held.monitor.typing(&held.consumer).is_some());
    held.typed(b"b");
    held.pointed(b"n");
    held.consumer.presence.set(Presence::Covered);
    assert!(held.monitor.typing(&held.consumer).is_none());
    held.typed(b"covered");
    held.consumer.presence.set(Presence::Viewed);
    held.overtaken(&key);
    held.overtaken(&report);
    held.nothing_sent();

    held.restored();
    let kept = held.next("Input ab");
    held.accept(&kept);
    let Arguments::Input(input) = &kept.arguments else {
        unreachable!("named as input");
    };
    assert_eq!(input.authority.restoration_id, 2);
    held.next("Focus 1");
    held.next("Viewing 1");
    held.typed(b"c");
    let last = held.next("Input c");
    held.accept(&last);
    held.nothing_sent();
    assert_eq!(held.error(), None);
    held.leave();
}

/// EXT-01 (#2234): a shutdown that begins while the session has yet to
/// answer a key goes on taking in what the session sends, and closes its
/// stream only once the answer has come, however long a slow machine takes
/// over it; then it is clean. Only the shutdown's own clock, which stands
/// still here, would end that wait.
#[test]
fn a_shutdown_waits_for_a_keys_late_answer_and_is_clean() {
    let mut held = Held::new();
    held.settled();
    held.typed(b"a");
    let key = held.next("Input a");
    held.monitor.shut_down();
    wait_for("the session waited for", || {
        (held.monitor.waiting(Standing.now()) == Some(1)).then_some(())
    });
    // A closed stream grants no credit, so each credit is a round of the
    // shutdown that still waited for the key's answer.
    for _ in 0..3 {
        let (_, credit) = held.retitle();
        wait_for("the title's credit, or the stream's end", || {
            (held.credited(credit) || held.closed()).then_some(())
        });
        assert!(!held.closed(), "closed before the key was answered");
    }
    held.accept(&key);
    assert_eq!(
        left_on(&mut held.monitor, &Standing),
        Verdict::Clean,
        "the key was answered"
    );
    assert!(held.closed());
}

/// #2114: a session whose client fell behind restores it again in the same
/// control period, at the same size. Keys typed meanwhile go once, in
/// order, as soon as that restoration is ready, and nothing is said of
/// them.
#[test]
fn keys_typed_while_the_session_is_restored_again_go_once_it_is_ready() {
    let mut held = Held::new();
    held.settled();
    held.typed(b"a");
    let sent = held.next("Input a");
    held.restores(80, 23);
    let hidden = held.next("Viewing 0");
    held.accept(&hidden);
    held.typed(b"b");
    held.typed(b"c");
    held.accept(&sent);
    held.nothing_sent();
    held.restored();
    let kept = held.next("Input bc");
    held.accept(&kept);
    held.next("Focus 1");
    held.next("Viewing 1");
    held.nothing_sent();
    assert_eq!(held.unconfirmed, 0);
    held.leave();
}

/// #2114: a paste under way as the session is restored again is cut, and
/// the monitor says once that input may not have arrived.
#[test]
fn a_paste_cut_by_a_restoration_is_told() {
    let mut held = Held::new();
    held.settled();
    let part = |starts, bytes: &[u8]| {
        Action::Drive(Drive::Paste(Paste {
            starts,
            bytes: bytes.to_vec(),
            ends: !starts,
        }))
    };
    held.act(part(true, b"first"));
    let sent = held.next("Input first");
    held.accept(&sent);
    held.restores(80, 23);
    let hidden = held.next("Viewing 0");
    held.accept(&hidden);
    held.act(part(false, b"rest"));
    held.nothing_sent();
    assert_eq!(held.unconfirmed, 1);
    held.leave();
}

/// #2114: when the link is lost, keys sent and not answered and keys kept
/// for a restoration may not have arrived. The monitor says so once, and
/// never sends them over the next link. With nothing outstanding it says
/// nothing.
#[test]
fn keys_unconfirmed_as_the_link_is_lost_are_told_and_never_sent_again() {
    for (sent, kept) in [(true, false), (false, true), (true, true), (false, false)] {
        let mut held = Held::new();
        held.settled();
        if sent {
            held.typed(b"s");
            held.next("Input s");
        }
        if kept {
            held.restores(80, 23);
            held.next("Viewing 0");
            held.typed(b"k");
        }
        held.relink();
        held.settled();
        let told = usize::from(sent || kept);
        assert_eq!(held.unconfirmed, told, "sent {sent}, kept {kept}");
        held.leave();
    }
}

/// What the error slot says of `bytes` refused by the relay's library.
fn not_sent(bytes: usize) -> String {
    format!(
        "Input not sent ({bytes} bytes; earlier input was accepted): \
         queue_full: the request does not fit"
    )
}

/// The three messages that say input was lost for want of room.
#[derive(Clone, Copy, Debug)]
enum Loss {
    /// A key the session's client had no room for.
    Key,
    /// More typed during a restoration than the monitor keeps.
    Kept,
    /// A paste the monitor had no room for.
    Paste,
}

const LOSSES: [Loss; 3] = [Loss::Key, Loss::Kept, Loss::Paste];

impl Loss {
    /// Loses input as this says, outside a restoration but for
    /// [`Loss::Kept`], which only one brings: the message shown.
    fn lose(self, held: &mut Held) -> String {
        match self {
            Self::Key => {
                held.typed(b"z");
                let lost = held.next("Input z");
                held.refuse(&lost);
            }
            Self::Kept => {
                held.restores(80, 23);
                held.accepts("Viewing 0");
                held.typed(&[b'k'; (64 << 10) + 1]);
                held.restored();
                held.accepts("Focus 1");
                held.accepts("Viewing 1");
            }
            Self::Paste => {
                let keys = held.filled();
                held.pasted(b"pasted");
                held.nothing_sent();
                for key in &keys {
                    held.accept(key);
                }
            }
        }
        held.nothing_sent();
        self.message()
    }

    fn message(self) -> String {
        match self {
            Self::Key => not_sent(1),
            Self::Kept => "Input not sent (65537 bytes; earlier input was accepted): \
                           the session is being restored"
                .into(),
            Self::Paste => "Paste truncated".into(),
        }
    }
}

/// COM-03 and INP-03 (#2244): what says that input was lost stays through
/// every restoration of the control period the input was lost in.
#[test]
fn a_loss_said_before_a_restoration_stays_through_every_one_of_its_period() {
    for loss in LOSSES {
        let mut held = Held::new();
        held.settled();
        let message = loss.lose(&mut held);
        assert_eq!(held.error(), Some(message.clone()), "{loss:?}");
        for _ in 0..2 {
            held.restored_again();
            assert_eq!(held.error(), Some(message.clone()), "{loss:?}");
        }
        held.leave();
    }
}

/// COM-03 (#2244): a key on its way as a restoration began, and then
/// refused for want of room, is said to be lost, whether or not another
/// request is still to be answered. It does not go again by itself, and the
/// message stays.
#[test]
fn a_key_refused_once_a_restoration_has_begun_is_said_to_be_lost() {
    for beside in [true, false] {
        let mut held = Held::new();
        held.settled();
        held.typed(b"z");
        let lost = held.next("Input z");
        held.restores(100, 30);
        let hidden = held.next("Viewing 0");
        if !beside {
            held.accept(&hidden);
        }
        held.nothing_sent();
        assert_eq!(held.error(), None);
        held.refuse(&lost);
        held.nothing_sent();
        assert_eq!(held.error(), Some(not_sent(1)), "beside {beside}");
        if beside {
            held.accept(&hidden);
        }
        held.restored();
        held.accepts("Focus 1");
        held.accepts("Viewing 1");
        held.nothing_sent();
        assert_eq!(held.error(), Some(not_sent(1)), "beside {beside}");
        held.restored_again();
        assert_eq!(held.error(), Some(not_sent(1)), "beside {beside}");
        held.leave();
    }
}

/// INP-03 (#2244): so is a paste the monitor's own limit refuses after the
/// session has begun a restoration the monitor is yet to hear of. The
/// credit for that beginning says that the monitor has it in line before the
/// refusal.
#[test]
fn a_paste_refused_once_a_restoration_has_begun_is_said_to_be_truncated() {
    let mut held = Held::new();
    held.settled();
    let keys = held.filled();
    let credit = held.restores(100, 30);
    wait_for("the beginning's credit", || {
        held.credited(credit).then_some(())
    });
    held.pasted(b"pasted");
    held.nothing_sent();
    let truncated = || Some("Paste truncated".to_owned());
    assert_eq!(held.error(), truncated());
    for key in &keys {
        held.accept(key);
    }
    held.accepts("Viewing 0");
    held.restored();
    held.accepts("Focus 1");
    held.accepts("Viewing 1");
    held.nothing_sent();
    assert_eq!(held.error(), truncated());
    held.leave();
}

/// COM-03 and INP-03 (#2244): a newer message takes the place of one that
/// says input was lost, and stays in its turn.
#[test]
fn a_newer_message_takes_a_losss_place() {
    for loss in LOSSES {
        let mut held = Held::new();
        held.settled();
        loss.lose(&mut held);
        held.typed(b"new");
        let lost = held.next("Input new");
        held.refuse(&lost);
        held.nothing_sent();
        assert_eq!(held.error(), Some(not_sent(3)), "{loss:?}");
        held.restored_again();
        assert_eq!(held.error(), Some(not_sent(3)), "{loss:?}");
        held.leave();
    }
}

/// COM-03 and INP-03 (#2244): selecting the session again ends a message
/// that says input was lost, and so does the end of its control period.
#[test]
fn a_loss_is_said_until_the_session_is_selected_again_or_its_period_ends() {
    for loss in LOSSES {
        let mut held = Held::new();
        held.settled();
        loss.lose(&mut held);
        held.act(Action::Choose(Choice::Select(held.remote.clone())));
        assert_eq!(held.error(), None, "{loss:?}");
        held.next("Take control");
        held.leave();

        let mut held = Held::new();
        held.settled();
        let message = loss.lose(&mut held);
        assert_eq!(held.error(), Some(message), "{loss:?}");
        held.data(client::Data::Revoked(client::Revoked {
            period: 1,
            restoration_id: held.restoration,
            reason: native::TAKEOVER,
        }));
        held.nothing_sent();
        assert_eq!(held.error(), None, "{loss:?}");
        held.leave();
    }
}

/// INP-07 (#2295): Ctrl+Break goes to the session taking input, after the
/// keys typed before it and before those typed after, under the authority
/// they went under. Its answer leaves nothing in the session's error slot,
/// a refusal included: a console without Ctrl+Break has nothing to do.
#[test]
fn inp_07_ctrl_break_goes_to_the_session_between_the_keys_around_it() {
    let mut held = Held::new();
    held.settled();
    held.typed(b"a");
    held.act(Action::Drive(Drive::Break));
    held.typed(b"b");
    let [before, stop, after] = ["Input a", "Break", "Input b"].map(|name| held.next(name));
    let (Arguments::Input(input), Arguments::Break(authority)) =
        (&before.arguments, &stop.arguments)
    else {
        unreachable!("named as an input and a Break");
    };
    assert_eq!(*authority, input.authority);
    held.accept(&before);
    held.refuse(&stop);
    held.accept(&after);
    held.nothing_sent();
    assert_eq!(held.error(), None);
    held.leave();
}

/// INP-07 (#2295): while no session takes input, because a dialog covers it
/// or its restoration is under way, Ctrl+Break is dropped and never kept
/// for later.
#[test]
fn inp_07_ctrl_break_without_a_session_taking_input_is_dropped() {
    let mut held = Held::new();
    held.settled();
    held.consumer.presence.set(Presence::Covered);
    held.act(Action::Drive(Drive::Break));
    held.consumer.presence.set(Presence::Viewed);
    held.nothing_sent();
    held.restores(80, 23);
    held.accepts("Viewing 0");
    held.act(Action::Drive(Drive::Break));
    held.restored();
    held.accepts("Focus 1");
    held.accepts("Viewing 1");
    held.nothing_sent();
    held.leave();
}

/// INP-07 (#2295): Ctrl+Break over scrolled-back history returns the view
/// to the live screen, as a key does.
#[test]
fn inp_07_ctrl_break_returns_scrolled_history_to_the_live_screen() {
    let mut held = Held::new();
    held.settled();
    held.data(client::Data::Display(client::Display {
        authority: client::Barrier {
            period: 1,
            restoration_id: 1,
        },
        bytes: b"line\r\n".repeat(40),
    }));
    held.nothing_sent();
    held.act(Action::Look(Look::Scroll(3)));
    assert_eq!(held.scrolled(), 3);
    held.act(Action::Drive(Drive::Break));
    assert_eq!(held.scrolled(), 0);
    held.accepts("Break");
    held.nothing_sent();
    held.leave();
}
