//! #709 (spec #705): the Pair layer of HOME-01, HOME-02, HOME-05 and
//! HOME-06, and of STO-03 as amended. Two or more packaged hub monitors of
//! one climon2 home link to one packaged relay over loopback, with real
//! session daemons behind it: no monitor holds the home's links, so each
//! dials its own with the home's pairing.
//!
//! No wait here has a bound on real time beyond its give-up limit.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_fixtures::second_release::VERSION as SECOND;
use climon2_test_term::Terminal;
use nix::{
    sys::signal::{Signal, kill},
    unistd::Pid,
};
use serde_json::{Value, json};
use std::{
    fs,
    process::Command,
    thread,
    time::{Duration, Instant},
};
use support::{
    Package, TIMEOUT,
    library::install_second_release,
    pair::{
        RelayHome, command_line, fingerprint, hub_monitor, hub_monitor_with, leave, links_file,
        lists, pair, piped, rename, rows, says, times,
    },
    remote::{
        enter, finish, logged, past_restoration, received_by, sessions_until, shows, watched,
    },
};

/// The kept session every relay home starts with.
const RELAYED: &str = "/bin/bash -c until";
const LINKED: &str = " p Pair  c Cut the link  f Forget  s Stop";
const HELD: &str = " p Pair  a Accept links  f Forget  s Stop";
/// What a monitor shows of a session another client controls.
const VIEWED_ELSEWHERE: &str = "This session is being viewed elsewhere.";
/// The take-control key, Ctrl+T.
const TAKE_CONTROL: &str = "\x14";
/// A bare Escape, which a modal takes once the next byte arrives: here a
/// focus report, which is never a key.
const ESCAPE: &str = "\x1b\x1b[I";
/// How long a scenario waits for a relay to notice a link that went
/// silent: its loss timer, with room for a loaded machine. It only ends a
/// hung test.
const SILENCE: Duration = Duration::from_secs(300);

/// A hub paired with `relay`, by command with no monitor running, that
/// knows it as `yak`.
fn linked_with(relay: &mut RelayHome) -> Package {
    let hub = Package::new();
    pair(&hub, relay);
    rename(&hub, &["yak"]);
    hub
}

/// How the monitor log says a link to a relay ended, or was refused.
fn why(reason: &str) -> String {
    format!("why=\"{reason}\"")
}

/// The record `hub` keeps of the one relay it remembers.
fn record(hub: &Package) -> Value {
    links_file(hub, "relays.json").unwrap()["relays"][0].clone()
}

/// The key fingerprint of `hub`'s key for the one relay it remembers.
fn hub_fingerprint(hub: &Package) -> String {
    fingerprint(record(hub)["public_key"].as_str().unwrap())
}

/// The monitor processes of `hub`'s home.
fn monitor_pids(hub: &Package) -> Vec<i32> {
    let monitor = |pid: &i32| {
        let exe = fs::read_link(format!("/proc/{pid}/exe")).unwrap_or_default();
        let ps = Command::new("/bin/ps")
            .args(["-p", &pid.to_string(), "-o", "comm="])
            .output()
            .map(|output| String::from_utf8_lossy(&output.stdout).into_owned())
            .unwrap_or_default();
        exe.ends_with("climon2-monitor") || ps.trim().ends_with("climon2-monitor")
    };
    hub.isolation
        .owned_pids()
        .into_iter()
        .filter(monitor)
        .collect()
}

/// Starts another monitor of `hub`'s home and waits until it lists
/// `listed`: the monitor, and its process.
fn start(hub: &Package, listed: &[&[&str]]) -> (Terminal, Pid) {
    let before = monitor_pids(hub);
    let mut monitor = hub_monitor(hub);
    lists(&mut monitor, listed);
    let new = |pid: &i32| !before.contains(pid);
    let pid = monitor_pids(hub).into_iter().find(new);
    (monitor, Pid::from_raw(pid.expect("a new monitor process")))
}

/// Waits until `monitor`'s top row satisfies `done`, saying `what` if it
/// never does.
fn top(monitor: &mut Terminal, what: &str, done: impl Fn(&str) -> bool) {
    let held = |screen: &str| done(screen.lines().next().unwrap_or_default());
    if monitor.wait_for_screen(TIMEOUT, held).is_err() {
        panic!("{what}:\n{}", monitor.screen());
    }
}

/// [`start`], once the monitor's initial selection has taken control of a
/// session: a monitor that starts takes control of the first row it may,
/// from whichever monitor had it, and only then leaves control alone.
fn settled(hub: &Package, listed: &[&[&str]]) -> (Terminal, Pid) {
    let (mut monitor, pid) = start(hub, listed);
    top(&mut monitor, "nothing chosen", |top| {
        top.contains("| Controlling")
    });
    (monitor, pid)
}

/// Waits until `monitor` shows the session `title` and controls it, past
/// its restoration, saying `live` there.
fn controls(relay: &RelayHome, monitor: &mut Terminal, title: &str, live: &str) {
    top(monitor, "not controlled", |top| {
        top.starts_with(title) && top.contains("| Controlling")
    });
    past_restoration(&relay.package, monitor, title, live);
}

/// Selects the watched session `title` in `monitor`, which takes control
/// of it: [`controls`].
fn take(relay: &RelayHome, monitor: &mut Terminal, title: &str, live: &str) {
    enter(monitor, title);
    controls(relay, monitor, title, live);
}

/// Types `text` in `monitor`, and waits until the watched session `title`
/// has received it after `all`, everything typed to it before.
fn types(relay: &RelayHome, monitor: &mut Terminal, title: &str, text: &str, all: &mut Vec<u8>) {
    monitor.send(text).unwrap();
    all.extend_from_slice(text.as_bytes());
    received_by(&relay.package, title, all);
}

/// Whether `c2 list` on `relay`'s machine says session `id` has a
/// controller.
fn controlled(relay: &RelayHome, id: &str) -> bool {
    let sessions = relay.package.list();
    let session = sessions
        .iter()
        .find(|session| session["session_id"] == id)
        .unwrap_or_else(|| panic!("{id} is listed: {sessions:?}"));
    session["state"]["controlled"] == true
}

/// Waits until `monitor`'s links dialog, opened here and closed again,
/// has a line starting with the relay `name` in `state`, and one starting
/// with `offered` in its key bar.
fn dialog_says(monitor: &mut Terminal, name: &str, state: &str, offered: &str) {
    monitor.send("\x1dl").unwrap();
    let row = format!("{name:20}  {state}");
    let holds = |screen: &str| {
        let inside = |line: &str| {
            let text = line.split('│').nth(1).unwrap_or_default().trim().to_owned();
            text.starts_with(&row) || text.starts_with(offered)
        };
        screen.contains("┌ Links ") && screen.lines().filter(|line| inside(line)).count() == 2
    };
    if monitor.wait_for_screen(TIMEOUT, holds).is_err() {
        panic!("{row:?} and {offered:?} never shown:\n{}", monitor.screen());
    }
    monitor.send(ESCAPE).unwrap();
    let closed = |screen: &str| !screen.contains("┌ Links ");
    if monitor.wait_for_screen(TIMEOUT, closed).is_err() {
        panic!("the dialog stayed:\n{}", monitor.screen());
    }
}

/// Waits until `monitor` has `awaiting` of its `count` rows awaiting
/// resources.
fn awaits(monitor: &mut Terminal, count: usize, awaiting: usize) {
    let settled = |screen: &str| {
        let rows = rows(screen);
        let waiting = rows
            .iter()
            .filter(|row| row.starts_with("Awaiting resources"));
        rows.len() == count && waiting.count() == awaiting
    };
    if monitor.wait_for_screen(TIMEOUT, settled).is_err() {
        panic!("{:?}", rows(&monitor.screen()));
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
    let mut relay = RelayHome::start();
    let hub = linked_with(&mut relay);
    let alpha = watched(&relay.package, "Alpha");
    let beta = watched(&relay.package, "Beta");
    let listed: [&[&str]; 3] = [&["yak", "Alpha"], &["yak", "Beta"], &["yak", RELAYED]];
    let (mut first, _) = settled(&hub, &listed);
    let (mut second, _) = settled(&hub, &listed);
    // The pairing command's check link, then each monitor's own.
    says(&relay.package, "relay", "relay link up", 3);
    relay.wait_for(LINKED);
    // A size of its own tells the second monitor's control apart.
    second.resize(25, 100).unwrap();
    first.send(ESCAPE).unwrap();
    second.send(ESCAPE).unwrap();
    let mut typed = Vec::new();

    take(&relay, &mut first, "Alpha", "LIVE-1");
    shows(&mut first, "SIZE 29 120");
    types(&relay, &mut first, "Alpha", "one", &mut typed);

    // The most recent takeover wins, from either monitor.
    take(&relay, &mut second, "Alpha", "LIVE-2");
    shows(&mut second, "SIZE 24 100");
    shows(&mut first, VIEWED_ELSEWHERE);
    types(&relay, &mut second, "Alpha", "two", &mut typed);
    first.send(TAKE_CONTROL).unwrap();
    controls(&relay, &mut first, "Alpha", "LIVE-3");
    shows(&mut second, VIEWED_ELSEWHERE);
    types(&relay, &mut first, "Alpha", "three", &mut typed);
    first.resize(28, 110).unwrap();
    shows(&mut first, "SIZE 27 110");
    second.send(TAKE_CONTROL).unwrap();
    controls(&relay, &mut second, "Alpha", "LIVE-4");
    shows(&mut first, VIEWED_ELSEWHERE);
    second.resize(22, 90).unwrap();
    shows(&mut second, "SIZE 21 90");
    assert!(controlled(&relay, &alpha));
    // HOME-07 (V1; #713): the relay marks the session one monitor controls
    // and counts the two that have it open.
    relay.wait_for(&format!("◆2 {alpha} "));

    // Delete from each: a Kill across that monitor's own stream.
    for (monitor, title, id) in [(&mut first, "Alpha", &alpha), (&mut second, "Beta", &beta)] {
        monitor.send("\x1ds").unwrap();
        monitor.send(title).unwrap();
        lists(monitor, &[&["yak", title]]);
        monitor.send("\x1b[3~").unwrap();
        shows(monitor, "Terminate and remove");
        monitor.send("\t\r").unwrap();
        sessions_until(&relay.package, |now| !now.contains(&format!("{id}.pty")));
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

    leave(first);
    leave(second);
    finish(&relay.package);
    let relay = relay.stopped();
    // Each monitor had a stream, and so a client instance, of its own to
    // each session: selecting a session opens another. Each of the four
    // takeovers of Alpha was granted, and the three that took it from the
    // other monitor cost that one its control. A monitor's initial
    // selection may add to each.
    let log = logged(&relay, "relay");
    for id in [&alpha, &beta] {
        let opened = format!("session stream opened session={id}");
        assert!(log.matches(&opened).count() >= 2, "{opened}:\n{log}");
        let killed = format!("hub monitor asked to kill a session session={id}");
        assert_eq!(log.matches(&killed).count(), 1, "{killed}:\n{log}");
    }
    let gained = format!("hub monitor gained control of a session session={alpha}");
    assert!(log.matches(&gained).count() >= 4, "{log}");
    let lost = format!("hub monitor lost control of a session session={alpha}");
    assert!(log.matches(&lost).count() >= 3, "{log}");
    hub.assert_clean();
}

/// HOME-02 at the Pair layer (spec #705, A3, A9, A10): while one monitor
/// controls a remote session, a second exits, a third is killed outright
/// and a fourth is suspended. The controlling monitor keeps control and
/// goes on typing, and the relay stays linked: each ended connection's
/// client instances leave, and no other's. A monitor started afterwards
/// links with the home's pairing and no PIN.
#[test]
fn home_02_other_monitors_ending_leave_the_controlling_one_untouched() {
    let mut relay = RelayHome::start();
    let hub = linked_with(&mut relay);
    let alpha = watched(&relay.package, "Alpha");
    let listed: [&[&str]; 2] = [&["yak", "Alpha"], &["yak", RELAYED]];
    let paired = record(&hub)["public_key"].clone();
    let (mut controlling, _) = settled(&hub, &listed);
    let (exiting, _) = settled(&hub, &listed);
    let (mut killed, killed_pid) = settled(&hub, &listed);
    let (suspended, suspended_pid) = settled(&hub, &listed);
    // The pairing command's check link, then each monitor's own.
    says(&relay.package, "relay", "relay link up", 5);
    relay.wait_for(LINKED);
    // Control is taken last, after every monitor's initial selection.
    controlling.send(ESCAPE).unwrap();
    take(&relay, &mut controlling, "Alpha", "LIVE-1");
    let mut typed = Vec::new();

    let mut untouched = |controlling: &mut Terminal, relay: &RelayHome, text: &str| {
        types(relay, controlling, "Alpha", text, &mut typed);
        let screen = controlling.screen();
        let top = screen.lines().next().unwrap_or_default();
        assert!(top.contains("| Controlling"), "{screen}");
        assert!(controlled(relay, &alpha));
        let bar = relay.row(0);
        assert!(bar.starts_with(" Linked with "), "{bar}");
    };
    let ended = |relay: &RelayHome| times(&relay.package, "relay", " ended: ");

    leave(exiting);
    says(&relay.package, "relay", "ended: hub monitor stopped", 1);
    untouched(&mut controlling, &relay, "after the exit");

    let before = ended(&relay);
    kill(killed_pid, Signal::SIGKILL).unwrap();
    killed.wait_exit(TIMEOUT).unwrap();
    says(&relay.package, "relay", " ended: ", before + 1);
    untouched(&mut controlling, &relay, "after the kill");

    // A suspended monitor's link goes silent: the relay ends it once its
    // loss timer runs out, and no other.
    let before = ended(&relay);
    kill(suspended_pid, Signal::SIGSTOP).unwrap();
    let deadline = Instant::now() + SILENCE;
    while ended(&relay) == before {
        assert!(Instant::now() < deadline, "the silent link was kept");
        thread::sleep(Duration::from_millis(100));
    }
    untouched(&mut controlling, &relay, "after the suspension");

    // A monitor started later links with no PIN.
    let links = times(&relay.package, "relay", "relay link up");
    let (later, _) = start(&hub, &listed);
    assert!(times(&relay.package, "relay", "relay link up") > links);
    assert_eq!(record(&hub)["public_key"], paired);

    kill(suspended_pid, Signal::SIGCONT).unwrap();
    for monitor in [controlling, suspended, later] {
        leave(monitor);
    }
    finish(&relay.package);
    relay.stop();
    hub.assert_clean();
}

/// What a relay's memory total must hold for its release, two linked
/// monitors' connections and one session client, with half a client to
/// spare: the client's share is `relay_limits.rs`'s, at the default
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
    let limits = json!({"memory": {"total_bytes": ROOM_FOR_ONE_CLIENT}});
    let config = json!({"relay": {"limits": limits}}).to_string();
    let mut relay = RelayHome::start_configured(&config);
    let hub = linked_with(&mut relay);
    let admission = json!({"limits": {"retry": {"admission_ms": 100}}});
    let mut first = hub_monitor_with(&hub, admission.clone());
    lists(&mut first, &[&["yak", RELAYED]]);
    awaits(&mut first, 1, 0);
    says(&relay.package, "relay", "session stream opened", 1);

    let mut second = hub_monitor_with(&hub, admission);
    awaits(&mut second, 1, 1);
    says(&relay.package, "relay", "relay link up", 3);
    // The first monitor is told nothing of it.
    awaits(&mut first, 1, 0);
    assert!(!first.screen().contains("Awaiting resources"));

    leave(first);
    awaits(&mut second, 1, 0);
    lists(&mut second, &[&["yak", RELAYED]]);
    leave(second);
    relay.stop();
    hub.assert_clean();
}

/// HOME-06 at the Pair layer (spec #705, A7, A8): with two monitors of one
/// home linked, a second hub home is refused as busy while either
/// connection is up. A cut closes both monitors' links as cut, and the
/// hold refuses both. Once the relay accepts links again both link, and a
/// stop closes both links as the relay stopping.
#[test]
fn home_06_a_cut_a_hold_and_a_stop_reach_every_monitor_of_the_home() {
    let mut relay = RelayHome::start();
    // The relay stays reserved for the home paired last until one of its
    // monitors links, so that home is the one that links.
    let other = linked_with(&mut relay);
    let home = linked_with(&mut relay);
    let listed: [&[&str]; 1] = [&["yak", RELAYED]];
    let (first, _) = start(&home, &listed);
    let (second, _) = start(&home, &listed);
    relay.wait_for(LINKED);
    // Each home's pairing check, then each of this home's monitors.
    says(&relay.package, "relay", "relay link up", 4);
    let logs = |reason: &str| times(&home, "monitor", &why(reason));

    // Another hub home is busy while one connection is up.
    let outsider = hub_monitor(&other);
    says(&other, "monitor", &why("busy"), 1);
    leave(first);
    says(&relay.package, "relay", "ended: hub monitor stopped", 1);
    leave(outsider);
    let outsider = hub_monitor(&other);
    says(&other, "monitor", &why("busy"), 2);
    leave(outsider);
    let (first, _) = start(&home, &listed);
    assert_eq!(logs("cut") + logs("on hold"), 0);

    relay.press("c");
    relay.wait_for(" On hold");
    relay.wait_for(HELD);
    says(&home, "monitor", &why("cut"), 2);
    // A starting monitor dials at once: both are refused.
    leave(first);
    leave(second);
    let first = hub_monitor(&home);
    let second = hub_monitor(&home);
    says(&home, "monitor", &why("on hold"), 2);

    let linked = times(&relay.package, "relay", "relay link up");
    relay.press("a");
    relay.wait_for(" accepting links");
    leave(first);
    leave(second);
    let (first, _) = start(&home, &listed);
    let (second, _) = start(&home, &listed);
    says(&relay.package, "relay", "relay link up", linked + 2);
    relay.wait_for(LINKED);

    relay.stop();
    says(&home, "monitor", &why("relay stopping"), 2);
    leave(first);
    leave(second);
    home.assert_clean();
    other.assert_clean();
}

/// HOME-06 at the Pair layer (A7, R7) and STO-03 as amended: with two
/// monitors of one home linked, the relay's user forgets the home. Both
/// links close as not paired, and every running monitor stops redialling,
/// keeps the record and shows the relay as `Pair again`. One new pairing
/// by command then links every monitor again.
#[test]
fn home_06_a_forget_on_the_relay_reaches_every_monitor_of_the_home() {
    let mut relay = RelayHome::start();
    let hub = linked_with(&mut relay);
    let listed: [&[&str]; 1] = [&["yak", RELAYED]];
    let (mut first, _) = start(&hub, &listed);
    let (mut second, _) = start(&hub, &listed);
    relay.wait_for(LINKED);
    says(&relay.package, "relay", "relay link up", 3);
    let before = record(&hub);

    relay.forget(&hub_fingerprint(&hub)[..9]);
    relay.wait_for(" Listening");
    let not_paired = why("the relay no longer remembers this monitor");
    // Each monitor's link ended so, and each is not dialled again.
    says(&hub, "monitor", &not_paired, 4);
    for monitor in [&mut first, &mut second] {
        lists(monitor, &[&["Disconnected", "yak", RELAYED]]);
        dialog_says(monitor, "yak", "Pair again", "p Pair again  e Edit");
    }
    let kept = record(&hub);
    assert_eq!(kept["forgotten_by_relay"], true);
    for field in ["name", "address", "public_key", "private_key", "paired_at"] {
        assert_eq!(kept[field], before[field], "{field}");
    }
    let linked = times(&relay.package, "relay", "relay link up");

    // One new pairing, with only a PIN, links every monitor again: the
    // pairing's check link, then each monitor's own.
    let pin = relay.mint();
    let again = piped(&hub, &["monitor", "pair", "yak"], &format!("{pin}\n"), &[]);
    assert_eq!(again.status.code(), Some(0), "{again:?}");
    says(&relay.package, "relay", "relay link up", linked + 3);
    relay.wait_for(LINKED);
    for monitor in [&mut first, &mut second] {
        dialog_says(monitor, "yak", "Linked", "p Pair  d Disconnect");
    }
    leave(first);
    leave(second);
    relay.stop();
    hub.assert_clean();
}

/// HOME-06 at the Pair layer (A7, R7): with two monitors of one home
/// linked, pairing the home anew closes both links as replaced by a newly
/// paired hub monitor.
#[test]
fn home_06_a_new_pairing_closes_every_link_of_the_home_as_replaced() {
    let mut relay = RelayHome::start();
    let hub = linked_with(&mut relay);
    let listed: [&[&str]; 1] = [&["yak", RELAYED]];
    let (first, _) = start(&hub, &listed);
    let (second, _) = start(&hub, &listed);
    relay.wait_for(LINKED);
    says(&relay.package, "relay", "relay link up", 3);
    let before = record(&hub);

    let pin = relay.mint();
    let again = piped(&hub, &["monitor", "pair", "yak"], &format!("{pin}\n"), &[]);
    assert_eq!(again.status.code(), Some(0), "{again:?}");
    says(&hub, "monitor", &why("replaced"), 2);
    let paired = record(&hub);
    assert_ne!(paired["public_key"], before["public_key"]);
    assert_eq!(
        (&paired["name"], &paired["address"]),
        (&before["name"], &before["address"])
    );
    leave(first);
    leave(second);
    relay.stop();
    hub.assert_clean();
}

/// HOME-06 at the Pair layer (A7): with two monitors of one home linked,
/// installing a new current version restarts the relay into it. Both
/// links close as the relay restarting for an upgrade, and both monitors
/// link with the new version's relay, with no PIN.
#[test]
fn home_06_an_upgrade_restart_closes_every_link_and_every_monitor_links_again() {
    let mut relay = RelayHome::start_private();
    let hub = linked_with(&mut relay);
    let listed: [&[&str]; 1] = [&["yak", RELAYED]];
    let (mut first, _) = start(&hub, &listed);
    let (mut second, _) = start(&hub, &listed);
    relay.wait_for(LINKED);
    says(&relay.package, "relay", "relay link up", 3);
    let paired = record(&hub)["public_key"].clone();
    let pid = relay.pid();

    install_second_release(&relay.package);
    says(&hub, "monitor", &why("relay restarting for an upgrade"), 2);
    // The relay's process runs the new version's relay, and each monitor
    // links with it.
    let new = format!("/{SECOND}/climon2-relay --listen 127.0.0.1:0");
    let deadline = Instant::now() + TIMEOUT;
    while !command_line(pid).ends_with(&new) {
        assert!(Instant::now() < deadline, "no relay of the new version");
        thread::sleep(Duration::from_millis(50));
    }
    says(&relay.package, "relay", "relay link up", 5);
    relay.wait_for(LINKED);
    for monitor in [&mut first, &mut second] {
        dialog_says(monitor, "yak", "Linked", "p Pair  d Disconnect");
    }
    assert_eq!(record(&hub)["public_key"], paired);
    leave(first);
    leave(second);
    relay.stop();
    hub.assert_clean();
}
