//! A command that dials by itself, through a transport plugin (#2402; spec
//! #2370, "Link role"; #900, item 9): `c2 monitor pair` starts the plugin
//! for its one dial, shows the plugin's prompts in its own terminal, dials
//! where the plugin says, and stops the plugin before it ends. A plugin
//! that cannot be used is a warning, and the pairing goes on without it
//! (#938, items 4 and 5): nothing stands in for it and nothing is tried
//! again.
//!
//! The plugin and the terminal belong to the calling thread, and a thread
//! of its own dials: a prompt can come, and Ctrl+C be heard, while a dial
//! is under way. The plugin is told the relay's address and the user's name
//! for it, and nothing else of the pairing.
use super::{Paired, Pin, Unpaired, plan::Planned};
use crate::{
    Clock, Greeting, System,
    plain_prompt::{LINE, PlainPrompt, Typed},
};
use climon2_core::{layout::HomeLayout, plugin::PluginName};
use climon2_plugin_host::{
    Candidates, Code, Event, HostPort, Launch, Places, Plugin, Programs, RESOLVE_WITHIN,
    RelayNumber, Reply, Report, Serving, Snapshot, Standing, TURN_EVERY, UNUSABLE_ADDRESS,
    Unresolved,
};
use std::{
    path::Path,
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

/// The command's own number for the one relay it asks about.
const RELAY: RelayNumber = 0;

/// Where a command's own terminal is read and written, while a plugin may
/// prompt there. Nothing else of the command reads it meanwhile.
pub trait Console {
    /// Whether a prompt can be shown and answered here.
    fn prompts(&self) -> bool;

    /// What was typed since the last look, waiting up to `wait` for
    /// anything.
    fn look(&mut self, wait: Duration) -> Look;

    /// Writes `text`, whose lines end as a raw terminal needs. A terminal
    /// that is gone is the next look's to tell.
    fn draw(&mut self, text: &str);

    /// Gives the terminal back, for good, and writes the warning `warning`
    /// on a line of its own: the plugin that might prompt has ended.
    fn warn(&mut self, warning: &str);
}

/// What a look at the terminal found.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Look {
    /// These bytes as they were read, and none when nothing was typed.
    Typed(Vec<u8>),
    /// The command is to stop and exit with this status: Ctrl+C, a signal
    /// that ends it, or its terminal gone.
    Stop(u32),
}

/// The plugins a command may start, where they are found, and the options
/// its home holds for them.
pub struct Hosting<L> {
    launch: L,
    places: Places,
    options: Snapshot,
}

impl Hosting<Programs> {
    /// The plugins of the climon2 installed in `version_folder`, used with
    /// `home`, each run as a program. The home's options files are read now.
    pub fn installed(version_folder: &Path, home: &HomeLayout) -> Self {
        let places = Places::new(version_folder, home);
        Self::launching(Programs::new(home), places, Snapshot::take(home))
    }
}

impl<L: Launch> Hosting<L> {
    /// The plugins found in `places`, started by `launch` with what
    /// `options` holds for each: how a test runs plugins in memory.
    pub fn launching(launch: L, places: Places, options: Snapshot) -> Self {
        Self {
            launch,
            places,
            options,
        }
    }
}

impl Planned {
    /// Pairs as [`Planned::pair`] does, dialling where the plugin
    /// [`Planned::plugin`] names says the relay is, if there is one. It is
    /// one of `hosting`'s, its prompts are shown on `console`, and it is
    /// stopped before this returns, whatever the pairing came to.
    pub fn pair_through<L: Launch>(
        &self,
        hosting: Hosting<L>,
        console: &mut dyn Console,
        pin: &Pin,
        greeting: Greeting,
        clock: &dyn Clock,
    ) -> Result<Paired, Unpaired> {
        let Some(name) = self.plugin() else {
            return self.pair(pin, greeting, clock);
        };
        let mut errand = Errand::start(self, name, hosting, console, clock);
        let paired = errand.pair(pin, greeting);
        errand.end();
        self.logged(paired)
    }
}

/// Why a plugin was asked for candidates no longer.
enum Halt {
    /// It contributes nothing, which this warning says.
    Nothing(String),
    /// The command is to exit with this status.
    Stopped(u32),
}

/// Where the question of where the relay is stands.
enum Question {
    /// To be asked once the plugin has acknowledged `start`.
    Unasked,
    Open,
    /// Answered with no candidate, for this reason if one is known.
    Empty(Option<String>),
    Answered(Vec<HostPort>),
}

/// One plugin while it serves one pairing.
struct Errand<'a, L: Launch> {
    planned: &'a Planned,
    name: &'a PluginName,
    plugin: Plugin<L>,
    console: &'a mut dyn Console,
    clock: &'a dyn Clock,
    base: Instant,
    /// The time of the turn in hand.
    now: Duration,
    /// The prompt drawn and not yet over.
    prompt: Option<PlainPrompt>,
    question: Question,
    hope: Hope,
    /// Why it crashed, if it did.
    crashed: Option<String>,
}

/// Whether a plugin that has no candidates may yet have some.
struct Hope {
    /// It said that it is not ready, or something changed since it was last
    /// asked.
    any: bool,
    /// Its user backed out of its last prompt, and is not kept waiting for
    /// a plugin that has nothing without them.
    declined: bool,
    /// When to stop hoping.
    until: Duration,
    /// It is worth asking again now.
    again: bool,
}

impl Hope {
    /// Whether there is any at the time `now`.
    fn lasts(&self, now: Duration) -> bool {
        self.any && !self.declined && now < self.until
    }
}

impl<'a, L: Launch> Errand<'a, L> {
    /// Checks and starts the plugin `name` for the pairing `planned`.
    fn start(
        planned: &'a Planned,
        name: &'a PluginName,
        hosting: Hosting<L>,
        console: &'a mut dyn Console,
        clock: &'a dyn Clock,
    ) -> Self {
        let Hosting {
            launch,
            places,
            options,
        } = hosting;
        let now = Duration::ZERO;
        let named = name.clone();
        let mut plugin = Plugin::start(launch, &places, &options, named, Serving::Hub, now);
        if !console.prompts() {
            plugin.cannot_prompt();
        }
        Self {
            planned,
            name,
            plugin,
            console,
            clock,
            base: clock.now(),
            now,
            prompt: None,
            question: Question::Unasked,
            hope: Hope {
                any: false,
                declined: false,
                until: now,
                again: false,
            },
            crashed: None,
        }
    }

    /// Pairs at the plugin's candidates, or with none at the relay's own
    /// address, once the warning has said why.
    fn pair(&mut self, pin: &Pin, greeting: Greeting) -> Result<Paired, Unpaired> {
        let contributed = match self.candidates() {
            Ok(candidates) => candidates,
            Err(Halt::Stopped(status)) => return Err(Unpaired::Stopped(status)),
            Err(Halt::Nothing(why)) => self.useless(&why),
        };
        let (dial, pin) = (self.planned.dial(&contributed), pin.clone());
        let dialling = thread::spawn(move || dial.met(&pin, greeting));
        let met = self
            .during(dialling)
            .unwrap_or_else(|status| Err(Unpaired::Stopped(status)));
        self.planned.remember(met?, self.clock)
    }

    /// The plugin has no candidates, which `why` warns of: it is stopped,
    /// and the pairing goes on without it.
    fn useless(&mut self, why: &str) -> Vec<HostPort> {
        self.end();
        tracing::warn!("{why}");
        self.console.warn(why);
        Vec::new()
    }

    /// Takes turns until `work` is done, and gives what it came to, or the
    /// status to exit with if the command is stopped first: `work` is then
    /// left to end with the process.
    fn during<T>(&mut self, work: JoinHandle<T>) -> Result<T, u32> {
        while !work.is_finished() {
            self.turn()?;
        }
        Ok(work.join().expect("a dial does not panic"))
    }

    /// Asks the plugin where the relay is until it says, or there is no more
    /// hope that it will.
    fn candidates(&mut self) -> Result<Vec<HostPort>, Halt> {
        loop {
            if let Question::Answered(candidates) = &mut self.question {
                return Ok(std::mem::take(candidates));
            }
            if let Some(why) = self.over() {
                return Err(Halt::Nothing(why));
            }
            self.ask();
            self.turn().map_err(Halt::Stopped)?;
        }
    }

    /// The warning for a plugin that will contribute nothing, once that is
    /// known.
    fn over(&self) -> Option<String> {
        let name = self.name;
        if let Standing::NotLoaded(why) = self.plugin.standing() {
            return Some(format!("transport {name} not loaded: {why}"));
        }
        if let Some(crash) = &self.crashed {
            return Some(self.offers_none(Some(crash)));
        }
        match &self.question {
            Question::Empty(why) if !self.hopes() => Some(self.unhelpful(why.as_deref())),
            _ => None,
        }
    }

    /// The warning for a plugin that has no candidates, with why if that is
    /// known.
    fn offers_none(&self, why: Option<&str>) -> String {
        let why = why.map(|why| format!("{why}; ")).unwrap_or_default();
        format!("transport {}: {why}it offers no address", self.name)
    }

    /// The warning for a loaded plugin that answered with no candidate,
    /// `why` being the reason it gave. What it last said of its transport
    /// says more.
    fn unhelpful(&self, why: Option<&str>) -> String {
        let name = self.name;
        if self.mute() {
            return format!(
                "transport {name}: sign-in needed: run c2 monitor pair in a terminal once"
            );
        }
        match self.plugin.standing() {
            Standing::Running(Report::SignInNeeded) => self.offers_none(Some("sign-in needed")),
            Standing::Running(report) => self.offers_none(report.why(name).as_deref().or(why)),
            _ => self.offers_none(why),
        }
    }

    /// Whether a plugin with no candidates may yet have some: while its user
    /// has a prompt to answer, for as long as that takes, and otherwise for
    /// as long as one question may take.
    fn hopes(&self) -> bool {
        self.prompt.is_some() || (self.hope.lasts(self.now) && !self.mute())
    }

    /// Whether the plugin waits for a sign-in it cannot ask for here.
    fn mute(&self) -> bool {
        let waiting = Standing::Running(Report::SignInNeeded);
        !self.console.prompts() && self.plugin.standing() == waiting
    }

    /// Asks the plugin, if it can be asked and it is time to.
    fn ask(&mut self) {
        let first = matches!(self.question, Question::Unasked);
        if !self.due() || !self.asked() {
            return;
        }
        self.question = Question::Open;
        self.hope.again = false;
        if first {
            self.hope.until = self.now + RESOLVE_WITHIN;
        }
    }

    /// Whether it is time to ask.
    fn due(&self) -> bool {
        match self.question {
            Question::Unasked => true,
            Question::Empty(_) => self.hope.again,
            _ => false,
        }
    }

    /// Asks the plugin, and says whether it answers: not before it is
    /// loaded.
    fn asked(&mut self) -> bool {
        let (address, label) = (self.planned.address(), self.planned.label());
        let talking = self.plugin.host();
        talking.is_some_and(|mut talking| talking.resolve(self.now, RELAY, address, label))
    }

    /// One turn: what was typed goes to the prompt, then the plugin takes
    /// its own. A plugin that crashed is not started again.
    fn turn(&mut self) -> Result<(), u32> {
        let typed = self.look(TURN_EVERY)?;
        self.typed(&typed);
        self.now = self.clock.now().saturating_duration_since(self.base);
        for event in self.plugin.turn(self.now) {
            self.heard(event)?;
        }
        if let Standing::Restarting(crash) = self.plugin.standing() {
            self.crashed = Some(crash.to_string());
            self.plugin.stop(self.now);
        }
        Ok(())
    }

    fn look(&mut self, wait: Duration) -> Result<Vec<u8>, u32> {
        match self.console.look(wait) {
            Look::Typed(bytes) => Ok(bytes),
            Look::Stop(status) => Err(status),
        }
    }

    /// Gives `bytes` to the prompt, if one is open: what is typed with none
    /// open answers nothing.
    fn typed(&mut self, bytes: &[u8]) {
        let Some(prompt) = &mut self.prompt else {
            return;
        };
        let Typed { echo, reply } = prompt.typed(bytes);
        self.console.draw(&echo);
        if let Some(reply) = reply {
            self.replied(reply);
        }
    }

    /// Hands the plugin its user's `reply`.
    fn replied(&mut self, reply: Reply) {
        let declined = matches!(reply, Reply::Cancelled);
        let prompt = self.prompt.take();
        if let (Some(prompt), Some(mut talking)) = (prompt, self.plugin.host()) {
            let _ = talking.answer(prompt.number(), reply);
        }
        self.refreshed(declined);
    }

    /// The plugin's prompt is over, so it may soon have candidates, unless
    /// its user `declined` it. A question it has yet to answer is not asked
    /// twice: it answers knowing what its user said.
    fn refreshed(&mut self, declined: bool) {
        self.hope = Hope {
            any: true,
            declined,
            until: self.now + RESOLVE_WITHIN,
            again: matches!(self.question, Question::Empty(_)),
        };
    }

    fn heard(&mut self, event: Event) -> Result<(), u32> {
        match event {
            Event::Prompted(_) => return self.prompted(),
            Event::Unprompted(_) => self.unprompted(),
            Event::Resolved { answer, .. } => self.resolved(answer),
            Event::Diagnostic(line) => logged(self.name, &line),
            Event::Ready | Event::Reported => self.changed(&event),
        }
        Ok(())
    }

    /// The plugin says it is ready, or how its transport does: once that is
    /// up, it is as good as ready.
    fn changed(&mut self, event: &Event) {
        self.hope.again |= matches!(event, Event::Ready) || self.up();
    }

    fn up(&self) -> bool {
        matches!(self.plugin.standing(), Standing::Running(Report::Up(_)))
    }

    /// Draws the plugin's new prompt at once. What was typed before it was
    /// drawn was not meant for it, and is dropped.
    fn prompted(&mut self) -> Result<(), u32> {
        while !self.look(Duration::ZERO)?.is_empty() {}
        let Some(talking) = self.plugin.host() else {
            return Ok(());
        };
        if let Some(prompt) = talking.prompt() {
            let (prompt, opening) = PlainPrompt::open(prompt);
            self.prompt = Some(prompt);
            self.console.draw(&opening);
        }
        Ok(())
    }

    fn unprompted(&mut self) {
        if let Some(prompt) = self.prompt.take() {
            self.console.draw(&prompt.withdrawn());
            self.refreshed(false);
        }
    }

    /// The plugin's answer to the question.
    fn resolved(&mut self, answer: Result<Candidates, Unresolved>) {
        let unready = |why: &Unresolved| matches!(why, Unresolved::Refused(fault) if fault.code == Code::NotReady);
        self.hope.any = self.hope.again || answer.as_ref().is_err_and(unready);
        self.question = match answer {
            Ok(found) if !found.addresses.is_empty() => Question::Answered(found.addresses),
            Ok(found) => Question::Empty(found.unusable.then(|| UNUSABLE_ADDRESS.to_owned())),
            Err(why) => Question::Empty(self.refused(&why)),
        };
    }

    /// Why the plugin gave no candidates, as its user reads it.
    fn refused(&self, why: &Unresolved) -> Option<String> {
        match why {
            Unresolved::Refused(fault) => Some(fault.shown(self.name)),
            Unresolved::Late => Some("it did not answer in time".to_owned()),
            Unresolved::Gone => None,
        }
    }

    /// Stops the plugin, and returns once nothing of it runs. A prompt still
    /// open is left on a line of its own.
    fn end(&mut self) {
        if self.prompt.take().is_some() {
            self.console.draw(LINE);
        }
        self.plugin.stop(self.now);
        while !self.plugin.finished() {
            System.pause(TURN_EVERY);
            self.now = self.clock.now().saturating_duration_since(self.base);
            for event in self.plugin.turn(self.now) {
                if let Event::Diagnostic(line) = event {
                    logged(self.name, &line);
                }
            }
        }
    }
}

/// Keeps a line of the standard error of the plugin `name` in the log.
fn logged(name: &PluginName, line: &str) {
    tracing::debug!(plugin = %name, line, "transport plugin");
}
