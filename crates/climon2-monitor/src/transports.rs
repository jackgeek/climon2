//! The transport plugins one monitor runs for the hub end of its links
//! (spec #2370, Link role; ADR 0028; #2399). A relay's record may name a
//! plugin; that relay's link thread then asks here, at every pass, where
//! the relay can be dialled, and dials what it is given itself. A plugin
//! only supplies addresses: it is handed the relay's stored address and
//! its user's name for it, and nothing else of the relay.
//!
//! The plugins belong to one thread of their own, so nothing a plugin
//! does or fails to do holds up the monitor's thread or another relay's
//! link. A plugin is started when a link thread first asks for it, and
//! all are stopped when the monitor stops. Every deadline is the host
//! code's (`climon2-plugin-host`), on the links' clock.
//!
//! [`Transports`] is what a monitor's consumer gives it: the plugins
//! installed with climon2 and in the home, run as programs, or whatever a
//! [`Launch`] of a test's own starts in their place.
use crate::remote::LinkClock;
use climon2_core::{layout::HomeLayout, plugin::PluginName};
use climon2_plugin_host::{
    Event, HostPort, Launch, Places, Plugin, Programs, RelayNumber, Serving, Snapshot, Standing,
    State,
};
use std::{
    collections::BTreeMap,
    io,
    path::Path,
    sync::mpsc::{self, Receiver, RecvTimeoutError, Sender},
    thread::{self, JoinHandle},
    time::Duration,
};

/// How often the plugins' thread lets each plugin take its turn while one
/// of them runs: the host code's deadlines are noticed within it.
const TICK: Duration = Duration::from_millis(10);

/// The wait for a plugin's answer, as the links' clock hears it kept.
const RESOLVE_WAIT: &str = "resolve wait";

/// What starts the plugins' thread on the links' clock.
type Start = Box<dyn FnOnce(LinkClock, tracing::Dispatch) -> io::Result<Running> + Send>;

/// The transport plugins a monitor may run, which its consumer gives it.
/// None is started until a relay whose record names it is dialled.
pub struct Transports(Start);

impl Transports {
    /// The plugins of the climon2 installed in `version_folder`, used with
    /// `home`, each run as a program. The home's options files are read
    /// now, once, for every start of a plugin by this monitor.
    pub fn installed(version_folder: &Path, home: &HomeLayout) -> Self {
        let places = Places::new(version_folder, home);
        Self::launching(Programs::new(home), places, Snapshot::take(home))
    }

    /// The plugins found in `places`, each started by a copy of `launch`
    /// with what `options` holds for it: how a test runs plugins in
    /// memory.
    pub fn launching<L>(launch: L, places: Places, options: Snapshot) -> Self
    where
        L: Launch + Clone + Send + 'static,
        L::Pipes: Send,
    {
        Self(Box::new(move |clock, dispatch| {
            let (ask, asked) = mpsc::channel();
            let owner = Owner {
                launch,
                places,
                options,
                plugins: BTreeMap::new(),
                open: Vec::new(),
            };
            let run = move || {
                tracing::dispatcher::with_default(&dispatch, || owner.run(&asked, &*clock));
            };
            let thread = thread::Builder::new()
                .name("transport plugins".into())
                .spawn(run)?;
            Ok(Running {
                asking: Asking(ask),
                thread,
            })
        }))
    }

    /// Starts the thread the plugins belong to, on `clock`, logging to
    /// `dispatch`. It starts no plugin.
    pub(crate) fn start(
        self,
        clock: LinkClock,
        dispatch: tracing::Dispatch,
    ) -> io::Result<Running> {
        (self.0)(clock, dispatch)
    }
}

/// A monitor's plugins, once their thread runs.
pub(crate) struct Running {
    /// How the link threads ask them.
    pub(crate) asking: Asking,
    /// Their thread, which ends once every plugin has stopped.
    pub(crate) thread: JoinHandle<()>,
}

/// What a link thread asks its monitor's plugins. No call waits.
#[derive(Clone)]
pub(crate) struct Asking(Sender<Request>);

enum Request {
    Resolve(Question),
    Release(PluginName, RelayNumber),
    Stop,
}

/// One link thread's question to a plugin: where can this relay be
/// dialled?
struct Question {
    plugin: PluginName,
    /// The asking thread's own number for its relay.
    relay: RelayNumber,
    address: String,
    label: String,
    /// Whether the plugin has been sent it. One that is still starting
    /// is sent it once it has acknowledged `start`.
    put: bool,
    answer: Sender<Vec<HostPort>>,
}

#[cfg(test)]
impl Request {
    /// What a test is told was asked.
    fn said(&self) -> String {
        match self {
            Self::Resolve(question) => question.said(),
            Self::Release(plugin, relay) => format!("release {plugin} {relay}"),
            Self::Stop => "stop".to_owned(),
        }
    }
}

#[cfg(test)]
impl Question {
    fn said(&self) -> String {
        let (plugin, relay) = (&self.plugin, self.relay);
        format!("resolve {plugin} {relay} {} {}", self.address, self.label)
    }
}

impl Asking {
    /// Asks `plugin` where the relay its caller numbers `relay` can be
    /// dialled, giving it the relay's stored `address` and its user's
    /// `label` for it. What it receives is the candidates to dial, in the
    /// plugin's order: none when the plugin contributes nothing, and no
    /// answer at all once the monitor stops. The plugin holds the relay's
    /// path from now until [`Asking::release`].
    pub(crate) fn resolve(
        &self,
        plugin: &PluginName,
        relay: RelayNumber,
        address: &str,
        label: &str,
    ) -> Receiver<Vec<HostPort>> {
        let (answer, candidates) = mpsc::channel();
        let question = Question {
            plugin: plugin.clone(),
            relay,
            address: address.to_owned(),
            label: label.to_owned(),
            put: false,
            answer,
        };
        let _ = self.0.send(Request::Resolve(question));
        candidates
    }

    /// Tells `plugin` that the path of the relay its caller numbers
    /// `relay` is no longer needed. A question still open for it is given
    /// up.
    pub(crate) fn release(&self, plugin: &PluginName, relay: RelayNumber) {
        let _ = self.0.send(Request::Release(plugin.clone(), relay));
    }

    /// Stops every plugin, for good: the monitor stops.
    pub(crate) fn stop(&self) {
        let _ = self.0.send(Request::Stop);
    }

    /// Plugins that nothing runs: every question goes unanswered.
    #[cfg(test)]
    pub(crate) fn nowhere() -> Self {
        Self(mpsc::channel().0)
    }

    /// Plugins of a test's own: each question is answered as `answer`
    /// says of its plugin's name, or left open where it says nothing.
    /// What was asked of them is told to the receiver given, each as
    /// `resolve <plugin> <relay> <address> <label>` or
    /// `release <plugin> <relay>`.
    #[cfg(test)]
    pub(crate) fn answering(
        answer: impl Fn(&str) -> Option<Vec<HostPort>> + Send + 'static,
    ) -> (Self, Receiver<String>) {
        let ((ask, asked), (tell, told)) = (mpsc::channel(), mpsc::channel());
        thread::spawn(move || {
            let mut open = Vec::new();
            for request in asked {
                let Request::Resolve(question) = request else {
                    let _ = tell.send(request.said());
                    continue;
                };
                let (said, plugin) = (question.said(), question.plugin.clone());
                let _ = tell.send(said);
                let answers = answer(plugin.as_str()).map(|found| question.answer.send(found));
                open.extend(answers.is_none().then_some(question));
            }
        });
        (Self(ask), told)
    }
}

/// One monitor's plugins, one process for each name, and the questions
/// its link threads wait on.
struct Owner<L: Launch> {
    launch: L,
    places: Places,
    options: Snapshot,
    plugins: BTreeMap<PluginName, Plugin<L>>,
    open: Vec<Question>,
}

impl<L: Launch + Clone> Owner<L> {
    /// Serves the link threads until the monitor stops or is gone, then
    /// stops every plugin and waits for each to have ended. While no
    /// plugin runs it only waits to be asked.
    fn run(mut self, asked: &Receiver<Request>, clock: &dyn crate::Clock) {
        let base = clock.now();
        let mut stopped = false;
        while !(stopped && self.idle()) {
            let request = self.next(asked);
            let now = clock.now();
            let time = now.saturating_duration_since(base);
            stopped = self.took(request, stopped, time);
            self.turn(time);
            if !self.open.is_empty() {
                clock.kept(RESOLVE_WAIT, now);
            }
        }
    }

    /// What a link thread asks next: waited for without end while no
    /// plugin needs a turn, and for one tick otherwise. Link threads that
    /// are gone ask nothing, which also takes one tick.
    fn next(&self, asked: &Receiver<Request>) -> Option<Request> {
        if self.idle() {
            return asked.recv().ok().or(Some(Request::Stop));
        }
        match asked.recv_timeout(TICK) {
            Ok(request) => Some(request),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => {
                crate::System.pause(TICK);
                Some(Request::Stop)
            }
        }
    }

    /// Does what `request` asks, at `now`. A stop, the first of them,
    /// stops every plugin, and nothing asked after it is done: whether
    /// the monitor has stopped.
    fn took(&mut self, request: Option<Request>, stopped: bool, now: Duration) -> bool {
        stopped || request.is_some_and(|request| self.asked(request, now))
    }

    /// Whether no plugin runs or is to run: nothing here needs a turn.
    fn idle(&self) -> bool {
        self.plugins.values().all(Plugin::finished)
    }

    /// Does what `request` asks: whether it was to stop.
    fn asked(&mut self, request: Request, now: Duration) -> bool {
        match request {
            Request::Resolve(question) => {
                self.started(&question.plugin, now);
                self.open.push(question);
            }
            Request::Release(plugin, relay) => self.release(&plugin, relay),
            Request::Stop => {
                self.stop(now);
                return true;
            }
        }
        false
    }

    /// Starts the plugin `name` if this monitor has not started it yet.
    /// One that fails a check before its start is not loaded, which the
    /// log says.
    fn started(&mut self, name: &PluginName, now: Duration) {
        if self.plugins.contains_key(name) {
            return;
        }
        let launch = self.launch.clone();
        let (places, options) = (&self.places, &self.options);
        let mut plugin = Plugin::start(launch, places, options, name.clone(), Serving::Hub, now);
        // No monitor shows a plugin's prompt yet.
        plugin.cannot_prompt();
        stands(name, &Standing::Stopped, &plugin.standing());
        self.plugins.insert(name.clone(), plugin);
    }

    /// The relay's path is over: its open question is given up, and a
    /// plugin that runs is told.
    fn release(&mut self, plugin: &PluginName, relay: RelayNumber) {
        self.open
            .retain(|question| (&question.plugin, question.relay) != (plugin, relay));
        let talking = self.plugins.get_mut(plugin).and_then(Plugin::host);
        if let Some(mut talking) = talking {
            talking.release(relay);
        }
    }

    /// Each plugin takes its turn at the time `now`: what it resolved
    /// answers the question that waited for it, and each question not yet
    /// put is put to its plugin, or answered with nothing.
    fn turn(&mut self, now: Duration) {
        for (name, plugin) in &mut self.plugins {
            let stood = plugin.standing();
            for event in plugin.turn(now) {
                heard(name, event, &mut self.open);
            }
            stands(name, &stood, &plugin.standing());
        }
        let plugins = &mut self.plugins;
        self.open.retain_mut(|question| {
            question.put || {
                let plugin = plugins.get_mut(&question.plugin);
                put(question, plugin, now)
            }
        });
    }

    /// Stops every plugin at the time `now`; nothing waits for an answer
    /// any more.
    fn stop(&mut self, now: Duration) {
        self.open.clear();
        for plugin in self.plugins.values_mut() {
            plugin.stop(now);
        }
    }
}

/// Puts `question` to `plugin` at the time `now` if it can be asked yet:
/// whether the question still waits, to be put or to be answered. A
/// plugin that is not loaded, has crashed or cannot be asked contributes
/// nothing, which answers the question now.
fn put<L: Launch>(question: &mut Question, plugin: Option<&mut Plugin<L>>, now: Duration) -> bool {
    let Some(mut talking) = plugin.and_then(Plugin::host) else {
        return nothing(question);
    };
    if matches!(talking.state(), State::Greeting | State::Unacknowledged) {
        return true;
    }
    // The host's code refuses a plugin that cannot be asked.
    let (address, label) = (&question.address, &question.label);
    question.put = talking.resolve(now, question.relay, address, label);
    question.put || nothing(question)
}

/// Answers `question` with no candidates: it waits no more.
fn nothing(question: &Question) -> bool {
    let _ = question.answer.send(Vec::new());
    false
}

/// What the plugin `name` said in its turn: its answer about a relay goes
/// to the question in `open` that waited for it, and what it wrote for
/// the log goes there.
fn heard(name: &PluginName, event: Event, open: &mut Vec<Question>) {
    match event {
        Event::Resolved { relay, answer } => {
            let waited = |question: &Question| (&question.plugin, question.relay) == (name, relay);
            let Some(index) = open.iter().position(waited) else {
                return;
            };
            if let Err(why) = &answer {
                tracing::debug!(plugin = %name, ?why, "transport plugin gave no candidates");
            }
            let candidates = answer.map(|found| found.addresses).unwrap_or_default();
            let _ = open.remove(index).answer.send(candidates);
        }
        Event::Diagnostic(line) => tracing::debug!(plugin = %name, line, "transport plugin"),
        _ => {}
    }
}

/// Says in the log that the plugin `name`, which `stood` otherwise, now
/// is not loaded, or has crashed and is to be started again, with the
/// host's sentence for the reason.
fn stands(name: &PluginName, stood: &Standing, now: &Standing) {
    if stood == now {
        return;
    }
    match now {
        Standing::NotLoaded(why) => {
            tracing::warn!(plugin = %name, %why, "transport plugin not loaded");
        }
        Standing::Restarting(why) => {
            tracing::warn!(plugin = %name, %why, "transport plugin crashed");
        }
        _ => {}
    }
}
