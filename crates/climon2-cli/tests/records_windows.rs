//! What a packaged relay, a packaged hub monitor and the link commands
//! record on Windows, at the Pair layer: LOG-01, LOG-03 and LOG-06 (#550;
//! spec #488), and HOME-11 with several monitors of one home (#714; spec
//! #705). Each runs under the Windows Terminal model, in a test build
//! and against a release archive, whose binaries log at INFO.
//! Expectations are the Unix suite's (`climon2-e2e`'s `records`).
//!
//! cargo runs tests in a job that refuses breakaway, and so does the CI
//! runner, so each test runs again outside every job
//! (`climon2_test_term::rerun_outside`).
#![cfg(windows)]
// Each test binary uses part of it.
#[allow(dead_code)]
mod support;

use climon2_test_term::{HostModel, Terminal};
use serde_json::json;
use std::{
    env, fs, thread,
    time::{Duration, Instant},
};
use support::{
    Home, TIMEOUT,
    hub::{Hub, escape, lists},
    pair::{RELAYED, RelayHome, fingerprint, host_name, links_file, logged, outside, says},
    remote::{enter, watched},
};

climon2_test_term::outside_relay!();

const MODEL: HostModel = HostModel::WindowsTerminal;
const LINKED: &str = " p Pair  c Cut the link  f Forget  s Stop";

/// Whether the binaries under test are a release archive's, which log at
/// INFO and have no test hooks.
fn archive() -> bool {
    env::var_os("CLIMON2_E2E_ARCHIVE").is_some()
}

/// Pairs `hub` with `relay`, as `c2 monitor pair` does.
fn pair(hub: &Hub, relay: &mut RelayHome) {
    let pin = relay.mint();
    hub.pair(&relay.listen().to_string(), &pin);
}

/// The lines of `log` that say `text`.
fn lines<'a>(log: &'a str, text: &str) -> Vec<&'a str> {
    log.lines().filter(|line| line.contains(text)).collect()
}

/// The names of `home`'s general logs that start with `role`, sorted.
fn general(home: &Home, role: &str) -> Vec<String> {
    let folder = home.home().join("logs").join("general");
    let mut names: Vec<_> = fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter(|name| name.starts_with(role))
        .collect();
    names.sort();
    names
}

/// The key fingerprint of `hub`'s key for its first pairing.
fn hub_fingerprint(hub: &Hub) -> String {
    let relays = links_file(&hub.home, "relays.json").unwrap();
    fingerprint(relays["relays"][0]["public_key"].as_str().unwrap())
}

/// LOG-01 (R1-2) and LOG-05's counters (R11, R15): the relay writes one
/// general log per run under its `relay` role; the hub monitor's link
/// records are in its monitor log, and `c2 monitor pair`'s in the CLI's
/// general log. Each ended link leaves one line of counters on each side.
#[test]
fn log_01_each_side_records_its_links_in_its_own_general_log() {
    outside(
        "log_01_each_side_records_its_links_in_its_own_general_log",
        || {
            let Some(mut relay) = RelayHome::start(MODEL) else {
                return;
            };
            let hub = Hub::new(json!({})).unwrap();
            pair(&hub, &mut relay);
            let mut monitor = hub.monitor(MODEL);
            lists(&mut monitor, &[&[RELAYED]]);
            relay.wait_for(LINKED);
            hub.leave(monitor);
            says(&relay.home, "relay", "relay link counters", 2);
            relay.restart(|| {});
            relay.press_stop();
            relay.exited(0);

            let runs = general(&relay.home, "relay-");
            assert_eq!(runs.len(), 2, "one log per run: {runs:?}");
            let log = logged(&relay.home, "relay-");
            assert_eq!(log.matches(" role=relay ").count(), 2, "{log}");
            assert_eq!(log.matches("relay started").count(), 2, "{log}");
            let print = hub_fingerprint(&hub);
            let up = lines(&log, "relay link up");
            assert_eq!(up.len(), 2, "the pairing's first link, then the monitor's");
            assert!(up[1].contains(&format!("fingerprint=\"{print}\"")), "{log}");
            assert!(up[1].contains("revision=1"), "{log}");
            assert!(up[1].contains(&format!("release=\"{}\"", env!("CARGO_PKG_VERSION"))));

            let hub_log = logged(&hub.home, "monitor-");
            let linked = lines(&hub_log, "relay linked");
            assert_eq!(linked.len(), 1, "{hub_log}");
            assert!(linked[0].contains("revision=1 dials=1"), "{hub_log}");
            let counters = lines(&hub_log, "relay link counters");
            assert_eq!(counters.len(), 1, "{hub_log}");
            assert!(counters[0].contains("streams_opened=1"), "{hub_log}");
            let command_log: String = general(&hub.home, "")
                .into_iter()
                .filter(|name| name.starts_with(|first: char| first.is_ascii_digit()))
                .map(|name| {
                    let path = hub.home.home().join("logs").join("general").join(name);
                    fs::read_to_string(path).unwrap()
                })
                .collect();
            let relay_print = fingerprint(
                links_file(&relay.home, "relay-identity.json").unwrap()["public_key"]
                    .as_str()
                    .unwrap(),
            );
            assert!(
                command_log.contains(&format!("relay paired relay=\"{}\"", host_name()))
                    && command_log.contains(&format!("fingerprint=\"{relay_print}\"")),
                "{command_log}"
            );
            assert!(
                !hub_log.contains("relay paired"),
                "the command's, not the monitor's"
            );
            if archive() {
                for log in [&log, &hub_log] {
                    assert!(!log.contains(" DEBUG "), "an archive logs at INFO: {log}");
                }
            }
            relay.finish();
        },
    );
}

/// LOG-03 (R6, R9) and LOG-04's repeated refusals: a remembered hub monitor
/// refused as busy is recorded once however often it redials, and the
/// repeats are told when it links. Cut, accepting links, forgetting and the
/// stop are each an INFO record, by name and fingerprint.
#[test]
fn log_03_refusals_are_recorded_once_and_cut_accept_and_forget_each_once() {
    outside(
        "log_03_refusals_are_recorded_once_and_cut_accept_and_forget_each_once",
        || {
            let Some(mut relay) = RelayHome::start(MODEL) else {
                return;
            };
            let (first, second) = (Hub::new(json!({})).unwrap(), Hub::new(json!({})).unwrap());
            pair(&second, &mut relay);
            pair(&first, &mut relay);
            let mut one = first.monitor(MODEL);
            lists(&mut one, &[&[RELAYED]]);
            relay.wait_for(LINKED);
            let busy = "why=\"busy\"";
            for refused in 1..=3 {
                let two = second.monitor(MODEL);
                says(&second.home, "monitor", busy, refused);
                second.leave(two);
            }
            let printed = hub_fingerprint(&second);
            let refusal = format!(
                "refused {} {printed}: busy with another hub monitor",
                host_name()
            );
            says(&relay.home, "relay", &refusal, 1);
            let log = logged(&relay.home, "relay");
            assert_eq!(log.matches(&refusal).count(), 1, "{log}");

            first.leave(one);
            relay.wait_for(" ended: hub monitor stopped");
            let mut two = second.monitor(MODEL);
            lists(&mut two, &[&[RELAYED]]);
            let told = "(busy with another hub monitor 2 more times before)";
            says(&relay.home, "relay", told, 1);

            relay.press("c");
            relay.wait_for(" On hold");
            relay.press("a");
            relay.wait_for(" accepting links");
            second.leave(two);
            relay.press("f");
            relay.wait_for("│ > ");
            relay.press("\r");
            relay.wait_for("[ Cancel ]     Forget");
            relay.press("\x1b[C");
            relay.wait_for("Cancel     [ Forget ]");
            relay.press("\r");
            relay.wait_for(" forgot ");
            relay.press_stop();
            relay.exited(0);

            let log = logged(&relay.home, "relay");
            for said in [
                "ended: cut by the relay's user\"",
                "event=\"on hold: refusing every hub monitor, keeping every pairing\"",
                "event=\"accepting links\"",
                "event=\"forgot ",
                "relay stopped status=0 cause=\"stopped from its menu\"",
            ] {
                let found = lines(&log, said);
                assert_eq!(found.len(), 1, "{said}:\n{log}");
                assert!(found[0].contains(" INFO "), "{said}:\n{log}");
            }
            relay.finish();
        },
    );
}

/// LOG-06 (R14-15): the hub monitor records changes of link state, not
/// every dial. The first failed dial after a loss is an INFO record with
/// its error, later ones DEBUG only; a link up says how many dials it took;
/// a link that ends says why and leaves its counters with how long it was
/// up. The relay is killed outright with `TerminateProcess`.
#[test]
fn log_06_the_hub_monitor_records_link_changes_not_every_dial() {
    outside(
        "log_06_the_hub_monitor_records_link_changes_not_every_dial",
        || {
            let Some(mut relay) = RelayHome::start(MODEL) else {
                return;
            };
            let fast = json!({"limits": {"retry":
                {"initial_ms": 200, "cap_ms": 400, "jitter_percent": 0}}});
            let hub = Hub::new(fast).unwrap();
            pair(&hub, &mut relay);
            relay.kill();
            let mut monitor = hub.monitor(MODEL);
            says(&hub.home, "monitor", "relay dial failed", 1);
            // The redials go on 200 to 400 ms apart, but Windows takes about
            // two seconds to give up on a refused loopback connection: three
            // have failed, the INFO one and two at DEBUG in a test build,
            // which logs each. An archive logs the first only, so it waits
            // as long as three take.
            if archive() {
                thread::sleep(Duration::from_secs(8));
            } else {
                says(&hub.home, "monitor", "relay dial failed", 3);
            }
            relay.start_again();
            lists(&mut monitor, &[&[RELAYED]]);
            says(&hub.home, "monitor", "relay linked", 1);
            let log = logged(&hub.home, "monitor");
            let failed = lines(&log, "relay dial failed");
            let at = |level: &str| failed.iter().filter(|line| line.contains(level)).count();
            assert_eq!(at(" INFO "), 1, "{log}");
            assert_eq!(at(" DEBUG ") == 0, archive(), "{log}");
            let linked = lines(&log, "relay linked")[0];
            let dials: u32 = linked.split("dials=").nth(1).unwrap().parse().unwrap();
            assert!(dials >= 4, "{linked}");

            relay.kill();
            says(&hub.home, "monitor", "relay link counters", 1);
            let log = logged(&hub.home, "monitor");
            assert!(log.contains("relay link ended relay="), "{log}");
            assert!(log.contains("why=\"link lost\""), "{log}");
            let counters = lines(&log, "relay link counters")[0];
            for field in [
                "up_seconds=",
                "streams_opened=1",
                "bytes_to_relay=",
                "violations=0",
            ] {
                assert!(counters.contains(field), "{field}: {counters}");
            }
            // Once more the first failed dial after a loss is INFO; a dial
            // that fails is logged after the link has ended, so this waits
            // for it.
            let info = "INFO climon2_monitor::remote::hold: relay dial failed";
            says(&hub.home, "monitor", info, 2);
            hub.leave(monitor);
            relay.start_again();
            relay.stop();
        },
    );
}

/// What a monitor says of itself in its log when it starts.
const INSTANCE: &str = "monitor instance monitor=\"";

/// Waits until `home`'s logs whose names start with `role` have `count`
/// records or more that say `text` about the monitor `monitor`, and gives
/// them.
fn of(home: &Home, role: &str, text: &str, monitor: &str, count: usize) -> Vec<String> {
    let named = format!("monitor=\"{monitor}\"");
    let deadline = Instant::now() + TIMEOUT;
    loop {
        let log = logged(home, role);
        let said = lines(&log, text).into_iter();
        let about: Vec<_> = said.filter(|line| line.contains(&named)).collect();
        if about.len() >= count {
            return about.into_iter().map(str::to_owned).collect();
        }
        assert!(
            Instant::now() < deadline,
            "{text:?} {named} x{count}:\n{log}"
        );
        thread::sleep(Duration::from_millis(20));
    }
}

/// Waits until `monitor`'s top row satisfies `done`, saying `what` if it
/// never does.
fn top(monitor: &mut Terminal, what: &str, done: impl Fn(&str) -> bool) {
    let held = |screen: &str| done(screen.lines().next().unwrap_or_default());
    if monitor.wait_for_screen(TIMEOUT, held).is_err() {
        panic!("{what}:\n{}", monitor.screen());
    }
}

/// Starts another monitor of `hub`'s home, and takes control of the session
/// titled Alpha from it: the monitor, and the 8 digits it logged of its
/// monitor instance, which `known` gains.
///
/// A monitor that starts takes control of the first row in its status
/// order, which is whichever session's status changed last, so it is not
/// always Alpha. Once that choice has settled, Alpha is selected by its
/// title, which takes control of it from whichever monitor had it.
fn started(hub: &Hub, known: &mut Vec<String>) -> (Terminal, String) {
    let mut monitor = hub.monitor(MODEL);
    lists(&mut monitor, &[&["Alpha"], &[RELAYED]]);
    top(&mut monitor, "nothing chosen", |top| {
        top.contains("| Controlling")
    });
    escape(&mut monitor);
    enter(&mut monitor, "Alpha");
    top(&mut monitor, "Alpha not controlled", |top| {
        top.starts_with("Alpha") && top.contains("| Controlling")
    });
    says(&hub.home, "monitor", INSTANCE, known.len() + 1);
    let log = logged(&hub.home, "monitor");
    let stated = lines(&log, INSTANCE).into_iter();
    let mut digits = stated.map(|line| line.rsplit('"').nth(1).unwrap().to_owned());
    let new = digits.find(|digits| !known.contains(digits)).unwrap();
    assert_eq!(new.len(), 8, "{new}");
    known.push(new.clone());
    (monitor, new)
}

/// HOME-11 at the Pair layer (spec #705; G1-G3, G5): each monitor of a
/// home writes the first 8 digits of its monitor instance once when it
/// starts, and the relay's records about that monitor's connection carry
/// the same digits as `monitor`: its link up, with how many monitors are
/// linked now, its session records, its link ended, with why and how many
/// are still linked, and its counters. A cut stays one record for the hub
/// home, followed by one "link ended" for each connection it closed, and
/// no link was lost, so "relay link lost" is not written.
#[test]
fn home_11_both_logs_name_each_monitor_of_a_home_by_the_same_eight_digits() {
    outside(
        "home_11_both_logs_name_each_monitor_of_a_home_by_the_same_eight_digits",
        || {
            let Some(mut relay) = RelayHome::start(MODEL) else {
                return;
            };
            let hub = Hub::new(json!({})).unwrap();
            pair(&hub, &mut relay);
            let alpha = watched(&relay, "Alpha");
            let opened = format!("session stream opened session={alpha}");
            let gained = format!("hub monitor gained control of a session session={alpha}");
            let mut known = Vec::new();

            let (first, a) = started(&hub, &mut known);
            let up = of(&relay.home, "relay", "relay link up", &a, 1);
            assert!(up[0].contains(" monitors=1 "), "{up:?}");
            of(&relay.home, "relay", &opened, &a, 1);
            of(&relay.home, "relay", &gained, &a, 1);

            let (second, b) = started(&hub, &mut known);
            let up = of(&relay.home, "relay", "relay link up", &b, 1);
            assert!(up[0].contains(" monitors=2 "), "{up:?}");
            of(&relay.home, "relay", "· 2 monitors linked\"", &b, 1);
            of(&relay.home, "relay", &opened, &b, 1);
            of(&relay.home, "relay", &gained, &b, 1);
            let lost = format!("hub monitor lost control of a session session={alpha}");
            of(&relay.home, "relay", &lost, &a, 1);

            hub.leave(second);
            let ended = of(&relay.home, "relay", "relay link ended hub=", &b, 1);
            let stopped = " why=\"hub monitor stopped\" monitors=1";
            assert!(ended[0].ends_with(stopped), "{ended:?}");
            of(&relay.home, "relay", "· 1 monitor still linked\"", &b, 1);
            of(&relay.home, "relay", "session stream ended", &b, 1);
            of(&relay.home, "relay", "relay link counters", &b, 1);

            let (third, c) = started(&hub, &mut known);
            let up = of(&relay.home, "relay", "relay link up", &c, 1);
            assert!(up[0].contains(" monitors=2 "), "{up:?}");
            relay.wait_for(LINKED);
            relay.press("c");
            relay.wait_for(" On hold");
            let cut = "why=\"cut by the relay's user\"";
            for (monitor, still) in [(&a, 1), (&c, 0)] {
                let closed = of(&relay.home, "relay", cut, monitor, 1);
                let counted = format!("{cut} monitors={still}");
                assert!(closed[0].contains("relay link ended hub="), "{closed:?}");
                assert!(closed[0].ends_with(&counted), "{closed:?}");
                of(&relay.home, "relay", "relay link counters", monitor, 1);
            }
            hub.leave(first);
            hub.leave(third);
            relay.press_stop();
            relay.exited(0);

            let log = logged(&relay.home, "relay");
            for said in [
                "event=\"paired with ",
                "ended: cut by the relay's user\"",
                "event=\"on hold: refusing every hub monitor, keeping every pairing\"",
            ] {
                let found = lines(&log, said);
                assert_eq!(found.len(), 1, "{said}:\n{log}");
                assert!(!found[0].contains("monitor="), "the hub home's: {log}");
            }
            assert!(!log.contains("relay link lost"), "{log}");
            // The pairing command's check link, then each monitor's own.
            for each in [
                "relay link up",
                "relay link ended hub=",
                "relay link counters",
            ] {
                let found = lines(&log, each);
                assert_eq!(found.len(), 4, "{each}:\n{log}");
                let named = |line: &&str| line.contains(" monitor=\"");
                assert!(found.iter().all(named), "{each}:\n{log}");
            }
            let hub_log = logged(&hub.home, "monitor");
            let stated = lines(&hub_log, INSTANCE);
            assert_eq!(stated.len(), 3, "once for each monitor: {hub_log}");
            assert!(
                stated.iter().all(|line| line.contains(" INFO ")),
                "{hub_log}"
            );
            assert_eq!(known, [a, b, c]);
            relay.finish();
        },
    );
}
