//! One named plugin as its host keeps it (#905, item 24; #654, item 23):
//! checked and started, restarted after a crash with a growing delay, and
//! stopped. Every start, the first and each restart, makes the check
//! before a start afresh and uses the options its host read when the host
//! itself started. Nothing here reads a clock or waits: the host's loop
//! calls [`Plugin::turn`] with the time it read.
use crate::{
    AtHello, Event, Files, Host, MOST_DIAGNOSTICS, NotLoaded, Options, Pipes, Places, Prompt,
    PromptNumber, RelayNumber, Reply, Report, Role, Serving, Snapshot, Started, State, Unloaded,
    Violation, sentence,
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

/// How often a plugin with a process takes its turn. Nothing wakes its
/// host when the process writes or exits, so its host looks, and notices
/// each of its deadlines within this.
pub const TURN_EVERY: Duration = Duration::from_millis(10);

/// Starts a plugin's process. The host's plugin code starts none itself,
/// so a test hands it pipes in memory.
pub trait Launch {
    type Pipes: Pipes;

    /// Starts the plugin whose checked files are `files`, giving its
    /// standard streams. Each call is a new process. `files` holds the
    /// paths the check resolved and examined, and the program is started
    /// by that path and no other.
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
            Self::Exited => formatter.write_str(sentence::EXITED),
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
    NotLoaded(Unloaded),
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
    NotLoaded(Unloaded),
    Stopped,
}

/// The restart delay: 1 second, then twice the last up to 60.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Backoff {
    next: Duration,
}

impl Backoff {
    /// The delay after a crash of a plugin. One that was `steady`, up for
    /// [`STEADY_AFTER`], begins again at the first delay.
    fn after(&mut self, steady: bool) -> Duration {
        if steady {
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
    /// How many bytes of its standard error its next process may have
    /// kept: what its processes left since one of them was last steady.
    diagnostics: usize,
}

/// The process a plugin has now, as a surface may use it: everything a
/// [`Host`] does but end the process, which only its [`Plugin`] does, so
/// that the plugin always knows of it.
pub struct Talking<'a, P: Pipes>(&'a mut Host<P>);

impl<P: Pipes> Talking<'_, P> {
    /// As [`Host::state`].
    pub fn state(&self) -> &State {
        self.0.state()
    }

    /// As [`Host::offers`].
    pub fn offers(&self, role: Role) -> bool {
        self.0.offers(role)
    }

    /// As [`Host::prompt`].
    pub fn prompt(&self) -> Option<&Prompt> {
        self.0.prompt()
    }

    /// As [`Host::answer`].
    #[must_use]
    pub fn answer(&mut self, to: PromptNumber, reply: Reply) -> bool {
        self.0.answer(to, reply)
    }

    /// As [`Host::resolve`].
    #[must_use]
    pub fn resolve(
        &mut self,
        now: Duration,
        relay: RelayNumber,
        address: &str,
        label: &str,
    ) -> bool {
        self.0.resolve(now, relay, address, label)
    }

    /// As [`Host::release`].
    pub fn release(&mut self, relay: RelayNumber) {
        self.0.release(relay);
    }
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
            diagnostics: MOST_DIAGNOSTICS,
        };
        plugin.begin(now);
        plugin
    }

    /// The process the host talks to now, to ask it something. There is
    /// none while a restart waits, or once the plugin is not loaded or
    /// stopped. Only [`Plugin::stop`] and [`Plugin::kill`] end it.
    pub fn host(&mut self) -> Option<Talking<'_, L::Pipes>> {
        let talking = self.course == Course::Started;
        self.host.as_mut().filter(|_| talking).map(Talking)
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

    /// Kills the plugin and everything it started, at once, for good. The
    /// events that ends come from the next [`Plugin::turn`].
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

    /// Whether nothing of the plugin runs, nothing will, and a turn has
    /// given every event its end owed: until then the host's loop keeps
    /// calling [`Plugin::turn`].
    pub fn finished(&self) -> bool {
        let over = matches!(self.course, Course::NotLoaded(_) | Course::Stopped);
        over && self.host.as_ref().is_none_or(Host::finished)
    }

    /// When the plugin next needs a turn, on the clock `now` was read
    /// from: [`TURN_EVERY`] from now while it has a process, stopping ones
    /// included, the moment of its restart while one waits, and never once
    /// it is [`Plugin::finished`]. An owner's loop waits until the soonest
    /// of its plugins' and may turn sooner; a time already past is due now.
    /// What the owner itself does to the plugin meanwhile can change it.
    pub fn next_turn(&self, now: Duration) -> Option<Duration> {
        match self.course {
            Course::Waiting(until) => Some(until),
            _ if self.finished() => None,
            _ => Some(now + TURN_EVERY),
        }
    }

    /// Makes the check before a start and starts the plugin's process.
    fn begin(&mut self, now: Duration) {
        self.course = match self.launched(now) {
            Ok(mut host) => {
                host.allow_diagnostics(self.diagnostics);
                self.host = Some(host);
                self.muted();
                Course::Started
            }
            Err(why) => Course::NotLoaded(Unloaded { why, says: None }),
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
            Some(Ended::Crashed(crashed)) => self.crashed(&crashed, now),
            Some(Ended::Refused(refusal)) => self.course = Course::NotLoaded(refusal),
            Some(Ended::Stopped) => self.course = Course::Stopped,
            None => {}
        }
    }

    /// Sets the delay before the restart. A clock that stepped back
    /// since the good start reads as no time up at all.
    fn crashed(&mut self, crashed: &Crashed, now: Duration) {
        let steady = now.saturating_sub(crashed.loaded_at) >= STEADY_AFTER;
        let delay = self.backoff.after(steady);
        self.diagnostics = if steady {
            MOST_DIAGNOSTICS
        } else {
            crashed.diagnostics
        };
        self.crashed = Some(crashed.crash);
        self.course = Course::Waiting(now + delay);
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
#[derive(Debug, Eq, PartialEq)]
enum Ended {
    /// After its good start.
    Crashed(Crashed),
    /// Before it: at a first start or at a restart alike.
    Refused(Unloaded),
    /// Its host stopped or killed it.
    Stopped,
}

/// A crash after a good start.
#[derive(Debug, Eq, PartialEq)]
struct Crashed {
    crash: Crash,
    /// When the process acknowledged `start`.
    loaded_at: Duration,
    /// How many more bytes of standard error it might have had kept.
    diagnostics: usize,
}

impl Ended {
    fn of<P: Pipes>(host: &Host<P>) -> Option<Self> {
        if *host.state() == State::Stopped {
            return Some(Self::Stopped);
        }
        match host.loaded_at() {
            Some(loaded_at) => Some(Self::Crashed(Crashed {
                crash: crashed(host.state())?,
                loaded_at,
                diagnostics: host.diagnostics_left(),
            })),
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
fn unloaded(state: &State) -> Option<Unloaded> {
    match state {
        State::NotLoaded(refusal) => Some(refusal.clone()),
        State::Broken(violation) => Some(Unloaded {
            why: NotLoaded::BrokeContract(*violation),
            says: None,
        }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Metadata, Read};
    use climon2_core::layout::HomeLayout;

    /// A process that takes what it is written and says nothing.
    struct Quiet;

    impl Pipes for Quiet {
        fn write(&mut self, _: &[u8]) -> io::Result<()> {
            Ok(())
        }

        fn read(&mut self) -> Read {
            Read::Nothing
        }

        fn kill(&mut self) {}

        fn close(&mut self) {}

        fn diagnostics(&mut self) -> Read {
            Read::Nothing
        }
    }

    struct Launcher;

    impl Launch for Launcher {
        type Pipes = Quiet;

        fn launch(&mut self, _: &Files) -> io::Result<Quiet> {
            Ok(Quiet)
        }
    }

    /// Nothing outside this module can stop a plugin's process but
    /// through the plugin. Should a process be stopped in any other way,
    /// the plugin is stopped too: it does not go on reading as running.
    #[test]
    fn a_process_stopped_behind_its_plugin_leaves_the_plugin_stopped() {
        let folder = tempfile::tempdir().unwrap();
        let name = PluginName::parse("foo").unwrap();
        let started = Started {
            name: name.clone(),
            serving: Serving::Hub,
            metadata: Metadata::default(),
            options: Options::default(),
        };
        let mut plugin = Plugin {
            launch: Launcher,
            places: Places::new(folder.path(), &HomeLayout::at(folder.path()).unwrap()),
            name,
            serving: Serving::Hub,
            options: Ok(Options::default()),
            host: Some(Host::open(Quiet, started, Duration::ZERO)),
            course: Course::Started,
            crashed: None,
            backoff: Backoff { next: FIRST_DELAY },
            cannot_prompt: false,
            diagnostics: MOST_DIAGNOSTICS,
        };
        assert_eq!(plugin.standing(), Standing::Running(Report::Starting));
        plugin.host.as_mut().unwrap().kill();
        assert!(plugin.turn(Duration::ZERO).is_empty());
        assert_eq!(plugin.standing(), Standing::Stopped);
        assert!(plugin.finished());
        assert!(plugin.host().is_none());
    }
}
