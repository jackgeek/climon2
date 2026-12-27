//! What a plugin says to its host: each message as the one line the
//! contract gives it, in order.
use crate::{Ask, Prompt, Reply, Run, Show, Stopping, Typing, prompt::Kind};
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

/// How the transport is doing.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "kebab-case")]
pub enum State {
    Starting,
    /// The whole plugin waits for its user to sign in to its provider.
    SignInNeeded {
        /// Why, when it is not for the user to sign in. The host of
        /// contract version 1 does not show it: a prompt does.
        #[serde(skip_serializing_if = "Option::is_none")]
        message: Option<String>,
    },
    /// Up, with no address to report: a hub end has none.
    Up,
    /// Up at the relay end, with where a hub monitor can dial the relay.
    #[serde(rename = "up")]
    UpAt {
        addresses: Vec<Candidate>,
    },
    /// Up in the web role, with where a browser reaches the web monitor.
    #[serde(rename = "up")]
    UpOn {
        addresses: Vec<WebAddress>,
    },
    /// Not up, and the plugin goes on trying.
    Retrying(Trouble),
    /// Not up, and the plugin has given up.
    Failed(Trouble),
}

/// Where a browser reaches the web monitor, with the two facts about it that
/// the user is told. Neither has a default: each plugin says what is so.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct WebAddress {
    /// `https://`, a host's name and an optional port, and nothing more.
    pub origin: String,
    #[serde(flatten)]
    pub reads: Reads,
    pub reach: Reach,
}

/// Who can read what is sent through an address.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(tag = "reads", content = "provider", rename_all = "kebab-case")]
pub enum Reads {
    /// The user's own devices only.
    Devices,
    /// The provider of this name, which can change it too.
    Provider(String),
}

/// Who can reach an address.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Reach {
    /// Those the provider lets in, as the user told it to.
    Gated,
    /// Anyone who knows the address.
    Open,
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
    /// How many requests it has made of the host.
    requests: i64,
    /// The prompt the host has not answered, which no other replaced.
    open: Option<(Prompt, Kind)>,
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

    /// Has the host show its user `show`. What becomes of it comes back as
    /// [`crate::Event::Answered`], with no deadline: the user may take
    /// hours. A plugin has one prompt, so this withdraws the one open.
    pub fn show(&mut self, show: &Show) -> Prompt {
        self.prompt(Kind::Show, "show", json!(show))
    }

    /// Has the host ask its user for one line, which comes back as
    /// [`crate::Event::Answered`]. It withdraws the prompt that is open.
    pub fn ask(&mut self, text: &str, typing: Typing) -> Prompt {
        let hidden = typing == Typing::Hidden;
        let params = json!({"text": text, "hidden": hidden});
        self.prompt(Kind::Ask, "ask", params)
    }

    /// Withdraws `prompt`, which is not needed any more. Nothing more is
    /// told of it. One that is over already is left alone.
    pub fn withdraw(&mut self, prompt: Prompt) {
        if self.open.is_some_and(|(open, _)| open == prompt) {
            self.open = None;
            self.say(json!({"method": "prompt-done"}));
        }
    }

    fn prompt(&mut self, kind: Kind, method: &str, params: Value) -> Prompt {
        if let Some((open, _)) = self.open {
            self.withdraw(open);
        }
        self.requests += 1;
        let prompt = Prompt(self.requests);
        self.open = Some((prompt, kind));
        self.say(json!({"id": prompt.0, "method": method, "params": params}));
        prompt
    }

    /// The host's answer to the request `id`: what it says of the open
    /// prompt, or nothing when it answers one that was withdrawn.
    pub(crate) fn answered(
        &mut self,
        id: i64,
        result: Option<Value>,
        error: Option<&Value>,
    ) -> Option<(Prompt, Reply)> {
        let (prompt, kind) = self.open.filter(|(open, _)| open.0 == id)?;
        self.open = None;
        Some((prompt, Reply::read(kind, result, error)))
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
