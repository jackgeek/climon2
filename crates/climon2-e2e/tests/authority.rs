//! #506 (spec #488): the Pair layer of AUTH-01 to AUTH-06 and of PAIR-08.
//! Packaged hub monitors link to a packaged relay over loopback, with real
//! session daemons behind it. The relay's user cuts the link and accepts
//! links again with the relay's minimal keys, `c` and `a`, until its
//! dashboard arrives (#510); a hub monitor's user disconnects and
//! reconnects a relay through the store, as the links dialog and the
//! link commands will (#512, #513). Expectations come from the authority
//! resolution (#197), the storage resolution (#407, items 10 and 15), the
//! relay interface resolution (#408) and the Close page.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use serde_json::json;
use std::{
    fs, thread,
    time::{Duration, Instant},
};
use support::{
    Package, TIMEOUT,
    pair::{
        RelayHome, disconnect, fingerprint, headless, host_name, hub_monitor, hub_monitor_with,
        leave, links_file, lists, pair, pair_piped, rename,
    },
};

/// The headless session every relay home starts with.
const RELAYED: &str = "/bin/bash -c until";
const LINKED: &str = " p Pair  c Cut the link  s Stop";
const HELD: &str = " p Pair  a Accept links  s Stop";

/// The contents of every general log `package` wrote whose name starts
/// with `role`.
fn logged(package: &Package, role: &str) -> String {
    let logs = package.logs().into_iter().filter(|path| {
        let name = path.file_name().unwrap().to_string_lossy();
        name.starts_with(role)
    });
    logs.map(|path| fs::read_to_string(path).unwrap()).collect()
}

/// How many times `package`'s `role` logs say `text`.
fn times(package: &Package, role: &str, text: &str) -> usize {
    logged(package, role).matches(text).count()
}

/// Waits until `package`'s `role` logs say `text` `count` times.
fn says(package: &Package, role: &str, text: &str, count: usize) {
    let deadline = Instant::now() + TIMEOUT;
    while times(package, role, text) < count {
        assert!(
            Instant::now() < deadline,
            "{text:?} logged {} times, not {count}:\n{}",
            times(package, role, text),
            logged(package, role)
        );
        thread::sleep(Duration::from_millis(20));
    }
}

/// How the monitor log says a link to a relay ended, with `reason`.
fn ended(reason: &str) -> String {
    format!("ended={reason}")
}

/// The key fingerprint of the hub monitor's key for its first pairing.
fn hub_fingerprint(hub: &Package) -> String {
    let relays = links_file(hub, "relays.json").unwrap();
    fingerprint(relays["relays"][0]["public_key"].as_str().unwrap())
}

/// Takes control of the session `monitor` shows, with the take-control
/// key whenever it shows it is not controlling.
fn take_control(monitor: &mut climon2_test_term::Terminal) {
    let deadline = Instant::now() + TIMEOUT;
    while !monitor.screen().contains("Controlling") {
        assert!(Instant::now() < deadline, "{}", monitor.screen());
        if monitor.screen().contains("Not controlling") {
            monitor.send("\x14").unwrap();
        }
        let controlling = |screen: &str| screen.contains("Controlling");
        let _ = monitor.wait_for_screen(Duration::from_secs(2), controlling);
    }
}

/// AUTH-01 and AUTH-06 at the Pair layer (U4, U13-15): with nobody at the
/// relay's terminal, a remembered hub monitor links. The relay shows its
/// name, its key fingerprint, its source address marked unauthenticated
/// and since when it is linked, and the sessions it has open, marking the
/// one it controls, by session ID and never their content. A timestamped
/// event line records the link; nothing rings.
#[test]
fn auth_01_a_remembered_hub_monitor_links_with_no_prompt_and_is_shown() {
    let hub = Package::new();
    let mut relay = RelayHome::start();
    let secret = headless(
        &relay.package,
        &[
            "/bin/bash",
            "-c",
            "until [ \"$SECONDS\" -ge 120 ]; do printf 'SECRET%s\\n' CONTENT; sleep 0.5; done",
        ],
    );
    pair(&hub, &mut relay);
    rename(&hub, &["yak"]);
    let mut monitor = hub_monitor(&hub);
    lists(
        &mut monitor,
        &[&["yak", "sleep 0.1"], &["yak", "printf 'SECRET"]],
    );
    relay.wait_for(&format!(" Linked to {}", host_name()));
    relay.wait_for(LINKED);
    let detail = relay.row(1);
    let print = hub_fingerprint(&hub);
    assert!(
        detail.starts_with(&format!(" {print} from 127.0.0.1:")),
        "{detail}"
    );
    assert!(detail.contains(" (unauthenticated), since "), "{detail}");
    relay.wait_for(" Sessions open: 2");
    relay.wait_for(&format!(" {secret} open"));
    relay.wait_for(&format!(
        " linked to {} {print} from 127.0.0.1:",
        host_name()
    ));

    monitor.send("\x1b\x1b[I\x1ds").unwrap();
    monitor.wait_for_text("╟", TIMEOUT).unwrap();
    monitor.send("printf").unwrap();
    lists(&mut monitor, &[&["printf"]]);
    monitor.send("\r").unwrap();
    take_control(&mut monitor);
    monitor.wait_for_text("SECRETCONTENT", TIMEOUT).unwrap();
    relay.wait_for(&format!(" {secret} open, controlled"));
    assert!(!relay.screen().contains("SECRET"), "{}", relay.screen());
    assert!(!relay.written(1 << 16).contains(&0x07), "the relay rang");

    leave(monitor);
    relay.wait_for(" link to ");
    relay.wait_for(" ended: hub monitor stopped");
    relay.wait_for(" Listening");
    support::kill_session(&relay.package, &secret);
    relay.stop();
    hub.assert_clean();
}

/// The monitor configuration that redials a refusing relay quickly, until
/// the slower redial arrives (#504).
fn quick() -> serde_json::Value {
    json!({ "limits": { "retry": { "initial_ms": 200, "cap_ms": 200 } } })
}

/// AUTH-02, AUTH-03 and AUTH-04 at the Pair layer (U6, U8-9, U16, RT11):
/// while one hub monitor is linked a second remembered one is refused as
/// busy, after it authenticated, and the link stays. Cutting closes the
/// link as cut and holds the relay: both are refused as on hold, every
/// pairing is kept, and the cut item reads "Accept links". Accepting links
/// lets one in again. A stopped hub monitor's link closes as "hub monitor
/// stopped", which lets the other in, and a stopping relay closes its link
/// as "relay stopping".
#[test]
fn auth_03_busy_cut_hold_accept_and_stop_each_close_with_their_reason() {
    let mut relay = RelayHome::start();
    let (first, second) = (Package::new(), Package::new());
    pair(&first, &mut relay);
    pair(&second, &mut relay);
    let mut one = hub_monitor_with(&first, quick());
    lists(&mut one, &[&[RELAYED]]);
    relay.wait_for(LINKED);
    let two = hub_monitor_with(&second, quick());
    says(
        &second,
        "monitor",
        &ended("busy with another hub monitor"),
        2,
    );
    assert_eq!(times(&first, "monitor", "relay link ended"), 0, "linked");

    relay.press("c");
    relay.wait_for(" On hold");
    relay.wait_for(HELD);
    relay.wait_for(" Refusing every hub monitor; every pairing is kept");
    says(&first, "monitor", &ended("cut by the relay's user"), 1);
    says(&first, "monitor", &ended("on hold"), 2);
    says(&second, "monitor", &ended("on hold"), 2);
    let remembered = links_file(&relay.package, "hub-monitors.json").unwrap();
    assert_eq!(remembered["hold"], true);
    assert_eq!(remembered["hub_monitors"].as_array().unwrap().len(), 2);

    relay.press("a");
    relay.wait_for(LINKED);
    let remembered = links_file(&relay.package, "hub-monitors.json").unwrap();
    assert_eq!(remembered["hold"], false);
    let linked_first = relay.row(1).contains(&hub_fingerprint(&first));
    let (linked, waiting) = if linked_first {
        (one, (two, &second))
    } else {
        (two, (one, &first))
    };
    leave(linked);
    relay.wait_for(" ended: hub monitor stopped");
    let waiting_print = hub_fingerprint(waiting.1);
    relay.wait_for(&format!(" {waiting_print} from "));
    relay.stop();
    says(waiting.1, "monitor", &ended("relay stopping"), 1);
    leave(waiting.0);
    first.assert_clean();
    second.assert_clean();
}

/// AUTH-05 at the Pair layer (U17, ST10): disconnecting a relay closes its
/// link at once, and the relay shows "hub monitor disconnected". Across a
/// restart of the hub monitor nothing dials that relay until it is
/// reconnected, which links at once.
#[test]
fn auth_05_a_disconnected_relay_stays_disconnected_until_reconnected() {
    let hub = Package::new();
    let mut relay = RelayHome::start();
    pair(&hub, &mut relay);
    let mut monitor = hub_monitor(&hub);
    lists(&mut monitor, &[&[RELAYED]]);
    relay.wait_for(LINKED);

    disconnect(&hub, 0, true);
    says(&relay.package, "relay", "disconnected by its user", 2);
    relay.wait_for(" Listening");
    says(
        &hub,
        "monitor",
        &ended("hub monitor disconnected by its user"),
        1,
    );
    leave(monitor);
    let mut monitor = hub_monitor(&hub);
    thread::sleep(Duration::from_secs(2));
    assert_eq!(times(&relay.package, "relay", "linked to "), 2, "redialled");
    assert!(relay.screen().contains(" Listening"));

    disconnect(&hub, 0, false);
    lists(&mut monitor, &[&[RELAYED]]);
    relay.wait_for(LINKED);
    assert_eq!(times(&relay.package, "relay", "linked to "), 3);
    leave(monitor);
    relay.stop();
    hub.assert_clean();
}

/// PAIR-08 at the Pair layer (U10-12): minting while a hub monitor is
/// linked, and a pairing that fails, change nothing: the link stays. A
/// successful pairing closes the link as "replaced by a newly paired hub
/// monitor", the newly paired hub monitor links, and the displaced one,
/// still remembered, is refused as busy.
#[test]
fn pair_08_only_a_successful_pairing_replaces_the_link() {
    let mut relay = RelayHome::start();
    let (first, second) = (Package::new(), Package::new());
    pair(&first, &mut relay);
    let slow = json!({ "limits": { "retry": { "initial_ms": 5000, "cap_ms": 5000 } } });
    let mut one = hub_monitor_with(&first, slow);
    lists(&mut one, &[&[RELAYED]]);
    relay.wait_for(LINKED);

    let pin = relay.mint().replace('-', "");
    let last = (pin.as_bytes()[7] - b'0' + 1) % 10;
    let wrong = format!("{}{last}\n", &pin[..7]);
    let failed = pair_piped(&second, &relay.listen().to_string(), &wrong, &[]);
    assert_eq!(failed.status.code(), Some(125), "{failed:?}");
    relay.wait_for(LINKED);
    assert_eq!(times(&first, "monitor", "relay link ended"), 0);

    pair(&second, &mut relay);
    says(
        &first,
        "monitor",
        &ended("replaced by a newly paired hub monitor"),
        1,
    );
    let mut two = hub_monitor(&second);
    lists(&mut two, &[&[RELAYED]]);
    relay.wait_for(&format!(" {} from ", hub_fingerprint(&second)));
    says(
        &first,
        "monitor",
        &ended("busy with another hub monitor"),
        1,
    );
    let remembered = links_file(&relay.package, "hub-monitors.json").unwrap();
    assert_eq!(remembered["hub_monitors"].as_array().unwrap().len(), 2);

    leave(two);
    leave(one);
    relay.stop();
    first.assert_clean();
    second.assert_clean();
}
