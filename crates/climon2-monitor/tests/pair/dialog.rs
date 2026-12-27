//! #2405 (spec #2370; TLK-14, O4): a pairing the links dialog asks for is
//! dialled where the monitor's own process of the chosen plugin says, the
//! record keeps the plugin's name, and an edit changes it. The plugins are
//! in memory, the links run on a clock the test moves, and the relays are
//! dialled over loopback.
use super::common::{self, Clocks, Fake, Manual, SharedClock, Standing, give_up};
use super::plugins::{Plugins, Says};
use super::*;
use climon2_core::plugin::PluginName;
use climon2_monitor::{
    Action, Change, Event, LinkNews, Linking, Monitor, Prompt, PromptBox, Room, Stroke, Transports,
    links::Edits,
};
use serde_json::{Value, json};

/// An address only a plugin can use.
const TRANSPORT_ADDRESS: &str = "yak.tailnet.example";
/// The wait for a plugin that is not ready, as the links' clock hears it
/// kept.
const PAIRING: &str = "pairing wait";
const NOT_READY: Says = Says::Error("not-ready");
const SECOND: Duration = Duration::from_secs(1);

fn name(text: &str) -> PluginName {
    PluginName::parse(text).unwrap()
}

/// A running monitor of a home with the plugin `foo` in memory.
struct Hub {
    _directory: TempHome,
    home: HomeLayout,
    plugins: Plugins,
    clock: Manual,
    monitor: Monitor,
}

impl Hub {
    fn new() -> Self {
        Self::prepared(&["foo"], &[])
    }

    /// One with each of the plugins `installed`, that remembers `relays`.
    fn prepared(installed: &[&str], relays: &[pairing::Relay]) -> Self {
        Self::shown(installed, relays, |transports| transports)
    }

    /// One whose consumer shows its user what a plugin asks.
    fn prompting() -> Self {
        Self::shown(&["foo"], &[], Transports::prompting)
    }

    fn shown(
        installed: &[&str],
        relays: &[pairing::Relay],
        consumer: impl FnOnce(Transports) -> Transports,
    ) -> Self {
        let (directory, home) = home();
        common::remember(home.root(), relays);
        for name in installed {
            Plugins::install(home.root(), name);
        }
        let (plugins, clock) = (Plugins::default(), Manual::new());
        let system = || -> SharedClock { Arc::new(climon2_monitor::System) };
        let clocks = Clocks {
            link: Arc::new(clock.clone()),
            look: system(),
            schedule: system(),
            shutdown: Arc::new(Standing),
        };
        let transports = consumer(plugins.transports(home.root()));
        let monitor = common::started_reaching(home.root(), "", clocks, "trace", transports);
        Self {
            _directory: directory,
            home,
            plugins,
            clock,
            monitor,
        }
    }

    /// Asks for a pairing at `address` through `transport`.
    fn pair(&mut self, address: &str, transport: Option<&str>, pin: &Pin) {
        self.act(Linking::Pair {
            address: address.to_owned(),
            pin: pin.clone(),
            transport: transport.map(name),
        });
    }

    fn act(&mut self, linking: Linking) -> Vec<Event> {
        self.monitor
            .act(Action::Link(linking), common::now(), &Fake)
    }

    /// What the pairing came to: the relay's name, or why it did not pair.
    fn came_to(&mut self) -> Result<String, String> {
        match news(&mut self.monitor) {
            LinkNews::Paired(paired) => Ok(paired.name),
            LinkNews::Unpaired(why) => Err(why),
            other => panic!("{other:?}"),
        }
    }

    /// The one relay remembered: its address and its plugin.
    fn record(&self) -> (String, Option<String>) {
        let [record] = <[_; 1]>::try_from(relays(&self.home)).unwrap();
        let transport = record.transport.map(|name| name.to_string());
        (record.address, transport)
    }

    /// Waits until `foo` was asked `count` times.
    fn asked(&self, count: usize) -> Vec<Value> {
        give_up::wait_for("the plugin to be asked", || {
            let asked = self.plugins.sent("foo", "resolve");
            (asked.len() >= count).then_some(asked)
        })
    }

    fn says(&self, method: &str, params: &Value) {
        let notice = json!({"jsonrpc": "2.0", "method": method, "params": params});
        self.plugins.say("foo", &format!("{notice}\n"));
    }

    /// The plugin asks `text`, as its request `id`, and the pairing waits on
    /// that.
    fn asks(&mut self, id: u64, text: &str) -> Prompt {
        let params = json!({"text": text, "hidden": false});
        let ask = json!({"jsonrpc": "2.0", "id": id, "method": "ask", "params": params});
        self.plugins.say("foo", &format!("{ask}\n"));
        give_up::wait_for("the pairing to wait on a prompt", || {
            self.monitor.pairing_prompt()
        })
    }

    /// The user types `text` at `prompt` and ends it with `stroke`.
    fn replies(&self, prompt: Prompt, text: &str, stroke: Stroke<'_>) {
        let room = Room {
            cells: 80,
            rows: 20,
        };
        let mut open = PromptBox::new(prompt, false);
        assert!(open.take(Stroke::Text(text), room).is_none());
        let (to, reply) = open.take(stroke, room).flatten().unwrap();
        self.monitor.answer_prompt(to, reply);
    }

    /// How many processes of `foo` were started before it was last asked by
    /// the pairing, `nth` in all.
    fn started_before(&self, nth: usize) -> usize {
        let heard = self.plugins.heard("foo");
        let methods = heard.iter().filter_map(|line| line["method"].as_str());
        let mut asked = 0;
        let until = methods.take_while(|method| {
            asked += usize::from(*method == "resolve");
            asked < nth
        });
        until.filter(|method| *method == "hello").count()
    }

    fn leave(mut self) {
        common::leave(&mut self.monitor);
    }
}

/// TLK-14: a pairing through a plugin dials where it says. The plugin is
/// told the address and what the user calls the relay, and neither it nor
/// the log hears the PIN. The record holds the address as typed and the
/// plugin's name. The path is released once the pairing is over.
#[test]
fn tlk_14_a_dialog_pairing_is_dialled_where_the_chosen_plugin_says() {
    let mut hub = Hub::new();
    let (mut relay, pin) = invited("buildbox");
    hub.plugins.script("foo", &[Says::dial(&[relay.address])]);
    hub.pair(TRANSPORT_ADDRESS, Some("foo"), &pin);
    assert_eq!(hub.came_to(), Ok("buildbox".to_owned()));
    assert!(matches!(relay.seen().paired, Invitation::Paired(_)));
    let kept = (TRANSPORT_ADDRESS.to_owned(), Some("foo".to_owned()));
    assert_eq!(hub.record(), kept);
    let asked = &hub.asked(1)[0];
    assert_eq!(asked["address"], TRANSPORT_ADDRESS);
    assert_eq!(asked["label"], TRANSPORT_ADDRESS, "it has no name yet");
    let released = give_up::wait_for("the path to be released", || {
        hub.plugins.sent("foo", "release").into_iter().next()
    });
    assert_eq!(released["relay"], asked["relay"]);

    let digits: String = pin
        .to_string()
        .chars()
        .filter(char::is_ascii_digit)
        .collect();
    let told = Value::Array(hub.plugins.heard("foo")).to_string();
    let logged = common::monitor_log(hub.home.root());
    assert!(logged.contains("relay paired"), "{logged}");
    for text in [told, logged] {
        assert!(!text.contains(&digits) && !text.contains(&pin.to_string()));
    }
    hub.leave();
}

/// TLK-14: with `none` chosen the typed address is dialled, no plugin is
/// started and the record names none, though the relay's record named one
/// before: the form showed `none`.
#[test]
fn tlk_14_none_dials_the_typed_address_and_starts_no_plugin() {
    let mut hub = Hub::new();
    let (mut relay, pin) = invited("buildbox");
    let address = relay.address.to_string();
    hub.pair(&address, None, &pin);
    assert_eq!(hub.came_to(), Ok("buildbox".to_owned()));
    assert_eq!(hub.record(), (address, None));
    assert_eq!(hub.plugins.starts("foo"), 0);
    relay.seen();
    hub.leave();
}

/// TLK-08 and TLK-11 for the dialog: a plugin that cannot be used leaves a
/// dialable address to be dialled. With an address only it could use
/// nothing pairs, and the form is told of the plugin first why, in the
/// words of `c2 monitor pair`.
#[test]
fn tlk_08_a_plugin_that_offers_nothing_leaves_the_typed_address_or_says_why() {
    let unreachable = format!(
        "cannot reach the relay at {TRANSPORT_ADDRESS}: only its transport can use this address"
    );
    type Prepare = fn(&Hub);
    let cases: [(&str, Prepare, &str); 4] = [
        ("bar", |_| {}, "transport bar not loaded: not installed"),
        ("foo", |_| {}, "transport foo: it offers no address"),
        (
            "foo",
            |hub| hub.plugins.script("foo", &[Says::Error("not-signed-in")]),
            "transport foo: sign-in was refused for this relay; it offers no address",
        ),
        (
            "foo",
            |hub| hub.plugins.garbles("foo"),
            "transport foo not loaded: it broke the contract",
        ),
    ];
    for (plugin, prepare, warning) in cases {
        let mut hub = Hub::new();
        prepare(&hub);
        let (mut relay, pin) = invited("buildbox");
        hub.pair(TRANSPORT_ADDRESS, Some(plugin), &pin);
        let why = hub.came_to().unwrap_err();
        assert!(why.starts_with(warning), "{warning}, but {why}");
        assert!(why.ends_with(&format!("; {unreachable}")), "{why}");
        assert!(relays(&hub.home).is_empty());

        let address = relay.address.to_string();
        hub.pair(&address, Some(plugin), &pin);
        assert_eq!(hub.came_to(), Ok("buildbox".to_owned()), "{plugin}");
        assert_eq!(hub.record(), (address, Some(plugin.to_owned())));
        assert!(common::monitor_log(hub.home.root()).contains(warning));
        relay.seen();
        hub.leave();
    }
}

/// TLK-08 for the dialog (#2403): a pairing with an address only a plugin
/// that is not loaded could use says so and dials nothing, so it spends
/// no attempt of the PIN. Tried again once the plugin is installed, in the
/// same monitor, it pairs by that PIN.
#[test]
fn tlk_08_a_dialog_pairing_works_once_its_plugin_is_installed() {
    let mut hub = Hub::prepared(&[], &[]);
    let (mut relay, pin) = invited("buildbox");
    hub.plugins.script("foo", &[Says::dial(&[relay.address])]);
    for _ in 0..2 {
        hub.pair(TRANSPORT_ADDRESS, Some("foo"), &pin);
        let why = format!(
            "transport foo not loaded: not installed; cannot reach the relay at \
             {TRANSPORT_ADDRESS}: only its transport can use this address"
        );
        assert_eq!(hub.came_to(), Err(why));
        assert!(relays(&hub.home).is_empty());
        assert_eq!(hub.plugins.starts("foo"), 0);
    }
    Plugins::install(hub.home.root(), "foo");
    hub.pair(TRANSPORT_ADDRESS, Some("foo"), &pin);
    assert_eq!(hub.came_to(), Ok("buildbox".to_owned()));
    let kept = (TRANSPORT_ADDRESS.to_owned(), Some("foo".to_owned()));
    assert_eq!(hub.record(), kept);
    relay.seen();
    hub.leave();
}

/// #2405: a plugin that is not ready is waited for: it is asked again once
/// it says that it is, or that its transport is up, and is given up 30
/// seconds after its first answer.
#[test]
fn a_dialog_pairing_waits_for_a_plugin_that_is_not_ready() {
    for (method, params) in [
        ("ready", json!({})),
        ("state", json!({"state": "up", "addresses": []})),
    ] {
        let mut hub = Hub::new();
        let (mut relay, pin) = invited("buildbox");
        let candidate = Says::dial(&[relay.address]);
        hub.plugins.script("foo", &[NOT_READY, candidate]);
        hub.pair(TRANSPORT_ADDRESS, Some("foo"), &pin);
        hub.asked(1);
        hub.clock.waits(PAIRING);
        hub.clock.advance(30 * SECOND - Duration::from_millis(1));
        hub.clock.waits(PAIRING);
        assert_eq!(hub.asked(1).len(), 1, "it said nothing new");
        hub.says(method, &params);
        assert_eq!(hub.came_to(), Ok("buildbox".to_owned()), "{method}");
        relay.seen();
        hub.leave();
    }

    let mut hub = Hub::new();
    let (_relay, pin) = invited("buildbox");
    hub.plugins.script("foo", &[NOT_READY]);
    hub.pair(TRANSPORT_ADDRESS, Some("foo"), &pin);
    hub.clock.waits(PAIRING);
    hub.clock.advance(30 * SECOND);
    let why = hub.came_to().unwrap_err();
    let warning = "transport foo: not ready yet; it offers no address; ";
    assert!(why.starts_with(warning), "{warning}, but {why}");
    hub.leave();
}

/// #2405: where the monitor shows no prompts, a plugin that needs a sign-in
/// ends the pairing with the sentence of `c2 monitor pair`.
#[test]
fn a_dialog_pairing_that_can_show_no_prompt_says_where_to_sign_in() {
    let mut hub = Hub::new();
    let (_relay, pin) = invited("buildbox");
    hub.plugins.script("foo", &[NOT_READY]);
    hub.pair(TRANSPORT_ADDRESS, Some("foo"), &pin);
    hub.asked(1);
    hub.says("state", &json!({"state": "sign-in-needed"}));
    let why = hub.came_to().unwrap_err();
    let sentence = "transport foo: sign-in needed: run c2 monitor pair in a terminal once; ";
    assert!(why.starts_with(sentence), "{why}");
    hub.leave();
}

/// TLK-04 and TLK-14: pairing again asks the plugin the relay's record
/// names, and the relay keeps its one record. A pairing that waits for a
/// plugin ends with the monitor, which does not wait for it.
#[test]
fn tlk_14_pairing_again_asks_the_relays_plugin_and_ends_with_the_monitor() {
    let (mut relay, pin) = invited("buildbox");
    let (mut record, _) = common::record(&common::TestRelay::new(), "yak");
    record.relay_public_key = pairing::PublicKey::new(*relay.identity.public().as_bytes());
    record.address = TRANSPORT_ADDRESS.to_owned();
    record.transport = Some(name("foo"));
    // It waits to be paired with again, and is not dialled meanwhile.
    record.forgotten_by_relay = true;
    let mut hub = Hub::prepared(&["foo"], &[record]);
    hub.plugins.script("foo", &[Says::dial(&[relay.address])]);
    hub.pair(TRANSPORT_ADDRESS, Some("foo"), &pin);
    assert_eq!(hub.came_to(), Ok("yak".to_owned()));
    let kept = (TRANSPORT_ADDRESS.to_owned(), Some("foo".to_owned()));
    assert_eq!(hub.record(), kept);
    relay.seen();
    hub.leave();

    let mut hub = Hub::new();
    hub.plugins.script("foo", &[NOT_READY]);
    hub.pair(TRANSPORT_ADDRESS, Some("foo"), &pin);
    hub.clock.waits(PAIRING);
    hub.leave();
}

/// TLK-13 and TLK-14: an edit changes the plugin the relay is reached
/// through, alone or with the rest, and one that names none leaves it as it
/// is.
#[test]
fn tlk_14_an_edit_changes_the_records_transport_and_nothing_it_does_not_name() {
    let other = common::TestRelay::new();
    let (mut record, _) = common::record(&other, "buildbox");
    // Not dialled: only its record matters.
    record.disconnected = true;
    let address = record.address.clone();
    let mut hub = Hub::prepared(&["foo"], &[record]);
    let relay = other.identity.public();
    let mut edit = |edits: Edits| {
        let told = hub.act(Linking::Relay(relay, Change::Edit(edits)));
        assert_eq!(told, [Event::Link(LinkNews::Changed)]);
        hub.record()
    };
    let through = |transport: Option<&str>| Edits {
        transport: Some(transport.map(name)),
        ..Edits::default()
    };
    let foo = (address.clone(), Some("foo".to_owned()));
    assert_eq!(edit(through(Some("foo"))), foo);
    let renamed = Edits {
        name: Some("yak".to_owned()),
        ..Edits::default()
    };
    assert_eq!(edit(renamed), foo, "it names no transport");
    assert_eq!(edit(through(None)), (address, None));
    hub.leave();
}

/// TLK-14: the plugins to choose from are the installed ones in the order
/// of `c2 plugin list`, found only when asked for and with none started.
/// One without a hub end is not listed, and one that cannot load is, each
/// with climon2's sentence for why it cannot be chosen.
#[test]
fn tlk_14_the_plugins_to_choose_from_are_found_with_none_started() {
    let mut hub = Hub::prepared(&["web", "foo", "bar", "broken"], &[]);
    let plugins = hub.home.plugins();
    std::fs::write(plugins.join("climon2-transport-web.toml"), "web = true").unwrap();
    std::fs::remove_file(plugins.join("climon2-transport-broken.toml")).unwrap();
    std::fs::write(plugins.join("notes.txt"), "no plugin").unwrap();
    assert_eq!(hub.monitor.installed(), None, "nobody asked");
    hub.monitor.find_plugins();
    let found =
        |monitor: &Monitor| give_up::wait_for("the plugins to be found", || monitor.installed());
    let installed = found(&hub.monitor);
    let listed: Vec<_> = installed.listed().map(PluginName::as_str).collect();
    let first_party = ["tailscale", "devtunnel", "ngrok", "ssh"];
    assert_eq!(listed[..4], first_party);
    assert_eq!(listed[4..], ["bar", "broken", "foo"]);
    let why_not = |plugin: &str| installed.why_not(&name(plugin));
    assert_eq!(why_not("foo"), None);
    assert_eq!(why_not("bar"), None);
    let sentence = |why: &str| Some(why.to_owned());
    assert_eq!(why_not("ssh"), sentence("not installed"));
    assert_eq!(why_not("gone"), sentence("not installed"));
    assert_eq!(why_not("broken"), sentence("its metadata file is missing"));
    assert_eq!(why_not("web"), sentence("it has no link role for a hub"));
    assert_eq!(installed.unread(), None);

    // Each look finds them as they are then.
    std::fs::remove_dir_all(&plugins).unwrap();
    std::fs::write(&plugins, "no folder").unwrap();
    give_up::wait_for("a look that cannot read the folder", || {
        hub.monitor.find_plugins();
        let installed = hub.monitor.installed()?;
        let why = installed.unread()?;
        assert!(why.starts_with(&format!("cannot read {}: ", plugins.display())));
        assert_eq!(installed.listed().count(), 0);
        Some(())
    });
    for plugin in ["foo", "bar", "web", "broken"] {
        assert_eq!(hub.plugins.starts(plugin), 0, "{plugin}");
    }
    hub.leave();
}

/// PRM-02 and TLK-14 (#2405): a pairing waits on what its plugin asks with
/// no deadline, and goes on once its user has answered: the same process is
/// asked again, and the relay is dialled where it says then. The PIN goes to
/// neither the plugin nor the log.
#[test]
fn prm_02_a_pairing_goes_on_once_its_plugins_question_is_answered() {
    let mut hub = Hub::prompting();
    let (mut relay, pin) = invited("buildbox");
    let candidate = Says::dial(&[relay.address]);
    hub.plugins.script("foo", &[NOT_READY, candidate]);
    assert_eq!(hub.monitor.pairing_prompt(), None);
    hub.pair(TRANSPORT_ADDRESS, Some("foo"), &pin);
    hub.clock.waits(PAIRING);
    let prompt = hub.asks(1, "Which account?");
    assert_eq!(prompt.text(), "Which account?");
    // Far past the 30 seconds a plugin that asks nothing is given.
    hub.clock.advance(3600 * SECOND);
    assert_eq!(hub.asked(1).len(), 1);
    assert!(hub.monitor.pairing_prompt().is_some());
    hub.replies(prompt, "sam", Stroke::Enter);
    assert_eq!(hub.came_to(), Ok("buildbox".to_owned()));
    assert_eq!(hub.started_before(2), 1, "the same process is asked again");
    assert_eq!(hub.monitor.pairing_prompt(), None);
    relay.seen();
    let digits: String = pin
        .to_string()
        .chars()
        .filter(char::is_ascii_digit)
        .collect();
    let told = Value::Array(hub.plugins.heard("foo")).to_string();
    assert!(told.contains("sam"));
    assert!(!told.contains(&digits) && !told.contains(&pin.to_string()));
    assert!(!common::monitor_log(hub.home.root()).contains(&digits));
    hub.leave();
}

/// PRM-02 (#2405): a plugin that takes its prompt back, as once its user has
/// signed in elsewhere, is asked again at once where the relay is, though
/// nobody answered it.
#[test]
fn prm_02_a_pairing_goes_on_once_its_plugin_takes_its_question_back() {
    let mut hub = Hub::prompting();
    let (mut relay, pin) = invited("buildbox");
    let candidate = Says::dial(&[relay.address]);
    hub.plugins.script("foo", &[NOT_READY, candidate]);
    hub.pair(TRANSPORT_ADDRESS, Some("foo"), &pin);
    hub.clock.waits(PAIRING);
    hub.asks(1, "Sign in to go on.");
    // A look so late that only the open prompt keeps the pairing waiting.
    hub.clock.advance(3600 * SECOND);
    hub.clock.waits(PAIRING);
    assert_eq!(hub.asked(1).len(), 1);
    hub.says("prompt-done", &json!({}));
    assert_eq!(hub.came_to(), Ok("buildbox".to_owned()));
    relay.seen();
    hub.leave();
}

/// PRM-02 and TLK-11 (#2405): a prompt its user cancels ends the wait. The
/// typed address is dialled if it can be, and otherwise the form is told
/// why nothing was.
#[test]
fn prm_02_a_cancelled_question_leaves_the_typed_address_or_says_why() {
    let mut hub = Hub::prompting();
    let (mut relay, pin) = invited("buildbox");
    hub.plugins.script("foo", &[NOT_READY]);
    hub.pair(TRANSPORT_ADDRESS, Some("foo"), &pin);
    hub.asked(1);
    let prompt = hub.asks(1, "Which account?");
    hub.replies(prompt, "", Stroke::Escape);
    let why = hub.came_to().unwrap_err();
    let warning = "transport foo: not ready yet; it offers no address; ";
    assert!(why.starts_with(warning), "{why}");

    hub.pair(&relay.address.to_string(), Some("foo"), &pin);
    hub.asked(2);
    let prompt = hub.asks(2, "Which account?");
    hub.replies(prompt, "", Stroke::Escape);
    assert_eq!(hub.came_to(), Ok("buildbox".to_owned()));
    relay.seen();
    hub.leave();
}

/// #2405: a pairing that waits on a prompt can be given up, and no other
/// can. The plugin is told that its path is not needed, no relay is dialled,
/// no news of it follows, and another pairing starts at once.
#[test]
fn a_pairing_that_waits_on_a_question_can_be_given_up() {
    let mut hub = Hub::prompting();
    let (mut relay, pin) = invited("buildbox");
    assert!(!hub.monitor.give_up_pairing(), "there is none");
    hub.plugins.script("foo", &[NOT_READY]);
    hub.pair(&relay.address.to_string(), Some("foo"), &pin);
    hub.clock.waits(PAIRING);
    assert!(!hub.monitor.give_up_pairing(), "nothing is asked");
    hub.asks(1, "Which account?");
    assert!(hub.monitor.give_up_pairing());
    assert!(!hub.monitor.give_up_pairing(), "once");
    assert_eq!(hub.monitor.pairing_prompt(), None);
    give_up::wait_for("the path to be released", || {
        (!hub.plugins.sent("foo", "release").is_empty()).then_some(())
    });
    assert!(relays(&hub.home).is_empty());
    // The first connection the relay hears of is the next pairing's, and so
    // is the first news.
    hub.pair(&relay.address.to_string(), None, &pin);
    assert_eq!(hub.came_to(), Ok("buildbox".to_owned()));
    relay.seen();
    hub.leave();
}
