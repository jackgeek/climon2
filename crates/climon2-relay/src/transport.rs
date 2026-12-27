//! The relay's transport plugin (#2408; spec #2370, Link role, Relay end):
//! at most one, named by `relay.transport` or by `--transport`, for every
//! hub home the relay serves. It is started once the listeners are bound
//! and told the port they got, takes its turn in the relay's own loop, and
//! goes when the relay does. It changes how the relay is reached and
//! nothing else: it is never told a key, a PIN or anything of a link, no
//! link asks it anything, and whatever becomes of it, the relay goes on
//! listening where its user told it to.
//!
//! What it says of itself reaches the screen three ways: its address or its
//! state in the detail row, a line in the events pane for each change, and
//! its address in the pair box ([`Shown`]). What it asks its user waits
//! behind the dashboard's `i Sign in` (#2409, `prompt.rs`), and the reply
//! goes to it alone. The host's plugin code made
//! every word of a plugin plain and bounded before it comes here.
use climon2_core::{
    layout::HomeLayout,
    plugin::{PluginName, TransportChoice},
};
use climon2_plugin_host::{
    Address, Event, Places, Plugin, Programs, Prompt, PromptNumber, Reply, Report, Role, Serving,
    Snapshot, Standing,
};
use std::{net::SocketAddr, path::Path, time::Duration};

/// Changes told at once, before the events pane is told of them slowly.
const TOLD_AT_ONCE: u32 = 10;
/// How long after a change is told another may be, on the whole.
const TOLD_EVERY: Duration = Duration::from_secs(5);
/// The most characters shown of a word that can name no plugin.
const MISNAMED_SHOWN: usize = 32;
/// Why such a word starts nothing, as `c2 plugin list` says it of a file.
const MISNAMED: &str = "not a plugin name";

/// The transport the relay was told to use.
pub(crate) enum Transport {
    /// None: the relay is as it was before there were plugins.
    None,
    /// The setting or the flag holds a word that can name no plugin.
    Misnamed {
        shown: String,
        told: Told,
    },
    Plugin(Box<Kept>),
}

/// The one plugin the relay owns.
pub(crate) struct Kept {
    name: PluginName,
    plugin: Plugin<Programs>,
    told: Told,
    /// The last prompt an events line told of.
    told_prompt: Option<PromptNumber>,
}

/// What the dashboard shows of the transport now, beside its events.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Shown {
    /// The plugin's name.
    pub(crate) name: String,
    /// Its state, as running text words it.
    state: &'static str,
    /// Where it says the relay is reached, while it is up.
    pub(crate) addresses: Vec<String>,
    /// Whether it has a hub end, so that a hub can be told its name.
    pub(crate) hub_end: bool,
    /// Whether it has a prompt waiting for its user (#2409).
    pub(crate) asks: bool,
}

impl Shown {
    #[cfg(test)]
    pub(crate) fn of(name: &str, state: &'static str, addresses: &[&str], hub_end: bool) -> Self {
        Self {
            name: name.to_owned(),
            state,
            addresses: addresses.iter().map(|&at| at.to_owned()).collect(),
            hub_end,
            asks: false,
        }
    }

    /// The name and the addresses, once the transport is up with any.
    pub(crate) fn reached(&self) -> Option<String> {
        let up = !self.addresses.is_empty();
        up.then(|| format!("{} {}", self.name, self.addresses.join(", ")))
    }

    /// The state, while there is no address to show in its place.
    pub(crate) fn waiting(&self) -> Option<String> {
        let waiting = self.addresses.is_empty();
        waiting.then(|| format!("transport {}: {}", self.name, self.state))
    }
}

impl Transport {
    /// Starts what `choice` names at the time `now`, for a relay of `home`
    /// that listens on `addresses`. climon2's own plugins are those of
    /// `version_folder`. Every options file is read here, once, and never
    /// again. Without a plugin nothing is read.
    pub(crate) fn start(
        choice: TransportChoice,
        version_folder: &Path,
        home: &HomeLayout,
        addresses: &[SocketAddr],
        now: Duration,
    ) -> Self {
        let name = match choice {
            TransportChoice::None => return Self::None,
            TransportChoice::Misnamed(word) => return Self::misnamed(&word),
            TransportChoice::Plugin(name) => name,
        };
        let plugin = Plugin::start(
            Programs::new(home),
            &Places::new(version_folder, home),
            &Snapshot::take(home),
            name.clone(),
            Serving::Relay {
                port: port(addresses),
            },
            now,
        );
        Self::Plugin(Box::new(Kept {
            name,
            plugin,
            told: Told::default(),
            told_prompt: None,
        }))
    }

    /// `word` is the user's own, but a file may hold anything: it is shown
    /// quoted, escaped and cut.
    fn misnamed(word: &str) -> Self {
        let word: String = word.chars().take(MISNAMED_SHOWN).collect();
        Self::Misnamed {
            shown: format!("{word:?}"),
            told: Told::default(),
        }
    }

    /// Lets the plugin take its turn at the time `now`: it is read from and
    /// written to without waiting. Gives the events pane's line for a change
    /// since the last one told, if there is one.
    pub(crate) fn turn(&mut self, now: Duration) -> Option<String> {
        match self {
            Self::None => None,
            Self::Misnamed { shown, told } => {
                let line = told.tell(Some(not_loaded(shown, MISNAMED)), now);
                line.inspect(|line| warn(line))
            }
            Self::Plugin(kept) => {
                kept.turn(now);
                kept.tell(now).or_else(|| kept.tell_prompt(now))
            }
        }
    }

    pub(crate) fn shown(&mut self) -> Option<Shown> {
        match self {
            Self::None => None,
            Self::Misnamed { shown, .. } => Some(Shown {
                name: shown.clone(),
                state: NOT_LOADED,
                addresses: Vec::new(),
                hub_end: false,
                asks: false,
            }),
            Self::Plugin(kept) => kept.shown(),
        }
    }

    /// The prompt that waits for the relay's user, if one does.
    pub(crate) fn prompt(&mut self) -> Option<Prompt> {
        match self {
            Self::Plugin(kept) => kept.plugin.host()?.prompt().cloned(),
            Self::None | Self::Misnamed { .. } => None,
        }
    }

    /// Hands the plugin its user's `reply` to the prompt `to`. It is dropped
    /// when that prompt no longer waits.
    pub(crate) fn answer(&mut self, to: PromptNumber, reply: Reply) {
        if let Self::Plugin(kept) = self
            && let Some(mut host) = kept.plugin.host()
        {
            let _ = host.answer(to, reply);
        }
    }

    /// Ends the plugin with the relay: it is asked to stop, and turned until
    /// it and everything it started have gone, or its time to go is up on
    /// the clock `now` reads and it is killed. `now` paces the turns.
    pub(crate) fn end(&mut self, mut now: impl FnMut() -> Duration) {
        let Self::Plugin(kept) = self else {
            return;
        };
        kept.plugin.stop(now());
        while !kept.plugin.finished() {
            kept.turn(now());
        }
    }
}

impl Kept {
    /// One turn, whose lines for the log go there. No link is told
    /// anything of it: a plugin never costs one.
    fn turn(&mut self, now: Duration) {
        for event in self.plugin.turn(now) {
            if let Event::Diagnostic(line) = event {
                tracing::info!(transport = %self.name, line, "transport plugin's standard error");
            }
        }
    }

    fn tell(&mut self, now: Duration) -> Option<String> {
        let standing = self.plugin.standing();
        let line = self.told.tell(line(&self.name, &standing), now)?;
        if matches!(standing, Standing::NotLoaded(_)) {
            warn(&line);
        }
        Some(line)
    }

    /// The events pane's line for a prompt that began to wait. It is
    /// climon2's own and holds nothing of the prompt. It counts among the
    /// changes told, so that prompts that come and go cannot flood the pane.
    fn tell_prompt(&mut self, now: Duration) -> Option<String> {
        let waiting = self.waiting().filter(|it| self.told_prompt != Some(*it))?;
        self.told.room(now).then(|| {
            self.told_prompt = Some(waiting);
            asking(&self.name)
        })
    }

    fn waiting(&mut self) -> Option<PromptNumber> {
        self.plugin.host()?.prompt().map(Prompt::number)
    }

    fn shown(&mut self) -> Option<Shown> {
        let standing = self.plugin.standing();
        let asks = self.waiting().is_some();
        let hub_end = self
            .plugin
            .host()
            .is_some_and(|host| host.offers(Role::Hub));
        Some(Shown {
            name: self.name.to_string(),
            state: state(&standing)?,
            addresses: addresses(&standing),
            hub_end,
            asks,
        })
    }
}

/// The events line for a prompt of the plugin `name`.
fn asking(name: &PluginName) -> String {
    format!("transport {name}: it asks for you: press i to sign in")
}

/// The port the plugin is to make reachable. A plugin forwards to this
/// machine's own address, so of several it is the first that is listened on
/// there, else the first.
fn port(addresses: &[SocketAddr]) -> u16 {
    let local = |address: &&SocketAddr| address.ip().is_loopback() || address.ip().is_unspecified();
    let mut all = addresses.iter();
    let chosen = all.find(local).or(addresses.first());
    chosen.expect("a relay listens somewhere").port()
}

const NOT_LOADED: &str = "not loaded";

/// The word for `standing` (#938, item 1), as running text has it. A plugin
/// its relay stopped shows none.
fn state(standing: &Standing) -> Option<&'static str> {
    match standing {
        Standing::Running(report) => Some(reported(report)),
        Standing::NotLoaded(_) => Some(NOT_LOADED),
        Standing::Restarting(_) => Some("restarting"),
        Standing::Stopped => None,
    }
}

fn reported(report: &Report) -> &'static str {
    match report {
        Report::Up(_) => "up",
        Report::Failed(_) => "failed",
        Report::Retrying(_) => "retrying",
        Report::Starting | Report::SignInNeeded => before_up(report),
    }
}

/// The word for a plugin that has not been up and reports nothing wrong.
fn before_up(report: &Report) -> &'static str {
    match report {
        Report::SignInNeeded => "sign-in needed",
        _ => "starting",
    }
}

/// Where the plugin says the relay is reached, in its order.
fn addresses(standing: &Standing) -> Vec<String> {
    let Standing::Running(Report::Up(up)) = standing else {
        return Vec::new();
    };
    up.addresses.iter().filter_map(address).collect()
}

/// An address as the user reads it out. The host's plugin code keeps no web
/// address for a relay.
fn address(address: &Address) -> Option<String> {
    match address {
        Address::Dial(place) => Some(place.to_string()),
        Address::Transport(name) => Some(name.as_str().to_owned()),
        Address::Web(..) => None,
    }
}

/// The events pane's line for the plugin `name` as it stands: its state,
/// where it is up, and why.
fn line(name: &PluginName, standing: &Standing) -> Option<String> {
    if let Standing::NotLoaded(unloaded) = standing {
        return Some(not_loaded(name.as_str(), &unloaded.to_string()));
    }
    let state = state(standing)?;
    let addresses = addresses(standing).join(", ");
    let at = if addresses.is_empty() { "" } else { " at " };
    let why = why(name, standing);
    Some(format!("transport {name}: {state}{at}{addresses}{why}"))
}

/// What follows the state: the host's sentence for what is wrong, if
/// anything is.
fn why(name: &PluginName, standing: &Standing) -> String {
    let why = match standing {
        Standing::Running(report) => report.why(name),
        Standing::Restarting(crash) => Some(crash.to_string()),
        Standing::NotLoaded(_) | Standing::Stopped => None,
    };
    why.map(|why| format!(": {why}")).unwrap_or_default()
}

/// A transport that is not loaded is a warning, worded as a command line
/// words it (#938, item 5).
fn not_loaded(name: &str, why: &str) -> String {
    format!("warning: transport {name} not loaded: {why}")
}

/// The log's own record of a transport that is not loaded, beside its event
/// line's.
fn warn(line: &str) {
    tracing::warn!("{line}");
}

/// What the events pane was told last, and when it may be told again. A
/// plugin may change its state as often as it likes; the pane keeps its
/// newest lines and the log has a cap, so changes that come fast are told
/// slowly, and always the newest.
#[derive(Default)]
pub(crate) struct Told {
    last: Option<String>,
    /// How far the changes told have used up the time ahead of them.
    used: Duration,
}

impl Told {
    /// `line`, when it is new and it is time to tell it at `now`.
    fn tell(&mut self, line: Option<String>, now: Duration) -> Option<String> {
        let new = line.filter(|line| self.last.as_ref() != Some(line))?;
        self.room(now).then(|| self.last.insert(new).clone())
    }

    /// Takes the time one line uses up, if it is time for one at `now`.
    fn room(&mut self, now: Duration) -> bool {
        let used = self.used.max(now) + TOLD_EVERY;
        let room = used <= now + TOLD_EVERY * TOLD_AT_ONCE;
        if room {
            self.used = used;
        }
        room
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use climon2_plugin_host::{
        Code, Crash, Facts, Fault, HostPort, NotLoaded, TransportAddress, Unloaded, Up, WebAddress,
    };
    use serde_json::json;
    use std::net::{Ipv4Addr, Ipv6Addr};

    fn name(text: &str) -> PluginName {
        PluginName::parse(text).unwrap()
    }

    fn dial(host: &str) -> Address {
        Address::Dial(HostPort::read(&json!({"host": host, "port": 7222})).unwrap())
    }

    fn tunnel() -> Address {
        Address::Transport(TransportAddress::read("abc123.euw").unwrap())
    }

    fn up(addresses: Vec<Address>, unusable: bool) -> Standing {
        Standing::Running(Report::Up(Up {
            addresses,
            unusable,
        }))
    }

    fn fault() -> Fault {
        Fault {
            code: Code::ProviderError,
            says: Some("service returned 503".to_owned()),
        }
    }

    /// TLK-12 (D43): each state has its word and its events line: the
    /// address when it is up, the host's sentence and the plugin's quoted
    /// words when something is wrong, and a warning when it is not loaded.
    #[test]
    fn tlk_12_each_change_is_worded_as_one_events_line() {
        let running = Standing::Running;
        let unloaded = Unloaded {
            why: NotLoaded::NOT_INSTALLED,
            says: None,
        };
        let fault_said = "its provider reported a fault; the plugin says \"service returned 503\"";
        for (standing, word, told) in [
            (
                running(Report::Starting),
                "starting",
                "transport foo: starting".to_owned(),
            ),
            (
                running(Report::SignInNeeded),
                "sign-in needed",
                "transport foo: sign-in needed".to_owned(),
            ),
            (
                running(Report::Retrying(None)),
                "retrying",
                "transport foo: retrying".to_owned(),
            ),
            (
                running(Report::Retrying(Some(fault()))),
                "retrying",
                format!("transport foo: retrying: {fault_said}"),
            ),
            (
                running(Report::Failed(fault())),
                "failed",
                format!("transport foo: failed: {fault_said}"),
            ),
            (
                up(vec![dial("relay.example"), tunnel()], false),
                "up",
                "transport foo: up at relay.example:7222, abc123.euw".to_owned(),
            ),
            (
                up(vec![], true),
                "up",
                "transport foo: up: it reported an address climon2 cannot use".to_owned(),
            ),
            (
                Standing::Restarting(Crash::Exited),
                "restarting",
                "transport foo: restarting: it exited unexpectedly".to_owned(),
            ),
            (
                Standing::NotLoaded(unloaded),
                "not loaded",
                "warning: transport foo not loaded: not installed".to_owned(),
            ),
        ] {
            assert_eq!(state(&standing), Some(word));
            assert_eq!(line(&name("foo"), &standing), Some(told));
        }
        assert_eq!(state(&Standing::Stopped), None);
        assert_eq!(line(&name("foo"), &Standing::Stopped), None);
    }

    /// A relay's plugin has no web address to give: one is never shown.
    #[test]
    fn a_web_address_is_no_way_to_a_relay() {
        let web = Address::Web(
            WebAddress::read("https://foo.example").unwrap(),
            Facts::default(),
        );
        assert_eq!(addresses(&up(vec![web, tunnel()], false)), ["abc123.euw"]);
        assert!(addresses(&Standing::Running(Report::Starting)).is_empty());
    }

    /// The plugin is given the port of the listener it can forward to on
    /// this machine, wherever that is among them, and the first otherwise.
    #[test]
    fn of_several_listeners_the_plugin_gets_one_on_this_machine() {
        let lan = SocketAddr::from((Ipv4Addr::new(192, 168, 1, 20), 1));
        let elsewhere = SocketAddr::from((Ipv4Addr::new(10, 0, 0, 2), 2));
        let loopback = SocketAddr::from((Ipv6Addr::LOCALHOST, 3));
        let every = SocketAddr::from((Ipv4Addr::UNSPECIFIED, 4));
        assert_eq!(port(&[lan]), 1);
        assert_eq!(port(&[lan, elsewhere]), 1);
        assert_eq!(port(&[lan, loopback, every]), 3);
        assert_eq!(port(&[lan, every, loopback]), 4);
    }

    /// A word that names no plugin starts nothing. It is shown escaped and
    /// cut, whatever the file holds, and the log has the warning.
    #[test]
    fn a_misnamed_transport_is_shown_as_inert_text_and_logged_as_a_warning() {
        let word = format!("\u{1b}[31m\u{202e}{}", "x".repeat(100));
        let mut transport = Transport::misnamed(&word);
        let shown = transport.shown().unwrap();
        let quoted = format!("\"\\u{{1b}}[31m\\u{{202e}}{}\"", "x".repeat(26));
        assert_eq!(shown.name, quoted);
        assert_eq!(shown.reached(), None);
        assert!(!shown.hub_end);
        let told = format!("warning: transport {quoted} not loaded: not a plugin name");
        let log = crate::tests::logged(|| {
            assert_eq!(transport.turn(Duration::ZERO), Some(told.clone()));
            assert_eq!(transport.turn(Duration::ZERO), None, "told once");
        });
        assert!(log.contains("WARN") && log.contains(&told), "{log}");
        transport.end(|| panic!("nothing to wait for"));
    }

    /// PRM-03: a relay without a plugin has no prompt, and an answer to one
    /// goes nowhere.
    #[test]
    fn prm_03_without_a_plugin_nothing_waits() {
        for mut transport in [Transport::None, Transport::misnamed("My Tunnel")] {
            assert!(transport.prompt().is_none());
            assert!(!transport.shown().is_some_and(|shown| shown.asks));
        }
    }

    /// A plugin that changes its state without rest is told of ten times,
    /// then once in five seconds, each time as it stands then. The last
    /// change is always told.
    #[test]
    fn changes_that_come_fast_are_told_slowly_and_end_with_the_newest() {
        let mut told = Told::default();
        let start = Duration::from_secs(3600);
        let text = |change: u32| Some(format!("change {change}"));
        for change in 0..TOLD_AT_ONCE {
            assert_eq!(told.tell(text(change), start), text(change));
            assert_eq!(told.tell(text(change), start), None, "told already");
            assert_eq!(told.tell(None, start), None);
        }
        let millisecond = Duration::from_millis(1);
        assert_eq!(told.tell(text(98), start), None);
        assert_eq!(told.tell(text(99), start + TOLD_EVERY - millisecond), None);
        assert_eq!(told.tell(text(99), start + TOLD_EVERY), text(99));
        assert_eq!(told.tell(text(100), start + TOLD_EVERY), None);
        let rested = start + TOLD_EVERY * 60;
        for change in 0..TOLD_AT_ONCE {
            assert_eq!(told.tell(text(change), rested), text(change));
        }
        assert_eq!(told.tell(text(98), rested), None);
    }
}
