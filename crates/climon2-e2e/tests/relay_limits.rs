//! #514 (spec #488): the Pair, Relay and Fault layers of LIM-09, LIM-11,
//! ADV-06 and LOSS-03. A packaged relay runs within `relay.limits`, real
//! session daemons behind it, and a packaged hub monitor links to it over
//! loopback. Expectations come from the limits (#412), link loss (#198),
//! records (#480) and relay interface (#408) resolutions.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_link::{
    Advertisement, Carrier, EndReason, Hello, HubClose, HubEnd, HubRecord, HubStream, Next,
    OpenStream, PublicKey, Randomness, RelayRecord, RelayStream, Revisions, StaticKey, Time,
    client, drive,
};
use climon2_link_peers::stand_in::LinkClock;
use climon2_test_term::{give_up, hook_clock::StillClock, release_timing};
use nix::{
    sys::signal::{Signal, kill},
    unistd::Pid,
};
use serde_json::{Value, json};
use std::{
    cell::Cell,
    fs,
    io::{self, Read, Write},
    net::TcpStream,
    path::PathBuf,
    thread,
    time::Duration,
};
use support::{
    Package, UNTIMED, kill_session,
    pair::{RelayHome, hub_monitor_with, kept, leave, lists, pair, rename, rows},
    remote::{enter, finish, watched},
};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

const MIB: u64 = 1 << 20;
/// What the installed release's client library is qualified to need: a
/// release of 64 MiB, and for each client its library's share at the
/// default limits (queues of 256 KiB and 1 MiB, a 1 MiB frame and its 1 MiB
/// instance) and an owner stack of 2 MiB.
const RELEASE: u64 = 64 * MIB;
const CLIENT: u64 = 262_144 + 3 * MIB + 2 * MIB;
/// What one open connection holds: one read and its largest record.
const BUFFERS: u64 = 16_384 + MIB;
/// The kept session every relay home starts with.
const RELAYED: &str = "/bin/bash -c until";
/// A run report's Leave confirmed by the session daemon, as the client
/// interface numbers it.
const LEAVE_CONFIRMED: u32 = 2;

fn relay_limits(limits: Value) -> String {
    toml::to_string(&json!({"relay": {"limits": limits}})).unwrap()
}

/// The contents of every general log of `package` whose name starts with
/// `role`.
fn logged(package: &Package, role: &str) -> String {
    let logs = package.logs().into_iter().filter(|path| {
        let name = path.file_name().unwrap().to_string_lossy();
        name.starts_with(role)
    });
    logs.map(|path| fs::read_to_string(path).unwrap()).collect()
}

/// When `package`'s relay logged its last line holding `text`, waiting
/// until it has logged one: the time the relay stamped on that line.
fn logged_at(package: &Package, text: &str) -> OffsetDateTime {
    give_up::wait_for(text, || {
        let log = logged(package, "relay-");
        let line = log.lines().rfind(|line| line.contains(text))?;
        let stamp = line.split_whitespace().next()?;
        Some(OffsetDateTime::parse(stamp, &Rfc3339).unwrap())
    })
}

/// The process ID of the daemon of `package`'s session `id`.
fn daemon(package: &Package, id: &str) -> Pid {
    let path = package
        .isolation
        .climon2_home()
        .join("sessions")
        .join(format!("{id}.pty"));
    let metadata: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    Pid::from_raw(metadata["daemon_pid"].as_i64().unwrap() as i32)
}

/// The packaged hub monitor's process in `hub`'s home.
fn monitor_process(hub: &Package) -> Pid {
    let monitors = hub.monitor_pids();
    assert_eq!(monitors.len(), 1, "{monitors:?}");
    Pid::from_raw(monitors[0])
}

/// LIM-09 at the Pair layer (LM7, W12): with room in `relay.limits` for
/// the release and one client beside the link's buffers, the second
/// session's stream is refused as "relay out of resources": the hub
/// monitor shows that row `Awaiting resources` while the first carries on.
/// Once the first session ends and its client is joined, the hub monitor's
/// next attempt, at its admission rate, is admitted.
#[test]
fn lim_09_a_full_relay_is_awaited_and_admits_once_it_has_room() {
    let total = RELEASE + BUFFERS + 2 * CLIENT - 1;
    let config = relay_limits(json!({"memory": {"total_bytes": total}}));
    let mut relay = RelayHome::start_configured(&config);
    let second = kept(&relay.package, &UNTIMED[0].argv);
    let hub = Package::new();
    pair(&hub, &mut relay);
    rename(&hub, &["yak"]);
    let mut monitor = hub_monitor_with(&hub, json!({"limits": {"retry": {"admission_ms": 100}}}));
    // The started row, from the screen the wait ended on (#1170).
    let one_awaits = |screen: &str| {
        let rows = rows(screen);
        let awaiting = rows
            .iter()
            .filter(|row| row.starts_with("Awaiting resources"));
        let mut idle = rows.iter().filter(|row| row.starts_with("Idle"));
        let started = idle.next().filter(|_| idle.next().is_none())?;
        (rows.len() == 2 && awaiting.count() == 1).then(|| started.clone())
    };
    let started = support::found(&mut monitor, one_awaits)
        .unwrap_or_else(|_| panic!("{:?}", rows(&monitor.screen())));
    let (ended, gone, waiting) = match started.contains(RELAYED) {
        true => (relay.session().to_owned(), RELAYED, UNTIMED[0].command),
        false => (second.clone(), UNTIMED[0].command, RELAYED),
    };
    kill_session(&relay.package, &ended);
    lists(
        &mut monitor,
        &[&["Idle", "yak", waiting], &["Failed", "yak", gone]],
    );

    leave(monitor);
    if ended != second {
        kill_session(&relay.package, &second);
    }
    relay.stop();
    hub.assert_clean();
}

/// A hub monitor stand-in's byte stream: one loopback connection, on the
/// relay's clock. In a test build that stands still ([`still_relay`]):
/// neither end ever finds the link silent, so a wait for bytes lasts until
/// bytes arrive, and only a hung relay meets the give-up. Against a release
/// archive both keep real time, and the stand-in sends its keepalives.
/// While it is held, the stand-in reads nothing: from when the stream
/// opened until `released` says so. While `woken` says so, it stops
/// waiting for bytes, so that it acts on what changed outside the link.
struct Dialled<'a> {
    stream: TcpStream,
    clock: LinkClock,
    opened: &'a Cell<bool>,
    released: Option<Box<dyn FnMut() -> bool + 'a>>,
    woken: Option<Box<dyn FnMut() -> bool + 'a>>,
}

impl<'a> Dialled<'a> {
    fn new(
        (stream, clock): (TcpStream, LinkClock),
        opened: &'a Cell<bool>,
        released: Option<Box<dyn FnMut() -> bool + 'a>>,
    ) -> Self {
        Self {
            stream,
            clock,
            opened,
            released,
            woken: None,
        }
    }

    /// Also stops waiting for bytes once `woken` says so.
    fn woken_by(self, woken: impl FnMut() -> bool + 'a) -> Self {
        Self {
            woken: Some(Box::new(woken)),
            ..self
        }
    }

    /// Once the stream has opened, waits until `released` says so. Once
    /// released, the stand-in reads freely to the end.
    fn hold(&mut self) {
        if !self.opened.get() {
            return;
        }
        let Some(mut released) = self.released.take() else {
            return;
        };
        give_up::wait_for("the stand-in's release", || released().then_some(()));
    }

    /// Whether bytes wait to be read, or the stream has closed, before
    /// `wait` has passed on the clock or `woken` says to stop waiting.
    fn readable(&mut self, wait: Option<Duration>) -> bool {
        let (stream, clock, woken) = (&self.stream, &self.clock, &mut self.woken);
        let due = wait.map(|wait| clock.running() + wait);
        let readable = give_up::poll_ready_for(stream, libc::POLLIN, || {
            if arrived(stream) {
                return Some(true);
            }
            let passed = due.is_some_and(|due| clock.running() >= due);
            (passed || woken.as_mut().is_some_and(|woken| woken())).then_some(false)
        });
        readable.expect("gave up on the relay: no bytes, deadline or change outside the link")
    }
}

/// Whether bytes wait on `stream` to be read, or it has closed.
fn arrived(stream: &TcpStream) -> bool {
    stream.set_nonblocking(true).unwrap();
    let peeked = stream.peek(&mut [0; 1]);
    stream.set_nonblocking(false).unwrap();
    !peeked.is_err_and(|error| error.kind() == io::ErrorKind::WouldBlock)
}

impl Carrier for Dialled<'_> {
    fn now(&mut self) -> Time {
        self.clock.now()
    }

    fn send(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.stream.write_all(bytes)
    }

    fn receive(&mut self, buffer: &mut [u8], wait: Option<Duration>) -> io::Result<usize> {
        self.hold();
        if !self.readable(wait) {
            return Err(io::Error::new(io::ErrorKind::TimedOut, "nothing arrived"));
        }
        self.stream.read(buffer)
    }
}

/// Holds `stream`'s receive buffer to `bytes`, as a slow network's
/// would be, so what the relay sent and the stand-in has not read waits
/// on the relay's side.
fn receive_buffer(stream: &TcpStream, bytes: libc::c_int) {
    use std::os::fd::AsRawFd;
    // SAFETY: the option is an int, read from `bytes`, whose size is given.
    let set = unsafe {
        libc::setsockopt(
            stream.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_RCVBUF,
            (&raw const bytes).cast(),
            size_of::<libc::c_int>() as libc::socklen_t,
        )
    };
    assert_eq!(set, 0, "{}", io::Error::last_os_error());
}

/// How the stand-in reads the relay: the stream's first credit, whether it
/// grants back each Event's length as it reads it, as a hub monitor does,
/// and whether, once the stream has opened, it stops reading until the
/// relay's log says the stream fell behind, as a hub monitor on a link
/// too slow to carry anything would.
#[derive(Clone, Copy)]
struct Reading {
    credit: u32,
    grants: bool,
    stalls: bool,
}

/// Reads everything, granting no credit past the stream's first 16 KiB.
const STARVING: Reading = Reading {
    credit: 16_384,
    grants: false,
    stalls: false,
};

/// Randomness for the stand-in: a xorshift from a fixed seed.
struct Seeded(u64);

impl Randomness for Seeded {
    fn fill(&mut self, bytes: &mut [u8]) {
        for byte in bytes {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            *byte = self.0 as u8;
        }
    }
}

/// 64 hexadecimal digits as 32 bytes.
fn key(hex: &Value) -> [u8; 32] {
    let hex = hex.as_str().unwrap();
    let mut key = [0; 32];
    for (at, byte) in key.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[2 * at..2 * at + 2], 16).unwrap();
    }
    key
}

/// The link end of a stand-in that plays the hub monitor `hub` paired as.
fn dialling(hub: &Package) -> HubEnd {
    let file = support::pair::links_file(hub, "relays.json").unwrap();
    let record = &file["relays"][0];
    let own = StaticKey::from_private(key(&record["private_key"]));
    let relay_key = PublicKey::from_bytes(key(&record["relay_public_key"]));
    let hello = Hello::new("9.9.9", "stand-in", 1_048_576).unwrap();
    HubEnd::dialling(Revisions::published(), own, relay_key, hello)
}

/// Open stream for `session`, as stream 1, with `credit`.
fn opening(session: [u8; 16], credit: u32) -> HubRecord {
    HubRecord {
        stream: 1,
        record: HubStream::Open(OpenStream {
            session,
            generation: 1,
            credit,
        }),
    }
}

/// Request `id` on stream 1.
fn asking(id: u64, arguments: client::Arguments) -> HubRecord {
    HubRecord {
        stream: 1,
        record: HubStream::Request(client::Request { id, arguments }),
    }
}

/// What a stand-in asks once its stream has opened: monitor Open, as
/// request 1, then control, as request 2.
fn controlling() -> [HubRecord; 2] {
    let open = client::Open {
        mode: 1,
        geometry: client::Geometry {
            columns: 0,
            rows: 0,
        },
        required: vec!["daemon-wire-v1".into(), "monitor-v1".into()],
        optional: Vec::new(),
    };
    [
        asking(1, client::Arguments::Open(open)),
        asking(2, client::Arguments::TakeControl(1)),
    ]
}

/// The relay's `deadlines.delivery_stall_ms` in the LIM-11 scenarios.
const STALL_MS: u64 = 2000;
/// How long, three quarters of [`STALL_MS`], a stream's events wait before
/// it falls behind.
const BEHIND_MS: u64 = STALL_MS * 3 / 4;

/// A relay configured with `config`, in a test build on a clock that
/// stands still ([`StillClock`], its file in `hub`'s home) for its links,
/// its long timers and its streams' waits, and the clock; against a
/// release archive, whose binaries read no hook, a relay on real time and
/// no clock.
fn still_relay(hub: &Package, config: &str) -> (RelayHome, Option<StillClock>) {
    if support::library::archive() {
        return (RelayHome::start_configured(config), None);
    }
    let clock = StillClock::stopped(hub.isolation.home().join("relay-clock"));
    let file = clock.file().to_str().unwrap();
    let relay = RelayHome::start_configured_with(config, &[("CLIMON2_RELAY_CLOCK", file)]);
    (relay, Some(clock))
}

/// The readings, past the relay clock's origin, the relay last said it
/// kept the stream of `flood` at and that its events have waited since,
/// in its `log`.
fn last_kept(log: &str, flood: &str) -> Option<(u64, u64)> {
    let named = format!(" session={flood} ");
    let line = log.lines().rfind(|line| {
        line.contains("test hook: session stream kept at ") && line.contains(&named)
    })?;
    let (_, said) = line.split_once("session stream kept at ")?;
    let (at, said) = said.split_once(" ms, waiting since ")?;
    let (since, _) = said.split_once(" ms")?;
    Some((at.parse().unwrap(), since.parse().unwrap()))
}

/// LIM-11 on the relay's still `clock`: once the events of the stream of
/// `flood` wait, from some reading on, the clock moves to the millisecond
/// before they have waited [`BEHIND_MS`], where the relay keeps the
/// stream, then to that millisecond, where it falls behind. A wait the
/// relay began afresh is followed to its own end: each time it keeps the
/// stream, its log says at what reading and since what reading the
/// events wait. However slow the machine, the stream falls behind at that
/// millisecond of waiting, not before and not later.
fn falls_behind(package: &Package, clock: &StillClock, flood: &str) {
    let fell = format!("session stream fell behind session={flood} ");
    let mut set = 0;
    give_up::wait_for("the stream to fall behind", || {
        let log = logged(package, "relay-");
        if log.contains(&fell) {
            return Some(());
        }
        let (at, since) = last_kept(&log, flood)?;
        let short = since + BEHIND_MS - 1;
        let next = [short, short + 1][usize::from(at == short)];
        if next != set {
            clock.set(next);
            set = next;
        }
        None
    });
    let log = logged(package, "relay-");
    let (at, since) = last_kept(&log, flood).unwrap();
    assert_eq!(
        at,
        since + BEHIND_MS - 1,
        "not kept just short of the wait: {log}"
    );
    assert_eq!(set, since + BEHIND_MS, "fell behind before the wait: {log}");
}

/// LIM-11 at the Fault layer (L4, LM11): a link peer stand-in plays the
/// hub monitor `hub` paired as and takes control of `flood`, which floods,
/// reading everything the relay sends but granting no credit past the
/// stream's first 16 KiB.
/// Once the stream's events have waited for credit for three quarters of
/// the relay's `deadlines.delivery_stall_ms`, the relay ends the stream as
/// fallen behind, not before, and the session keeps running: in a test
/// build the relay's `clock` stands still and [`falls_behind`] moves it.
/// What the stream said, in order.
fn starved(
    hub: &Package,
    relay: &RelayHome,
    clock: Option<&StillClock>,
    flood: &str,
) -> Vec<RelayStream> {
    stand_in(hub, relay, clock, flood, STARVING)
}

/// What a stand-in that reads as `reading` heard on the stream of `flood`,
/// as [`starved`] does, while [`falls_behind`] moves the relay's `clock`,
/// if it has one.
fn stand_in(
    hub: &Package,
    relay: &RelayHome,
    clock: Option<&StillClock>,
    flood: &str,
    reading: Reading,
) -> Vec<RelayStream> {
    thread::scope(|scope| {
        if let Some(clock) = clock {
            let package = &relay.package;
            scope.spawn(move || falls_behind(package, clock, flood));
        }
        heard(hub, relay, flood, reading)
    })
}

/// What a stand-in that reads as `reading` heard on the stream of `flood`
/// until the stream ended. The release-timing suite times, against an
/// archive, from when it asked to open the stream to its end.
fn heard(hub: &Package, relay: &RelayHome, flood: &str, reading: Reading) -> Vec<RelayStream> {
    let mut end = dialling(hub);
    let session = flood.parse::<climon2_core::SessionId>().unwrap().bytes();
    let stream = TcpStream::connect(relay.listen()).unwrap();
    if reading.stalls {
        receive_buffer(&stream, 65_536);
    }
    let mut said = Vec::new();
    let opened = Cell::new(false);
    let mut asked = false;
    let between = |end: &mut HubEnd| {
        let records = end.records();
        // What the stand-in sends in reply goes out at once.
        let replied = [Next::Wait, Next::Step][usize::from(!records.is_empty())];
        for record in records {
            match record {
                RelayRecord::Advertisement(Advertisement::Session(advertised))
                    if advertised.id == session && !asked =>
                {
                    asked = true;
                    release_timing::mark("lim-11 asked");
                    end.send(&opening(session, reading.credit)).unwrap();
                }
                RelayRecord::Stream { stream: 1, record } => {
                    if let RelayStream::Opened(_) = record {
                        for request in controlling() {
                            end.send(&request).unwrap();
                        }
                        opened.set(true);
                    }
                    if let (RelayStream::Event(_), true) = (&record, reading.grants) {
                        // Refused once the stream's end, read in the same
                        // step, has crossed it.
                        let length = u32::try_from(record.length()).unwrap();
                        let _ = end.send(&HubRecord {
                            stream: 1,
                            record: HubStream::Credit(length),
                        });
                    }
                    let over = matches!(record, RelayStream::Ended(_) | RelayStream::Refused(_));
                    said.push(record);
                    if over {
                        release_timing::mark("lim-11 ended");
                        end.close(HubClose::Disconnected).unwrap();
                        return Ok(Next::Step);
                    }
                }
                _ => {}
            }
        }
        Ok(replied)
    };
    let fell_behind = format!("session stream fell behind session={flood} ");
    let released = move || logged(&relay.package, "relay-").contains(&fell_behind);
    let released = reading
        .stalls
        .then(|| Box::new(released) as Box<dyn FnMut() -> bool + '_>);
    let mut wire = Dialled::new((stream, relay.link_clock()), &opened, released);
    drive(&mut end, &mut wire, &mut Seeded(1), between).unwrap();
    assert!(opened.get(), "the stream never opened");
    assert!(asked, "the stream was asked for");
    said
}

/// A kept session of `relay`'s that writes 4 MB at once, then waits until
/// killed. Its daemon reads a clock nothing advances
/// ([`support::remote::kept`]), so it never loses the relay's client for
/// taking no progress, and 4 MB is well within what it queues for one
/// attachment (16 MiB): how fast the machine runs never decides whether
/// the daemon drops the client before the relay's stream falls behind.
fn flooding(relay: &RelayHome) -> String {
    let script = "head -c 4000000 /dev/zero | tr '\\0' x; sleep 1000";
    support::remote::kept(&relay.package, script)
}

/// LIM-11 and the relay's sending rule at the Fault layer (LM11): a
/// stand-in credits the flooding session's stream its whole 1 MiB event
/// queue and grants back what it reads, as a hub monitor does, but once
/// the stream has opened it reads nothing, as over a link too slow to
/// carry anything, until the relay's log says the stream fell behind.
/// The relay hands the link no more than its socket takes, so its events
/// wait on the relay, for room, where it can drop them. The stream falls
/// behind, at the millisecond its events have waited three quarters of
/// `deadlines.delivery_stall_ms` on the relay's still clock, and its
/// Stream ended arrives while its credit still had room for another of
/// the longest events that crossed: the relay held events back for room,
/// not for credit. A relay that handed the link all its credit allows
/// would send nearly the whole mebibyte first. The relay's wait never ends
/// while nothing is read, so how fast the machine runs changes nothing of
/// what crossed before its end.
#[test]
fn lim_11_a_slow_reading_hub_monitor_hears_a_stream_fell_behind_promptly() {
    let config = relay_limits(json!({"deadlines": {"delivery_stall_ms": STALL_MS}}));
    let hub = Package::new();
    let (mut relay, clock) = still_relay(&hub, &config);
    let flood = flooding(&relay);
    pair(&hub, &mut relay);
    let slow = Reading {
        credit: 1_048_576,
        grants: true,
        stalls: true,
    };
    let said = stand_in(&hub, &relay, clock.as_ref(), &flood, slow);
    let Some(RelayStream::Ended(ended)) = said.last() else {
        panic!("{said:?}");
    };
    assert_eq!(ended.reason, EndReason::FellBehind, "{ended:?}");
    let events = said
        .iter()
        .filter(|record| matches!(record, RelayStream::Event(_)));
    let lengths: Vec<usize> = events.map(RelayStream::length).collect();
    let crossed: usize = lengths.iter().sum();
    let longest = lengths.iter().max().copied().unwrap_or_default();
    assert!(
        crossed + longest <= slow.credit as usize,
        "{crossed} bytes, the longest event {longest}"
    );

    kill_session(&relay.package, &flood);
    relay.stop();
    hub.assert_clean();
}

/// LIM-11 at the Fault layer (L4, LM11): see [`starved`]. In a test build
/// the stream is kept at the millisecond before its events have waited
/// 1.5 s on the relay's still clock and falls behind at that millisecond
/// ([`falls_behind`]); against an archive the release-timing suite holds
/// that the end comes no sooner than 1.5 s after the stand-in asked to
/// open the stream. The run report that ends the stream proves the client
/// left deliberately: its Leave was confirmed, so the session keeps
/// running.
#[test]
fn lim_11_a_stream_without_credit_is_left_and_its_session_runs_on() {
    let config = relay_limits(json!({"deadlines": {"delivery_stall_ms": STALL_MS}}));
    let hub = Package::new();
    let (mut relay, clock) = still_relay(&hub, &config);
    let flood = flooding(&relay);
    pair(&hub, &mut relay);
    let said = starved(&hub, &relay, clock.as_ref(), &flood);
    let Some(RelayStream::Ended(ended)) = said.last() else {
        panic!("{said:?}");
    };
    assert_eq!(ended.reason, EndReason::FellBehind, "{said:?}");
    assert_eq!(ended.leave, LEAVE_CONFIRMED, "{ended:?}");
    assert_eq!(
        ended.retry,
        climon2_core::native::RETRY_PASSIVE,
        "{ended:?}"
    );
    let events = said
        .iter()
        .filter(|record| matches!(record, RelayStream::Event(_)));
    assert!(events.count() > 0, "{said:?}");
    let log = logged(&relay.package, "relay-");
    assert!(
        log.contains(&format!("session stream fell behind session={flood} ")),
        "{log}"
    );
    runs_on(&relay.package, &flood);

    kill_session(&relay.package, &flood);
    relay.stop();
    hub.assert_clean();
}

/// Waits until `c2 list` in `package`'s home shows the session `id`.
/// `c2 list` leaves out a session whose daemon misses its hello probe's
/// 2-second deadline, as a busy daemon on a loaded machine can (#1547),
/// so one look proves nothing: a live session is listed at a later look,
/// and one that ended never is, until the give-up ends the test.
fn runs_on(package: &Package, id: &str) {
    give_up::wait_for(&format!("session {id} listed"), || {
        let listed = support::scripted(package, "c2", &["list"]);
        String::from_utf8_lossy(&listed.stdout)
            .contains(id)
            .then_some(())
    });
}

/// A hub monitor stand-in that takes control of the session `flood` and
/// grants no credit past the stream's first 16 KiB until it has asked all
/// it asks.
struct Typist {
    session: [u8; 16],
    /// Written once Ready is answered, for the session to start its flood.
    go: PathBuf,
    /// There once the session has written all of its flood.
    flooded: PathBuf,
    authority: Option<client::Authority>,
    /// Every answer so far, as its request's ID and its outcome.
    answers: Vec<(u64, u32)>,
}

impl Typist {
    /// Drives `end` over `link`, a stream and its clock, until `count` requests are answered:
    /// the answers.
    fn run(
        mut self,
        mut end: HubEnd,
        link: (TcpStream, LinkClock),
        count: usize,
    ) -> Vec<(u64, u32)> {
        let opened = Cell::new(false);
        let asked = Cell::new(false);
        // Once the stream has no credit, the relay sends nothing more, and
        // on still clocks no keepalive comes: the stand-in stops waiting
        // for bytes as soon as the flood has ended, to ask.
        let flooded = self.flooded.clone();
        let wire = Dialled::new(link, &opened, None);
        let mut wire = wire.woken_by(|| !asked.get() && flooded.exists());
        let between = |end: &mut HubEnd| {
            let records = end.records();
            let mut credit: u32 = records.iter().map(|record| self.hear(end, record)).sum();
            if !asked.get() && self.flooded.exists() {
                self.ask(end);
                asked.set(true);
                credit += 1 << 20;
            }
            if asked.get() && credit > 0 {
                let record = HubStream::Credit(credit);
                end.send(&HubRecord { stream: 1, record }).unwrap();
            }
            if self.answers.len() == count {
                return Ok(Next::Stop);
            }
            // What the stand-in sent in reply goes out at once: on still
            // clocks no deadline would step the link to send it.
            let replied = !records.is_empty() || credit > 0;
            Ok([Next::Wait, Next::Step][usize::from(replied)])
        };
        drive(&mut end, &mut wire, &mut Seeded(1), between).unwrap();
        self.answers
    }

    /// Hears one record: the credit it used.
    fn hear(&mut self, end: &mut HubEnd, record: &RelayRecord) -> u32 {
        match record {
            RelayRecord::Advertisement(Advertisement::Session(advertised))
                if advertised.id == self.session =>
            {
                // A later advertisement of the same session changes nothing.
                let _ = end.send(&opening(self.session, 16_384));
            }
            RelayRecord::Stream { record, .. } => return self.streamed(end, record),
            _ => {}
        }
        0
    }

    fn streamed(&mut self, end: &mut HubEnd, record: &RelayStream) -> u32 {
        match record {
            RelayStream::Opened(_) => {
                for request in controlling() {
                    end.send(&request).unwrap();
                }
                0
            }
            RelayStream::Event(event) => {
                self.event(end, &event.data);
                u32::try_from(record.length()).unwrap()
            }
            other => panic!("{other:?} after {:?}", self.answers),
        }
    }

    /// Hears one event. Once control is restored it asks Ready, as request
    /// 3, at once, so the session daemon's Ready deadline never waits on
    /// the flood, and only once Ready is answered starts the flood, so
    /// Ready is never outstanding beside the Inputs.
    fn event(&mut self, end: &mut HubEnd, data: &client::Data) {
        match data {
            client::Data::RestorationComplete(barrier) => {
                let authority = client::Authority {
                    generation: 1,
                    period: barrier.period,
                    restoration_id: barrier.restoration_id,
                };
                let ready = client::Arguments::Ready(authority.clone());
                end.send(&asking(3, ready)).unwrap();
                self.authority = Some(authority);
            }
            client::Data::Response(response) => {
                if response.request_id == 3 {
                    fs::write(&self.go, b"").unwrap();
                }
                self.answers.push((response.request_id, response.outcome));
            }
            _ => {}
        }
    }

    /// Asks sixteen Inputs, as requests 4 to 19.
    fn ask(&mut self, end: &mut HubEnd) {
        let authority = self.authority.clone().expect("control is restored");
        for id in 4..=19 {
            let typed = client::Input {
                authority: authority.clone(),
                bytes: b"k".to_vec(),
            };
            end.send(&asking(id, client::Arguments::Input(typed)))
                .unwrap();
        }
    }
}

/// LIM-02 at the Fault layer (#1227): output that waits for a slow link
/// never makes the relay refuse a request. The stand-in takes control and
/// confirms Ready. While its stream has no credit, the session it controls
/// writes 4 MB, all of which its daemon takes, so its client on the relay
/// holds all the output it may. The stand-in then sends sixteen Inputs,
/// every operation the relay's default limits allow, and only after them
/// the credit: each request is answered, and none is refused.
/// The relay's client reads nothing from the session daemon until that
/// credit, so the daemon reads the controllable clock `CLIMON2_DAEMON_CLOCK`,
/// which nothing advances: its five seconds without progress never pass
/// (#1296, #1447), and how slow the machine runs never decides the outcome.
/// The relay and the stand-in stand still too ([`still_relay`]), so no
/// link is lost however long the flood takes.
/// In a test build only: a release archive has no clock hook, and its
/// daemon would race the stand-in.
#[test]
fn lim_02_a_relayed_flood_never_makes_the_relay_refuse_a_request() {
    if support::library::archive() {
        return;
    }
    let patient = json!({"delivery_stall_ms": 600_000, "operation_ms": 600_000});
    let hub = Package::new();
    let (mut relay, _clock) = still_relay(&hub, &relay_limits(json!({"deadlines": patient})));
    let file = |name: &str| relay.package.isolation.home().join(name);
    let (go, flooded) = (file("go"), file("flooded"));
    let script = format!(
        "until [ -e {} ]; do sleep 0.05; done; \
         head -c 4000000 /dev/zero | tr '\\0' x; touch {}; sleep 1000",
        go.display(),
        flooded.display()
    );
    let flood = support::remote::kept(&relay.package, &script);
    pair(&hub, &mut relay);
    let typist = Typist {
        session: flood.parse::<climon2_core::SessionId>().unwrap().bytes(),
        go,
        flooded,
        authority: None,
        answers: Vec::new(),
    };
    let end = dialling(&hub);
    let link = (
        TcpStream::connect(relay.listen()).unwrap(),
        relay.link_clock(),
    );
    let playing = thread::spawn(move || typist.run(end, link, 19));
    give_up::wait_for("every request's answer", || {
        playing.is_finished().then_some(())
    });
    let answers = playing.join().unwrap();
    let accepted = |id| (id, climon2_core::native::OK);
    assert_eq!(answers, (1..=19).map(accepted).collect::<Vec<_>>());

    kill_session(&relay.package, &flood);
    relay.stop();
    hub.assert_clean();
}

/// ADV-06 at the Relay and Pair layers (LM3, RT2; the owner's decision of
/// 2026-11-29): with 10 live sessions in its home and, in a test build,
/// room to advertise 8 (`CLIMON2_RELAY_SESSIONS_MOST`), the relay
/// advertises 8 and says on its screen that 2 are not served, and the hub
/// monitor lists the 8. The real 128 is proven by the unit and Link tests.
/// A release archive has no test hook: there all 10 are advertised and
/// listed, and the screen says nothing of sessions not served.
#[test]
fn adv_06_a_relay_with_more_sessions_than_it_may_advertise_says_so() {
    let mut relay = RelayHome::start_with(&[("CLIMON2_RELAY_SESSIONS_MOST", "8")]);
    let others: Vec<String> = (0..9)
        .map(|_| kept(&relay.package, &UNTIMED[0].argv))
        .collect();
    let hub = Package::new();
    pair(&hub, &mut relay);
    rename(&hub, &["yak"]);
    let mut monitor = hub_monitor_with(&hub, json!({}));
    let listed = [8, 10][usize::from(support::library::archive())];
    let served = |screen: &str| rows(screen).len() == listed;
    if monitor.wait_for_screen(served).is_err() {
        panic!("{} rows", rows(&monitor.screen()).len());
    }
    if support::library::archive() {
        // The release-timing suite holds this 2 s against an archive.
        release_timing::hold("adv-06 all listed");
        let screen = relay.screen();
        assert!(!screen.contains("not served"), "{screen}");
    } else {
        relay.wait_for("2 sessions are not served");
    }

    leave(monitor);
    // All at once: each kill waits out its session's five-second hang-up
    // grace, and nine one after another took 45 seconds.
    thread::scope(|scope| {
        for id in &others {
            scope.spawn(|| kill_session(&relay.package, id));
        }
    });
    relay.stop();
    hub.assert_clean();
}

/// LOSS-03's `deadlines.leave_ms`: long enough that the other session's
/// Leave, which waits for nothing, is done well within it.
const LEAVE_MS: u32 = 8000;
/// LOSS-03's other deadlines that can end the stopped daemon's stream,
/// well past its Leave deadline so that only that one can: a command the
/// hub monitor sent just before the link was lost (`operation_ms`), a
/// restoration still open (`restoration_stall_ms`) and events waiting for
/// room (`delivery_stall_ms`) are 5 s by default.
const LATER_MS: u32 = 60_000;

/// Waits until `c2 list` on `package`'s machine says session `id` has a
/// controller, or has none, as `wanted` says.
fn controlled_is(package: &Package, id: &str, wanted: bool) {
    let reached = climon2_test_term::give_up::poll_for(|| {
        let sessions = package.list();
        let session = sessions
            .iter()
            .find(|session| session["session_id"] == id)?;
        (session["state"]["controlled"] == wanted).then_some(())
    });
    assert!(reached.is_some(), "{id} controlled is not {wanted}");
}

/// LOSS-03 at the Relay and Fault layers (L5, LM11): the link is lost
/// while one session daemon is stopped and so never accepts the relay's
/// Leave.
/// The relay gives up on that daemon after `relay.limits`'
/// `deadlines.leave_ms`, and its Leave of the other session is not
/// delayed by it.
#[test]
fn loss_03_a_daemon_that_never_accepts_the_leave_is_given_up_on() {
    let config = relay_limits(json!({"deadlines": {
        "leave_ms": LEAVE_MS,
        "operation_ms": LATER_MS,
        "restoration_stall_ms": LATER_MS,
        "delivery_stall_ms": LATER_MS,
    }}));
    let mut relay = RelayHome::start_configured(&config);
    let stuck = kept(&relay.package, &UNTIMED[0].argv);
    let other = watched(&relay.package, "Other");
    let hub = Package::new();
    pair(&hub, &mut relay);
    rename(&hub, &["yak"]);
    let mut monitor = hub_monitor_with(&hub, json!({}));
    lists(
        &mut monitor,
        &[
            &["Idle", "yak", UNTIMED[0].command],
            &["Running", "yak", "Other"],
            &["Idle", "yak", RELAYED],
        ],
    );
    // The hub monitor shows Other, so it controls that one and has yielded
    // any other it took as it started (ADR 0019, #1312): at the link's end
    // the relay owes the stopped daemon's session no Yield, only its Leave.
    enter(&mut monitor, "Other");
    controlled_is(&relay.package, &other, true);
    controlled_is(&relay.package, &stuck, false);
    let paused = daemon(&relay.package, &stuck);
    kill(paused, Signal::SIGSTOP).unwrap();
    // The link ends as a lost link does: the hub monitor is killed.
    kill(monitor_process(&hub), Signal::SIGKILL).unwrap();
    drop(monitor);
    // Every time below is one the relay stamped on its log, so none
    // depends on how fast this machine runs the test.
    let ended = |session: &str| format!("session stream ended session={session}");
    // The relay logs the link lost before it asks any client to leave, so
    // its wait for the Leave starts after this line. No link comes after
    // the hub monitor's, so the last such line is its link's.
    let lost = logged_at(&relay.package, "relay link lost");
    // Not delayed: the other session's Leave is done while the stopped
    // daemon's is still awaited.
    let answered = logged_at(&relay.package, &ended(relay.session()));
    if std::env::var_os("CLIMON2_E2E_ARCHIVE").is_none() {
        // A test build's relay sets its clients' deadlines on a clock that
        // stands still (#1608): the stopped daemon's Leave is not given up
        // on until the clock passes its deadline, then it is.
        assert!(
            !logged(&relay.package, "relay-").contains(&ended(&stuck)),
            "given up on before the Leave deadline"
        );
        relay.package.client_clock().set(u64::from(LEAVE_MS) + 1);
    }
    let gave_up = logged_at(&relay.package, &ended(&stuck));
    if std::env::var_os("CLIMON2_E2E_ARCHIVE").is_some() {
        let waited = gave_up - lost;
        assert!(
            waited >= time::Duration::milliseconds(LEAVE_MS.into()),
            "{waited}"
        );
    }
    assert!(answered < gave_up, "{answered} {gave_up}");
    kill(paused, Signal::SIGCONT).unwrap();

    kill_session(&relay.package, &stuck);
    finish(&relay.package);
    relay.stop();
    hub.assert_clean();
}

/// What the relay logs for each session it yields as its link ends.
const YIELDED: &str = "session yielded as its link ended";

/// A stand-in hub monitor, paired as `hub`, whose Hello lists the link
/// capabilities `listed`, plays one link to `relay`: it opens stream 1 for
/// `session` in the connection generation `generation`, which names the
/// client's log, asks monitor Open with the `yield-v1` family as request 1,
/// and after each answer asks what `next` gives for it, as the next
/// request, until `next` gives nothing. Then it drops the link without a
/// Close, as a lost link ends. Every answer, in order.
fn asks(
    (hub, relay): (&Package, &RelayHome),
    (session, generation): ([u8; 16], u64),
    listed: &[&str],
    mut next: impl FnMut(&client::Response) -> Option<client::Arguments>,
) -> Vec<client::Answer> {
    let file = support::pair::links_file(hub, "relays.json").unwrap();
    let record = &file["relays"][0];
    let own = StaticKey::from_private(key(&record["private_key"]));
    let relay_key = PublicKey::from_bytes(key(&record["relay_public_key"]));
    let hello = Hello::new("9.9.9", "stand-in", 1_048_576).unwrap();
    let hello = hello.listing(listed.iter().copied()).unwrap();
    let mut end = HubEnd::dialling(Revisions::published(), own, relay_key, hello);
    let open = client::Open {
        mode: 1,
        geometry: client::Geometry {
            columns: 0,
            rows: 0,
        },
        required: vec!["daemon-wire-v1".into(), "monitor-v1".into()],
        optional: vec!["yield-v1".into()],
    };
    let mut open = Some(asking(1, client::Arguments::Open(open)));
    let (mut answers, mut last, mut asked) = (Vec::new(), 1, false);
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
                        credit: 16_384,
                    });
                    end.send(&HubRecord { stream: 1, record }).unwrap();
                }
                RelayRecord::Stream {
                    stream: 1,
                    record: RelayStream::Opened(_),
                } => end.send(&open.take().expect("opened once")).unwrap(),
                RelayRecord::Stream { stream: 1, record } => {
                    let RelayStream::Event(event) = &record else {
                        panic!("{record:?} after {answers:?}");
                    };
                    let length = u32::try_from(record.length()).unwrap();
                    let credit = HubStream::Credit(length);
                    end.send(&HubRecord {
                        stream: 1,
                        record: credit,
                    })
                    .unwrap();
                    let client::Data::Response(response) = &event.data else {
                        continue;
                    };
                    answers.push(response.answer.clone());
                    let Some(arguments) = next(response) else {
                        return Ok(Next::Stop);
                    };
                    last += 1;
                    end.send(&asking(last, arguments)).unwrap();
                }
                _ => {}
            }
        }
        Ok(replied)
    };
    let stream = TcpStream::connect(relay.listen()).unwrap();
    let mut wire = Dialled::new((stream, relay.link_clock()), &opened, None);
    drive(&mut end, &mut wire, &mut Seeded(1), between).unwrap();
    answers
}

/// The control period an answer granted.
fn period(answer: &client::Answer) -> u64 {
    match answer {
        client::Answer::Acquired(granted) | client::Answer::Retaken(granted) => granted.period,
        other => panic!("{other:?} grants nothing"),
    }
}

/// STR-11 and LOSS-02 at the Relay layer (ADR 0019, #1312),
/// with a packaged relay, a real session daemon and stand-in hub monitors
/// made from the link code.
///
/// A hub monitor whose Hello lists no link capability controls the
/// session when its link is lost: the relay sends no Yield and only
/// leaves, as before.
///
/// A hub monitor that lists `yield-v1` takes control, yields, and retakes
/// by the period it held, which is granted. Its link is lost while it
/// controls the session: the relay yields the session before it leaves it,
/// so no control period starts in the gap, and on its next link the Retake
/// by the period held at the loss is granted, though a local monitor holds
/// a passive connection to the session, which a Leave alone would have
/// promoted. A Retake by a period that is
/// no longer the latest, because the hub monitor itself took control
/// since, is declined. A link lost while the hub monitor has yielded the
/// session is owed no Yield.
#[test]
fn a_retake_across_a_link_is_granted_only_while_no_period_started_since() {
    let hub = Package::new();
    let (mut relay, _clock) = still_relay(&hub, &relay_limits(json!({})));
    let kept = support::remote::kept(&relay.package, "sleep 1000");
    let session = kept.parse::<climon2_core::SessionId>().unwrap().bytes();
    // A local monitor shows Other, so its connection to the kept session
    // is a passive one: a Leave alone promotes it, which starts a control
    // period, and only a Yield before the Leave does not.
    let other = watched(&relay.package, "Other");
    let mut local = support::remote::local_monitor(&relay.package);
    enter(&mut local, "Other");
    support::remote::shows(&mut local, "SIZE 27 110");
    controlled_is(&relay.package, &other, true);
    controlled_is(&relay.package, &kept, false);
    pair(&hub, &mut relay);
    let ended =
        |count| support::pair::says(&relay.package, "relay-", "session stream ended", count);
    let yields = || support::pair::times(&relay.package, "relay-", YIELDED);
    let take = |generation| Some(client::Arguments::TakeControl(generation));
    let yielding = |generation| Some(client::Arguments::Yield(generation));
    let retake = |generation, period| {
        let retake = client::Retake { generation, period };
        Some(client::Arguments::Retake(retake))
    };
    let link = (&hub, &relay);

    let plain = asks(link, (session, 1), &[], |response| {
        (response.request_id == 1).then(|| take(1)).flatten()
    });
    assert!(matches!(plain[1], client::Answer::Acquired(_)), "{plain:?}");
    ended(1);
    controlled_is(&relay.package, &kept, false);
    assert_eq!(yields(), 0, "no capability, no Yield");

    let mut held = 0;
    let first = asks(link, (session, 2), &["yield-v1"], |response| {
        if response.request_id == 2 {
            held = period(&response.answer);
        }
        [take(2), yielding(2), retake(2, held), None][response.request_id as usize - 1].clone()
    });
    let client::Answer::Opened(opened) = &first[0] else {
        panic!("{first:?}");
    };
    let selected = opened.selected.contains(&"yield-v1".to_owned());
    assert!(selected, "{first:?}");
    assert_eq!(first[2], client::Answer::Yielded(1), "{first:?}");
    let held = period(&first[3]);
    ended(2);
    controlled_is(&relay.package, &kept, false);
    assert_eq!(yields(), 1, "yielded before it was left");

    let mut again = 0;
    let second = asks(link, (session, 3), &["yield-v1"], |response| {
        if response.request_id == 2 {
            again = period(&response.answer);
        }
        let script = [
            retake(3, held),
            yielding(3),
            take(3),
            yielding(3),
            retake(3, again),
            None,
        ];
        script[response.request_id as usize - 1].clone()
    });
    let granted = matches!(second[1], client::Answer::Retaken(_));
    assert!(granted, "no period started in the gap: {second:?}");
    assert_eq!(second[5], client::Answer::RetakeDeclined, "{second:?}");
    ended(3);
    assert_eq!(yields(), 1, "a yielded session is owed no Yield");

    local.send("\x1dx").unwrap();
    assert_eq!(local.wait_exit().unwrap(), 0, "{}", local.screen());
    kill_session(&relay.package, &kept);
    finish(&relay.package);
    relay.stop();
    hub.assert_clean();
}
