//! #513, #709, #712 (CMD-04, STO-07; resolution #478, items 21-23;
//! resolution #407, item 7; spec #705, M7 and S1-S6): `c2 monitor list`
//! through the monitor library's own interface. Each remembered relay is
//! listed once with its name, state, release, address, when it last
//! linked, key fingerprint and pairing date, and why its link is down.
//! Each running monitor writes its live states to a status file of its own
//! in `links/status/`, `<name>.json`, and holds the lock on `<name>.lock`
//! while it runs; here a test holds the lock and writes the file, as the
//! crate README describes them. The best state any running monitor reports
//! wins, and the store's `Disconnected` and `Pair again` override it. A
//! `links/links-status.json` and a `links/monitor.lock` left by an earlier
//! build are ignored, and neither is made.

use climon2_core::{
    layout::HomeLayout,
    pairing::{self, LinkStatus, Pairings, PrivateKey, PublicKey as StoredKey, Relay},
};
use climon2_link::PublicKey;
use climon2_monitor::listing::{self, Listed};
use climon2_platform::{
    home_lock::{self, Held},
    key_storage::KeyStore,
};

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

/// A monitor of `home` that runs, as its status file and the lock beside
/// it show it: named `name`, reporting `statuses`. It ends, outright, when
/// the lock is dropped.
fn running(home: &HomeLayout, name: &str, statuses: &[LinkStatus]) -> Held {
    let store = KeyStore::open(&home.links().join("status")).unwrap();
    let lock = store.directory().join(format!("{name}.lock"));
    let home_lock::Taken::Held(held) = home_lock::take(&lock).unwrap() else {
        panic!("{name} runs already");
    };
    pairing::save_links_status(&store, &format!("{name}.json"), statuses).unwrap();
    held
}

/// The files in `home`'s status folder.
fn status_files(home: &HomeLayout) -> Vec<String> {
    let entries = std::fs::read_dir(home.links().join("status")).unwrap();
    let name = |entry: std::io::Result<std::fs::DirEntry>| {
        entry.unwrap().file_name().to_string_lossy().into_owned()
    };
    let mut names: Vec<_> = entries.map(name).collect();
    names.sort();
    names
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

/// CMD-04 (S1, S2): each relay is listed once, in the best state any
/// running monitor reports: `Linked`, then `Dialling`, `Link lost`,
/// `Relay full`, `On hold` and `Upgrade`, then any other, with the reason
/// and release of the monitor whose state was chosen. As each monitor ends
/// outright, the next best state shows, and `list` deletes the ended
/// monitor's files. The store's `Disconnected` and `Pair again` override
/// every live state.
#[test]
fn cmd_04_the_best_state_any_running_monitor_reports_wins() {
    let (_directory, home) = home();
    let [buildbox, laptop, yak] = three(&home);
    let states = [
        "Linked",
        "Dialling",
        "Link lost",
        "Relay full",
        "On hold",
        "Upgrade",
        "Disconnected",
    ];
    let reported = |rank: usize| {
        let release = format!("1.{rank}.0");
        let why = format!("reason {rank}");
        status(1, states[rank], Some(&release), Some(&why))
    };
    // Named so that the best comes last in every listing of the folder.
    let mut monitors: Vec<_> = (0..states.len())
        .map(|rank| running(&home, &format!("{:016x}", 9 - rank), &[reported(rank)]))
        .collect();
    let others = [
        status(2, "Linked", Some("2.0.0"), None),
        status(3, "Dialling", Some("3.0.0"), None),
    ];
    let _others = running(&home, "00000000000000ff", &others);

    for (rank, state) in states.iter().copied().enumerate() {
        let now = listing::list(&home).unwrap();
        let release = format!("1.{rank}.0");
        let why = format!("reason {rank}");
        let best = listed(&buildbox, Some(state), Some(&release), Some(&why));
        assert_eq!(now[0], best, "rank {rank}");
        assert_eq!(now.len(), 3);
        let gone = format!("{:016x}", 9 - rank);
        assert!(status_files(&home).contains(&format!("{gone}.json")));
        drop(monitors.remove(0));
        listing::list(&home).unwrap();
        let files = status_files(&home);
        assert!(
            !files.iter().any(|file| file.starts_with(&gone)),
            "{files:?}"
        );
    }
    let listed_now = listing::list(&home).unwrap();
    assert_eq!(listed_now[0], listed(&buildbox, None, None, None));
    assert_eq!(
        listed_now[1],
        listed(
            &laptop,
            Some("Disconnected"),
            Some("2.0.0"),
            Some("disconnected")
        )
    );
    let forgot = "the relay no longer remembers this monitor";
    assert_eq!(
        listed_now[2],
        listed(&yak, Some("Pair again"), Some("3.0.0"), Some(forgot))
    );
}

/// CMD-04 (S4): with no monitor running, a running monitor's files gone
/// and a killed one's left behind, `list` gives what the store knows, as
/// it does in a home whose monitors never wrote a status file.
#[test]
fn cmd_04_with_no_monitor_running_killed_ones_are_ignored() {
    let (_directory, home) = home();
    let [buildbox, laptop, _] = three(&home);
    let before = listing::list(&home).unwrap();
    drop(running(
        &home,
        "00000000000000aa",
        &[status(1, "Linked", Some("1.0.0"), None)],
    ));
    assert_eq!(listing::list(&home).unwrap(), before);
    assert_eq!(status_files(&home), Vec::<String>::new());
    assert_eq!(before[0], listed(&buildbox, None, None, None));
    assert_eq!(
        before[1],
        listed(&laptop, Some("Disconnected"), None, Some("disconnected"))
    );
}

/// CMD-04: a running monitor's damaged status file is skipped, and the
/// other running monitors' states still count: here the best of them.
#[test]
fn cmd_04_a_running_monitors_damaged_status_file_is_skipped() {
    let (_directory, home) = home();
    let [buildbox, ..] = three(&home);
    let _damaged = running(&home, "00000000000000aa", &[]);
    let store = KeyStore::open(&home.links().join("status")).unwrap();
    store.store("00000000000000aa.json", b"{broken").unwrap();
    let dialling = status(1, "Dialling", Some("1.0.0"), Some("dialling"));
    let _other = running(&home, "00000000000000bb", &[dialling]);
    let listed_now = listing::list(&home).unwrap();
    let best = listed(&buildbox, Some("Dialling"), Some("1.0.0"), Some("dialling"));
    assert_eq!(listed_now[0], best);
    assert_eq!(listed_now.len(), 3);
    let files = status_files(&home);
    assert!(
        files.contains(&"00000000000000aa.json".to_owned()),
        "{files:?}"
    );
}

/// CMD-04 (spec #705, M7, S6, story 45): a `links/links-status.json` and a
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

    let statuses = [
        status(1, "Linked", Some("1.2.3"), None),
        status(2, "Linked", Some("1.2.4"), None),
    ];
    pairing::save_links_status(&store(&home), "links-status.json", &statuses).unwrap();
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
