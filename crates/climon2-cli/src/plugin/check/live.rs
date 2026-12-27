//! `c2 plugin check transport <name> --live` (#2436; #940, item 12): runs
//! the plugin in one role as its host would, with its user's options and its
//! real provider, until its user presses Ctrl+C or the plugin ends. Each
//! state, address and prompt is shown as it comes, and what the plugin sent
//! is held to its form.
//!
//! The host is the real one here too: it reads and judges every line, and
//! what is printed of a plugin's words is what the host's code made plain
//! and bounded. This is only the loop around it, and what a [`Seen`] tells
//! beside it: the host passes over some faults in silence, since they are no
//! user's to mend, and an author wants to know of them.
//!
//! The plugin gets a port nothing of the user's listens on. This holds it
//! for as long as the plugin runs, so that no other program can take it and
//! be made reachable, and closes every connection to it.
use super::{
    Check, Clock, Findings, broken,
    tap::{Script, Seen, Tapped},
};
use crate::{Error, deadlines, pace, plugin::failed};
use climon2_core::{
    cli::LiveArgs,
    exit::INTERRUPTED,
    layout::HomeLayout,
    plugin::{Condition, PluginName},
};
use climon2_platform::command_terminal::CommandTerminal;
pub use climon2_platform::command_terminal::Look;
use climon2_plugin_host::{
    Address, Candidates, Code, Crash, Event, LINE, MOST_ADDRESSES, Metadata, NotLoaded, Places,
    PlainPrompt, Plugin, Programs, RESOLVE_WITHIN, Reply, Report, Role, Serving, Snapshot,
    Standing, TURN_EVERY, TransportAddress, Typed, UNUSABLE_ADDRESS, Unloaded, Unresolved, Up,
};
use serde_json::Value;
use std::{
    cell::RefCell,
    io::{self, Write},
    net::{Ipv4Addr, TcpListener},
    rc::Rc,
    time::Duration,
};

/// What `--role` may say, in the order in which a role is chosen when it is
/// left out: the one that shows most comes first.
const ROLES: [(&str, Role, &str); 3] = [
    ("web", Role::Web, "in the web role"),
    ("relay", Role::Relay, "as the relay end"),
    ("hub", Role::Hub, "as the hub end"),
];

/// The user's name for the relay the plugin is asked about.
const LABEL: &str = "check";

/// What the user asked for, read from the command line.
pub struct Asked {
    role: Option<Role>,
    address: Option<TransportAddress>,
}

impl Asked {
    pub fn parse(live: &LiveArgs) -> Result<Self, Error> {
        let asked = Self {
            role: live.role.as_deref().map(role_named).transpose()?,
            address: live.address.as_deref().map(address_named).transpose()?,
        };
        match (&asked.role, &asked.address) {
            (Some(Role::Web | Role::Relay), Some(_)) => Err(failed(
                "--address is for the hub end: use it with --role hub".to_owned(),
            )),
            _ => Ok(asked),
        }
    }

    /// The run asked for, of the plugin `name`. A plugin whose metadata file
    /// cannot be read has no role to run in, if the user named none.
    pub(super) fn serving(self, places: &Places, name: &PluginName) -> Option<Run> {
        let metadata = places.metadata(name).ok();
        let has = |role: Role| {
            let metadata = metadata.as_ref();
            metadata.is_some_and(|metadata: &Metadata| metadata.serves(role).is_ok())
        };
        let resolves = self.address.as_ref().map(|_| Role::Hub);
        let first = ROLES
            .iter()
            .map(|(_, role, _)| *role)
            .find(|role| has(*role));
        let role = self.role.or(resolves).or(first)?;
        let others = ROLES
            .iter()
            .filter(|(_, other, _)| *other != role && has(*other));
        let others = others.map(|(word, ..)| *word).collect();
        Some(Run {
            role,
            address: self.address,
            others: if self.role.is_none() {
                others
            } else {
                Vec::new()
            },
        })
    }
}

fn role_named(word: &str) -> Result<Role, Error> {
    let known = ROLES.iter().find(|(known, ..)| *known == word);
    known.map(|(_, role, _)| *role).ok_or_else(|| {
        failed(format!(
            "unknown role '{word}'; the roles are: web, relay, hub"
        ))
    })
}

/// The address of a relay as a hub monitor would hand it to a plugin.
fn address_named(text: &str) -> Result<TransportAddress, Error> {
    TransportAddress::read(text).ok_or_else(|| {
        failed("--address must be 1 to 255 printable ASCII characters with no space".to_owned())
    })
}

/// One live run to make.
pub struct Run {
    pub role: Role,
    /// What to ask the plugin about, at the hub end.
    pub address: Option<TransportAddress>,
    /// The words of the plugin's other roles, when the user chose none.
    pub others: Vec<&'static str>,
}

impl Run {
    /// How to run the plugin as what else it supports, when the user chose
    /// no role.
    fn others_told(&self) -> Option<String> {
        let others = self.others.join(" or --role ");
        let told = format!("To run it as what else it supports: --role {others}.");
        (!self.others.is_empty()).then_some(told)
    }

    /// How to ask about a relay, in a run at the hub end that asks nothing.
    fn address_told(&self) -> Option<String> {
        let silent = self.role == Role::Hub && self.address.is_none();
        let told = "To ask it where a relay is: --address <the relay's address>.";
        silent.then(|| told.to_owned())
    }
}

/// What a live run came to.
pub struct Ended {
    pub findings: Findings,
    /// The status to exit with when something else than Ctrl+C ended the
    /// command, such as its terminal closing.
    pub status: Option<u32>,
}

/// Where the run is shown, and what would end it.
pub trait Console {
    /// Whether a prompt can be shown and answered here.
    fn prompts(&self) -> bool;
    /// What was typed since the last look, waiting up to `wait` for
    /// anything.
    fn look(&mut self, wait: Duration) -> Look;
    /// Writes `text`, whose lines end in [`LINE`].
    fn draw(&mut self, text: &str);
}

impl Console for CommandTerminal {
    fn prompts(&self) -> bool {
        self.held()
    }

    fn look(&mut self, wait: Duration) -> Look {
        Self::look(self, wait)
    }

    /// With no terminal the lines go to standard output all the same, ended
    /// as a file's are.
    fn draw(&mut self, text: &str) {
        if self.held() {
            return Self::draw(self, text);
        }
        let mut output = io::stdout().lock();
        // Nobody reads it any more: the run goes on until it is stopped.
        let _ = output.write_all(text.replace(LINE, "\n").as_bytes());
        let _ = output.flush();
    }
}

/// Makes the run `run` in the command's own terminal, which is the shell's
/// again when this returns. Every process of the plugin is gone then.
pub(super) fn on_this_terminal(
    home: &HomeLayout,
    places: &Places,
    name: &PluginName,
    run: &Run,
    timed: bool,
) -> Result<Ended, Error> {
    let mut terminal = CommandTerminal::open()?;
    live(
        home,
        places,
        name,
        run,
        &mut terminal,
        &mut deadlines::now,
        timed,
    )
}

/// Makes the run `run` of the plugin `name` on `console`, with the time of
/// `clock`. Unless `timed`, no deadline of the plugin's ever passes.
///
/// Every process it starts is gone when it returns.
pub fn live(
    home: &HomeLayout,
    places: &Places,
    name: &PluginName,
    run: &Run,
    console: &mut dyn Console,
    clock: Clock,
    timed: bool,
) -> Result<Ended, Error> {
    let port = Port::held(run.role).map_err(|error| {
        failed(format!(
            "cannot hold a port of this machine for the plugin: {error}"
        ))
    })?;
    let seen = Rc::<RefCell<Seen>>::default();
    let launch = Tapped {
        programs: Programs::new(home),
        script: Script::LIVE,
        by_line: true,
        seen: seen.clone(),
    };
    let base = clock();
    let snapshot = Snapshot::take(home);
    let mut session = Session {
        plugin: Plugin::start(launch, places, &snapshot, name.clone(), port.serving, base),
        name,
        run,
        port,
        seen,
        console,
        time: Time {
            clock,
            timed,
            base,
            shown: Duration::ZERO,
        },
        prompt: None,
        started: false,
        due: run.address.is_some(),
        findings: Findings::live(run.role, run.address.is_some(), timed),
    };
    session.introduce();
    let status = session.until_ended();
    session.stop(status.is_some());
    Ok(Ended {
        findings: session.findings,
        status: status.filter(|status| *status != INTERRUPTED),
    })
}

/// The port the plugin is told to make reachable, held on loopback. The hub
/// end has none.
struct Port {
    serving: Serving,
    listener: Option<TcpListener>,
}

impl Port {
    fn held(role: Role) -> io::Result<Self> {
        match role {
            Role::Web => Self::listening(|port| Serving::Web { port }),
            Role::Relay => Self::listening(|port| Serving::Relay { port }),
            Role::Hub => Ok(Self {
                serving: Serving::Hub,
                listener: None,
            }),
        }
    }

    /// A free port, listened on, for a plugin that is `serving` it.
    fn listening(serving: impl FnOnce(u16) -> Serving) -> io::Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        listener.set_nonblocking(true)?;
        Ok(Self {
            serving: serving(listener.local_addr()?.port()),
            listener: Some(listener),
        })
    }

    /// Closes the connection that waits, if one does.
    fn turn_away(&self) {
        if let Some(listener) = &self.listener {
            let _ = listener.accept();
        }
    }
}

/// The time of the turn in hand.
struct Time<'a> {
    clock: Clock<'a>,
    timed: bool,
    /// When the run began.
    base: Duration,
    /// How long the run has lasted, as its lines show it.
    shown: Duration,
}

impl Time<'_> {
    /// Reads the clock. Gives the time as the plugin's host has it: that of
    /// the start for good, unless its deadlines are checked.
    fn read(&mut self) -> Duration {
        let now = (self.clock)();
        self.shown = now.saturating_sub(self.base);
        if self.timed { now } else { self.base }
    }

    fn stamp(&self) -> String {
        let seconds = self.shown.as_secs();
        format!("{:>3}:{:02}", seconds / 60, seconds % 60)
    }
}

struct Session<'a> {
    plugin: Plugin<Tapped>,
    name: &'a PluginName,
    run: &'a Run,
    port: Port,
    seen: Rc<RefCell<Seen>>,
    console: &'a mut dyn Console,
    time: Time<'a>,
    /// The prompt drawn and not yet over.
    prompt: Option<PlainPrompt>,
    /// Whether the plugin has acknowledged `start`.
    started: bool,
    /// Whether it is time to ask about the address.
    due: bool,
    findings: Findings,
}

impl Session<'_> {
    /// Says what is run, and how to end it.
    fn introduce(&mut self) {
        let known = ROLES.iter().find(|(_, role, _)| *role == self.run.role);
        let role = known.map_or("", |(.., phrase)| *phrase);
        let mut lines = vec![format!(
            "{LINE}Running it {role}, with your options and its real provider. Press Ctrl+C to stop it."
        )];
        lines.extend(self.port.explained());
        lines.extend(self.run.others_told());
        lines.extend(self.run.address_told());
        if !self.console.prompts() {
            let unshown = "There is no terminal here, so a question or a sign-in message of the plugin's is not shown.";
            lines.push(unshown.to_owned());
            self.plugin.cannot_prompt();
        }
        let text = lines.join(LINE);
        self.console.draw(&format!("{text}{LINE}{LINE}"));
    }

    /// Takes turns until the plugin has ended, or something ends the
    /// command: then this is the status that says.
    fn until_ended(&mut self) -> Option<u32> {
        loop {
            if self.over() {
                return None;
            }
            if let Err(status) = self.turn() {
                return Some(status);
            }
        }
    }

    /// Whether the plugin has ended by itself, which is then shown and
    /// judged. One that crashed is not started again: its author is here.
    fn over(&mut self) -> bool {
        let standing = self.plugin.standing();
        let ((check, seen), word) = match &standing {
            Standing::NotLoaded(refusal) => (refused(refusal), Condition::NotLoaded.to_string()),
            Standing::Restarting(crash) => (crashed(*crash), "Stopped by itself".to_owned()),
            _ => return false,
        };
        self.findings.failed(check, seen);
        self.tell(&with_reason(&word, standing.why(self.name)));
        true
    }

    /// One turn: what was typed goes to the prompt, then the plugin takes
    /// its own. An error is the status that ends the command.
    fn turn(&mut self) -> Result<(), u32> {
        let wait = [TURN_EVERY, Duration::ZERO][usize::from(self.seen.borrow().more)];
        let typed = self.look(wait)?;
        self.typed(&typed);
        let now = self.time.read();
        let events = self.plugin.turn(now);
        self.acknowledged();
        self.passed_over(events.contains(&Event::Reported));
        for event in events {
            self.heard(event)?;
        }
        self.ask(now);
        self.port.turn_away();
        Ok(())
    }

    fn look(&mut self, wait: Duration) -> Result<Vec<u8>, u32> {
        match self.console.look(wait) {
            Look::Typed(bytes) => Ok(bytes),
            Look::Stop(status) => Err(status),
        }
    }

    /// Notes the plugin's good start, once.
    fn acknowledged(&mut self) {
        let loaded = |state: &_| matches!(state, climon2_plugin_host::State::Loaded(_));
        let started = self.plugin.host().is_some_and(|host| loaded(host.state()));
        if started && !self.started {
            self.started = true;
            self.findings.passed(Check::LiveStart);
            self.findings.passed(Check::LiveOrder);
            self.tell("Started: it accepted your options");
        }
    }

    /// Judges what the plugin's last line held that the host's code passes
    /// over: a state it does not know, when none was `reported`, and more
    /// than it reads. And a prompt the host refused.
    fn passed_over(&mut self, reported: bool) {
        let said = self.seen.borrow_mut().said.take();
        let state = said.filter(|said| self.started && said["method"] == "state");
        if let Some(state) = state {
            self.stated(&state["params"], reported);
        }
        let refused = self.seen.borrow_mut().refused.take();
        if let Some(why) = refused {
            self.tell(&format!("It sent a prompt climon2 cannot show: {why}"));
            self.findings.failed(Check::Prompts, why);
        }
    }

    fn stated(&mut self, params: &Value, reported: bool) {
        if !reported {
            self.tell("It sent a `state` climon2 does not know, which changes nothing");
        }
        self.findings
            .settle(Check::States, well_stated(params, reported));
        let addresses = params["addresses"].as_array().map_or(0, Vec::len);
        if self.run.role != Role::Hub && addresses > MOST_ADDRESSES {
            self.findings
                .failed(Check::Addresses, format!("{addresses} addresses"));
        }
    }

    fn heard(&mut self, event: Event) -> Result<(), u32> {
        match event {
            Event::Prompted(_) => return self.prompted(),
            Event::Unprompted(_) => self.unprompted(),
            Event::Resolved { answer, .. } => self.resolved(answer),
            told => self.told(&told),
        }
        Ok(())
    }

    /// The plugin says how its transport does, or that it is worth asking
    /// again. What it writes to standard error is shown nowhere.
    fn told(&mut self, event: &Event) {
        match event {
            Event::Reported => self.reported(),
            Event::Ready => {
                self.tell("Ready: it says a relay's address is worth asking about now");
                self.due = self.run.address.is_some();
            }
            _ => {}
        }
    }

    fn reported(&mut self) {
        let standing = self.plugin.standing();
        let word = standing
            .condition()
            .map_or_else(String::new, |state| state.to_string());
        let mut lines = with_reason(&word, standing.why(self.name));
        if let Standing::Running(Report::Up(up)) = &standing {
            lines += &self.up(up);
        }
        self.tell(&lines);
    }

    /// Judges the addresses of an `up`, and gives a line for each.
    fn up(&mut self, up: &Up) -> String {
        if self.run.role == Role::Hub {
            // One that was not ready may be now.
            self.due |= self.run.address.is_some() && !self.findings.was_made(Check::Resolved);
            return String::new();
        }
        self.judge_addresses(up);
        if up.addresses.is_empty() {
            return below("it gave no address that can be used");
        }
        up.addresses
            .iter()
            .map(|address| below(&shown(address)))
            .collect()
    }

    fn judge_addresses(&mut self, up: &Up) {
        if up.unusable {
            self.findings.failed(Check::Addresses, UNUSABLE_ADDRESS);
        } else if !up.addresses.is_empty() {
            self.findings.passed(Check::Addresses);
        }
    }

    /// Asks where the user's address leads, once the plugin can be asked.
    fn ask(&mut self, now: Duration) {
        let Some(address) = self.run.address.as_ref().filter(|_| self.due) else {
            return;
        };
        let host = self.plugin.host();
        let asked = host.is_some_and(|mut host| host.resolve(now, 0, address.as_str(), LABEL));
        self.due = !asked;
    }

    fn resolved(&mut self, answer: Result<Candidates, Unresolved>) {
        let Some((judged, line)) = answered(answer, self.name) else {
            return;
        };
        if let Some(judged) = judged {
            self.findings.settle(Check::Resolved, judged);
        }
        let address = self
            .run
            .address
            .as_ref()
            .map_or("", TransportAddress::as_str);
        self.tell(&format!("Asked where {address} is: {line}"));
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

    fn replied(&mut self, reply: Reply) {
        if let (Some(prompt), Some(mut host)) = (self.prompt.take(), self.plugin.host()) {
            let _ = host.answer(prompt.number(), reply);
        }
    }

    /// Draws the plugin's new prompt at once. What was typed before it was
    /// drawn was not meant for it, and is dropped.
    fn prompted(&mut self) -> Result<(), u32> {
        self.findings.passed(Check::Prompts);
        while !self.look(Duration::ZERO)?.is_empty() {}
        let host = self.plugin.host();
        let opened = host.and_then(|host| host.prompt().map(PlainPrompt::open));
        if let Some((prompt, opening)) = opened {
            self.prompt = Some(prompt);
            self.console.draw(&opening);
        }
        Ok(())
    }

    fn unprompted(&mut self) {
        if let Some(prompt) = self.prompt.take() {
            self.console.draw(&prompt.withdrawn());
        }
    }

    /// Shows `text` with the time, above the open prompt if there is one.
    fn tell(&mut self, text: &str) {
        let line = format!("{}  {text}{LINE}", self.time.stamp());
        let line = match &self.prompt {
            Some(prompt) => format!("{LINE}{line}{}", prompt.resumed()),
            None => line,
        };
        self.console.draw(&line);
    }

    /// Stops the plugin, and returns once nothing of it runs. Another Ctrl+C
    /// kills it at once, which shows nothing of how it stops.
    /// `by_user` is false for a plugin that ended first.
    fn stop(&mut self, by_user: bool) {
        if self.prompt.take().is_some() {
            self.console.draw(LINE);
        }
        let now = self.time.read();
        if by_user {
            self.tell("Stopping it. Press Ctrl+C again to end it at once");
        }
        self.plugin.stop(now);
        let mut killed = false;
        while !self.plugin.finished() {
            if self.console.look(Duration::ZERO) == Look::Stop(INTERRUPTED) {
                killed = true;
                self.plugin.kill();
            }
            let now = self.time.read();
            self.plugin.turn(now);
            pace::rest();
        }
        self.judge_the_end(by_user, killed);
    }

    fn judge_the_end(&mut self, by_user: bool, killed: bool) {
        if self.started {
            self.findings.passed(Check::LiveMessages);
        }
        if self.started && by_user {
            self.findings.passed(Check::KeepsRunning);
        }
        if !killed {
            let seen = self.seen.borrow();
            self.findings
                .ended(Check::LiveStop, Check::LiveLeftRunning, &seen);
        }
    }
}

impl Port {
    /// What becomes of the port, for the user to know what is reachable.
    fn explained(&self) -> Option<String> {
        let listener = self.listener.as_ref()?;
        let port = listener.local_addr().ok()?.port();
        Some(format!(
            "It makes port {port} of this machine reachable. Only this command listens there, and it closes every connection."
        ))
    }
}

/// `line` below a line with the time.
fn below(line: &str) -> String {
    format!("{LINE}          {line}")
}

fn with_reason(word: &str, why: Option<String>) -> String {
    match why {
        Some(why) => format!("{word}: {why}"),
        None => word.to_owned(),
    }
}

fn shown(address: &Address) -> String {
    match address {
        Address::Web(address, facts) => format!("{address}  ({})", facts.short()),
        Address::Dial(address) => address.to_string(),
        Address::Transport(address) => address.as_str().to_owned(),
    }
}

/// What came of a `resolve` is judged as, if it shows anything, and how it
/// is shown.
type Judged = (Option<Result<(), String>>, String);

/// None for a plugin that ended before it answered: that is shown and
/// judged by itself.
fn answered(answer: Result<Candidates, Unresolved>, name: &PluginName) -> Option<Judged> {
    match answer {
        Ok(found) => Some(found_at(&found)),
        Err(Unresolved::Refused(fault)) => Some((None, fault.shown(name))),
        Err(Unresolved::Late) => {
            let late = format!("no answer within {} seconds", RESOLVE_WITHIN.as_secs());
            Some((Some(Err(late.clone())), late))
        }
        Err(Unresolved::Gone) => None,
    }
}

fn found_at(found: &Candidates) -> Judged {
    let places: Vec<String> = found.addresses.iter().map(ToString::to_string).collect();
    let line = match places.as_slice() {
        [] => "it offers no address".to_owned(),
        places => format!("dial {}", places.join(", or ")),
    };
    if found.unusable {
        let line = format!("{line}; {UNUSABLE_ADDRESS}");
        return (Some(Err(UNUSABLE_ADDRESS.to_owned())), line);
    }
    ((!places.is_empty()).then_some(Ok(())), line)
}

/// Whether a `state` with `params` keeps its form. The host's code
/// `reported` it if it knows the state.
fn well_stated(params: &Value, reported: bool) -> Result<(), String> {
    if !reported {
        return Err("a `state` that names none of them".to_owned());
    }
    let state = params["state"].as_str().unwrap_or_default();
    match ["failed", "retrying"].contains(&state) {
        true => well_coded(state, params["code"].as_str()),
        // A code beside any other state is ignored.
        false => Ok(()),
    }
}

/// Whether `code` may stand beside `state`: only a `failed` must have one.
fn well_coded(state: &str, code: Option<&str>) -> Result<(), String> {
    let fault = match code {
        Some(code) => Code::parse(code)
            .is_none()
            .then_some("a code that is not in the contract"),
        None => (state == "failed").then_some("a `failed` with no code"),
    };
    fault.map_or(Ok(()), |fault| Err(fault.to_owned()))
}

/// The check a plugin fails that did not get as far as acknowledging
/// `start`, with what was seen.
fn refused(refusal: &Unloaded) -> (Check, String) {
    match &refusal.why {
        NotLoaded::BrokeContract(violation) => in_earnest(broken(*violation)),
        _ => (Check::LiveStart, refusal.to_string()),
    }
}

fn crashed(crash: Crash) -> (Check, String) {
    match crash {
        Crash::Exited => (Check::KeepsRunning, crash.to_string()),
        Crash::Broke(violation) => in_earnest(broken(violation)),
    }
}

/// A failure of the default run's checks as one of the live run's.
fn in_earnest((check, seen): (Check, String)) -> (Check, String) {
    let order = check == Check::Order;
    (
        [Check::LiveMessages, Check::LiveOrder][usize::from(order)],
        seen,
    )
}
