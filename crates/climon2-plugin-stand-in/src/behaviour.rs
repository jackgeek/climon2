//! What a plugin stand-in does: the contract exactly, or with the one
//! defect its test names. A test queues one for each start it expects.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// What the stand-in does with `hello`.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub enum Hello {
    /// Replies as the contract says, under the name of its own file.
    #[default]
    Exact,
    /// Replies with this field of the result set to this value.
    With(String, Value),
    /// Replies with this field of the result left out.
    Without(String),
    /// Replies with these bytes and nothing else.
    Raw(Vec<u8>),
    /// Answers with this error code and message, then exits.
    Error(String, String),
    /// Never replies.
    Silent,
    /// Exits without a reply.
    Exits,
}

/// What the stand-in does with `start`.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub enum Start {
    /// Acknowledges at once.
    #[default]
    Exact,
    /// Does not acknowledge until its test says so.
    Silent,
    /// Answers with this error code and message.
    Error(String, String),
    /// Exits without an acknowledgement.
    Exits,
}

/// What the stand-in does with `resolve`.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub enum Resolve {
    /// Offers the stored address as its one candidate.
    #[default]
    Exact,
    /// Answers with this as the result's `candidates`.
    Candidates(Value),
    /// Answers with this error code and message.
    Error(String, String),
    /// Does not answer until its test says so.
    Silent,
}

/// What the stand-in does when its host stops it.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub enum Stop {
    /// Takes down what it started and exits, at `stop`.
    #[default]
    Exact,
    /// Ignores `stop`, and does the same when its standard input closes.
    AtClose,
    /// Ignores both.
    Ignores,
}

/// One start of a plugin stand-in.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Behaviour {
    pub(crate) web: bool,
    pub(crate) link: Vec<String>,
    pub(crate) hello: Hello,
    pub(crate) start: Start,
    pub(crate) resolve: Resolve,
    pub(crate) stop: Stop,
    pub(crate) child: bool,
    pub(crate) shares_output: bool,
    pub(crate) pries: bool,
    pub(crate) breaks_away: bool,
    pub(crate) deaf: bool,
    pub(crate) options: Option<Vec<String>>,
    pub(crate) defect: Option<Defect>,
}

/// A defect that is one small thing, named for what the stand-in does
/// wrong. It keeps the rest of the contract.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum Defect {
    /// Picks version 1 whatever versions `hello` offers.
    PicksAnyVersion,
    /// Refuses a `hello` that holds a field it does not know.
    RefusesNewFields,
    /// Answers a request it does not know with a result.
    AnswersEveryRequest,
    /// Answers a request it does not know with the right code and a number
    /// of its own.
    NumbersItsOwnWay,
    /// Exits at a notification it does not know.
    ExitsAtNewNotification,
    /// Sends a `state` before it answers `start`.
    StatesFirst,
    /// Hangs once it has read `stop`, its standard input closed or not.
    HangsAtStop,
    /// Goes on when its standard input closes with no `stop` before it.
    OutlivesItsInput,
    /// Starts a process of its own and leaves it behind when it exits.
    LeavesAProcess,
}

/// What a stand-in does when it is run with no `serve`.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub enum ByHand {
    /// Prints one line that says what it is, and exits.
    #[default]
    Explains,
    /// Prints that line to its standard error, and exits.
    ExplainsOnError,
    /// Prints two lines, and exits.
    Rambles,
    /// Serves, as it does when a host starts it.
    Serves,
    /// Does nothing until its test makes it exit ([`crate::Run::crash`]);
    /// then it prints the line first.
    Stays,
}

impl Behaviour {
    /// An exact plugin that supports every role and end.
    pub fn exact() -> Self {
        Self {
            web: true,
            link: vec!["hub".to_owned(), "relay".to_owned()],
            hello: Hello::Exact,
            start: Start::Exact,
            resolve: Resolve::Exact,
            stop: Stop::Exact,
            child: false,
            shares_output: false,
            pries: false,
            breaks_away: false,
            deaf: false,
            options: None,
            defect: None,
        }
    }

    /// It says it supports these roles and ends, whatever its metadata
    /// file says.
    #[must_use]
    pub fn supporting(mut self, web: bool, link: &[&str]) -> Self {
        self.web = web;
        self.link = link.iter().map(|&end| end.to_owned()).collect();
        self
    }

    #[must_use]
    pub fn hello(mut self, hello: Hello) -> Self {
        self.hello = hello;
        self
    }

    #[must_use]
    pub fn start(mut self, start: Start) -> Self {
        self.start = start;
        self
    }

    #[must_use]
    pub fn resolving(mut self, resolve: Resolve) -> Self {
        self.resolve = resolve;
        self
    }

    #[must_use]
    pub fn stop(mut self, stop: Stop) -> Self {
        self.stop = stop;
        self
    }

    /// It starts a process of its own before it reads anything. It takes
    /// that process down when it stops as the contract says, and leaves it
    /// behind when it crashes or ignores its host. The process itself
    /// obeys nobody: only a kill ends it.
    #[must_use]
    pub fn with_child(mut self) -> Self {
        self.child = true;
        self
    }

    /// As [`Behaviour::with_child`], and the process it starts holds the
    /// stand-in's standard output open for as long as it runs.
    #[must_use]
    pub fn sharing_output(mut self) -> Self {
        self.shares_output = true;
        self.with_child()
    }

    /// On Windows it writes [`crate::PRIED`] to its console's screen and
    /// reads what is typed there ([`crate::Run::typed`]), and so does the
    /// process it starts.
    #[must_use]
    pub fn prying(mut self) -> Self {
        self.pries = true;
        self
    }

    /// On Windows it asks for the process it starts to be in no job of its
    /// own. When that is refused ([`crate::Run::wait_until_held_in`]) it
    /// starts it like any other.
    #[must_use]
    pub fn breaking_away(mut self) -> Self {
        self.breaks_away = true;
        self.with_child()
    }

    /// Once it has acknowledged `start` it reads no more of its standard
    /// input.
    #[must_use]
    pub fn deaf(mut self) -> Self {
        self.deaf = true;
        self
    }

    /// It knows these options alone, and refuses any other as the contract
    /// says. One that is not told its options takes whatever it is given.
    #[must_use]
    pub fn knowing(mut self, options: &[&str]) -> Self {
        self.options = Some(options.iter().map(|&key| key.to_owned()).collect());
        self
    }

    #[must_use]
    pub fn with(mut self, defect: Defect) -> Self {
        self.defect = Some(defect);
        self
    }
}
