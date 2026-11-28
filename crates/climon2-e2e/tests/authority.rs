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

use climon2_test_term::Terminal;
use serde_json::json;
use std::{
    fs,
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};
use support::{
    Package, TIMEOUT,
    pair::{
        RelayHome, disconnect, fingerprint, headless, host_name, hub_monitor, hub_monitor_in,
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

/// The key fingerprint of the hub monitor's key for its first pairing.
fn hub_fingerprint(hub: &Package) -> String {
    let relays = links_file(hub, "relays.json").unwrap();
    fingerprint(relays["relays"][0]["public_key"].as_str().unwrap())
}

/// Takes control of the session `monitor` shows, with the take-control
/// key whenever it shows it is not controlling.
fn take_control(monitor: &mut Terminal) {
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
    relay.wait_for(&format!(" Linked with {}", host_name()));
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

/// A hub monitor whose links run on the test build's clock hook (#504),
/// and the file that moves that clock on.
fn clocked(hub: &Package) -> (Terminal, PathBuf) {
    let hook = hub.isolation.home().join("link-clock");
    fs::write(&hook, "0").unwrap();
    let hooked = [("CLIMON2_MONITOR_LINK_CLOCK", hook.to_str().unwrap())];
    (hub_monitor_in(hub, json!({}), &hooked), hook)
}

/// Moves a waiting hub monitor's links' clock past its 60-second redial
/// against a refusing relay, so it dials again now. Only a hub monitor that
/// is not linked is moved on, so no link of its own looks silent. It is
/// moved only once its link's end, already logged, has had time to set the
/// wait: a clock moved before then sets a wait from the moved time.
fn hurry(hook: &Path) {
    thread::sleep(Duration::from_millis(500));
    let moved: u64 = fs::read_to_string(hook).unwrap().trim().parse().unwrap();
    fs::write(hook, (moved + 120_000).to_string()).unwrap();
}

/// How the monitor log says a link to a relay ended, or was refused.
fn why(reason: &str) -> String {
    format!("why=\"{reason}\"")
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
    // The relay stays reserved for the hub monitor paired last until its
    // own monitor links, so that one is the first to link (PAIR-08).
    pair(&second, &mut relay);
    pair(&first, &mut relay);
    let (mut one, one_clock) = clocked(&first);
    lists(&mut one, &[&[RELAYED]]);
    relay.wait_for(LINKED);
    let (two, two_clock) = clocked(&second);
    says(&second, "monitor", &why("busy"), 1);
    assert_eq!(times(&first, "monitor", "relay link ended"), 0, "linked");

    relay.press("c");
    relay.wait_for(" On hold");
    relay.wait_for(HELD);
    relay.wait_for(" Refusing every hub monitor; every pairing is kept");
    says(&first, "monitor", &why("cut"), 1);
    hurry(&one_clock);
    hurry(&two_clock);
    says(&first, "monitor", &why("on hold"), 1);
    says(&second, "monitor", &why("on hold"), 1);
    let remembered = links_file(&relay.package, "hub-monitors.json").unwrap();
    assert_eq!(remembered["hold"], true);
    assert_eq!(remembered["hub_monitors"].as_array().unwrap().len(), 2);

    let busy = [&first, &second].map(|hub| times(hub, "monitor", &why("busy")));
    relay.press("a");
    relay.wait_for(" accepting links");
    let remembered = links_file(&relay.package, "hub-monitors.json").unwrap();
    assert_eq!(remembered["hold"], false);
    hurry(&one_clock);
    hurry(&two_clock);
    relay.wait_for(LINKED);
    let linked_first = relay.row(1).contains(&hub_fingerprint(&first));
    let (linked, waiting, before) = if linked_first {
        (one, (two, &second, two_clock), busy[1])
    } else {
        (two, (one, &first, one_clock), busy[0])
    };
    says(waiting.1, "monitor", &why("busy"), before + 1);
    leave(linked);
    relay.wait_for(" ended: hub monitor stopped");
    hurry(&waiting.2);
    let waiting_print = hub_fingerprint(waiting.1);
    relay.wait_for(&format!(" {waiting_print} from "));
    relay.stop();
    says(waiting.1, "monitor", &why("relay stopping"), 1);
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
    says(&hub, "monitor", &why("disconnected"), 1);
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
/// monitor". Until the newly paired hub monitor's own monitor links, the
/// displaced one is refused as replaced, though the pairing command's first
/// link has come and gone; once it is linked, the displaced one, still
/// remembered, is refused as busy.
#[test]
fn pair_08_only_a_successful_pairing_replaces_the_link() {
    let mut relay = RelayHome::start();
    let (first, second) = (Package::new(), Package::new());
    pair(&first, &mut relay);
    let (mut one, one_clock) = clocked(&first);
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
    says(&first, "monitor", &why("replaced"), 1);
    hurry(&one_clock);
    // Its pairing command's own first link has come and gone, but the new
    // hub monitor's monitor has not linked yet, so the relay is still
    // reserved for it (owner decision on #506).
    says(&first, "monitor", "relay link refused", 1);
    says(&first, "monitor", &why("replaced"), 2);
    let mut two = hub_monitor(&second);
    lists(&mut two, &[&[RELAYED]]);
    relay.wait_for(&format!(" {} from ", hub_fingerprint(&second)));
    hurry(&one_clock);
    says(&first, "monitor", &why("busy"), 1);
    let remembered = links_file(&relay.package, "hub-monitors.json").unwrap();
    assert_eq!(remembered["hub_monitors"].as_array().unwrap().len(), 2);

    leave(two);
    leave(one);
    relay.stop();
    first.assert_clean();
    second.assert_clean();
}
