//! The Pair layer of STR-01, STR-02, STR-04, STR-05, STR-06 and STR-07 on
//! Windows (#550; spec #488). A packaged hub monitor drives sessions on a
//! packaged relay's machine, real session daemons behind it, through
//! session streams, under the Windows Terminal model: it takes control,
//! types, resizes, kills and deletes as it does locally, while a local
//! client can always take a session back, and a copy made in a remote
//! session is offered only on the consent key. Expectations are the Unix
//! suites' (`climon2-e2e`'s `streams` and `clipboard_link`).
#![cfg(windows)]
// Each test binary uses part of it.
#[allow(dead_code)]
mod support;

use climon2_link_peers::proxy::{Direction, Proxy};
use climon2_test_term::{HostModel, Terminal};
use std::{
    collections::BTreeMap,
    fs,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use support::{
    TIMEOUT,
    hub::{Hub, escape, lists},
    pair::{RELAYED, RelayHome, host_name, logged, outside},
    remote::*,
};

climon2_test_term::outside_relay!();

const MODEL: HostModel = HostModel::WindowsTerminal;

/// A relay, and a hub paired with it that knows it as `yak`.
fn linked() -> Option<(Hub, RelayHome)> {
    let mut relay = RelayHome::start(MODEL)?;
    let hub = Hub::new(serde_json::json!({}))?;
    let pin = relay.mint();
    hub.pair(&relay.listen().to_string(), &pin);
    hub.ran(&["monitor", "edit", &host_name(), "--name", "yak"]);
    Some((hub, relay))
}

/// STR-01 and STR-05 at the Pair layer (U2): on a remote session the hub
/// monitor takes control, types and resizes, and the session sees each as
/// it would from a local monitor; its status arrives through its own
/// stream. Delete is a Kill across the stream: the session ends, its row
/// is dismissed, and the relay's machine runs no new session and has no
/// setting written. The relay records each, by session id only (LOG-03).
#[test]
fn str_01_the_hub_monitor_drives_a_remote_session_as_a_local_one() {
    outside(
        "str_01_the_hub_monitor_drives_a_remote_session_as_a_local_one",
        || {
            let Some((hub, mut relay)) = linked() else {
                return;
            };
            let alpha = watched(&relay, "Alpha");
            let before = sessions(&relay);
            let mut monitor = hub.monitor(MODEL);
            lists(
                &mut monitor,
                &[&["Running", "yak", "Alpha"], &["yak", RELAYED]],
            );
            escape(&mut monitor);
            enter(&mut monitor, "Alpha");
            shows(&mut monitor, "SIZE 29 120");
            shows(&mut monitor, "Controlling");
            monitor.send("typed here").unwrap();
            received_by(&relay, "Alpha", "typed here");
            monitor.resize(25, 100).unwrap();
            shows(&mut monitor, "SIZE 24 100");

            report_state(&relay, "Alpha", "idle");
            monitor.send("\x1ds").unwrap();
            monitor.send("\x7f\x7f\x7f\x7f\x7f").unwrap();
            lists(
                &mut monitor,
                &[&["Needs attention", "yak", "Alpha"], &["yak", RELAYED]],
            );

            monitor.send("Alpha").unwrap();
            lists(&mut monitor, &[&["Alpha"]]);
            monitor.send("\x1b[3~").unwrap();
            shows(&mut monitor, "Terminate and remove");
            monitor.send("\t\r").unwrap();
            sessions_until(&relay, |now| !now.contains(&format!("{alpha}.pty")));
            monitor.send("\x7f\x7f\x7f\x7f\x7f").unwrap();
            lists(&mut monitor, &[&["yak", RELAYED]]);
            let left: Vec<_> = before
                .iter()
                .filter(|name| !name.starts_with(&alpha))
                .cloned()
                .collect();
            assert_eq!(sessions(&relay), left, "no session started");
            assert!(!relay.home.home().join("config.jsonc").exists());

            hub.leave(monitor);
            relay.press_stop();
            relay.exited(0);
            let log = logged(&relay.home, "relay");
            for done in [
                "session stream opened",
                "hub monitor gained control of a session",
                "hub monitor asked to kill a session",
                "session stream ended",
            ] {
                let recorded = format!("{done} session={alpha}");
                assert!(log.contains(&recorded), "{recorded}:\n{log}");
            }
            assert!(log.contains("reason=ClientEnded"), "{log}");
            relay.finish();
        },
    );
}

/// STR-02 at the Pair layer: the relay creates a client instance, with its
/// library log, only when the hub monitor opens a stream, in the hub
/// monitor's generation; once the link drops and comes back, a new stream
/// runs a new instance in the next generation, and each run of the relay
/// numbers its streams from 1.
#[test]
fn str_02_a_reconnect_means_new_instances_and_new_streams() {
    outside(
        "str_02_a_reconnect_means_new_instances_and_new_streams",
        || {
            let Some((hub, mut relay)) = linked() else {
                return;
            };
            let id = relay.session().to_owned();
            assert!(library_logs(&relay, &id).is_empty(), "no stream yet");
            let mut monitor = hub.monitor(MODEL);
            lists(&mut monitor, &[&["yak", RELAYED]]);
            let deadline = Instant::now() + TIMEOUT;
            while library_logs(&relay, &id).is_empty() {
                assert!(Instant::now() < deadline, "no instance");
                thread::sleep(Duration::from_millis(50));
            }
            let logs = library_logs(&relay, &id);
            assert!(
                matches!(&logs[..], [one] if one.ends_with("-1.log")),
                "{logs:?}"
            );

            relay.restart(|| {});
            let deadline = Instant::now() + TIMEOUT;
            let logs = loop {
                let logs = library_logs(&relay, &id);
                if logs.len() == 2 || Instant::now() > deadline {
                    break logs;
                }
                thread::sleep(Duration::from_millis(50));
            };
            assert!(
                matches!(&logs[..], [first, second]
                    if first.ends_with("-1.log") && second.ends_with("-2.log")),
                "{logs:?}"
            );
            lists(&mut monitor, &[&["yak", RELAYED]]);

            hub.leave(monitor);
            relay.press_stop();
            relay.exited(0);
            let general = relay.home.home().join("logs").join("general");
            let mut runs: Vec<_> = fs::read_dir(general)
                .unwrap()
                .map(|entry| entry.unwrap().path())
                .filter(|path| {
                    path.file_name()
                        .unwrap()
                        .to_string_lossy()
                        .starts_with("relay-")
                })
                .collect();
            runs.sort();
            let opened: Vec<Vec<u32>> = runs
                .iter()
                .map(|run| {
                    fs::read_to_string(run)
                        .unwrap()
                        .lines()
                        .filter(|line| line.contains("session stream opened"))
                        .map(|line| line.split("stream=").nth(1).unwrap().parse().unwrap())
                        .collect()
                })
                .collect();
            assert_eq!(opened, [[1], [1]], "{runs:?}");
            relay.finish();
        },
    );
}

/// STR-04 at the Pair layer: a session whose client library fails to load
/// on the relay's machine is a failed start that names the cause, as a
/// local one's is, and the relay creates no instance for it.
#[test]
fn str_04_a_library_that_fails_to_load_is_a_failed_start() {
    outside(
        "str_04_a_library_that_fails_to_load_is_a_failed_start",
        || {
            let Some((hub, relay)) = linked() else {
                return;
            };
            let library = client_library(&relay);
            let hidden = library.with_extension("hidden");
            fs::rename(&library, &hidden).unwrap();
            let mut monitor = hub.monitor(MODEL);
            // With no stream the row has no title, so it shows the command.
            lists(&mut monitor, &[&["Unavailable", "yak", "pwsh.exe"]]);
            let cause = "the relay cannot load the session's client library";
            let deadline = Instant::now() + TIMEOUT;
            while !logged(&hub.home, "monitor-").contains(cause) {
                assert!(
                    Instant::now() < deadline,
                    "{}",
                    logged(&hub.home, "monitor-")
                );
                thread::sleep(Duration::from_millis(50));
            }
            let id = relay.session().to_owned();
            assert!(library_logs(&relay, &id).is_empty(), "no instance");

            hub.leave(monitor);
            fs::rename(&hidden, &library).unwrap();
            relay.stop();
        },
    );
}

/// STR-06 at the Pair and Fault layers (U14): while the hub monitor
/// controls a remote session, `c2 attach` and a local monitor on the
/// relay's machine each take it; the hub monitor shows the placeholder, and
/// a local client that loses control to the hub monitor sees the ordinary
/// viewed-elsewhere screen, naming no remote controller. With the on-path
/// proxy silently carrying nothing, the link not yet declared lost, a
/// local client still takes it at once.
#[test]
fn str_06_a_local_client_always_takes_a_remote_session_back() {
    outside(
        "str_06_a_local_client_always_takes_a_remote_session_back",
        || {
            let Some((hub, relay)) = linked() else {
                return;
            };
            let alpha = watched(&relay, "Alpha");
            let silent = Arc::new(AtomicBool::new(false));
            let cut = Arc::clone(&silent);
            // While silent, the proxy holds every byte; then it carries what
            // it held ahead of the next chunk, so the link survives.
            let mut held: BTreeMap<(usize, bool), Vec<u8>> = BTreeMap::new();
            let proxy = Proxy::tampering(relay.listen(), move |chunk, bytes| {
                let key = (chunk.connection, chunk.direction == Direction::ToRelay);
                let waiting = held.entry(key).or_default();
                waiting.extend_from_slice(bytes);
                if cut.load(Ordering::Relaxed) {
                    return Vec::new();
                }
                std::mem::take(waiting)
            });
            hub.ran(&[
                "monitor",
                "edit",
                "yak",
                "--address",
                &proxy.address().to_string(),
            ]);
            let mut monitor = hub.monitor(MODEL);
            lists(
                &mut monitor,
                &[&["Running", "yak", "Alpha"], &["yak", RELAYED]],
            );
            enter(&mut monitor, "Alpha");
            shows(&mut monitor, "SIZE 29 120");

            let mut attach = attach(&relay, &alpha);
            shows(&mut attach, "SIZE 24 80");
            shows(&mut monitor, VIEWED_ELSEWHERE);
            monitor.send(TAKE_CONTROL).unwrap();
            shows(&mut monitor, "SIZE 29 120");
            shows(&mut attach, VIEWED_ELSEWHERE);
            let screen = attach.screen().to_lowercase();
            for remote in ["relay", "remote", "hub", "yak"] {
                assert!(!screen.contains(remote), "{screen}");
            }

            let mut local = local_monitor(&relay);
            // A monitor still starting can leave the Enter unacted on, and
            // its initial selection then takes another session: the top row
            // says which it shows, and Alpha is chosen again until it does.
            for _ in 0..3 {
                enter(&mut local, "Alpha");
                escape(&mut local);
                let alpha = |screen: &str| {
                    screen
                        .lines()
                        .next()
                        .is_some_and(|top| top.starts_with("Alpha"))
                };
                if local
                    .wait_for_screen(Duration::from_secs(10), alpha)
                    .is_ok()
                {
                    break;
                }
            }
            shows(&mut local, "SIZE 27 110");
            shows(&mut monitor, VIEWED_ELSEWHERE);
            monitor.send(TAKE_CONTROL).unwrap();
            shows(&mut monitor, "SIZE 29 120");
            shows(&mut local, VIEWED_ELSEWHERE);

            silent.store(true, Ordering::Relaxed);
            attach.send(TAKE_CONTROL).unwrap();
            let taken = Instant::now();
            shows(&mut attach, "SIZE 24 80");
            assert!(taken.elapsed() < Duration::from_secs(10), "taken at once");
            past_restoration(&relay, &mut attach, "Alpha", "LIVE-attach");
            // The local monitor's Escape may have reached Alpha if control
            // came first; from here only the attachment types.
            forget_received(&relay, "Alpha");
            attach.send("from the relay's machine").unwrap();
            received_by(&relay, "Alpha", "from the relay's machine");

            local.send("\x1dx").unwrap();
            shows(&mut local, "LOCAL> ");
            // Carrying again, the hub monitor's client leaves through its
            // stream.
            silent.store(false, Ordering::Relaxed);
            hub.leave(monitor);
            drop(attach);
            drop(local);
            drop(proxy);
            relay.stop();
        },
    );
}

/// `bytes` in standard base64, with padding.
fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut encoded = String::new();
    for group in bytes.chunks(3) {
        let padded = [
            group[0],
            *group.get(1).unwrap_or(&0),
            *group.get(2).unwrap_or(&0),
        ];
        let bits = u32::from_be_bytes([0, padded[0], padded[1], padded[2]]);
        for at in 0..4 {
            if at <= group.len() {
                encoded.push(char::from(ALPHABET[(bits >> (18 - 6 * at)) as usize & 63]));
            } else {
                encoded.push('=');
            }
        }
    }
    encoded
}

/// An OSC 52 write of `text` to the clipboard, ended by ST.
fn osc52(text: &[u8]) -> Vec<u8> {
    format!("\x1b]52;c;{}\x1b\\", base64(text)).into_bytes()
}

#[test]
fn base64_is_the_standard_alphabet_with_padding() {
    assert_eq!(base64(b"Hello"), "SGVsbG8=");
    assert_eq!(base64(b"Hi"), "SGk=");
    assert_eq!(base64(b"abc"), "YWJj");
}

/// The clipboard stores the host was asked for, in order.
fn stores(terminal: &Terminal) -> Vec<String> {
    let requests = terminal.host_requests();
    let stores = requests
        .into_iter()
        .filter(|request| request.starts_with("ClipboardStore"));
    stores.collect()
}

fn stored(text: &str) -> String {
    format!("ClipboardStore(Clipboard, {text})")
}

/// Waits until the host has been asked for exactly `expected` stores.
fn stores_are(terminal: &Terminal, expected: &[String]) {
    let deadline = Instant::now() + TIMEOUT;
    while stores(terminal) != expected {
        assert!(
            Instant::now() < deadline,
            "stores {:?}, not {expected:?}",
            stores(terminal).iter().map(String::len).collect::<Vec<_>>()
        );
        thread::sleep(Duration::from_millis(20));
    }
}

/// Waits until a toast saying `text` is gone from the screen.
fn gone(terminal: &mut Terminal, text: &str) {
    let hidden = |screen: &str| !screen.contains(text);
    terminal
        .wait_for_screen(TIMEOUT, hidden)
        .unwrap_or_else(|_| panic!("{text:?} stayed:\n{}", terminal.screen()));
}

/// The hub monitor with the [`copying`] session `title` selected and
/// controlled.
fn controlling(monitor: &mut Terminal, title: &str) {
    lists(monitor, &[&["Running", "yak", title], &["yak", RELAYED]]);
    escape(monitor);
    enter(monitor, title);
    shows(monitor, "Controlling");
}

/// STR-07 at the Pair layer (C11): a copy made in a remote session raises a
/// toast that names the session, its machine and the size, never the text;
/// nothing reaches the host clipboard until prefix+c, which sends the copy
/// exactly. The hub monitor's bound is its own: a copy of 65,536 bytes is
/// offered, one of 65,537 is too large and keeps the previous copy.
#[test]
fn str_07_a_remote_copy_is_offered_and_sent_only_on_prefix_c() {
    outside(
        "str_07_a_remote_copy_is_offered_and_sent_only_on_prefix_c",
        || {
            let Some((hub, mut relay)) = linked() else {
                return;
            };
            copying(&relay, "Alpha");
            let mut monitor = hub.monitor(MODEL);
            controlling(&mut monitor, "Alpha");

            print(&relay, "Alpha", &osc52(b"Hello"));
            shows(&mut monitor, "Alpha on yak: copied 5 B");
            assert_eq!(stores(&monitor), Vec::<String>::new(), "nothing unasked");
            assert!(!monitor.screen().contains("Hello"), "{}", monitor.screen());
            monitor.send("\x1dc").unwrap();
            stores_are(&monitor, &[stored("Hello")]);
            shows(&mut monitor, "Sent to your terminal's clipboard");
            gone(&mut monitor, "Alpha on yak: copied 5 B");

            let largest = "x".repeat(65_536);
            print(&relay, "Alpha", &osc52(largest.as_bytes()));
            shows(&mut monitor, "Alpha on yak: copied 64 KiB");
            gone(&mut monitor, "Alpha on yak: copied 64 KiB");
            print(&relay, "Alpha", &osc52(&[b'y'; 65_537]));
            shows(&mut monitor, "Alpha on yak: copy too large to offer");
            shows(&mut monitor, "the previous copy is still available");
            monitor.send("\x1dc").unwrap();
            stores_are(&monitor, &[stored("Hello"), stored(&largest)]);
            assert!(!monitor.screen().contains("xxxxxxxx"));

            hub.leave(monitor);
            relay.press_stop();
            relay.exited(0);
            let logged = [logged(&relay.home, "relay"), logged(&hub.home, "monitor-")].concat();
            assert!(!logged.contains("Hello"), "{logged}");
            assert!(!logged.contains("xxxxxxxx"), "{logged}");
            relay.finish();
        },
    );
}

/// STR-07 at the Fault layer: a copy made while the link is down, its relay
/// killed outright with `TerminateProcess`, is lost. When the link returns
/// the hub monitor offers nothing for it, prefix+c writes nothing, and the
/// next copy made after the link returns crosses as usual.
#[test]
fn str_07_a_copy_made_during_a_link_gap_is_lost() {
    outside("str_07_a_copy_made_during_a_link_gap_is_lost", || {
        let Some((hub, mut relay)) = linked() else {
            return;
        };
        copying(&relay, "Alpha");
        let mut monitor = hub.monitor(MODEL);
        controlling(&mut monitor, "Alpha");

        relay.kill();
        shows(&mut monitor, "Link lost");
        print(&relay, "Alpha", &osc52(b"During"));
        let pending = relay.work().join("Alpha.copy");
        let deadline = Instant::now() + TIMEOUT;
        while pending.exists() {
            assert!(Instant::now() < deadline, "the session never printed");
            thread::sleep(Duration::from_millis(20));
        }
        relay.start_again();
        monitor.send("\x1ds").unwrap();
        lists(
            &mut monitor,
            &[&["Running", "yak", "Alpha"], &["yak", RELAYED]],
        );
        escape(&mut monitor);
        let quiet = Instant::now() + Duration::from_secs(3);
        while Instant::now() < quiet {
            let screen = monitor.screen();
            assert!(!screen.contains("copied"), "{screen}");
            thread::sleep(Duration::from_millis(100));
        }
        monitor.send("\x1dc").unwrap();
        thread::sleep(Duration::from_millis(500));
        assert_eq!(stores(&monitor), Vec::<String>::new(), "the copy is lost");

        print(&relay, "Alpha", &osc52(b"After"));
        shows(&mut monitor, "Alpha on yak: copied 5 B");
        monitor.send("\x1dc").unwrap();
        stores_are(&monitor, &[stored("After")]);

        hub.leave(monitor);
        relay.stop();
    });
}
