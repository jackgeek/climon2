//! #501 (PAIR-01, PAIR-04, P14-20, ST3, ST15): the hub monitor's side of
//! pairing, through the monitor library's own interface. A relay made here
//! from the link code listens on loopback; the library dials it, pairs,
//! completes its first pinned-key link and records the relay in the home's
//! `links/relays.json`.

mod common;
#[path = "pair/dialog.rs"]
mod dialog;
#[path = "pair/instance.rs"]
mod instance;
#[allow(dead_code)]
#[path = "transport/plugins.rs"]
mod plugins;
#[path = "pair/through.rs"]
mod through;

use climon2_core::{layout::HomeLayout, pairing};
use climon2_link::{
    Carrier, Ended, Hello, HubClose, Introduction, Invitation, Invitations, Link, MonitorInstance,
    Next, PublicKey, Randomness, RelayEnd, RelayLink, Revisions, StaticKey, Time, drive,
};
use climon2_monitor::{
    Greeting,
    links::{self, Paired, Pin, Refusal, Unnamed, Unpaired},
};
use climon2_platform::{
    host_name,
    key_storage::KeyStore,
    link_socket::{self, LinkListener, LinkStream},
    randomness,
};
use climon2_test_home::{TempHome, temp_home};
use std::{
    io,
    net::SocketAddr,
    sync::Arc,
    thread::{self, JoinHandle},
    time::Duration,
};

const WAIT: Duration = Duration::from_secs(20);
const LARGEST_RECORD: u32 = 1_048_576;

struct System;

impl Randomness for System {
    fn fill(&mut self, bytes: &mut [u8]) {
        randomness::fill(bytes).unwrap();
    }
}

struct Wire(LinkStream);

impl Carrier for Wire {
    fn now(&mut self) -> Time {
        Time::since_start(Duration::ZERO)
    }

    fn send(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.0.write_all(bytes)
    }

    fn receive(&mut self, buffer: &mut [u8], wait: Option<Duration>) -> io::Result<usize> {
        self.0.read(buffer, wait.unwrap_or(WAIT))
    }
}

fn now() -> Time {
    Time::since_start(Duration::ZERO)
}

fn key() -> StaticKey {
    let mut private = [0; 32];
    randomness::fill(&mut private).unwrap();
    StaticKey::from_private(private)
}

/// What the test's relay saw of the two connections a pairing makes.
struct Seen {
    paired: Invitation,
    link: RelayLink,
    /// The monitor instance the Hello of the link connection stated.
    instance: Option<MonitorInstance>,
}

/// A relay made from the link code, with its own identity and name. Once
/// served, it takes one pairing connection and then one link connection,
/// linking with the key it paired with under `link_identity`: its own
/// identity unless a test makes it lie.
struct TestRelay {
    name: String,
    address: SocketAddr,
    identity: StaticKey,
    invitations: Invitations,
    /// Kept across serves, so a relay can be paired with again where it
    /// listens.
    listener: Arc<LinkListener>,
    served: Option<JoinHandle<Seen>>,
}

impl TestRelay {
    fn named(name: &str) -> Self {
        Self::with_identity(name, key())
    }

    fn with_identity(name: &str, identity: StaticKey) -> Self {
        let introduction = Introduction::new(*identity.public().as_bytes(), name).unwrap();
        let listener = link_socket::listen("127.0.0.1:0".parse().unwrap()).unwrap();
        Self {
            name: name.to_owned(),
            address: listener.local_address().unwrap(),
            identity,
            invitations: Invitations::new(introduction),
            listener: Arc::new(listener),
            served: None,
        }
    }

    fn serve(&mut self, link_identity: StaticKey) {
        self.serve_revisions(link_identity, Revisions::published());
    }

    fn serve_revisions(&mut self, link_identity: StaticKey, revisions: Revisions) {
        let listener = Arc::clone(&self.listener);
        let invitations = self.invitations.clone();
        let name = self.name.clone();
        self.served = Some(thread::spawn(move || {
            let mut pairing = RelayEnd::new(revisions, invitations.clone());
            let stream = listener.accept(WAIT).unwrap();
            drive(&mut pairing, &mut Wire(stream), &mut System, |_| {
                Ok(Next::Wait)
            })
            .unwrap();
            let paired = invitations.invitation(now());
            let Invitation::Paired(hub) = &paired else {
                return Seen {
                    paired,
                    link: Link::Pending,
                    instance: None,
                };
            };
            let hello = Hello::new("9.9.9", &name, LARGEST_RECORD).unwrap();
            let remembered = vec![PublicKey::from_bytes(*hub.key())];
            let mut linking = RelayEnd::new(Revisions::published(), invitations).linking(
                link_identity,
                remembered,
                hello,
            );
            let stream = listener.accept(WAIT).unwrap();
            let mut instance = None;
            drive(&mut linking, &mut Wire(stream), &mut System, |end| {
                instance = instance.or(stated(end));
                Ok(Next::Wait)
            })
            .unwrap();
            Seen {
                paired,
                link: linking.link().clone(),
                instance,
            }
        }));
    }

    fn seen(&mut self) -> Seen {
        self.served.take().unwrap().join().unwrap()
    }
}

/// The monitor instance the hub monitor's Hello stated to `end`, once
/// linked.
fn stated(end: &RelayEnd) -> Option<MonitorInstance> {
    match end.link() {
        Link::Established(peer) => Some(peer.hello.monitor_instance()),
        _ => None,
    }
}

/// A relay named `name`, serving, with an invitation open, and its PIN.
fn invited(name: &str) -> (TestRelay, Pin) {
    let mut relay = TestRelay::named(name);
    let identity = relay.identity.clone();
    relay.serve(identity);
    let pin = relay.invitations.mint(now(), &mut System);
    (relay, pin)
}

fn home() -> (TempHome, HomeLayout) {
    let directory = temp_home();
    let home = HomeLayout::at(directory.path()).unwrap();
    (directory, home)
}

fn relays(home: &HomeLayout) -> Vec<pairing::Relay> {
    let store = KeyStore::open(&home.links()).unwrap();
    pairing::load_relays(&store).unwrap().records().to_vec()
}

fn pair(home: &HomeLayout, address: &str, pin: &Pin) -> Result<Paired, Unpaired> {
    let greeting = Greeting::starting(LARGEST_RECORD);
    links::plan(home, address, None, None)?.pair(pin, greeting, &climon2_monitor::System)
}

/// [`pair`], remembering the relay as `name`, as `--name` asks.
fn pair_named(home: &HomeLayout, address: &str, name: &str, pin: &Pin) -> Result<Paired, Unpaired> {
    let greeting = Greeting::starting(LARGEST_RECORD);
    links::plan(home, address, Some(name), None)?.pair(pin, greeting, &climon2_monitor::System)
}

/// The name this hub suggests for itself: the host name, cut at a
/// character boundary to the 64 bytes a suggested name may have (P22). It
/// is worked out here, apart from the link code, so that a longer host name
/// shows whether climon2 cuts it there: hosted macOS runners have host
/// names of more than 64 bytes (#1118, as #1038).
fn suggested_host_name() -> String {
    let mut name = host_name::get().unwrap();
    while name.len() > 64 {
        name.pop();
    }
    name
}

fn pin(typed: &str) -> Pin {
    Pin::parse(typed).unwrap()
}

/// PAIR-01 (P15-17, P19-20, P23, ST3, ST15): pairing is its own connection,
/// then the first pinned-key link succeeds, and only then is the relay
/// recorded and reported, under its suggested name and its fingerprint.
/// That link is closed with "hub monitor disconnected" and the record stays
/// connected.
///
/// PAIR-10 (Contract): the address is remembered as typed.
#[test]
fn a_pairing_links_once_then_records_and_reports_the_relay() {
    let (_directory, home) = home();
    let (mut relay, pin) = invited("buildbox");
    let typed = format!("localhost:{}", relay.address.port());
    // Paired on a clock that reads a day of its own: the record is dated
    // by it, to the second.
    let day = Duration::from_secs(1_800_000_000);
    let dated = common::Manual::dated(std::time::UNIX_EPOCH + day);
    let greeting = Greeting::starting(LARGEST_RECORD);
    let paired = links::plan(&home, &typed, None, None)
        .and_then(|planned| planned.pair(&pin, greeting, &dated))
        .unwrap();
    assert_eq!(
        paired,
        Paired {
            name: "buildbox".to_owned(),
            fingerprint: relay.identity.public().fingerprint(),
            relay: relay.identity.public(),
            suggested: "buildbox".to_owned(),
            taken: None,
            known: false,
        }
    );
    let seen = relay.seen();
    let Invitation::Paired(hub) = seen.paired else {
        panic!("the relay paired: {:?}", seen.paired);
    };
    assert_eq!(hub.name(), suggested_host_name());
    let Link::Ended(Ended::Closed(HubClose::Disconnected)) = seen.link else {
        panic!("the first link is closed as disconnected: {:?}", seen.link);
    };
    let [record] = relays(&home).try_into().unwrap();
    assert_eq!(record.name, "buildbox");
    assert_eq!(record.address, typed, "the address is kept as typed");
    assert_eq!(
        record.relay_public_key.as_bytes(),
        relay.identity.public().as_bytes()
    );
    assert_eq!(record.public_key.as_bytes(), hub.key());
    let own = StaticKey::from_private(*record.private_key.expose());
    assert_eq!(
        own.public().as_bytes(),
        hub.key(),
        "the stored keypair is whole"
    );
    assert!(!record.disconnected);
    assert_eq!(record.paired_at, day.as_secs());
    assert_eq!(record.last_linked_at, Some(record.paired_at));
}

/// Keeps tracing from deciding a callsite's interest by one thread's
/// dispatcher alone: while only one is registered, a callsite another
/// test's thread meets first would take that thread's interest, none.
fn apart() {
    static SECOND: std::sync::OnceLock<tracing::Dispatch> = std::sync::OnceLock::new();
    SECOND.get_or_init(|| tracing::Dispatch::new(tracing::subscriber::NoSubscriber::default()));
    tracing::callsite::rebuild_interest_cache();
}

/// What `pair` logs while it pairs.
fn logged_pairing(home: &HomeLayout, address: &str, pin: &Pin) -> String {
    let log = climon2_platform::logging::LogFile::general(home.root()).unwrap();
    let dispatch = log.dispatch(Some("trace")).unwrap();
    let _ = tracing::dispatcher::with_default(&dispatch, || {
        apart();
        pair(home, address, pin)
    });
    std::fs::read_to_string(log.path()).unwrap()
}

/// LOG-06 (R14, R16): a pairing's result is logged, with the relay's name
/// and fingerprint when it paired and why when it did not; the PIN never
/// is.
#[test]
fn log_06_a_pairings_result_is_logged_without_its_pin() {
    let (_directory, home) = home();
    let (relay, pin) = invited("buildbox");
    let address = relay.address.to_string();
    let logged = logged_pairing(&home, &address, &pin);
    let fingerprint = relay.identity.public().fingerprint();
    assert!(
        logged.contains(&format!(
            "relay paired relay=\"buildbox\" fingerprint=\"{fingerprint}\" named=\"{address}\""
        )),
        "{logged}"
    );
    let digits: String = pin
        .to_string()
        .chars()
        .filter(char::is_ascii_digit)
        .collect();
    assert!(
        !logged.contains(&digits) && !logged.contains(&pin.to_string()),
        "{logged}"
    );

    let (_directory, home) = self::home();
    // Held to the end: a port let go could be given to another test's relay,
    // which would answer the dial (#1180).
    let nothing = climon2_test_net::Refusing::bind();
    let address = nothing.address().to_string();
    let logged = logged_pairing(&home, &address, &pin);
    assert!(logged.contains("INFO"), "{logged}");
    assert!(
        logged.contains(&format!("relay not paired named=\"{address}\" unpaired=")),
        "{logged}"
    );
}

/// P15-16 (PAIR-01): each pairing makes a fresh keypair. Pairing again with
/// a relay already recorded replaces its record; another relay gets one of
/// its own.
#[test]
fn each_pairing_makes_a_fresh_keypair_and_replaces_only_its_relays_record() {
    let (_directory, home) = home();
    let (mut first, pin) = invited("buildbox");
    pair(&home, &first.address.to_string(), &pin).unwrap();
    first.seen();
    let [before] = relays(&home).try_into().unwrap();
    let mut again = TestRelay::with_identity("buildbox", first.identity.clone());
    again.serve(first.identity.clone());
    let pin = again.invitations.mint(now(), &mut System);
    pair(&home, &again.address.to_string(), &pin).unwrap();
    again.seen();
    let [replaced] = relays(&home).try_into().unwrap();
    assert_eq!(replaced.relay_public_key, before.relay_public_key);
    assert_ne!(replaced.public_key, before.public_key, "a fresh keypair");
    assert_eq!(replaced.address, again.address.to_string());
    let (mut other, pin) = invited("laptop");
    pair(&home, &other.address.to_string(), &pin).unwrap();
    other.seen();
    let records = relays(&home);
    assert_eq!(records.len(), 2);
    assert_eq!(records[0].public_key, replaced.public_key, "{records:?}");
    assert_ne!(records[1].public_key, replaced.public_key);
}

/// P25, CM24 (PAIR-04): a relay nobody can reach.
#[test]
fn an_unreachable_relay_is_named_as_such_and_nothing_is_stored() {
    let (_directory, home) = home();
    // Held to the end: a port let go could be given to another test's relay,
    // which would answer the dial (#1180).
    let nothing = climon2_test_net::Refusing::bind();
    let address = nothing.address().to_string();
    let refused = pair(&home, &address, &pin("12345678")).unwrap_err();
    assert!(matches!(refused, Unpaired::Unreachable(..)), "{refused:?}");
    assert!(
        refused
            .to_string()
            .starts_with(&format!("cannot reach the relay at {address}: ")),
        "{refused}"
    );
    assert!(relays(&home).is_empty());
}

/// P25, CM24 (PAIR-04): a relay whose user has opened no invitation.
#[test]
fn a_relay_with_no_invitation_open_is_named_as_such() {
    let (_directory, home) = home();
    let mut relay = TestRelay::named("buildbox");
    let identity = relay.identity.clone();
    relay.serve(identity);
    let address = relay.address.to_string();
    let refused = pair(&home, &address, &pin("12345678")).unwrap_err();
    assert!(
        matches!(refused, Unpaired::Refused(_, Refusal::NoInvitation)),
        "{refused:?}"
    );
    assert_eq!(
        refused.to_string(),
        format!("the relay at {address} has no link invitation open")
    );
    assert_eq!(relay.seen().paired, Invitation::None);
    assert!(relays(&home).is_empty());
}

/// P25, CM24 (PAIR-04): the wrong PIN fails the pairing and pins nothing.
#[test]
fn a_wrong_pin_fails_the_pairing() {
    let (_directory, home) = home();
    let (mut relay, pin) = invited("buildbox");
    let mut wrong = pin.to_string().into_bytes();
    let last = wrong.last_mut().unwrap();
    *last = b'0' + (*last - b'0' + 1) % 10;
    let wrong = String::from_utf8(wrong).unwrap();
    let address = relay.address.to_string();
    let refused = pair(&home, &address, &self::pin(&wrong)).unwrap_err();
    assert!(
        matches!(refused, Unpaired::Refused(_, Refusal::Failed)),
        "{refused:?}"
    );
    assert_eq!(
        refused.to_string(),
        format!("pairing with the relay at {address} failed: wrong PIN or interference")
    );
    let Invitation::Live { attempts_left, .. } = relay.seen().paired else {
        panic!("a failed run leaves the invitation live");
    };
    assert_eq!(attempts_left, 2);
    assert!(relays(&home).is_empty());
}

/// P20, PAIR-01: "paired" only once the first pinned-key link succeeds. A
/// relay that pairs and then links with another key than the one it handed
/// over is not paired with, and nothing is recorded.
#[test]
fn a_relay_whose_first_link_fails_is_not_paired_with() {
    let (_directory, home) = home();
    let mut relay = TestRelay::named("buildbox");
    relay.serve(key());
    let pin = relay.invitations.mint(now(), &mut System);
    let address = relay.address.to_string();
    let refused = pair(&home, &address, &pin).unwrap_err();
    assert!(
        matches!(refused, Unpaired::Refused(_, Refusal::FirstLink)),
        "{refused:?}"
    );
    assert_eq!(
        refused.to_string(),
        format!("pairing with the relay at {address} failed: its first link did not succeed")
    );
    assert!(matches!(relay.seen().paired, Invitation::Paired(_)));
    assert!(relays(&home).is_empty());
}

/// ST5, CM20: a damaged store fails the command before anything is dialled.
#[test]
fn a_damaged_store_fails_before_anything_is_dialled() {
    let (_directory, home) = home();
    KeyStore::open(&home.links())
        .unwrap()
        .store("relays.json", b"{broken")
        .unwrap();
    let relay = TestRelay::named("buildbox");
    let pin = relay.invitations.mint(now(), &mut System);
    let refused = pair(&home, &relay.address.to_string(), &pin).unwrap_err();
    assert!(matches!(refused, Unpaired::Store(_)), "{refused:?}");
    assert!(
        refused
            .to_string()
            .starts_with("damaged pairing file relays.json"),
        "{refused}"
    );
    let Invitation::Live { attempts_left, .. } = relay.invitations.invitation(now()) else {
        panic!("the invitation is untouched");
    };
    assert_eq!(attempts_left, 3);
}

/// R16 (hostile names): a relay's suggested name keeps no control
/// character, whether recorded or reported.
///
/// LOG-07 (Monitor): a suggested name is recorded without control characters.
#[test]
fn a_suggested_name_keeps_no_control_character() {
    let (_directory, home) = home();
    let (mut relay, pin) = invited("build\x1b[2Jbox\n");
    let paired = pair(&home, &relay.address.to_string(), &pin).unwrap();
    relay.seen();
    assert_eq!(paired.name, "build[2Jbox");
    assert_eq!(relays(&home)[0].name, "build[2Jbox");
}

/// LOG-07 (R16): a relay's suggested name holding an escape sequence and a
/// control character, at the 64 bytes a pairing carries at most, is
/// recorded and logged, at trace level, with its control characters
/// removed; the name as sent is in the log neither raw nor escaped.
#[test]
fn log_07_a_suggested_name_is_logged_without_its_control_characters() {
    let (_directory, home) = home();
    let sent = format!("\x1b]2;PWN\x07{}", "y".repeat(56));
    assert_eq!(sent.len(), 64);
    let (relay, pin) = invited(&sent);
    let logged = logged_pairing(&home, &relay.address.to_string(), &pin);
    let shown = format!("]2;PWN{}", "y".repeat(56));
    assert!(
        logged.contains(&format!("relay paired relay=\"{shown}\"")),
        "{logged}"
    );
    let controls: Vec<char> = logged
        .chars()
        .filter(|character| character.is_control() && !matches!(character, '\n' | '\r'))
        .collect();
    assert_eq!(controls, Vec::<char>::new(), "{logged}");
    assert!(!logged.contains("\\u{1b}]2;PWN"), "{logged}");
    assert_eq!(relays(&home)[0].name, shown);
}

/// REV-02 and V15-16: a relay that shares no link revision is named as
/// incompatible, with both lists and the machine to upgrade: this one, as
/// the relay's newest revision is the newer. Nothing is remembered, and
/// the invitation keeps all its attempts, since no PIN was tested (V18).
#[test]
fn a_relay_sharing_no_link_revision_is_named_as_incompatible() {
    let (_directory, home) = home();
    let mut relay = TestRelay::named("buildbox");
    let identity = relay.identity.clone();
    relay.serve_revisions(identity, Revisions::new(&[2, 3]).unwrap());
    let pin = relay.invitations.mint(now(), &mut System);
    let address = relay.address.to_string();
    let refused = pair(&home, &address, &pin).unwrap_err();
    assert_eq!(
        refused.to_string(),
        format!(
            "pairing with the relay at {address} failed: it shares no link revision \
             with this monitor (relay 2, 3; monitor 1): upgrade climon2 on this machine"
        )
    );
    relay.seen();
    assert!(relays(&home).is_empty());
    let Invitation::Live { attempts_left, .. } = relay.invitations.invitation(now()) else {
        panic!("the invitation is untouched");
    };
    assert_eq!(attempts_left, 3);
}

/// Pairs `home` with `relay` by its address, and gives the record kept.
fn paired_with(home: &HomeLayout, relay: &mut TestRelay) -> pairing::Relay {
    let identity = relay.identity.clone();
    relay.serve(identity);
    let pin = relay.invitations.mint(now(), &mut System);
    pair(home, &relay.address.to_string(), &pin).unwrap();
    relay.seen();
    let kept = relays(home);
    let key = relay.identity.public();
    let ours = |record: &&pairing::Relay| record.relay_public_key.as_bytes() == key.as_bytes();
    kept.iter().find(ours).unwrap().clone()
}

/// Renames the relays `home` remembers, in the order they were paired, as
/// the user's own names, and marks the first forgotten by its relay.
fn rename(home: &HomeLayout, names: &[&str]) {
    let store = KeyStore::open(&home.links()).unwrap();
    let mut kept = pairing::load_relays(&store).unwrap();
    for (record, name) in relays(home).into_iter().zip(names) {
        let mut record = record;
        record.name = (*name).to_owned();
        kept.insert(record).unwrap();
    }
    let mut first = kept.records()[0].clone();
    first.forgotten_by_relay = true;
    kept.insert(first).unwrap();
    pairing::save_relays(&store, &kept).unwrap();
}

/// PAIR-09 (CM8, CM13, ST8): `pair <relay>` pairs again with a remembered
/// relay, by its exact name or by the start of its key fingerprint (case
/// and separators ignored), with only a PIN: it dials the remembered
/// address and keeps the user's name, with a fresh keypair and no mark
/// that the relay forgot it.
#[test]
fn pair_09_pairing_again_by_name_or_fingerprint_keeps_the_name_and_address() {
    let (_directory, home) = home();
    let mut relay = TestRelay::named("buildbox");
    let before = paired_with(&home, &mut relay);
    rename(&home, &["yak"]);
    let print = relay.identity.public().fingerprint();
    let typed = print[..9].to_uppercase().replace(':', "-");
    for named in ["yak", typed.as_str()] {
        let identity = relay.identity.clone();
        relay.serve(identity);
        let pin = relay.invitations.mint(now(), &mut System);
        let paired = pair(&home, named, &pin).unwrap();
        assert_eq!(
            paired,
            Paired {
                name: "yak".to_owned(),
                fingerprint: print.clone(),
                relay: relay.identity.public(),
                suggested: "buildbox".to_owned(),
                taken: None,
                known: true,
            },
            "{named}"
        );
        relay.seen();
        let [again] = relays(&home).try_into().unwrap();
        assert_eq!(again.name, "yak");
        assert_eq!(again.address, before.address);
        assert_eq!(again.relay_public_key, before.relay_public_key);
        assert_ne!(again.public_key, before.public_key, "a fresh keypair");
        assert!(!again.forgotten_by_relay);
        assert!(!again.disconnected);
        rename(&home, &["yak"]);
    }
}

/// PAIR-09 (CM14): pairing by address with a relay already remembered
/// replaces its record and keeps the user's name; the address is the one
/// that reached it.
///
/// HOME-08 (spec #705, M4): when the home last linked never moves
/// backwards, so a later time the replaced record held is kept.
#[test]
fn pair_09_pairing_by_address_with_a_known_relay_keeps_the_users_name() {
    let (_directory, home) = home();
    let mut relay = TestRelay::named("buildbox");
    let first = paired_with(&home, &mut relay);
    assert_eq!(first.last_linked_at, Some(first.paired_at));
    rename(&home, &["yak"]);
    let later = first.paired_at + 86_400;
    let store = KeyStore::open(&home.links()).unwrap();
    let mut kept = pairing::load_relays(&store).unwrap();
    let mut linked = kept.records()[0].clone();
    linked.last_linked_at = Some(later);
    kept.insert(linked).unwrap();
    pairing::save_relays(&store, &kept).unwrap();
    let identity = relay.identity.clone();
    relay.serve(identity);
    let pin = relay.invitations.mint(now(), &mut System);
    let typed = format!("localhost:{}", relay.address.port());
    assert_eq!(pair(&home, &typed, &pin).unwrap().name, "yak");
    relay.seen();
    let [again] = relays(&home).try_into().unwrap();
    assert_eq!(
        (again.name.as_str(), again.address.as_str()),
        ("yak", typed.as_str())
    );
    assert!(!again.forgotten_by_relay);
    assert_eq!(again.last_linked_at, Some(later));
}

/// CM8: an argument that is one relay's name and another's fingerprint
/// prefix names the first; one that names two relays names neither, fails
/// before anything is dialled and lists both.
#[test]
fn a_name_wins_and_an_ambiguous_prefix_names_nobody() {
    let (_directory, home) = home();
    let (mut first, mut second) = (TestRelay::named("one"), TestRelay::named("two"));
    paired_with(&home, &mut first);
    paired_with(&home, &mut second);
    let print = second.identity.public().fingerprint();
    rename(&home, &[&print[..4], "two"]);
    let identity = first.identity.clone();
    first.serve(identity);
    let pin = first.invitations.mint(now(), &mut System);
    let paired = pair(&home, &print[..4], &pin).unwrap();
    assert_eq!(paired.fingerprint, first.identity.public().fingerprint());
    first.seen();

    rename(&home, &["box", "box"]);
    let unpaired = pair(&home, "box", &pin).unwrap_err();
    assert!(
        matches!(unpaired, Unpaired::Named(Unnamed::Several(..))),
        "{unpaired:?}"
    );
    assert_eq!(
        unpaired.to_string(),
        format!(
            "box names more than one relay: box ({}), box ({print})",
            first.identity.public().fingerprint()
        )
    );
    let unnamed = links::forget(&home, "box").unwrap_err();
    assert_eq!(unnamed.to_string(), unpaired.to_string());
    assert_eq!(relays(&home).len(), 2, "nothing is forgotten");
}

/// CM16-17, STO-04 (ST9): `forget <relay>` deletes the record of the relay
/// it names, with its keypair, and keeps every other; it dials nothing.
#[test]
fn sto_04_forgetting_a_relay_deletes_its_record_and_keypair() {
    let (_directory, home) = home();
    let (mut first, mut second) = (TestRelay::named("one"), TestRelay::named("two"));
    paired_with(&home, &mut first);
    let kept = paired_with(&home, &mut second);
    links::forget(&home, "one").unwrap();
    let [left] = relays(&home).try_into().unwrap();
    assert_eq!(left.public_key, kept.public_key);
    let print = second.identity.public().fingerprint();
    links::forget(&home, &print.replace(':', "")).unwrap();
    assert!(relays(&home).is_empty());
}

/// LOG-06 (R14): forgetting is logged with the relay's name and
/// fingerprint, and a forget that names none with why.
#[test]
fn log_06_a_forget_is_logged_by_name_and_fingerprint() {
    let (_directory, home) = home();
    let mut relay = TestRelay::named("one");
    paired_with(&home, &mut relay);
    let print = relay.identity.public().fingerprint();
    let logged = |relay: &str| {
        let log = climon2_platform::logging::LogFile::general(home.root()).unwrap();
        let dispatch = log.dispatch(Some("trace")).unwrap();
        let _ = tracing::dispatcher::with_default(&dispatch, || {
            apart();
            links::forget(&home, relay)
        });
        std::fs::read_to_string(log.path()).unwrap()
    };
    let log = logged("one");
    let forgotten = format!("relay forgotten relay=\"one\" fingerprint=\"{print}\"");
    assert!(log.contains(&forgotten), "{log}");
    let log = logged("one");
    assert!(
        log.contains("relay not forgotten named=\"one\" unnamed="),
        "{log}"
    );
}

/// CM8, CM20: forgetting a relay nobody names, or one an ambiguous
/// argument names, fails and changes nothing; so does a damaged store.
#[test]
fn forgetting_needs_one_relay_and_a_store_that_can_be_read() {
    let (_directory, home) = home();
    let unnamed = links::forget(&home, "buildbox").unwrap_err();
    assert!(matches!(unnamed, Unnamed::None(_)), "{unnamed:?}");
    assert!(
        !home.links().join("relays.json").exists(),
        "a failed forget writes nothing"
    );
    let mut relay = TestRelay::named("buildbox");
    paired_with(&home, &mut relay);
    let unnamed = links::forget(&home, "laptop").unwrap_err();
    assert!(matches!(unnamed, Unnamed::None(_)), "{unnamed:?}");
    assert_eq!(
        unnamed.to_string(),
        "no remembered relay is named laptop or has a key fingerprint starting with it"
    );
    let unnamed = links::forget(&home, "zz").unwrap_err();
    assert!(matches!(unnamed, Unnamed::None(_)), "{unnamed:?}");
    // Separators alone are no fingerprint prefix, so they name nobody.
    let unnamed = links::forget(&home, ":- ").unwrap_err();
    assert!(matches!(unnamed, Unnamed::None(_)), "{unnamed:?}");
    assert_eq!(relays(&home).len(), 1);
    KeyStore::open(&home.links())
        .unwrap()
        .store("relays.json", b"{broken")
        .unwrap();
    let unnamed = links::forget(&home, "buildbox").unwrap_err();
    assert!(matches!(unnamed, Unnamed::Store(_)), "{unnamed:?}");
    assert!(
        unnamed
            .to_string()
            .starts_with("damaged pairing file relays.json")
    );
}

/// Steps `monitor` until it reports what a link action came to.
/// Does `work` while stepping `monitor`, as its consumer would: the
/// monitor follows the store, and starts a relay's link, only as it is
/// stepped (#788).
fn stepped<T: Send>(monitor: &mut climon2_monitor::Monitor, work: impl FnOnce() -> T + Send) -> T {
    thread::scope(|scope| {
        let working = scope.spawn(work);
        common::give_up::wait_for("the work to finish", || {
            if working.is_finished() {
                return Some(());
            }
            monitor.step(&climon2_monitor::System, &common::Fake);
            None
        });
        working.join().unwrap()
    })
}

/// Steps `monitor` until `done` holds of it.
fn stepped_until(
    monitor: &mut climon2_monitor::Monitor,
    done: impl Fn(&climon2_monitor::Monitor) -> bool,
) {
    let reached = common::give_up::poll_for(|| {
        if done(monitor) {
            return Some(());
        }
        monitor.step(&climon2_monitor::System, &common::Fake);
        None
    });
    assert!(reached.is_some(), "{:?}", monitor.relays());
}

fn news(monitor: &mut climon2_monitor::Monitor) -> climon2_monitor::LinkNews {
    common::give_up::wait_for("news of the link action", || {
        let events = monitor.step(&climon2_monitor::System, &common::Fake);
        events.into_iter().find_map(|event| match event {
            climon2_monitor::Event::Link(news) => Some(news),
            _ => None,
        })
    })
}

/// PAIR-01 and PAIR-09 from the links dialog (#474, items 6, 8 and 9;
/// CM12): a running monitor pairs, off its consumer's thread, with a relay
/// whose suggested name another relay has. The relay is remembered under
/// the first free suffix, reported with the name it suggested and its
/// fingerprint, listed at once, and named in the machine column.
#[test]
fn pair_09_a_dialog_pairing_takes_the_first_free_suffix_and_lists_the_relay() {
    use climon2_monitor::{Action, LinkNews, Linking};
    let (_directory, home) = home();
    let other = common::TestRelay::new();
    let (taken, _) = common::record(&other, "buildbox");
    common::remember(home.root(), &[taken]);
    let mut monitor = common::started(home.root());
    let (mut relay, pin) = invited("buildbox");
    let address = relay.address.to_string();
    let asked = Action::Link(Linking::Pair {
        address: address.clone(),
        pin,
        transport: None,
    });
    monitor.act(asked, common::now(), &common::Fake);

    let LinkNews::Paired(paired) = news(&mut monitor) else {
        panic!("the relay pairs");
    };
    assert_eq!(
        paired,
        Paired {
            name: "buildbox-2".to_owned(),
            fingerprint: relay.identity.public().fingerprint(),
            relay: relay.identity.public(),
            suggested: "buildbox".to_owned(),
            taken: Some("buildbox".to_owned()),
            known: false,
        }
    );
    let seen = relay.seen();
    assert!(matches!(seen.paired, Invitation::Paired(_)));
    // Listed from the look its record asks for at once (#788).
    stepped_until(&mut monitor, |monitor| monitor.relays().len() == 2);
    let listed: Vec<_> = monitor
        .relays()
        .into_iter()
        .map(|relay| relay.name)
        .collect();
    assert_eq!(listed, ["buildbox", "buildbox-2"]);
    let names: Vec<_> = relays(&home).into_iter().map(|relay| relay.name).collect();
    assert_eq!(names, ["buildbox", "buildbox-2"]);
    assert_eq!(monitor.relays()[1].address, address);
    // The new relay's link is held at once: its thread dials it.
    let listener = Arc::clone(&relay.listener);
    let dialled = stepped(&mut monitor, || listener.accept(WAIT).is_ok());
    assert!(dialled, "the new relay is dialled");
    common::leave(&mut monitor);
}

/// PAIR-09 from the links dialog (#474, item 10): pairing again, in a
/// running monitor, with a relay that forgot it keeps the relay's one
/// entry, its name and its link thread, and dials it at once with the new
/// pairing.
#[test]
fn pair_09_a_dialog_pairing_again_keeps_the_relays_one_entry_and_dials_it() {
    use climon2_monitor::{Action, LinkNews, Linking};
    let (_directory, home) = home();
    let mut relay = TestRelay::named("buildbox");
    paired_with(&home, &mut relay);
    rename(&home, &["yak"]);
    let mut monitor = common::started(home.root());
    assert_eq!(monitor.relays()[0].state, "Pair again");
    let value = monitor.relays()[0].value;
    assert_eq!(value, Some(climon2_monitor::SessionState::PairAgain));
    let identity = relay.identity.clone();
    relay.serve(identity);
    let pin = relay.invitations.mint(now(), &mut System);
    let address = relay.address.to_string();
    let asked = Action::Link(Linking::Pair {
        address,
        pin,
        transport: None,
    });
    monitor.act(asked, common::now(), &common::Fake);
    let LinkNews::Paired(paired) = news(&mut monitor) else {
        panic!("the relay pairs again");
    };
    assert!(paired.known);
    assert_eq!(paired.name, "yak");
    relay.seen();
    // Followed from the look its record asks for at once (#788).
    stepped_until(&mut monitor, |monitor| {
        monitor.relays()[0].state != "Pair again"
    });
    let listed = monitor.relays();
    let shown: Vec<_> = listed
        .iter()
        .map(|relay| (relay.name.as_str(), relay.state))
        .collect();
    assert_eq!(shown, [("yak", "Dialling")], "one entry, dialled at once");
    let [record] = relays(&home).try_into().unwrap();
    assert!(!record.forgotten_by_relay);
    // Its one link thread dials it, and holds that dial; no second thread
    // dials beside it.
    let listener = Arc::clone(&relay.listener);
    let _dialled = stepped(&mut monitor, || listener.accept(WAIT).unwrap());
    let second = stepped(&mut monitor, || {
        listener.accept(Duration::from_millis(1500))
    });
    assert!(second.is_err(), "one thread dials the relay");
    common::leave(&mut monitor);
}

/// Whether `relay`'s invitation is untouched, all its attempts left: no
/// pairing was tried.
fn untouched(relay: &TestRelay) -> bool {
    matches!(
        relay.invitations.invitation(now()),
        Invitation::Live {
            attempts_left: 3,
            ..
        }
    )
}

/// PAIR-09 (CM12): with no `--name`, a relay whose suggested name another
/// relay already has is remembered under the first free suffix, and the
/// pairing says which name was taken. The command never asks for a name.
#[test]
fn pair_09_a_suggested_name_already_taken_gets_the_first_free_suffix() {
    let (_directory, home) = home();
    let mut first = TestRelay::named("buildbox");
    paired_with(&home, &mut first);
    let (mut second, pin) = invited("buildbox");
    let paired = pair(&home, &second.address.to_string(), &pin).unwrap();
    second.seen();
    assert_eq!(
        paired,
        Paired {
            name: "buildbox-2".to_owned(),
            fingerprint: second.identity.public().fingerprint(),
            relay: second.identity.public(),
            suggested: "buildbox".to_owned(),
            taken: Some("buildbox".to_owned()),
            known: false,
        }
    );
    let (mut third, pin) = invited("buildbox");
    let paired = pair(&home, &third.address.to_string(), &pin).unwrap();
    third.seen();
    assert_eq!(paired.name, "buildbox-3");
    let names: Vec<_> = relays(&home).into_iter().map(|relay| relay.name).collect();
    assert_eq!(names, ["buildbox", "buildbox-2", "buildbox-3"]);
    // Pairing again keeps the relay its own name, which is no clash.
    let identity = second.identity.clone();
    second.serve(identity);
    let pin = second.invitations.mint(now(), &mut System);
    let again = pair(&home, &second.address.to_string(), &pin).unwrap();
    second.seen();
    assert_eq!((again.name.as_str(), again.known), ("buildbox-2", true));
}

/// PAIR-09 (#1199): a relay that suggests `local`, which is what the
/// monitor calls this machine, or a name of which nothing shows, is
/// remembered as `relay`, with the first free suffix when another relay
/// has that. It is then taken as the name suggested, so that the naming
/// form offers one that can be kept.
#[test]
fn pair_09_a_suggested_name_no_relay_can_have_becomes_relay() {
    let (_directory, home) = home();
    let suggested = [
        "local",
        " LOCAL\x07 ",
        "lo\u{200b}cal",
        "",
        " \x07 ",
        "\u{200b}",
    ];
    let expected = [
        "relay", "relay-2", "relay-3", "relay-4", "relay-5", "relay-6",
    ];
    for (sent, name) in suggested.into_iter().zip(expected) {
        let (mut relay, pin) = invited(sent);
        let paired = pair(&home, &relay.address.to_string(), &pin).unwrap();
        relay.seen();
        assert_eq!(
            (paired.name.as_str(), paired.suggested.as_str()),
            (name, "relay"),
            "{sent:?}"
        );
    }
    let names: Vec<_> = relays(&home).into_iter().map(|relay| relay.name).collect();
    assert_eq!(names, expected);
}

/// CM12, R16: a suffix keeps the name within 64 bytes, shortening the
/// suggested name, never a character in half.
#[test]
fn pair_09_a_suffix_keeps_the_name_within_64_bytes() {
    let (_directory, home) = home();
    let long = "é".repeat(32);
    let mut first = TestRelay::named(&long);
    assert_eq!(paired_with(&home, &mut first).name, long);
    let (mut second, pin) = invited(&long);
    let paired = pair(&home, &second.address.to_string(), &pin).unwrap();
    second.seen();
    assert_eq!(paired.name, format!("{}-2", "é".repeat(31)));
}

/// CM11, CM14 (PAIR-09): `--name` remembers the relay under that name, a
/// new one or one already remembered, whatever it suggested.
#[test]
fn pair_09_a_name_given_is_the_name_remembered() {
    let (_directory, home) = home();
    let (mut relay, pin) = invited("buildbox");
    let paired = pair_named(&home, &relay.address.to_string(), "yak", &pin).unwrap();
    relay.seen();
    assert_eq!((paired.name.as_str(), paired.known), ("yak", false));
    assert_eq!(relays(&home)[0].name, "yak");
    let identity = relay.identity.clone();
    relay.serve(identity);
    let pin = relay.invitations.mint(now(), &mut System);
    let paired = pair_named(&home, "yak", "ox", &pin).unwrap();
    relay.seen();
    assert_eq!(paired.name, "ox");
    let [record] = relays(&home).try_into().unwrap();
    assert_eq!(record.name, "ox");
    // Its own name is no clash when pairing again with it.
    let identity = relay.identity.clone();
    relay.serve(identity);
    let pin = relay.invitations.mint(now(), &mut System);
    assert_eq!(pair_named(&home, "ox", "ox", &pin).unwrap().name, "ox");
    relay.seen();
}

/// CM11 (PAIR-09): a `--name` another relay has, and one no relay can
/// have, fail before anything is dialled, so the invitation keeps every
/// attempt.
#[test]
fn pair_09_a_name_in_use_or_unfit_fails_before_anything_is_dialled() {
    let (_directory, home) = home();
    let mut first = TestRelay::named("buildbox");
    paired_with(&home, &mut first);
    let second = TestRelay::named("laptop");
    let pin = second.invitations.mint(now(), &mut System);
    let address = second.address.to_string();
    let refused = pair_named(&home, &address, "buildbox", &pin).unwrap_err();
    assert!(
        matches!(refused, Unpaired::Named(Unnamed::Name(_))),
        "{refused:?}"
    );
    assert_eq!(
        refused.to_string(),
        "another relay is already named buildbox"
    );
    let refused = pair_named(&home, &address, " \t ", &pin).unwrap_err();
    assert_eq!(refused.to_string(), "a relay needs a name");
    let refused = pair_named(&home, &address, "Local", &pin).unwrap_err();
    assert_eq!(
        refused.to_string(),
        "a relay cannot be named local: that name is this machine's"
    );
    // Taken as an edit takes it: spaces and control characters go first.
    let refused = pair_named(&home, &address, " build\x07box ", &pin).unwrap_err();
    assert_eq!(
        refused.to_string(),
        "another relay is already named buildbox"
    );
    assert!(untouched(&second));
    assert_eq!(relays(&home).len(), 1);
}

/// CM11 (PAIR-09): a store already holding 64 relays fails a new pairing
/// before anything is dialled, but pairing again with one of them still
/// dials.
#[test]
fn pair_09_a_full_store_fails_before_anything_is_dialled_unless_pairing_again() {
    let (_directory, home) = home();
    let mut known = TestRelay::named("buildbox");
    let record = paired_with(&home, &mut known);
    let store = KeyStore::open(&home.links()).unwrap();
    let mut full = pairing::load_relays(&store).unwrap();
    for byte in 1..pairing::MAX_PAIRINGS {
        let mut other = record.clone();
        other.name = format!("relay {byte}");
        other.relay_public_key = pairing::PublicKey::new([u8::try_from(byte).unwrap(); 32]);
        full.insert(other).unwrap();
    }
    pairing::save_relays(&store, &full).unwrap();
    let another = TestRelay::named("laptop");
    let pin = another.invitations.mint(now(), &mut System);
    let refused = pair(&home, &another.address.to_string(), &pin).unwrap_err();
    assert!(matches!(refused, Unpaired::Store(_)), "{refused:?}");
    assert_eq!(
        refused.to_string(),
        "this monitor already remembers 64 relays"
    );
    assert!(untouched(&another));

    let identity = known.identity.clone();
    known.serve(identity);
    let pin = known.invitations.mint(now(), &mut System);
    pair(&home, "buildbox", &pin).unwrap();
    known.seen();
    assert_eq!(relays(&home).len(), pairing::MAX_PAIRINGS);
}

/// PAIR-09 (owner decision, 2026-11-29): a relay that already remembers as
/// many hub monitors as it can refuses the pairing as full once this hub
/// monitor has proved the PIN. Nothing is remembered and no link is
/// dialled; the failure says what to do on the relay.
#[test]
fn pair_09_a_full_relay_refuses_with_its_own_reason() {
    let (_directory, home) = home();
    let (mut relay, pin) = invited("buildbox");
    relay.invitations.set_full(true);
    let address = relay.address.to_string();
    let refused = pair(&home, &address, &pin).unwrap_err();
    assert!(
        matches!(refused, Unpaired::Refused(_, Refusal::Full)),
        "{refused:?}"
    );
    assert_eq!(
        refused.to_string(),
        format!("the relay at {address} remembers too many hub monitors: forget one there")
    );
    assert_eq!(
        relay.seen().paired,
        Invitation::Live {
            expires: match relay.invitations.invitation(now()) {
                Invitation::Live { expires, .. } => expires,
                other => panic!("the invitation stays live: {other:?}"),
            },
            attempts_left: 3,
        }
    );
    assert!(relays(&home).is_empty());
}

/// PAIR-09 (CM12): a name given that another relay takes while the pairing
/// goes on, which can wait for the user (#2402), is not given twice. The
/// relay has paired by then, so it is remembered, with the first free
/// suffix.
#[test]
fn pair_09_a_name_taken_during_the_pairing_gets_the_first_free_suffix() {
    let (_directory, home) = home();
    let (mut relay, pin) = invited("buildbox");
    let planned = links::plan(&home, &relay.address.to_string(), Some("yak"), None).unwrap();
    let mut other = TestRelay::named("yak");
    paired_with(&home, &mut other);

    let paired = planned.pair(
        &pin,
        Greeting::starting(LARGEST_RECORD),
        &climon2_monitor::System,
    );
    let paired = paired.unwrap();
    relay.seen();
    assert_eq!(paired.name, "yak-2");
    assert_eq!(paired.taken.as_deref(), Some("yak"));
    let names: Vec<_> = relays(&home).into_iter().map(|relay| relay.name).collect();
    assert_eq!(names, ["yak", "yak-2"]);
}
