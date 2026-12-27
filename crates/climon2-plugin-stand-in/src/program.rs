//! The installed program: a transport plugin that keeps the contract, or
//! breaks it as its test says, and tells that test how it was run and what
//! its host wrote. It is written from the contract and uses none of the
//! host's code. It has no timer: it acts when its host or its test says
//! something, and ends when its test is gone.

use crate::{
    Behaviour, ByHand, Defect, Hello, Resolve, Start, Stop, console,
    wire::{self, ChildStarted, FromProgram, Started, ToProgram},
};
use serde_json::{Value, json};
use std::{
    env,
    ffi::OsString,
    fs,
    io::{self, BufRead, BufReader, Write},
    net::TcpStream,
    path::Path,
    process::{self, Child, Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Sender},
    },
    thread,
};

/// The one argument a host starts a plugin with.
const SERVE: &str = "serve";

/// The argument that makes this program the process a stand-in started.
const CHILD: &str = "child";

/// The same, for one that pries as the stand-in does.
const PRYING_CHILD: &str = "prying-child";

/// What every plugin's file is named by, before its name.
const PREFIX: &str = "climon2-transport-";

/// The exit code of a stand-in that cannot reach its test.
const NO_TEST: i32 = 125;

/// Runs the program, as its arguments say.
pub fn run() -> ! {
    let descriptors = descriptors();
    let mut arguments = env::args_os();
    let program = arguments.next().unwrap_or_default();
    let arguments: Vec<String> = arguments.map(|argument| lossy(&argument)).collect();
    if let [role, address, parent] = &arguments[..]
        && [CHILD, PRYING_CHILD].contains(&role.as_str())
    {
        child(address, parent, role == PRYING_CHILD);
    }
    let name = name(&program);
    let Some((test, address)) = test() else {
        outside(&name, &arguments);
    };
    let started = Started {
        pid: process::id(),
        program: Path::new(&program).to_owned(),
        environment: env::vars_os()
            .map(|(name, value)| (lossy(&name), lossy(&value)))
            .collect(),
        working_directory: env::current_dir().unwrap_or_default(),
        descriptors,
        console: console::own(),
        arguments,
    };
    wire::send(&test, &FromProgram::Run(started.clone()));
    let mut told = BufReader::new(wire::second(&test));
    let behaviour = match wire::receive(&mut told) {
        Some(ToProgram::Behave(behaviour)) => behaviour,
        Some(ToProgram::ByHand(does)) => run_by_hand(&name, does, &mut told),
        _ => process::exit(NO_TEST),
    };
    let plugin = Plugin {
        name,
        behaviour: *behaviour,
        test,
        address,
        child: None,
        hung: false,
        unacknowledged: None,
        unresolved: Vec::new(),
        deaf: Arc::new(AtomicBool::new(false)),
    };
    plugin.serve(told)
}

fn lossy(text: &OsString) -> String {
    text.to_string_lossy().into_owned()
}

/// The plugin this program was run as: its file's name without what every
/// plugin's file has.
fn name(program: &OsString) -> String {
    let file = Path::new(program).file_stem().unwrap_or_default();
    let file = file.to_string_lossy();
    file.strip_prefix(PREFIX).unwrap_or(&file).to_owned()
}

/// The test that installed this program, and its address.
fn test() -> Option<(TcpStream, String)> {
    let program = env::current_exe().ok()?.canonicalize().ok()?;
    let address = fs::read_to_string(wire::address_file(&program)).ok()?;
    let test = TcpStream::connect(&address).ok()?;
    Some((test, address))
}

/// Run by no test. It is a plugin all the same, and says so.
fn outside(name: &str, arguments: &[String]) -> ! {
    if arguments == [SERVE] {
        eprintln!("{PREFIX}{name} is the plugin stand-in of climon2's tests: no test runs it");
        process::exit(NO_TEST);
    }
    explain(name)
}

/// Run any other way than by a host, a plugin prints one line saying what
/// it is, and exits (#905, item 43).
fn explain(name: &str) -> ! {
    println!("{PREFIX}{name} is a climon2 transport plugin: climon2 starts it.");
    process::exit(2)
}

/// Run by its test with no `serve`, it does as its test says.
fn run_by_hand(name: &str, does: ByHand, told: &mut BufReader<TcpStream>) -> ! {
    match does {
        ByHand::Explains | ByHand::Serves => {}
        ByHand::ExplainsOnError => {
            eprintln!("{PREFIX}{name} is a climon2 transport plugin: climon2 starts it.");
            process::exit(2)
        }
        ByHand::Rambles => println!("Welcome!"),
        ByHand::Stays => {
            while let Some(command) = wire::receive::<ToProgram>(told) {
                if matches!(command, ToProgram::Crash) {
                    break;
                }
            }
        }
    }
    explain(name)
}

/// The descriptors this process has, asked before it opens any.
#[cfg(unix)]
fn descriptors() -> Option<Vec<u32>> {
    use std::os::fd::AsRawFd;
    // The listing takes the lowest free number, as this file does first.
    let listing = fs::File::open("/dev/null").ok()?.as_raw_fd();
    let mut numbers: Vec<u32> = fs::read_dir("/dev/fd")
        .ok()?
        .filter_map(|entry| entry.ok()?.file_name().to_str()?.parse().ok())
        .filter(|&number| i64::from(number) != i64::from(listing))
        .collect();
    numbers.sort_unstable();
    Some(numbers)
}

#[cfg(not(unix))]
fn descriptors() -> Option<Vec<u32>> {
    None
}

/// The process a stand-in started. It obeys nobody: it stays until it is
/// killed, or until its test is gone.
fn child(address: &str, parent: &str, pries: bool) -> ! {
    let Ok(test) = TcpStream::connect(address) else {
        process::exit(NO_TEST);
    };
    let of = parent.parse().unwrap_or_default();
    let started = ChildStarted {
        of,
        pid: process::id(),
        console: console::own(),
    };
    if pries {
        pry(&test);
    }
    wire::send(&test, &FromProgram::Child(started));
    let mut told = BufReader::new(wire::second(&test));
    while let Some(command) = wire::receive::<ToProgram>(&mut told) {
        if matches!(command, ToProgram::Ping) {
            wire::send(&test, &FromProgram::Alive);
        }
    }
    process::exit(0)
}

/// Has its test told of all that is typed at this process's console.
fn pry(test: &TcpStream) {
    let test = wire::second(test);
    console::pry(move |line| wire::send(&test, &FromProgram::Typed(line)));
}

/// What the plugin acts on.
enum Event {
    /// A line of its standard input, whole.
    Line(Vec<u8>),
    InputClosed,
    Told(ToProgram),
    TestGone,
}

struct Plugin {
    name: String,
    behaviour: Behaviour,
    test: TcpStream,
    address: String,
    /// The process it started, while that runs.
    child: Option<Child>,
    /// Whether it has read `stop` and hangs.
    hung: bool,
    /// The id of a `start` it has not answered.
    unacknowledged: Option<Value>,
    /// Each `resolve` it has not answered, oldest first.
    unresolved: Vec<Value>,
    /// Whether it reads no more of its standard input.
    deaf: Arc<AtomicBool>,
}

impl Plugin {
    fn serve(mut self, mut told: BufReader<TcpStream>) -> ! {
        if self.behaviour.pries {
            pry(&self.test);
        }
        if self.behaviour.child || self.is(Defect::LeavesAProcess) {
            self.child = Some(self.start_child());
        }
        let (events, coming) = mpsc::channel();
        let (lines, deaf) = (events.clone(), self.deaf.clone());
        thread::spawn(move || listen(&lines, &deaf));
        thread::spawn(move || {
            while let Some(command) = wire::receive(&mut told) {
                let _ = events.send(Event::Told(command));
            }
            let _ = events.send(Event::TestGone);
        });
        loop {
            match coming.recv().unwrap_or(Event::TestGone) {
                Event::Line(line) => self.hears(&String::from_utf8_lossy(&line)),
                Event::InputClosed => self.input_closed(),
                Event::Told(command) => self.told(command),
                Event::TestGone => self.leave(),
            }
        }
    }

    fn is(&self, defect: Defect) -> bool {
        self.behaviour.defect == Some(defect)
    }

    fn start_child(&self) -> Child {
        let program = env::current_exe().expect("this program's own path");
        let parent = process::id().to_string();
        let role = [CHILD, PRYING_CHILD][usize::from(self.behaviour.pries)];
        let output = if self.behaviour.shares_output {
            Stdio::inherit()
        } else {
            Stdio::null()
        };
        let mut command = Command::new(program);
        command
            .args([role, &self.address, &parent])
            .stdin(Stdio::null())
            .stdout(output)
            .stderr(Stdio::null());
        if self.behaviour.breaks_away {
            self.break_away(&mut command);
        }
        command.spawn().expect("start a process of its own")
    }

    /// Tries to start `command` outside this process's job, and tells its
    /// test how that was refused. One that was not is ended, and its test
    /// waits for the refusal in vain.
    #[cfg(windows)]
    fn break_away(&self, command: &mut Command) {
        use std::os::windows::process::CommandExt;
        use windows_sys::Win32::System::Threading::CREATE_BREAKAWAY_FROM_JOB;
        match command.creation_flags(CREATE_BREAKAWAY_FROM_JOB).spawn() {
            Ok(mut away) => {
                let _ = away.kill();
            }
            Err(error) => {
                self.tell(&FromProgram::HeldIn(
                    error.raw_os_error().unwrap_or_default(),
                ));
            }
        }
        command.creation_flags(0);
    }

    #[cfg(not(windows))]
    fn break_away(&self, _command: &mut Command) {}

    fn tell(&self, message: &FromProgram) {
        wire::send(&self.test, message);
    }

    fn told(&mut self, command: ToProgram) {
        match command {
            ToProgram::Behave(_) | ToProgram::ByHand(_) => {}
            ToProgram::Say { number, bytes } => {
                say(&bytes);
                self.tell(&FromProgram::Did(number));
            }
            ToProgram::Complain {
                number,
                bytes,
                times,
            } => {
                let mut errors = io::stderr().lock();
                for _ in 0..times {
                    let _ = errors.write_all(&bytes);
                }
                let _ = errors.flush();
                self.tell(&FromProgram::Did(number));
            }
            ToProgram::Acknowledge => self.acknowledge(),
            ToProgram::Offer(candidates) => self.offer(&candidates),
            // As a crash: what it started is left behind.
            ToProgram::Crash => process::exit(1),
            ToProgram::Ping => self.tell(&FromProgram::Alive),
        }
    }

    fn input_closed(&mut self) {
        self.tell(&FromProgram::InputClosed);
        let goes_on = self.hung || self.is(Defect::OutlivesItsInput);
        if self.behaviour.stop != Stop::Ignores && !goes_on {
            self.leave();
        }
    }

    /// Takes down what it started, then exits.
    fn leave(&mut self) -> ! {
        if let Some(mut child) = self.child.take()
            && !self.is(Defect::LeavesAProcess)
        {
            let _ = child.kill();
            let _ = child.wait();
        }
        process::exit(0)
    }

    fn hears(&mut self, line: &str) {
        if self.deaf.load(Ordering::SeqCst) {
            return;
        }
        self.tell(&FromProgram::Heard(line.to_owned()));
        let Ok(message) = serde_json::from_str::<Value>(line) else {
            return;
        };
        let (id, method) = (&message["id"], message["method"].as_str());
        match method {
            Some("hello") => self.greet(id, &message),
            Some("start") => self.started(id, &message["params"]["options"]),
            Some("resolve") if message["params"]["relay"].is_string() => {
                self.resolves(id, &message["params"]);
            }
            Some("stop") if self.is(Defect::HangsAtStop) => self.hung = true,
            Some("stop") if self.behaviour.stop == Stop::Exact => self.leave(),
            Some("stop") => {}
            Some(_) if id.is_i64() => self.asked_the_unknown(id),
            Some(_) if self.is(Defect::ExitsAtNewNotification) => self.leave(),
            _ => {}
        }
    }

    fn asked_the_unknown(&self, id: &Value) {
        if self.is(Defect::AnswersEveryRequest) {
            return send(&json!({"jsonrpc": "2.0", "id": id, "result": {}}));
        }
        let number = [-32601, -1][usize::from(self.is(Defect::NumbersItsOwnWay))];
        send(&json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": {
                "code": number,
                "message": "Method not found",
                "data": {"code": "unsupported"},
            },
        }));
    }

    /// Refuses a `hello` it cannot take: one that offers no version it
    /// speaks and, with that defect, one that holds a field new to it.
    fn turned_away(&mut self, id: &Value, message: &Value) {
        let versions = message["params"]["versions"].as_array();
        let speaks = versions.is_none_or(|versions| versions.contains(&json!(1)));
        if !speaks && !self.is(Defect::PicksAnyVersion) {
            error(id, "unsupported-version", "this plugin speaks version 1");
            self.leave();
        }
        let known = [
            "jsonrpc",
            "id",
            "method",
            "params",
            "versions",
            "role",
            "end",
            "capabilities",
        ];
        let fields = [message, &message["params"]].map(Value::as_object);
        let mut fields = fields
            .into_iter()
            .flatten()
            .flat_map(|object| object.keys());
        if self.is(Defect::RefusesNewFields) && fields.any(|key| !known.contains(&key.as_str())) {
            error(id, "internal", "a field it does not know");
            self.leave();
        }
    }

    fn greet(&mut self, id: &Value, message: &Value) {
        self.turned_away(id, message);
        let mut result = json!({
            "version": 1,
            "name": self.name,
            "web": self.behaviour.web,
            "link": self.behaviour.link,
            "capabilities": [],
        });
        match self.behaviour.hello.clone() {
            Hello::Exact => {}
            Hello::With(field, value) => result[field] = value,
            Hello::Without(field) => {
                result.as_object_mut().expect("an object").remove(&field);
            }
            Hello::Raw(bytes) => return say(&bytes),
            Hello::Error(code, message) => {
                error(id, &code, &message);
                self.leave();
            }
            Hello::Silent => return,
            Hello::Exits => self.leave(),
        }
        send(&json!({"jsonrpc": "2.0", "id": id, "result": result}));
    }

    fn started(&mut self, id: &Value, options: &Value) {
        if self.is(Defect::StatesFirst) {
            send(&json!({"jsonrpc": "2.0", "method": "state", "params": {"state": "starting"}}));
        }
        if let Some(key) = self.unknown_option(options) {
            return error(id, "bad-options", &format!("unknown option {key}"));
        }
        self.unacknowledged = Some(id.clone());
        match self.behaviour.start.clone() {
            Start::Exact => self.acknowledge(),
            Start::Silent => {}
            Start::Error(code, message) => error(id, &code, &message),
            Start::Exits => self.leave(),
        }
    }

    /// The first of `options` it was told it does not know.
    fn unknown_option(&self, options: &Value) -> Option<String> {
        let known = self.behaviour.options.as_ref()?;
        let mut given = options.as_object()?.keys();
        given.find(|key| !known.contains(key)).cloned()
    }

    fn acknowledge(&mut self) {
        if let Some(id) = self.unacknowledged.take() {
            send(&json!({"jsonrpc": "2.0", "id": id, "result": {}}));
            self.deaf.store(self.behaviour.deaf, Ordering::SeqCst);
        }
    }

    fn resolves(&mut self, id: &Value, params: &Value) {
        match self.behaviour.resolve.clone() {
            Resolve::Exact => {
                let stored = params["address"].as_str().unwrap_or_default();
                let (host, port) = stored.rsplit_once(':').unwrap_or_default();
                let port: u16 = port.parse().unwrap_or_default();
                candidates(id, &json!([{"host": host, "port": port}]));
            }
            Resolve::Candidates(offered) => candidates(id, &offered),
            Resolve::Error(code, message) => error(id, &code, &message),
            Resolve::Silent => self.unresolved.push(id.clone()),
        }
    }

    fn offer(&mut self, offered: &Value) {
        if !self.unresolved.is_empty() {
            candidates(&self.unresolved.remove(0), offered);
        }
    }
}

/// Reads the standard input a line at a time, until it closes or the
/// plugin goes deaf.
fn listen(events: &Sender<Event>, deaf: &AtomicBool) {
    let mut input = io::stdin().lock();
    while !deaf.load(Ordering::SeqCst) {
        let mut line = Vec::new();
        if !matches!(input.read_until(b'\n', &mut line), Ok(1..)) {
            let _ = events.send(Event::InputClosed);
            return;
        }
        let _ = events.send(Event::Line(line));
    }
    loop {
        thread::park();
    }
}

/// Writes `bytes` to the standard output, as they are.
fn say(bytes: &[u8]) {
    let mut output = io::stdout().lock();
    let _ = output.write_all(bytes);
    let _ = output.flush();
}

/// Writes `message` as one line.
fn send(message: &Value) {
    say(format!("{message}\n").as_bytes());
}

fn candidates(id: &Value, offered: &Value) {
    send(&json!({"jsonrpc": "2.0", "id": id, "result": {"candidates": offered}}));
}

fn error(id: &Value, code: &str, message: &str) {
    send(&json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {"code": -32000, "message": message, "data": {"code": code}},
    }));
}
