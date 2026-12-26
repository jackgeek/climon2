//! The plugin stand-in in its in-memory form: a transport plugin that
//! keeps the contract exactly, or breaks it in the one way a test names.
//! It is written from the contract and uses none of the host's code but
//! the [`Pipes`] it is reached through.
use climon2_plugin_host::{MOST_UNWRITTEN, Pipes, Read};
use serde_json::{Value, json};
use std::{cell::RefCell, io, rc::Rc};

/// What the stand-in does with `hello`.
#[derive(Clone, Debug)]
pub enum Hello {
    /// Replies as the contract says.
    Exact,
    /// Replies with this field of the result set to this value.
    With(&'static str, Value),
    /// Replies with this field of the result left out.
    Without(&'static str),
    /// Replies with these bytes and nothing else.
    Raw(Vec<u8>),
    /// Answers with this error code and message, then exits.
    Error(&'static str, &'static str),
    /// Never replies.
    Silent,
    /// Exits without a reply.
    Exits,
}

/// What the stand-in does with `start`.
#[derive(Clone, Copy, Debug)]
pub enum Start {
    /// Acknowledges at once.
    Exact,
    /// Does not acknowledge until [`StandIn::acknowledge`].
    Silent,
    /// Answers with this error code and message.
    Error(&'static str, &'static str),
    /// Exits without an acknowledgement.
    Exits,
}

/// What the stand-in does with `resolve`.
#[derive(Clone, Debug)]
pub enum Resolve {
    /// Offers the stored address as its one candidate.
    Exact,
    /// Answers with this as the result's `candidates`.
    Candidates(Value),
    /// Answers with this error code and message.
    Error(&'static str, &'static str),
    /// Does not answer until [`StandIn::offer`].
    Silent,
}

/// What the stand-in does when its host stops it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Stop {
    /// Takes down what it started and exits, at `stop`.
    Exact,
    /// Ignores `stop`, and does the same when its standard input closes.
    AtClose,
    /// Ignores both.
    Ignores,
}

#[derive(Debug)]
pub struct StandIn {
    name: &'static str,
    web: bool,
    link: Vec<&'static str>,
    hello: Hello,
    start: Start,
    /// The id of a `start` it has not answered.
    unacknowledged: Option<Value>,
    resolve: Resolve,
    /// Each `resolve` it has not answered, oldest first.
    unresolved: Vec<Value>,
    /// Every line the host wrote to it, whole.
    pub heard: Vec<String>,
    unread: Vec<u8>,
    output: Vec<u8>,
    exited: bool,
    pub killed: bool,
    stop: Stop,
    /// Whether a process it started is running.
    pub child: bool,
    /// Whether the host closed its standard input.
    pub closed: bool,
    /// What it wrote to its standard error and the host has not taken.
    errors: Vec<u8>,
    /// Whether it has stopped reading its standard input.
    stalled: bool,
}

impl StandIn {
    /// An exact plugin called `foo` that supports every role and end.
    pub fn exact() -> Self {
        Self {
            name: "foo",
            web: true,
            link: vec!["hub", "relay"],
            hello: Hello::Exact,
            start: Start::Exact,
            unacknowledged: None,
            resolve: Resolve::Exact,
            unresolved: Vec::new(),
            heard: Vec::new(),
            unread: Vec::new(),
            output: Vec::new(),
            exited: false,
            killed: false,
            stop: Stop::Exact,
            child: false,
            closed: false,
            errors: Vec::new(),
            stalled: false,
        }
    }

    pub fn supporting(mut self, web: bool, link: &[&'static str]) -> Self {
        (self.web, self.link) = (web, link.to_vec());
        self
    }

    pub fn hello(mut self, hello: Hello) -> Self {
        self.hello = hello;
        self
    }

    pub fn start(mut self, start: Start) -> Self {
        self.start = start;
        self
    }

    pub fn resolving(mut self, resolve: Resolve) -> Self {
        self.resolve = resolve;
        self
    }

    pub fn stop(mut self, stop: Stop) -> Self {
        self.stop = stop;
        self
    }

    /// It has started a process of its own, which it takes down when it
    /// stops as the contract says and leaves behind when it crashes.
    pub fn with_child(mut self) -> Self {
        self.child = true;
        self
    }

    /// Stops reading its standard input, and goes on running. What its
    /// host writes from now waits in the pipe.
    pub fn stall(&mut self) {
        self.stalled = true;
    }

    /// How many bytes its host has written that it has not read.
    pub fn unread(&self) -> usize {
        self.unread.len()
    }

    /// Writes `bytes` to its standard error, as they are.
    pub fn complain(&mut self, bytes: &[u8]) {
        self.errors.extend_from_slice(bytes);
    }

    /// Takes down what it started, then exits.
    fn leave(&mut self) {
        self.child = false;
        self.exit();
    }

    /// Writes `bytes` to its standard output, as they are.
    pub fn say(&mut self, bytes: &[u8]) {
        self.output.extend_from_slice(bytes);
    }

    /// Writes `message` as one line.
    pub fn send(&mut self, message: &Value) {
        self.say(format!("{message}\n").as_bytes());
    }

    /// Sends the notification `method` with `params`.
    pub fn notify(&mut self, method: &str, params: &Value) {
        self.send(&json!({"jsonrpc": "2.0", "method": method, "params": params}));
    }

    /// Sends the request `method` with `params`, as its own request `id`.
    pub fn request(&mut self, id: i64, method: &str, params: &Value) {
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
    }

    /// Acknowledges the `start` it left unanswered.
    pub fn acknowledge(&mut self) {
        let id = self.unacknowledged.take().unwrap();
        self.send(&json!({"jsonrpc": "2.0", "id": id, "result": {}}));
    }

    /// Answers the oldest `resolve` it left unanswered with `candidates`.
    pub fn offer(&mut self, candidates: &Value) {
        let id = self.unresolved.remove(0);
        self.send(&json!({"jsonrpc": "2.0", "id": id, "result": {"candidates": candidates}}));
    }

    fn resolves(&mut self, id: &Value, params: &Value) {
        self.unresolved.push(id.clone());
        match self.resolve.clone() {
            Resolve::Exact => {
                let stored = params["address"].as_str().unwrap();
                let (host, port) = stored.rsplit_once(':').unwrap();
                let port: u16 = port.parse().unwrap();
                self.offer(&json!([{"host": host, "port": port}]));
            }
            Resolve::Candidates(candidates) => self.offer(&candidates),
            Resolve::Error(code, message) => {
                self.unresolved.pop();
                self.error(id, code, message);
            }
            Resolve::Silent => {}
        }
    }

    fn error(&mut self, id: &Value, code: &str, message: &str) {
        self.send(&json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": {"code": -32000, "message": message, "data": {"code": code}},
        }));
    }

    fn started(&mut self, id: &Value) {
        self.unacknowledged = Some(id.clone());
        match self.start {
            Start::Exact => self.acknowledge(),
            Start::Silent => {}
            Start::Error(code, message) => self.error(id, code, message),
            Start::Exits => self.exit(),
        }
    }

    pub fn exit(&mut self) {
        self.exited = true;
    }

    fn hears(&mut self, line: &str) {
        self.heard.push(line.to_owned());
        let message: Value = serde_json::from_str(line).unwrap();
        let (id, method) = (&message["id"], message["method"].as_str());
        match method {
            Some("hello") => self.greet(id),
            Some("start") => self.started(id),
            Some("resolve") if message["params"]["relay"].is_string() => {
                self.resolves(id, &message["params"]);
            }
            Some("stop") if self.stop == Stop::Exact => self.leave(),
            Some(_) if id.is_i64() => self.send(&json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": {
                    "code": -32601,
                    "message": "Method not found",
                    "data": {"code": "unsupported"},
                },
            })),
            _ => {}
        }
    }

    fn greet(&mut self, id: &Value) {
        let mut result = json!({
            "version": 1,
            "name": self.name,
            "web": self.web,
            "link": self.link,
            "capabilities": [],
        });
        match self.hello.clone() {
            Hello::Exact => {}
            Hello::With(field, value) => result[field] = value,
            Hello::Without(field) => {
                result.as_object_mut().unwrap().remove(field);
            }
            Hello::Raw(bytes) => return self.say(&bytes),
            Hello::Error(code, message) => {
                self.error(id, code, message);
                return self.exit();
            }
            Hello::Silent => return,
            Hello::Exits => return self.exit(),
        }
        self.send(&json!({"jsonrpc": "2.0", "id": id, "result": result}));
    }
}

/// Pipes in memory, in place of a process: one end of a [`StandIn`] the
/// test holds the other end of. They keep the contract of [`Pipes`]: a
/// write never waits, and one that would leave more than the bound unread
/// gives an error.
pub struct Memory(pub Rc<RefCell<StandIn>>);

impl Pipes for Memory {
    fn write(&mut self, line: &[u8]) -> io::Result<()> {
        let mut plugin = self.0.borrow_mut();
        assert!(!plugin.closed, "the host wrote to an input it had closed");
        if plugin.exited || plugin.killed {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        if plugin.stalled && plugin.unread.len() + line.len() > MOST_UNWRITTEN {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        plugin.unread.extend_from_slice(line);
        if plugin.stalled {
            return Ok(());
        }
        while let Some(end) = plugin.unread.iter().position(|&byte| byte == b'\n') {
            let line: Vec<u8> = plugin.unread.drain(..=end).collect();
            plugin.hears(std::str::from_utf8(&line).unwrap());
        }
        Ok(())
    }

    fn read(&mut self) -> Read {
        let mut plugin = self.0.borrow_mut();
        assert!(!plugin.killed, "the host read from a plugin it had killed");
        if !plugin.output.is_empty() {
            return Read::Bytes(std::mem::take(&mut plugin.output));
        }
        if plugin.exited {
            Read::Closed
        } else {
            Read::Nothing
        }
    }

    fn kill(&mut self) {
        let mut plugin = self.0.borrow_mut();
        assert!(!plugin.killed, "the host killed a plugin twice");
        plugin.killed = true;
        plugin.child = false;
    }

    fn close(&mut self) {
        let mut plugin = self.0.borrow_mut();
        assert!(!plugin.closed, "the host closed an input twice");
        plugin.closed = true;
        if plugin.stop != Stop::Ignores {
            plugin.leave();
        }
    }

    fn diagnostics(&mut self) -> Read {
        let mut plugin = self.0.borrow_mut();
        assert!(!plugin.killed, "the host read from a plugin it had killed");
        if plugin.errors.is_empty() {
            Read::Nothing
        } else {
            Read::Bytes(std::mem::take(&mut plugin.errors))
        }
    }
}
