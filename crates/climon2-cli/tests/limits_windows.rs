//! The Pair layer of LIM-01, LIM-03, LIM-04, LIM-05, ADV-02 and ADV-06 on
//! Windows (#550; spec #488). A packaged relay runs within `relay.limits`,
//! real session daemons behind it, and a packaged hub monitor, or a reading
//! stand-in hub monitor, links to it over loopback, under the Windows
//! Terminal model. Expectations are the Unix suites' (`climon2-e2e`'s
//! `streams` and `relay_limits`).
#![cfg(windows)]
// Each test binary uses part of it.
#[allow(dead_code)]
mod support;

use climon2_link_peers::{
    EndReason, RelayStream, Session,
    reader::{self, Reading, STARVING},
};
use climon2_test_term::HostModel;
use serde_json::{Value, json};
use std::{env, thread, time::Duration};
use support::{
    TIMEOUT,
    hub::{Hub, lists, rows},
    pair::{RELAYED, RelayHome, host_name, links_file, logged, outside},
    remote::*,
};

climon2_test_term::outside_relay!();

const MODEL: HostModel = HostModel::WindowsTerminal;
const MIB: u64 = 1 << 20;
/// A run report's Leave confirmed by the session daemon, as the client
/// interface numbers it.
const LEAVE_CONFIRMED: u32 = 2;

/// Whether the binaries under test are a release archive's, which have no
/// test hooks.
fn archive() -> bool {
    env::var_os("CLIMON2_E2E_ARCHIVE").is_some()
}

/// Pairs a new hub with `relay` and names the relay `yak`.
fn paired(relay: &mut RelayHome, monitor: Value) -> Hub {
    let hub = Hub::new(monitor).unwrap();
    let pin = relay.mint();
    hub.pair(&relay.listen().to_string(), &pin);
    hub.ran(&["monitor", "edit", &host_name(), "--name", "yak"]);
    hub
}

fn relay_limits(limits: Value) -> String {
    json!({"relay": {"limits": limits}}).to_string()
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

/// The keys `hub` holds for the one relay it remembers: its own private
/// key and the relay's public key.
fn keys(hub: &Hub) -> ([u8; 32], [u8; 32]) {
    let file = links_file(&hub.home, "relays.json").unwrap();
    let record = &file["relays"][0];
    (
        key(&record["private_key"]),
        key(&record["relay_public_key"]),
    )
}

/// A session id as its 16 bytes.
fn id(text: &str) -> [u8; 16] {
    text.parse::<climon2_core::SessionId>().unwrap().bytes()
}

/// A session titled `Flood` that writes 64 KiB of `x` every 50 ms, about
/// 1.3 MB a second, until the work folder holds `finish`.
fn flooding(relay: &RelayHome) -> String {
    relay.headless(
        "param($Dir)\n\
         $b = [char]7; $e = [char]27\n\
         [Console]::Write(\"$e]2;Flood$b\")\n\
         $x = 'x' * 65536\n\
         while (-not (Test-Path \"$Dir\\finish\")) {\n\
             [Console]::Write($x); Start-Sleep -Milliseconds 50\n\
         }\n",
    )
}

/// The monitor's parser, and what one stream reserves: its queues and
/// frame, `request_bytes`, `event_bytes` (16 MiB here) and
/// `wire_frame_bytes`.
const PARSER: u64 = 2_097_152;
const EVENTS: u64 = 16_777_216;
const STREAM: u64 = 262_144 + EVENTS + MIB;
/// What one link holds: one read of 16,384 bytes and its largest record.
const LINK: u64 = 16_384 + MIB;

/// LIM-01 at the Pair layer (LM1-2): remote sessions count against
/// `monitor.limits` as local ones do, with no budget of their own: each
/// stream reserves its queues and one frame and nothing for a client
/// library, and the link holds its buffers beside them, as the advertised
/// listings do (ADV-06), so with room for the parser, the link, the
/// listings and two streams, the third remote session waits as `Awaiting
/// resources`, saying what is short.
#[test]
fn lim_01_remote_sessions_count_against_the_hub_monitors_own_limits() {
    outside(
        "lim_01_remote_sessions_count_against_the_hub_monitors_own_limits",
        || {
            let Some(mut relay) = RelayHome::start(MODEL) else {
                return;
            };
            watched(&relay, "Alpha");
            watched(&relay, "Beta");
            let reading = paired(&mut relay, json!({}));
            let (own, relay_key) = keys(&reading);
            let advertised = reader::snapshot(relay.listen(), own, relay_key, TIMEOUT);
            assert_eq!(advertised.len(), 3);
            let listed: u64 = advertised.iter().map(listing).sum();
            let memory = json!({
                "total_bytes": PARSER + LINK + listed + 3 * STREAM - 1,
                "client_bytes": 41_943_040,
                "history_bytes_total": 16_777_216,
                "history_bytes_per_session": 16_777_216,
                "queue_bytes_total": 33_554_432,
            });
            let limits = json!({
                "memory": memory,
                "queues": {"event_bytes": EVENTS},
                "resources": {"release_bytes": 1_048_576},
                "retry": {"admission_ms": 100},
            });
            let hub = paired(&mut relay, json!({"limits": limits}));
            let mut monitor = hub.monitor(MODEL);
            let admitted_two = |screen: &str| {
                let rows = rows(screen).unwrap_or_default();
                let awaiting = rows.iter().filter(|row| row.contains("Awaiting resources"));
                let started = rows
                    .iter()
                    .filter(|row| row.starts_with("Running") || row.starts_with("Idle"));
                rows.len() == 3 && awaiting.count() == 1 && started.count() == 2
            };
            if monitor.wait_for_screen(TIMEOUT, admitted_two).is_err() {
                panic!("{}", monitor.screen());
            }
            let short = format!(
                "not enough memory: {STREAM} bytes needed, {} bytes available",
                STREAM - 1
            );
            let log = logged(&hub.home, "monitor-");
            assert!(log.contains(&short), "{log}");

            hub.leave(monitor);
            relay.stop();
        },
    );
}

/// One Session record's bytes, as the Session page lays it out.
fn listing(session: &Session) -> u64 {
    let counted = |bytes: &[u8]| 4 + bytes.len() as u64;
    let arguments: u64 = 4 + session
        .arguments
        .iter()
        .map(|argument| counted(argument))
        .sum::<u64>();
    1 + 16
        + 4
        + 4
        + counted(&session.command)
        + arguments
        + counted(&session.working_directory)
        + 24
        + counted(session.release.as_bytes())
}

/// LIM-04 at the Pair layer (LM10, W15): one remote session floods its
/// output while the hub monitor holds only what its event queue has room
/// for; another session on the same link still takes the hub monitor's
/// input, a session started meanwhile is still advertised, and the
/// flooding session is neither failed nor ended.
#[test]
fn lim_04_a_flooding_remote_session_never_stalls_the_link() {
    outside(
        "lim_04_a_flooding_remote_session_never_stalls_the_link",
        || {
            let Some(mut relay) = RelayHome::start(MODEL) else {
                return;
            };
            flooding(&relay);
            watched(&relay, "Beta");
            let hub = paired(&mut relay, json!({}));
            let mut monitor = hub.monitor(MODEL);
            lists(
                &mut monitor,
                &[
                    &["yak", "Flood"],
                    &["Running", "yak", "Beta"],
                    &["yak", RELAYED],
                ],
            );
            support::hub::escape(&mut monitor);
            enter(&mut monitor, "Beta");
            shows(&mut monitor, "SIZE 29 120");
            shows(&mut monitor, "Controlling");
            monitor.send("through the flood").unwrap();
            received_by(&relay, "Beta", "through the flood");
            watched(&relay, "Gamma");
            monitor.send("\x1ds").unwrap();
            lists(
                &mut monitor,
                &[
                    &["yak", "Flood"],
                    &["Running", "yak", "Beta"],
                    &["Running", "yak", "Gamma"],
                    &["yak", RELAYED],
                ],
            );
            let screen = monitor.screen();
            assert!(
                !screen.contains("Unavailable") && !screen.contains("Failed"),
                "{screen}"
            );

            hub.leave(monitor);
            relay.stop();
        },
    );
}

/// What the installed release's client library is qualified to need: a
/// release of 64 MiB, and for each client its library's share at the
/// default limits (queues of 256 KiB and 1 MiB, a 1 MiB frame and its
/// 1 MiB instance), an owner stack and two workers' of 2 MiB each.
const RELEASE: u64 = 64 * MIB;
const CLIENT: u64 = 262_144 + 3 * MIB + 3 * 2 * MIB;
/// What one open connection holds: one read and its largest record.
const BUFFERS: u64 = 16_384 + MIB;

/// LIM-03 at the Pair layer (LM7, W12): with room in `relay.limits` for the
/// release and one client beside the link's buffers, the second session's
/// stream is refused as "relay out of resources": the hub monitor shows
/// that row `Awaiting resources` while the first carries on. Once the first
/// session ends and its client is joined, the hub monitor's next attempt,
/// at its admission rate, is admitted.
#[test]
fn lim_03_a_full_relay_is_awaited_and_admits_once_it_has_room() {
    outside(
        "lim_03_a_full_relay_is_awaited_and_admits_once_it_has_room",
        || {
            let total = RELEASE + BUFFERS + 2 * CLIENT - 1;
            let config = relay_limits(json!({"memory": {"total_bytes": total}}));
            let Some(mut relay) = RelayHome::start_configured(MODEL, &config, &[]) else {
                return;
            };
            let second = watched(&relay, "Second");
            let hub = paired(
                &mut relay,
                json!({"limits": {"retry": {"admission_ms": 100}}}),
            );
            let mut monitor = hub.monitor(MODEL);
            let one_awaits = |screen: &str| {
                let rows = rows(screen).unwrap_or_default();
                let awaiting = rows
                    .iter()
                    .filter(|row| row.starts_with("Awaiting resources"));
                rows.len() == 2 && awaiting.count() == 1
            };
            if monitor.wait_for_screen(TIMEOUT, one_awaits).is_err() {
                panic!("{}", monitor.screen());
            }
            let screen = monitor.screen();
            let started = rows(&screen)
                .unwrap()
                .into_iter()
                .find(|row| !row.starts_with("Awaiting resources"))
                .unwrap();
            let (ended, gone, waiting) = match started.contains(RELAYED) {
                true => (relay.session().to_owned(), RELAYED, "pwsh.exe"),
                false => (second.clone(), "Second", RELAYED),
            };
            kill_session(&relay, &ended);
            lists(&mut monitor, &[&["yak", waiting], &["Failed", "yak", gone]]);
            let screen = monitor.screen();
            assert!(!screen.contains("Awaiting resources"), "{screen}");

            hub.leave(monitor);
            relay.stop();
        },
    );
}

/// LIM-05 and the relay's sending rule at the Fault layer (LM11): a
/// stand-in credits the flooding session's stream its whole 1 MiB event
/// queue and grants back what it reads, as a hub monitor does, but reads
/// only 64 KiB a second. The stream ends as fallen behind, its Leave
/// confirmed and a passive retry offered, and the session runs on: what the
/// spec's no-credit rule promises. On Windows the end is bound by the
/// credit plus the stall deadline, not by the credit alone (see below).
#[test]
fn lim_05_a_slow_reading_hub_monitor_hears_a_stream_fell_behind_promptly() {
    outside(
        "lim_05_a_slow_reading_hub_monitor_hears_a_stream_fell_behind_promptly",
        || {
            let config = relay_limits(json!({"deadlines": {"delivery_stall_ms": 2000}}));
            let Some(mut relay) = RelayHome::start_configured(MODEL, &config, &[]) else {
                return;
            };
            let flood = flooding(&relay);
            let hub = paired(&mut relay, json!({}));
            let (own, relay_key) = keys(&hub);
            let slow = Reading {
                credit: 1_048_576,
                grants: true,
                rate: Some(65_536),
            };
            let heard = reader::read(
                relay.listen(),
                own,
                relay_key,
                id(&flood),
                slow,
                TIMEOUT * 2,
            );
            // What the stand-in read in each second after the stream opened:
            // a slow end tells a relay that never felt the link's
            // backpressure from a session that wrote too little to cause it.
            let mut read = std::collections::BTreeMap::<u64, usize>::new();
            for (at, bytes) in &heard.arrived {
                *read.entry(at.as_secs()).or_default() += bytes;
            }
            // Printed on every run, so a slow one that passes says why too.
            eprintln!(
                "ended after {:?}; bytes read in each second: {read:?}",
                heard.after
            );
            let Some(RelayStream::Ended(ended)) = heard.said.last() else {
                panic!("{:?}", heard.said);
            };
            assert_eq!(ended.reason, EndReason::FellBehind, "{ended:?}");
            assert_eq!(ended.leave, LEAVE_CONFIRMED, "{ended:?}");
            assert_eq!(
                ended.retry,
                climon2_core::native::RETRY_PASSIVE,
                "{ended:?}"
            );
            // Windows' send autotuning can hold about a mebibyte, so the relay
            // may feel no backpressure before the reader's credit is spent:
            // the end can then come only once the credit has crossed the
            // slow link and the events have waited out the stall deadline.
            // The owner accepted that end (#659), so the bound is the credit
            // plus what the reader takes during the stall deadline, with a
            // second's slack; a relay that never ended the stream would read
            // on until the reader's deadline.
            let stall_seconds = 2;
            let rate = slow.rate.unwrap() as usize;
            let bound = slow.credit as usize + rate * (stall_seconds + 1);
            let total: usize = read.values().sum();
            assert!(
                total <= bound,
                "read {total} bytes, past the credit and the stall deadline ({bound}), \
                 before the end after {:?}; bytes read in each second: {read:?}",
                heard.after
            );
            let still = c2(&relay, &["list"]);
            assert!(
                String::from_utf8_lossy(&still.stdout).contains(&flood),
                "the session ended: {still:?}"
            );
            relay.stop();
        },
    );
}

/// LIM-05 at the Fault layer (L4, LM11): a stand-in plays the paired hub
/// monitor and takes control of a flooding session, reading everything but
/// granting no credit past the stream's first 16 KiB. Once its events have
/// waited for credit for three quarters of `deadlines.delivery_stall_ms`,
/// the relay ends the stream as fallen behind, not before. Its Leave was
/// confirmed, so the session keeps running.
#[test]
fn lim_05_a_stream_without_credit_is_left_and_its_session_runs_on() {
    outside(
        "lim_05_a_stream_without_credit_is_left_and_its_session_runs_on",
        || {
            let config = relay_limits(json!({"deadlines": {"delivery_stall_ms": 2000}}));
            let Some(mut relay) = RelayHome::start_configured(MODEL, &config, &[]) else {
                return;
            };
            let flood = flooding(&relay);
            let hub = paired(&mut relay, json!({}));
            let (own, relay_key) = keys(&hub);
            let heard = reader::read(
                relay.listen(),
                own,
                relay_key,
                id(&flood),
                STARVING,
                TIMEOUT,
            );
            assert!(
                heard.after >= Duration::from_millis(1500),
                "{:?}",
                heard.after
            );
            let Some(RelayStream::Ended(ended)) = heard.said.last() else {
                panic!("{:?}", heard.said);
            };
            assert_eq!(ended.reason, EndReason::FellBehind, "{:?}", heard.said);
            assert_eq!(ended.leave, LEAVE_CONFIRMED, "{ended:?}");
            assert_eq!(
                ended.retry,
                climon2_core::native::RETRY_PASSIVE,
                "{ended:?}"
            );
            let events = heard
                .said
                .iter()
                .filter(|record| matches!(record, RelayStream::Event(_)));
            assert!(events.count() > 0, "{:?}", heard.said);
            let log = logged(&relay.home, "relay-");
            assert!(
                log.contains(&format!("session stream fell behind session={flood} ")),
                "{log}"
            );
            let still = c2(&relay, &["list"]);
            assert!(
                String::from_utf8_lossy(&still.stdout).contains(&flood),
                "the session ended: {still:?}"
            );
            relay.stop();
        },
    );
}

/// ADV-06 at the Relay and Pair layers (LM3, RT2): with 10 live sessions in
/// its home and, in a test build, room to advertise 8
/// (`CLIMON2_RELAY_SESSIONS_MOST`), the relay advertises 8 and says on its
/// screen that 2 are not served, and the hub monitor lists the 8. A release
/// archive has no test hook: there all 10 are listed, and the screen says
/// nothing of sessions not served.
#[test]
fn adv_06_a_relay_with_more_sessions_than_it_may_advertise_says_so() {
    outside(
        "adv_06_a_relay_with_more_sessions_than_it_may_advertise_says_so",
        || {
            let hook = [("CLIMON2_RELAY_SESSIONS_MOST", "8")];
            let Some(mut relay) = RelayHome::start_configured(MODEL, "{}", &hook) else {
                return;
            };
            for at in 0..9 {
                watched(&relay, &format!("Other{at}"));
            }
            let hub = paired(&mut relay, json!({}));
            let mut monitor = hub.monitor(MODEL);
            let listed = [8, 10][usize::from(archive())];
            let served = |screen: &str| rows(screen).is_some_and(|rows| rows.len() == listed);
            if monitor.wait_for_screen(TIMEOUT, served).is_err() {
                panic!("{}", monitor.screen());
            }
            if archive() {
                thread::sleep(Duration::from_secs(2));
                let screen = relay.screen();
                assert!(!screen.contains("not served"), "{screen}");
            } else {
                relay.wait_for("2 sessions are not served");
            }
            hub.leave(monitor);
            relay.stop();
        },
    );
}

/// ADV-02 at the Pair layer (A): a stand-in hub monitor paired with a
/// packaged relay reads its advertisement. Each Session record carries the
/// session id, the command, arguments and working directory as the session
/// was started, its depth, creation time and release. The session's socket
/// path, its daemon's process id and start time appear in none of its
/// fields.
#[test]
fn adv_02_each_advertised_session_carries_what_it_ran_and_nothing_private() {
    outside(
        "adv_02_each_advertised_session_carries_what_it_ran_and_nothing_private",
        || {
            let Some(mut relay) = RelayHome::start(MODEL) else {
                return;
            };
            let hub = paired(&mut relay, json!({}));
            let (own, relay_key) = keys(&hub);
            let advertised = reader::snapshot(relay.listen(), own, relay_key, TIMEOUT);
            let [session] = &advertised[..] else {
                panic!("{} sessions", advertised.len());
            };
            let metadata = relay
                .home
                .sessions()
                .into_iter()
                .next()
                .expect("the relayed session's metadata");
            assert_eq!(session.id, id(relay.session()));
            assert_eq!(session.depth, 1);
            assert_eq!(session.release, env!("CARGO_PKG_VERSION"));
            let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
            assert!(text(&session.command).ends_with("pwsh.exe"), "{session:?}");
            let arguments: Vec<_> = session.arguments.iter().map(|a| text(a)).collect();
            assert!(arguments.contains(&"-File".to_owned()), "{arguments:?}");
            assert!(
                arguments
                    .iter()
                    .any(|argument| argument.ends_with("session-0.ps1")),
                "{arguments:?}"
            );
            assert!(!session.working_directory.is_empty());
            let fields = [
                text(&session.command),
                arguments.join(" "),
                text(&session.working_directory),
                text(&session.created_at),
                session.release.clone(),
            ]
            .join("\n");
            let socket = format!("{:?}", metadata.socket_path);
            let socket_name = socket
                .trim_matches('"')
                .rsplit(['\\', '/'])
                .next()
                .unwrap()
                .to_owned();
            assert!(!fields.contains(&socket_name), "{socket_name}: {fields}");
            // The process id and start time are numbers: they must not be
            // any whole number in the fields.
            let numbers: Vec<&str> = fields
                .split(|character: char| !character.is_ascii_digit())
                .filter(|number| !number.is_empty())
                .collect();
            for private in [
                metadata.daemon_pid.to_string(),
                metadata.daemon_start_time.to_string(),
            ] {
                assert!(!numbers.contains(&private.as_str()), "{private}: {fields}");
            }
            relay.stop();
        },
    );
}
