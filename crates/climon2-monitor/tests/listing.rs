//! #513 (CMD-04, STO-07; resolution #478, items 21-23; resolution #407,
//! item 7): `c2 monitor list` through the monitor library's own interface.
//! Each remembered relay is listed with its name, state, release, address,
//! when it last linked, key fingerprint and pairing date, and why its link
//! is down. Live state comes from `links/links-status.json`, trusted only
//! while a monitor holds the links lock, `links/monitor.lock`; otherwise
//! the state is what the store knows. The status files here are written
//! through the store's own format, as the monitor holding the links writes
//! them.

use climon2_core::{
    layout::HomeLayout,
    pairing::{self, LinkStatus, Pairings, PrivateKey, PublicKey as StoredKey, Relay},
};
use climon2_link::PublicKey;
use climon2_monitor::listing::{self, Listed};
use climon2_platform::{home_lock, key_storage::KeyStore};

fn home() -> (tempfile::TempDir, HomeLayout) {
    let directory = tempfile::tempdir().unwrap();
    let home = HomeLayout::at(directory.path()).unwrap();
    (directory, home)
}

fn relay(name: &str, key: u8) -> Relay {
    Relay {
        name: name.to_owned(),
        address: format!("10.0.0.{key}:7222"),
        relay_public_key: StoredKey::new([key; 32]),
        public_key: StoredKey::new([key ^ 0xff; 32]),
        private_key: PrivateKey::new([key ^ 0xff; 32]),
        paired_at: 1_000 + u64::from(key),
        last_linked_at: Some(2_000 + u64::from(key)),
        disconnected: false,
        forgotten_by_relay: false,
    }
}

fn store(home: &HomeLayout) -> KeyStore {
    KeyStore::open(&home.links()).unwrap()
}

fn remember(home: &HomeLayout, records: &[Relay]) {
    let mut relays = Pairings::default();
    for record in records {
        relays.insert(record.clone()).unwrap();
    }
    pairing::save_relays(&store(home), &relays).unwrap();
}

fn status(key: u8, state: &str, release: Option<&str>, why: Option<&str>) -> LinkStatus {
    LinkStatus {
        relay_public_key: StoredKey::new([key; 32]),
        state: state.to_owned(),
        release: release.map(str::to_owned),
        why: why.map(str::to_owned),
    }
}

fn print(key: u8) -> String {
    PublicKey::from_bytes([key; 32]).fingerprint()
}

/// What `list` gives for the relay `relay`, in state `state`, with
/// `version` and `why`.
fn listed(relay: &Relay, state: Option<&str>, version: Option<&str>, why: Option<&str>) -> Listed {
    let key = relay.relay_public_key.as_bytes()[0];
    Listed {
        name: relay.name.clone(),
        state: state.map(str::to_owned),
        version: version.map(str::to_owned),
        address: relay.address.clone(),
        last_linked_at: relay.last_linked_at,
        fingerprint: print(key),
        paired_at: relay.paired_at,
        why: why.map(str::to_owned),
    }
}

/// The three remembered relays every scenario lists: one connected, one
/// its user disconnected, one that forgot this hub monitor.
fn three(home: &HomeLayout) -> [Relay; 3] {
    let mut disconnected = relay("laptop", 2);
    disconnected.disconnected = true;
    let mut forgotten = relay("yak", 3);
    forgotten.forgotten_by_relay = true;
    forgotten.last_linked_at = None;
    let relays = [relay("buildbox", 1), disconnected, forgotten];
    remember(home, &relays);
    relays
}

/// CM23 (CMD-04): with no monitor holding the links, each relay is listed
/// as the store knows it: `Disconnected` and `Pair again` with why, and `-`
/// for the state and release of a connected one.
#[test]
fn cmd_04_with_no_monitor_the_store_gives_what_it_knows() {
    let (_directory, home) = home();
    let [buildbox, laptop, yak] = three(&home);
    assert_eq!(
        listing::list(&home).unwrap(),
        [
            listed(&buildbox, None, None, None),
            listed(&laptop, Some("Disconnected"), None, Some("disconnected")),
            listed(
                &yak,
                Some("Pair again"),
                None,
                Some("the relay no longer remembers this monitor")
            ),
        ]
    );
}

/// CM23 (CMD-04): a status file left behind by a monitor that no longer
/// holds the links is not trusted.
#[test]
fn cmd_04_a_stale_status_file_is_not_trusted() {
    let (_directory, home) = home();
    let [buildbox, ..] = three(&home);
    let statuses = [status(1, "Linked", Some("1.2.3"), None)];
    pairing::save_links_status(&store(&home), &statuses).unwrap();
    let listed_now = listing::list(&home).unwrap();
    assert_eq!(listed_now[0], listed(&buildbox, None, None, None));
    // Listing took nothing from a monitor starting later.
    let home_lock::Taken::Held(_) = home_lock::take(&home.links().join("monitor.lock")).unwrap()
    else {
        panic!("list left the links lock held");
    };
}

/// CM21-22 (CMD-04, STO-07): while a monitor holds the links, each relay's
/// live state, release and why come from the status file, except what its
/// user's store says overrides: a disconnected relay is `Disconnected` and
/// one that forgot this monitor is `Pair again`, however its link stood.
/// A relay the status does not mention yet has no live state.
///
/// STO-07 (Monitor, the hub monitor's side): each pairing's name,
/// fingerprint, dates, address and state.
#[test]
fn cmd_04_a_monitor_holding_the_links_gives_their_live_state() {
    let (_directory, home) = home();
    let [buildbox, laptop, yak] = three(&home);
    let mut fourth = relay("ox", 4);
    fourth.last_linked_at = None;
    remember(
        &home,
        &[
            buildbox.clone(),
            laptop.clone(),
            yak.clone(),
            fourth.clone(),
        ],
    );
    let home_lock::Taken::Held(_holding) =
        home_lock::take(&home.links().join("monitor.lock")).unwrap()
    else {
        panic!("nothing else holds the links");
    };
    let statuses = [
        status(1, "On hold", Some("1.2.3"), Some("on hold")),
        status(2, "Linked", Some("1.2.4"), None),
        status(3, "Link lost", None, Some("link lost")),
    ];
    pairing::save_links_status(&store(&home), &statuses).unwrap();
    assert_eq!(
        listing::list(&home).unwrap(),
        [
            listed(&buildbox, Some("On hold"), Some("1.2.3"), Some("on hold")),
            listed(
                &laptop,
                Some("Disconnected"),
                Some("1.2.4"),
                Some("disconnected")
            ),
            listed(
                &yak,
                Some("Pair again"),
                None,
                Some("the relay no longer remembers this monitor")
            ),
            listed(&fourth, None, None, None),
        ]
    );
}

/// CMD-04, CM20: a home that never paired lists nothing and gains no
/// `links/` folder; a damaged store, or a damaged status file a monitor
/// holding the links wrote, is an error.
#[test]
fn cmd_04_nothing_remembered_lists_nothing_and_damage_is_an_error() {
    let (_directory, home) = home();
    assert_eq!(listing::list(&home).unwrap(), []);
    assert!(!home.links().exists());
    three(&home);
    let home_lock::Taken::Held(_holding) =
        home_lock::take(&home.links().join("monitor.lock")).unwrap()
    else {
        panic!("nothing else holds the links");
    };
    store(&home).store("links-status.json", b"{broken").unwrap();
    let error = listing::list(&home).unwrap_err();
    assert!(
        error
            .to_string()
            .starts_with("damaged pairing file links-status.json"),
        "{error}"
    );
    store(&home).store("relays.json", b"{broken").unwrap();
    let error = listing::list(&home).unwrap_err();
    assert!(
        error
            .to_string()
            .starts_with("damaged pairing file relays.json"),
        "{error}"
    );
}
