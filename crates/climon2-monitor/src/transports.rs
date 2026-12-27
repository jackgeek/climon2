//! The transport plugins one monitor runs for the hub end of its links
//! (spec #2370, Link role; ADR 0028; #2399). A relay's record may name a
//! plugin; that relay's link thread then asks here, at every pass, where
//! the relay can be dialled, and dials what it is given itself. A plugin
//! only supplies addresses: it is handed the relay's stored address and
//! its user's name for it, and nothing else of the relay.
//!
//! The plugins belong to one thread of their own, so nothing a plugin
//! does or fails to do holds up the monitor's thread or another relay's
//! link. The monitor owns every process it starts and shares none (#2401):
//! a plugin is started when a link thread first asks for it, is restarted
//! by the host code when it crashes, and is stopped once no relay uses it
//! any more, or when the monitor stops. Another monitor of the home has
//! processes of its own. Every deadline is the host code's
//! (`climon2-plugin-host`), on the links' clock.
//!
//! A plugin's `ready` is left for each relay that uses the plugin
//! ([`Ready`]), and no more: whether it ends a wait is that relay's redial
//! rules' to say (#2400).
//!
//! What a plugin asks its user waits, with no deadline, where the monitor's
//! consumer finds it and answers it (#2406), if it said that it shows
//! prompts.
//!
//! [`Transports`] is what a monitor's consumer gives it: the plugins
//! installed with climon2 and in the home, run as programs, or whatever a
//! [`Launch`] of a test's own starts in their place.
use crate::{links::warned::Empty, remote::LinkClock};
use climon2_core::{layout::HomeLayout, plugin::PluginName};
use climon2_plugin_host::{
    Candidates, Event, HostPort, Launch, Places, Plugin, Programs, PromptNumber, RelayNumber,
    Reply, Serving, Snapshot, Standing, State, Unloaded, Unresolved,
};
use std::{
    collections::BTreeMap,
    io,
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, RecvError, RecvTimeoutError, Sender},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

mod standings;

pub(crate) use standings::{Standings, Stands, Stood};

/// The wait for a plugin's answer, as the links' clock hears it kept.
const RESOLVE_WAIT: &str = "resolve wait";

/// The wait for a plugin's next turn while no answer is waited for, as the
/// links' clock hears it kept: for a restart, or for a stop to end.
const PLUGIN_WAIT: &str = "plugin wait";

/// What starts the plugins' thread on the links' clock, its plugins able to
/// prompt or not.
type Start = Box<dyn FnOnce(LinkClock, tracing::Dispatch, bool) -> io::Result<Running> + Send>;

/// The transport plugins a monitor may run, which its consumer gives it.
/// None is started until a relay whose record names it is dialled.
pub struct Transports {
    start: Start,
    /// Where they are found.
    places: Places,
    /// Whether the consumer shows what a plugin asks.
    prompting: bool,
}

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
        let found = places.clone();
        let start: Start = Box::new(move |clock, dispatch, prompting| {
            let (ask, asked) = mpsc::channel();
            let standings = Standings::default();
            let owner = Owner {
                launch,
                places,
                options,
                plugins: BTreeMap::new(),
                open: Vec::new(),
                now: Duration::ZERO,
                standings: standings.clone(),
                prompting,
            };
            let run = move || {
                tracing::dispatcher::with_default(&dispatch, || owner.run(&asked, &*clock));
            };
            let thread = thread::Builder::new()
                .name("transport plugins".into())
                .spawn(run)?;
            Ok(Running {
                asking: Asking(ask),
                standings,
                thread,
            })
        });
        Self {
            start,
            places: found,
            prompting: false,
        }
    }

    /// For a consumer that shows its user what a plugin asks
    /// ([`crate::Monitor::prompt`]) and hands back their reply. Any other's
    /// plugins are told that a prompt can be shown nowhere.
    #[must_use]
    pub fn prompting(self) -> Self {
        Self {
            prompting: true,
            ..self
        }
    }

    /// Where the plugins are found.
    pub(crate) fn places(&self) -> &Places {
        &self.places
    }

    /// Whether the consumer shows what a plugin asks.
    pub(crate) fn prompts(&self) -> bool {
        self.prompting
    }

    /// Starts the thread the plugins belong to, on `clock`, logging to
    /// `dispatch`. It starts no plugin.
    pub(crate) fn start(
        self,
        clock: LinkClock,
        dispatch: tracing::Dispatch,
    ) -> io::Result<Running> {
        (self.start)(clock, dispatch, self.prompting)
    }
}

/// A monitor's plugins, once their thread runs.
pub(crate) struct Running {
    /// How the link threads ask them.
    pub(crate) asking: Asking,
    /// How they stand.
    pub(crate) standings: Standings,
    /// Their thread, which ends once every plugin has stopped.
    pub(crate) thread: JoinHandle<()>,
}

/// What a link thread asks its monitor's plugins. No call waits.
#[derive(Clone)]
pub(crate) struct Asking(Sender<Request>);

/// Whether a plugin has said `ready` since a link thread last took it: one
/// for each path a plugin holds, so no other plugin's reaches a relay. It
/// holds one word however often the plugin says it, and beside it the last
/// answer without a candidate that the plugin gave for the path (#2405).
#[derive(Clone, Debug, Default)]
pub(crate) struct Ready {
    said: Arc<AtomicBool>,
    empty: Arc<Mutex<Option<Empty>>>,
}

impl Ready {
    pub(crate) fn say(&self) {
        self.said.store(true, Ordering::Relaxed);
    }

    /// Whether it was said and not yet taken.
    pub(crate) fn said(&self) -> bool {
        self.said.load(Ordering::Relaxed)
    }

    /// Whether it was said since it was last taken.
    pub(crate) fn take(&self) -> bool {
        self.said.swap(false, Ordering::Relaxed)
    }

    /// The plugin itself answered the path's question with no candidate.
    fn answered(&self, empty: Empty) {
        *self.empty.lock().expect("no holder panics") = Some(empty);
    }

    /// How the plugin itself last answered with no candidate, once: nothing
    /// when it gave no answer of its own, as one that is not loaded.
    pub(crate) fn empty(&self) -> Option<Empty> {
        self.empty.lock().expect("no holder panics").take()
    }
}

enum Request {
    Resolve(Question),
    Release(PluginName, RelayNumber),
    /// The user's reply to a prompt.
    Answer(PromptNumber, Reply),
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
    /// Where the plugin's `ready` is left for the relay.
    ready: Ready,
    /// Whether the plugin has been sent it. One that is still starting
    /// is sent it once it has acknowledged `start`.
    put: bool,
    /// Whether a plugin that is not loaded gets the checks before a start
    /// afresh for it.
    recheck: bool,
    answer: Sender<Offered>,
}

/// What a plugin contributes to a pass: the candidates to dial, in its
/// order, or that it is not loaded.
pub(crate) type Offered = Result<Vec<HostPort>, NotLoaded>;

/// The plugin is not loaded, which [`Standings`] says by the time a link
/// thread hears this.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct NotLoaded;

/// Where a relay is asked about: its stored address, and whether a plugin
/// that is not loaded is to be looked at again first (#2403).
#[derive(Clone, Copy)]
pub(crate) struct Whereabouts<'a> {
    pub(crate) address: &'a str,
    pub(crate) recheck: bool,
}

#[cfg(test)]
impl Request {
    /// What a test is told was asked.
    fn said(&self) -> String {
        match self {
            Self::Resolve(question) => question.said(),
            Self::Release(plugin, relay) => format!("release {plugin} {relay}"),
            other => ["answer", "stop"][usize::from(matches!(other, Self::Stop))].to_owned(),
        }
    }
}

impl Question {
    /// The relay it asks about, as one that uses the plugin.
    fn user(&self) -> User {
        User {
            address: self.address.clone(),
            ready: self.ready.clone(),
        }
    }
}

#[cfg(test)]
impl Question {
    fn said(&self) -> String {
        let (plugin, relay) = (&self.plugin, self.relay);
        let again = ["", ", looked at again"][usize::from(self.recheck)];
        format!(
            "resolve {plugin} {relay} {} {}{again}",
            self.address, self.label
        )
    }
}

impl Asking {
    /// Asks `plugin` where the relay its caller numbers `relay` can be
    /// dialled, giving it the relay's stored address and its user's
    /// `label` for it. What it receives is the candidates to dial, in the
    /// plugin's order: none when the plugin contributes nothing, that it is
    /// [`NotLoaded`], and no answer at all once the monitor stops. A plugin
    /// not loaded is looked at again first when `whereabouts` says so:
    /// installed since, or its files mended, it is started (#2403). The
    /// relay uses the plugin, which holds its path, from now until
    /// [`Asking::release`]. Asking again gives up a question still open for
    /// it, and asking for another address begins another path. Meanwhile each
    /// `ready` of the plugin is said to `ready`.
    pub(crate) fn resolve(
        &self,
        plugin: &PluginName,
        relay: RelayNumber,
        whereabouts: Whereabouts<'_>,
        label: &str,
        ready: &Ready,
    ) -> Receiver<Offered> {
        let (answer, candidates) = mpsc::channel();
        let question = Question {
            plugin: plugin.clone(),
            relay,
            address: whereabouts.address.to_owned(),
            label: label.to_owned(),
            ready: ready.clone(),
            put: false,
            recheck: whereabouts.recheck,
            answer,
        };
        let _ = self.0.send(Request::Resolve(question));
        candidates
    }

    /// The relay its caller numbers `relay` no longer uses `plugin`, which
    /// is told that its path is no longer needed. A question still open for
    /// it is given up. A plugin that no relay uses is stopped.
    pub(crate) fn release(&self, plugin: &PluginName, relay: RelayNumber) {
        let _ = self.0.send(Request::Release(plugin.clone(), relay));
    }

    /// Hands the plugin whose prompt is `to` its user's `reply`. A reply to
    /// a prompt that is gone goes nowhere.
    pub(crate) fn answer(&self, to: PromptNumber, reply: Reply) {
        let _ = self.0.send(Request::Answer(to, reply));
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
    /// `resolve <plugin> <relay> <address> <label>`, with `, looked at again`
    /// for a plugin that is to be if it is not loaded, or
    /// `release <plugin> <relay>`.
    #[cfg(test)]
    pub(crate) fn answering(
        answer: impl Fn(&str) -> Option<Offered> + Send + 'static,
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

/// One plugin of a monitor, and the relays that use it.
struct Kept<L: Launch> {
    plugin: Plugin<L>,
    /// Each relay whose path the plugin holds, or is to hold, with the
    /// address it was last asked about. With none the plugin is stopped.
    users: BTreeMap<RelayNumber, User>,
    /// Why the log last said it is not loaded, until it is: a plugin looked
    /// at every minute is warned of once for each reason.
    warned: Option<Unloaded>,
}

/// A relay that uses a plugin.
struct User {
    address: String,
    ready: Ready,
}

impl<L: Launch> Kept<L> {
    /// The relay of `question` uses the plugin: whether it did not before.
    /// Its path begins anew when `afresh`, or when it had another address.
    fn used(&mut self, question: &Question, afresh: bool) -> bool {
        let before = self.users.insert(question.relay, question.user());
        let kept = |before: &User| before.address == question.address;
        if afresh || !before.as_ref().is_some_and(kept) {
            self.release(question.relay);
        }
        before.is_none()
    }

    /// The process the plugin has now, if it holds a path for `relay`,
    /// is told that it is no longer needed.
    fn release(&mut self, relay: RelayNumber) {
        if let Some(mut talking) = self.plugin.host() {
            talking.release(relay);
        }
    }

    /// Says in the log how the plugin `name`, which `stood` otherwise,
    /// stands now, if that is a warning it has not just had.
    fn stands(&mut self, name: &PluginName, stood: &Standing) {
        let now = self.plugin.standing();
        if *stood == now {
            return;
        }
        match now {
            Standing::NotLoaded(why) => self.unloaded(name, why),
            Standing::Restarting(why) => {
                self.warned = None;
                tracing::warn!(plugin = %name, %why, "transport plugin crashed");
            }
            _ => {}
        }
    }

    /// Says in the log that the plugin `name` is not loaded, for `why`,
    /// unless that was the last thing said of it.
    fn unloaded(&mut self, name: &PluginName, why: Unloaded) {
        if self.warned.as_ref() != Some(&why) {
            tracing::warn!(plugin = %name, %why, "transport plugin not loaded");
        }
        self.warned = Some(why);
    }

    /// Whether the plugin was stopped and nothing of it runs any more.
    fn gone(&self) -> bool {
        self.plugin.finished() && self.plugin.standing() == Standing::Stopped
    }
}

/// One monitor's plugins, one process for each name, and the questions
/// its link threads wait on. Each is used by a relay, or on its way out.
struct Owner<L: Launch> {
    launch: L,
    places: Places,
    options: Snapshot,
    plugins: BTreeMap<PluginName, Kept<L>>,
    open: Vec<Question>,
    /// The time of the turn in hand.
    now: Duration,
    /// Where each turn leaves how every plugin stands.
    standings: Standings,
    /// Whether a plugin's prompt can be shown.
    prompting: bool,
}

impl<L: Launch + Clone> Owner<L> {
    /// Serves the link threads until the monitor stops, or every one of
    /// them is gone, then stops every plugin and returns once each has
    /// ended.
    fn run(mut self, asked: &Receiver<Request>, clock: &dyn crate::Clock) {
        let base = clock.now();
        while let Ok(request) = next(asked, self.wait(clock)) {
            self.turn(clock, base, |owner| owner.asked(request));
        }
        self.turn(clock, base, Self::stop);
        while let Some(wait) = self.wait(clock) {
            crate::System.pause(wait);
            self.turn(clock, base, |_| ());
        }
    }

    /// One turn, at what `clock` reads now, `base` being its reading when
    /// the owner began: `act`, then every plugin's own. The clock hears
    /// what is still waited for.
    fn turn(&mut self, clock: &dyn crate::Clock, base: Instant, act: impl FnOnce(&mut Self)) {
        let now = clock.now();
        self.now = now.saturating_duration_since(base);
        let standings = self.standings.clone();
        standings.turn(|| {
            act(self);
            self.turned();
            self.stands()
        });
        self.put();
        self.kept(clock, now);
    }

    /// How each plugin that something needs stands, and what it asks.
    fn stands(&mut self) -> Stands {
        let plugins = self.plugins.iter_mut();
        let stood = plugins.filter_map(|(name, kept)| {
            let talking = kept.plugin.host();
            let prompt = talking.and_then(|talking| talking.prompt().cloned());
            let stood = Stood::of(name, &kept.plugin.standing(), prompt)?;
            Some((name.clone(), stood))
        });
        stood.collect()
    }

    /// How long until a plugin next needs a turn, as `clock` is waited on;
    /// none does while nothing of any runs or is to run.
    fn wait(&self, clock: &dyn crate::Clock) -> Option<Duration> {
        let plugins = self.plugins.values();
        let next = plugins.filter_map(|kept| kept.plugin.next_turn(self.now));
        let next = next.min()?;
        Some(clock.look(next.saturating_sub(self.now)))
    }

    /// Tells `clock` that what the plugins wait for had not come at its
    /// reading `now`.
    fn kept(&self, clock: &dyn crate::Clock, now: Instant) {
        if !self.open.is_empty() {
            clock.kept(RESOLVE_WAIT, now);
        } else if self.wait(clock).is_some() {
            clock.kept(PLUGIN_WAIT, now);
        }
    }

    /// Does what `request` asks, if there is one.
    fn asked(&mut self, request: Option<Request>) {
        match request {
            Some(Request::Resolve(question)) => self.resolve(question),
            Some(Request::Release(plugin, relay)) => self.release(&plugin, relay),
            Some(Request::Answer(to, reply)) => self.answer(to, reply),
            _ => {}
        }
    }

    /// The relay of `question` uses its plugin, which is started if this
    /// monitor does not run it. One that is not loaded gets the checks
    /// before a start afresh when another relay comes to want it, or when
    /// the question asks for that.
    fn resolve(&mut self, question: Question) {
        let relay = question.relay;
        let afresh = self.give_up(&question.plugin, relay);
        if let Some(kept) = self.plugins.get_mut(&question.plugin) {
            let new = kept.used(&question, afresh);
            if (new || question.recheck) && matches!(kept.plugin.standing(), Standing::NotLoaded(_))
            {
                kept.plugin.stop(self.now);
            }
        } else {
            let mut kept = Kept {
                plugin: self.started(&question.plugin),
                users: BTreeMap::from([(relay, question.user())]),
                warned: None,
            };
            kept.stands(&question.plugin, &Standing::Stopped);
            self.plugins.insert(question.plugin.clone(), kept);
        }
        self.open.push(question);
    }

    /// Starts the plugin `name`. One that fails a check before its start
    /// is not loaded.
    fn started(&self, name: &PluginName) -> Plugin<L> {
        let launch = self.launch.clone();
        let (places, options) = (&self.places, &self.options);
        let hub = Serving::Hub;
        let mut plugin = Plugin::start(launch, places, options, name.clone(), hub, self.now);
        if !self.prompting {
            plugin.cannot_prompt();
        }
        plugin
    }

    /// The plugin whose open prompt is `to` gets its user's `reply`.
    fn answer(&mut self, to: PromptNumber, reply: Reply) {
        let plugins = self.plugins.values_mut();
        let mut talking = plugins.filter_map(|kept| kept.plugin.host());
        let asks = talking.find(|talking| talking.prompt().is_some_and(|open| open.number() == to));
        let _ = asks.is_some_and(|mut talking| talking.answer(to, reply));
    }

    /// The question open for `relay` at `plugin` is given up: whether
    /// there was one.
    fn give_up(&mut self, plugin: &PluginName, relay: RelayNumber) -> bool {
        let before = self.open.len();
        self.open
            .retain(|question| (&question.plugin, question.relay) != (plugin, relay));
        self.open.len() < before
    }

    /// The relay no longer uses the plugin `name`, which is told, and is
    /// stopped if that was the last to use it.
    fn release(&mut self, name: &PluginName, relay: RelayNumber) {
        self.give_up(name, relay);
        let Some(kept) = self.plugins.get_mut(name) else {
            return;
        };
        kept.release(relay);
        kept.users.remove(&relay);
        if kept.users.is_empty() {
            kept.plugin.stop(self.now);
        }
    }

    /// Each plugin takes its turn: what it resolved answers the question
    /// that waited for it.
    fn turned(&mut self) {
        for (name, kept) in &mut self.plugins {
            let stood = kept.plugin.standing();
            for event in kept.plugin.turn(self.now) {
                heard(name, event, &kept.users, &mut self.open);
            }
            kept.stands(name, &stood);
        }
        self.settle();
    }

    /// Each question not yet put is put to its plugin, or answered at once
    /// when that contributes nothing. How the plugins stand was left for
    /// the monitor before, so a link thread's report that rests on it finds
    /// it there.
    fn put(&mut self) {
        let (plugins, now) = (&mut self.plugins, self.now);
        self.open.retain_mut(|question| {
            question.put || {
                let kept = plugins.get_mut(&question.plugin);
                put(question, kept.map(|kept| &mut kept.plugin), now)
            }
        });
    }

    /// Each stopped plugin that is gone is forgotten, or started again if
    /// a relay came to use it while it stopped: there is never more than
    /// one process of a name.
    fn settle(&mut self) {
        self.plugins
            .retain(|_, kept| !(kept.gone() && kept.users.is_empty()));
        let gone = self.plugins.iter().filter(|(_, kept)| kept.gone());
        let wanted: Vec<_> = gone.map(|(name, _)| name.clone()).collect();
        for name in wanted {
            let plugin = self.started(&name);
            if let Some(kept) = self.plugins.get_mut(&name) {
                kept.plugin = plugin;
                kept.stands(&name, &Standing::Stopped);
            }
        }
    }

    /// Stops every plugin, which no relay uses any more; nothing waits for
    /// an answer.
    fn stop(&mut self) {
        self.open.clear();
        for kept in self.plugins.values_mut() {
            kept.users.clear();
            kept.plugin.stop(self.now);
        }
    }
}

/// What a link thread asks next, waited for as long as `wait` says and
/// without end when it says nothing; nothing asked in that time is no
/// request. An error once the monitor stops, or no link thread is left to
/// ask anything.
fn next(asked: &Receiver<Request>, wait: Option<Duration>) -> Result<Option<Request>, RecvError> {
    match received(asked, wait) {
        Ok(Request::Stop) | Err(RecvTimeoutError::Disconnected) => Err(RecvError),
        Err(RecvTimeoutError::Timeout) => Ok(None),
        Ok(request) => Ok(Some(request)),
    }
}

/// The request that comes within `wait`, or whenever it comes with none.
fn received(
    asked: &Receiver<Request>,
    wait: Option<Duration>,
) -> Result<Request, RecvTimeoutError> {
    match wait {
        Some(wait) => asked.recv_timeout(wait),
        None => Ok(asked.recv()?),
    }
}

/// Puts `question` to `plugin` at the time `now` if it can be asked yet:
/// whether the question still waits, to be put or to be answered. One for
/// a plugin on its way out waits for the process started after it. A
/// plugin that is not loaded, has crashed or cannot be asked contributes
/// nothing, which answers the question now.
fn put<L: Launch>(question: &mut Question, plugin: Option<&mut Plugin<L>>, now: Duration) -> bool {
    let Some(plugin) = plugin else {
        return answered(question, Ok(Vec::new()));
    };
    match plugin.standing() {
        Standing::Stopped => true,
        Standing::NotLoaded(_) => answered(question, Err(NotLoaded)),
        _ => put_to(question, plugin, now),
    }
}

/// Puts `question` to `plugin`, which is loaded, as [`put`] does.
fn put_to<L: Launch>(question: &mut Question, plugin: &mut Plugin<L>, now: Duration) -> bool {
    let Some(mut talking) = plugin.host() else {
        return answered(question, Ok(Vec::new()));
    };
    if matches!(talking.state(), State::Greeting | State::Unacknowledged) {
        return true;
    }
    // The host's code refuses a plugin that cannot be asked.
    let (address, label) = (&question.address, &question.label);
    question.put = talking.resolve(now, question.relay, address, label);
    question.put || answered(question, Ok(Vec::new()))
}

/// Answers `question` with what its plugin `offered`: it waits no more.
fn answered(question: &Question, offered: Offered) -> bool {
    let _ = question.answer.send(offered);
    false
}

/// What the plugin `name` said in its turn: its answer about a relay goes
/// to the question in `open` that waited for it, its `ready` to each of
/// its `users`, and what it wrote for the log goes there.
fn heard(
    name: &PluginName,
    event: Event,
    users: &BTreeMap<RelayNumber, User>,
    open: &mut Vec<Question>,
) {
    match event {
        Event::Resolved { relay, answer } => resolved(name, relay, answer, open),
        Event::Ready => users.values().for_each(|user| user.ready.say()),
        Event::Diagnostic(line) => tracing::debug!(plugin = %name, line, "transport plugin"),
        _ => {}
    }
}

/// The `answer` of the plugin `name` about `relay` goes to the question in
/// `open` that waited for it, if one still does.
fn resolved(
    name: &PluginName,
    relay: RelayNumber,
    answer: Result<Candidates, Unresolved>,
    open: &mut Vec<Question>,
) {
    let waited = |question: &Question| (&question.plugin, question.relay) == (name, relay);
    let Some(index) = open.iter().position(waited) else {
        return;
    };
    if let Err(why) = &answer {
        tracing::debug!(plugin = %name, ?why, "transport plugin gave no candidates");
    }
    let question = open.remove(index);
    if !matches!(answer, Err(Unresolved::Gone)) {
        question.ready.answered(Empty::of(name, &answer));
    }
    let candidates = answer.map(|found| found.addresses).unwrap_or_default();
    let _ = question.answer.send(Ok(candidates));
}

/// The plugins in memory of `tests/transport.rs`, which names this crate.
#[cfg(test)]
#[allow(dead_code)]
#[path = "../tests/transport/plugins.rs"]
mod plugins;

#[cfg(test)]
mod tests {
    use super::{plugins::Plugins, *};
    use crate::give_up::wait_for;
    use std::time::SystemTime;

    /// A clock the test moves, how far it did, that keeps how long each
    /// wait on it was to be.
    #[derive(Default)]
    struct Looks {
        moved: Mutex<Duration>,
        waits: Mutex<Vec<Duration>>,
    }

    impl crate::Clock for Looks {
        fn now(&self) -> Instant {
            climon2_platform::clock::epoch() + *self.moved.lock().unwrap()
        }

        fn wall(&self) -> SystemTime {
            SystemTime::UNIX_EPOCH
        }

        fn look(&self, left: Duration) -> Duration {
            self.waits.lock().unwrap().push(left);
            Duration::from_millis(1)
        }
    }

    /// An answer about a relay that no question waits for any more is
    /// dropped: the question open for another relay stays open, and is
    /// answered by its own.
    #[test]
    fn a_late_answer_answers_no_other_question() {
        let foo = PluginName::parse("foo").unwrap();
        let (answer, candidates) = mpsc::channel();
        let users = BTreeMap::new();
        let mut open = vec![Question {
            plugin: foo.clone(),
            relay: 8,
            address: "desk:7420".to_owned(),
            label: "desk".to_owned(),
            ready: Ready::default(),
            put: true,
            recheck: false,
            answer,
        }];
        let late = |relay| Event::Resolved {
            relay,
            answer: Err(Unresolved::Late),
        };
        heard(&foo, late(7), &users, &mut open);
        assert_eq!(open.len(), 1);
        assert!(candidates.try_recv().is_err());
        heard(&foo, late(8), &users, &mut open);
        assert!(open.is_empty());
        assert_eq!(candidates.try_recv(), Ok(Ok(Vec::new())));
    }

    /// #2401: the plugins' thread waits as long as its plugins let it: 10
    /// milliseconds while one runs, and the whole of a restart's delay.
    /// Once every link thread is gone it stops the plugins, though nobody
    /// told it to, and ends when they have.
    #[test]
    fn the_plugins_thread_waits_for_the_next_turn_and_stops_with_the_link_threads() {
        let directory = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(directory.path()).unwrap();
        Plugins::install(&root, "foo");
        let (plugins, clock) = (Plugins::default(), Arc::new(Looks::default()));
        let transports = plugins.transports(&root);
        let links = Arc::clone(&clock) as LinkClock;
        let running = transports.start(links, tracing::Dispatch::none()).unwrap();
        let foo = PluginName::parse("foo").unwrap();
        let desk = Whereabouts {
            address: "desk:7420",
            recheck: false,
        };
        let answer = running
            .asking
            .resolve(&foo, 7, desk, "desk", &Ready::default());
        assert_eq!(answer.recv(), Ok(Ok(Vec::new())));
        let looked = |wanted: Duration| {
            wait_for("a wait of the plugins' thread", || {
                let looks = clock.waits.lock().unwrap();
                (looks.last() == Some(&wanted)).then_some(())
            });
        };
        looked(climon2_plugin_host::TURN_EVERY);
        plugins.crash("foo");
        looked(climon2_plugin_host::FIRST_DELAY);
        let advance = |millis| *clock.moved.lock().unwrap() += Duration::from_millis(millis);
        advance(400);
        looked(Duration::from_millis(600));
        advance(600);
        wait_for("the restart", || {
            (plugins.sent("foo", "start").len() == 2).then_some(())
        });

        drop(running.asking);
        wait_for("the plugins' thread to end", || {
            running.thread.is_finished().then_some(())
        });
        assert_eq!(plugins.sent("foo", "stop").len(), 1);
        assert!(!plugins.running("foo"));
    }
}
