//! One named plugin as its host keeps it (#905, item 24; #654, item 23):
//! checked and started, restarted after a crash with a growing delay, and
//! stopped. Every start, the first and each restart, makes the check
//! before a start afresh and uses the options its host read when the host
//! itself started. Nothing here reads a clock or waits: the host's loop
//! calls [`Plugin::turn`] with the time it read.
use crate::{
    AtHello, Event, Files, HelloRefusal, Host, NotLoaded, Options, Pipes, Places, Report, Serving,
    Snapshot, Started, State, Violation,
};
use climon2_core::plugin::PluginName;
use std::{fmt, io, time::Duration};

/// The delay before the first restart (#905, item 24).
pub const FIRST_DELAY: Duration = Duration::from_secs(1);

/// The longest delay before a restart: each is twice the last, up to this.
pub const LONGEST_DELAY: Duration = Duration::from_secs(60);

/// How long after its good start a plugin must stay up for the delay to
/// begin again at [`FIRST_DELAY`].
pub const STEADY_AFTER: Duration = Duration::from_secs(60);

/// Starts a plugin's process. The host's plugin code starts none itself,
/// so a test hands it pipes in memory.
pub trait Launch {
    type Pipes: Pipes;

    /// Starts the plugin whose checked files are `files`, giving its
    /// standard streams. Each call is a new process.
    fn launch(&mut self, files: &Files) -> io::Result<Self::Pipes>;
}

/// Why a plugin that had a good start is being restarted.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Crash {
    /// It closed its output, as a process that exited has.
    Exited,
    /// It broke the contract, and the host killed it.
    Broke(Violation),
}

impl fmt::Display for Crash {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Exited => AtHello::Exited.fmt(formatter),
            Self::Broke(violation) => violation.fmt(formatter),
        }
    }
}

/// How a plugin stands with its host: what every surface shows of it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Standing {
    /// Started. Until it says more of its transport it is
    /// [`Report::Starting`], from its first start's first message.
    Running(Report),
    /// `Not loaded`, a warning: it is not started again by itself.
    NotLoaded(HelloRefusal),
    /// `Restarting`: it crashed after a good start. It reads so through
    /// the delay and until the new process has acknowledged `start`.
    Restarting(Crash),
    /// Its host stopped it. It shows no state.
    Stopped,
}

/// What the host does next with the plugin.
#[derive(Clone, Debug, Eq, PartialEq)]
enum Course {
    /// It has a process the host talks to.
    Started,
    /// It crashed, and is started again at this time.
    Waiting(Duration),
    NotLoaded(HelloRefusal),
    Stopped,
}

/// The restart delay: 1 second, then twice the last up to 60.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Backoff {
    next: Duration,
}

impl Backoff {
    /// The delay after a crash of a plugin that was up for `up`.
    fn after(&mut self, up: Duration) -> Duration {
        if up >= STEADY_AFTER {
            self.next = FIRST_DELAY;
        }
        let delay = self.next;
        self.next = (delay * 2).min(LONGEST_DELAY);
        delay
    }
}

pub struct Plugin<L: Launch> {
    launch: L,
    places: Places,
    name: PluginName,
    serving: Serving,
    /// What the host's snapshot holds for this plugin: the same at every
    /// start.
    options: Result<Options, NotLoaded>,
    /// Its last process, if it ever had one.
    host: Option<Host<L::Pipes>>,
    course: Course,
    /// Its last crash, shown until a new process is loaded.
    crashed: Option<Crash>,
    backoff: Backoff,
    /// Whether its host has nowhere to show a prompt.
    cannot_prompt: bool,
}

impl<L: Launch> Plugin<L> {
    /// Checks the plugin `name` and starts it for `serving` at the time
    /// `now`, with what `snapshot` holds for it. A plugin that fails a
    /// check is not started, and is [`Standing::NotLoaded`].
    pub fn start(
        launch: L,
        places: &Places,
        snapshot: &Snapshot,
        name: PluginName,
        serving: Serving,
        now: Duration,
    ) -> Self {
        let mut plugin = Self {
            launch,
            places: places.clone(),
            options: snapshot.of(&name),
            name,
            serving,
            host: None,
            course: Course::Started,
            crashed: None,
            backoff: Backoff { next: FIRST_DELAY },
            cannot_prompt: false,
        };
        plugin.begin(now);
        plugin
    }

    /// The process the host talks to now, to ask it something. There is
    /// none while a restart waits, or once the plugin is not loaded or
    /// stopped.
    pub fn host(&mut self) -> Option<&mut Host<L::Pipes>> {
        let talking = self.course == Course::Started;
        self.host.as_mut().filter(|_| talking)
    }

    pub fn standing(&self) -> Standing {
        match &self.course {
            Course::Started => self.running(),
            Course::Waiting(_) => self.restarting(),
            Course::NotLoaded(refusal) => Standing::NotLoaded(refusal.clone()),
            Course::Stopped => Standing::Stopped,
        }
    }

    /// A started plugin shows what it last reported. Before a restarted
    /// one has acknowledged `start` it is still restarting.
    fn running(&self) -> Standing {
        match self.host.as_ref().map(Host::state) {
            Some(State::Loaded(report)) => Standing::Running(report.clone()),
            _ => self.restarting(),
        }
    }

    fn restarting(&self) -> Standing {
        let starting = Standing::Running(Report::Starting);
        self.crashed.map_or(starting, Standing::Restarting)
    }

    /// Lets the plugin's process take its turn at the time `now`, then
    /// acts on how that left it and on the time: a crash sets the delay,
    /// and the delay's end starts the plugin again.
    pub fn turn(&mut self, now: Duration) -> Vec<Event> {
        let Some(host) = &mut self.host else {
            return Vec::new();
        };
        let events = host.turn(now);
        let ended = Ended::of(host);
        match self.course {
            Course::Started => self.watch(ended, now),
            Course::Waiting(until) if now >= until => self.begin(now),
            _ => {}
        }
        events
    }

    /// Stops the plugin for good at the time `now`, as [`Host::stop`]
    /// does. A restart that waits is given up.
    pub fn stop(&mut self, now: Duration) {
        self.course = Course::Stopped;
        if let Some(host) = &mut self.host {
            host.stop(now);
        }
    }

    /// Kills the plugin and everything it started, at once, for good.
    pub fn kill(&mut self) {
        self.course = Course::Stopped;
        if let Some(host) = &mut self.host {
            host.kill();
        }
    }

    /// This host has nowhere to show a prompt, as [`Host::cannot_prompt`]
    /// says, for the process it talks to now and for each one a restart
    /// starts.
    pub fn cannot_prompt(&mut self) {
        self.cannot_prompt = true;
        if let Some(host) = &mut self.host {
            host.cannot_prompt();
        }
    }

    /// Whether nothing of the plugin runs and nothing will: until then
    /// the host's loop keeps calling [`Plugin::turn`].
    pub fn finished(&self) -> bool {
        let over = matches!(self.course, Course::NotLoaded(_) | Course::Stopped);
        over && self.host.as_ref().is_none_or(Host::finished)
    }

    /// Makes the check before a start and starts the plugin's process.
    fn begin(&mut self, now: Duration) {
        self.course = match self.launched(now) {
            Ok(host) => {
                self.host = Some(host);
                self.muted();
                Course::Started
            }
            Err(why) => Course::NotLoaded(HelloRefusal { why, says: None }),
        };
    }

    /// A new process is told what its host was: that it cannot prompt.
    fn muted(&mut self) {
        if self.cannot_prompt {
            self.cannot_prompt();
        }
    }

    /// The checks in their order: the files, then the options. A plugin
    /// whose process cannot be started reads as one that exited before it
    /// answered, or as one this platform has no start for.
    fn launched(&mut self, now: Duration) -> Result<Host<L::Pipes>, NotLoaded> {
        let (files, metadata) = self.places.checked(&self.name, self.serving.role())?;
        let options = self.options.clone()?;
        let pipes = self.launch.launch(&files);
        let pipes = pipes.map_err(|error| unstarted(&error))?;
        let started = Started {
            name: self.name.clone(),
            serving: self.serving,
            metadata,
            options,
        };
        Ok(Host::open(pipes, started, now))
    }

    /// Acts on how the turn left the plugin's process. Only a plugin
    /// that had its good start is started again, after a delay counted
    /// from now.
    fn watch(&mut self, ended: Option<Ended>, now: Duration) {
        match ended {
            Some(Ended::Crashed { crash, loaded_at }) => {
                let delay = self.backoff.after(now - loaded_at);
                self.crashed = Some(crash);
                self.course = Course::Waiting(now + delay);
            }
            Some(Ended::Refused(refusal)) => self.course = Course::NotLoaded(refusal),
            None => {}
        }
    }
}

/// Why a plugin whose start failed with `error` is not loaded.
fn unstarted(error: &io::Error) -> NotLoaded {
    if error.kind() == io::ErrorKind::Unsupported {
        NotLoaded::NoStart
    } else {
        AtHello::Exited.into()
    }
}

/// How a process the host talked to came to its end.
enum Ended {
    /// After its good start, at this time.
    Crashed { crash: Crash, loaded_at: Duration },
    /// Before it: at a first start or at a restart alike.
    Refused(HelloRefusal),
}

impl Ended {
    fn of<P: Pipes>(host: &Host<P>) -> Option<Self> {
        match host.loaded_at() {
            Some(loaded_at) => {
                let crash = crashed(host.state())?;
                Some(Self::Crashed { crash, loaded_at })
            }
            None => unloaded(host.state()).map(Self::Refused),
        }
    }
}

/// The crash that left a loaded plugin in `state`, if one did.
fn crashed(state: &State) -> Option<Crash> {
    match state {
        State::Exited => Some(Crash::Exited),
        State::Broken(violation) => Some(Crash::Broke(*violation)),
        _ => None,
    }
}

/// Why a plugin that never acknowledged `start` and is in `state` is not
/// loaded, if it has ended.
fn unloaded(state: &State) -> Option<HelloRefusal> {
    match state {
        State::NotLoaded(refusal) => Some(refusal.clone()),
        State::Broken(violation) => Some(HelloRefusal {
            why: NotLoaded::BrokeContract(*violation),
            says: None,
        }),
        _ => None,
    }
}
