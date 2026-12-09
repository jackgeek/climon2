//! #513, #709 (CMD-04, STO-07; resolution #478, items 21-23; resolution
//! #407, item 7; spec #705, M7): `c2 monitor list` through the monitor
//! library's own interface. Each remembered relay is listed with its name,
//! state, release, address, when it last linked, key fingerprint and
//! pairing date, and why its link is down. No monitor holds a home's links
//! (M7), so the state is what the store knows, whether or not a monitor
//! runs, until each monitor writes a status file of its own (#712). A
//! `links/links-status.json` and a `links/monitor.lock` left by an earlier
//! build are ignored, and neither is made.

use climon2_core::{
    layout::HomeLayout,
    pairing::{self, Pairings, PrivateKey, PublicKey as StoredKey, Relay},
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
        reconnects: 0,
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

/// CM23 (CMD-04), STO-07 (Monitor, the hub monitor's side): each relay is
/// listed with its name, fingerprint, dates and address, and its state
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

/// CMD-04 (spec #705, M7, story 45): a `links/links-status.json` and a
/// `links/monitor.lock` an earlier build left behind are ignored, whatever
/// they hold and whoever holds the lock; `list` reads neither, takes no
/// lock, and makes neither file.
#[test]
fn cmd_04_leftover_status_and_lock_files_are_ignored() {
    let (_directory, home) = home();
    let [buildbox, laptop, _] = three(&home);
    let before = listing::list(&home).unwrap();
    let made = |name: &str| home.links().join(name).exists();
    assert!(!made("monitor.lock") && !made("links-status.json"));

    // An earlier build's file, as it wrote it.
    let entry = |key: u8, release: &str| {
        format!(
            r#"{{"relay_public_key":"{}","state":"Linked","release":"{release}","why":null}}"#,
            format!("{key:02x}").repeat(32)
        )
    };
    let leftover = format!(
        r#"{{"version":1,"relays":[{},{}]}}"#,
        entry(1, "1.2.3"),
        entry(2, "1.2.4")
    );
    store(&home)
        .store("links-status.json", leftover.as_bytes())
        .unwrap();
    // An earlier build's monitor, still running, holds its lock.
    let home_lock::Taken::Held(_holding) =
        home_lock::take(&home.links().join("monitor.lock")).unwrap()
    else {
        panic!("nothing else holds the old lock");
    };
    let listed_now = listing::list(&home).unwrap();
    assert_eq!(listed_now, before);
    assert_eq!(listed_now[0], listed(&buildbox, None, None, None));
    assert_eq!(
        listed_now[1],
        listed(&laptop, Some("Disconnected"), None, Some("disconnected"))
    );

    // A damaged leftover is not read, so it is no error.
    store(&home).store("links-status.json", b"{broken").unwrap();
    assert_eq!(listing::list(&home).unwrap(), before);
}

/// CMD-04, CM20: a home that never paired lists nothing and gains no
/// `links/` folder; a damaged store is an error.
#[test]
fn cmd_04_nothing_remembered_lists_nothing_and_damage_is_an_error() {
    let (_directory, home) = home();
    assert_eq!(listing::list(&home).unwrap(), []);
    assert!(!home.links().exists());
    three(&home);
    store(&home).store("relays.json", b"{broken").unwrap();
    let error = listing::list(&home).unwrap_err();
    assert!(
        error
            .to_string()
            .starts_with("damaged pairing file relays.json"),
        "{error}"
    );
}
