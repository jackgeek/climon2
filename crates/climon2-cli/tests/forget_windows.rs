//! The Pair layer of STO-03, STO-04 and SEC-09 on Windows, and pairing
//! again with only a PIN (PAIR-09, CM13) (#550; spec #488). Packaged hub
//! monitors link to a packaged relay over loopback, with real session
//! daemons behind it, under the Windows Terminal model. The relay's user
//! forgets a hub monitor from the relay's forget box; a hub monitor's user
//! forgets a relay with `c2 monitor forget` and pairs again with
//! `c2 monitor pair <relay>`. Expectations are the Unix suite's
//! (`climon2-e2e`'s `forget`).
//!
//! cargo runs tests in a job that refuses breakaway, and so does the CI
//! runner, so each test runs again outside every job
//! (`climon2_test_term::rerun_outside`).
#![cfg(windows)]
// Each test binary uses part of it.
#[allow(dead_code)]
mod support;

use climon2_test_term::{HostModel, Terminal};
use serde_json::Value;
use support::{
    drawer,
    hub::{Hub, LINKS, boxed, dialog_shown, escape, lists},
    pair::{RELAYED, RelayHome, fingerprint, host_name, links_file, outside, says, times},
};

climon2_test_term::outside_relay!();

const MODEL: HostModel = HostModel::WindowsTerminal;
const LINKED: &str = " p Pair  c Cut the link  f Forget  s Stop";
/// How the hub monitor's log says a relay forgot it.
const NOT_PAIRED: &str = "why=\"the relay no longer remembers this monitor\"";
/// How many lines of the hub monitor's log one dial answered "not paired"
/// gives: how its link ended, and that the relay is not dialled again.
const ONE_DIAL: usize = 2;
/// The state the links dialog shows a relay that forgot its hub monitor
/// in: it is not dialled until paired again.
const PAIR_AGAIN: Option<&str> = Some("Pair again");

/// A hub, or `None` where `pwsh` is missing locally.
fn hub() -> Option<Hub> {
    Hub::new(serde_json::json!({}))
}

/// Pairs `hub` with `relay`, as `c2 monitor pair` does.
fn pair(hub: &Hub, relay: &mut RelayHome) {
    let pin = relay.mint();
    hub.pair(&relay.listen().to_string(), &pin);
}

/// The one relay `hub` remembers.
fn record(hub: &Hub) -> Value {
    let relays = links_file(&hub.home, "relays.json").expect("relays.json");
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
    let file = links_file(&relay.home, "hub-monitors.json").expect("hub-monitors.json");
    file["hub_monitors"].as_array().unwrap().clone()
}

/// The key fingerprint of `hub`'s key for the one relay it remembers.
fn hub_fingerprint(hub: &Hub) -> String {
    fingerprint(record(hub)["public_key"].as_str().unwrap())
}

/// Waits until `monitor`'s links dialog, opened here and closed again,
/// lists the relay `name` in `state`, or lists no relay `name` when
/// `state` is `None`: the monitor has read the record that says it is not
/// to dial that relay, and dials no relay it shows so, or no longer
/// remembers. `monitor` is framed ([`Hub::framed`]): only then has its
/// dialog the box this reads.
fn not_dialled(monitor: &mut Terminal, name: &str, state: Option<&str>) {
    if drawer::any(&monitor.screen()) {
        escape(monitor);
        drawer::wait_closed(monitor);
    }
    monitor.send("\x1dl").unwrap();
    // The dialog's name column is 20 cells wide.
    let named: String = name.chars().take(19).collect();
    let shown = |screen: &str| {
        let Some(lines) = boxed(screen, LINKS) else {
            return false;
        };
        let mut rows = lines.iter().filter(|line| line.starts_with(&named));
        match state {
            Some(state) => rows.any(|line| line.contains(state)),
            None => rows.next().is_none(),
        }
    };
    if monitor.wait_for_screen(shown).is_err() {
        panic!("{name} never shown as {state:?}:\n{}", monitor.screen());
    }
    escape(monitor);
    if monitor
        .wait_for_screen(|screen| !dialog_shown(screen))
        .is_err()
    {
        panic!("the dialog stayed:\n{}", monitor.screen());
    }
}

/// How many links the relay has recorded.
fn links(relay: &RelayHome) -> usize {
    times(&relay.home, "relay", "linked to ")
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
    outside(|| {
        let Some(mut relay) = RelayHome::start(MODEL) else {
            return;
        };
        let hub = hub().unwrap();
        pair(&hub, &mut relay);
        hub.ran(&["monitor", "edit", &host_name(), "--name", "yak"]);
        let before = record(&hub);
        let mut monitor = hub.framed(MODEL);
        lists(&mut monitor, &[&["yak", RELAYED]]);
        relay.wait_for(LINKED);

        relay.forget(&hub_fingerprint(&hub)[..9]);
        says(&hub.home, "monitor", NOT_PAIRED, ONE_DIAL);
        relay.wait_for(" Listening");
        let forgot = format!("forgot {} {}", host_name(), hub_fingerprint(&hub));
        says(&relay.home, "relay", &forgot, 1);
        assert!(hub_monitors(&relay).is_empty());
        let kept = record(&hub);
        assert_eq!(kept["forgotten_by_relay"], true);
        for field in ["name", "address", "public_key", "private_key", "paired_at"] {
            assert_eq!(kept[field], before[field], "{field}");
        }
        let linked = links(&relay);
        not_dialled(&mut monitor, "yak", PAIR_AGAIN);
        hub.leave(monitor);
        let mut monitor = hub.framed(MODEL);
        not_dialled(&mut monitor, "yak", PAIR_AGAIN);
        assert_eq!(
            times(&hub.home, "monitor", NOT_PAIRED),
            ONE_DIAL,
            "redialled"
        );
        assert_eq!(links(&relay), linked);

        let pin = relay.mint();
        let again = hub.c2(&["monitor", "pair", "yak"], &format!("{pin}\n"));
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
        hub.leave(monitor);
        relay.stop();
    });
}

/// STO-03 (ST8, W11): a hub monitor forgotten while it was offline gets
/// "not paired" on its next dial, stops redialling and keeps its record,
/// marked as needing a new pairing. Nothing links.
#[test]
fn sto_03_a_hub_monitor_forgotten_offline_learns_it_on_its_next_dial() {
    outside(|| {
        let Some(mut relay) = RelayHome::start(MODEL) else {
            return;
        };
        let hub = hub().unwrap();
        pair(&hub, &mut relay);
        relay.forget(&hub_fingerprint(&hub)[..9]);
        assert!(hub_monitors(&relay).is_empty());
        let linked = links(&relay);
        let mut monitor = hub.framed(MODEL);
        says(&hub.home, "monitor", NOT_PAIRED, ONE_DIAL);
        assert_eq!(record(&hub)["forgotten_by_relay"], true);
        not_dialled(&mut monitor, &host_name(), PAIR_AGAIN);
        assert_eq!(
            times(&hub.home, "monitor", NOT_PAIRED),
            ONE_DIAL,
            "redialled"
        );
        assert_eq!(links(&relay), linked);
        assert!(relay.screen().contains(" Listening"));
        hub.leave(monitor);
        relay.stop();
    });
}

/// STO-04 (ST9, CM16-18): `c2 monitor forget` deletes the record of a
/// linked relay, with its keypair, asks nothing and prints nothing. The
/// running monitor closes the link with "forgotten by the hub monitor", and
/// the relay drops its entry.
#[test]
fn sto_04_forgetting_a_linked_relay_closes_its_link_and_the_relay_drops_it() {
    outside(|| {
        let Some(mut relay) = RelayHome::start(MODEL) else {
            return;
        };
        let hub = hub().unwrap();
        pair(&hub, &mut relay);
        hub.ran(&["monitor", "edit", &host_name(), "--name", "yak"]);
        let print = hub_fingerprint(&hub);
        let mut monitor = hub.monitor(MODEL);
        lists(&mut monitor, &[&["yak", RELAYED]]);
        relay.wait_for(LINKED);

        let forgot = hub.c2(&["monitor", "forget", "yak"], "");
        assert_eq!(forgot.status.code(), Some(0), "{forgot:?}");
        assert!(
            forgot.stdout.is_empty() && forgot.stderr.is_empty(),
            "{forgot:?}"
        );
        let relays = links_file(&hub.home, "relays.json").unwrap();
        assert_eq!(relays["relays"], Value::Array(Vec::new()));
        says(
            &relay.home,
            "relay",
            "ended: forgotten by the hub monitor",
            1,
        );
        let deleted = format!("{print} forgot this relay; its pairing is deleted");
        says(&relay.home, "relay", &deleted, 1);
        assert!(hub_monitors(&relay).is_empty());
        says(&hub.home, "monitor", "why=\"forgotten\"", 1);
        relay.wait_for(" Listening");
        hub.leave(monitor);
        relay.stop();
    });
}

/// The start of the key fingerprint of the relay `hub` remembers, as the
/// user types it to name it.
fn relay_print_prefix(hub: &Hub) -> String {
    let print = fingerprint(record(hub)["relay_public_key"].as_str().unwrap());
    print[..9].to_uppercase()
}

/// STO-04 (ST9, P18, CM16): a relay forgotten by command while it is
/// unreachable, and one forgotten with no monitor running, keep a stale
/// entry that links nothing; nothing dials them again.
#[test]
fn sto_04_a_relay_forgotten_while_unreachable_keeps_a_stale_entry() {
    outside(|| {
        let Some(mut relay) = RelayHome::start(MODEL) else {
            return;
        };
        let hub = hub().unwrap();
        pair(&hub, &mut relay);
        let mut monitor = hub.framed(MODEL);
        relay.wait_for(LINKED);
        relay.restart(|| {
            let forgot = hub.c2(&["monitor", "forget", &relay_print_prefix(&hub)], "");
            assert_eq!(forgot.status.code(), Some(0), "{forgot:?}");
        });
        let linked = links(&relay);
        not_dialled(&mut monitor, &host_name(), None);
        assert_eq!(links(&relay), linked, "a forgotten relay was dialled");
        assert_eq!(hub_monitors(&relay).len(), 1, "a stale entry stays");
        hub.leave(monitor);

        let other = self::hub().unwrap();
        pair(&other, &mut relay);
        let forgot = other.c2(&["monitor", "forget", &host_name()], "");
        assert_eq!(forgot.status.code(), Some(0), "{forgot:?}");
        let mut monitor = other.framed(MODEL);
        not_dialled(&mut monitor, &host_name(), None);
        assert_eq!(links(&relay), linked + 1, "only its pairing's first link");
        assert_eq!(hub_monitors(&relay).len(), 2, "both stale entries stay");
        other.leave(monitor);
        relay.stop();
    });
}

/// SEC-09 (T8, T10-11): a thief pairs with a stolen invitation before its
/// owner does. The first pairing uses the invitation up, and the relay
/// shows who paired, by name and key fingerprint; the owner's attempt then
/// fails. Once the relay's user forgets the thief, its key gets only "not
/// paired" and links nothing.
#[test]
fn sec_09_a_stolen_invitation_pairs_once_and_a_forgotten_thief_links_nothing() {
    outside(|| {
        let Some(mut relay) = RelayHome::start(MODEL) else {
            return;
        };
        let (thief, owner) = (hub().unwrap(), hub().unwrap());
        let pin = relay.mint();
        let address = relay.listen().to_string();
        let stolen = thief.c2(&["monitor", "pair", &address], &format!("{pin}\n"));
        assert_eq!(stolen.status.code(), Some(0), "{stolen:?}");
        let print = hub_fingerprint(&thief);
        let shown = format!("paired with {} {print}", host_name());
        says(&relay.home, "relay", &shown, 1);
        relay.wait_for(&shown);
        let refused = owner.c2(&["monitor", "pair", &address], &format!("{pin}\n"));
        assert_eq!(refused.status.code(), Some(125), "{refused:?}");
        let reason = String::from_utf8(refused.stderr).unwrap();
        assert!(reason.contains("has no link invitation open"), "{reason}");
        assert!(links_file(&owner.home, "relays.json").is_none());

        relay.forget(&print[..9]);
        let linked = links(&relay);
        let mut monitor = thief.framed(MODEL);
        says(&thief.home, "monitor", NOT_PAIRED, ONE_DIAL);
        not_dialled(&mut monitor, &host_name(), PAIR_AGAIN);
        assert_eq!(links(&relay), linked, "the forgotten key linked");
        assert!(hub_monitors(&relay).is_empty());
        thief.leave(monitor);
        relay.stop();
    });
}
