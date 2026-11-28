//! #514 (spec #488): the Pair, Relay and Fault layers of LIM-03, LIM-05,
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
use nix::{
    sys::signal::{Signal, kill},
    unistd::Pid,
};
use serde_json::{Value, json};
use std::{
    fs,
    io::{self, Read, Write},
    net::TcpStream,
    process::Command,
    thread,
    time::{Duration, Instant},
};
use support::{
    Package, TIMEOUT, kill_session,
    pair::{RelayHome, headless, hub_monitor_with, leave, lists, pair, rename, rows},
};

const MIB: u64 = 1 << 20;
/// What the installed release's client library is qualified to need: a
/// release of 64 MiB, and for each client its library's share at the
/// default limits (queues of 256 KiB and 1 MiB, a 1 MiB frame and its 1 MiB
/// instance), an owner stack and two workers' of 2 MiB each.
const RELEASE: u64 = 64 * MIB;
const CLIENT: u64 = 262_144 + 3 * MIB + 3 * 2 * MIB;
/// What one open connection holds: one read and its largest record.
const BUFFERS: u64 = 16_384 + MIB;
/// The headless session every relay home starts with.
const RELAYED: &str = "/bin/bash -c until";
/// A run report's Leave confirmed by the session daemon, as the client
/// interface numbers it.
const LEAVE_CONFIRMED: u32 = 2;

fn relay_limits(limits: Value) -> String {
    json!({"relay": {"limits": limits}}).to_string()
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

/// Waits until `package`'s relay log holds `text`, and gives how long
/// that took from `since`.
fn logged_by(package: &Package, text: &str, since: Instant) -> Duration {
    let deadline = Instant::now() + TIMEOUT;
    while !logged(package, "relay-").contains(text) {
        assert!(Instant::now() < deadline, "{text} never logged");
        thread::sleep(Duration::from_millis(10));
    }
    since.elapsed()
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
    let monitors: Vec<_> = hub
        .isolation
        .owned_pids()
        .into_iter()
        .filter(|pid| {
            let exe = fs::read_link(format!("/proc/{pid}/exe")).unwrap_or_default();
            let ps = Command::new("/bin/ps")
                .args(["-p", &pid.to_string(), "-o", "comm="])
                .output()
                .map(|output| String::from_utf8_lossy(&output.stdout).into_owned())
                .unwrap_or_default();
            exe.ends_with("climon2-monitor") || ps.trim().ends_with("climon2-monitor")
        })
        .collect();
    assert_eq!(monitors.len(), 1, "{monitors:?}");
    Pid::from_raw(monitors[0])
}

/// LIM-03 at the Pair layer (LM7, W12): with room in `relay.limits` for
/// the release and one client beside the link's buffers, the second
/// session's stream is refused as "relay out of resources": the hub
/// monitor shows that row `Awaiting resources` while the first carries on.
/// Once the first session ends and its client is joined, the hub monitor's
/// next attempt, at its admission rate, is admitted.
#[test]
fn lim_03_a_full_relay_is_awaited_and_admits_once_it_has_room() {
    let total = RELEASE + BUFFERS + 2 * CLIENT - 1;
    let config = relay_limits(json!({"memory": {"total_bytes": total}}));
    let mut relay = RelayHome::start_configured(&config);
    let second = headless(&relay.package, &["/bin/sleep", "120"]);
    let hub = Package::new();
    pair(&hub, &mut relay);
    rename(&hub, &["yak"]);
    let mut monitor = hub_monitor_with(&hub, json!({"limits": {"retry": {"admission_ms": 100}}}));
    let one_awaits = |screen: &str| {
        let rows = rows(screen);
        let awaiting = rows
            .iter()
            .filter(|row| row.starts_with("Awaiting resources"));
        let idle = rows.iter().filter(|row| row.starts_with("Idle"));
        rows.len() == 2 && awaiting.count() == 1 && idle.count() == 1
    };
    if monitor.wait_for_screen(TIMEOUT, one_awaits).is_err() {
        panic!("{:?}", rows(&monitor.screen()));
    }
    let screen = monitor.screen();
    let started = rows(&screen)
        .into_iter()
        .find(|row| row.starts_with("Idle"))
        .unwrap();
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

/// A hub monitor stand-in's byte stream: one loopback connection, and its
/// clock.
struct Dialled(TcpStream, Instant);

impl Carrier for Dialled {
    fn now(&mut self) -> Time {
        Time::since_start(self.1.elapsed())
    }

    fn send(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.0.write_all(bytes)
    }

    fn receive(&mut self, buffer: &mut [u8], wait: Option<Duration>) -> io::Result<usize> {
        let wait = wait
            .unwrap_or(Duration::from_millis(50))
            .max(Duration::from_millis(1));
        self.0.set_read_timeout(Some(wait))?;
        match self.0.read(buffer) {
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                Err(io::Error::new(io::ErrorKind::TimedOut, "nothing arrived"))
            }
            other => other,
        }
    }
}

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

/// LIM-05 at the Fault layer (L4, LM11): a link peer stand-in plays the
/// hub monitor `hub` paired as and takes control of `flood`, which floods,
/// reading everything the relay sends but granting no credit past the
/// stream's first 16 KiB.
/// Once the stream's events have waited for credit for three quarters of
/// the relay's `deadlines.delivery_stall_ms`, the relay ends the stream as
/// fallen behind, not before, and the session keeps running. What the
/// stream said, in order, and how long after it opened the end came.
fn starved(hub: &Package, relay: &RelayHome, flood: &str) -> (Vec<RelayStream>, Duration) {
    let file = support::pair::links_file(hub, "relays.json").unwrap();
    let record = &file["relays"][0];
    let own = StaticKey::from_private(key(&record["private_key"]));
    let relay_key = PublicKey::from_bytes(key(&record["relay_public_key"]));
    let hello = Hello::new("9.9.9", "stand-in", 1_048_576).unwrap();
    let mut end = HubEnd::dialling(Revisions::published(), own, relay_key, hello);
    let session = flood.parse::<climon2_core::SessionId>().unwrap().bytes();
    let stream = TcpStream::connect(relay.listen()).unwrap();
    let started = Instant::now();
    let mut said = Vec::new();
    let mut opened = None;
    let mut asked = false;
    let between = |end: &mut HubEnd| {
        assert!(
            started.elapsed() < TIMEOUT,
            "the stream never ended: {said:?}"
        );
        for record in end.records() {
            match record {
                RelayRecord::Advertisement(Advertisement::Session(advertised))
                    if advertised.id == session && !asked =>
                {
                    asked = true;
                    let open = OpenStream {
                        session,
                        generation: 1,
                        credit: 16_384,
                    };
                    end.send(&HubRecord {
                        stream: 1,
                        record: HubStream::Open(open),
                    })
                    .unwrap();
                }
                RelayRecord::Stream { stream: 1, record } => {
                    if let RelayStream::Opened(_) = record {
                        let monitor = HubStream::Request(client::Request {
                            id: 1,
                            arguments: client::Arguments::Open(client::Open {
                                mode: 1,
                                geometry: client::Geometry {
                                    columns: 0,
                                    rows: 0,
                                },
                                required: vec!["daemon-wire-v1".into(), "monitor-v1".into()],
                                optional: Vec::new(),
                            }),
                        });
                        end.send(&HubRecord {
                            stream: 1,
                            record: monitor,
                        })
                        .unwrap();
                        let control = HubStream::Request(client::Request {
                            id: 2,
                            arguments: client::Arguments::TakeControl(1),
                        });
                        end.send(&HubRecord {
                            stream: 1,
                            record: control,
                        })
                        .unwrap();
                        opened = Some(Instant::now());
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
        Ok(Next::Wait)
    };
    let mut wire = Dialled(stream, Instant::now());
    let seed = started.elapsed().as_nanos() as u64 | 1;
    drive(&mut end, &mut wire, &mut Seeded(seed), between).unwrap();
    let opened = opened.expect("the stream opened");
    (said, opened.elapsed())
}

/// LIM-05 at the Fault layer (L4, LM11): see [`starved`]. The run report
/// that ends the stream proves the client left deliberately: its Leave
/// was confirmed, so the session keeps running.
#[test]
fn lim_05_a_stream_without_credit_is_left_and_its_session_runs_on() {
    let config = relay_limits(json!({"deadlines": {"delivery_stall_ms": 2000}}));
    let mut relay = RelayHome::start_configured(&config);
    let flood = headless(
        &relay.package,
        &[
            "/bin/bash",
            "-c",
            "until [ \"$SECONDS\" -ge 120 ]; do head -c 65536 /dev/zero | tr '\\0' x; done",
        ],
    );
    let hub = Package::new();
    pair(&hub, &mut relay);
    let (said, after) = starved(&hub, &relay, &flood);
    assert!(after >= Duration::from_millis(1500), "{after:?}");
    let Some(RelayStream::Ended(ended)) = said.last() else {
        panic!("{said:?}");
    };
    assert_eq!(ended.reason, EndReason::FellBehind, "{said:?}");
    assert_eq!(ended.leave, LEAVE_CONFIRMED, "{ended:?}");
    let events = said
        .iter()
        .filter(|record| matches!(record, RelayStream::Event(_)));
    assert!(events.count() > 0, "{said:?}");
    let log = logged(&relay.package, "relay-");
    assert!(
        log.contains(&format!("session stream fell behind session={flood} ")),
        "{log}"
    );
    let still = support::scripted(&relay.package, "c2", &["list"]);
    assert!(
        String::from_utf8_lossy(&still.stdout).contains(&flood),
        "the session ended: {still:?}"
    );

    kill_session(&relay.package, &flood);
    relay.stop();
    hub.assert_clean();
}

/// The packaged hub monitor in a terminal tall enough to list 130 rows,
/// with its selector open.
fn tall_hub_monitor(hub: &Package) -> climon2_test_term::Terminal {
    let home = hub.isolation.climon2_home();
    let suppressed = "{\"version\":1,\"suppress_key_introduction\":true}\n";
    fs::write(home.join("monitor-preferences.json"), suppressed).unwrap();
    let config = json!({"monitor": {"show_key_hints": false}});
    fs::write(home.join("config.jsonc"), config.to_string()).unwrap();
    let mut command = hub.command("c2");
    command.arg("monitor");
    let mut terminal = climon2_test_term::Terminal::spawn(command, 150, 120).unwrap();
    terminal.send("\x1ds").unwrap();
    terminal.wait_for_text("╟", TIMEOUT).unwrap();
    terminal
}

/// ADV-06 at the Relay and Pair layers (LM3, RT2): with 130 live sessions
/// in its home, the relay advertises 128 and says on its screen that 2 are
/// not served; the hub monitor lists the 128.
#[test]
fn adv_06_a_relay_with_more_than_128_sessions_serves_128_and_says_so() {
    let mut relay = RelayHome::start_lasting(900);
    let others: Vec<String> = thread::scope(|scope| {
        let starting: Vec<_> = (0..8)
            .map(|lane| {
                let package = &relay.package;
                scope.spawn(move || {
                    let count = 129 / 8 + usize::from(lane < 129 % 8);
                    let start = || headless(package, &["/bin/sleep", "900"]);
                    (0..count).map(|_| start()).collect::<Vec<_>>()
                })
            })
            .collect();
        starting
            .into_iter()
            .flat_map(|lane| lane.join().unwrap())
            .collect()
    });
    assert_eq!(others.len(), 129);
    let hub = Package::new();
    pair(&hub, &mut relay);
    rename(&hub, &["yak"]);
    let mut monitor = tall_hub_monitor(&hub);
    relay.wait_for(" 2 sessions are not served: at most 128 are");
    let served = |screen: &str| rows(screen).len() == 128;
    if monitor.wait_for_screen(TIMEOUT, served).is_err() {
        panic!("{} rows", rows(&monitor.screen()).len());
    }

    leave(monitor);
    for id in &others {
        kill_session(&relay.package, id);
    }
    relay.stop();
    hub.assert_clean();
}

/// LOSS-03 at the Relay and Fault layers (L5, LM11): the link is lost
/// while one session daemon is stopped and so never accepts the relay's
/// Leave.
/// The relay gives up on that daemon after `relay.limits`'
/// `deadlines.leave_ms`, and its Leave of the other session is not
/// delayed by it.
#[test]
fn loss_03_a_daemon_that_never_accepts_the_leave_is_given_up_on() {
    let config = relay_limits(json!({"deadlines": {"leave_ms": 3000}}));
    let mut relay = RelayHome::start_configured(&config);
    let stuck = headless(&relay.package, &["/bin/sleep", "120"]);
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
    let left = Instant::now();
    drop(monitor);
    let ended = |session: &str| format!("session stream ended session={session}");
    let answered = logged_by(&relay.package, &ended(relay.session()), left);
    assert!(answered < Duration::from_millis(2500), "{answered:?}");
    let gave_up = logged_by(&relay.package, &ended(&stuck), left);
    assert!(gave_up >= Duration::from_millis(3000), "{gave_up:?}");
    kill(paused, Signal::SIGCONT).unwrap();

    kill_session(&relay.package, &stuck);
    relay.stop();
    hub.assert_clean();
}
