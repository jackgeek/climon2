//! The Host layer's harness for a plugin its host keeps running: the
//! check before each start over supplied file facts, a launcher that
//! hands out stand-ins in place of processes, and the test's clock.
use super::{
    Installed,
    harness::PORT,
    install, name,
    stand_in::{Memory, StandIn},
};
use climon2_plugin_host::{Event, Files, Launch, Plugin, Serving, Standing};
use std::{cell::RefCell, collections::VecDeque, io, rc::Rc, time::Duration};

#[derive(Default)]
struct Launches {
    /// The stand-ins the next starts get, in order. After them every
    /// start gets an exact one.
    next: VecDeque<StandIn>,
    started: Vec<Rc<RefCell<StandIn>>>,
    files: Vec<Files>,
    fails: Option<io::ErrorKind>,
}

/// Starts stand-ins in place of processes, and records each start.
#[derive(Clone, Default)]
pub struct Launcher(Rc<RefCell<Launches>>);

impl Launch for Launcher {
    type Pipes = Memory;

    fn launch(&mut self, files: &Files) -> io::Result<Memory> {
        let mut launches = self.0.borrow_mut();
        if let Some(kind) = launches.fails {
            return Err(kind.into());
        }
        let plugin = launches.next.pop_front().unwrap_or_else(StandIn::exact);
        let plugin = Rc::new(RefCell::new(plugin));
        launches.started.push(plugin.clone());
        launches.files.push(files.clone());
        Ok(Memory(plugin))
    }
}

impl Launcher {
    /// Makes every start from now fail in the operating system.
    pub fn fail(&self) {
        self.fail_as(io::ErrorKind::PermissionDenied);
    }

    /// Makes every start from now fail with an error of `kind`.
    pub fn fail_as(&self, kind: io::ErrorKind) {
        self.0.borrow_mut().fails = Some(kind);
    }
}

/// The plugin `foo`, installed in the home's `plugins` folder and kept by
/// a host.
pub struct Kept {
    pub installed: Installed,
    pub launcher: Launcher,
    pub plugin: Plugin<Launcher>,
    /// The test's clock.
    pub now: Duration,
}

impl Kept {
    /// A home where `foo` is installed with a metadata file that says
    /// `file`, and nothing started.
    pub fn home(file: &str) -> Installed {
        let installed = Installed::new();
        install(&installed.plugins(), "foo", file.as_bytes());
        installed
    }

    /// A host that starts now reads the home's options files and starts
    /// `foo` for the web role. Its starts get `plugins`, in order.
    pub fn start(installed: Installed, plugins: impl IntoIterator<Item = StandIn>) -> Self {
        Self::launched(installed, plugins, Launcher::default())
    }

    pub fn launched(
        installed: Installed,
        plugins: impl IntoIterator<Item = StandIn>,
        launcher: Launcher,
    ) -> Self {
        let serving = Serving::Web { port: PORT };
        Self::serving(installed, plugins, launcher, serving)
    }

    /// `foo` loaded at the hub end of a link.
    pub fn hub(plugins: impl IntoIterator<Item = StandIn>) -> Self {
        let mut kept = Self::hub_starting(plugins);
        kept.load();
        kept
    }

    /// `foo` started for the hub end of a link, and not yet loaded.
    pub fn hub_starting(plugins: impl IntoIterator<Item = StandIn>) -> Self {
        let home = Self::home(super::harness::EVERYTHING);
        Self::serving(home, plugins, Launcher::default(), Serving::Hub)
    }

    /// The host asks the process it talks to now where `relay` can be
    /// dialled: whether an answer will come.
    pub fn asks(&mut self, relay: u64) -> bool {
        let host = self.plugin.host();
        host.is_some_and(|mut host| host.resolve(self.now, relay, "desk.example:7420", "desk"))
    }

    fn serving(
        installed: Installed,
        plugins: impl IntoIterator<Item = StandIn>,
        launcher: Launcher,
        serving: Serving,
    ) -> Self {
        // No moment is special: the clock does not begin at zero.
        let now = Duration::from_millis(172_800_456);
        launcher.0.borrow_mut().next.extend(plugins);
        let plugin = Plugin::start(
            launcher.clone(),
            &installed.places,
            &installed.snapshot(),
            name("foo"),
            serving,
            now,
        );
        Self {
            installed,
            launcher,
            plugin,
            now,
        }
    }

    /// The same, taken through the first exchange: `foo` is loaded.
    pub fn loaded(file: &str, plugins: impl IntoIterator<Item = StandIn>) -> Self {
        let mut kept = Self::start(Self::home(file), plugins);
        kept.load();
        kept
    }

    /// The two turns in which an exact plugin's reply to `hello` and its
    /// acknowledgement of `start` are read.
    pub fn load(&mut self) {
        self.turn();
        self.turn();
    }

    pub fn turn(&mut self) -> Vec<Event> {
        self.plugin.turn(self.now)
    }

    /// Moves the clock on by `time`, then the host takes a turn.
    pub fn pass(&mut self, time: Duration) -> Vec<Event> {
        self.now += time;
        self.turn()
    }

    pub fn standing(&self) -> Standing {
        self.plugin.standing()
    }

    /// How many processes were started.
    pub fn starts(&self) -> usize {
        self.launcher.0.borrow().started.len()
    }

    /// The files each start was given.
    pub fn files(&self) -> Vec<Files> {
        self.launcher.0.borrow().files.clone()
    }

    /// The stand-in of the `nth` start, from 0.
    pub fn nth(&self, nth: usize) -> Rc<RefCell<StandIn>> {
        self.launcher.0.borrow().started[nth].clone()
    }

    /// The stand-in started last.
    pub fn last(&self) -> Rc<RefCell<StandIn>> {
        self.nth(self.starts() - 1)
    }

    /// The plugin's process exits with no warning, and the host takes the
    /// turn in which it sees that.
    pub fn crash(&mut self) -> Vec<Event> {
        self.last().borrow_mut().exit();
        self.turn()
    }
}
