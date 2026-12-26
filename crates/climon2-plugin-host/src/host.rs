//! One started plugin, as its host talks to it (#905). The host's loop
//! calls [`Host::turn`] with the time it read from its own clock; nothing
//! here reads a clock, waits or starts anything.
use crate::{
    AtHello, AtStart, HelloRefusal, Lines, Pipes, Read, Report, Started, Violation,
    envelope::{self, Fault, Id, Message},
    hello, report, start,
};
use serde::Serialize;
use serde_json::Value;
use std::{collections::BTreeSet, time::Duration};

mod resolve;
pub use resolve::{Candidates, MOST_CANDIDATES, RESOLVE_WITHIN, RelayNumber, Unresolved};

mod prompt;
pub use prompt::{
    Answer, LONGEST_ANSWER, LONGEST_PROMPT_CODE, LONGEST_PROMPT_TEXT, LONGEST_PROMPT_URL, Prompt,
    PromptKind, PromptNumber, Reply,
};
mod stop;

pub use stop::STOP_WITHIN;

/// How long a plugin has to answer `hello` (#905, item 11).
pub const HELLO_WITHIN: Duration = Duration::from_secs(10);

/// How long a plugin has to acknowledge `start` (#905, item 17). Once it
/// has, the host sets no deadline for its transport to come up.
pub const START_WITHIN: Duration = Duration::from_secs(10);

/// What a plugin sends only once `start` is acknowledged (#905, item 28).
const AFTER_START: [&str; 4] = ["state", "show", "ask", "ready"];

/// Where the host is with its plugin. All but the first three are ends:
/// the host acts on nothing more the plugin writes and asks it nothing. A
/// plugin that crashed or broke the contract has been killed; one that was
/// refused or stopped is killed once it has exited or its time is up, which
/// [`Host::finished`] tells.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum State {
    /// `hello` is sent and not yet answered.
    Greeting,
    /// `hello` was accepted; `start` is sent and not yet acknowledged.
    Unacknowledged,
    /// `start` was acknowledged. It holds what the plugin last said of its
    /// transport, which goes when the plugin does.
    Loaded(Report),
    /// Stopped at `hello` or at `start`: a warning, never retried by
    /// itself.
    NotLoaded(HelloRefusal),
    /// It broke the contract, which the host treats as a crash.
    Broken(Violation),
    /// It went away after it was loaded.
    Exited,
    /// Its host stopped or killed it.
    Stopped,
}

/// What a turn tells the host's own code.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// The plugin answered the request the host sent as `id`.
    Answered {
        id: Id,
        answer: Result<Value, Fault>,
    },
    /// The plugin sent a `state` notice, which replaced what
    /// [`State::Loaded`] held.
    Reported,
    /// The question [`Host::resolve`] asked about `relay` is over: the
    /// plugin's candidates, or why there are none.
    Resolved {
        relay: RelayNumber,
        answer: Result<Candidates, Unresolved>,
    },
    /// The plugin, at the hub end, says that candidates are ready.
    Ready,
    /// The plugin sent a prompt, which waits for its user: [`Host::prompt`]
    /// gives it. Nothing of a prompt is in an event.
    Prompted(PromptNumber),
    /// The prompt that waited is gone without a reply from its user: the
    /// plugin withdrew it, or is no longer loaded.
    Unprompted(PromptNumber),
    /// The plugin wrote a line to its standard error. It is for the
    /// host's log and is never shown: its control characters are gone and
    /// it is cut to a bounded length.
    Diagnostic(String),
}

pub struct Host<P> {
    pipes: P,
    started: Started,
    lines: Lines,
    state: State,
    /// The time of the turn in hand.
    now: Duration,
    /// When the host stops waiting for the reply to `hello`, then for the
    /// acknowledgement of `start`.
    give_up: Duration,
    /// The last id the host gave a request.
    last: Id,
    /// The host's requests that have no answer yet.
    open: BTreeSet<Id>,
    /// The relays the plugin holds a path for, at the hub end.
    paths: resolve::Paths,
    /// The prompt the plugin has open, if it has one.
    prompts: prompt::Prompts,
    /// Its process: whether it is being stopped, and its diagnostics.
    life: stop::Life,
}

impl<P: Pipes> Host<P> {
    /// Sends `hello` to the plugin behind `pipes`, at the time `now`.
    pub fn open(pipes: P, started: Started, now: Duration) -> Self {
        let mut host = Self {
            pipes,
            lines: Lines::default(),
            state: State::Greeting,
            now,
            give_up: now + HELLO_WITHIN,
            last: 0,
            open: BTreeSet::new(),
            paths: resolve::Paths::default(),
            prompts: prompt::Prompts::default(),
            started,
            life: stop::Life::default(),
        };
        host.ask("hello", &hello::params(host.started.serving.role()));
        host
    }

    pub fn state(&self) -> &State {
        &self.state
    }

    /// Reads what the plugin has written and acts on it, then on the time
    /// `now`. Each call reads the plugin's output once, and once more in
    /// the turn that stops it.
    pub fn turn(&mut self, now: Duration) -> Vec<Event> {
        let mut events = Vec::new();
        self.now = now;
        if !self.ended() {
            self.look(&mut events);
        }
        if now >= self.give_up {
            self.unanswered();
        }
        self.end_questions(&mut events);
        self.end_prompt(&mut events);
        self.wait(&mut events);
        events
    }

    /// The deadline has come. It ends only a plugin that still owes the
    /// reply to `hello` or the acknowledgement of `start`.
    fn unanswered(&mut self) {
        match self.state {
            State::Greeting => self.refuse(AtHello::NoAnswer.into()),
            State::Unacknowledged => self.refuse(AtStart::NoAnswer.into()),
            _ => {}
        }
    }

    fn look(&mut self, events: &mut Vec<Event>) {
        match self.pipes.read() {
            Read::Bytes(bytes) => self.read(&bytes, events),
            Read::Nothing => {}
            Read::Closed => self.gone(),
        }
    }

    /// Asks the loaded plugin `method`, giving the id its answer will have.
    /// A plugin that is not loaded is asked nothing: none is asked anything
    /// before it has acknowledged `start`.
    pub fn request(&mut self, method: &str, params: &Value) -> Option<Id> {
        matches!(self.state, State::Loaded(_)).then(|| self.ask(method, params))
    }

    fn ask<A: Serialize>(&mut self, method: &str, params: &A) -> Id {
        self.send(envelope::request(self.last + 1, method, params))
    }

    /// Writes the request on `line`, which has the next id.
    fn send(&mut self, line: String) -> Id {
        self.last += 1;
        self.open.insert(self.last);
        self.write(&line);
        self.last
    }

    fn write(&mut self, line: &str) {
        if self.pipes.write(line.as_bytes()).is_err() {
            self.gone();
        }
    }

    fn read(&mut self, bytes: &[u8], events: &mut Vec<Event>) {
        for line in self.lines.push(bytes) {
            if self.ended() {
                break;
            }
            match line.and_then(|line| envelope::read(&line)) {
                Ok(message) => self.hear(message, events),
                Err(violation) => self.end(State::Broken(violation)),
            }
        }
    }

    fn hear(&mut self, message: Message, events: &mut Vec<Event>) {
        match message {
            _ if self.state == State::Greeting => self.reply(message),
            Message::Answer { id, answer } => events.extend(self.settle(id, answer)),
            Message::Request { id, method, params } => {
                events.extend(self.asked(id, &method, &params));
            }
            Message::Notification { method, params } => {
                events.extend(self.notified(&method, &params));
            }
        }
    }

    /// Before its reply to `hello` a plugin sends nothing else.
    fn reply(&mut self, message: Message) {
        match message {
            Message::Answer { id, answer } if self.open.remove(&id) => self.greeted(answer),
            _ => self.end(State::Broken(Violation::OutOfOrder)),
        }
    }

    /// An answer to one of the host's open requests. Any other is ignored.
    /// While `start` is unacknowledged it is the host's one open request.
    fn settle(&mut self, id: Id, answer: Result<Value, Fault>) -> Option<Event> {
        if !self.open.remove(&id) {
            return None;
        }
        if self.state == State::Unacknowledged {
            self.acknowledged(answer);
            return None;
        }
        Some(self.answered(id, answer))
    }

    /// Whether the plugin may send `method` now. If not, it has broken the
    /// contract and is ended.
    fn in_order(&mut self, method: &str) -> bool {
        let early = self.state == State::Unacknowledged && AFTER_START.contains(&method);
        if early {
            self.end(State::Broken(Violation::OutOfOrder));
        }
        !early
    }

    /// A plugin's request: a prompt, or one the host does not know.
    fn asked(&mut self, id: Id, method: &str, params: &Value) -> Option<Event> {
        let in_order = self.in_order(method);
        in_order.then(|| self.prompted(id, method, params))?
    }

    /// A `state` notice replaces the last, `ready` is passed on and
    /// `prompt-done` withdraws the open prompt. A `state` the host cannot
    /// read, and any other notification, is ignored.
    fn notified(&mut self, method: &str, params: &Value) -> Option<Event> {
        let in_order = self.in_order(method);
        if in_order && method != "state" {
            return self.signalled(method);
        }
        let stated = in_order && method == "state";
        let role = self.started.serving.role();
        let report = stated.then(|| report::read(params, role)).flatten()?;
        self.state = State::Loaded(report);
        Some(Event::Reported)
    }

    /// `hello` was answered. A plugin the host goes on with is sent
    /// `start` at once, and has from now to acknowledge it.
    fn greeted(&mut self, answer: Result<Value, Fault>) {
        if let Err(refusal) = hello::check(answer, &self.started) {
            return self.refuse(refusal);
        }
        self.state = State::Unacknowledged;
        self.give_up = self.now + START_WITHIN;
        let params = start::params(&self.started);
        self.send(envelope::request(self.last + 1, "start", &params));
    }

    /// `start` was answered: any result acknowledges it, and an error is a
    /// refusal whatever its code.
    fn acknowledged(&mut self, answer: Result<Value, Fault>) {
        match answer {
            Ok(_) => {
                self.state = State::Loaded(Report::Starting);
                self.life.loaded_at = Some(self.now);
            }
            Err(fault) => self.refuse(start::refused(fault, &self.started.name)),
        }
    }

    /// The plugin closed its output or no longer takes input.
    fn gone(&mut self) {
        let exited = match self.state {
            State::Greeting => State::NotLoaded(AtHello::Exited.into()),
            State::Unacknowledged => State::NotLoaded(AtStart::Exited.into()),
            _ => State::Exited,
        };
        self.end(exited);
    }

    fn ended(&self) -> bool {
        !matches!(
            self.state,
            State::Greeting | State::Unacknowledged | State::Loaded(_)
        )
    }

    /// The plugin crashed or broke the contract: it is killed at once.
    fn end(&mut self, state: State) {
        self.state = state;
        self.finish();
    }
}
