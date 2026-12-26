//! The Host layer's harness: the host's plugin code talking to a plugin
//! stand-in over pipes in memory, on a clock only the test moves. No
//! process is started and no real time is read.
use super::{metadata, name};
use crate::support::stand_in::{Memory, StandIn};
use climon2_plugin_host::{
    Event, Host, Options, RelayNumber, Report, Role, Serving, Started, State,
};
use serde_json::Value;
use std::{cell::RefCell, rc::Rc, time::Duration};

/// Both roles and both ends, as a metadata file declares them.
pub const EVERYTHING: &str = "web = true\nlink = [\"hub\", \"relay\"]";

/// A plugin that has acknowledged `start` and said nothing since.
pub const LOADED: State = State::Loaded(Report::Starting);

/// The port the harness names in `start` where the test names none.
pub const PORT: u16 = 49_152;

/// The address every relay the harness asks about is stored under.
pub const STORED: &str = "relay.example:7443";

pub struct Harness {
    pub host: Host<Memory>,
    pub plugin: Rc<RefCell<StandIn>>,
    /// The test's clock.
    pub now: Duration,
}

impl Harness {
    /// The host starts `plugin` as `foo` for `role`, with a metadata file
    /// that says `file` and no options, and sends its first message.
    pub fn start(plugin: StandIn, role: Role, file: &str) -> Self {
        let serving = match role {
            Role::Web => Serving::Web { port: PORT },
            Role::Hub => Serving::Hub,
            Role::Relay => Serving::Relay { port: PORT },
        };
        Self::serving(plugin, serving, file, Options::default())
    }

    /// The same for a port and options of the test's own.
    pub fn serving(plugin: StandIn, serving: Serving, file: &str, options: Options) -> Self {
        // No moment is special: the clock does not begin at zero.
        let now = Duration::from_millis(86_400_123);
        let plugin = Rc::new(RefCell::new(plugin));
        let started = Started {
            name: name("foo"),
            serving,
            metadata: metadata(file),
            options,
        };
        let host = Host::open(Memory(plugin.clone()), started, now);
        Self { host, plugin, now }
    }

    /// An exact plugin that the host has loaded for the web role: it has
    /// replied to `hello` and acknowledged `start`.
    pub fn loaded(plugin: StandIn) -> Self {
        Self::loaded_for(plugin, Role::Web)
    }

    pub fn loaded_for(plugin: StandIn, role: Role) -> Self {
        let mut harness = Self::start(plugin, role, EVERYTHING);
        harness.greet();
        harness.turn();
        assert_eq!(harness.host.state(), &LOADED);
        harness
    }

    /// The host takes the turn in which it reads the reply to `hello`.
    pub fn greet(&mut self) {
        self.turn();
        assert_eq!(self.host.state(), &State::Unacknowledged);
    }

    /// The plugin sends a `state` notice with `params`, and the host takes
    /// a turn.
    pub fn states(&mut self, params: &Value) -> Vec<Event> {
        self.plugin.borrow_mut().notify("state", params);
        self.turn()
    }

    /// What the plugin last said of its transport.
    pub fn report(&self) -> &Report {
        match self.host.state() {
            State::Loaded(report) => report,
            other => panic!("the plugin is {other:?}"),
        }
    }

    /// The host asks its plugin where `relay` can be dialled, the one
    /// thing a host asks a loaded plugin: whether an answer will come.
    pub fn asks(&mut self, relay: RelayNumber) -> bool {
        self.host.resolve(self.now, relay, STORED, "office")
    }

    /// The last line the host wrote, as JSON.
    pub fn last_heard(&self) -> Value {
        serde_json::from_str(self.heard().last().unwrap()).unwrap()
    }

    /// The host takes one turn at the clock's time.
    pub fn turn(&mut self) -> Vec<Event> {
        self.host.turn(self.now)
    }

    /// Moves the clock on by `time`, then the host takes a turn.
    pub fn pass(&mut self, time: Duration) -> Vec<Event> {
        self.now += time;
        self.turn()
    }

    /// The plugin writes `bytes`, and the host takes a turn.
    pub fn says(&mut self, bytes: &[u8]) -> Vec<Event> {
        self.plugin.borrow_mut().say(bytes);
        self.turn()
    }

    /// The host's sentence for a plugin it did not load.
    pub fn not_loaded(&self) -> String {
        match self.host.state() {
            State::NotLoaded(refusal) => refusal.to_string(),
            other => panic!("the plugin is {other:?}"),
        }
    }

    /// Every line the host has written, whole.
    pub fn heard(&self) -> Vec<String> {
        self.plugin.borrow().heard.clone()
    }

    pub fn killed(&self) -> bool {
        self.plugin.borrow().killed
    }
}

impl Harness {
    /// Whether the process the plugin started is still running.
    pub fn child(&self) -> bool {
        self.plugin.borrow().child
    }

    /// Moves the clock on by `time` with no turn taken.
    pub fn later(&mut self, time: Duration) -> Duration {
        self.now += time;
        self.now
    }
}
