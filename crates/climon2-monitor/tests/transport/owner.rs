//! #2401 (TLK-09, HST-06 and the end of a monitor, Host): each monitor
//! owns its plugins. They are the same stand-ins in memory, on the same
//! clock the test moves, as the rest of this program's.
use super::*;

/// The wait for a plugin's next turn, as the links' clock hears it kept.
const PLUGIN: &str = "plugin wait";

impl Hub {
    /// Steps the monitor until no process of the plugin `name` runs.
    fn ended(&mut self, name: &str) {
        self.stepped(&format!("{name} to end"), |plugins| {
            (!plugins.running(name)).then_some(())
        });
    }

    /// Moves the clock on by `time` and waits until the plugins' thread
    /// has looked at it there, with a plugin still to wait for.
    fn waits_on(&self, time: Duration) {
        self.clock.advance(time);
        self.clock.waits(PLUGIN);
    }

    /// Stores the relay's record as `change` makes it, as its user's edit
    /// in any monitor or command does.
    fn edit(&self, relay: &TestRelay, change: impl Fn(&mut Relay)) {
        let mut stored = records(&self.root);
        let key = relay.identity.public();
        let edited = stored
            .iter_mut()
            .find(|record| record.relay_public_key.as_bytes() == key.as_bytes());
        change(edited.expect("the relay is remembered"));
        remember(&self.root, &stored);
    }

    /// Steps the monitor until it has read that `relay` is reached through
    /// the plugin `transport`. Each monitor of a home looks at the store by
    /// itself, and until it has, it dials the relay as it was (#2652).
    fn read(&mut self, relay: &TestRelay, transport: &str) {
        let key = relay.identity.public();
        give_up::wait_for("an edited transport to be read", || {
            self.monitor.step(&Clock, &Fake);
            let relays = self.monitor.relays();
            let edited = relays.iter().find(|view| view.relay == key)?;
            let named = edited.transport.as_ref()?;
            (named.name == transport).then_some(())
        });
    }
}

/// The handles of the paths the plugin `name` was told to release.
fn released(plugins: &Plugins, name: &str) -> Vec<Value> {
    let sent = plugins.sent(name, "release").into_iter();
    sent.map(|params| params["relay"].clone()).collect()
}

/// The handle the plugin `name` was first asked by for the relay `label`.
fn handle(plugins: &Plugins, name: &str, label: &str) -> Value {
    let asked = plugins.sent(name, "resolve");
    let of = asked.iter().find(|params| params["label"] == label);
    of.expect("it was asked")["relay"].clone()
}

/// The record of `relay` as `name`, reached through the plugin
/// `transport`, which offers its stored address, with this monitor's key.
fn offered(relay: &TestRelay, name: &str, transport: &str) -> (Relay, PublicKey) {
    through(relay, name, &relay.address.to_string(), transport)
}

/// Plugins of which each one named in `names` answers as `says`.
fn saying(names: &[&str], says: &Says) -> Plugins {
    let plugins = Plugins::default();
    for name in names {
        plugins.script(name, std::slice::from_ref(says));
    }
    plugins
}

/// TLK-09 (O5, O7): two monitors of one home, whose three relays name two
/// plugins. Each monitor starts one process of its own for each name. A
/// path is held while its relay is linked, and released when the relay is
/// disconnected, moved to another transport or forgotten; a plugin that no
/// relay of the monitor uses any more is stopped, and one that another
/// relay uses is not. Nothing that happens to one monitor's plugins
/// reaches the other's, and a monitor that exits stops only its own.
#[test]
fn tlk_09_each_monitor_owns_one_process_for_each_plugin_its_relays_use() {
    let names = ["foo", "bar"];
    let [alder, birch, cedar] = [(); 3].map(|()| TestRelay::new());
    let (a, a_own) = offered(&alder, "alder", "foo");
    let (b, b_own) = offered(&birch, "birch", "foo");
    let (c, c_own) = offered(&cedar, "cedar", "bar");
    let served = [alder.serve(a_own), cedar.serve(c_own)];
    let moving = birch.serve(b_own);
    let plugins = saying(&names, &Says::Stored);
    let mut hub = Hub::prepared(&[a, b, c], &names, plugins, |_| {});
    for relay in [&alder, &birch, &cedar] {
        hub.until(relay, LinkState::Linked);
    }
    // The other monitor's plugins never answer, so it links to nothing.
    let mut other = Hub::in_home(hub.root.clone(), saying(&names, &Says::Silent));
    for monitor in [&mut hub, &mut other] {
        monitor.sent("foo", "resolve", 2);
        monitor.sent("bar", "resolve", 1);
        for name in names {
            assert_eq!(monitor.plugins.starts(name), 1, "{name}");
            assert_eq!(released(&monitor.plugins, name), [Value::Null; 0]);
        }
    }

    // One plugin of one monitor crashes: it alone is started again.
    hub.plugins.crash("bar");
    hub.crashed(1);
    hub.clock.advance(SECOND);
    hub.sent("bar", "start", 2);
    assert_eq!(hub.plugins.starts("foo"), 1);
    assert_eq!(names.map(|name| other.plugins.starts(name)), [1, 1]);

    // Disconnected: its path goes, and the plugin stays for `birch`.
    hub.act(&alder, Change::Disconnect);
    for monitor in [&mut hub, &mut other] {
        monitor.sent("foo", "release", 1);
        let alders = handle(&monitor.plugins, "foo", "alder");
        assert_eq!(released(&monitor.plugins, "foo"), [alders]);
        assert!(monitor.plugins.running("foo"));
    }

    // Moved to another transport: the link stays, and its path with it,
    // until the relay is next dialled.
    hub.edit(&birch, |record| record.transport = PluginName::parse("bar"));
    other.ended("foo");
    hub.read(&birch, "bar");
    assert!(hub.plugins.running("foo"));
    assert_eq!(released(&hub.plugins, "foo").len(), 1);
    moving.drop_link();
    hub.lost(&birch, SECOND);
    let moved = birch.serve(b_own);
    hub.clock.advance(SECOND);
    hub.until(&birch, LinkState::Linked);
    hub.ended("foo");
    for monitor in [&mut hub, &mut other] {
        let birches = handle(&monitor.plugins, "foo", "birch");
        assert_eq!(released(&monitor.plugins, "foo")[1..], [birches]);
        assert_eq!(monitor.plugins.sent("foo", "stop").len(), 1);
        assert!(monitor.plugins.running("bar"));
    }

    // Forgotten: its path goes, and the plugin stays for `birch`. The
    // process of `hub`'s that `cedar` was reached through crashed, so its
    // successor holds no path to release.
    hub.act(&cedar, Change::Forget);
    other.sent("bar", "release", 1);
    let cedars = handle(&other.plugins, "bar", "cedar");
    assert_eq!(released(&other.plugins, "bar"), [cedars]);
    hub.stepped("the forgotten relay's link to end", |_| {
        monitor_log(&other.root)
            .contains("why=\"forgotten")
            .then_some(())
    });
    assert!(hub.plugins.running("bar"));
    assert_eq!(released(&hub.plugins, "bar"), [Value::Null; 0]);

    let theirs = hub.plugins.clone();
    hub.leave();
    assert!(!theirs.running("bar"));
    assert_eq!(theirs.sent("bar", "stop").len(), 1);
    assert!(other.plugins.running("bar"), "another monitor's plugin");
    assert_eq!(other.plugins.sent("bar", "stop"), [Value::Null; 0]);
    let theirs = other.plugins.clone();
    other.leave();
    assert!(!theirs.running("bar"));
    assert_eq!(names.map(|name| theirs.starts(name)), [1, 1]);
    for served in served.into_iter().chain([moved]) {
        served.drop_link_if_up();
    }
}

/// TLK-09: there is never more than one process of a name. A relay that
/// comes to want a plugin that is still stopping waits for the old process
/// to end, here by the kill 5 seconds after its `stop`, and is then asked
/// about at the new one.
#[test]
fn a_plugin_wanted_again_while_it_stops_is_started_once_it_has_ended() {
    let relay = TestRelay::new();
    let (stored, own) = offered(&relay, "buildbox", "foo");
    let plugins = saying(&["foo"], &Says::Stored);
    plugins.ignores_stop("foo");
    let mut hub = Hub::prepared(&[stored], &["foo"], plugins, |_| {});
    let served = relay.serve(own);
    hub.until(&relay, LinkState::Linked);
    hub.act(&relay, Change::Disconnect);
    hub.sent("foo", "stop", 1);
    hub.clock.waits(PLUGIN);
    hub.act(&relay, Change::Reconnect);
    hub.clock.waits(RESOLVE);

    hub.clock.advance(5 * SECOND - MILLISECOND);
    hub.clock.waits(RESOLVE);
    assert!(hub.plugins.running("foo"));
    assert_eq!(hub.plugins.starts("foo"), 1);
    let again = relay.serve(own);
    hub.clock.advance(MILLISECOND);
    hub.until(&relay, LinkState::Linked);
    assert_eq!(hub.plugins.starts("foo"), 2);
    let asked = hub.plugins.sent("foo", "resolve");
    assert_eq!(asked.len(), 2);
    assert_ne!(asked[0]["relay"], asked[1]["relay"]);

    // The monitor's own stop has the same bound, so time must pass.
    let clock = hub.clock.clone();
    let stopping = hub.plugins.clone();
    let ending = std::thread::spawn(move || {
        give_up::wait_for("the plugin to be told to stop", || {
            (stopping.sent("foo", "stop").len() == 2).then_some(())
        });
        clock.advance(5 * SECOND);
    });
    hub.leave();
    ending.join().unwrap();
    for served in [served, again] {
        served.drop_link_if_up();
    }
}

/// #2401: a monitor that exits leaves no plugin behind. One that ignores
/// its `stop` is waited for until the 5 seconds the contract gives it are
/// over on the links' clock, and not a millisecond less, and is killed.
#[test]
fn a_monitor_that_exits_kills_a_plugin_that_does_not_stop_in_its_five_seconds() {
    let relay = TestRelay::new();
    let (stored, _own) = offered(&relay, "buildbox", "foo");
    let plugins = saying(&["foo"], &Says::Silent);
    plugins.ignores_stop("foo");
    let mut hub = Hub::prepared(&[stored], &["foo"], plugins.clone(), |_| {});
    hub.sent("foo", "resolve", 1);
    let clock = hub.clock.clone();
    let ending = std::thread::spawn(move || {
        clock.waits(PLUGIN);
        assert_eq!(plugins.sent("foo", "stop").len(), 1);
        clock.advance(5 * SECOND - MILLISECOND);
        clock.waits(PLUGIN);
        assert!(plugins.running("foo"), "killed before its time was up");
        clock.advance(MILLISECOND);
        plugins
    });
    hub.leave();
    let plugins = ending.join().unwrap();
    assert!(!plugins.running("foo"), "a plugin outlived its monitor");
}

/// HST-06 (W24, O8): a plugin that crashes at once after every start is
/// started again 1, 2 and 4 seconds later on the links' clock, and not a
/// millisecond sooner. The relay linked through it stays linked, its
/// plugin asked nothing more, and another relay's plugin is untouched.
#[test]
fn hst_06_a_plugin_that_crashes_after_every_start_costs_no_link_and_no_other_plugin() {
    let (relay, other) = (TestRelay::new(), TestRelay::new());
    let (stored, own) = offered(&relay, "buildbox", "foo");
    let (beside, others) = offered(&other, "desk", "bar");
    let names = ["foo", "bar"];
    let plugins = saying(&names, &Says::Stored);
    let mut hub = Hub::prepared(&[stored, beside], &names, plugins, |_| {});
    let served = [relay.serve(own), other.serve(others)];
    hub.until(&relay, LinkState::Linked);
    hub.until(&other, LinkState::Linked);

    for (starts, delay) in [(1, SECOND), (2, 2 * SECOND), (3, 4 * SECOND)] {
        hub.sent("foo", "start", starts);
        hub.plugins.crash("foo");
        hub.crashed(starts);
        hub.waits_on(delay - MILLISECOND);
        assert_eq!(hub.plugins.starts("foo"), starts, "{delay:?}");
        hub.clock.advance(MILLISECOND);
        hub.sent("foo", "start", starts + 1);
    }
    for relay in [&relay, &other] {
        let state = hub.monitor.link_state(&relay.identity.public());
        assert_eq!(state, Some(LinkState::Linked));
    }
    assert_eq!(hub.logged("relay link ended"), [""; 0]);
    assert_eq!(hub.plugins.sent("foo", "resolve").len(), 1);
    assert_eq!(hub.plugins.starts("bar"), 1);
    assert_eq!(hub.plugins.heard("bar").len(), 3, "hello, start, resolve");
    for served in served {
        served.drop_link_if_up();
    }
    hub.leave();
}

/// #2401: an edit of the record while its plugin is asked, or before the
/// next pass, begins a new path for a new address or pairing: the old one
/// is released and the same process is asked by a new handle. The plugin
/// is never stopped, for the relay goes on using it.
#[test]
fn an_edited_address_or_pairing_begins_a_new_path_at_the_same_process() {
    let relay = TestRelay::new();
    let (stored, _) = through(&relay, "buildbox", TRANSPORT_ADDRESS, "foo");
    let plugins = Plugins::default();
    let script = [
        Says::Silent,
        Says::Silent,
        Says::Candidates(Vec::new()),
        Says::Stored,
    ];
    plugins.script("foo", &script);
    let mut hub = Hub::prepared(&[stored], &["foo"], plugins, |_| {});
    hub.sent("foo", "resolve", 1);
    let (paired, own) = through(&relay, "buildbox", TRANSPORT_ADDRESS, "foo");
    hub.edit(&relay, |record| *record = paired.clone());
    hub.sent("foo", "resolve", 2);
    hub.edit(&relay, |record| record.address = "tunnel-2".to_owned());
    hub.sent("foo", "resolve", 3);
    hub.lost(&relay, SECOND);
    let (served, address) = (relay.serve(own), relay.address.to_string());
    hub.edit(&relay, |record| record.address.clone_from(&address));
    let asked = hub.sent("foo", "resolve", 4);

    let addresses: Vec<_> = asked.iter().map(|asked| &asked["address"]).collect();
    let edited = [TRANSPORT_ADDRESS, TRANSPORT_ADDRESS, "tunnel-2", &address];
    assert_eq!(addresses, edited);
    let handles: Vec<_> = asked.iter().map(|asked| asked["relay"].clone()).collect();
    assert_eq!(released(&hub.plugins, "foo"), handles[..3]);
    assert_eq!(hub.plugins.starts("foo"), 1);
    assert_eq!(hub.plugins.sent("foo", "stop"), [Value::Null; 0]);
    hub.until(&relay, LinkState::Linked);
    served.drop_link_if_up();
    hub.leave();
}

/// #2401 (starting-and-stopping, "What the user sees"): a plugin that is
/// `Not loaded` gets the checks before a start afresh once another relay
/// comes to want it, so one installed meanwhile is started, for both.
#[test]
fn a_plugin_that_is_not_loaded_is_checked_again_when_another_relay_wants_it() {
    let (first, second) = (TestRelay::new(), TestRelay::new());
    let (waits, _) = through(&first, "buildbox", TRANSPORT_ADDRESS, "foo");
    let (stored, own) = offered(&second, "desk", "foo");
    let plugins = saying(&["foo"], &Says::Stored);
    let mut hub = Hub::prepared(std::slice::from_ref(&waits), &[], plugins, |_| {});
    hub.needs_transport(&first, MINUTE);
    assert_eq!(hub.logged("transport plugin not loaded").len(), 1);
    Plugins::install(&hub.root, "foo");
    let served = second.serve(own);
    remember(&hub.root, &[waits, stored]);
    hub.until(&second, LinkState::Linked);
    assert_eq!(hub.plugins.starts("foo"), 1);
    assert_eq!(hub.logged("transport plugin not loaded").len(), 1);
    hub.clock.advance(MINUTE);
    let asked = hub.sent("foo", "resolve", 2);
    assert_eq!(asked[1]["address"], TRANSPORT_ADDRESS);
    assert_eq!(hub.plugins.starts("foo"), 1);
    served.drop_link_if_up();
    hub.leave();
}
