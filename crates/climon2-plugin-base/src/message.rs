//! What a plugin says to its host: each message as the one line the
//! contract gives it, in order.
use crate::{Ask, Run, Stopping};
use serde::Serialize;
use serde_json::{Value, json};
use std::{collections::VecDeque, process::Command};

/// A code of the contract's closed list that a plugin may send.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Code {
    UnsupportedVersion,
    Unsupported,
    BadOptions,
    NotSignedIn,
    ProviderMissing,
    ProviderError,
    NotReady,
    Internal,
}

/// What is wrong: a code the host has a sentence for, and what the plugin
/// adds to it, for the user to read as the end of that sentence.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Trouble {
    pub code: Code,
    /// Never a secret, and never text that tells the user to pipe a script
    /// into a shell.
    pub message: String,
}

impl Trouble {
    pub fn new(code: Code, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

/// How the transport is doing. `Up` reports no addresses yet: the tickets
/// that bring a transport up give it theirs.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "kebab-case")]
pub enum State {
    Starting,
    SignInNeeded,
    Up,
    /// Not up, and the plugin goes on trying.
    Retrying(Trouble),
    /// Not up, and the plugin has given up.
    Failed(Trouble),
}

/// The id of a request the host waits for an answer to.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RequestId(pub(crate) i64);

/// The most candidates the contract lets one answer hold.
const MOST_CANDIDATES: usize = 4;

/// Somewhere the hub monitor can dial a relay itself.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Candidate {
    /// A DNS name, or an IP address without brackets.
    pub host: String,
    pub port: u16,
}

/// The host, to speak to, and the loop, to ask for runs of the provider's
/// program. What is said and asked is kept until the loop acts on it.
#[derive(Default)]
pub struct Host {
    said: Vec<u8>,
    asked: VecDeque<Ask>,
    runs: u64,
}

impl Host {
    /// Runs the provider's program as `command` says, whose program is a
    /// full path. It gets no input, and what it prints comes back as
    /// [`crate::Event::Printed`] and its end as [`crate::Event::Ended`],
    /// which is also how a program that cannot be started is told.
    ///
    /// The run ends with the transport at the latest: `stopping` says how
    /// it is asked to.
    pub fn run(&mut self, command: Command, stopping: Stopping) -> Run {
        self.runs += 1;
        let run = Run(self.runs);
        self.asked
            .push_back(Ask::Start(run, Box::new(command), stopping));
        run
    }

    /// Ends `run`, of which nothing more is told. One that has ended
    /// already is left alone.
    pub fn end(&mut self, run: Run) {
        self.asked.push_back(Ask::End(run));
    }

    /// Answers a [`crate::Resolve`] with where the relay can be dialled,
    /// best first. Past the contract's 4 the rest is left out.
    pub fn candidates(&mut self, request: RequestId, candidates: &[Candidate]) {
        let most = candidates.len().min(MOST_CANDIDATES);
        self.answer(request, json!({"candidates": candidates[..most]}));
    }

    /// Says, at the hub end, that a relay it could not answer for before is
    /// worth asking about again.
    pub fn ready(&mut self) {
        self.say(json!({"method": "ready"}));
    }

    /// Says how the transport is doing now. It replaces what was said last.
    pub fn state(&mut self, state: &State) {
        self.say(json!({"method": "state", "params": state}));
    }

    /// Answers `request` with what is wrong.
    pub fn refuse(&mut self, request: RequestId, trouble: &Trouble) {
        self.error(request, -32000, trouble);
    }

    /// Answers a request this plugin does not know.
    pub(crate) fn unknown(&mut self, request: RequestId) {
        let trouble = Trouble::new(Code::Unsupported, "Method not found");
        self.error(request, -32601, &trouble);
    }

    pub(crate) fn answer(&mut self, request: RequestId, result: Value) {
        self.say(json!({"id": request.0, "result": result}));
    }

    fn error(&mut self, request: RequestId, number: i64, trouble: &Trouble) {
        let data = json!({"code": trouble.code});
        let error = json!({"code": number, "message": trouble.message, "data": data});
        self.say(json!({"id": request.0, "error": error}));
    }

    fn say(&mut self, mut message: Value) {
        message["jsonrpc"] = "2.0".into();
        self.said.extend_from_slice(message.to_string().as_bytes());
        self.said.push(b'\n');
    }

    pub(crate) fn take(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.said)
    }

    pub(crate) fn asked(&mut self) -> Option<Ask> {
        self.asked.pop_front()
    }
}
