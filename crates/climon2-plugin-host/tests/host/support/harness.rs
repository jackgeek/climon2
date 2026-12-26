//! The Host layer's harness: the host's plugin code talking to a plugin
//! stand-in over pipes in memory, on a clock only the test moves. No
//! process is started and no real time is read.
use super::{metadata, name};
use crate::support::stand_in::{Memory, StandIn};
use climon2_plugin_host::{Event, Host, Role, Started, State};
use std::{cell::RefCell, rc::Rc, time::Duration};

/// Both roles and both ends, as a metadata file declares them.
pub const EVERYTHING: &str = "web = true\nlink = [\"hub\", \"relay\"]";

pub struct Harness {
    pub host: Host<Memory>,
    pub plugin: Rc<RefCell<StandIn>>,
    /// The test's clock.
    pub now: Duration,
}

impl Harness {
    /// The host starts `plugin` as `foo` for `role`, with a metadata file
    /// that says `file`, and sends its first message.
    pub fn start(plugin: StandIn, role: Role, file: &str) -> Self {
        // No moment is special: the clock does not begin at zero.
        let now = Duration::from_millis(86_400_123);
        let plugin = Rc::new(RefCell::new(plugin));
        let started = Started {
            name: name("foo"),
            role,
            metadata: metadata(file),
        };
        let host = Host::open(Memory(plugin.clone()), started, now);
        Self { host, plugin, now }
    }

    /// An exact plugin that the host has loaded for the web role.
    pub fn loaded(plugin: StandIn) -> Self {
        let mut harness = Self::start(plugin, Role::Web, EVERYTHING);
        harness.turn();
        assert_eq!(harness.host.state(), &State::Loaded);
        harness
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
