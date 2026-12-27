//! LIM-15 (#2127; ADR 0019): a relay that leaves one stream because it
//! fell behind first yields the session, if its client controls it, as it
//! does when a whole link ends. A packaged relay runs with real session
//! daemons behind it; a packaged hub monitor in a home of its own links to
//! it at the Pair layer, and stand-ins made from the link code at the
//! Relay layer. A holder of the monitor library that retakes, as a web
//! view is, has such a session back by itself (#2139): the library runs in
//! this process on a hub's home, linked to the packaged relay.
//!
//! What a Yield does and a Leave alone does not is the session daemon's
//! rule: a Yield promotes nobody and starts no control period. Both
//! scenarios hold the relay to that effect, so neither passes on a relay
//! that only records a Yield in its log.
//!
//! Nothing here waits on real time. In a test build the relay's clock
//! stands still and the scenario moves it to the millisecond the stream
//! falls behind at; a release archive's relay reads no hook and keeps real
//! time.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_core::{
    config::MonitorConfig,
    diagnostics::{CappedWriter, Filter, dispatch},
    layout::HomeLayout,
    protocol::TerminalSize,
};
use climon2_link::{
    Advertisement, EndReason, HubClose, HubEnd, HubRecord, HubStream, Next, OpenStream,
    RelayRecord, RelayStream, StreamEnded, client, drive,
};
use climon2_monitor::{
    Action, Canvas, Choice, Clock, Consumer, Control, Event, HolderId, Inputs, Monitor, Presence,
    Returning, SessionAt, SessionState, System, Verdict,
    toast::{Timings, Toast},
};
use climon2_test_term::{give_up, hook_clock::StillClock};
use nix::{
    sys::signal::{Signal, kill},
    unistd::Pid,
};
use serde_json::{Value, json};
use std::{
    cell::Cell,
    fs, io,
    net::TcpStream,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant, SystemTime},
};
use support::{
    Package,
    falling::{
        Dialled, Reader, STALL_MS, Seeded, asking, dialling_listing, falls_behind_again,
        monitor_process, relay_limits,
    },
    kill_session,
    library::no_library,
    pair::{RelayHome, StillLinks, hub_monitor_in, leave, logged, pair, rename, says, times},
    remote::{enter, finish, local_monitor, shows, watched},
};

/// What the relay logs for each session it yields as its stream falls
/// behind, and for each stream that does.
const YIELDED: &str = "session yielded as its stream fell behind";
/// A run report's Leave confirmed by the session daemon, as the client
/// interface numbers it.
const LEAVE_CONFIRMED: u32 = 2;
/// The first credit of a stand-in's stream, which it never adds to: room
/// for every answer and for a restoration, and a quarter of one flood.
const CREDIT: u32 = 1_048_576;

/// A kept session titled Flood on `relay`'s machine that reports
/// `working` and, each time the next of `$HOME/go0`, `$HOME/go1` and so
/// on exists, writes 4 MB at once and then `FLOODED` with that number. Its
/// daemon reads a clock nothing advances ([`support::remote::kept`]), so
/// it never drops a client for taking no progress, and 4 MB is well
/// within what it queues for one client: how fast the machine runs never
/// decides whether the daemon drops the relay's client before the relay's
/// stream falls behind.
fn flooding(relay: &RelayHome) -> String {
    let script = "printf '\\033]7501;state=working\\033\\\\'; printf '\\033]2;Flood\\007'; \
         n=0; while :; do if [ -e \"$HOME/go$n\" ]; then \
         head -c 4000000 /dev/zero | tr '\\0' x; printf '\\r\\nFLOODED %s\\r\\n' \"$n\"; \
         n=$((n+1)); fi; sleep 0.05; done";
    support::remote::kept(&relay.package, script)
}

/// Has the Flood session of `relay`'s machine write its flood `nth`.
fn flood(relay: &RelayHome, nth: usize) {
    let go = relay.package.isolation.home().join(format!("go{nth}"));
    fs::write(go, b"").unwrap();
}

/// Waits until the daemon of `package`'s session `id` reports `expected`
/// as its state. `c2 list` leaves out a session whose busy daemon misses
/// its probe (#1547), so one look proves nothing: it looks until the
/// state is there.
fn state_is(package: &Package, id: &str, expected: &Value) {
    let state = || {
        let listed = package.list();
        let session = listed.iter().find(|session| session["session_id"] == id);
        session.map(|session| session["state"].clone())
    };
    if give_up::poll_for(|| (state().as_ref() == Some(expected)).then_some(())).is_none() {
        panic!("{id} is {:?}, not {expected}", state());
    }
}

/// What the session daemon says of a session with no attachment and no
/// controller: a monitor's passive connection is no attachment.
fn free() -> Value {
    json!({"lifecycle": "detached", "attachments": 0, "controlled": false})
}

/// What the session daemon says of a session its one attachment
/// controls.
fn controlled() -> Value {
    json!({"lifecycle": "attached", "attachments": 1, "controlled": true})
}

/// In a test build, moves the still `clock` of the relay in the home
/// `relay` until the `nth` stream of `flood` has fallen behind, at the
/// millisecond its events have waited three quarters of
/// `deadlines.delivery_stall_ms` in a wait that lasts with such a `reader`
/// ([`falls_behind_again`]). Then, and against a release archive in real
/// time, waits until the relay has ended that stream: it has left the
/// session by then.
fn left_behind(
    relay: &Package,
    clock: Option<&StillClock>,
    (flood, nth): (&str, usize),
    reader: Reader,
) {
    if let Some(clock) = clock {
        falls_behind_again(relay, clock, (flood, nth), reader);
    }
    let ended = format!("session stream ended session={flood} ");
    says(relay, "relay-", &ended, nth);
}

/// The one local monitor's process on `package`'s machine.
fn local_process(package: &Package) -> Pid {
    let monitors = package.monitor_pids();
    assert_eq!(monitors.len(), 1, "{monitors:?}");
    Pid::from_raw(monitors[0])
}

/// LIM-15 at the Pair and Fault layers: the hub monitor shows and
/// controls Flood. A local monitor on the relay's machine shows Other, so
/// its connection to Flood is a passive one. Both monitors are then
/// stopped: the hub monitor reads nothing and grants no credit, as over a
/// link that carries nothing, and the local monitor can do nothing about
/// what the session daemon makes of its connection. Flood floods, and its
/// stream falls behind.
///
/// The relay yields Flood before it leaves it, so the session daemon
/// promotes nobody: Flood has no attachment and no controller. A relay
/// that only left, or only logged a Yield, would have the local monitor's
/// passive connection promoted to controller, which that monitor, stopped,
/// cannot give up. Resumed, the hub monitor reopens the stream by its
/// passive retry, takes control of the session it shows again, and shows
/// what the session wrote meanwhile.
#[test]
fn lim_15_a_controlled_stream_that_falls_behind_is_yielded_before_it_is_left() {
    let hub = Package::new();
    let links = StillLinks::new(&hub);
    let config = relay_limits(json!({"deadlines": {"delivery_stall_ms": STALL_MS}}));
    let mut relay = RelayHome::start_configured_with(&config, &links.relay_hook());
    let flooded = flooding(&relay);
    watched(&relay.package, "Other");
    let mut local = local_monitor(&relay.package);
    enter(&mut local, "Other");
    shows(&mut local, "SIZE 27 110");
    state_is(&relay.package, &flooded, &free());
    pair(&hub, &mut relay);
    rename(&hub, &["yak"]);
    let mut monitor = hub_monitor_in(&hub, json!({}), &links.monitor());
    enter(&mut monitor, "Flood");
    state_is(&relay.package, &flooded, &controlled());

    let stopped = [local_process(&relay.package), monitor_process(&hub)];
    for process in stopped {
        kill(process, Signal::SIGSTOP).unwrap();
    }
    flood(&relay, 0);
    left_behind(
        &relay.package,
        links.relay_clock(),
        (&flooded, 1),
        Reader::Stalls,
    );
    state_is(&relay.package, &flooded, &free());
    assert_eq!(times(&relay.package, "relay-", YIELDED), 1);

    kill(stopped[1], Signal::SIGCONT).unwrap();
    state_is(&relay.package, &flooded, &controlled());
    shows(&mut monitor, "FLOODED 0");
    assert_eq!(times(&relay.package, "relay-", YIELDED), 1);

    kill(stopped[0], Signal::SIGCONT).unwrap();
    leave(monitor);
    local.send("\x1dx").unwrap();
    assert_eq!(local.wait_exit().unwrap(), 0, "{}", local.screen());
    kill_session(&relay.package, &flooded);
    finish(&relay.package);
    relay.stop();
    hub.assert_clean();
}

/// What a stand-in hub monitor heard on its one stream: each answer, in
/// order, and the Stream ended, if the stream ended while it listened.
struct Heard {
    answers: Vec<client::Answer>,
    ended: Option<StreamEnded>,
}

impl Heard {
    /// The control period the stand-in's request for control was granted.
    fn period(&self) -> u64 {
        match &self.answers[1] {
            client::Answer::Acquired(granted) | client::Answer::Retaken(granted) => granted.period,
            other => panic!("{other:?} grants nothing"),
        }
    }

    /// Holds that the stream ended as fallen behind, its client's Leave
    /// confirmed, asking for the hub monitor's passive retry (LIM-11).
    fn fell_behind(&self) {
        let ended = self.ended.as_ref().expect("the stream to end");
        assert_eq!(ended.reason, EndReason::FellBehind, "{ended:?}");
        assert_eq!(ended.leave, LEAVE_CONFIRMED, "{ended:?}");
        let passive = climon2_core::native::RETRY_PASSIVE;
        assert_eq!(ended.retry, passive, "{ended:?}");
    }
}

/// A stand-in hub monitor, paired as `hub`, whose Hello lists the link
/// capabilities `listed`, plays one link to `relay`. It opens stream 1
/// for `session` in the connection generation `generation`, with
/// [`CREDIT`] and no more, asks monitor Open with the `yield-v1` family
/// as request 1, and then asks `control` as request 2. Once that is
/// granted, the session floods ([`flood`], flood `nth`), and the stand-in
/// reads on until the stream ends. An answer that grants nothing ends the
/// stand-in's link at once, dropped without a Close as a lost link ends.
fn stand_in(
    (hub, relay): (&Package, &RelayHome),
    (session, generation): ([u8; 16], u64),
    listed: &[&str],
    (control, nth): (client::Arguments, usize),
) -> Heard {
    let mut end = dialling_listing(hub, listed);
    let open = client::Open {
        mode: 1,
        geometry: client::Geometry {
            columns: 0,
            rows: 0,
        },
        required: vec!["daemon-wire-v1".into(), "monitor-v1".into()],
        optional: vec!["yield-v1".into()],
    };
    let mut requests = vec![asking(2, control), asking(1, client::Arguments::Open(open))];
    let mut heard = Heard {
        answers: Vec::new(),
        ended: None,
    };
    let mut asked = false;
    let opened = Cell::new(false);
    let between = |end: &mut HubEnd| {
        let records = end.records();
        let replied = [Next::Wait, Next::Step][usize::from(!records.is_empty())];
        for record in records {
            match record {
                RelayRecord::Advertisement(Advertisement::Session(advertised))
                    if advertised.id == session && !asked =>
                {
                    asked = true;
                    let record = HubStream::Open(OpenStream {
                        session,
                        generation,
                        credit: CREDIT,
                    });
                    end.send(&HubRecord { stream: 1, record }).unwrap();
                }
                RelayRecord::Stream {
                    stream: 1,
                    record: RelayStream::Opened(_),
                } => {
                    opened.set(true);
                    end.send(&requests.pop().expect("opened once")).unwrap();
                }
                RelayRecord::Stream {
                    stream: 1,
                    record: RelayStream::Ended(ended),
                } => {
                    heard.ended = Some(ended);
                    end.close(HubClose::Disconnected).unwrap();
                    return Ok(Next::Step);
                }
                RelayRecord::Stream {
                    stream: 1,
                    record: RelayStream::Event(event),
                } => {
                    let client::Data::Response(response) = &event.data else {
                        continue;
                    };
                    heard.answers.push(response.answer.clone());
                    if let Some(request) = requests.pop() {
                        end.send(&request).unwrap();
                        continue;
                    }
                    let granted = matches!(
                        response.answer,
                        client::Answer::Acquired(_) | client::Answer::Retaken(_)
                    );
                    if !granted {
                        return Ok(Next::Stop);
                    }
                    flood(relay, nth);
                }
                _ => {}
            }
        }
        Ok(replied)
    };
    let stream = TcpStream::connect(relay.listen()).unwrap();
    let mut wire = Dialled::new((stream, relay.link_clock()), &opened, None);
    drive(&mut end, &mut wire, &mut Seeded(1), between).unwrap();
    heard
}

/// [`stand_in`], while the relay's still `clock`, if it has one, is moved
/// until the `nth` stream of `flooded` has fallen behind
/// ([`left_behind`]).
fn starved(
    link: (&Package, &RelayHome),
    clock: Option<&StillClock>,
    (flooded, generation): (&str, u64),
    listed: &[&str],
    control: client::Arguments,
) -> Heard {
    let session = flooded.parse::<climon2_core::SessionId>().unwrap().bytes();
    let nth = usize::try_from(generation).unwrap();
    let package = &link.1.package;
    thread::scope(|scope| {
        scope.spawn(move || left_behind(package, clock, (flooded, nth), Reader::Reads));
        stand_in(link, (session, generation), listed, (control, nth - 1))
    })
}

/// Waits until `c2 list` on `package`'s machine says session `id` has a
/// controller, or has none, as `wanted` says.
fn controlled_is(package: &Package, id: &str, wanted: bool) {
    let reached = give_up::poll_for(|| {
        let sessions = package.list();
        let session = sessions
            .iter()
            .find(|session| session["session_id"] == id)?;
        (session["state"]["controlled"] == wanted).then_some(())
    });
    assert!(reached.is_some(), "{id} controlled is not {wanted}");
}

/// LIM-15 at the Relay and Fault layers, with a packaged relay, a real
/// session daemon and stand-in hub monitors made from the link code. A
/// local monitor on the relay's machine shows Other, so its connection to
/// Flood is a passive one, which a Leave alone promotes, starting a
/// control period.
///
/// A stand-in whose Hello lists no link capability controls Flood when
/// its stream falls behind: the relay sends no Yield and only leaves, as
/// before.
///
/// A stand-in that lists `yield-v1` controls Flood when its stream falls
/// behind: the relay yields the session before it leaves it. No control
/// period started meanwhile, so on a new stream the Retake by the period
/// held is granted, as after a link's end. That stream falls behind in its
/// turn and is yielded too. This time the local monitor takes control of
/// Flood before the stand-in is back: the Retake by the period held is
/// declined, and the local monitor keeps control.
#[test]
fn lim_15_a_retake_after_a_stream_fell_behind_is_granted_only_if_nobody_took_control() {
    let hub = Package::new();
    let links = StillLinks::new(&hub);
    let config = relay_limits(json!({"deadlines": {"delivery_stall_ms": STALL_MS}}));
    let mut relay = RelayHome::start_configured_with(&config, &links.relay_hook());
    let flooded = flooding(&relay);
    watched(&relay.package, "Other");
    let mut local = local_monitor(&relay.package);
    enter(&mut local, "Other");
    shows(&mut local, "SIZE 27 110");
    controlled_is(&relay.package, &flooded, false);
    pair(&hub, &mut relay);
    let link = (&hub, &relay);
    let clock = links.relay_clock();
    let yields = || times(&relay.package, "relay-", YIELDED);
    let take = |generation| client::Arguments::TakeControl(generation);
    let retake = |generation, period| {
        let retake = client::Retake { generation, period };
        client::Arguments::Retake(retake)
    };

    let plain = starved(link, clock, (&flooded, 1), &[], take(1));
    plain.fell_behind();
    assert_eq!(yields(), 0, "no capability, no Yield");

    let first = starved(link, clock, (&flooded, 2), &["yield-v1"], take(2));
    first.fell_behind();
    assert_eq!(yields(), 1, "yielded before it was left");
    controlled_is(&relay.package, &flooded, false);

    let held = retake(3, first.period());
    let second = starved(link, clock, (&flooded, 3), &["yield-v1"], held);
    let granted = matches!(second.answers[1], client::Answer::Retaken(_));
    assert!(
        granted,
        "no period started in the gap: {:?}",
        second.answers
    );
    second.fell_behind();
    assert_eq!(yields(), 2, "yielded again");

    enter(&mut local, "Flood");
    controlled_is(&relay.package, &flooded, true);
    let session = flooded.parse::<climon2_core::SessionId>().unwrap().bytes();
    let late = retake(4, second.period());
    let third = stand_in(link, (session, 4), &["yield-v1"], (late, 3));
    assert_eq!(third.answers[1], client::Answer::RetakeDeclined);
    says(
        &relay.package,
        "relay-",
        &format!("session stream ended session={flooded} "),
        4,
    );
    controlled_is(&relay.package, &flooded, true);
    assert_eq!(yields(), 2, "a client that controls nothing owes no Yield");

    local.send("\x1dx").unwrap();
    assert_eq!(local.wait_exit().unwrap(), 0, "{}", local.screen());
    kill_session(&relay.package, &flooded);
    finish(&relay.package);
    relay.stop();
    hub.assert_clean();
}

/// A clock that stands still, at so long after it was made.
struct Standing(Instant, SystemTime, Mutex<Duration>);

impl Standing {
    fn new() -> Arc<Self> {
        Arc::new(Self(System.now(), System.wall(), Mutex::default()))
    }
}

impl Clock for Standing {
    fn now(&self) -> Instant {
        self.0 + *self.2.lock().unwrap()
    }

    fn wall(&self) -> SystemTime {
        self.1 + *self.2.lock().unwrap()
    }
}

/// What the library logged, which the scenario reads as it goes.
#[derive(Clone, Default)]
struct Recorded(Arc<Mutex<Vec<u8>>>);

impl io::Write for Recorded {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// The one view of the library's consumer, whose user looks at its
/// session.
struct Shown;

impl Consumer for Shown {
    fn presence(&self) -> Presence {
        Presence::Viewed
    }

    fn focused(&self) -> bool {
        true
    }

    fn highlighted(&self, _: &[climon2_monitor::View]) -> Option<Option<SessionAt>> {
        None
    }

    fn size(&self) -> Option<TerminalSize> {
        Some(TerminalSize { cols: 90, rows: 20 })
    }

    fn fits(&self, _: &Toast) -> bool {
        true
    }

    fn obscures(&self, _: &Toast, _: Option<(u16, u16)>) -> bool {
        false
    }
}

/// Past the longest wait before an ended client is started again, whose
/// default cap is 8 seconds.
const PAST_BACKOFF: Duration = Duration::from_secs(30);

/// The monitor library as a hub monitor in this process, with one holder
/// that retakes ([`Returning::Retake`]), as a web view is, and with the
/// holder it starts with gone. It does nothing but when the scenario has
/// it take a round, so a scenario that takes none has a hub monitor that
/// processes nothing and grants no credit. Its links' clock stands still
/// for good; the clock of everything else stands still unless the
/// scenario moves it. Its sessions are all the relay's, so it loads no
/// client library into this process ([`no_library`]).
struct Retaking<'a> {
    /// The relay's machine, whose log a wait that gives up shows.
    relay: &'a Package,
    monitor: Monitor,
    clock: Arc<Standing>,
    recorded: Recorded,
    holder: HolderId,
}

impl<'a> Retaking<'a> {
    fn on(hub: &Package, relay: &'a Package) -> Self {
        let clock = Standing::new();
        let recorded = Recorded::default();
        let writer = CappedWriter::new(recorded.clone());
        let mut monitor = Monitor::start(Inputs {
            home: HomeLayout::at(&hub.isolation.climon2_home()).unwrap(),
            load: no_library(),
            config: MonitorConfig::parse(b"").unwrap(),
            own: None,
            filter: "info".to_owned(),
            dispatch: dispatch(writer, Filter::parse("info").unwrap()),
            link_clock: Standing::new(),
            look_clock: clock.clone(),
            schedule_clock: clock.clone(),
            shutdown_clock: clock.clone(),
            toasts: Timings::default(),
        })
        .unwrap();
        monitor.part(HolderId::SOLE);
        let holder = monitor.join(Returning::Retake);
        Self {
            relay,
            monitor,
            clock,
            recorded,
            holder,
        }
    }

    /// One round of the consumer: a step and a painted frame.
    fn round(&mut self) {
        self.monitor.step(&*self.clock, &Shown);
        self.monitor.frame(self.clock.now(), &Shown);
        self.monitor.painted(&Shown);
    }

    /// Takes rounds until `done`. Giving up shows what the library and the
    /// relay logged: whether the session's client was started again, opened
    /// or ended is only there (#2598).
    fn until<T>(&mut self, what: &str, done: impl Fn(&Self) -> Option<T>) -> T {
        let found = give_up::poll_for(|| {
            self.round();
            done(self)
        });
        found.unwrap_or_else(|| {
            let relay = logged(self.relay, "relay-");
            panic!(
                "gave up waiting for {what}; the library logged:\n{}\nthe relay logged:\n{relay}",
                self.logged()
            )
        })
    }

    /// What the library has logged so far.
    fn logged(&self) -> String {
        let log = self.recorded.0.lock().unwrap();
        String::from_utf8_lossy(&log).into_owned()
    }

    /// The row of the relay's session `id`, once its client is connected.
    fn listed(&mut self, id: &str) -> SessionAt {
        self.until("the session's row, connected", |hub| {
            let mut rows = hub.monitor.rows().into_iter();
            let row = rows.find(|row| row.id.id.to_string() == id)?;
            (row.state == SessionState::Running).then_some(row.id)
        })
    }

    /// Its user chooses `id`, which takes control of it.
    fn chooses(&mut self, id: &SessionAt) {
        let choice = Action::Choose(Choice::Select(id.clone()));
        let events = self
            .monitor
            .act_for(self.holder, choice, self.clock.now(), &Shown);
        assert_eq!(events, [Event::Selected]);
        self.until("control of the chosen session", Self::controls);
    }

    /// That its view takes input for the session it shows: it controls it.
    fn controls(&self) -> Option<()> {
        self.monitor.taking_for(self.holder, &Shown).map(|_| ())
    }

    /// That its view shows the take control screen of a connected session it does
    /// not control, and awaits no answer about control of it.
    fn shows_the_take_control_screen(&self) -> Option<()> {
        let rows = self.monitor.rows();
        let session = self.monitor.session_for(self.holder, &rows)?;
        let take_control = matches!(session.canvas, Canvas::TakeControlScreen(_));
        let without = session.control == Control::NotControlling.label();
        (take_control && without).then_some(())
    }

    /// How many times the library has scheduled a new start of a client.
    fn scheduled(&self) -> usize {
        self.logged().matches("client retry scheduled").count()
    }

    /// Takes rounds until the library has scheduled a new start of a
    /// client more than `before` times, then moves its clock past that
    /// wait: the session's stream is opened again.
    fn reopens(&mut self, before: usize) {
        self.until("the client's new start to be scheduled", |hub| {
            (hub.scheduled() > before).then_some(())
        });
        *self.clock.2.lock().unwrap() += PAST_BACKOFF;
    }

    fn leave(mut self) {
        self.monitor.shut_down();
        give_up::wait_for("the monitor to leave", || {
            self.monitor.waited();
            let waiting = self.monitor.waiting(self.clock.now());
            waiting.is_none().then_some(())
        });
        assert_eq!(self.monitor.left(), Verdict::Clean);
    }
}

/// LIM-15 (#2139) at the Pair and Fault layers, with a packaged relay, a
/// real session daemon and the monitor library as the hub monitor, its one
/// holder a holder that retakes, as a web view is. A local monitor on the
/// relay's machine shows Other.
///
/// The holder's user chooses Flood, so the hub monitor controls it. The
/// hub monitor then processes nothing, Flood floods, and its stream falls
/// behind: the relay yields Flood and leaves it. Processing again, the hub
/// monitor opens the stream again and controls Flood again, with nobody
/// asking: it asked with a Retake for the control period it held, and no
/// control period had started since.
///
/// The stream falls behind a second time. This time the local monitor
/// takes control of Flood before the hub monitor processes anything. The
/// session daemon declines the hub monitor's Retake: the local monitor
/// keeps control, and the holder shows the take control screen until its user
/// takes control.
#[test]
fn lim_15_a_holder_that_retakes_has_its_session_back_unless_somebody_took_control() {
    let hub = Package::new();
    let links = StillLinks::new(&hub);
    let config = relay_limits(json!({"deadlines": {"delivery_stall_ms": STALL_MS}}));
    let mut relay = RelayHome::start_configured_with(&config, &links.relay_hook());
    let flooded = flooding(&relay);
    watched(&relay.package, "Other");
    let mut local = local_monitor(&relay.package);
    enter(&mut local, "Other");
    shows(&mut local, "SIZE 27 110");
    state_is(&relay.package, &flooded, &free());
    pair(&hub, &mut relay);
    let yields = || times(&relay.package, "relay-", YIELDED);
    let mut retaking = Retaking::on(&hub, &relay.package);
    let flood_row = retaking.listed(&flooded);
    retaking.chooses(&flood_row);
    state_is(&relay.package, &flooded, &controlled());

    let before = retaking.scheduled();
    flood(&relay, 0);
    left_behind(
        &relay.package,
        links.relay_clock(),
        (&flooded, 1),
        Reader::Reads,
    );
    state_is(&relay.package, &flooded, &free());
    assert_eq!(yields(), 1);
    retaking.reopens(before);
    retaking.until("control again, with nobody asking", Retaking::controls);
    state_is(&relay.package, &flooded, &controlled());

    let before = retaking.scheduled();
    flood(&relay, 1);
    left_behind(
        &relay.package,
        links.relay_clock(),
        (&flooded, 2),
        Reader::Reads,
    );
    state_is(&relay.package, &flooded, &free());
    assert_eq!(yields(), 2);
    enter(&mut local, "Flood");
    state_is(&relay.package, &flooded, &controlled());
    retaking.reopens(before);
    retaking.until(
        "the Retake declined",
        Retaking::shows_the_take_control_screen,
    );
    state_is(&relay.package, &flooded, &controlled());
    assert!(retaking.controls().is_none(), "the local monitor keeps it");

    retaking.leave();
    local.send("\x1dx").unwrap();
    assert_eq!(local.wait_exit().unwrap(), 0, "{}", local.screen());
    kill_session(&relay.package, &flooded);
    finish(&relay.package);
    relay.stop();
    hub.assert_clean();
}
