//! #2402 (spec #2370; TLK-11, PRM-04, PLG-05 and PRM-06 at the Contract
//! layer): a command that pairs through a transport plugin starts the
//! plugin for its one dial, shows its prompts in its own terminal, dials
//! where it says and stops it. The plugins are in memory, the terminal is
//! scripted, and the clock moves only when a test moves it; the relays are
//! dialled over loopback.
use super::plugins::{Plugins, Says};
use super::*;
use climon2_core::plugin::TransportChoice;
use climon2_monitor::{
    Clock,
    links::{Console, Look},
};
use climon2_test_net::Refusing;
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    path::Path,
    sync::Mutex,
    time::{Instant, SystemTime},
};

/// An address only a plugin can use.
const TRANSPORT_ADDRESS: &str = "yak.tailnet.example";

const HEADING: &str = "From the transport plugin foo, not from climon2:\r\n";

/// A clock the test moves.
struct Moved {
    start: Instant,
    by: Mutex<Duration>,
    /// How much each reading moves it.
    each: Duration,
}

impl Moved {
    fn still() -> Arc<Self> {
        Self::moving(Duration::ZERO)
    }

    fn moving(each: Duration) -> Arc<Self> {
        Arc::new(Self {
            start: climon2_platform::clock::epoch(),
            by: Mutex::default(),
            each,
        })
    }

    fn set(&self, millis: u64) {
        *self.by.lock().unwrap() = Duration::from_millis(millis);
    }
}

impl Clock for Moved {
    fn now(&self) -> Instant {
        let mut by = self.by.lock().unwrap();
        *by += self.each;
        self.start + *by
    }

    fn wall(&self) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000)
    }
}

/// What a scripted user does once what they wait for is there: given what
/// the terminal shows, what the next look finds, or nothing yet.
type Step = Box<dyn FnMut(&str) -> Option<Look>>;

/// A terminal whose user does each of `steps` in turn.
#[derive(Default)]
struct Scripted {
    prompts: bool,
    steps: VecDeque<Step>,
    /// What was typed before anyone looked.
    ahead: Vec<u8>,
    drawn: String,
    warnings: Vec<String>,
}

impl Scripted {
    fn terminal() -> Self {
        Self {
            prompts: true,
            ..Self::default()
        }
    }

    /// Next, `step`.
    fn then(&mut self, step: impl FnMut(&str) -> Option<Look> + 'static) -> &mut Self {
        self.steps.push_back(Box::new(step));
        self
    }

    /// Next, once `ready`, does `act` and types nothing.
    fn once(&mut self, ready: impl Fn() -> bool + 'static, act: impl Fn() + 'static) -> &mut Self {
        self.then(move |_| {
            ready().then(|| {
                act();
                Look::Typed(Vec::new())
            })
        })
    }

    /// Next, once the terminal shows `text` last, the user types `keys`.
    fn types(&mut self, text: &'static str, keys: &'static str) -> &mut Self {
        self.then(move |drawn| {
            let shown = drawn.ends_with(text);
            shown.then(|| Look::Typed(keys.as_bytes().to_vec()))
        })
    }
}

impl Console for Scripted {
    fn prompts(&self) -> bool {
        self.prompts
    }

    fn look(&mut self, wait: Duration) -> Look {
        if wait.is_zero() {
            return Look::Typed(std::mem::take(&mut self.ahead));
        }
        std::thread::yield_now();
        let look = self.steps.front_mut().and_then(|step| step(&self.drawn));
        if look.is_some() {
            self.steps.pop_front();
        }
        look.unwrap_or(Look::Typed(Vec::new()))
    }

    fn draw(&mut self, text: &str) {
        self.drawn.push_str(text);
    }

    fn warn(&mut self, warning: &str) {
        self.prompts = false;
        self.warnings.push(warning.to_owned());
    }
}

/// A home with the plugin `foo` in memory, and the clock of its commands.
struct Hub {
    _directory: TempHome,
    home: HomeLayout,
    plugins: Plugins,
    clock: Arc<Moved>,
}

impl Hub {
    fn new() -> Self {
        let (directory, home) = home();
        Plugins::install(home.root(), "foo");
        Self {
            _directory: directory,
            home,
            plugins: Plugins::default(),
            clock: Moved::still(),
        }
    }

    /// `c2 monitor pair <address> --transport <transport>`, or without it.
    fn pair(
        &self,
        address: &str,
        transport: Option<&str>,
        pin: &Pin,
        console: &mut Scripted,
    ) -> Result<Paired, Unpaired> {
        let chosen = transport.map(TransportChoice::parse);
        let planned = links::plan(&self.home, address, None, chosen)?;
        let hosting = self.plugins.hosting(self.home.root());
        let greeting = Greeting::starting(LARGEST_RECORD);
        let paired = planned.pair_through(hosting, console, pin, greeting, &*self.clock);
        assert!(!self.plugins.running("foo"), "the plugin outlived its use");
        paired
    }

    /// The one relay remembered.
    fn record(&self) -> pairing::Relay {
        let [record] = <[_; 1]>::try_from(relays(&self.home)).unwrap();
        record
    }

    fn transport(&self) -> Option<String> {
        self.record().transport.map(|name| name.to_string())
    }

    /// Whether `foo` was asked `count` times, to wait on.
    fn asked(&self, count: usize) -> impl Fn() -> bool + 'static {
        let plugins = self.plugins.clone();
        move || plugins.sent("foo", "resolve").len() == count
    }

    /// `foo` sends the request or notification `message`.
    fn sends(&self, message: &Value) -> impl Fn() + 'static {
        let (plugins, line) = (self.plugins.clone(), format!("{message}\n"));
        move || plugins.say("foo", &line)
    }

    /// What `foo` was answered to its request `id`.
    fn answer(&self, id: i64) -> Value {
        let heard = self.plugins.heard("foo");
        let mut answers = heard
            .into_iter()
            .filter(|message| message["id"] == id && message["method"].is_null());
        let answer = answers.next().expect("an answer");
        assert_eq!(answers.next(), None, "one answer");
        answer
    }
}

fn ask(id: i64, hidden: bool) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "method": "ask",
        "params": {"text": "Your token?", "hidden": hidden}})
}

fn notice(method: &str, params: &Value) -> Value {
    json!({"jsonrpc": "2.0", "method": method, "params": params})
}

const NOT_READY: Says = Says::Error("not-ready");

/// TLK-11, PRM-04 and #2402: the plugin is started for the dial and told
/// the address and what the user calls the relay. Its message is drawn at
/// once under climon2's own line, with the address on a line of its own,
/// and Enter dismisses it. Once it is ready it is asked again, its
/// candidate is dialled, and it is stopped. The record holds the address
/// as typed and the plugin's name.
#[test]
fn tlk_11_a_plugin_that_prompts_signs_in_and_is_dialled_through() {
    let hub = Hub::new();
    let (mut relay, pin) = invited("buildbox");
    let candidate = Says::dial(&[relay.address]);
    // Asked again as the prompt ends, and again once it is ready.
    hub.plugins
        .script("foo", &[NOT_READY, NOT_READY, candidate]);
    let show = json!({"jsonrpc": "2.0", "id": 41, "method": "show", "params":
        {"text": "Sign in to Foo.", "url": "https://foo.example/a", "code": "AB-12"}});
    let mut console = Scripted::terminal();
    let state = notice("state", &json!({"state": "sign-in-needed"}));
    console
        .once(hub.asked(1), hub.sends(&state))
        .once(|| true, hub.sends(&show))
        .types("Esc Cancel", "\r")
        .once(hub.asked(2), hub.sends(&notice("ready", &json!({}))));
    let paired = hub
        .pair(TRANSPORT_ADDRESS, Some("foo"), &pin, &mut console)
        .unwrap();
    assert_eq!(paired.name, "buildbox");
    assert!(matches!(relay.seen().paired, Invitation::Paired(_)));

    let message = "  Sign in to Foo.\r\n  Open  https://foo.example/a\r\n  Code  AB-12\r\n";
    let drawn = format!("{HEADING}{message}Enter Done  Esc Cancel\r\n");
    assert_eq!(console.drawn, drawn);
    assert_eq!(console.warnings, [""; 0]);
    assert_eq!(hub.answer(41)["result"], json!({}));

    let asked = hub.plugins.sent("foo", "resolve");
    assert_eq!(asked.len(), 3);
    assert!(
        asked.iter().all(|one| one["relay"] == asked[0]["relay"]),
        "one path"
    );
    for asked in &asked {
        assert_eq!(asked["address"], TRANSPORT_ADDRESS);
        assert_eq!(asked["label"], TRANSPORT_ADDRESS, "it has no name yet");
    }
    assert_eq!(hub.plugins.starts("foo"), 1);
    assert_eq!(hub.plugins.sent("foo", "stop").len(), 1);
    let record = hub.record();
    assert_eq!(record.address, TRANSPORT_ADDRESS);
    assert_eq!(hub.transport().as_deref(), Some("foo"));
}

/// PRM-04 and PRM-06: a hidden answer is drawn as one dot for each
/// character, and only the plugin gets it: the terminal and the log never
/// do. A plain one is echoed as it is typed, and a character two cells wide
/// is taken back from both.
#[test]
fn prm_06_a_hidden_answer_goes_to_the_plugin_and_nowhere_else() {
    for (hidden, question, echo) in [
        (true, "Answer (hidden): ", "••••••\u{8} \u{8}•\u{8} \u{8}•"),
        (
            false,
            "Answer: ",
            "s3cres\u{8} \u{8}\u{65e5}\u{8} \u{8}\u{8} \u{8}t",
        ),
    ] {
        let hub = Hub::new();
        let (relay, pin) = invited("buildbox");
        let candidate = Says::dial(&[relay.address]);
        hub.plugins.script("foo", &[NOT_READY, candidate]);
        let mut console = Scripted::terminal();
        console
            .once(hub.asked(1), hub.sends(&ask(41, hidden)))
            .types(question, "s3cres")
            .then(|_| Some(Look::Typed(b"\x7f".to_vec())))
            .then(|_| Some(Look::Typed("\u{65e5}".as_bytes().to_vec())))
            .then(|_| Some(Look::Typed(b"\x7f".to_vec())))
            .then(|_| Some(Look::Typed(b"t".to_vec())))
            .then(|_| Some(Look::Typed(b"\r".to_vec())));
        let log = climon2_platform::logging::LogFile::general(hub.home.root()).unwrap();
        let dispatch = log.dispatch(Some("trace")).unwrap();
        tracing::dispatcher::with_default(&dispatch, || {
            apart();
            hub.pair(TRANSPORT_ADDRESS, Some("foo"), &pin, &mut console)
        })
        .unwrap();
        assert_eq!(hub.answer(41)["result"], json!({"answer": "s3cret"}));
        let drawn = format!("{HEADING}  Your token?\r\n{question}{echo}\r\n");
        assert_eq!(console.drawn, drawn);
        let logged = std::fs::read_to_string(log.path()).unwrap();
        assert!(logged.contains("relay paired"), "{logged}");
        assert!(!logged.contains("s3cre"), "{logged}");
    }
}

/// PRM-04: Escape answers `cancelled`. The user is then not kept waiting:
/// the plugin has nothing to offer, which is said, and the address the user
/// typed is dialled.
#[test]
fn prm_04_escape_cancels_and_the_pairing_goes_on_without_the_plugin() {
    let hub = Hub::new();
    let (mut relay, pin) = invited("buildbox");
    hub.plugins.script("foo", &[NOT_READY]);
    let mut console = Scripted::terminal();
    console
        .once(hub.asked(1), hub.sends(&ask(41, true)))
        .types("(hidden): ", "ab\x1b");
    let address = relay.address.to_string();
    hub.pair(&address, Some("foo"), &pin, &mut console).unwrap();
    relay.seen();
    assert_eq!(hub.answer(41)["error"]["data"]["code"], "cancelled");
    let warning = "transport foo: not ready yet; it offers no address";
    assert_eq!(console.warnings, [warning]);
    assert!(hub.asked(1)(), "it was not asked again");
    assert_eq!(hub.transport().as_deref(), Some("foo"), "it stays named");
}

/// TLK-11: a plugin that prompts before it answers where the relay is
/// answers knowing what its user said, so it is not asked a second time: one
/// that prompts at every question would never let its user go.
#[test]
fn tlk_11_a_plugin_that_prompts_before_it_answers_is_asked_once() {
    let hub = Hub::new();
    hub.plugins.script("foo", &[Says::Silent]);
    let mut console = Scripted::terminal();
    let plugins = hub.plugins.clone();
    let answered = move || {
        let heard = plugins.heard("foo");
        heard.iter().any(|message| message["id"] == 41)
    };
    let plugins = hub.plugins.clone();
    console
        .once(hub.asked(1), hub.sends(&ask(41, false)))
        .types("Answer: ", "yes\r")
        .once(answered, move || plugins.offer::<&str>("foo", &[]));
    hub.pair(
        TRANSPORT_ADDRESS,
        Some("foo"),
        &pin("12345678"),
        &mut console,
    )
    .unwrap_err();
    assert!(hub.asked(1)(), "it was asked again");
    let warning = "transport foo: it offers no address";
    assert_eq!(console.warnings, [warning]);
}

/// PRM-04: Ctrl+C at a prompt stops the command with its status. The plugin
/// is stopped, nothing was dialled and nothing is remembered.
#[test]
fn prm_04_a_stop_at_a_prompt_ends_the_command_and_the_plugin() {
    let hub = Hub::new();
    let (relay, pin) = invited("buildbox");
    hub.plugins.script("foo", &[NOT_READY]);
    let mut console = Scripted::terminal();
    console
        .once(hub.asked(1), hub.sends(&ask(41, false)))
        .then(|drawn| drawn.ends_with("Answer: ").then_some(Look::Stop(130)));
    let address = relay.address.to_string();
    let stopped = hub
        .pair(&address, Some("foo"), &pin, &mut console)
        .unwrap_err();
    assert!(matches!(stopped, Unpaired::Stopped(130)), "{stopped:?}");
    assert!(console.drawn.ends_with("Answer: \r\n"), "{}", console.drawn);
    assert_eq!(console.warnings, [""; 0]);
    assert_eq!(hub.plugins.sent("foo", "stop").len(), 1);
    assert!(untouched(&relay));
    assert!(relays(&hub.home).is_empty());
}

/// PRM-04: a prompt the plugin takes back leaves the terminal, and the
/// plugin is asked again.
#[test]
fn prm_04_a_withdrawn_prompt_says_so_and_the_plugin_is_asked_again() {
    let hub = Hub::new();
    let (relay, pin) = invited("buildbox");
    let candidate = Says::dial(&[relay.address]);
    hub.plugins.script("foo", &[NOT_READY, candidate]);
    let mut console = Scripted::terminal();
    let withdraw = hub.sends(&notice("prompt-done", &json!({})));
    console
        .once(hub.asked(1), hub.sends(&ask(41, false)))
        .then(move |drawn| {
            drawn.ends_with("Answer: ").then(|| {
                withdraw();
                Look::Typed(b"ye".to_vec())
            })
        });
    hub.pair(TRANSPORT_ADDRESS, Some("foo"), &pin, &mut console)
        .unwrap();
    let gone = "Answer: ye\r\nclimon2: transport foo no longer needs an answer\r\n";
    assert!(console.drawn.ends_with(gone), "{}", console.drawn);
}

/// PRM-04: what was typed before a prompt was drawn answers nothing: not
/// what was typed while there was none, nor what waited unread.
#[test]
fn prm_04_what_was_typed_before_a_prompt_does_not_answer_it() {
    let hub = Hub::new();
    let (relay, pin) = invited("buildbox");
    let candidate = Says::dial(&[relay.address]);
    hub.plugins.script("foo", &[NOT_READY, candidate]);
    let mut console = Scripted::terminal();
    console.ahead = b"yes\r".to_vec();
    let prompt = hub.sends(&ask(41, false));
    let asked = hub.asked(1);
    console
        .then(move |_| {
            asked().then(|| {
                prompt();
                Look::Typed(b"no\r".to_vec())
            })
        })
        .types("Answer: ", "mine\r");
    hub.pair(TRANSPORT_ADDRESS, Some("foo"), &pin, &mut console)
        .unwrap();
    assert_eq!(hub.answer(41)["result"], json!({"answer": "mine"}));
}

/// TLK-11: a prompt that comes while the relay is being dialled is drawn
/// and answered as any other, and the dial goes on.
#[test]
fn tlk_11_a_prompt_during_the_dial_is_answered() {
    let hub = Hub::new();
    let mut relay = TestRelay::named("buildbox");
    let pin = relay.invitations.mint(now(), &mut System);
    hub.plugins.script("foo", &[Says::dial(&[relay.address])]);
    let (answers, ready) = std::sync::mpsc::channel::<()>();
    let mut console = Scripted::terminal();
    console
        .once(hub.asked(1), hub.sends(&ask(41, false)))
        .types("Answer: ", "yes\r")
        .once(|| true, move || answers.send(()).unwrap());
    // The relay takes the dial only once the prompt was answered.
    let served = thread::scope(|scope| {
        let serving = scope.spawn(move || {
            ready.recv().unwrap();
            let identity = relay.identity.clone();
            relay.serve(identity);
            relay.seen()
        });
        hub.pair(TRANSPORT_ADDRESS, Some("foo"), &pin, &mut console)
            .unwrap();
        serving.join().unwrap()
    });
    assert!(matches!(served.paired, Invitation::Paired(_)));
    assert_eq!(hub.answer(41)["result"], json!({"answer": "yes"}));
}

/// A stop while the relay is being dialled does not wait for the dial, and
/// remembers nothing.
#[test]
fn a_stop_during_the_dial_ends_the_command() {
    let hub = Hub::new();
    let silent = TestRelay::named("buildbox");
    hub.plugins.script("foo", &[Says::dial(&[silent.address])]);
    let mut console = Scripted::terminal();
    console
        .once(hub.asked(1), || ())
        .then(|_| Some(Look::Typed(Vec::new())))
        .then(|_| Some(Look::Stop(143)));
    let stopped = hub
        .pair(
            TRANSPORT_ADDRESS,
            Some("foo"),
            &pin("12345678"),
            &mut console,
        )
        .unwrap_err();
    assert!(matches!(stopped, Unpaired::Stopped(143)), "{stopped:?}");
    assert!(relays(&hub.home).is_empty());
}

/// Makes the installed plugin `foo` of a home unusable.
type Spoil = fn(&Hub);

fn metadata(hub: &Hub, text: &str) {
    let file = hub.home.plugins().join("climon2-transport-foo.toml");
    std::fs::write(file, text).unwrap();
}

/// Every way a plugin is not started at all or stopped at its first
/// exchange that a home in memory can show, and its sentence.
const UNLOADABLE: [(&str, Spoil); 6] = [
    ("not installed", |hub| {
        std::fs::remove_dir_all(hub.home.plugins()).unwrap();
        Plugins::install(hub.home.root(), "bar");
    }),
    ("its metadata file is missing", |hub| {
        let file = hub.home.plugins().join("climon2-transport-foo.toml");
        std::fs::remove_file(file).unwrap();
    }),
    ("its metadata file cannot be read", |hub| {
        metadata(hub, "link = [");
    }),
    ("it has no link role for a hub", |hub| {
        metadata(hub, "link = [\"relay\"]");
    }),
    (
        "its options in transport-foo.toml were not accepted",
        |hub| {
            std::fs::write(hub.home.root().join("transport-foo.toml"), "a = [").unwrap();
        },
    ),
    ("it broke the contract", |hub| {
        // It writes this before it answers `hello`.
        hub.plugins.garbles("foo");
    }),
];

/// PLG-05 and TLK-11: whatever keeps the plugin from loading is a warning
/// with climon2's sentence. An address that can be dialled is dialled and
/// paired with; no other plugin is started and this one not again. The
/// plugin the user named stays named for the next start.
#[test]
fn plg_05_a_plugin_that_cannot_load_is_a_warning_and_the_address_is_dialled() {
    for (why, spoil) in UNLOADABLE {
        let hub = Hub::new();
        Plugins::install(hub.home.root(), "bar");
        spoil(&hub);
        let (mut relay, pin) = invited("buildbox");
        let address = relay.address.to_string();
        let mut console = Scripted::terminal();
        hub.pair(&address, Some("foo"), &pin, &mut console).unwrap();
        relay.seen();
        assert_eq!(
            console.warnings,
            [format!("transport foo not loaded: {why}")]
        );
        assert_eq!(
            hub.plugins.sent("foo", "resolve"),
            [] as [Value; 0],
            "{why}"
        );
        assert!(hub.plugins.starts("foo") <= 1, "{why}");
        assert_eq!(hub.plugins.starts("bar"), 0, "{why}");
        assert_eq!(hub.transport().as_deref(), Some("foo"));
    }
}

/// PLG-05 and TLK-11: with an address only the plugin can use there is then
/// nothing to dial, and nothing is paired with.
#[test]
fn plg_05_a_transport_address_pairs_nothing_without_its_plugin() {
    for (why, spoil) in UNLOADABLE {
        let hub = Hub::new();
        spoil(&hub);
        let mut console = Scripted::terminal();
        let unpaired = hub
            .pair(
                TRANSPORT_ADDRESS,
                Some("foo"),
                &pin("12345678"),
                &mut console,
            )
            .unwrap_err();
        assert_eq!(
            console.warnings,
            [format!("transport foo not loaded: {why}")]
        );
        assert_eq!(
            unpaired.to_string(),
            "cannot reach the relay at yak.tailnet.example: \
             only its transport can use this address"
        );
        assert!(relays(&hub.home).is_empty());
    }
}

/// PLG-05: a word that can name no plugin is a warning too, shown escaped
/// and cut, and it changes nothing of what a relay's record names.
#[test]
fn plg_05_a_word_that_names_no_plugin_is_a_warning() {
    let hub = Hub::new();
    let planned = |word: &str| {
        let chosen = Some(TransportChoice::parse(word));
        links::plan(&hub.home, "box:1", None, chosen).unwrap()
    };
    let bad = planned("My\u{1b}Tunnel");
    let warning = "transport \"My\\u{1b}Tunnel\" not loaded: not a plugin name";
    assert_eq!(bad.misnamed().as_deref(), Some(warning));
    assert_eq!(bad.plugin(), None);
    let long = planned(&"A".repeat(33)).misnamed().unwrap();
    assert!(long.contains(&format!("\"{}\"", "A".repeat(32))), "{long}");
    for good in ["foo", "none"] {
        assert_eq!(planned(good).misnamed(), None);
    }
}

/// #938, item 7, and PLG-05: a plugin that goes away once it has loaded
/// contributes nothing either. It is not started again, and the address is
/// dialled.
#[test]
fn plg_05_a_plugin_that_crashes_is_not_started_again() {
    let hub = Hub::new();
    hub.plugins.script("foo", &[Says::Silent]);
    let (mut relay, pin) = invited("buildbox");
    let mut console = Scripted::terminal();
    let plugins = hub.plugins.clone();
    console.once(hub.asked(1), move || plugins.crash("foo"));
    let address = relay.address.to_string();
    hub.pair(&address, Some("foo"), &pin, &mut console).unwrap();
    relay.seen();
    let warning = "transport foo: it exited unexpectedly; it offers no address";
    assert_eq!(console.warnings, [warning]);
    assert_eq!(hub.plugins.starts("foo"), 1);
}

/// PRM-04 (O9): with no terminal every prompt is answered `unsupported`,
/// and a plugin that waits for a sign-in is not waited for: the user is
/// told where they can sign in.
#[test]
fn prm_04_with_no_terminal_a_prompt_is_unsupported_and_the_user_is_told() {
    let hub = Hub::new();
    hub.plugins.script("foo", &[Says::Silent, NOT_READY]);
    let mut console = Scripted::default();
    let (state, plugins) = (
        notice("state", &json!({"state": "sign-in-needed"})),
        hub.plugins.clone(),
    );
    console
        .once(hub.asked(1), hub.sends(&ask(41, true)))
        .once(|| true, hub.sends(&state))
        .once(|| true, move || plugins.offer::<&str>("foo", &[]));
    let unpaired = hub
        .pair(
            TRANSPORT_ADDRESS,
            Some("foo"),
            &pin("12345678"),
            &mut console,
        )
        .unwrap_err();
    assert!(matches!(unpaired, Unpaired::Unreachable(..)));
    assert_eq!(hub.answer(41)["error"]["data"]["code"], "unsupported");
    assert_eq!(console.drawn, "");
    let warning = "transport foo: sign-in needed: run c2 monitor pair in a terminal once";
    assert_eq!(console.warnings, [warning]);
}

/// A plugin that is not ready is hoped for as long as one question may take
/// and no longer, on the command's clock; so is one that does not answer.
#[test]
fn a_plugin_is_given_30_seconds_to_have_candidates() {
    let never = "transport foo: it did not answer in time; it offers no address";
    let unready = "transport foo: not ready yet; it offers no address";
    for (says, warning) in [(NOT_READY, unready), (Says::Silent, never)] {
        let hub = Hub::new();
        hub.plugins.script("foo", &[says]);
        let mut console = Scripted::terminal();
        let to = |millis| {
            let clock = Arc::clone(&hub.clock);
            move || clock.set(millis)
        };
        let (short, at) = (to(29_999), to(30_000));
        let looks = Arc::new(Mutex::new(0));
        let looked = Arc::clone(&looks);
        console.once(hub.asked(1), short);
        for _ in 0..3 {
            let looked = Arc::clone(&looked);
            console.once(|| true, move || *looked.lock().unwrap() += 1);
        }
        console.once(|| true, at);
        hub.pair(
            TRANSPORT_ADDRESS,
            Some("foo"),
            &pin("12345678"),
            &mut console,
        )
        .unwrap_err();
        assert_eq!(*looks.lock().unwrap(), 3, "it gave up a millisecond early");
        assert!(console.steps.is_empty());
        assert_eq!(console.warnings, [warning]);
    }
}

/// A plugin that becomes ready while its answer is awaited, and then answers
/// that it has none, is asked again: its answer may be older than its news.
#[test]
fn a_plugin_that_is_ready_before_it_answers_none_is_asked_again() {
    let hub = Hub::new();
    let (relay, pin) = invited("buildbox");
    let candidate = Says::dial(&[relay.address]);
    hub.plugins.script("foo", &[Says::Silent, candidate]);
    let mut console = Scripted::terminal();
    let plugins = hub.plugins.clone();
    console
        .once(hub.asked(1), hub.sends(&notice("ready", &json!({}))))
        .once(|| true, || ())
        .once(|| true, move || plugins.offer::<&str>("foo", &[]));
    hub.pair(TRANSPORT_ADDRESS, Some("foo"), &pin, &mut console)
        .unwrap();
    assert!(hub.asked(2)());
}

/// PRM-01 in a command: an open prompt has no deadline, and its user's
/// answer begins the 30 seconds afresh.
#[test]
fn an_open_prompt_is_waited_for_and_its_answer_renews_the_hope() {
    let hub = Hub::new();
    let (relay, pin) = invited("buildbox");
    let candidate = Says::dial(&[relay.address]);
    let script = [NOT_READY, NOT_READY, candidate];
    hub.plugins.script("foo", &script);
    let mut console = Scripted::terminal();
    let clock = |millis| {
        let clock = Arc::clone(&hub.clock);
        move || clock.set(millis)
    };
    const HOURS: u64 = 5 * 3_600_000;
    console
        .once(hub.asked(1), hub.sends(&ask(41, false)))
        .once(|| true, clock(HOURS))
        .once(|| true, || ())
        .types("Answer: ", "yes\r")
        .once(hub.asked(2), clock(HOURS + 29_999))
        .once(|| true, hub.sends(&notice("ready", &json!({}))));
    hub.pair(TRANSPORT_ADDRESS, Some("foo"), &pin, &mut console)
        .unwrap();
    assert_eq!(hub.plugins.sent("foo", "resolve").len(), 3);
}

/// A plugin that says it is up is asked again, and what it last said of its
/// transport is the reason given when it still has nothing.
#[test]
fn a_plugin_that_comes_up_is_asked_again_and_its_state_is_the_reason() {
    let hub = Hub::new();
    hub.plugins
        .script("foo", &[NOT_READY, Says::Error("unsupported")]);
    let mut console = Scripted::terminal();
    console.once(
        hub.asked(1),
        hub.sends(&notice("state", &json!({"state": "up"}))),
    );
    hub.pair(
        TRANSPORT_ADDRESS,
        Some("foo"),
        &pin("12345678"),
        &mut console,
    )
    .unwrap_err();
    let warning = "transport foo: it does not support this; it offers no address";
    assert_eq!(console.warnings, [warning]);

    for (state, says, warning) in [
        (
            json!({"state": "failed", "code": "provider-error", "message": "no\u{1b} luck"}),
            Says::Error("unsupported"),
            "transport foo: its provider reported a fault; the plugin says \"no luck\"; \
             it offers no address",
        ),
        (
            json!({"state": "sign-in-needed"}),
            Says::Error("unsupported"),
            "transport foo: sign-in needed; it offers no address",
        ),
        (
            json!({"state": "starting"}),
            Says::Candidates(Vec::new()),
            "transport foo: it offers no address",
        ),
        (
            json!({"state": "starting"}),
            Says::Candidates(vec![("not a host".to_owned(), 1)]),
            "transport foo: it reported an address climon2 cannot use; it offers no address",
        ),
    ] {
        let hub = Hub::new();
        // Asked again once its state is in: the first answer is dropped.
        hub.plugins.script("foo", &[NOT_READY, says]);
        let mut console = Scripted::terminal();
        console
            .once(hub.asked(1), hub.sends(&notice("state", &state)))
            .once(|| true, hub.sends(&notice("ready", &json!({}))));
        hub.pair(
            TRANSPORT_ADDRESS,
            Some("foo"),
            &pin("12345678"),
            &mut console,
        )
        .unwrap_err();
        assert_eq!(console.warnings, [warning]);
    }
}

/// TLK-03 for a pairing (R4-5, R12): the plugin's candidates alone are
/// dialled, in its order, past one that refuses, one that is no relay's
/// and one with no invitation open, none of which was given the PIN. The
/// first that pairs is the last dialled, and no candidate is remembered.
#[test]
fn tlk_03_candidates_are_dialled_in_order_until_one_pairs() {
    let hub = Hub::new();
    let refusing = Refusing::bind();
    let mut closed = TestRelay::named("closed");
    closed.serve(closed.identity.clone());
    let (mut relay, pin) = invited("buildbox");
    let (last, _) = invited("last");
    let candidates = [
        refusing.address(),
        closed.address,
        relay.address,
        last.address,
    ];
    hub.plugins.script("foo", &[Says::dial(&candidates)]);
    let (typed, _) = invited("typed");
    let address = typed.address.to_string();
    let paired = hub
        .pair(&address, Some("foo"), &pin, &mut Scripted::terminal())
        .unwrap();
    assert_eq!(paired.name, "buildbox");
    assert!(matches!(relay.seen().paired, Invitation::Paired(_)));
    closed.seen();
    assert!(untouched(&last) && untouched(&typed));
    assert_eq!(hub.record().address, address, "as typed");
}

/// A PIN is tried on one relay only: a pairing run that began and failed
/// ends the pairing, whatever candidates are left, so one mistyped PIN
/// costs one attempt.
#[test]
fn a_failed_pairing_run_spends_the_pin() {
    let hub = Hub::new();
    let (mut relay, _) = invited("buildbox");
    let (next, _) = invited("next");
    hub.plugins
        .script("foo", &[Says::dial(&[relay.address, next.address])]);
    let wrong = pin("00000000");
    let unpaired = hub
        .pair(
            TRANSPORT_ADDRESS,
            Some("foo"),
            &wrong,
            &mut Scripted::terminal(),
        )
        .unwrap_err();
    assert!(
        matches!(&unpaired, Unpaired::Refused(at, Refusal::Failed) if *at == relay.address.to_string()),
        "{unpaired:?}"
    );
    relay.seen();
    assert!(untouched(&next), "the PIN went to a second relay");
}

/// So does a pairing run that succeeded with a first link that did not:
/// the invitation was used, and no other relay is given the PIN.
#[test]
fn a_failed_first_link_spends_the_pin() {
    let hub = Hub::new();
    let mut relay = TestRelay::named("buildbox");
    relay.serve(key());
    let pin = relay.invitations.mint(now(), &mut System);
    let (next, _) = invited("next");
    hub.plugins
        .script("foo", &[Says::dial(&[relay.address, next.address])]);
    let unpaired = hub
        .pair(
            TRANSPORT_ADDRESS,
            Some("foo"),
            &pin,
            &mut Scripted::terminal(),
        )
        .unwrap_err();
    assert!(
        matches!(unpaired, Unpaired::Refused(_, Refusal::FirstLink)),
        "{unpaired:?}"
    );
    assert!(untouched(&next), "the PIN went to a second relay");
}

/// When every candidate fails, a relay that answered says more than an
/// address where nothing does, whichever came last.
#[test]
fn the_reason_of_a_failed_pairing_is_the_answer_if_there_was_one() {
    let refusing = Refusing::bind();
    for refusing_first in [true, false] {
        let hub = Hub::new();
        let mut closed = TestRelay::named("closed");
        closed.serve(closed.identity.clone());
        let mut candidates = [refusing.address(), closed.address];
        if !refusing_first {
            candidates.reverse();
        }
        hub.plugins.script("foo", &[Says::dial(&candidates)]);
        let unpaired = hub
            .pair(
                TRANSPORT_ADDRESS,
                Some("foo"),
                &pin("12345678"),
                &mut Scripted::terminal(),
            )
            .unwrap_err();
        assert!(
            matches!(unpaired, Unpaired::Refused(_, Refusal::NoInvitation)),
            "{unpaired:?}"
        );
        closed.seen();
    }
}

/// #2402: a relay's record says what it is reached through. Paired again by
/// its name, with nothing chosen, it is reached as the record says, and the
/// plugin is told the user's name for it. `none` pairs without the plugin
/// and leaves the record with none.
#[test]
fn a_relay_paired_again_keeps_its_transport_until_another_is_chosen() {
    let hub = Hub::new();
    let mut relay = TestRelay::named("buildbox");
    let address = relay.address.to_string();
    let mut again = |argument: &str, transport: Option<&str>| {
        relay.serve(relay.identity.clone());
        let pin = relay.invitations.mint(now(), &mut System);
        let mut console = Scripted::terminal();
        hub.pair(argument, transport, &pin, &mut console).unwrap();
        relay.seen();
        hub.transport()
    };
    hub.plugins.script("foo", &[Says::Stored]);
    assert_eq!(again(&address, Some("foo")).as_deref(), Some("foo"));
    assert_eq!(again("buildbox", None).as_deref(), Some("foo"));
    let asked = hub.plugins.sent("foo", "resolve");
    assert_eq!((asked.len(), &asked[1]["label"]), (2, &json!("buildbox")));
    // Its address names no plugin, so none is asked, and the record that
    // has that address keeps its own; so does one a bad word was chosen for.
    assert_eq!(again(&address, None).as_deref(), Some("foo"));
    assert_eq!(again("buildbox", Some("Bad Word")).as_deref(), Some("foo"));
    assert_eq!(hub.plugins.starts("foo"), 2);
    assert_eq!(again("buildbox", Some("none")), None);
    assert_eq!(again("buildbox", None), None);
    assert_eq!(hub.plugins.starts("foo"), 2);
}

/// A known relay paired with at another address, with nothing chosen, is
/// reached there directly from then on.
#[test]
fn a_relay_paired_at_a_new_address_drops_its_old_transport() {
    let hub = Hub::new();
    let mut relay = TestRelay::named("buildbox");
    hub.plugins.script("foo", &[Says::dial(&[relay.address])]);
    let address = relay.address.to_string();
    for (at, transport, kept) in [
        (TRANSPORT_ADDRESS, Some("foo"), Some("foo")),
        (address.as_str(), None, None),
    ] {
        relay.serve(relay.identity.clone());
        let pin = relay.invitations.mint(now(), &mut System);
        hub.pair(at, transport, &pin, &mut Scripted::terminal())
            .unwrap();
        relay.seen();
        assert_eq!(hub.transport().as_deref(), kept);
        assert_eq!(hub.record().address, at);
    }
}

/// TLK-11: a plugin that ignores being stopped does not outlive the command
/// either: it is killed once its time to go is up.
#[test]
fn tlk_11_a_plugin_that_ignores_its_stop_is_killed() {
    let mut hub = Hub::new();
    hub.clock = Moved::moving(Duration::from_millis(100));
    hub.plugins.ignores_stop("foo");
    let (relay, pin) = invited("buildbox");
    hub.plugins.script("foo", &[Says::dial(&[relay.address])]);
    hub.pair(
        TRANSPORT_ADDRESS,
        Some("foo"),
        &pin,
        &mut Scripted::terminal(),
    )
    .unwrap();
    assert!(!hub.plugins.running("foo"));
}

/// What a plugin writes to its standard error is kept in the log, and never
/// drawn.
#[test]
fn a_plugins_standard_error_goes_to_the_log_alone() {
    let hub = Hub::new();
    let (relay, pin) = invited("buildbox");
    let candidate = Says::dial(&[relay.address]);
    hub.plugins.script("foo", &[Says::Silent, candidate]);
    let mut console = Scripted::terminal();
    let (plugins, offers) = (hub.plugins.clone(), hub.plugins.clone());
    let at = [relay.address];
    console
        .once(hub.asked(1), move || {
            plugins.complain("foo", "tunnel lost\n")
        })
        .once(|| true, || ())
        .once(|| true, move || offers.offer("foo", &at));
    let log = climon2_platform::logging::LogFile::general(hub.home.root()).unwrap();
    let dispatch = log.dispatch(Some("trace")).unwrap();
    tracing::dispatcher::with_default(&dispatch, || {
        apart();
        hub.pair(TRANSPORT_ADDRESS, Some("foo"), &pin, &mut console)
    })
    .unwrap();
    let logged = std::fs::read_to_string(log.path()).unwrap();
    assert!(logged.contains("tunnel lost"), "{logged}");
    assert_eq!(console.drawn, "");
}

/// The address files of a home are its own: nothing of a pairing through a
/// plugin is written but the relay's record.
#[test]
fn tlk_07_no_candidate_is_written_to_the_home() {
    let hub = Hub::new();
    let (relay, pin) = invited("buildbox");
    hub.plugins.script("foo", &[Says::dial(&[relay.address])]);
    hub.pair(
        TRANSPORT_ADDRESS,
        Some("foo"),
        &pin,
        &mut Scripted::terminal(),
    )
    .unwrap();
    let store: &Path = &hub.home.links().join("relays.json");
    let written = std::fs::read_to_string(store).unwrap();
    assert!(written.contains(TRANSPORT_ADDRESS), "{written}");
    assert!(!written.contains(&relay.address.to_string()), "{written}");
}
