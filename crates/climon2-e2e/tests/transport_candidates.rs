//! #2399 (spec #2370): the Pair layer of TLK-01, TLK-02, TLK-03 and
//! TLK-07. A packaged hub monitor whose record of a packaged relay names
//! a transport plugin asks that plugin where to dial, and dials there
//! itself. The plugin is the plugin stand-in, installed in the hub's home
//! as a real program. Each scenario writes the plugin's name into the link
//! store itself; `pair_transport.rs` has the command do it. Expectations come from
//! the redial and candidates resolution of #901.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

/// #2406: a plugin's prompt in the packaged monitor (PRM-02, PRM-06,
/// HST-05), and signing in to Tailscale from one.
#[path = "transport_candidates/asked.rs"]
mod asked;

/// #2401: a monitor's own plugin processes (TLK-02 crashed, TLK-09, TLK-10
/// and HST-06).
#[path = "transport_candidates/ownership.rs"]
mod ownership;

/// #2400: the redial rules stay the monitor's whatever a plugin says
/// (TLK-05, HOST-03 and HOST-04).
#[path = "transport_candidates/redial.rs"]
mod redial;

/// #2404: what the packaged monitor and `c2 monitor list` show of a
/// transport (TLK-07, TLK-14 and WIRE-09).
#[path = "transport_candidates/shown.rs"]
mod shown;

/// #2407: the toasts that say a transport needs its user (PLG-05, TLK-15).
#[path = "transport_candidates/told.rs"]
mod told;

/// #2403: a relay only its plugin can reach (TLK-08 and TLK-13).
#[path = "transport_candidates/unloaded.rs"]
mod unloaded;

use climon2_plugin_stand_in::{Behaviour, EVERYTHING, PluginStandIn, Resolve, Run};
use climon2_test_term::{Terminal, give_up, refusing::Refusing};
use serde_json::{Value, json};
use std::{fs, io::Read, net::TcpListener, os::unix::fs::PermissionsExt, path::Path};
use support::{
    Package,
    pair::{RelayHome, StillLinks, hub_monitor_in, leave, links, links_file, lists, rename, says},
    proxy::{Direction, Proxy},
    remote::RELAYED,
};

/// An address no socket takes: a name the plugin `foo` alone understands.
const TRANSPORT_ADDRESS: &str = "yak.tailnet.example";

/// A hub paired with a relay it knows as `yak`, both on clocks that stand
/// still, with the plugin stand-in installed in the hub's home as `foo`.
struct Paired {
    hub: Package,
    relay: RelayHome,
    still: StillLinks,
    stand_in: PluginStandIn,
    /// The PIN the two were paired with.
    pin: String,
}

impl Paired {
    fn new() -> Self {
        Self::of(Package::new())
    }

    /// The same, `hub` being the hub's home and installation.
    fn of(hub: Package) -> Self {
        let still = StillLinks::new(&hub);
        let mut relay = still.relay();
        let pin = relay.mint();
        let address = relay.listen().to_string();
        let output = support::pair::pair_piped(&hub, &address, &format!("{pin}\n"), &[]);
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        rename(&hub, &["yak"]);
        let stand_in = PluginStandIn::new();
        let plugins = hub.isolation.climon2_home().join("plugins");
        fs::create_dir_all(&plugins).unwrap();
        fs::set_permissions(&plugins, fs::Permissions::from_mode(0o755)).unwrap();
        stand_in.install(&plugins, "foo", EVERYTHING);
        Self {
            hub,
            relay,
            still,
            stand_in,
            pin,
        }
    }

    /// Writes into the hub's record of the relay that it is reached
    /// through the plugin `foo`, at the stored address `address`.
    fn through_foo_at(&self, address: &str) {
        self.edited(0, |record| {
            record["transport"] = Value::from("foo");
            record["address"] = Value::from(address);
        });
    }

    /// Writes the hub's record of the relay it paired with at `index`, from
    /// 0, as `edit` makes it.
    fn edited(&self, index: usize, edit: impl FnOnce(&mut Value)) {
        let mut file = self.record_file();
        edit(&mut file["relays"][index]);
        fs::write(links(&self.hub).join("relays.json"), file.to_string()).unwrap();
    }

    fn record_file(&self) -> Value {
        links_file(&self.hub, "relays.json").unwrap()
    }

    /// The hub's monitor, on the links' clock that stands still.
    fn monitor(&self) -> Terminal {
        hub_monitor_in(&self.hub, json!({}), &self.still.monitor())
    }

    /// Waits until `monitor` lists the relay's one session, linked.
    fn linked(&self, monitor: &mut Terminal) {
        lists(monitor, &[&["Idle", "yak", RELAYED]]);
    }

    /// Leaves `monitor` and stops the relay: nothing of the scenario is
    /// left running, the plugin included.
    fn finish(self, monitor: Terminal) {
        leave(monitor);
        self.ended();
    }

    /// The rest of [`Self::finish`], once the monitor has been left.
    fn ended(self) {
        self.relay.stop();
        self.hub.assert_clean();
        assert_eq!(self.stand_in.left_running(), Vec::<String>::new());
    }
}

/// The `resolve` requests `run` has read so far.
fn resolves(run: &Run) -> Vec<Value> {
    let lines = run.heard();
    let messages = lines
        .iter()
        .filter_map(|line| serde_json::from_str(line).ok());
    messages
        .filter(|message: &Value| message["method"] == "resolve")
        .collect()
}

/// Waits, with give-up code, until `run` has read `count` `resolve`
/// requests, and gives the last.
fn asked(run: &Run, count: usize) -> Value {
    give_up::wait_for(&format!("{count} resolve requests"), || {
        let mut asked = resolves(run);
        (asked.len() >= count).then(|| asked.swap_remove(count - 1))
    })
}

/// Makes `path`'s parent hold `candidates` as host and port pairs.
fn candidates(addresses: &[String]) -> Value {
    let pairs = addresses.iter().map(|address| {
        let (host, port) = address.rsplit_once(':').unwrap();
        json!({"host": host, "port": port.parse::<u16>().unwrap()})
    });
    Value::Array(pairs.collect())
}

/// Whether `text` holds `secret`, whatever the case of its letters.
fn holds(text: &str, secret: &str) -> bool {
    text.to_lowercase().contains(&secret.to_lowercase())
}

/// TLK-01 at the Pair layer (T11, T14, F3, W20): the plugin is sent the
/// relay's stored address, the user's label for it, a handle and its own
/// options. Nothing it is started with or sent holds the relay's public
/// key, the hub's key or the PIN the two were paired with.
#[test]
fn tlk_01_a_plugin_is_sent_the_address_the_label_a_handle_and_its_options() {
    let paired = Paired::new();
    let stored = paired.relay.listen().to_string();
    paired.through_foo_at(&stored);
    let home = paired.hub.isolation.climon2_home();
    fs::write(home.join("transport-foo.toml"), "exit = \"yak-exit\"\n").unwrap();
    let before = paired.record_file();
    let mut monitor = paired.monitor();
    paired.linked(&mut monitor);

    let run = paired.stand_in.wait_for_run(1);
    let start = run.wait_for_message("start");
    assert_eq!(start["params"]["options"], json!({"exit": "yak-exit"}));
    let resolve = asked(&run, 1);
    let params = resolve["params"].as_object().unwrap();
    assert_eq!(params["address"], stored.as_str());
    assert_eq!(params["label"], "yak");
    let handle = params["relay"].as_str().unwrap();
    assert_eq!(handle.len(), 16, "{resolve}");
    let mut fields: Vec<_> = params.keys().map(String::as_str).collect();
    fields.sort_unstable();
    assert_eq!(fields, ["address", "label", "relay"]);

    let record = &before["relays"][0];
    let mut secrets = vec![paired.pin.clone(), paired.pin.replace('-', "")];
    for key in ["relay_public_key", "public_key", "private_key"] {
        let secret = record[key].as_str();
        secrets.push(secret.expect("a key of the relay's record").to_owned());
    }
    let started = format!("{:?}", run.started());
    for text in run.heard().iter().chain([&started]) {
        for secret in &secrets {
            assert!(
                !holds(text, secret),
                "the plugin was given {secret:?}: {text}"
            );
        }
    }
    paired.finish(monitor);
}

/// TLK-02 at the Pair layer (R1): with candidates the hub dials only
/// those. The stored address leads to the relay too, through a proxy that
/// counts its dials, and is never dialled.
#[test]
fn tlk_02_with_candidates_the_hub_dials_only_those() {
    let paired = Paired::new();
    let proxy = Proxy::faithful(paired.relay.listen());
    paired.through_foo_at(&proxy.address().to_string());
    let direct = candidates(&[paired.relay.listen().to_string()]);
    let offers = Behaviour::exact().resolving(Resolve::Candidates(direct));
    paired.stand_in.next(offers);
    let mut monitor = paired.monitor();
    paired.linked(&mut monitor);
    assert_eq!(proxy.accepted(), Vec::<usize>::new());
    drop(proxy);
    paired.finish(monitor);
}

/// TLK-02 at the Pair layer (R2): with nothing contributed the hub dials
/// the stored address, a host and a port: the plugin answers that it is
/// not ready, and for a second hub no such plugin is installed at all.
#[test]
fn tlk_02_with_nothing_contributed_the_hub_dials_the_stored_address() {
    let paired = Paired::new();
    let proxy = Proxy::faithful(paired.relay.listen());
    paired.through_foo_at(&proxy.address().to_string());
    let error = Resolve::Error("not-ready".to_owned(), "not signed in".to_owned());
    paired.stand_in.next(Behaviour::exact().resolving(error));
    let mut monitor = paired.monitor();
    paired.linked(&mut monitor);
    assert_eq!(proxy.accepted().len(), 1);
    assert_eq!(resolves(&paired.stand_in.wait_for_run(1)).len(), 1);
    leave(monitor);

    let plugins = paired.hub.isolation.climon2_home().join("plugins");
    fs::remove_dir_all(plugins).unwrap();
    let mut monitor = paired.monitor();
    paired.linked(&mut monitor);
    assert_eq!(proxy.accepted().len(), 2);
    says(&paired.hub, "monitor", "transport plugin not loaded", 1);
    assert_eq!(paired.stand_in.runs().len(), 1);
    drop(proxy);
    paired.finish(monitor);
}

/// TLK-02 at the Pair layer (R1, R3): a relay whose stored address is a
/// transport address is reached where its plugin says.
#[test]
fn tlk_02_a_transport_address_is_reached_only_where_the_plugin_says() {
    let paired = Paired::new();
    paired.through_foo_at(TRANSPORT_ADDRESS);
    paired
        .stand_in
        .next(Behaviour::exact().resolving(Resolve::Silent));
    let mut monitor = paired.monitor();
    let run = paired.stand_in.wait_for_run(1);
    let resolve = asked(&run, 1);
    assert_eq!(resolve["params"]["address"], TRANSPORT_ADDRESS);
    run.offer(&candidates(&[paired.relay.listen().to_string()]));
    paired.linked(&mut monitor);
    paired.finish(monitor);
}

/// A listener that takes a dial and never speaks, and how many it took
/// that spoke to it.
fn silent() -> (String, impl Fn() -> usize) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let held = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let taken = held.clone();
    std::thread::spawn(move || {
        for mut dial in listener.incoming().flatten() {
            // The monitor sets its handshake deadline before it sends its
            // first byte. The connection alone comes before that, and a
            // clock moved then would move the deadline with it (#2561).
            let spoke = dial.read(&mut [0]);
            assert_eq!(spoke.unwrap(), 1, "the monitor said nothing");
            held.lock().unwrap().push(dial);
        }
    });
    (address, move || taken.lock().unwrap().len())
}

/// TLK-03 at the Pair layer (R4-5): of three candidates the first refuses,
/// the second leads to the paired relay and the third would also work.
/// They are tried in the plugin's order, the second links, and the third
/// is never dialled.
#[test]
fn tlk_03_the_first_candidate_to_link_wins_and_the_next_is_never_dialled() {
    let paired = Paired::new();
    paired.through_foo_at(TRANSPORT_ADDRESS);
    let refusing = Refusing::bind();
    let second = Proxy::faithful(paired.relay.listen());
    let third = Proxy::faithful(paired.relay.listen());
    let order = [
        refusing.address().to_string(),
        second.address().to_string(),
        third.address().to_string(),
    ];
    let offers = Behaviour::exact().resolving(Resolve::Candidates(candidates(&order)));
    paired.stand_in.next(offers);
    let mut monitor = paired.monitor();
    paired.linked(&mut monitor);
    assert_eq!(second.accepted().len(), 1);
    assert_eq!(third.accepted(), Vec::<usize>::new());
    drop((second, third));
    paired.finish(monitor);
}

/// TLK-03 at the Pair layer (R6): a candidate that takes the connection
/// and never speaks holds the pass until the 10 seconds it has to answer
/// the opening are over on the links' clock, which moves well past them,
/// and not a moment of real time decides it: then the next candidate is
/// dialled, and links. A release archive
/// has no clock hook, so there the deadline runs out in real time.
#[test]
fn tlk_03_a_candidate_that_never_speaks_moves_the_pass_on_at_its_deadline() {
    let paired = Paired::new();
    paired.through_foo_at(TRANSPORT_ADDRESS);
    let (mute, taken) = silent();
    let next = Proxy::faithful(paired.relay.listen());
    let order = [mute, next.address().to_string()];
    let offers = Behaviour::exact().resolving(Resolve::Candidates(candidates(&order)));
    paired.stand_in.next(offers);
    let mut monitor = paired.monitor();
    give_up::wait_for("the silent candidate's dial", || {
        (taken() == 1).then_some(())
    });
    if let Some(clock) = paired.still.monitor_clock() {
        assert_eq!(next.accepted(), Vec::<usize>::new());
        clock.set(30_000);
    }
    paired.linked(&mut monitor);
    assert_eq!((taken(), next.accepted().len()), (1, 1));
    drop(next);
    paired.finish(monitor);
}

/// TLK-07 at the Pair layer (R16-17): linked through the second of three
/// candidates, the hub loses the link and redials. The next pass asks the
/// plugin again and follows its order, and the link store holds what it
/// held before: the stored address, and nothing about a candidate.
#[test]
fn tlk_07_a_redial_asks_again_and_nothing_about_a_candidate_is_stored() {
    let mut paired = Paired::new();
    paired.through_foo_at(TRANSPORT_ADDRESS);
    let before = paired.record_file();
    let refusing = Refusing::bind();
    let third = Proxy::faithful(paired.relay.listen());
    let order = [
        refusing.address().to_string(),
        paired.relay.listen().to_string(),
        third.address().to_string(),
    ];
    let offers = Behaviour::exact().resolving(Resolve::Candidates(candidates(&order)));
    paired.stand_in.next(offers);
    let mut monitor = paired.monitor();
    paired.linked(&mut monitor);
    let run = paired.stand_in.wait_for_run(1);
    assert_eq!(resolves(&run).len(), 1);

    paired.relay.kill();
    lists(&mut monitor, &[&["Link lost", "yak", RELAYED]]);
    paired.relay.start_again();
    paired.still.redial(&paired.hub);
    paired.linked(&mut monitor);
    let again = asked(&run, 2);
    assert_eq!(again["params"]["address"], TRANSPORT_ADDRESS);
    assert_eq!(third.accepted(), Vec::<usize>::new());
    assert_eq!(paired.stand_in.runs().len(), 1);

    let after = paired.record_file();
    assert_eq!(after, before);
    let stored = after.to_string();
    for candidate in &order {
        assert!(!stored.contains(candidate.as_str()), "{stored}");
    }
    drop(third);
    paired.finish(monitor);
}

/// #2399: a candidate decides only where the hub dials. One that leads to
/// another relay, which the hub was never paired with, links nothing:
/// the pinned key and the handshake decide who the link is with, whatever
/// address the plugin gave. The next candidate, the paired relay, links.
#[test]
fn a_candidate_that_leads_to_another_relay_links_nothing() {
    let paired = Paired::new();
    paired.through_foo_at(TRANSPORT_ADDRESS);
    let other = paired.still.relay();
    let elsewhere = Proxy::faithful(other.listen());
    let order = [
        elsewhere.address().to_string(),
        paired.relay.listen().to_string(),
    ];
    let offers = Behaviour::exact().resolving(Resolve::Candidates(candidates(&order)));
    paired.stand_in.next(offers);
    let mut monitor = paired.monitor();
    paired.linked(&mut monitor);
    assert_eq!(elsewhere.accepted().len(), 1);
    let none: &Path = &other
        .package
        .isolation
        .climon2_home()
        .join("links/hub-monitors.json");
    assert!(!none.exists(), "the other relay remembers a hub monitor");
    drop(elsewhere);
    other.stop();
    paired.finish(monitor);
}
