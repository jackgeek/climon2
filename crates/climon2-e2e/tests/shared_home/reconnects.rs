//! STO-05 as amended on 2026-12-08, at the Pair layer (#790; resolution
//! #776): a reconnect reaches every running monitor of a home through the
//! store alone, and an address edit abandons a dial under way but no link.
//! In a test build the monitors' links run on a clock that stands still,
//! so a monitor waiting to redial dials only when the store says so, and a
//! dial nobody answers never gives up. Against a release archive time is
//! real: there the scenarios show only that each effect comes.
use super::{
    ESCAPE, LINKED, RELAYED, Silent, Still, c2, dialog_says, left, linked_with, start_in, why,
};
use crate::support::{
    TIMEOUT,
    library::archive,
    pair::{RelayHome, framed_monitor_in, leave, links_file, says},
};
use climon2_test_term::Terminal;
use serde_json::json;

/// What the links dialog offers for a relay whose link is down.
const DOWN: &str = "P Pair  D Disconnect  R Reconnect";
/// What it offers for a linked relay.
const UP: &str = "P Pair  D Disconnect";

/// The reconnects counter of the one relay `hub` remembers.
fn reconnects(hub: &crate::support::Package) -> u64 {
    let relays = links_file(hub, "relays.json").unwrap();
    relays["relays"][0]["reconnects"].as_u64().unwrap()
}

/// Presses Reconnect in `monitor`'s links dialog, once it offers it.
fn press_reconnect(monitor: &mut Terminal) {
    monitor.send("\x1b\x1b[I\x1dl").unwrap();
    let offered = |screen: &str| screen.contains("╭─ links ") && screen.contains(DOWN);
    if monitor.wait_for_screen(TIMEOUT, offered).is_err() {
        panic!("Reconnect never offered:\n{}", monitor.screen());
    }
    monitor.send("r").unwrap();
    monitor.send(ESCAPE).unwrap();
    let closed = |screen: &str| !screen.contains("╭─ links ");
    if monitor.wait_for_screen(TIMEOUT, closed).is_err() {
        panic!("the dialog stayed:\n{}", monitor.screen());
    }
}

/// STO-05 as amended (#776, items 1, 5 and 6): two monitors of one home
/// wait to redial a relay that restarted. `c2 monitor reconnect` has both
/// dial at once, and after a second restart so does Reconnect in the
/// first monitor's links dialog, which the second learns of from the
/// store alone. Each reconnect raises the record's counter.
#[test]
fn sto_05_a_reconnect_has_every_waiting_monitor_dial_at_once() {
    let still = Still::new();
    let mut relay = RelayHome::start();
    let hub = linked_with(&mut relay);
    let listed: [&[&str]; 1] = [&["yak", RELAYED]];
    let (mut first, _) = start_in(&hub, &listed, &still.hook());
    let (mut second, _) = start_in(&hub, &listed, &still.hook());
    relay.wait_for(LINKED);
    // The pairing's check link, then each monitor's own.
    says(&relay.package, "relay", "relay link up", 3);

    relay.restart(|_| ());
    says(&hub, "monitor", &why("relay stopping"), 2);
    if !archive() {
        for monitor in [&mut first, &mut second] {
            dialog_says(monitor, "yak", "Link lost", DOWN);
        }
    }
    c2(&hub, &["monitor", "reconnect", "yak"]);
    says(&relay.package, "relay", "relay link up", 5);
    relay.wait_for(LINKED);
    assert_eq!(reconnects(&hub), 1);

    relay.restart(|_| ());
    says(&hub, "monitor", &why("relay stopping"), 4);
    if !archive() {
        // Against an archive the monitors may have linked again already,
        // and the dialog offers no Reconnect.
        press_reconnect(&mut first);
        assert_eq!(reconnects(&hub), 2);
    }
    says(&relay.package, "relay", "relay link up", 7);
    relay.wait_for(LINKED);
    for monitor in [&mut first, &mut second] {
        dialog_says(monitor, "yak", "Linked", UP);
    }
    leave(first);
    leave(second);
    relay.stop();
    hub.assert_clean();
}

/// STO-05 as amended (#776, item 7): a monitor dialling an address that
/// does not answer abandons the dial when the address is edited, and
/// links with the new one. Once linked, an edit of its address leaves the
/// link up, and the new address is not dialled.
#[test]
fn sto_05_an_address_edit_abandons_a_dial_under_way_but_no_link() {
    let still = Still::new();
    let mut relay = RelayHome::start();
    let hub = linked_with(&mut relay);
    let silent = Silent::listening();
    let silent_address = silent.address();
    c2(
        &hub,
        &["monitor", "edit", "yak", "--address", &silent_address],
    );
    let mut monitor = framed_monitor_in(&hub, json!({}), &still.hook());

    let dial = silent.dialled();
    let address = relay.listen().to_string();
    c2(&hub, &["monitor", "edit", "yak", "--address", &address]);
    left(dial);
    relay.wait_for(LINKED);
    // The pairing's check link, then the monitor's.
    says(&relay.package, "relay", "relay link up", 2);
    dialog_says(&mut monitor, "yak", "Linked", UP);

    c2(
        &hub,
        &["monitor", "edit", "yak", "--address", &silent_address],
    );
    monitor.send("\x1b\x1b[I\x1dl").unwrap();
    let followed = |screen: &str| screen.contains("Linked") && screen.contains(&silent_address);
    if monitor.wait_for_screen(TIMEOUT, followed).is_err() {
        panic!("the edit was never followed:\n{}", monitor.screen());
    }
    monitor.send(ESCAPE).unwrap();
    assert!(!silent.dialled_again(), "a linked monitor dialled");
    assert!(
        relay.row(0).starts_with(" Linked with "),
        "{}",
        relay.row(0)
    );
    says(&relay.package, "relay", "relay link up", 2);
    leave(monitor);
    relay.stop();
    hub.assert_clean();
}
