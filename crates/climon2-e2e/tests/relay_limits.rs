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
use climon2_test_term::give_up;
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
    path::{Path, PathBuf},
    process::Stdio,
    thread,
    time::{Duration, Instant},
};
use support::{
    Package, TIMEOUT, kill_session,
    pair::{RelayHome, hub_monitor_with, kept, leave, lists, pair, rename, rows},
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
    let second = kept(&relay.package, &["/bin/sleep", "120"]);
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
        true => (relay.session().to_owned(), RELAYED, "/bin/sleep 120"),
        false => (second.clone(), "/bin/sleep 120", RELAYED),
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

/// How often a stand-in that waits on something outside the link looks.
const POLL: Duration = Duration::from_millis(50);

/// A hub monitor stand-in's byte stream: one loopback connection, and its
/// clock.
/// While it is held, the stand-in reads nothing: from when the stream
/// opened until `released` says so.
struct Dialled<'a> {
    stream: TcpStream,
    started: Instant,
    opened: &'a Cell<bool>,
    released: Option<Box<dyn FnMut() -> bool + 'a>>,
    /// The longest one wait for bytes lasts.
    longest: Duration,
}

impl<'a> Dialled<'a> {
    fn new(
        stream: TcpStream,
        opened: &'a Cell<bool>,
        released: Option<Box<dyn FnMut() -> bool + 'a>>,
    ) -> Self {
        Self {
            stream,
            started: Instant::now(),
            opened,
            released,
            longest: Duration::MAX,
        }
    }

    /// Waits no longer than a poll for bytes, so the stand-in sees promptly
    /// what changes outside the link.
    fn polling(self) -> Self {
        Self {
            longest: POLL,
            ..self
        }
    }

    /// Whether the stand-in reads nothing for now. Once released, it reads
    /// freely to the end.
    fn held(&mut self) -> bool {
        let Some(released) = &mut self.released else {
            return false;
        };
        if !self.opened.get() {
            return false;
        }
        let held = !released();
        if !held {
            self.released = None;
        }
        held
    }
}

impl Carrier for Dialled<'_> {
    fn now(&mut self) -> Time {
        Time::since_start(self.started.elapsed())
    }

    fn send(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.stream.write_all(bytes)
    }

    fn receive(&mut self, buffer: &mut [u8], wait: Option<Duration>) -> io::Result<usize> {
        let wait = wait
            .unwrap_or(POLL)
            .clamp(Duration::from_millis(1), self.longest);
        if self.held() {
            thread::sleep(wait.min(Duration::from_millis(5)));
            return Err(io::Error::new(io::ErrorKind::TimedOut, "not read yet"));
        }
        self.stream.set_read_timeout(Some(wait))?;
        match self.stream.read(buffer) {
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                Err(io::Error::new(io::ErrorKind::TimedOut, "nothing arrived"))
            }
            other => other,
        }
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

/// Randomness for the stand-in: a xorshift seeded from the clock.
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

/// LIM-11 at the Fault layer (L4, LM11): a link peer stand-in plays the
/// hub monitor `hub` paired as and takes control of `flood`, which floods,
/// reading everything the relay sends but granting no credit past the
/// stream's first 16 KiB.
/// Once the stream's events have waited for credit for three quarters of
/// the relay's `deadlines.delivery_stall_ms`, the relay ends the stream as
/// fallen behind, not before, and the session keeps running. What the
/// stream said, in order, and how long after the stand-in asked to open it
/// the end came: the relay's wait starts after that ask, so the time is at
/// least the wait however slow the machine.
fn starved(hub: &Package, relay: &RelayHome, flood: &str) -> (Vec<RelayStream>, Duration) {
    stand_in(hub, relay, flood, STARVING)
}

/// What a stand-in that reads as `reading` says heard on the stream of
/// `flood`, as [`starved`] does.
fn stand_in(
    hub: &Package,
    relay: &RelayHome,
    flood: &str,
    reading: Reading,
) -> (Vec<RelayStream>, Duration) {
    let mut end = dialling(hub);
    let session = flood.parse::<climon2_core::SessionId>().unwrap().bytes();
    let stream = TcpStream::connect(relay.listen()).unwrap();
    if reading.stalls {
        receive_buffer(&stream, 65_536);
    }
    let started = Instant::now();
    let mut said = Vec::new();
    let opened = Cell::new(false);
    let mut asked = None;
    let between = |end: &mut HubEnd| {
        assert!(
            started.elapsed() < TIMEOUT,
            "the stream never ended: {} records, the last {:?}",
            said.len(),
            said.last()
        );
        let records = end.records();
        // What the stand-in sends in reply goes out at once.
        let replied = [Next::Wait, Next::Step][usize::from(!records.is_empty())];
        for record in records {
            match record {
                RelayRecord::Advertisement(Advertisement::Session(advertised))
                    if advertised.id == session && asked.is_none() =>
                {
                    asked = Some(Instant::now());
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
    let mut wire = Dialled::new(stream, &opened, released);
    let seed = started.elapsed().as_nanos() as u64 | 1;
    drive(&mut end, &mut wire, &mut Seeded(seed), between).unwrap();
    assert!(opened.get(), "the stream never opened");
    (said, asked.expect("the stream was asked for").elapsed())
}

/// A kept session of `relay`'s that writes about 1.3 MB a second until killed.
fn flooding(relay: &RelayHome) -> String {
    kept(
        &relay.package,
        &[
            "/bin/bash",
            "-c",
            "while true; do head -c 65536 /dev/zero | tr '\\0' x; sleep 0.05; done",
        ],
    )
}

/// LIM-11 and the relay's sending rule at the Fault layer (LM11): a
/// stand-in credits the flooding session's stream its whole 1 MiB event
/// queue and grants back what it reads, as a hub monitor does, but once
/// the stream has opened it reads nothing, as over a link too slow to
/// carry anything, until the relay's log says the stream fell behind.
/// The relay hands the link no more than its socket takes, so its events
/// wait on the relay, for room, where it can drop them. The stream falls
/// behind, and its Stream ended arrives while its credit still had room
/// for another of the longest events that crossed: the relay held events
/// back for room, not for credit. A relay that handed the link all its
/// credit allows would send nearly the whole mebibyte first. The relay's
/// wait never ends while nothing is read, so how fast the machine runs
/// changes when the stream falls behind, never whether, nor what crossed
/// before its end.
#[test]
fn lim_11_a_slow_reading_hub_monitor_hears_a_stream_fell_behind_promptly() {
    let config = relay_limits(json!({"deadlines": {"delivery_stall_ms": 2000}}));
    let mut relay = RelayHome::start_configured(&config);
    let flood = flooding(&relay);
    let hub = Package::new();
    pair(&hub, &mut relay);
    let slow = Reading {
        credit: 1_048_576,
        grants: true,
        stalls: true,
    };
    let (said, after) = stand_in(&hub, &relay, &flood, slow);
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
        "{crossed} bytes after {after:?}"
    );

    kill_session(&relay.package, &flood);
    relay.stop();
    hub.assert_clean();
}

/// LIM-11 at the Fault layer (L4, LM11): see [`starved`]. The run report
/// that ends the stream proves the client left deliberately: its Leave
/// was confirmed, so the session keeps running. The session writes about
/// 1.3 MB a second, busy but within what its daemon queues for one
/// attachment (16 MiB) in the 1.5 seconds the relay waits: a flood that
/// fills that sooner is dropped by the daemon first.
#[test]
fn lim_11_a_stream_without_credit_is_left_and_its_session_runs_on() {
    let config = relay_limits(json!({"deadlines": {"delivery_stall_ms": 2000}}));
    let mut relay = RelayHome::start_configured(&config);
    let flood = flooding(&relay);
    let hub = Package::new();
    pair(&hub, &mut relay);
    let (said, after) = starved(&hub, &relay, &flood);
    assert!(after >= Duration::from_millis(1500), "{after:?}");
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
    asked: bool,
    /// Every answer so far, as its request's ID and its outcome.
    answers: Vec<(u64, u32)>,
}

impl Typist {
    /// Drives `end` over `stream` until `count` requests are answered:
    /// the answers.
    fn run(mut self, mut end: HubEnd, stream: TcpStream, count: usize) -> Vec<(u64, u32)> {
        let opened = Cell::new(false);
        // The flood ends seconds before the link's next keepalive would
        // wake the stand-in, and the session daemon loses a reader that
        // takes nothing for five seconds: the stand-in looks for the flood's
        // end at every poll, not only when the link says something.
        let mut wire = Dialled::new(stream, &opened, None).polling();
        let between = |end: &mut HubEnd| {
            let records = end.records();
            let mut credit: u32 = records.iter().map(|record| self.hear(end, record)).sum();
            if !self.asked && self.flooded.exists() {
                self.ask(end);
                credit += 1 << 20;
            }
            if self.asked && credit > 0 {
                let record = HubStream::Credit(credit);
                end.send(&HubRecord { stream: 1, record }).unwrap();
            }
            if self.answers.len() == count {
                return Ok(Next::Stop);
            }
            Ok([Next::Wait, Next::Step][usize::from(credit > 0)])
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
        self.asked = true;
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
/// credit, so the daemon's test hook keeps a reader that takes nothing for
/// ten minutes, not five seconds (#1296): how slow the machine runs never
/// decides the outcome. In a test build only: a release archive has no
/// hook, and its daemon would race the stand-in.
#[test]
fn lim_02_a_relayed_flood_never_makes_the_relay_refuse_a_request() {
    if support::library::archive() {
        return;
    }
    let patient = json!({"delivery_stall_ms": 600_000, "operation_ms": 600_000});
    let mut relay = RelayHome::start_configured(&relay_limits(json!({"deadlines": patient})));
    let file = |name: &str| relay.package.isolation.home().join(name);
    let (go, flooded) = (file("go"), file("flooded"));
    let script = format!(
        "until [ -e {} ]; do sleep 0.05; done; \
         head -c 4000000 /dev/zero | tr '\\0' x; touch {}; sleep 1000",
        go.display(),
        flooded.display()
    );
    let flood = patiently_kept(&relay.package, &script);
    let hub = Package::new();
    pair(&hub, &mut relay);
    let typist = Typist {
        session: flood.parse::<climon2_core::SessionId>().unwrap().bytes(),
        go,
        flooded,
        authority: None,
        asked: false,
        answers: Vec::new(),
    };
    let end = dialling(&hub);
    let stream = TcpStream::connect(relay.listen()).unwrap();
    let playing = thread::spawn(move || typist.run(end, stream, 19));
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

/// A kept session of `package`'s that runs `script` in bash, as [`kept`]
/// starts one, whose daemon loses a reader only after ten minutes without
/// progress (`CLIMON2_DAEMON_NO_PROGRESS_MS`, a test hook): its full ID.
fn patiently_kept(package: &Package, script: &str) -> String {
    let args = ["exec", "--detached", "/bin/bash", "-c", script];
    let patient = [("CLIMON2_DAEMON_NO_PROGRESS_MS", Path::new("600000"))];
    let output = support::scripted_with(package, "c2", &args, Stdio::piped(), &patient);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    String::from_utf8(output.stdout)
        .unwrap()
        .trim_end()
        .to_owned()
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
        .map(|_| kept(&relay.package, &["/bin/sleep", "120"]))
        .collect();
    let hub = Package::new();
    pair(&hub, &mut relay);
    rename(&hub, &["yak"]);
    let mut monitor = hub_monitor_with(&hub, json!({}));
    let listed = [8, 10][usize::from(support::library::archive())];
    let served = |screen: &str| rows(screen).len() == listed;
    if monitor.wait_for_screen(TIMEOUT, served).is_err() {
        panic!("{} rows", rows(&monitor.screen()).len());
    }
    if support::library::archive() {
        thread::sleep(Duration::from_secs(2));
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
    let stuck = kept(&relay.package, &["/bin/sleep", "120"]);
    let hub = Package::new();
    pair(&hub, &mut relay);
    rename(&hub, &["yak"]);
    let mut monitor = hub_monitor_with(&hub, json!({}));
    lists(
        &mut monitor,
        &[
            &["Idle", "yak", "/bin/sleep 120"],
            &["Idle", "yak", RELAYED],
        ],
    );
    let paused = daemon(&relay.package, &stuck);
    kill(paused, Signal::SIGSTOP).unwrap();
    // The link ends as a lost link does: the hub monitor is killed.
    kill(monitor_process(&hub), Signal::SIGKILL).unwrap();
    drop(monitor);
    // Every time below is one the relay stamped on its log, so none
    // depends on how fast this machine runs the test.
    let ended = |session: &str| format!("session stream ended session={session}");
    let gave_up = logged_at(&relay.package, &ended(&stuck));
    // The relay logs the link lost before it asks any client to leave, so
    // its wait for the Leave starts after this line. No link comes after
    // the hub monitor's, so the last such line is its link's.
    let lost = logged_at(&relay.package, "relay link lost");
    let waited = gave_up - lost;
    assert!(
        waited >= time::Duration::milliseconds(LEAVE_MS.into()),
        "{waited}"
    );
    // Not delayed: the other session's Leave was done before the relay gave
    // up on the stopped daemon.
    let answered = logged_at(&relay.package, &ended(relay.session()));
    assert!(answered < gave_up, "{answered} {gave_up}");
    kill(paused, Signal::SIGCONT).unwrap();

    kill_session(&relay.package, &stuck);
    relay.stop();
    hub.assert_clean();
}
