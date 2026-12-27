//! #2399 (TLK-01 to TLK-04 and TLK-07, Host): a hub monitor dials a relay
//! whose record names a transport plugin where that plugin says, through
//! the monitor library's own interface. The plugins are stand-ins in
//! memory (`transport/plugins.rs`), no process is started, and the
//! monitor's links run on a clock the test moves by hand. Relays made from
//! the link code listen on loopback.
//!
//! The 10-second connect bound and the 30-second handshake deadline of
//! each candidate are proven on that clock where a pass is made
//! (`src/remote/hold/pass.rs`), whatever its candidates come from.

mod common;
#[path = "transport/owner.rs"]
mod owner;
#[allow(dead_code, reason = "the pairing suite uses the rest (#2402)")]
#[path = "transport/plugins.rs"]
mod plugins;
#[path = "transport/prompts.rs"]
mod prompts;
#[path = "transport/redial.rs"]
mod redial;
#[path = "transport/shown.rs"]
mod shown;
/// #2403: a relay only its plugin can reach, while that is not loaded.
#[path = "transport/unloaded.rs"]
mod unloaded;

use climon2_core::{pairing::Relay, plugin::PluginName};
use climon2_link::{Ended, Link, Opening, PublicKey, RelayClose, Revisions};
use climon2_monitor::{Action, Change, LinkState, Linking, Monitor, System as Clock, Transports};
use common::*;
use plugins::{Plugins, Says};
use serde_json::{Value, json};
use std::{path::PathBuf, sync::Arc, time::Duration};

/// No jitter, a first delay of 1 second and a cap of 8.
const STEADY: &str =
    "monitor.limits.retry = { initial_ms = 1000, cap_ms = 8000, jitter_percent = 0 }";
/// The wait for a plugin's answer, as the links' clock hears it kept.
const RESOLVE: &str = "resolve wait";
const SECOND: Duration = Duration::from_secs(1);
/// How long until a relay that needs its transport has it looked at again.
const MINUTE: Duration = Duration::from_secs(60);
const MILLISECOND: Duration = Duration::from_millis(1);
/// A stored address that only a plugin can turn into somewhere to dial.
const TRANSPORT_ADDRESS: &str = "tunnel-7f3a.euw";

/// The record of `relay` as `name`, stored at `address` and reached through
/// the plugin `transport`, with this monitor's key for it.
fn through(relay: &TestRelay, name: &str, address: &str, transport: &str) -> (Relay, PublicKey) {
    let (stored, own) = record(relay, name);
    let stored = Relay {
        address: address.to_owned(),
        transport: PluginName::parse(transport),
        ..stored
    };
    (stored, own.public())
}

/// A hub monitor whose plugins are `plugins`, on a clock the test moves.
struct Hub {
    /// Its home's folder, unless it shares another monitor's.
    _directory: Option<climon2_test_home::TempHome>,
    root: PathBuf,
    monitor: Monitor,
    clock: Manual,
    plugins: Plugins,
}

impl Hub {
    /// A monitor that remembers `relays` in a home with each of
    /// `installed` in its `plugins` folder, the plugins being `plugins`,
    /// after `prepare` has had the home.
    fn prepared(
        relays: &[Relay],
        installed: &[&str],
        plugins: Plugins,
        prepare: impl FnOnce(&std::path::Path),
    ) -> Self {
        let (directory, root) = home();
        for name in installed {
            Plugins::install(&root, name);
        }
        prepare(&root);
        remember(&root, relays);
        let hub = Self::in_home(root, plugins);
        Self {
            _directory: Some(directory),
            ..hub
        }
    }

    /// A monitor of the home at `root` as it is now, its plugins being
    /// `plugins`, on a clock of its own.
    fn in_home(root: PathBuf, plugins: Plugins) -> Self {
        let transports = plugins.transports(&root).prompting();
        Self::reaching(root, plugins, transports)
    }

    /// The same, `transports` being what the monitor is given of `plugins`.
    fn reaching(root: PathBuf, plugins: Plugins, transports: Transports) -> Self {
        let clock = Manual::new();
        let system = || -> SharedClock { Arc::new(Clock) };
        let clocks = Clocks {
            link: Arc::new(clock.clone()),
            look: system(),
            schedule: system(),
            shutdown: Arc::new(Standing),
        };
        let monitor = started_reaching(&root, STEADY, clocks, "debug", transports);
        Self {
            _directory: None,
            root,
            monitor,
            clock,
            plugins,
        }
    }

    /// Steps the monitor until a pass over `relay` ended with no plugin to
    /// ask, `wait` before the next.
    fn needs_transport(&mut self, relay: &TestRelay, wait: Duration) {
        let next = climon2_monitor::Clock::now(&self.clock) + wait;
        let why = "no transport";
        self.until(relay, LinkState::Redialling { why, next });
    }

    /// Steps the monitor until its link to `relay` is `state`.
    fn until(&mut self, relay: &TestRelay, state: LinkState) {
        until_link_state(&mut self.monitor, &relay.identity.public(), state);
    }

    /// Steps the monitor until `relay` is to be dialled again `wait` from
    /// now on the links' clock, its pass having reached nothing.
    fn lost(&mut self, relay: &TestRelay, wait: Duration) {
        let next = climon2_monitor::Clock::now(&self.clock) + wait;
        let why = "link lost";
        self.until(relay, LinkState::Redialling { why, next });
    }

    /// Steps the monitor until `found` finds what it waits for.
    fn stepped<T>(&mut self, what: &str, mut found: impl FnMut(&Plugins) -> Option<T>) -> T {
        give_up::wait_for(what, || {
            self.monitor.step(&Clock, &Fake);
            found(&self.plugins)
        })
    }

    /// Steps the monitor until the plugin `name` has been sent `count`
    /// messages of `method`: their `params`.
    fn sent(&mut self, name: &str, method: &str, count: usize) -> Vec<Value> {
        self.stepped(&format!("{count} {method} to {name}"), |plugins| {
            let sent = plugins.sent(name, method);
            (sent.len() >= count).then_some(sent)
        })
    }

    /// Steps the monitor until its log says for the `count`th time that
    /// a plugin crashed: the delay before its restart counts from then.
    fn crashed(&mut self, count: usize) {
        let root = self.root.clone();
        self.stepped("a plugin's crash in the log", |_| {
            let log = monitor_log(&root);
            let crashed = log.matches("transport plugin crashed").count();
            (crashed >= count).then_some(())
        });
    }

    fn act(&mut self, relay: &TestRelay, change: Change) {
        let change = Action::Link(Linking::Relay(relay.identity.public(), change));
        self.monitor.act(change, now(), &Fake);
    }

    /// The lines of the monitor's log that say `what`.
    fn logged(&self, what: &str) -> Vec<String> {
        let log = monitor_log(&self.root);
        let said = log.lines().filter(|line| line.contains(what));
        said.map(str::to_owned).collect()
    }

    fn leave(mut self) {
        leave(&mut self.monitor);
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// TLK-01 (T11, T14): the plugin is sent the relay's stored address, the
/// user's name for it, a handle and its own options, and nothing else of
/// the relay: no key, and no message but `hello`, `start` and `resolve`
/// until the monitor stops it.
#[test]
fn tlk_01_a_plugin_is_sent_the_stored_address_the_label_a_handle_and_its_options() {
    let relay = TestRelay::new();
    let (private, own) = {
        let (stored, own) = record(&relay, "build box");
        let stored = Relay {
            address: TRANSPORT_ADDRESS.to_owned(),
            transport: PluginName::parse("foo"),
            ..stored
        };
        (stored, own)
    };
    let plugins = Plugins::default();
    plugins.script("foo", &[Says::dial(&[relay.address])]);
    let options = |root: &std::path::Path| {
        std::fs::write(root.join("transport-foo.toml"), "region = \"eu\"\n").unwrap();
    };
    let records = std::slice::from_ref(&private);
    let mut hub = Hub::prepared(records, &["foo"], plugins.clone(), options);
    let served = relay.serve(own.public());
    hub.until(&relay, LinkState::Linked);

    let heard = plugins.heard("foo");
    let methods: Vec<_> = heard.iter().map(|message| &message["method"]).collect();
    assert_eq!(methods, ["hello", "start", "resolve"]);
    assert_eq!(heard[1]["params"], json!({"options": {"region": "eu"}}));
    let asked = heard[2]["params"].as_object().unwrap();
    let fields: Vec<_> = asked.keys().map(String::as_str).collect();
    assert_eq!(fields, ["address", "label", "relay"]);
    assert_eq!(asked["address"], TRANSPORT_ADDRESS);
    assert_eq!(asked["label"], "build box");
    let handle = asked["relay"].as_str().unwrap();
    let digits = |digit: char| digit.is_ascii_digit() || ('a'..='f').contains(&digit);
    assert!(handle.len() == 16 && handle.chars().all(digits), "{handle}");

    let said = Value::Array(heard.clone()).to_string();
    let (relays, ours) = (relay.identity.public(), own.public());
    let keys = [
        relays.as_bytes(),
        ours.as_bytes(),
        private.private_key.expose(),
    ];
    for key in keys {
        let key = hex(key);
        assert!(!said.contains(&key), "a key went to the plugin");
        assert!(!key.contains(handle), "the handle is part of a key");
    }

    served.drop_link_if_up();
    hub.leave();
    assert_eq!(
        plugins.sent("foo", "stop").len(),
        1,
        "stopped with its monitor"
    );
    // Its link ended first, so its path was still up for the link's Close.
    let after = plugins.heard("foo");
    let methods: Vec<_> = after.iter().map(|message| &message["method"]).collect();
    assert_eq!(methods, ["hello", "start", "resolve", "release", "stop"]);
}

/// How a plugin contributes nothing to a pass.
#[derive(Clone, Copy, Debug)]
enum Nothing {
    NoCandidates,
    NotReady,
    NotLoaded,
    Crashed,
}

const NOTHING: [Nothing; 4] = [
    Nothing::NoCandidates,
    Nothing::NotReady,
    Nothing::NotLoaded,
    Nothing::Crashed,
];

/// A hub whose one relay, `relay`, is stored at `address` and reached
/// through the plugin `foo`, which contributes `nothing`.
fn contributing(relay: &TestRelay, address: &str, nothing: Nothing) -> (Hub, PublicKey) {
    let (stored, own) = through(relay, "buildbox", address, "foo");
    let plugins = Plugins::default();
    let (installed, says): (&[&str], _) = match nothing {
        Nothing::NoCandidates => (&["foo"], Says::Candidates(Vec::new())),
        Nothing::NotReady => (&["foo"], Says::Error("not-ready")),
        Nothing::NotLoaded => (&[], Says::Silent),
        Nothing::Crashed => (&["foo"], Says::Silent),
    };
    plugins.script("foo", &[says]);
    let mut hub = Hub::prepared(&[stored], installed, plugins, |_| {});
    if matches!(nothing, Nothing::Crashed) {
        hub.sent("foo", "resolve", 1);
        hub.plugins.crash("foo");
    }
    (hub, own)
}

/// TLK-02 (R1): with candidates the hub dials only those. The stored
/// address, where the relay would answer too, is never dialled.
#[test]
fn tlk_02_with_candidates_the_hub_dials_only_those() {
    let relay = TestRelay::new();
    let stored_at = relay.moved();
    for address in [stored_at.address.to_string(), TRANSPORT_ADDRESS.to_owned()] {
        let (stored, own) = through(&relay, "buildbox", &address, "foo");
        let plugins = Plugins::default();
        plugins.script("foo", &[Says::dial(&[relay.address])]);
        let mut hub = Hub::prepared(&[stored], &["foo"], plugins, |_| {});
        let served = relay.serve(own);
        hub.until(&relay, LinkState::Linked);
        assert!(!stored_at.dialled_yet(), "the stored address was dialled");
        assert_eq!(hub.logged("relay dial failed"), [""; 0]);
        served.drop_link_if_up();
        hub.leave();
    }
}

/// TLK-02 (R2): a plugin that returns no candidates, answers `not-ready`,
/// is `Not loaded` or has crashed contributes nothing, and the hub dials
/// the stored address, a host and a port.
#[test]
fn tlk_02_with_nothing_contributed_the_hub_dials_a_dialable_stored_address() {
    for nothing in NOTHING {
        let relay = TestRelay::new();
        let (mut hub, own) = contributing(&relay, &relay.address.to_string(), nothing);
        let served = relay.serve(own);
        hub.until(&relay, LinkState::Linked);
        let started = usize::from(!matches!(nothing, Nothing::NotLoaded));
        assert_eq!(hub.plugins.starts("foo"), started, "{nothing:?}");
        served.drop_link_if_up();
        hub.leave();
    }
}

/// TLK-02 (R3): a transport address is never dialled directly. With
/// nothing contributed the pass makes no dial at all, and is one failed
/// dial on the relay's backoff, or, when the plugin is not loaded, waits
/// the slow pace (#2403).
#[test]
fn tlk_02_a_transport_address_is_never_dialled_directly() {
    for nothing in NOTHING {
        let relay = TestRelay::new();
        let (mut hub, _own) = contributing(&relay, TRANSPORT_ADDRESS, nothing);
        match nothing {
            Nothing::NotLoaded => hub.needs_transport(&relay, MINUTE),
            _ => hub.lost(&relay, SECOND),
        }
        assert_eq!(hub.logged("relay dial failed"), [""; 0], "{nothing:?}");
        assert!(!relay.dialled_yet(), "{nothing:?}");
        hub.leave();
    }
}

/// TLK-02: a plugin that cannot be loaded is a warning in the log, with
/// the host's sentence for the reason, once however often its files are
/// looked at again.
#[test]
fn tlk_02_a_plugin_that_is_not_loaded_is_a_warning_in_the_log() {
    let relay = TestRelay::new();
    let (mut hub, _own) = contributing(&relay, TRANSPORT_ADDRESS, Nothing::NotLoaded);
    hub.needs_transport(&relay, MINUTE);
    hub.clock.advance(MINUTE);
    hub.needs_transport(&relay, MINUTE);
    let warned = hub.logged("transport plugin not loaded");
    assert_eq!(warned.len(), 1, "{warned:?}");
    assert!(warned[0].contains(" WARN "), "{warned:?}");
    assert!(
        warned[0].ends_with("plugin=foo why=not installed"),
        "{warned:?}"
    );
    assert_eq!(hub.plugins.starts("foo"), 0);
    hub.leave();
}

/// TLK-03 (R4-5): candidates are tried one at a time in the plugin's
/// order. The first refuses, the second leads to the paired relay and
/// wins, and the third, where the relay would answer too, is never
/// dialled.
#[test]
fn tlk_03_candidates_are_tried_in_the_plugins_order_and_the_first_to_link_wins() {
    let relay = TestRelay::new();
    let (refusing, third) = (climon2_test_net::Refusing::bind(), relay.moved());
    let (stored, own) = through(&relay, "buildbox", TRANSPORT_ADDRESS, "foo");
    let plugins = Plugins::default();
    let order = [refusing.address(), relay.address, third.address];
    plugins.script("foo", &[Says::dial(&order)]);
    let mut hub = Hub::prepared(&[stored], &["foo"], plugins, |_| {});
    let served = relay.serve(own);
    hub.until(&relay, LinkState::Linked);
    assert!(!third.dialled_yet(), "the third candidate was dialled");
    let failed = hub.logged("relay dial failed");
    assert_eq!(failed.len(), 1, "{failed:?}");
    let linked = hub.logged("relay linked");
    assert!(linked[0].contains("dials=2"), "{linked:?}");
    served.drop_link_if_up();
    hub.leave();
}

/// TLK-03 (R6): a candidate that accepts the connection and never speaks
/// fails once the 10 seconds it has to answer the opening have passed on
/// the test's clock, which moves well past them, and the pass moves on to
/// the next, which links.
#[test]
fn tlk_03_a_candidate_that_never_speaks_moves_the_pass_on_at_its_deadline() {
    let relay = TestRelay::new();
    let silent = TestRelay::new();
    let (stored, own) = through(&relay, "buildbox", TRANSPORT_ADDRESS, "foo");
    let plugins = Plugins::default();
    plugins.script("foo", &[Says::dial(&[silent.address, relay.address])]);
    let mut hub = Hub::prepared(&[stored], &["foo"], plugins, |_| {});
    let unanswered = silent.unanswered();
    assert!(!relay.dialled_yet(), "two candidates were dialled at once");
    hub.clock.advance(30 * SECOND);
    let served = relay.serve(own);
    hub.until(&relay, LinkState::Linked);
    unanswered.left();
    served.drop_link_if_up();
    hub.leave();
}

/// #2399 (R amended): a reply that the two share no link revision comes
/// before the pinned-key handshake, so whoever a candidate's address
/// reaches can send it. With candidates left it ends nothing: the pass
/// goes on to the next, which is the paired relay, and links.
#[test]
fn an_unproven_incompatible_reply_moves_the_pass_on_to_the_next_candidate() {
    let (relay, another) = (TestRelay::new(), TestRelay::new());
    let (stored, own) = through(&relay, "buildbox", TRANSPORT_ADDRESS, "foo");
    let plugins = Plugins::default();
    plugins.script("foo", &[Says::dial(&[another.address, relay.address])]);
    let refused = another.refuse_opening(Revisions::new(&[2, 3]).unwrap());
    let served = relay.serve(own);
    let mut hub = Hub::prepared(&[stored], &["foo"], plugins, |_| {});
    hub.until(&relay, LinkState::Linked);
    let theirs = Revisions::published();
    assert_eq!(refused.join().unwrap(), Opening::Incompatible { theirs });
    assert!(hub.logged("relay linked")[0].contains("dials=2"));
    served.drop_link_if_up();
    hub.leave();
}

/// #2399 (R amended, K8): when no later candidate links, the pass ends as
/// that reply said, and the relay is dialled again a minute later, as a
/// relay stored at an address of its own is.
#[test]
fn an_unproven_incompatible_reply_ends_a_pass_in_which_nothing_links() {
    let (relay, refusing) = (TestRelay::new(), climon2_test_net::Refusing::bind());
    let (stored, _own) = through(&relay, "buildbox", TRANSPORT_ADDRESS, "foo");
    let plugins = Plugins::default();
    plugins.script("foo", &[Says::dial(&[relay.address, refusing.address()])]);
    let refused = relay.refuse_opening(Revisions::new(&[2, 3]).unwrap());
    let mut hub = Hub::prepared(&[stored], &["foo"], plugins, |_| {});
    let next = climon2_monitor::Clock::now(&hub.clock) + 60 * SECOND;
    let why = "incompatible";
    hub.until(&relay, LinkState::Redialling { why, next });
    let theirs = Revisions::published();
    assert_eq!(refused.join().unwrap(), Opening::Incompatible { theirs });
    let failed = hub.logged("relay dial failed");
    assert_eq!(failed.len(), 1, "the candidate after it was not dialled");
    hub.leave();
}

/// TLK-05 (R13, K8): what the paired relay itself says after the
/// handshake ends the pass at once. A relay that is busy is asked nothing
/// more: the candidate after it, where it would answer too, is never
/// dialled.
#[test]
fn tlk_05_the_paired_relays_own_refusal_ends_the_pass_at_once() {
    let relay = TestRelay::new();
    let next_candidate = relay.moved();
    let (stored, own) = through(&relay, "buildbox", TRANSPORT_ADDRESS, "foo");
    let plugins = Plugins::default();
    let order = [relay.address, next_candidate.address];
    plugins.script("foo", &[Says::dial(&order)]);
    let mut hub = Hub::prepared(&[stored], &["foo"], plugins, |_| {});
    relay.refuse(own, RelayClose::Busy);
    let next = climon2_monitor::Clock::now(&hub.clock) + 60 * SECOND;
    hub.until(&relay, LinkState::Redialling { why: "busy", next });
    assert!(
        !next_candidate.dialled_yet(),
        "the next candidate was dialled"
    );
    hub.leave();
}

/// TLK-04 (R7): the plugin is asked afresh at every pass, by the same
/// handle, and no candidate of an earlier pass is dialled again.
#[test]
fn tlk_04_the_plugin_is_asked_afresh_at_every_pass() {
    let relay = TestRelay::new();
    let (first, second) = (relay.moved(), relay.moved());
    let (stored, _own) = through(&relay, "buildbox", TRANSPORT_ADDRESS, "foo");
    let plugins = Plugins::default();
    let script = [Says::dial(&[first.address]), Says::dial(&[second.address])];
    plugins.script("foo", &script);
    let mut hub = Hub::prepared(&[stored], &["foo"], plugins, |_| {});
    first.dialled();
    hub.lost(&relay, SECOND);
    assert_eq!(hub.plugins.sent("foo", "resolve").len(), 1);

    hub.clock.advance(SECOND);
    second.dialled();
    hub.lost(&relay, 2 * SECOND);
    assert!(!first.dialled_yet(), "a candidate was reused");
    let asked = hub.plugins.sent("foo", "resolve");
    assert_eq!(asked.len(), 2);
    assert_eq!(asked[0], asked[1], "the same relay, by the same handle");
    assert_eq!(hub.plugins.sent("foo", "release"), [Value::Null; 0]);
    assert_eq!(hub.plugins.starts("foo"), 1);
    hub.leave();
}

/// TLK-04 (R8-9): an answer is waited for 30 seconds on the links' clock.
/// A millisecond short of that nothing is dialled; at the bound the pass
/// goes on as if nothing were contributed, and the answer that comes
/// after it is discarded.
#[test]
fn tlk_04_a_late_answer_is_discarded_and_the_pass_goes_on_with_nothing_contributed() {
    let relay = TestRelay::new();
    let late = relay.moved();
    let stored_at = relay.address.to_string();
    let (stored, _own) = through(&relay, "buildbox", &stored_at, "foo");
    let plugins = Plugins::default();
    plugins.script("foo", &[Says::Silent]);
    let mut hub = Hub::prepared(&[stored], &["foo"], plugins, |_| {});
    hub.sent("foo", "resolve", 1);
    hub.clock.advance(30 * SECOND - MILLISECOND);
    hub.clock.waits(RESOLVE);
    assert!(
        !relay.dialled_yet(),
        "dialled before the plugin's time was up"
    );

    hub.clock.advance(MILLISECOND);
    relay.dialled();
    hub.plugins.offer("foo", &[late.address]);
    hub.lost(&relay, SECOND);
    hub.clock.advance(SECOND);
    hub.sent("foo", "resolve", 2);
    assert!(!late.dialled_yet(), "a late answer was used");
    hub.leave();
}

/// TLK-07 (R16): a link made through the second of three candidates is
/// dropped and dialled again. The next pass asks again and follows the
/// plugin's order, and the link store holds the stored address unchanged
/// and nothing about a candidate.
#[test]
fn tlk_07_nothing_about_a_candidate_is_remembered() {
    let relay = TestRelay::new();
    let (refusing, third) = (climon2_test_net::Refusing::bind(), relay.moved());
    let (stored, own) = through(&relay, "buildbox", TRANSPORT_ADDRESS, "foo");
    let plugins = Plugins::default();
    let order = [refusing.address(), relay.address, third.address];
    plugins.script("foo", &[Says::dial(&order)]);
    let mut hub = Hub::prepared(std::slice::from_ref(&stored), &["foo"], plugins, |_| {});
    let served = relay.serve(own);
    hub.until(&relay, LinkState::Linked);
    served.drop_link();
    hub.lost(&relay, SECOND);
    hub.clock.advance(SECOND);
    let served = relay.serve(own);
    hub.until(&relay, LinkState::Linked);

    let asked = hub.plugins.sent("foo", "resolve");
    assert_eq!(asked.len(), 2);
    assert_eq!(asked[0], asked[1], "the path was held while linked");
    assert!(!third.dialled_yet(), "the third candidate was dialled");
    let linked = hub.logged("relay linked");
    assert!(linked[1].contains("dials=2"), "{linked:?}");

    let file = std::fs::read_to_string(hub.root.join("links/relays.json")).unwrap();
    for candidate in order {
        let (address, port) = (candidate.to_string(), candidate.port().to_string());
        assert!(
            !file.contains(&address) && !file.contains(&port),
            "{candidate}"
        );
    }
    let records = records(&hub.root);
    let [kept] = &records[..] else {
        panic!("one relay: {records:?}")
    };
    assert_eq!(kept.address, TRANSPORT_ADDRESS);
    assert_eq!(kept.transport, stored.transport);
    served.drop_link_if_up();
    hub.leave();
}

/// Spec #2370, story 40, and ADR 0028: the pinned key and the handshake
/// decide who a link is with, whatever address a plugin gave. A candidate
/// that leads to another machine links nothing, there or anywhere, and
/// the pass goes on to the candidate where the paired relay answers.
#[test]
fn a_candidate_that_leads_to_another_machine_links_nothing() {
    let relay = TestRelay::new();
    let another = TestRelay::new();
    let (stored, own) = through(&relay, "buildbox", TRANSPORT_ADDRESS, "foo");
    let plugins = Plugins::default();
    let script = [
        Says::dial(&[another.address]),
        Says::dial(&[another.address, relay.address]),
    ];
    plugins.script("foo", &script);
    let mut hub = Hub::prepared(&[stored], &["foo"], plugins, |_| {});
    let key = relay.identity.public();
    let never_linked =
        |hub: &Hub| assert_ne!(hub.monitor.link_state(&key), Some(LinkState::Linked));

    let served = another.serve(own);
    hub.lost(&relay, SECOND);
    never_linked(&hub);
    assert_eq!(served.ended(), Link::Ended(Ended::Failed));

    let served = another.serve(own);
    hub.clock.advance(SECOND);
    assert_eq!(served.ended(), Link::Ended(Ended::Failed));
    let served = relay.serve(own);
    hub.until(&relay, LinkState::Linked);
    served.drop_link_if_up();
    hub.leave();
}

/// A plugin that does not answer holds up only its own relay's pass, and
/// that wait is left at once when the relay is disconnected: the plugin
/// is told the path is over, and asked by a new handle after a reconnect.
#[test]
fn a_wait_for_a_plugin_is_abandoned_and_holds_up_no_other_relay() {
    let (waiting, other) = (TestRelay::new(), TestRelay::new());
    let (stored, _own) = through(&waiting, "buildbox", TRANSPORT_ADDRESS, "foo");
    let (plain, others) = record(&other, "desk");
    let plugins = Plugins::default();
    plugins.script("foo", &[Says::Silent]);
    let mut hub = Hub::prepared(&[stored, plain], &["foo"], plugins, |_| {});
    let served = other.serve(others.public());
    let asked = hub.sent("foo", "resolve", 1);
    hub.until(&other, LinkState::Linked);

    hub.act(&waiting, Change::Disconnect);
    let released = hub.sent("foo", "release", 1);
    assert_eq!(released, [json!({"relay": asked[0]["relay"]})]);
    hub.until(&waiting, LinkState::Over("disconnected"));

    hub.act(&waiting, Change::Reconnect);
    let asked = hub.sent("foo", "resolve", 2);
    assert_ne!(
        asked[0]["relay"], asked[1]["relay"],
        "a new path, a new handle"
    );
    assert_eq!(hub.plugins.starts("foo"), 2, "stopped while unused");
    served.drop_link_if_up();
    hub.leave();
}

/// #2399: releasing one relay's path gives up that relay's question
/// alone. Another relay that waits for the same plugin still gets its
/// answer, and links.
#[test]
fn a_released_path_leaves_another_relays_question_open() {
    let (left, kept) = (TestRelay::new(), TestRelay::new());
    let (first, _own) = through(&left, "buildbox", TRANSPORT_ADDRESS, "foo");
    let (second, own) = through(&kept, "desk", TRANSPORT_ADDRESS, "foo");
    let plugins = Plugins::default();
    plugins.script("foo", &[Says::Silent, Says::Silent]);
    let mut hub = Hub::prepared(&[first, second], &["foo"], plugins, |_| {});
    hub.sent("foo", "resolve", 2);
    hub.act(&left, Change::Disconnect);
    hub.sent("foo", "release", 1);

    // The plugin answers both questions; only one is still wanted.
    let served = kept.serve(own);
    hub.plugins.offer("foo", &[kept.address]);
    hub.plugins.offer("foo", &[kept.address]);
    hub.until(&kept, LinkState::Linked);
    assert!(!left.dialled_yet(), "the released relay was dialled");
    served.drop_link_if_up();
    hub.leave();
}

/// #2399 (R2, R7): a question a crashed plugin could not be asked is
/// answered with nothing there and then. It is not kept for the process
/// started in its place, which is asked only when the next pass begins.
#[test]
fn a_question_a_crashed_plugin_missed_is_not_put_to_its_next_process() {
    let (relay, other) = (TestRelay::new(), TestRelay::new());
    let stored_at = relay.address.to_string();
    let (stored, own) = through(&relay, "buildbox", &stored_at, "foo");
    let disconnected = Relay {
        disconnected: true,
        ..stored
    };
    let (keeps, others) = through(&other, "desk", TRANSPORT_ADDRESS, "foo");
    let plugins = Plugins::default();
    plugins.script("foo", &[Says::dial(&[other.address])]);
    let mut hub = Hub::prepared(&[disconnected, keeps], &["foo"], plugins, |_| {});
    let kept = other.serve(others);
    hub.until(&other, LinkState::Linked);
    hub.plugins.crash("foo");
    hub.crashed(1);

    let served = relay.serve(own);
    hub.act(&relay, Change::Reconnect);
    hub.until(&relay, LinkState::Linked);
    hub.clock.advance(SECOND);
    hub.sent("foo", "start", 2);
    for line in ["first line", "second line"] {
        hub.plugins.complain("foo", &format!("{line}\n"));
        let root = hub.root.clone();
        hub.stepped("the plugin's line in the log", |_| {
            monitor_log(&root).contains(line).then_some(())
        });
    }
    assert_eq!(hub.plugins.sent("foo", "resolve").len(), 1);
    served.drop_link_if_up();
    kept.drop_link_if_up();
    hub.leave();
}

/// A relay that is forgotten while its plugin holds a path for it has
/// that path released.
#[test]
fn a_forgotten_relays_path_is_released() {
    let relay = TestRelay::new();
    let (stored, own) = through(&relay, "buildbox", TRANSPORT_ADDRESS, "foo");
    let plugins = Plugins::default();
    plugins.script("foo", &[Says::dial(&[relay.address])]);
    let mut hub = Hub::prepared(&[stored], &["foo"], plugins, |_| {});
    let served = relay.serve(own);
    hub.until(&relay, LinkState::Linked);
    let asked = hub.plugins.sent("foo", "resolve");
    assert_eq!(hub.plugins.sent("foo", "release"), [Value::Null; 0]);

    hub.act(&relay, Change::Forget);
    let released = hub.sent("foo", "release", 1);
    assert_eq!(released, [json!({"relay": asked[0]["relay"]})]);
    served.drop_link_if_up();
    hub.leave();
}

/// #2399 (spec #2370, W11): what a plugin writes to its standard error
/// goes to the monitor's log under the plugin's name, and nowhere else.
#[test]
fn a_plugins_standard_error_goes_to_the_log_under_its_name() {
    let relay = TestRelay::new();
    let (stored, own) = through(&relay, "buildbox", TRANSPORT_ADDRESS, "foo");
    let plugins = Plugins::default();
    plugins.script("foo", &[Says::dial(&[relay.address])]);
    let mut hub = Hub::prepared(&[stored], &["foo"], plugins, |_| {});
    let served = relay.serve(own);
    hub.until(&relay, LinkState::Linked);
    hub.plugins.complain("foo", "tunnel is up\n");
    let root = hub.root.clone();
    let said = hub.stepped("the plugin's line in the log", |_| {
        let log = monitor_log(&root);
        let line = log.lines().find(|line| line.contains("tunnel is up"));
        line.map(str::to_owned)
    });
    assert!(said.contains("plugin=foo"), "{said}");
    served.drop_link_if_up();
    hub.leave();
}

/// ADR 0028 and spec #2370, Link role: an established link is never cut
/// because of what its plugin says or because it crashed. The plugin
/// reports `failed`, breaks the contract and is restarted, then exits and
/// is restarted again; the link stays up through all of it, and the new
/// process is asked nothing until the relay is dialled again.
#[test]
fn an_established_link_outlives_whatever_its_plugin_does() {
    let relay = TestRelay::new();
    let (stored, own) = through(&relay, "buildbox", TRANSPORT_ADDRESS, "foo");
    let plugins = Plugins::default();
    plugins.script("foo", &[Says::dial(&[relay.address])]);
    let mut hub = Hub::prepared(&[stored], &["foo"], plugins, |_| {});
    let served = relay.serve(own);
    hub.until(&relay, LinkState::Linked);
    let key = relay.identity.public();

    let failed = json!({"jsonrpc": "2.0", "method": "state",
        "params": {"state": "failed", "code": "internal"}});
    hub.plugins.say("foo", &format!("{failed}\n"));
    hub.plugins.say("foo", "no message of the contract\n");
    hub.crashed(1);
    hub.clock.advance(SECOND);
    hub.sent("foo", "start", 2);
    hub.plugins.crash("foo");
    hub.crashed(2);
    hub.clock.advance(2 * SECOND);
    hub.sent("foo", "start", 3);
    assert_eq!(hub.plugins.starts("foo"), 3);
    assert_eq!(hub.plugins.sent("foo", "resolve").len(), 1);
    assert_eq!(hub.monitor.link_state(&key), Some(LinkState::Linked));
    assert_eq!(hub.logged("relay link ended"), [""; 0]);

    // The link is still the one the relay serves: dropped there, it is
    // lost here, and only then is the plugin asked again.
    served.drop_link();
    hub.lost(&relay, SECOND);
    hub.clock.advance(SECOND);
    hub.sent("foo", "resolve", 2);
    hub.leave();
}

/// PLG-02 for the hub end (I5-7, O4): only a relay's record names a
/// plugin. An installed plugin whose name is a relay's label and the host
/// of its stored address, and which another plugin's candidates and
/// notices mention, is never started.
#[test]
fn plg_02_only_a_relays_record_starts_a_plugin() {
    let (unnamed, named) = (TestRelay::new(), TestRelay::new());
    let (plain, _) = record(&unnamed, "foo");
    let plain = Relay {
        address: "foo:7222".to_owned(),
        ..plain
    };
    let (stored, own) = through(&named, "foo too", "foo:7223", "bar");
    let plugins = Plugins::default();
    plugins.script(
        "bar",
        &[Says::dial(&["foo:1".to_owned(), named.address.to_string()])],
    );
    let mut hub = Hub::prepared(&[plain, stored], &["foo", "bar"], plugins, |_| {});
    let served = named.serve(own);
    hub.sent("bar", "resolve", 1);
    let mention = json!({"jsonrpc": "2.0", "method": "state",
        "params": {"state": "up", "transport": "foo", "plugin": "foo"}});
    hub.plugins.say("bar", &format!("{mention}\n"));
    hub.until(&named, LinkState::Linked);
    hub.lost(&unnamed, SECOND);
    assert_eq!(hub.plugins.starts("bar"), 1);
    assert_eq!(hub.plugins.starts("foo"), 0);
    assert_eq!(hub.plugins.heard("foo"), [Value::Null; 0]);
    served.drop_link_if_up();
    hub.leave();
}
