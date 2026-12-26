//! One started plugin, as its host talks to it (#905). The host's loop
//! calls [`Host::turn`] with the time it read from its own clock; nothing
//! here reads a clock, waits or starts anything.
use crate::{
    Lines, NotLoaded, Pipes, Read, Refusal, Started, Violation,
    envelope::{self, Fault, Id, Message},
    hello,
};
use serde::Serialize;
use serde_json::Value;
use std::{collections::BTreeSet, time::Duration};

/// How long a plugin has to answer `hello` (#905, item 11).
pub const HELLO_WITHIN: Duration = Duration::from_secs(10);

/// Where the host is with its plugin. All but the first two are ends: the
/// plugin has been killed, and the host reads and writes nothing more.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum State {
    /// `hello` is sent and not yet answered.
    Greeting,
    /// The first exchange was accepted.
    Loaded,
    /// Stopped at the first exchange: a warning, never retried by itself.
    NotLoaded(Refusal),
    /// It broke the contract, which the host treats as a crash.
    Broken(Violation),
    /// It went away after it was loaded.
    Exited,
}

/// What a turn tells the host's own code.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// The plugin answered the request the host sent as `id`.
    Answered {
        id: Id,
        answer: Result<Value, Fault>,
    },
}

pub struct Host<P> {
    pipes: P,
    started: Started,
    lines: Lines,
    state: State,
    /// When the host stops waiting for the reply to `hello`.
    give_up: Duration,
    /// The last id the host gave a request.
    last: Id,
    /// The host's requests that have no answer yet.
    open: BTreeSet<Id>,
}

impl<P: Pipes> Host<P> {
    /// Sends `hello` to the plugin behind `pipes`, at the time `now`.
    pub fn open(pipes: P, started: Started, now: Duration) -> Self {
        let mut host = Self {
            pipes,
            lines: Lines::default(),
            state: State::Greeting,
            give_up: now + HELLO_WITHIN,
            last: 0,
            open: BTreeSet::new(),
            started,
        };
        host.ask("hello", &hello::params(host.started.role));
        host
    }

    pub fn state(&self) -> &State {
        &self.state
    }

    /// Reads what the plugin has written and acts on it, then on the time
    /// `now`. Each call reads the pipe once.
    pub fn turn(&mut self, now: Duration) -> Vec<Event> {
        let mut events = Vec::new();
        if self.ended() {
            return events;
        }
        match self.pipes.read() {
            Read::Bytes(bytes) => self.read(&bytes, &mut events),
            Read::Nothing => {}
            Read::Closed => self.gone(),
        }
        if self.state == State::Greeting && now >= self.give_up {
            self.end(State::NotLoaded(NotLoaded::NoAnswer.into()));
        }
        events
    }

    /// Asks the loaded plugin `method`, giving the id its answer will have.
    /// A plugin that is not loaded is asked nothing.
    pub fn request(&mut self, method: &str, params: &Value) -> Option<Id> {
        (self.state == State::Loaded).then(|| self.ask(method, params))
    }

    fn ask<A: Serialize>(&mut self, method: &str, params: &A) -> Id {
        self.last += 1;
        self.open.insert(self.last);
        self.write(&envelope::request(self.last, method, params));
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
        match (&self.state, message) {
            (State::Greeting, Message::Answer { id, answer }) if self.open.remove(&id) => {
                self.greeted(answer);
            }
            // Before its reply to `hello` a plugin sends nothing else.
            (State::Greeting, _) => self.end(State::Broken(Violation::OutOfOrder)),
            // No request of a plugin's is known yet, and no notification.
            (_, Message::Request { id }) => self.write(&envelope::not_found(id)),
            (_, Message::Notification) => {}
            (_, Message::Answer { id, answer }) => {
                if self.open.remove(&id) {
                    events.push(Event::Answered { id, answer });
                }
            }
        }
    }

    fn greeted(&mut self, answer: Result<Value, Fault>) {
        match hello::check(answer, &self.started) {
            Ok(()) => self.state = State::Loaded,
            Err(refusal) => self.end(State::NotLoaded(refusal)),
        }
    }

    /// The plugin closed its output or no longer takes input.
    fn gone(&mut self) {
        let exited = match self.state {
            State::Greeting => State::NotLoaded(NotLoaded::Exited.into()),
            _ => State::Exited,
        };
        self.end(exited);
    }

    fn ended(&self) -> bool {
        !matches!(self.state, State::Greeting | State::Loaded)
    }

    fn end(&mut self, state: State) {
        self.state = state;
        self.pipes.kill();
    }
}
