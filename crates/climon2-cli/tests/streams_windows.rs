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
use climon2_test_term::{HostModel, Terminal, hook_clock::StillClock, release_timing};
use std::{
    collections::BTreeMap,
    env, fs,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use support::{
    hub::{Hub, escape, hub_size, lists},
    pair::{RELAYED, RelayHome, host_name, logged, outside},
    remote::*,
};

climon2_test_term::outside_relay!();

const MODEL: HostModel = HostModel::WindowsTerminal;

/// A relay, and a hub paired with it that knows it as `yak`.
fn linked() -> Option<(Hub, RelayHome)> {
    linked_on(&[])
}

/// As [`linked`], the relay started with the variables `env`.
fn linked_on(env: &[(&str, &str)]) -> Option<(Hub, RelayHome)> {
    let mut relay = RelayHome::start_hooked(MODEL, env)?;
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
    outside(|| {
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
        shows(&mut monitor, &hub_size());
        shows(&mut monitor, "Controlling");
        monitor.send("typed here").unwrap();
        received_by(&relay, "Alpha", "typed here");
        monitor.resize(25, 100).unwrap();
        shows(&mut monitor, "SIZE 24 100");
        // Back to the whole host, so the large drawer shows the labels whole.
        let (rows, cols) = whole_host();
        monitor.resize(rows, cols).unwrap();
        shows(&mut monitor, &hub_size());

        report_state(&relay, "Alpha", "idle");
        monitor.send("\x1dg").unwrap();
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
        assert!(!relay.home.home().join("config.toml").exists());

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
    });
}

/// STR-02 at the Pair layer: the relay creates a client instance, with its
/// library log, only when the hub monitor opens a stream, in the hub
/// monitor's generation; once the link drops and comes back, a new stream
/// runs a new instance in the next generation, and each run of the relay
/// numbers its streams from 1.
#[test]
fn str_02_a_reconnect_means_new_instances_and_new_streams() {
    outside(|| {
        let Some((hub, mut relay)) = linked() else {
            return;
        };
        let id = relay.session().to_owned();
        assert!(library_logs(&relay, &id).is_empty(), "no stream yet");
        let mut monitor = hub.monitor(MODEL);
        lists(&mut monitor, &[&["yak", RELAYED]]);
        let reached = climon2_test_term::give_up::poll_for(|| {
            (!library_logs(&relay, &id).is_empty()).then_some(())
        });
        assert!(reached.is_some(), "no instance");
        let logs = library_logs(&relay, &id);
        assert!(
            matches!(&logs[..], [one] if one.ends_with("-1.log")),
            "{logs:?}"
        );

        relay.restart(|| {});
        climon2_test_term::give_up::poll_for(|| {
            (library_logs(&relay, &id).len() >= 2).then_some(())
        });
        let logs = library_logs(&relay, &id);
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
    });
}

/// STR-04 at the Pair layer: a session whose client library fails to load
/// on the relay's machine is a failed start that names the cause, as a
/// local one's is, and the relay creates no instance for it.
#[test]
fn str_04_a_library_that_fails_to_load_is_a_failed_start() {
    outside(|| {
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
        let reached = climon2_test_term::give_up::poll_for(|| {
            (logged(&hub.home, "monitor-").contains(cause)).then_some(())
        });
        assert!(reached.is_some(), "{}", logged(&hub.home, "monitor-"));
        let id = relay.session().to_owned();
        assert!(library_logs(&relay, &id).is_empty(), "no instance");

        hub.leave(monitor);
        fs::rename(&hidden, &library).unwrap();
        relay.stop();
    });
}

/// STR-06 at the Pair and Fault layers (U14): while the hub monitor
/// controls a remote session, `c2 attach` and a local monitor on the
/// relay's machine each take it; the hub monitor shows the take control screen, and
/// a local client that loses control to the hub monitor sees the ordinary
/// viewed-elsewhere screen, naming no remote controller. With the on-path
/// proxy silently carrying nothing, the link not yet declared lost, a
/// local client still takes it at once.
///
/// "At once" is two claims. The relay logs no end or loss of its link
/// before the take. And in a test build, whose relay and hub monitor read
/// link clocks that stand still from before they start, the take comes
/// before either link clock reaches 10 seconds: both stand at
/// [`SHORT_OF_TEN`] through it, once each end's log says it kept the
/// silent link at that very reading. A release archive has no hook, so
/// there the release-timing suite holds the take to under 10 seconds in
/// real time (`xtask/src/release_timing/bounds.rs`), between the marks
/// this sets (#1820).
#[test]
fn str_06_a_local_client_always_takes_a_remote_session_back() {
    outside(|| {
        let folder = tempfile::tempdir().unwrap();
        let archive = env::var_os("CLIMON2_E2E_ARCHIVE").is_some();
        let still = |name: &str| (!archive).then(|| StillClock::stopped(folder.path().join(name)));
        let (relay_clock, hub_clock) = (still("relay-clock"), still("hub-clock"));
        let Some((hub, relay)) = linked_on(&hook("CLIMON2_RELAY_CLOCK", relay_clock.as_ref()))
        else {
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
        let hub_hook = hook("CLIMON2_MONITOR_LINK_CLOCK", hub_clock.as_ref());
        let mut monitor = hub.monitor_with(MODEL, &hub_hook);
        lists(
            &mut monitor,
            &[&["Running", "yak", "Alpha"], &["yak", RELAYED]],
        );
        enter(&mut monitor, "Alpha");
        shows(&mut monitor, &hub_size());

        let mut attach = attach(&relay, &alpha);
        shows(&mut attach, "SIZE 24 80");
        shows(&mut monitor, VIEWED_ELSEWHERE);
        monitor.send(TAKE_CONTROL).unwrap();
        shows(&mut monitor, &hub_size());
        shows(&mut attach, VIEWED_ELSEWHERE);
        let screen = attach.screen().to_lowercase();
        for remote in ["relay", "remote", "hub", "yak"] {
            assert!(!screen.contains(remote), "{screen}");
        }

        let mut local = local_monitor(&relay);
        // Enter closes the large drawer: no Escape is needed, and one typed
        // now would reach the session.
        enter(&mut local, "Alpha");
        shows(&mut local, "SIZE 27 110");
        shows(&mut monitor, VIEWED_ELSEWHERE);
        monitor.send(TAKE_CONTROL).unwrap();
        shows(&mut monitor, &hub_size());
        shows(&mut local, VIEWED_ELSEWHERE);

        let ends = || {
            let log = logged(&relay.home, "relay");
            let ended = log.matches("relay link ended").count();
            (ended + log.matches("relay link lost").count(), log)
        };
        let (before, _) = ends();
        silent.store(true, Ordering::Relaxed);
        if let (Some(relay_clock), Some(hub_clock)) = (&relay_clock, &hub_clock) {
            relay_clock.set(SHORT_OF_TEN);
            hub_clock.set(SHORT_OF_TEN);
            link_kept(|| logged(&relay.home, "relay"));
            link_kept(|| hub.general_logs());
        }
        attach.send(TAKE_CONTROL).unwrap();
        release_timing::mark("str-06 take sent");
        shows(&mut attach, "SIZE 24 80");
        release_timing::mark("str-06 taken");
        // Taken at once: before the silent link was declared lost, which
        // the relay logs as the end of its link.
        let (after, log) = ends();
        assert_eq!(after, before, "taken only once the link was lost: {log}");
        past_restoration(&relay, &mut attach, "Alpha", "LIVE-attach");
        // From here only the attachment types.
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
    });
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
    let reached =
        climon2_test_term::give_up::poll_for(|| (stores(terminal) == expected).then_some(()));
    assert!(
        reached.is_some(),
        "stores {:?}, not {expected:?}",
        stores(terminal).iter().map(String::len).collect::<Vec<_>>()
    );
}

/// Waits until a toast saying `text` is gone from the screen.
fn gone(terminal: &mut Terminal, text: &str) {
    let hidden = |screen: &str| !screen.contains(text);
    terminal
        .wait_for_screen(hidden)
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

/// STR-07 at the Pair layer (C11, ADR 0023): a copy made in a remote
/// session raises a toast that names the session, its machine and the size,
/// never the text; nothing reaches the host clipboard until the copy command
/// (Ctrl+Y), which pulls the copy across the link and sends it exactly, a
/// copy of 65,536 bytes, which crosses in more than one chunk, included.
#[test]
fn str_07_a_remote_copy_is_announced_and_pulled_only_on_the_copy_key() {
    outside(|| {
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
        monitor.send("\x19").unwrap();
        stores_are(&monitor, &[stored("Hello")]);
        shows(&mut monitor, "Sent to your terminal's clipboard");
        gone(&mut monitor, "Alpha on yak: copied 5 B");

        let largest = "x".repeat(65_536);
        print(&relay, "Alpha", &osc52(largest.as_bytes()));
        shows(&mut monitor, "Alpha on yak: copied 64 KiB");
        monitor.send("\x19").unwrap();
        stores_are(&monitor, &[stored("Hello"), stored(&largest)]);
        assert!(!monitor.screen().contains("xxxxxxxx"));

        hub.leave(monitor);
        relay.press_stop();
        relay.exited(0);
        let logged = [logged(&relay.home, "relay"), logged(&hub.home, "monitor-")].concat();
        assert!(!logged.contains("Hello"), "{logged}");
        assert!(!logged.contains("xxxxxxxx"), "{logged}");
        relay.finish();
    });
}

/// STR-07 at the Fault layer (ADR 0023): a copy made while the link is
/// down, its relay killed outright with `TerminateProcess`, is held by the
/// session's daemon. When the link returns the hub monitor announces it,
/// the copy command (Ctrl+Y) pulls it, and the next copy made crosses as
/// usual.
#[test]
fn str_07_a_copy_made_during_a_link_gap_is_announced_when_the_link_returns() {
    outside(|| {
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
        let reached = climon2_test_term::give_up::poll_for(|| (!pending.exists()).then_some(()));
        assert!(reached.is_some(), "the session never printed");
        relay.start_again();
        monitor.send("\x1dg").unwrap();
        lists(
            &mut monitor,
            &[&["Running", "yak", "Alpha"], &["yak", RELAYED]],
        );
        escape(&mut monitor);
        shows(&mut monitor, "Alpha on yak: copied 6 B");
        assert_eq!(stores(&monitor), Vec::<String>::new(), "nothing unasked");
        monitor.send("\x19").unwrap();
        stores_are(&monitor, &[stored("During")]);
        gone(&mut monitor, "Alpha on yak: copied 6 B");

        print(&relay, "Alpha", &osc52(b"After"));
        shows(&mut monitor, "Alpha on yak: copied 5 B");
        monitor.send("\x19").unwrap();
        stores_are(&monitor, &[stored("During"), stored("After")]);

        hub.leave(monitor);
        relay.stop();
    });
}

/// A hub monitor's whole host, as [`hub_size`] names its session's size
/// with the status bar's row added back.
fn whole_host() -> (u16, u16) {
    let size = hub_size();
    let mut numbers = size
        .split(' ')
        .skip(1)
        .map(|number| number.parse::<u16>().unwrap());
    let rows = numbers.next().unwrap() + 1;
    (rows, numbers.next().unwrap())
}

/// A millisecond short of 10 seconds on a link clock: STR-06's bound.
const SHORT_OF_TEN: u64 = 9_999;

/// The hook variable `name` naming `clock`'s file, if there is a clock.
fn hook<'a>(name: &'a str, clock: Option<&'a StillClock>) -> Vec<(&'a str, &'a str)> {
    let file = clock.map(|clock| clock.file().to_str().unwrap());
    file.map(|file| (name, file)).into_iter().collect()
}

/// Waits until what `log` gives says a link was kept with its clock
/// standing still at [`SHORT_OF_TEN`] (`hook_clock::link_kept`).
fn link_kept(log: impl Fn() -> String) {
    let line = format!("test hook: link kept at {SHORT_OF_TEN} ms, last heard at ");
    let reached = climon2_test_term::give_up::poll_for(|| log().contains(&line).then_some(()));
    assert!(reached.is_some(), "never logged {line:?}:\n{}", log());
}
