//! #506 (spec #488): the Pair layer of AUTH-01 to AUTH-06 and of PAIR-08.
//! Packaged hub monitors link to a packaged relay over loopback, with real
//! session daemons behind it. The relay's user cuts the link and accepts
//! links again with its dashboard's keys, `c` and `a` (#510); a hub
//! monitor's user disconnects and
//! reconnects a relay through the store, as the links dialog and the
//! link commands will (#512, #513). Expectations come from the authority
//! resolution (#197), the storage resolution (#407, items 10 and 15), the
//! relay interface resolution (#408) and the Close page.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_test_term::{Terminal, give_up};
use serde_json::json;
use support::{
    Package,
    pair::{
        RelayHome, StillLinks, disconnect, fingerprint, host_name, hub_monitor, hub_monitor_in,
        kept, leave, links_file, lists, pair, pair_piped, rename, says, times,
    },
};

/// The kept session every relay home starts with.
const RELAYED: &str = "/bin/bash -c until";
const LINKED: &str = " p Pair  c Cut the link  f Forget  s Stop";
const HELD: &str = " p Pair  a Accept links  f Forget  s Stop";

/// The key fingerprint of the hub monitor's key for its first pairing.
fn hub_fingerprint(hub: &Package) -> String {
    let relays = links_file(hub, "relays.json").unwrap();
    fingerprint(relays["relays"][0]["public_key"].as_str().unwrap())
}

/// Takes control of the session `monitor` shows, with the take-control
/// key whenever it shows it is not controlling.
fn take_control(monitor: &mut Terminal) {
    give_up::retrying("control taken", |again| {
        let screen = monitor.screen();
        if again && screen.contains("Not controlling") {
            monitor.send("t").unwrap();
        }
        screen.contains("Controlling").then_some(())
    });
}

/// Waits until the hub monitor's initial selection (#266) has taken
/// control of one of the relay's sessions: with no local session, the
/// first remote row to become eligible is selected and acquired, which
/// one depending on which status arrives first. Returns whether it took
/// the session running `printf`. The top row cuts a long command short, so
/// a session is told by how its command starts: the relay home's own
/// command is cut before its loop body (#831).
fn initially_controls_printf(monitor: &mut Terminal) -> bool {
    let printf = std::cell::Cell::new(false);
    let controlled = |screen: &str| {
        let top = screen.lines().next().unwrap_or_default();
        printf.set(top.contains("do printf 'SECRET"));
        support::names(top, "/bin/bash -c") && top.contains("   Controlling")
    };
    if monitor.wait_for_screen(controlled).is_err() {
        panic!("no initial selection:\n{}", monitor.screen());
    }
    printf.get()
}

/// AUTH-01 and AUTH-06 at the Pair layer (U4, U13-15): with nobody at the
/// relay's terminal, a remembered hub monitor links. The relay shows its
/// name, its key fingerprint, its source address marked unauthenticated,
/// how long it has been linked and its release (REV-05), and the sessions
/// it serves, marking those open and the one it controls, by session ID
/// and program and never their content (RLY-04). A timestamped event line
/// records the link; nothing rings. The hub monitor's initial selection
/// takes control of one session, whichever it finds eligible first; the
/// test then takes control of the secret one.
#[test]
fn auth_01_a_remembered_hub_monitor_links_with_no_prompt_and_is_shown() {
    let hub = Package::new();
    let mut relay = RelayHome::start();
    let secret = kept(
        &relay.package,
        &[
            "/bin/bash",
            "-c",
            "while [ ! -e ~/finish ]; do printf 'SECRET%s\\n' CONTENT; sleep 0.5; done",
        ],
    );
    pair(&hub, &mut relay);
    rename(&hub, &["yak"]);
    let mut monitor = hub_monitor(&hub);
    // The list cuts a long command, so the rows are told by its start.
    lists(&mut monitor, &[&["yak", "-c until"], &["yak", "-c while"]]);
    relay.wait_for(&format!(" Linked with {}", host_name()));
    relay.wait_for(LINKED);
    let detail = relay.row(1);
    let print = hub_fingerprint(&hub);
    assert!(
        detail.starts_with(&format!(" {print} from 127.0.0.1:")),
        "{detail}"
    );
    assert!(detail.contains(" (unauthenticated) · linked "), "{detail}");
    assert!(
        detail.ends_with(&format!(" · climon2 {}", env!("CARGO_PKG_VERSION"))),
        "the hub monitor's release (REV-05): {detail}"
    );
    let printf_first = initially_controls_printf(&mut monitor);
    relay.wait_for("│2 served · ◇ 1 open · ◆ 1 controlled");
    let (taken, open) = if printf_first {
        (secret.clone(), relay.session().to_owned())
    } else {
        (relay.session().to_owned(), secret.clone())
    };
    relay.wait_for(&format!("│◆ {taken} /bin/bash"));
    relay.wait_for(&format!("│◇ {open} /bin/bash"));
    relay.wait_for(&format!(
        " linked to {} {print} from 127.0.0.1:",
        host_name()
    ));

    monitor.send("\x1b\x1b[I\x07").unwrap();
    support::drawer::wait_open(&mut monitor);
    monitor.send("printf").unwrap();
    lists(&mut monitor, &[&["-c while"]]);
    monitor.send("\r").unwrap();
    // Only once the top row names the chosen session does T take
    // control of it, not of the one selected before.
    let chosen = |screen: &str| {
        let top = screen.lines().next().unwrap_or_default();
        top.contains("printf 'SECRET") && top.contains("ontrolling")
    };
    monitor.wait_for_screen(chosen).unwrap();
    take_control(&mut monitor);
    monitor.wait_for_text("SECRETCONTENT").unwrap();
    relay.wait_for(&format!("│◆ {secret} /bin/bash"));
    // The other session is open and not controlled: one selected before was
    // yielded as the monitor switched away (ADR 0019).
    let other = relay.session().to_owned();
    relay.wait_for(&format!("│◇ {other} /bin/bash"));
    relay.wait_for("│2 served · ◇ 1 open · ◆ 1 controlled");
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

/// Leaves `monitor`, `hub`'s monitor, and starts it again: a starting
/// monitor dials every relay it was not told to disconnect at once (K13),
/// so this is how a scenario has a hub monitor redial a refusing relay now,
/// in a test build and in a release archive alike. The 60-second redial
/// itself is #504's to prove, on the test build's clock hook and at the
/// Contract layer.
fn again(hub: &Package, monitor: Terminal) -> Terminal {
    leave(monitor);
    hub_monitor(hub)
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
    let mut one = hub_monitor(&first);
    lists(&mut one, &[&[RELAYED]]);
    relay.wait_for(LINKED);
    let two = hub_monitor(&second);
    says(&second, "monitor", &why("busy"), 1);
    assert_eq!(times(&first, "monitor", "relay link ended"), 0, "linked");

    relay.press("c");
    relay.wait_for(" On hold");
    relay.wait_for(HELD);
    relay.wait_for(" · refusing every hub monitor · every pairing is kept");
    says(&first, "monitor", &why("cut"), 1);
    let (one, two) = (again(&first, one), again(&second, two));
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
    let (one, two) = (again(&first, one), again(&second, two));
    relay.wait_for(LINKED);
    let linked_first = relay.row(1).contains(&hub_fingerprint(&first));
    let (linked, waiting, before) = if linked_first {
        (one, (two, &second), busy[1])
    } else {
        (two, (one, &first), busy[0])
    };
    says(waiting.1, "monitor", &why("busy"), before + 1);
    leave(linked);
    relay.wait_for(" ended: hub monitor stopped");
    let waiting = (again(waiting.1, waiting.0), waiting.1);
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
    let links = StillLinks::new(&hub);
    let mut relay = links.relay();
    pair(&hub, &mut relay);
    let mut monitor = hub_monitor_in(&hub, json!({}), &links.monitor());
    lists(&mut monitor, &[&[RELAYED]]);
    relay.wait_for(LINKED);

    disconnect(&hub, 0, true);
    says(&relay.package, "relay", "disconnected by its user", 2);
    relay.wait_for(" Listening");
    says(&hub, "monitor", &why("disconnected"), 1);
    leave(monitor);
    let mut monitor = hub_monitor_in(&hub, json!({}), &links.monitor());
    // Against an archive, the release-timing suite holds 2 s here (#1820).
    climon2_test_term::release_timing::hold("auth-05 quiet");
    links.record_waits(&hub);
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
    let mut one = hub_monitor(&first);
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
    let one = again(&first, one);
    // Its pairing command's own first link has come and gone, but the new
    // hub monitor's monitor has not linked yet, so the relay is still
    // reserved for it (owner decision on #506).
    says(&first, "monitor", "relay link refused", 1);
    says(&first, "monitor", &why("replaced"), 2);
    let mut two = hub_monitor(&second);
    lists(&mut two, &[&[RELAYED]]);
    relay.wait_for(&format!(" {} from ", hub_fingerprint(&second)));
    let one = again(&first, one);
    says(&first, "monitor", &why("busy"), 1);
    let remembered = links_file(&relay.package, "hub-monitors.json").unwrap();
    assert_eq!(remembered["hub_monitors"].as_array().unwrap().len(), 2);

    leave(two);
    leave(one);
    relay.stop();
    first.assert_clean();
    second.assert_clean();
}
