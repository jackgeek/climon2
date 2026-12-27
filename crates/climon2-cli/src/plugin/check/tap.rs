//! The checker's place between the host's own code and a plugin: a started
//! plugin whose lines pass through here. The host writes what it writes to
//! every plugin and judges what comes back; a [`Script`] changes, adds or
//! withholds a line on its way, and [`Seen`] keeps what the host does not
//! say of the plugin. The host's code has nothing in it for this: a
//! [`Script`] can exist only in this command.
use climon2_plugin_host::{Files, Launch, Lines, Pipes, Program, Programs, Read};
use serde_json::{Value, json};
use std::{cell::RefCell, io, rc::Rc};

/// A contract version no plugin knows.
const NO_VERSION: u32 = 4_000_000_000;

/// The host's own number for a prompt outside its form, which it answers a
/// plugin with and tells its caller nothing of.
const INVALID_PARAMS: i64 = -32602;

/// The option no plugin has, a field and two methods the contract will
/// never have.
pub const UNKNOWN_OPTION: &str = "climon2-check-unknown-option";
const UNKNOWN_FIELD: &str = "climon2-check-unknown-field";
const UNKNOWN_REQUEST: &str = "climon2-check-unknown-request";
const UNKNOWN_NOTIFICATION: &str = "climon2-check-unknown-notification";

/// What reaches the plugin in place of one line of the host's: that line,
/// another, or nothing.
type Change = fn(&[u8]) -> Vec<u8>;

/// What one run of the plugin is told, as changes to what the host says.
/// Unless a script is about `start`, no `start` reaches the plugin, so it
/// has no reason to begin anything.
#[derive(Clone, Copy)]
pub struct Script {
    hello: Change,
    start: Change,
    stop: Change,
}

impl Script {
    /// `hello` and `stop` as the host says them.
    pub const PLAIN: Self = Self {
        hello: as_said,
        start: withheld,
        stop: as_said,
    };
    /// All as the host says it, `start` with the user's options too: the
    /// plugin begins in earnest (#2436).
    pub const LIVE: Self = Self {
        start: as_said,
        ..Self::PLAIN
    };
    /// `hello` offers only a version the plugin cannot know.
    pub const OTHER_VERSIONS: Self = Self {
        hello: other_versions,
        ..Self::PLAIN
    };
    /// `hello` holds fields the plugin does not know.
    pub const NEW_FIELDS: Self = Self {
        hello: new_fields,
        ..Self::PLAIN
    };
    /// A request the plugin does not know, in the place of `start` and
    /// with its id, so the host reads the answer as it reads that one's.
    pub const NEW_REQUEST: Self = Self {
        start: new_request,
        ..Self::PLAIN
    };
    /// A notification the plugin does not know, and then that request.
    pub const NEW_NOTIFICATION: Self = Self {
        start: new_notification,
        ..Self::PLAIN
    };
    /// `start` with one option, which the plugin does not know. None of
    /// the user's own reaches it.
    pub const UNKNOWN_OPTION: Self = Self {
        start: unknown_option,
        ..Self::PLAIN
    };
    /// Standard input closes with no `stop` before it.
    pub const NO_STOP: Self = Self {
        stop: withheld,
        ..Self::PLAIN
    };

    /// What the plugin gets in place of the host's `line`.
    fn told(&self, line: &[u8]) -> Vec<u8> {
        let changes = [
            ("hello", self.hello),
            ("start", self.start),
            ("stop", self.stop),
        ];
        let method = &message(line)["method"];
        let change = changes.iter().find(|(name, _)| method == name);
        change.map_or_else(|| line.to_vec(), |(_, change)| change(line))
    }
}

fn as_said(line: &[u8]) -> Vec<u8> {
    line.to_vec()
}

fn withheld(_line: &[u8]) -> Vec<u8> {
    Vec::new()
}

fn other_versions(line: &[u8]) -> Vec<u8> {
    let mut hello = message(line);
    hello["params"]["versions"] = json!([NO_VERSION]);
    written(&hello)
}

fn new_fields(line: &[u8]) -> Vec<u8> {
    let mut hello = message(line);
    hello[UNKNOWN_FIELD] = json!({"a": [1]});
    hello["params"][UNKNOWN_FIELD] = json!(true);
    written(&hello)
}

fn new_request(line: &[u8]) -> Vec<u8> {
    let id = &message(line)["id"];
    written(&json!({"jsonrpc": "2.0", "id": id, "method": UNKNOWN_REQUEST, "params": {}}))
}

fn new_notification(line: &[u8]) -> Vec<u8> {
    let notification = json!({"jsonrpc": "2.0", "method": UNKNOWN_NOTIFICATION, "params": {}});
    [written(&notification), new_request(line)].concat()
}

fn unknown_option(line: &[u8]) -> Vec<u8> {
    let mut start = message(line);
    start["params"]["options"] = json!({UNKNOWN_OPTION: true});
    written(&start)
}

/// The message on `line`, or null when it is none.
fn message(line: &[u8]) -> Value {
    serde_json::from_slice(line).unwrap_or_default()
}

fn written(message: &Value) -> Vec<u8> {
    format!("{message}\n").into_bytes()
}

/// A plugin's answer to a request, as far as the host's reading of it
/// leaves something out: the number and the code of an error.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Answer {
    Result,
    Error {
        number: Option<i64>,
        code: Option<String>,
    },
}

impl Answer {
    /// The answer on `line`, unless that is another message or none.
    fn on(line: &str) -> Option<Self> {
        let message = message(line.as_bytes());
        let error = &message["error"];
        if error.is_object() {
            return Some(Self::Error {
                number: error["code"].as_i64(),
                code: error["data"]["code"].as_str().map(str::to_owned),
            });
        }
        message.get("result").map(|_| Self::Result)
    }
}

/// What one run of the plugin did beside what the host says of it.
#[derive(Default)]
pub struct Seen {
    lines: Lines,
    /// Its last answer.
    pub answer: Option<Answer>,
    /// Its last message, or null for a line that is none: a live run looks
    /// here for what the host passes over in silence.
    pub said: Option<Value>,
    /// Why the host refused its last prompt as out of form, in the host's
    /// own words.
    pub refused: Option<String>,
    /// Whether more of what it wrote waits to be read.
    pub more: bool,
    /// Whether the host has closed its standard input, and so waits for
    /// its exit.
    pub closing: bool,
    /// Whether it exited by itself: the host reads the closing of its
    /// standard output as that.
    pub exited: bool,
    /// How many processes it left running when it exited.
    pub left: Option<io::Result<usize>>,
}

impl Seen {
    fn read(&mut self, bytes: &[u8]) {
        for line in self.lines.push(bytes).into_iter().flatten() {
            self.answer = Answer::on(&line).or(self.answer.take());
            self.said = Some(message(line.as_bytes()));
        }
    }

    /// Notes what a look at the plugin's standard output gave.
    fn took(&mut self, read: &Read) {
        match read {
            Read::Bytes(bytes) => self.read(bytes),
            Read::Closed => self.exited = true,
            Read::Nothing => {}
        }
    }

    /// Notes what the host tells the plugin on `line`.
    fn told(&mut self, line: &[u8]) {
        let error = &message(line)["error"];
        if error["code"] == INVALID_PARAMS {
            self.refused = error["message"].as_str().map(str::to_owned);
        }
    }
}

/// Starts a plugin as the host does, with the checker in between.
pub struct Tapped {
    pub programs: Programs,
    pub script: Script,
    /// Whether the host gets the plugin's lines one at a time, so that its
    /// caller sees what each one changes and not only the last.
    pub by_line: bool,
    pub seen: Rc<RefCell<Seen>>,
}

impl Launch for Tapped {
    type Pipes = Tap;

    fn launch(&mut self, files: &Files) -> io::Result<Tap> {
        Ok(Tap {
            program: self.programs.launch(files)?,
            script: self.script,
            by_line: self.by_line,
            held: Vec::new(),
            seen: self.seen.clone(),
        })
    }
}

pub struct Tap {
    program: Program,
    script: Script,
    by_line: bool,
    /// What the plugin wrote and the host has not been given.
    held: Vec<u8>,
    seen: Rc<RefCell<Seen>>,
}

impl Tap {
    /// What the plugin wrote, up to the end of its first line, read anew
    /// only once all that was read before has been given.
    fn next_line(&mut self) -> Read {
        if self.held.is_empty() {
            match self.program.read() {
                Read::Bytes(bytes) => self.held = bytes,
                none => return none,
            }
        }
        let end = self.held.iter().position(|byte| *byte == b'\n');
        let end = end.map_or(self.held.len(), |at| at + 1);
        let line = self.held.drain(..end).collect();
        self.seen.borrow_mut().more = !self.held.is_empty();
        Read::Bytes(line)
    }
}

impl Pipes for Tap {
    fn write(&mut self, line: &[u8]) -> io::Result<()> {
        self.seen.borrow_mut().told(line);
        self.program.write(&self.script.told(line))
    }

    fn read(&mut self) -> Read {
        let read = match self.by_line {
            true => self.next_line(),
            false => self.program.read(),
        };
        self.seen.borrow_mut().took(&read);
        read
    }

    /// The host kills every plugin in the end. What one that exited left
    /// behind still runs at this moment.
    fn kill(&mut self) {
        let mut seen = self.seen.borrow_mut();
        if seen.exited {
            seen.left = Some(self.program.left_running());
        }
        self.program.kill();
    }

    fn close(&mut self) {
        self.seen.borrow_mut().closing = true;
        self.program.close();
    }

    fn diagnostics(&mut self) -> Read {
        self.program.diagnostics()
    }
}
