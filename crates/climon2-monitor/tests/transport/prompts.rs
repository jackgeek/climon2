//! #2406: what a transport plugin asks its user, through the monitor
//! library's own interface (PRM-02, PRM-06 and HST-05, Host): a relay
//! offers it while it waits, its consumer opens it, and the reply goes to
//! the plugin that asked and nowhere else.
use super::*;
use climon2_monitor::{Prompt, PromptBox, Room, Stroke};

const ROOM: Room = Room {
    cells: 80,
    rows: 20,
};

impl Hub {
    /// The plugin `name` sends the request or notification `message`.
    fn sends(&self, name: &str, message: &Value) {
        self.plugins.say(name, &format!("{message}\n"));
    }

    /// The plugin `name` asks `text`, as its request `id`.
    fn asks(&self, name: &str, id: u64, text: &str) {
        let params = json!({"text": text, "hidden": false});
        let ask = json!({"jsonrpc": "2.0", "id": id, "method": "ask", "params": params});
        self.sends(name, &ask);
    }

    /// Which of the monitor's relays offer an answer.
    fn offering(&self) -> Vec<bool> {
        let relays = self.monitor.relays();
        relays.iter().map(|relay| relay.offers.answer).collect()
    }

    /// Steps the monitor until its relays offer an answer as `wanted` says.
    fn offers(&mut self, wanted: &[bool]) {
        give_up::wait_for("the relays' offers", || {
            self.monitor.step(&Clock, &Fake);
            (self.offering() == wanted).then_some(())
        });
    }

    /// The prompt of `relay`'s plugin once it is `text`.
    fn prompted(&mut self, relay: &TestRelay, text: &str) -> Prompt {
        give_up::wait_for(text, || {
            self.monitor.step(&Clock, &Fake);
            let prompt = self.monitor.prompt(&relay.identity.public());
            prompt.filter(|prompt| prompt.text() == text)
        })
    }

    /// What the plugin `name` was answered to its request `id`.
    fn answered(&mut self, name: &str, id: u64) -> Value {
        self.stepped("the answer to a prompt", |plugins| {
            let heard = plugins.heard(name).into_iter();
            heard
                .rev()
                .find(|line| line["id"] == id && line["method"].is_null())
        })
    }

    /// The user types `text` at `prompt` and ends it with `stroke`.
    fn replies(&self, prompt: Prompt, text: &str, stroke: Stroke<'_>) {
        let mut open = PromptBox::new(prompt, false);
        assert!(open.take(Stroke::Text(text), ROOM).is_none());
        let (to, reply) = open.take(stroke, ROOM).flatten().unwrap();
        self.monitor.answer_prompt(to, reply);
    }
}

/// A hub that remembers each of `relays`, reached through the plugin beside
/// it, once every one of those plugins runs.
fn hub(relays: &[(&TestRelay, &str)]) -> Hub {
    let name = |index: usize| format!("relay-{index}");
    let stored = relays.iter().enumerate();
    let stored = stored
        .map(|(index, (relay, plugin))| through(relay, &name(index), TRANSPORT_ADDRESS, plugin).0);
    let stored: Vec<_> = stored.collect();
    let mut hub = Hub::prepared(&stored, &["foo", "bar"], Plugins::default(), |_| {});
    for (_, plugin) in relays {
        hub.sent(plugin, "resolve", 1);
    }
    hub
}

/// PRM-02 and PRM-06 (D16, T16, Host): a plugin's one prompt is offered by
/// every relay that uses it and by no other. Answered through one, it is
/// answered once, by the plugin that asked, and offered by none. The
/// answer is in no line to the other plugin, no log and no file.
#[test]
fn prm_06_an_answer_reaches_only_the_plugin_that_asked() {
    let relays = [TestRelay::new(), TestRelay::new(), TestRelay::new()];
    let [first, second, other] = &relays;
    let mut hub = hub(&[(first, "foo"), (second, "foo"), (other, "bar")]);
    assert_eq!(hub.offering(), [false; 3]);
    hub.asks("foo", 7, "Which account?");
    hub.offers(&[true, true, false]);
    assert_eq!(hub.monitor.prompt(&other.identity.public()), None);
    let prompt = hub.prompted(first, "Which account?");
    let same = hub.monitor.prompt(&second.identity.public());
    assert_eq!(same.as_ref(), Some(&prompt), "one prompt for both");
    assert_eq!(prompt.plugin().as_str(), "foo");
    assert!(hub.monitor.prompt_waits(prompt.number()));

    hub.replies(prompt.clone(), "sam-the-account", Stroke::Enter);
    let reply = hub.answered("foo", 7);
    assert_eq!(reply["result"], json!({"answer": "sam-the-account"}));
    hub.offers(&[false; 3]);
    assert!(!hub.monitor.prompt_waits(prompt.number()));

    // The number of a prompt that is over answers no other, whichever
    // plugin asks next.
    hub.asks("foo", 8, "Which region?");
    hub.asks("bar", 8, "Which project?");
    hub.offers(&[true; 3]);
    hub.replies(prompt, "too-late", Stroke::Enter);
    let next = hub.prompted(other, "Which project?");
    hub.replies(next, "a-project", Stroke::Enter);
    let reply = hub.answered("bar", 8);
    assert_eq!(reply["result"], json!({"answer": "a-project"}));
    hub.offers(&[true, true, false]);

    let said = |name: &str| Value::Array(hub.plugins.heard(name)).to_string();
    assert_eq!(said("foo").matches("sam-the-account").count(), 1);
    assert!(!said("foo").contains("a-project"));
    assert!(!said("bar").contains("sam-the-account"));
    assert!(!format!("{}{}", said("foo"), said("bar")).contains("too-late"));
    let (root, _kept) = (hub.root.clone(), hub._directory.take());
    hub.leave();
    assert_ne!(
        holding(&root, "foo"),
        [""; 0],
        "the store is looked through"
    );
    for word in ["sam-the-account", "a-project", "too-late", "Which"] {
        assert_eq!(holding(&root, word), [""; 0], "{word}");
    }
}

/// The files under `folder` that hold `word`.
fn holding(folder: &std::path::Path, word: &str) -> Vec<String> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            found.extend(holding(&path, word));
        } else if String::from_utf8_lossy(&std::fs::read(&path).unwrap_or_default()).contains(word)
        {
            found.push(path.display().to_string());
        }
    }
    found
}

/// PRM-02 (D19, Host): Escape answers `cancelled`. A prompt its plugin
/// takes back, or whose plugin crashes, waits no more; the restarted
/// plugin's own is another.
#[test]
fn prm_02_a_prompt_waits_until_it_is_answered_or_its_plugin_takes_it_back() {
    let relay = TestRelay::new();
    let mut hub = hub(&[(&relay, "foo")]);
    hub.asks("foo", 1, "First?");
    let first = hub.prompted(&relay, "First?");
    hub.replies(first, "", Stroke::Escape);
    let reply = hub.answered("foo", 1);
    assert_eq!(reply["error"]["data"]["code"], "cancelled");

    hub.asks("foo", 2, "Second?");
    let second = hub.prompted(&relay, "Second?").number();
    hub.sends(
        "foo",
        &json!({"jsonrpc": "2.0", "method": "prompt-done", "params": {}}),
    );
    hub.offers(&[false]);
    assert!(!hub.monitor.prompt_waits(second));

    hub.asks("foo", 3, "Third?");
    let third = hub.prompted(&relay, "Third?").number();
    hub.clock.advance(3600 * SECOND);
    hub.offers(&[true]);
    assert!(hub.monitor.prompt_waits(third), "there is no deadline");
    hub.plugins.crash("foo");
    hub.offers(&[false]);
    assert!(!hub.monitor.prompt_waits(third));
    hub.crashed(1);
    hub.clock.advance(SECOND);
    hub.stepped("the restart", |plugins| {
        (plugins.sent("foo", "start").len() == 2).then_some(())
    });
    hub.asks("foo", 1, "Fourth?");
    let fourth = hub.prompted(&relay, "Fourth?").number();
    assert_ne!(fourth, third);
    hub.leave();
}

/// PRM-02: a consumer that shows no prompt has none, and its plugins are
/// told so, a restarted one too.
#[test]
fn prm_02_a_monitor_that_shows_no_prompt_tells_its_plugins_so() {
    let relay = TestRelay::new();
    let (stored, _own) = through(&relay, "buildbox", TRANSPORT_ADDRESS, "foo");
    let (_directory, root) = home();
    Plugins::install(&root, "foo");
    remember(&root, &[stored]);
    let plugins = Plugins::default();
    let transports = plugins.transports(&root);
    let mut hub = Hub::reaching(root, plugins, transports);
    hub.sent("foo", "start", 1);
    hub.asks("foo", 4, "Anyone?");
    let reply = hub.answered("foo", 4);
    assert_eq!(reply["error"]["data"]["code"], "unsupported");
    assert_eq!(hub.offering(), [false]);
    hub.leave();
}

/// HST-05 (D15, W18, W38, Monitor and Fault): a plugin that opens and takes
/// back thousands of prompts among as many state notices, with a second
/// prompt beside each, is one offer on its own relay. Its consumer hears
/// of none of it, only its last state and its open prompt are held, and
/// the other plugin's relay is answered as before.
#[test]
fn hst_05_a_storm_of_prompts_is_one_offer_and_nothing_else() {
    const STORM: u64 = 2_000;
    let relays = [TestRelay::new(), TestRelay::new()];
    let [stormy, calm] = &relays;
    let mut hub = hub(&[(stormy, "foo"), (calm, "bar")]);
    let done = json!({"jsonrpc": "2.0", "method": "prompt-done", "params": {}});
    let mut events = Vec::new();
    for id in 0..STORM {
        hub.asks("foo", 2 * id, &format!("Ask {id}?"));
        hub.asks("foo", 2 * id + 1, "A second?");
        let message = format!("try {id}");
        hub.states(&json!({"state": "retrying", "code": "provider-error", "message": message}));
        if id + 1 < STORM {
            hub.sends("foo", &done);
        }
        events.extend(hub.monitor.step(&Clock, &Fake));
    }
    let last = hub.prompted(stormy, &format!("Ask {}?", STORM - 1));
    assert_eq!(events, [], "a consumer is told of no prompt");
    assert_eq!(hub.offering(), [true, false]);
    let second = hub.answered("foo", 2 * STORM - 1);
    assert_eq!(second["error"]["data"]["code"], "not-ready");
    let view = hub.monitor.relays().swap_remove(0).transport.unwrap();
    let why = view.why.unwrap();
    assert!(why.ends_with(&format!("\"try {}\"", STORM - 1)), "{why}");

    hub.replies(last, "yes", Stroke::Enter);
    let reply = hub.answered("foo", 2 * STORM - 2);
    assert_eq!(reply["result"], json!({"answer": "yes"}));
    hub.asks("bar", 1, "Calm?");
    hub.offers(&[false, true]);
    hub.leave();
}
