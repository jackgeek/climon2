//! The Pair layer of HOME-01, HOME-02, HOME-05, HOME-06, HOME-08 and
//! HOME-09, and of STO-03 and STO-05 as amended, on Windows (#709, #710,
//! #762, #790; spec #705). Two or more packaged hub monitors of one climon2 home
//! link to one packaged relay over loopback, with real session daemons
//! behind it, under the Windows Terminal model: no monitor holds the
//! home's links, so each dials its own with the home's pairing, and the
//! pairing outlives every one of them. Expectations are the Unix suite's
//! (`climon2-e2e`'s `shared_home`).
//!
//! No wait here has a bound on real time beyond its give-up limit. Where
//! the specification says a monitor acts at once and not after a wait, a
//! test build's monitors run their links on a hook clock that stands
//! still, so the wait never ends and only the store can move them. A
//! release archive has no hook: there the scenario shows only that the
//! effect comes.
//!
//! cargo runs tests in a job that refuses breakaway, and so does the CI
//! runner, so each test runs again outside every job
//! (`climon2_test_term::rerun_outside`).
#![cfg(windows)]
// Each test binary uses part of it.
#[allow(dead_code)]
mod support;

/// STO-05's reconnect and address edit, as amended on 2026-12-08.
#[path = "shared_home_windows/reconnects.rs"]
mod reconnects;

use climon2_test_term::{HostModel, Terminal, hook_clock::StillClock};
use serde_json::{Value, json};
use std::{
    io::{ErrorKind, Read},
    net::{TcpListener, TcpStream},
    thread,
    time::{Duration, Instant},
};
use support::{
    TIMEOUT,
    hub::{Hub, escape, in_box, lists, rows},
    pair::{RELAYED, RelayHome, fingerprint, host_name, links_file, logged, outside, says, times},
    processes,
    release::{SECOND, install_second_release, make_current},
    remote::{
        TAKE_CONTROL, VIEWED_ELSEWHERE, controlled, controlled_until, enter, forget_received,
        past_restoration, received_by, sessions_until, shows, watched,
    },
};

climon2_test_term::outside_relay!();

const MODEL: HostModel = HostModel::WindowsTerminal;
const LINKED: &str = " p Pair  c Cut the link  f Forget  s Stop";
const HELD: &str = " p Pair  a Accept links  f Forget  s Stop";
/// How long a scenario waits for a relay to notice a link that went
/// silent: its loss timer, with room for a loaded machine. It only ends a
/// hung test.
const SILENCE: Duration = Duration::from_secs(300);

/// A relay, and a hub paired with it, by command with no monitor running,
/// that knows it as `yak` and whose monitors have `monitor` as their
/// settings.
fn linked_with(relay: &mut RelayHome, monitor: Value) -> Hub {
    let hub = Hub::new(monitor).unwrap();
    let pin = relay.mint();
    hub.pair(&relay.listen().to_string(), &pin);
    hub.ran(&["monitor", "edit", &host_name(), "--name", "yak"]);
    hub
}

/// [`linked_with`], with a relay started for it; `None` where `pwsh` is
/// missing locally.
fn linked() -> Option<(Hub, RelayHome)> {
    let mut relay = RelayHome::start(MODEL)?;
    let hub = linked_with(&mut relay, json!({}));
    Some((hub, relay))
}

/// How the monitor log says a link to a relay ended, or was refused.
fn why(reason: &str) -> String {
    format!("why=\"{reason}\"")
}

/// The key fingerprint of `hub`'s key for the one relay it remembers.
fn hub_fingerprint(hub: &Hub) -> String {
    let relays = links_file(&hub.home, "relays.json").unwrap();
    fingerprint(relays["relays"][0]["public_key"].as_str().unwrap())
}

/// The monitor processes of `hub`'s product.
fn monitor_pids(hub: &Hub) -> Vec<u32> {
    processes::named(&hub.package.folder, "climon2-monitor.exe")
}

/// Starts another monitor of `hub`'s home and waits until it lists
/// `listed`: the monitor, and its process.
fn start(hub: &Hub, listed: &[&[&str]]) -> (Terminal, u32) {
    start_in(hub, listed, &[])
}

/// [`start`], the monitor's process given the environment `env` adds.
fn start_in(hub: &Hub, listed: &[&[&str]], env: &[(&str, &str)]) -> (Terminal, u32) {
    let before = monitor_pids(hub);
    let mut monitor = hub.monitor_with(MODEL, env);
    lists(&mut monitor, listed);
    let new = |pid: &u32| !before.contains(pid);
    let pid = monitor_pids(hub).into_iter().find(new);
    (monitor, pid.expect("a new monitor process"))
}

/// [`start`], once the monitor's initial selection has taken control of a
/// session: a monitor that starts takes control of the first row it may,
/// from whichever monitor had it, and only then leaves control alone.
fn settled(hub: &Hub, listed: &[&[&str]]) -> (Terminal, u32) {
    let (mut monitor, pid) = start(hub, listed);
    let chosen = |screen: &str| {
        let top = screen.lines().next().unwrap_or_default();
        top.contains("| Controlling")
    };
    if monitor.wait_for_screen(TIMEOUT, chosen).is_err() {
        panic!("nothing chosen:\n{}", monitor.screen());
    }
    (monitor, pid)
}

/// Waits until `monitor` shows the session `title` and controls it, past
/// its restoration, saying `live` there; the session has then received
/// nothing.
fn controls(relay: &RelayHome, monitor: &mut Terminal, title: &str, live: &str) {
    let controlling = |screen: &str| {
        let top = screen.lines().next().unwrap_or_default();
        top.starts_with(title) && top.contains("| Controlling")
    };
    if monitor.wait_for_screen(TIMEOUT, controlling).is_err() {
        panic!("{title} not controlled:\n{}", monitor.screen());
    }
    past_restoration(relay, monitor, title, live);
    forget_received(relay, title);
}

/// Selects the watched session `title` in `monitor`, which takes control
/// of it: [`controls`].
fn take(relay: &RelayHome, monitor: &mut Terminal, title: &str, live: &str) {
    enter(monitor, title);
    controls(relay, monitor, title, live);
}

/// Waits until `monitor`'s links dialog, opened here and closed again,
/// lists the relay `name` in `state`, with `offered` in its key bar.
fn dialog_says(monitor: &mut Terminal, name: &str, state: &str, offered: &str) {
    monitor.send("\x1dl").unwrap();
    let row = format!("{name:20}  {state}");
    in_box(monitor, " Links ", &[&row, offered]);
    escape(monitor);
    let closed = |screen: &str| !screen.contains("┌ Links ");
    if monitor.wait_for_screen(TIMEOUT, closed).is_err() {
        panic!("the dialog stayed:\n{}", monitor.screen());
    }
}

/// Waits until `monitor` has none of its rows awaiting resources, or one,
/// as `awaiting` says, among `count` rows.
fn awaits(monitor: &mut Terminal, count: usize, awaiting: usize) {
    let settled = |screen: &str| {
        let rows = rows(screen).unwrap_or_default();
        let waiting = rows
            .iter()
            .filter(|row| row.starts_with("Awaiting resources"));
        rows.len() == count && waiting.count() == awaiting
    };
    if monitor.wait_for_screen(TIMEOUT, settled).is_err() {
        panic!("{}", monitor.screen());
    }
}

/// HOME-01 at the Pair layer (spec #705, A11, parity and control): two
/// monitors of one home both list a relay's sessions, each over a link of
/// its own and with a client instance of its own on each session's
/// daemon. Each takes control of the same session in turn, and the most
/// recent takeover wins: the other says the session is viewed elsewhere.
/// What each types reaches the session, and a resize from the one in
/// control sizes it. Delete from one is a Kill across its own stream: the
/// session ends for both, and the other removes its row.
#[test]
fn home_01_two_monitors_of_one_home_each_drive_a_remote_session() {
    outside(
        "home_01_two_monitors_of_one_home_each_drive_a_remote_session",
        || {
            let Some((hub, mut relay)) = linked() else {
                return;
            };
            let alpha = watched(&relay, "Alpha");
            let beta = watched(&relay, "Beta");
            let listed: [&[&str]; 3] = [&["yak", "Alpha"], &["yak", "Beta"], &["yak", RELAYED]];
            let (mut first, _) = settled(&hub, &listed);
            let (mut second, _) = settled(&hub, &listed);
            // The pairing command's check link, then each monitor's own.
            says(&relay.home, "relay", "relay link up", 3);
            relay.wait_for(LINKED);
            // A size of its own tells the second monitor's control apart.
            second.resize(25, 100).unwrap();
            escape(&mut first);
            escape(&mut second);

            take(&relay, &mut first, "Alpha", "LIVE-1");
            shows(&mut first, "SIZE 29 120");
            first.send("one").unwrap();
            received_by(&relay, "Alpha", "one");

            // The most recent takeover wins, from either monitor.
            take(&relay, &mut second, "Alpha", "LIVE-2");
            shows(&mut second, "SIZE 24 100");
            shows(&mut first, VIEWED_ELSEWHERE);
            second.send("two").unwrap();
            received_by(&relay, "Alpha", "two");
            first.send(TAKE_CONTROL).unwrap();
            controls(&relay, &mut first, "Alpha", "LIVE-3");
            shows(&mut second, VIEWED_ELSEWHERE);
            first.send("three").unwrap();
            received_by(&relay, "Alpha", "three");
            first.resize(28, 110).unwrap();
            shows(&mut first, "SIZE 27 110");
            second.send(TAKE_CONTROL).unwrap();
            controls(&relay, &mut second, "Alpha", "LIVE-4");
            shows(&mut first, VIEWED_ELSEWHERE);
            second.resize(22, 90).unwrap();
            shows(&mut second, "SIZE 21 90");
            assert!(controlled(&relay, &alpha));
            // HOME-07 (V1; #713): the relay marks the session one monitor
            // controls and counts the two that have it open.
            relay.wait_for(&format!("◆2 {alpha} "));

            // Delete from each: a Kill across that monitor's own stream.
            for (monitor, title, id) in
                [(&mut first, "Alpha", &alpha), (&mut second, "Beta", &beta)]
            {
                monitor.send("\x1ds").unwrap();
                monitor.send(title).unwrap();
                lists(monitor, &[&["yak", title]]);
                monitor.send("\x1b[3~").unwrap();
                shows(monitor, "Terminate and remove");
                monitor.send("\t\r").unwrap();
                sessions_until(&relay, |now| !now.contains(&format!("{id}.pty")));
                monitor.send("\x7f".repeat(title.len())).unwrap();
            }
            // Each removes the ended session the other killed.
            for (monitor, title) in [(&mut first, "Beta"), (&mut second, "Alpha")] {
                monitor.send(title).unwrap();
                lists(monitor, &[&["yak", title]]);
                monitor.send("\x1b[3~").unwrap();
                shows(monitor, "[ Remove ]");
                monitor.send("\t\r").unwrap();
                monitor.send("\x7f".repeat(title.len())).unwrap();
                lists(monitor, &[&["yak", RELAYED]]);
            }

            hub.leave(first);
            hub.leave(second);
            relay.press_stop();
            relay.exited(0);
            // Each monitor had a stream, and so a client instance, of its
            // own to each session: selecting a session opens another. Each
            // of the four takeovers of Alpha was granted, and the three
            // that took it from the other monitor cost that one its
            // control. A monitor's initial selection may add to each.
            let log = logged(&relay.home, "relay");
            for id in [&alpha, &beta] {
                let opened = format!("session stream opened session={id}");
                assert!(log.matches(&opened).count() >= 2, "{opened}:\n{log}");
            }
            let gained = format!("hub monitor gained control of a session session={alpha}");
            assert!(log.matches(&gained).count() >= 4, "{log}");
            let lost = format!("hub monitor lost control of a session session={alpha}");
            assert!(log.matches(&lost).count() >= 3, "{log}");
            for id in [&alpha, &beta] {
                let killed = format!("hub monitor asked to kill a session session={id}");
                assert_eq!(log.matches(&killed).count(), 1, "{killed}:\n{log}");
            }
            relay.finish();
        },
    );
}

/// HOME-02 at the Pair layer (spec #705, A3, A9, A10): while one monitor
/// controls a remote session, a second exits, a third is killed outright
/// and a fourth is suspended. The controlling monitor keeps control and
/// goes on typing, and the relay stays linked: each ended connection's
/// client instances leave, and no other's. A monitor started afterwards
/// links with the home's pairing and no PIN.
#[test]
fn home_02_other_monitors_ending_leave_the_controlling_one_untouched() {
    outside(
        "home_02_other_monitors_ending_leave_the_controlling_one_untouched",
        || {
            let Some((hub, mut relay)) = linked() else {
                return;
            };
            let alpha = watched(&relay, "Alpha");
            let listed: [&[&str]; 2] = [&["yak", "Alpha"], &["yak", RELAYED]];
            let paired = hub.relays()["relays"][0]["public_key"].clone();
            let (mut controlling, _) = settled(&hub, &listed);
            let (exiting, _) = settled(&hub, &listed);
            let (killed, killed_pid) = settled(&hub, &listed);
            let (suspended, suspended_pid) = settled(&hub, &listed);
            // The pairing command's check link, then each monitor's own.
            says(&relay.home, "relay", "relay link up", 5);
            relay.wait_for(LINKED);
            // Control is taken last, after every monitor's initial
            // selection.
            escape(&mut controlling);
            take(&relay, &mut controlling, "Alpha", "LIVE-1");
            controlled_until(&relay, &alpha, true);

            let untouched = |controlling: &mut Terminal, relay: &RelayHome, typed: &str| {
                forget_received(relay, "Alpha");
                controlling.send(typed).unwrap();
                received_by(relay, "Alpha", typed);
                let screen = controlling.screen();
                let top = screen.lines().next().unwrap_or_default();
                assert!(top.contains("| Controlling"), "{screen}");
                assert!(controlled(relay, &alpha));
                let bar = relay.row(0);
                assert!(bar.starts_with(" Linked with "), "{bar}");
            };
            let ended = |relay: &RelayHome| times(&relay.home, "relay", " ended: ");

            hub.leave(exiting);
            says(&relay.home, "relay", "ended: hub monitor stopped", 1);
            untouched(&mut controlling, &relay, "after the exit");

            let before = ended(&relay);
            climon2_test_term::end_process(killed_pid);
            drop(killed);
            says(&relay.home, "relay", " ended: ", before + 1);
            untouched(&mut controlling, &relay, "after the kill");

            // A suspended monitor's link goes silent: the relay ends it
            // once its loss timer runs out, and no other.
            let before = ended(&relay);
            processes::suspend(suspended_pid);
            let deadline = Instant::now() + SILENCE;
            while ended(&relay) == before {
                assert!(Instant::now() < deadline, "the silent link was kept");
                thread::sleep(Duration::from_millis(100));
            }
            untouched(&mut controlling, &relay, "after the suspension");

            // A monitor started later links with no PIN.
            let links = times(&relay.home, "relay", "relay link up");
            let (later, _) = start(&hub, &listed);
            assert!(times(&relay.home, "relay", "relay link up") > links);
            assert_eq!(hub.relays()["relays"][0]["public_key"], paired);

            processes::resume(suspended_pid);
            for monitor in [controlling, suspended, later] {
                hub.leave(monitor);
            }
            relay.stop();
        },
    );
}

/// What a relay's memory total must hold for its release, two linked
/// monitors' connections and one session client, with half a client to
/// spare: the client's share is `limits_windows.rs`'s, at the default
/// limits.
const ROOM_FOR_ONE_CLIENT: u64 = {
    const MIB: u64 = 1 << 20;
    let release = 64 * MIB;
    let client = 262_144 + 3 * MIB + 3 * 2 * MIB;
    let connection = 16_384 + MIB;
    release + 2 * connection + client + client / 2
};

/// HOME-05 at the Pair layer (spec #705, A5) and LIM-09 as amended: one
/// monitor's stream takes the room `relay.limits` has for a session
/// client. A second monitor of the home links and is refused its stream
/// to the same session as out of resources: it shows the row `Awaiting
/// resources`, and the first monitor's row carries on, saying nothing of
/// it. Once the first monitor leaves, the second's next attempt is
/// admitted.
#[test]
fn home_05_a_refused_stream_awaits_resources_in_its_own_monitor_only() {
    outside(
        "home_05_a_refused_stream_awaits_resources_in_its_own_monitor_only",
        || {
            let limits = json!({"memory": {"total_bytes": ROOM_FOR_ONE_CLIENT}});
            let config = json!({"relay": {"limits": limits}}).to_string();
            let Some(mut relay) = RelayHome::start_configured(MODEL, &config, &[]) else {
                return;
            };
            let admission = json!({"limits": {"retry": {"admission_ms": 100}}});
            let hub = linked_with(&mut relay, admission);
            let mut first = hub.monitor(MODEL);
            lists(&mut first, &[&["yak", RELAYED]]);
            awaits(&mut first, 1, 0);
            says(&relay.home, "relay", "session stream opened", 1);

            let mut second = hub.monitor(MODEL);
            awaits(&mut second, 1, 1);
            says(&relay.home, "relay", "relay link up", 3);
            // The first monitor is told nothing of it.
            awaits(&mut first, 1, 0);
            assert!(!first.screen().contains("Awaiting resources"));

            hub.leave(first);
            awaits(&mut second, 1, 0);
            lists(&mut second, &[&["yak", RELAYED]]);
            hub.leave(second);
            relay.stop();
        },
    );
}

/// HOME-06 at the Pair layer (spec #705, A7, A8): with two monitors of one
/// home linked, a second hub home is refused as busy while either
/// connection is up. A cut closes both monitors' links as cut, and the
/// hold refuses both. Once the relay accepts links again both link, and a
/// stop closes both links as the relay stopping.
#[test]
fn home_06_a_cut_a_hold_and_a_stop_reach_every_monitor_of_the_home() {
    outside(
        "home_06_a_cut_a_hold_and_a_stop_reach_every_monitor_of_the_home",
        || {
            let Some(mut relay) = RelayHome::start(MODEL) else {
                return;
            };
            // The relay stays reserved for the home paired last until one
            // of its monitors links, so that home is the one that links.
            let other = linked_with(&mut relay, json!({}));
            let home = linked_with(&mut relay, json!({}));
            let listed: [&[&str]; 1] = [&["yak", RELAYED]];
            let (first, _) = start(&home, &listed);
            let (second, _) = start(&home, &listed);
            relay.wait_for(LINKED);
            // Each home's pairing check, then each of this home's monitors.
            says(&relay.home, "relay", "relay link up", 4);
            let logs = |reason: &str| times(&home.home, "monitor", &why(reason));

            // Another hub home is busy while one connection is up.
            let outsider = other.monitor(MODEL);
            says(&other.home, "monitor", &why("busy"), 1);
            home.leave(first);
            says(&relay.home, "relay", "ended: hub monitor stopped", 1);
            other.leave(outsider);
            let outsider = other.monitor(MODEL);
            says(&other.home, "monitor", &why("busy"), 2);
            other.leave(outsider);
            let (first, _) = start(&home, &listed);
            assert_eq!(logs("cut") + logs("on hold"), 0);

            relay.press("c");
            relay.wait_for(" On hold");
            relay.wait_for(HELD);
            says(&home.home, "monitor", &why("cut"), 2);
            // A starting monitor dials at once: both are refused.
            home.leave(first);
            home.leave(second);
            let first = home.monitor(MODEL);
            let second = home.monitor(MODEL);
            says(&home.home, "monitor", &why("on hold"), 2);

            let linked = times(&relay.home, "relay", "relay link up");
            relay.press("a");
            relay.wait_for(" accepting links");
            home.leave(first);
            home.leave(second);
            let (first, _) = start(&home, &listed);
            let (second, _) = start(&home, &listed);
            says(&relay.home, "relay", "relay link up", linked + 2);
            relay.wait_for(LINKED);

            relay.press_stop();
            relay.exited(0);
            says(&home.home, "monitor", &why("relay stopping"), 2);
            home.leave(first);
            home.leave(second);
            relay.finish();
        },
    );
}

/// HOME-06 at the Pair layer (A7, R7) and STO-03 as amended: with two
/// monitors of one home linked, the relay's user forgets the home. Both
/// links close as not paired, and every running monitor stops redialling,
/// keeps the record and shows the relay's rows as `Pair again`. A new
/// pairing by command then closes nothing that is up, and each monitor
/// links with the new key once it dials.
#[test]
fn home_06_a_forget_on_the_relay_reaches_every_monitor_of_the_home() {
    outside(
        "home_06_a_forget_on_the_relay_reaches_every_monitor_of_the_home",
        || {
            let Some((hub, mut relay)) = linked() else {
                return;
            };
            let listed: [&[&str]; 1] = [&["yak", RELAYED]];
            let (mut first, _) = start(&hub, &listed);
            let (mut second, _) = start(&hub, &listed);
            relay.wait_for(LINKED);
            says(&relay.home, "relay", "relay link up", 3);
            let before = hub.relays()["relays"][0].clone();

            relay.forget(&hub_fingerprint(&hub)[..9]);
            relay.wait_for(" Listening");
            let not_paired = why("the relay no longer remembers this monitor");
            // Each monitor's link ended so, and each is not dialled again.
            says(&hub.home, "monitor", &not_paired, 4);
            for monitor in [&mut first, &mut second] {
                lists(monitor, &[&["Disconnected", "yak", RELAYED]]);
                dialog_says(monitor, "yak", "Pair again", "p Pair again  e Edit");
            }
            let kept = hub.relays()["relays"][0].clone();
            assert_eq!(kept["forgotten_by_relay"], true);
            for field in ["name", "address", "public_key", "private_key", "paired_at"] {
                assert_eq!(kept[field], before[field], "{field}");
            }
            let linked = times(&relay.home, "relay", "relay link up");

            // One new pairing, with only a PIN, links every monitor again:
            // the pairing's check link, then each monitor's own.
            let pin = relay.mint();
            let again = hub.c2(&["monitor", "pair", "yak"], &format!("{pin}\n"));
            assert_eq!(again.status.code(), Some(0), "{again:?}");
            says(&relay.home, "relay", "relay link up", linked + 3);
            relay.wait_for(LINKED);
            for monitor in [&mut first, &mut second] {
                dialog_says(monitor, "yak", "Linked", "p Pair  d Disconnect");
            }
            hub.leave(first);
            hub.leave(second);
            relay.stop();
        },
    );
}

/// HOME-06 at the Pair layer (A7, R7): with two monitors of one home
/// linked, pairing the home anew closes both links as replaced by a newly
/// paired hub monitor.
#[test]
fn home_06_a_new_pairing_closes_every_link_of_the_home_as_replaced() {
    outside(
        "home_06_a_new_pairing_closes_every_link_of_the_home_as_replaced",
        || {
            let Some((hub, mut relay)) = linked() else {
                return;
            };
            let listed: [&[&str]; 1] = [&["yak", RELAYED]];
            let (first, _) = start(&hub, &listed);
            let (second, _) = start(&hub, &listed);
            relay.wait_for(LINKED);
            says(&relay.home, "relay", "relay link up", 3);
            let before = hub.relays()["relays"][0].clone();

            let pin = relay.mint();
            let again = hub.c2(&["monitor", "pair", "yak"], &format!("{pin}\n"));
            assert_eq!(again.status.code(), Some(0), "{again:?}");
            says(&hub.home, "monitor", &why("replaced"), 2);
            let paired = hub.relays()["relays"][0].clone();
            assert_ne!(paired["public_key"], before["public_key"]);
            assert_eq!(
                (&paired["name"], &paired["address"]),
                (&before["name"], &before["address"])
            );
            hub.leave(first);
            hub.leave(second);
            relay.stop();
        },
    );
}

/// HOME-06 at the Pair layer (A7): with two monitors of one home linked,
/// making a new version current restarts the relay into it. Both links
/// close as the relay restarting for an upgrade, and both monitors link
/// with the new version's relay, with no PIN.
#[test]
fn home_06_an_upgrade_restart_closes_every_link_and_every_monitor_links_again() {
    outside(
        "home_06_an_upgrade_restart_closes_every_link_and_every_monitor_links_again",
        || {
            let Some(mut relay) = RelayHome::start(MODEL) else {
                return;
            };
            install_second_release(&relay.package);
            let hub = linked_with(&mut relay, json!({}));
            let listed: [&[&str]; 1] = [&["yak", RELAYED]];
            let (mut first, _) = start(&hub, &listed);
            let (mut second, _) = start(&hub, &listed);
            relay.wait_for(LINKED);
            says(&relay.home, "relay", "relay link up", 3);
            let paired = hub.relays()["relays"][0]["public_key"].clone();

            make_current(&relay.package, SECOND);
            let restarting = why("relay restarting for an upgrade");
            says(&hub.home, "monitor", &restarting, 2);
            // The new version's relay holds the home's lock, and each
            // monitor links with it.
            let new = relay.package.folder.join(SECOND);
            let deadline = Instant::now() + TIMEOUT;
            while processes::named(&new, "climon2-relay.exe") != [relay.pid()] {
                assert!(Instant::now() < deadline, "no relay of the new version");
                thread::sleep(Duration::from_millis(50));
            }
            says(&relay.home, "relay", "relay link up", 5);
            relay.wait_for(LINKED);
            for monitor in [&mut first, &mut second] {
                dialog_says(monitor, "yak", "Linked", "p Pair  d Disconnect");
            }
            assert_eq!(hub.relays()["relays"][0]["public_key"], paired);
            hub.leave(first);
            hub.leave(second);
            relay.press_stop();
            relay.exited(0);
            relay.finish();
        },
    );
}

/// Whether the binaries under test are a release archive's, which have no
/// test hooks.
fn archive() -> bool {
    std::env::var_os("CLIMON2_E2E_ARCHIVE").is_some()
}

/// The links' clock of a home's monitors in a test build: it stands still
/// from before each starts, so no wait for a redial ever ends on it, and
/// a dial nobody answers never gives up. Against a release archive there
/// is none, and time is real.
struct Still {
    clock: Option<StillClock>,
    _folder: tempfile::TempDir,
}

impl Still {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let clock = (!archive()).then(|| StillClock::stopped(folder.path().join("hub-clock")));
        Self {
            clock,
            _folder: folder,
        }
    }

    /// What names the clock to a monitor: nothing against a release
    /// archive, which has no hook to read it.
    fn hook(&self) -> Vec<(&str, &str)> {
        let file = self
            .clock
            .as_ref()
            .map(|clock| clock.file().to_str().unwrap());
        file.map(|file| ("CLIMON2_MONITOR_LINK_CLOCK", file))
            .into_iter()
            .collect()
    }
}

/// The record `hub` keeps of the one relay it remembers.
fn record(hub: &Hub) -> Value {
    hub.relays()["relays"][0].clone()
}

/// When `hub`'s record says its home last linked with the relay.
fn last_linked(hub: &Hub) -> u64 {
    record(hub)["last_linked_at"].as_u64().unwrap()
}

/// The days, as `2026-11-28`, that `text` names.
fn days(text: &str) -> Vec<&str> {
    let day = |at: usize| {
        let candidate = text.get(at..at + 10)?;
        let shaped = candidate
            .bytes()
            .enumerate()
            .all(|(index, byte)| match index {
                4 | 7 => byte == b'-',
                _ => byte.is_ascii_digit(),
            });
        shaped.then_some(candidate)
    };
    (0..text.len()).filter_map(day).collect()
}

/// The day `monitor`'s links dialog says the relay `name` last linked,
/// once it shows it linked.
fn dialog_day(monitor: &mut Terminal, name: &str) -> String {
    monitor.send("\x1dl").unwrap();
    let row = format!("{name:20}  Linked");
    let lines = in_box(monitor, " Links ", &[&row]);
    let line = lines.iter().find(|line| line.starts_with(&row)).unwrap();
    let day = days(line).first().map(|day| (*day).to_owned());
    let day = day.unwrap_or_else(|| panic!("no day in {line:?}"));
    escape(monitor);
    let closed = |screen: &str| !screen.contains("┌ Links ");
    if monitor.wait_for_screen(TIMEOUT, closed).is_err() {
        panic!("the dialog stayed:\n{}", monitor.screen());
    }
    day
}

/// HOME-08 at the Pair layer (spec #705, M2 to M4): a pairing made by
/// command with no monitor running belongs to the home. The pairer's own
/// first link is its check, and the record is then there for every
/// monitor: one started later links with no PIN, and so do two started
/// after every monitor was closed. When the home last linked never moves
/// backwards as they link in turn, and every monitor and `list` show the
/// store's day (#786, item 3).
#[test]
fn home_08_a_pairing_outlives_every_monitor_of_its_home() {
    outside(
        "home_08_a_pairing_outlives_every_monitor_of_its_home",
        || {
            let Some((hub, mut relay)) = linked() else {
                return;
            };
            // The pairing command's check link, closed at once.
            says(&relay.home, "relay", "relay link up", 1);
            relay.wait_for(" Listening");
            let paired = record(&hub);
            let listed: [&[&str]; 1] = [&["yak", RELAYED]];

            let (first, _) = start(&hub, &listed);
            says(&relay.home, "relay", "relay link up", 2);
            relay.wait_for(LINKED);
            let once = last_linked(&hub);
            assert!(once >= paired["last_linked_at"].as_u64().unwrap());
            hub.leave(first);
            assert!(monitor_pids(&hub).is_empty(), "a monitor still runs");

            let (mut second, _) = start(&hub, &listed);
            let (mut third, _) = start(&hub, &listed);
            says(&relay.home, "relay", "relay link up", 4);
            relay.wait_for(LINKED);
            for monitor in [&mut second, &mut third] {
                dialog_says(monitor, "yak", "Linked", "p Pair  d Disconnect");
            }
            assert!(last_linked(&hub) >= once);
            let shown = [
                dialog_day(&mut second, "yak"),
                dialog_day(&mut third, "yak"),
            ];
            let output = hub.c2(&["monitor", "list"], "");
            let list = String::from_utf8(output.stdout).unwrap();
            let list = days(&list);
            assert!(!list.is_empty(), "no day listed");
            assert!(list.iter().all(|day| *day == shown[0]), "{list:?}");
            assert_eq!(shown[1], shown[0]);
            // Nothing paired again: every link used the one pairing.
            assert_eq!(record(&hub)["public_key"], paired["public_key"]);
            let remembered = links_file(&relay.home, "hub-monitors.json").unwrap();
            assert_eq!(remembered["hub_monitors"].as_array().unwrap().len(), 1);
            hub.leave(second);
            hub.leave(third);
            relay.stop();
        },
    );
}

/// HOME-08 at the Pair layer (spec #705, M3): with two monitors of one
/// home linked, the home pairs again. The relay closes both links as
/// replaced, which otherwise means a redial after 60 seconds: both
/// monitors see the new pairing in the store and redial at once with it.
/// In a test build their clocks stand still, so those 60 seconds never
/// pass. The name and the address are kept.
#[test]
fn home_08_pairing_again_has_every_monitor_of_the_home_redial_at_once() {
    outside(
        "home_08_pairing_again_has_every_monitor_of_the_home_redial_at_once",
        || {
            let still = Still::new();
            let Some((hub, mut relay)) = linked() else {
                return;
            };
            let listed: [&[&str]; 1] = [&["yak", RELAYED]];
            let (mut first, _) = start_in(&hub, &listed, &still.hook());
            let (mut second, _) = start_in(&hub, &listed, &still.hook());
            relay.wait_for(LINKED);
            says(&relay.home, "relay", "relay link up", 3);
            let before = record(&hub);

            let pin = relay.mint();
            let again = hub.c2(&["monitor", "pair", "yak"], &format!("{pin}\n"));
            assert_eq!(again.status.code(), Some(0), "{again:?}");
            says(&hub.home, "monitor", &why("replaced"), 2);
            // The pairing's check link, then each monitor's own.
            says(&relay.home, "relay", "relay link up", 6);
            relay.wait_for(LINKED);
            for monitor in [&mut first, &mut second] {
                lists(monitor, &listed);
                dialog_says(monitor, "yak", "Linked", "p Pair  d Disconnect");
            }
            let paired = record(&hub);
            assert_ne!(paired["public_key"], before["public_key"]);
            assert_eq!(
                (&paired["name"], &paired["address"]),
                (&before["name"], &before["address"])
            );
            assert!(last_linked(&hub) >= before["last_linked_at"].as_u64().unwrap());
            hub.leave(first);
            hub.leave(second);
            relay.stop();
        },
    );
}

/// HOME-09 at the Pair layer (spec #705, M5): the relay's user forgets
/// the home while two of its monitors wait to dial a relay on hold, and
/// none is linked. The first monitor answered "not paired" is one started
/// afterwards: it marks the record, and both waiting monitors show `Pair
/// again` and dial no more, as does a monitor started later still. In a
/// test build the waiting monitors' clocks stand still, so they never
/// dial and learn it from the store alone: one refusal is logged in the
/// whole home. One new pairing then links every monitor.
#[test]
fn home_09_every_monitor_follows_the_first_one_told_the_relay_forgot_the_home() {
    outside(
        "home_09_every_monitor_follows_the_first_one_told_the_relay_forgot_the_home",
        || {
            let still = Still::new();
            let Some((hub, mut relay)) = linked() else {
                return;
            };
            let listed: [&[&str]; 1] = [&["yak", RELAYED]];
            let (mut first, _) = start_in(&hub, &listed, &still.hook());
            let (mut second, _) = start_in(&hub, &listed, &still.hook());
            relay.wait_for(LINKED);
            says(&relay.home, "relay", "relay link up", 3);
            relay.press("c");
            relay.wait_for(HELD);
            says(&hub.home, "monitor", &why("cut"), 2);

            relay.forget(&hub_fingerprint(&hub)[..9]);
            let remembered = links_file(&relay.home, "hub-monitors.json").unwrap();
            assert_eq!(remembered["hub_monitors"], json!([]));
            let not_paired = why("the relay no longer remembers this monitor");
            let mut told = hub.monitor_with(MODEL, &still.hook());
            // The refusal, and that the relay is not dialled again.
            says(&hub.home, "monitor", &not_paired, 2);
            assert_eq!(record(&hub)["forgotten_by_relay"], true);
            let asks = "p Pair again  e Edit";
            for monitor in [&mut first, &mut second] {
                lists(monitor, &[&["Disconnected", "yak", RELAYED]]);
                dialog_says(monitor, "yak", "Pair again", asks);
            }
            dialog_says(&mut told, "yak", "Pair again", asks);
            let mut later = hub.monitor_with(MODEL, &still.hook());
            dialog_says(&mut later, "yak", "Pair again", asks);
            if !archive() {
                // On clocks that stand still only the monitor started
                // first after the forget ever dialled.
                assert_eq!(times(&hub.home, "monitor", "relay link refused"), 1);
            }

            // One new pairing, with only a PIN, clears it for every
            // monitor: the pairing's check link, then each monitor's own.
            let linked = times(&relay.home, "relay", "relay link up");
            let pin = relay.mint();
            let again = hub.c2(&["monitor", "pair", "yak"], &format!("{pin}\n"));
            assert_eq!(again.status.code(), Some(0), "{again:?}");
            says(&relay.home, "relay", "relay link up", linked + 5);
            relay.wait_for(LINKED);
            assert_eq!(record(&hub)["forgotten_by_relay"], false);
            for monitor in [&mut first, &mut second, &mut told, &mut later] {
                lists(monitor, &listed);
                dialog_says(monitor, "yak", "Linked", "p Pair  d Disconnect");
            }
            for monitor in [first, second, told, later] {
                hub.leave(monitor);
            }
            relay.stop();
        },
    );
}

/// A relay that takes each connection and never answers it: a dial of it
/// stays under way until the hub monitor gives it up.
struct Silent(TcpListener);

impl Silent {
    fn listening() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        Self(listener)
    }

    fn address(&self) -> String {
        self.0.local_addr().unwrap().to_string()
    }

    /// The next connection a hub monitor makes, once its first bytes
    /// have come: a dial under way.
    fn dialled(&self) -> TcpStream {
        let deadline = Instant::now() + TIMEOUT;
        let stream = loop {
            match self.0.accept() {
                Ok((stream, _)) => break stream,
                Err(_) => assert!(Instant::now() < deadline, "no dial came"),
            }
            thread::sleep(Duration::from_millis(20));
        };
        stream.set_nonblocking(false).unwrap();
        assert!(sent(&stream) > 0, "the hub monitor sent nothing");
        stream
    }

    /// Whether a hub monitor has dialled since the last connection taken.
    fn dialled_again(&self) -> bool {
        self.0.accept().is_ok()
    }
}

/// How many bytes the hub monitor sends next on `stream`: none once it
/// has left the connection.
fn sent(mut stream: &TcpStream) -> usize {
    let deadline = Instant::now() + TIMEOUT;
    stream
        .set_read_timeout(Some(Duration::from_millis(100)))
        .unwrap();
    let mut buffer = [0; 4096];
    loop {
        match stream.read(&mut buffer) {
            Ok(read) => return read,
            Err(error) if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                assert!(Instant::now() < deadline, "the hub monitor went quiet");
            }
            Err(_) => return 0,
        }
    }
}

/// Waits until the hub monitor has left `stream`.
fn left(stream: TcpStream) {
    while sent(&stream) > 0 {}
}

/// STO-05 as amended, at the Pair layer (#762; spec #705, M6): a monitor
/// dialling a relay that does not answer abandons the dial when the home
/// disconnects the relay and when it forgets it, and shows each. In a
/// test build its clock stands still, so the dial never gives up by
/// itself and nothing is dialled but when the store says so: the relay
/// sees two dials in all.
#[test]
fn sto_05_a_dial_under_way_is_abandoned_on_a_disconnect_and_a_forget() {
    outside(
        "sto_05_a_dial_under_way_is_abandoned_on_a_disconnect_and_a_forget",
        || {
            let still = Still::new();
            let Some((hub, relay)) = linked() else {
                return;
            };
            relay.stop();
            let silent = Silent::listening();
            hub.ran(&["monitor", "edit", "yak", "--address", &silent.address()]);
            let mut monitor = hub.monitor_with(MODEL, &still.hook());

            let dial = silent.dialled();
            hub.ran(&["monitor", "disconnect", "yak"]);
            left(dial);
            dialog_says(&mut monitor, "yak", "Disconnected", "p Pair  r Reconnect");

            hub.ran(&["monitor", "reconnect", "yak"]);
            let dial = silent.dialled();
            hub.ran(&["monitor", "forget", "yak"]);
            left(dial);
            monitor.send("\x1dl").unwrap();
            let none = |screen: &str| screen.contains("┌ Links ") && !screen.contains("yak");
            if monitor.wait_for_screen(TIMEOUT, none).is_err() {
                panic!("still listed:\n{}", monitor.screen());
            }
            escape(&mut monitor);
            if !archive() {
                assert!(!silent.dialled_again(), "a dial the store did not ask for");
            }
            hub.leave(monitor);
        },
    );
}
