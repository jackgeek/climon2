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
    pub(crate) deaf: bool,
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
            deaf: false,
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

    /// Once it has acknowledged `start` it reads no more of its standard
    /// input.
    #[must_use]
    pub fn deaf(mut self) -> Self {
        self.deaf = true;
        self
    }
}
