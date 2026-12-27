//! #513, #709, #793 (CMD-04, STO-07; resolution #478, items 21-23;
//! spec #705 as amended on 2026-12-08; resolutions #779 and #780): `c2
//! monitor list` through the monitor library's own interface, the Contract
//! layer. Each remembered relay is listed with its name, address, when it
//! last linked, key fingerprint and pairing date, what the store says of
//! it, and what each running monitor shows of it, read from the status
//! files in `links/status/`. Here the test plays every monitor: it writes
//! each status file as a monitor writes it and holds or lets go each lock,
//! and it moves `list`'s clock. A `links/links-status.json` and a
//! `links/monitor.lock` left by an earlier build are ignored, and neither
//! is made.

use climon2_core::{
    layout::HomeLayout,
    monitor_status::{
        self, Cause, FOLDER, Header, RelayReport, Report, Retry, Status, Through, TransportReport,
    },
    pairing::{self, Pairings, PrivateKey, PublicKey as StoredKey, Relay},
    plugin::{Condition, PluginName},
};
use climon2_link::PublicKey;
use climon2_monitor::listing::{self, ANSWERS_WITHIN, Listed, Monitored, NOT_RESPONDING};
use climon2_platform::{
    home_lock::{self, Held},
    key_storage::KeyStore,
};
use std::{
    fs,
    path::PathBuf,
    time::{Duration, SystemTime},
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
        reconnects: 0,
        transport: None,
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

/// What `list` gives for the relay `relay`, the store saying `state` and
/// `why` of it, with no monitor.
fn listed(relay: &Relay, state: Option<&str>, why: Option<&str>) -> Listed {
    let key = relay.relay_public_key.as_bytes()[0];
    Listed {
        name: relay.name.clone(),
        state: state.map(str::to_owned),
        address: relay.address.clone(),
        transport: None,
        last_linked_at: relay.last_linked_at,
        fingerprint: print(key),
        paired_at: relay.paired_at,
        why: why.map(str::to_owned),
        monitors: Vec::new(),
    }
}

/// The status folder of `home`.
fn folder(home: &HomeLayout) -> PathBuf {
    home.links().join(FOLDER)
}

/// The instance ID of the monitor whose process ID is `process`.
fn instance(process: u32) -> String {
    format!("{process:032x}")
}

/// A monitor of `home` the test plays: its process ID, and its lock while
/// it runs.
struct Played {
    process: u32,
    lock: Option<Held>,
}

impl Played {
    /// A monitor of process ID `process` running in `home`: it holds its
    /// lock, and has written no status file yet.
    fn start(home: &HomeLayout, process: u32) -> Self {
        let store = KeyStore::open(&folder(home)).unwrap();
        let lock = store
            .directory()
            .join(format!("{}.lock", instance(process)));
        let home_lock::Taken::Held(held) = home_lock::take(&lock).unwrap() else {
            panic!("another holds {lock:?}");
        };
        Self {
            process,
            lock: Some(held),
        }
    }

    /// The path of its status file in `home`.
    fn path(&self, home: &HomeLayout) -> PathBuf {
        folder(home).join(format!("{}.json", instance(self.process)))
    }

    /// Writes `bytes` as its status file in `home`.
    fn write(&self, home: &HomeLayout, bytes: &[u8]) {
        let store = KeyStore::open(&folder(home)).unwrap();
        let name = format!("{}.json", instance(self.process));
        store.store(&name, bytes).unwrap();
    }

    /// Writes its status file in `home`, with `reports` for relays by key.
    fn report(&self, home: &HomeLayout, reports: &[(u8, Report)]) {
        self.report_with(home, reports, Vec::new());
    }

    /// The same, with its transport plugins as `transports` says.
    fn report_with(
        &self,
        home: &HomeLayout,
        reports: &[(u8, Report)],
        transports: Vec<TransportReport>,
    ) {
        let relays = reports
            .iter()
            .map(|(key, report)| RelayReport {
                relay_public_key: StoredKey::new([*key; 32]),
                report: report.clone(),
            })
            .collect();
        let status = Status {
            header: Header {
                process: self.process,
                instance: instance(self.process),
            },
            relays,
            transports,
        };
        self.write(home, &monitor_status::encode(&status));
    }

    /// When its status file in `home` was last written.
    fn written(&self, home: &HomeLayout) -> SystemTime {
        fs::metadata(self.path(home)).unwrap().modified().unwrap()
    }

    /// The monitor is killed outright: its lock goes, its files stay.
    fn kill(&mut self) {
        self.lock = None;
    }
}

/// A running monitor's view, in `state` with `version` and `why`.
fn shows(process: u32, state: &str, version: Option<&str>, why: Option<&str>) -> Monitored {
    Monitored {
        process: Some(process),
        instance: Some(instance(process)),
        state: Some(state.to_owned()),
        version: version.map(str::to_owned),
        why: why.map(str::to_owned),
        ..Monitored::default()
    }
}

fn linked(release: &str) -> Report {
    Report::Linked {
        release: release.to_owned(),
        through: None,
    }
}

fn full() -> Report {
    Report::Down {
        cause: Cause::RelayFull,
        retry: Retry::Slow,
        behind: None,
    }
}

/// The names of the files in `home`'s status folder, sorted.
fn names(home: &HomeLayout) -> Vec<String> {
    let entries = fs::read_dir(folder(home)).unwrap();
    let name = |entry: std::io::Result<fs::DirEntry>| {
        entry.unwrap().file_name().to_string_lossy().into_owned()
    };
    let mut names: Vec<_> = entries.map(name).collect();
    names.sort();
    names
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

/// CMD-04, STO-07 (Monitor, the hub monitor's side): with no monitor
/// running, each relay is listed once with its name, fingerprint, dates
/// and address, and its state as the store knows it: `Disconnected` and
/// `Pair again` with why, and none for a connected one.
#[test]
fn cmd_04_with_no_monitor_the_store_gives_what_it_knows() {
    let (_directory, home) = home();
    let [buildbox, laptop, yak] = three(&home);
    assert_eq!(
        listing::list(&home).unwrap(),
        [
            listed(&buildbox, None, None),
            listed(&laptop, Some("Disconnected"), Some("disconnected")),
            listed(
                &yak,
                Some("Pair again"),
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
    assert_eq!(listed_now[0], listed(&buildbox, None, None));
    assert_eq!(
        listed_now[1],
        listed(&laptop, Some("Disconnected"), Some("disconnected"))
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

/// CMD-04 (#779, items 1 to 3 and 6): two running monitors in different
/// states give two views of a relay, by process ID, each with its own
/// state, release and why; a monitor with no report yet for a relay shows
/// it `Dialling`. A relay the store marks has no monitor. A monitor killed
/// outright gives no view, and with none running the store's rows are
/// left.
#[test]
fn cmd_04_each_running_monitor_gives_its_own_view_of_each_relay() {
    let (_directory, home) = home();
    let [buildbox, laptop, yak] = three(&home);
    let mut late = Played::start(&home, 4031);
    late.report(&home, &[(1, full())]);
    let mut early = Played::start(&home, 812);
    early.report(&home, &[(1, linked("1.2.3")), (2, linked("1.2.3"))]);
    let store_marked = [
        listed(&laptop, Some("Disconnected"), Some("disconnected")),
        listed(
            &yak,
            Some("Pair again"),
            Some("the relay no longer remembers this monitor"),
        ),
    ];
    let mut both = listed(&buildbox, None, None);
    both.monitors = vec![
        shows(812, "Linked", Some("1.2.3"), None),
        shows(4031, "Relay full", None, Some("relay full")),
    ];
    let listed_now = listing::list(&home).unwrap();
    assert_eq!(listed_now[0], both);
    assert_eq!(listed_now[1..], store_marked);

    early.kill();
    let mut one = listed(&buildbox, None, None);
    one.monitors = vec![shows(4031, "Relay full", None, Some("relay full"))];
    assert_eq!(listing::list(&home).unwrap()[0], one);

    late.report(&home, &[]);
    one.monitors = vec![shows(4031, "Dialling", None, None)];
    assert_eq!(listing::list(&home).unwrap()[0], one);

    late.kill();
    let none = listing::list(&home).unwrap();
    assert_eq!(none[0], listed(&buildbox, None, None));
    assert_eq!(none[1..], store_marked);
}

/// CMD-04 (#780, item 2), on a clock the test moves: a running monitor
/// whose file was last written more than 15 seconds ago shows `Not
/// responding` and no release; at 15 seconds it still shows what it
/// wrote.
#[test]
fn cmd_04_a_monitor_whose_file_is_older_than_15_seconds_is_not_responding() {
    let (_directory, home) = home();
    let [buildbox, ..] = three(&home);
    let played = Played::start(&home, 812);
    played.report(&home, &[(1, linked("1.2.3"))]);
    let written = played.written(&home);
    let mut answering = listed(&buildbox, None, None);
    answering.monitors = vec![shows(812, "Linked", Some("1.2.3"), None)];
    let at = |after: Duration| listing::list_at(&home, written + after).unwrap();
    assert_eq!(ANSWERS_WITHIN, Duration::from_secs(15));
    assert_eq!(at(ANSWERS_WITHIN)[0], answering);
    let mut silent = listed(&buildbox, None, None);
    silent.monitors = vec![shows(812, NOT_RESPONDING, None, None)];
    assert_eq!(at(ANSWERS_WITHIN + Duration::from_millis(1))[0], silent);
}

/// CMD-04 (#780, item 4): a running monitor's file of another version
/// shows no state, with the process ID and instance ID of its header; a
/// damaged one shows neither state nor process ID, and the CLI log is
/// warned once, naming the file. `list` still succeeds.
#[test]
fn cmd_04_files_list_cannot_use_give_views_with_no_state() {
    let (directory, home) = home();
    let [buildbox, ..] = three(&home);
    let other = Played::start(&home, 4031);
    let header = format!(
        r#"{{"version":2,"process":4031,"instance":"{}","relays":"new"}}"#,
        instance(4031)
    );
    other.write(&home, header.as_bytes());
    let damaged = Played::start(&home, 812);
    damaged.write(&home, b"{broken");
    let log = climon2_platform::logging::LogFile::general(directory.path()).unwrap();
    let dispatch = log.dispatch(Some("info")).unwrap();
    let listed_now = tracing::dispatcher::with_default(&dispatch, || listing::list(&home)).unwrap();
    let mut expected = listed(&buildbox, None, None);
    let unread = Monitored {
        process: Some(4031),
        instance: Some(instance(4031)),
        ..Monitored::default()
    };
    expected.monitors = vec![unread, Monitored::default()];
    assert_eq!(listed_now[0], expected);
    let logged = fs::read_to_string(log.path()).unwrap();
    let warned: Vec<_> = logged
        .lines()
        .filter(|line| line.contains("WARN"))
        .collect();
    let [warning] = warned[..] else {
        panic!("{logged}");
    };
    assert!(
        warning.contains(&format!("{}.json", instance(812))),
        "{warning}"
    );
    assert!(warning.contains("status file is not used"), "{warning}");
}

/// CMD-04 (#780, item 3): `list` leaves every file in the status folder
/// in place, a killed monitor's and a cut-short write's among them, and
/// never takes a lock: a lock another `list` is testing at that moment is
/// not taken for a running monitor.
#[test]
fn cmd_04_list_deletes_nothing_and_never_takes_another_list_for_a_monitor() {
    let (_directory, home) = home();
    let [buildbox, ..] = three(&home);
    let mut killed = Played::start(&home, 812);
    killed.report(&home, &[(1, linked("1.2.3"))]);
    killed.kill();
    let store = KeyStore::open(&folder(&home)).unwrap();
    store
        .store(&format!(".{}.json.0011.tmp", instance(812)), b"cut")
        .unwrap();
    store
        .store(&format!("{}.json", instance(9)), b"{}")
        .unwrap();
    let before = names(&home);
    let lock = folder(&home).join(format!("{}.lock", instance(812)));
    let testing = home_lock::shared(&lock).unwrap().expect("no one holds it");
    assert_eq!(
        listing::list(&home).unwrap()[0],
        listed(&buildbox, None, None)
    );
    drop(testing);
    assert_eq!(names(&home), before);
}

/// CMD-04 (spec #705, "`list` reads the store itself and applies the
/// display function above"): a relay its user disconnected and whose
/// relay forgot the home shows as the links dialog shows it,
/// `Disconnected`, since the display function reads a disconnect first.
#[test]
fn cmd_04_a_relay_disconnected_and_forgotten_shows_as_the_dialog_shows_it() {
    let (_directory, home) = home();
    let mut both = relay("buildbox", 1);
    both.disconnected = true;
    both.forgotten_by_relay = true;
    remember(&home, std::slice::from_ref(&both));
    let _running = Played::start(&home, 812);
    assert_eq!(
        listing::list(&home).unwrap(),
        [listed(&both, Some("Disconnected"), Some("disconnected"))]
    );
}

/// CMD-04 (spec #705: "One whose file has another version shows `-` for
/// STATE"): a running monitor's file of another version shows no state
/// however old it is: `list` can't tell what it says, so it can't say it
/// is not responding either.
#[test]
fn cmd_04_a_file_of_another_version_shows_no_state_however_old() {
    let (_directory, home) = home();
    let [buildbox, ..] = three(&home);
    let other = Played::start(&home, 4031);
    let header = format!(
        r#"{{"version":2,"process":4031,"instance":"{}","relays":"new"}}"#,
        instance(4031)
    );
    other.write(&home, header.as_bytes());
    let stale = other.written(&home) + ANSWERS_WITHIN + Duration::from_secs(1);
    let mut expected = listed(&buildbox, None, None);
    expected.monitors = vec![Monitored {
        process: Some(4031),
        instance: Some(instance(4031)),
        ..Monitored::default()
    }];
    assert_eq!(listing::list_at(&home, stale).unwrap()[0], expected);
}

/// CMD-04 (#793: "Damaged or unreadable: `-` for STATE and MONITOR …
/// `list` still exits 0"): a status folder `list` can't read is one
/// monitor whose file can't be used, the CLI log is warned once, naming
/// the folder, and the store's own rows still list. The warning goes to a
/// log of the test's own: one logged with none would leave the callsite
/// disabled for the other tests of this file.
#[test]
fn cmd_04_a_status_folder_that_cannot_be_read_still_lists() {
    let (directory, home) = home();
    let [buildbox, laptop, _] = three(&home);
    fs::write(folder(&home), b"not a folder").unwrap();
    let log = climon2_platform::logging::LogFile::general(directory.path()).unwrap();
    let dispatch = log.dispatch(Some("info")).unwrap();
    let listed_now = tracing::dispatcher::with_default(&dispatch, || listing::list(&home)).unwrap();
    let mut expected = listed(&buildbox, None, None);
    expected.monitors = vec![Monitored::default()];
    assert_eq!(listed_now[0], expected);
    assert_eq!(
        listed_now[1],
        listed(&laptop, Some("Disconnected"), Some("disconnected"))
    );
    let logged = fs::read_to_string(log.path()).unwrap();
    let warned: Vec<_> = logged
        .lines()
        .filter(|line| line.contains("WARN"))
        .collect();
    let [warning] = warned[..] else {
        panic!("{logged}");
    };
    assert!(warning.contains(FOLDER), "{warning}");
}

/// TLK-14 (D44-45, the library's side): a relay's record names its
/// transport whether or not a monitor runs. Each running monitor's view
/// gives the state and why of its own process of that plugin and what the
/// link goes through; a plugin the record does not name is not its
/// relay's. A monitor that does not answer gives none of it, and a state
/// this release does not know reads as none.
#[test]
fn tlk_14_each_monitor_gives_its_view_of_the_relays_transport() {
    let (_directory, home) = home();
    let through = |name: &str, key, transport| Relay {
        transport: PluginName::parse(transport),
        ..relay(name, key)
    };
    let relays = [
        through("buildbox", 1, "foo"),
        through("yak", 2, "bar"),
        relay("laptop", 3),
    ];
    remember(&home, &relays);
    let named = |listed: Vec<Listed>| listed.into_iter().map(|each| each.transport);
    let names = [Some("foo"), Some("bar"), None].map(|name| name.map(str::to_owned));
    let alone = listing::list(&home).unwrap();
    assert!(alone.iter().all(|each| each.monitors.is_empty()));
    assert!(named(alone).eq(names.clone()));

    let transport = |name, state, why: Option<&str>| TransportReport {
        name: PluginName::parse(name).unwrap(),
        state,
        why: why.map(str::to_owned),
    };
    let linked = Report::Linked {
        release: "1.2.3".to_owned(),
        through: Some(Through::Candidate("127.0.0.1:49152".to_owned())),
    };
    let first = Played::start(&home, 812);
    first.report_with(
        &home,
        &[(1, linked), (3, full())],
        vec![transport("foo", Some(Condition::Up), None)],
    );
    let second = Played::start(&home, 4031);
    second.report_with(
        &home,
        &[(1, full())],
        vec![
            transport("bar", None, None),
            transport("foo", Some(Condition::NotLoaded), Some("not installed")),
        ],
    );
    let views = |at| {
        let listed = listing::list_at(&home, at).unwrap();
        assert!(named(listed.clone()).eq(names.clone()));
        let of = |view: Monitored| {
            (
                view.transport_state,
                view.transport_why,
                view.linked_through,
            )
        };
        listed
            .into_iter()
            .map(move |each| each.monitors.into_iter().map(of).collect::<Vec<_>>())
    };
    let text = |text: &str| Some(text.to_owned());
    let none = || (None, None, None);
    let written = second.written(&home);
    let now: Vec<_> = views(written).collect();
    let buildbox = vec![
        (text("Up"), None, text("127.0.0.1:49152")),
        (text("Not loaded"), text("not installed"), None),
    ];
    assert_eq!(now, [buildbox, vec![none(), none()], vec![none(), none()]]);
    let silent: Vec<_> = views(written + Duration::from_secs(16)).collect();
    assert_eq!(silent, vec![vec![none(), none()]; 3]);
}
