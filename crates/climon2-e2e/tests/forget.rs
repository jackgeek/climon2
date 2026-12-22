//! #507 (spec #488): the Pair layer of STO-03, STO-04 and SEC-09, and
//! pairing again with only a PIN (PAIR-09, CM13). Packaged hub monitors
//! link to a packaged relay over loopback, with real session daemons
//! behind it. The relay's user forgets a hub monitor from the relay's
//! forget box; a hub monitor's user forgets a relay with `c2 monitor
//! forget` and pairs again with `c2 monitor pair <relay>`. Expectations come
//! from the storage resolution (#407, items 8 and 9), the command surface
//! resolution (#478, items 8, 13 and 16-18), the relay interface resolution
//! (#408, item 12) and the Close page.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use serde_json::{Value, json};
use support::{
    Package,
    pair::{
        RelayHome, StillLinks, fingerprint, forget, host_name, hub_monitor, hub_monitor_in, leave,
        links_file, lists, pair, pair_piped, rename, says, times,
    },
};

/// The kept session every relay home starts with.
const RELAYED: &str = "/bin/bash -c until";
const LINKED: &str = " p Pair  c Cut the link  f Forget  s Stop";
/// How the hub monitor's log says a relay forgot it.
const NOT_PAIRED: &str = "why=\"the relay no longer remembers this monitor\"";
/// How many lines of the hub monitor's log one dial answered "not paired"
/// gives: how its link ended, logged as the dial ends, and that the relay
/// is not dialled again, logged once the record is marked. A scenario that
/// reads the mark waits for both.
const ONE_DIAL: usize = 2;

/// The one relay `hub` remembers.
fn record(hub: &Package) -> Value {
    let relays = links_file(hub, "relays.json").expect("relays.json");
    let [relay] = relays["relays"]
        .as_array()
        .unwrap()
        .clone()
        .try_into()
        .unwrap();
    relay
}

/// The hub monitors `relay` remembers.
fn hub_monitors(relay: &RelayHome) -> Vec<Value> {
    let file = links_file(&relay.package, "hub-monitors.json").expect("hub-monitors.json");
    file["hub_monitors"].as_array().unwrap().clone()
}

/// The key fingerprint of `hub`'s key for the one relay it remembers.
fn hub_fingerprint(hub: &Package) -> String {
    fingerprint(record(hub)["public_key"].as_str().unwrap())
}

/// How many links the relay has recorded.
fn linked_count(relay: &RelayHome) -> usize {
    times(&relay.package, "relay", "linked to ")
}

/// STO-03 (ST8, W11) and PAIR-09 (CM13): the relay's user forgets the
/// linked hub monitor. Its link closes at once with "not paired", and the
/// relay drops it from its store. The hub monitor stops redialling, across
/// a restart, and keeps its record, marked as needing a new pairing.
/// `c2 monitor pair <name>` then pairs again with only a PIN, keeping the
/// user's name and the address, and the running monitor links with the
/// new key.
#[test]
fn sto_03_a_forgotten_hub_monitor_stops_redialling_and_pairs_again_with_a_pin() {
    let hub = Package::new();
    let links = StillLinks::new(&hub);
    let mut relay = links.relay();
    pair(&hub, &mut relay);
    rename(&hub, &["yak"]);
    let before = record(&hub);
    let mut monitor = hub_monitor_in(&hub, json!({}), &links.monitor());
    lists(&mut monitor, &[&["yak", RELAYED]]);
    relay.wait_for(LINKED);

    relay.forget(&hub_fingerprint(&hub)[..9]);
    says(&hub, "monitor", NOT_PAIRED, ONE_DIAL);
    relay.wait_for(" Listening");
    let forgot = format!("forgot {} {}", host_name(), hub_fingerprint(&hub));
    says(&relay.package, "relay", &forgot, 1);
    assert!(hub_monitors(&relay).is_empty());
    let kept = record(&hub);
    assert_eq!(kept["forgotten_by_relay"], true);
    for field in ["name", "address", "public_key", "private_key", "paired_at"] {
        assert_eq!(kept[field], before[field], "{field}");
    }
    let linked = linked_count(&relay);
    // Against an archive, the release-timing suite holds 2 s here (#1820).
    climon2_test_term::release_timing::hold("sto-03 quiet");
    links.record_waits(&hub);
    leave(monitor);
    let mut monitor = hub_monitor_in(&hub, json!({}), &links.monitor());
    // Against an archive, the release-timing suite holds 2 s here (#1820).
    climon2_test_term::release_timing::hold("sto-03 quiet");
    links.record_waits(&hub);
    assert_eq!(times(&hub, "monitor", NOT_PAIRED), ONE_DIAL, "redialled");
    assert_eq!(linked_count(&relay), linked);

    let pin = relay.mint();
    let again = pair_piped(&hub, "yak", &format!("{pin}\n"), &[]);
    assert_eq!(again.status.code(), Some(0), "{again:?}");
    let reported = String::from_utf8(again.stdout).unwrap();
    assert!(
        reported.starts_with("paired with yak (key fingerprint "),
        "{reported}"
    );
    let paired = record(&hub);
    assert_eq!(paired["name"], "yak");
    assert_eq!(paired["address"], before["address"]);
    assert_eq!(paired["forgotten_by_relay"], false);
    assert_ne!(
        paired["public_key"], before["public_key"],
        "a fresh keypair"
    );
    relay.wait_for(LINKED);
    lists(&mut monitor, &[&["yak", RELAYED]]);
    assert_eq!(hub_monitors(&relay).len(), 1);
    leave(monitor);
    relay.stop();
    hub.assert_clean();
}

/// STO-03 (ST8, W11): a hub monitor forgotten while it was offline gets
/// "not paired" on its next dial, stops redialling and keeps its record,
/// marked as needing a new pairing. Nothing links.
#[test]
fn sto_03_a_hub_monitor_forgotten_offline_learns_it_on_its_next_dial() {
    let hub = Package::new();
    let links = StillLinks::new(&hub);
    let mut relay = links.relay();
    pair(&hub, &mut relay);
    relay.forget(&hub_fingerprint(&hub)[..9]);
    assert!(hub_monitors(&relay).is_empty());
    let linked = linked_count(&relay);
    let monitor = hub_monitor_in(&hub, json!({}), &links.monitor());
    says(&hub, "monitor", NOT_PAIRED, ONE_DIAL);
    assert_eq!(record(&hub)["forgotten_by_relay"], true);
    // Against an archive, the release-timing suite holds 2 s here (#1820).
    climon2_test_term::release_timing::hold("sto-03 offline quiet");
    links.record_waits(&hub);
    assert_eq!(times(&hub, "monitor", NOT_PAIRED), ONE_DIAL, "redialled");
    assert_eq!(linked_count(&relay), linked);
    assert!(relay.screen().contains(" Listening"));
    leave(monitor);
    relay.stop();
    hub.assert_clean();
}

/// STO-04 (ST9, CM16-18): `c2 monitor forget` deletes the record of a
/// linked relay, with its keypair, asks nothing and prints nothing. The
/// running monitor closes the link with "forgotten by the hub monitor", and
/// the relay drops its entry.
#[test]
fn sto_04_forgetting_a_linked_relay_closes_its_link_and_the_relay_drops_it() {
    let hub = Package::new();
    let mut relay = RelayHome::start();
    pair(&hub, &mut relay);
    rename(&hub, &["yak"]);
    let print = hub_fingerprint(&hub);
    let mut monitor = hub_monitor(&hub);
    lists(&mut monitor, &[&["yak", RELAYED]]);
    relay.wait_for(LINKED);

    let forgot = forget(&hub, "yak");
    assert_eq!(forgot.status.code(), Some(0), "{forgot:?}");
    assert!(
        forgot.stdout.is_empty() && forgot.stderr.is_empty(),
        "{forgot:?}"
    );
    let relays = links_file(&hub, "relays.json").unwrap();
    assert_eq!(relays["relays"], Value::Array(Vec::new()));
    says(
        &relay.package,
        "relay",
        "ended: forgotten by the hub monitor",
        1,
    );
    let deleted = format!("{print} forgot this relay; its pairing is deleted");
    says(&relay.package, "relay", &deleted, 1);
    assert!(hub_monitors(&relay).is_empty());
    says(&hub, "monitor", "why=\"forgotten\"", 1);
    relay.wait_for(" Listening");
    leave(monitor);
    relay.stop();
    hub.assert_clean();
}

/// STO-04 (ST9, P18, CM16): a relay forgotten by command while it is
/// unreachable, and one forgotten with no monitor running, keep a stale
/// entry that links nothing; nothing dials them again.
#[test]
fn sto_04_a_relay_forgotten_while_unreachable_keeps_a_stale_entry() {
    let hub = Package::new();
    let links = StillLinks::new(&hub);
    let mut relay = links.relay();
    pair(&hub, &mut relay);
    let mut monitor = hub_monitor_in(&hub, json!({}), &links.monitor());
    relay.wait_for(LINKED);
    let linked = linked_count(&relay);
    relay.restart(|_| {
        let forgot = forget(&hub, &relay_print_prefix(&hub));
        assert_eq!(forgot.status.code(), Some(0), "{forgot:?}");
    });
    // Against an archive, the release-timing suite holds 2 s here (#1820).
    climon2_test_term::release_timing::hold("sto-04 unreachable quiet");
    // The monitor's links' clock stands still, so its redial wait after
    // the loss never runs out on its own. Once the monitor no longer lists
    // the relay's session it has dropped the relay and told its link's
    // thread to end, which then dials nothing.
    lists(&mut monitor, &[]);
    assert_eq!(
        linked_count(&relay),
        linked,
        "a forgotten relay was dialled"
    );
    assert_eq!(hub_monitors(&relay).len(), 1, "a stale entry stays");
    leave(monitor);
    assert_eq!(
        linked_count(&relay),
        linked,
        "a forgotten relay was dialled"
    );

    let other = Package::new();
    pair(&other, &mut relay);
    let forgot = forget(&other, &host_name());
    assert_eq!(forgot.status.code(), Some(0), "{forgot:?}");
    // A monitor reads its store before it draws, so this one holds no link
    // to the forgotten relay and has nothing to dial.
    let monitor = hub_monitor_in(&other, json!({}), &links.monitor());
    // Against an archive, the release-timing suite holds 2 s here (#1820).
    climon2_test_term::release_timing::hold("sto-04 other quiet");
    assert_eq!(
        linked_count(&relay),
        linked + 1,
        "only its pairing's first link"
    );
    assert_eq!(hub_monitors(&relay).len(), 2, "both stale entries stay");
    leave(monitor);
    assert_eq!(
        linked_count(&relay),
        linked + 1,
        "only its pairing's first link"
    );
    relay.stop();
    hub.assert_clean();
    other.assert_clean();
}

/// The start of the key fingerprint of the relay `hub` remembers, as the
/// user types it to name it.
fn relay_print_prefix(hub: &Package) -> String {
    let print = fingerprint(record(hub)["relay_public_key"].as_str().unwrap());
    print[..9].to_uppercase()
}

/// SEC-09 (T8, T10-11): a thief pairs with a stolen invitation before its
/// owner does. The first pairing uses the invitation up, and the relay
/// shows who paired, by name and key fingerprint; the owner's attempt then
/// fails. Once the relay's user forgets the thief, its key gets only "not
/// paired" and links nothing.
#[test]
fn sec_09_a_stolen_invitation_pairs_once_and_a_forgotten_thief_links_nothing() {
    let (thief, owner) = (Package::new(), Package::new());
    let links = StillLinks::new(&thief);
    let mut relay = links.relay();
    let pin = relay.mint();
    let address = relay.listen().to_string();
    let stolen = pair_piped(&thief, &address, &format!("{pin}\n"), &[]);
    assert_eq!(stolen.status.code(), Some(0), "{stolen:?}");
    let print = hub_fingerprint(&thief);
    let shown = format!("paired with {} {print}", host_name());
    says(&relay.package, "relay", &shown, 1);
    let refused = pair_piped(&owner, &address, &format!("{pin}\n"), &[]);
    assert_eq!(refused.status.code(), Some(125), "{refused:?}");
    let reason = String::from_utf8(refused.stderr).unwrap();
    assert!(reason.contains("has no link invitation open"), "{reason}");
    assert!(links_file(&owner, "relays.json").is_none());

    relay.forget(&print[..9]);
    let linked = linked_count(&relay);
    let monitor = hub_monitor_in(&thief, json!({}), &links.monitor());
    says(&thief, "monitor", NOT_PAIRED, ONE_DIAL);
    // Against an archive, the release-timing suite holds 2 s here (#1820).
    climon2_test_term::release_timing::hold("sec-09 quiet");
    links.record_waits(&thief);
    assert_eq!(linked_count(&relay), linked, "the forgotten key linked");
    assert!(hub_monitors(&relay).is_empty());
    leave(monitor);
    relay.stop();
    thief.assert_clean();
    owner.assert_clean();
}
