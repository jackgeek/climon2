use crate::{
    Behaviour, ByHand, give_up,
    wire::{self, ChildStarted, Console, FromProgram, Started, ToProgram},
};
use serde_json::{Value, json};
use std::{
    collections::{BTreeSet, VecDeque},
    env::consts::EXE_SUFFIX,
    fs,
    io::BufReader,
    net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
    thread,
};

/// A metadata file that declares both roles and both ends.
pub const EVERYTHING: &str = "web = true\nlink = [\"hub\", \"relay\"]\n";

/// The plugin stand-ins of one test: the programs it installed, each
/// start of one, and every process they started. Dropping it ends every
/// such process still running.
pub struct PluginStandIn {
    address: SocketAddr,
    shared: Arc<Shared>,
    /// The address file of each program installed.
    placed: Mutex<Vec<PathBuf>>,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    changed: Condvar,
}

#[derive(Default)]
struct State {
    /// What the next starts do, in order.
    next: VecDeque<Behaviour>,
    /// What every start after them does, if not the contract exactly.
    always: Option<Behaviour>,
    by_hand: ByHand,
    processes: Vec<Record>,
    /// The number of the last command sent.
    commands: u64,
    /// The number of the last [`FromProgram::Recorded`] that came.
    recorded: u64,
    dropped: bool,
}

/// What is known of one process.
struct Record {
    kind: Kind,
    program: TcpStream,
    heard: Vec<String>,
    typed: Vec<String>,
    held_in: Option<i32>,
    input_closed: bool,
    done: BTreeSet<u64>,
    /// How many times it answered that it is alive.
    answers: u64,
    gone: bool,
}

enum Kind {
    Run(Started),
    Child(ChildStarted),
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn wait_for<T>(&self, what: &str, poll: impl FnMut(&State) -> Option<T>) -> T {
        give_up::notified(what, &self.state, &self.changed, poll)
    }
}

impl State {
    /// What a program is told that was run as `started`.
    fn told(&mut self, started: &Started) -> ToProgram {
        if started.arguments != ["serve"] && self.by_hand != ByHand::Serves {
            return ToProgram::ByHand(self.by_hand);
        }
        let always = || self.always.clone().unwrap_or_else(Behaviour::exact);
        ToProgram::Behave(Box::new(self.next.pop_front().unwrap_or_else(always)))
    }

    /// The indexes of the stand-ins' own runs, the oldest first.
    fn runs(&self) -> impl Iterator<Item = usize> + '_ {
        let all = 0..self.processes.len();
        all.filter(|&index| matches!(self.processes[index].kind, Kind::Run(_)))
    }
}

impl Default for PluginStandIn {
    fn default() -> Self {
        Self::new()
    }
}

impl PluginStandIn {
    /// Listens for the programs this test will install.
    ///
    /// # Panics
    ///
    /// When it cannot listen on loopback.
    pub fn new() -> Self {
        let listener =
            TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("listen for the stand-ins");
        let address = listener.local_addr().expect("the listener's address");
        let shared = Arc::<Shared>::default();
        let serving = shared.clone();
        thread::spawn(move || accept(&listener, &serving));
        Self {
            address,
            shared,
            placed: Mutex::default(),
        }
    }

    /// Installs the stand-in as the plugin `name` in `folder`: the
    /// executable and a metadata file that says `metadata`, both as the
    /// file check wants them. Gives the executable's path.
    ///
    /// # Panics
    ///
    /// When it cannot, as when the stand-in's executable is not built.
    pub fn install(&self, folder: &Path, name: &str, metadata: &str) -> PathBuf {
        let program = folder.join(format!("climon2-transport-{name}{EXE_SUFFIX}"));
        self.place(&program);
        let file = folder.join(format!("climon2-transport-{name}.toml"));
        fs::write(&file, metadata).expect("write the metadata file");
        mode(&file, 0o644);
        program
    }

    /// Puts the stand-in's executable alone at `program`, a path in a
    /// folder that exists. It appears there whole. Run from there, however
    /// it is run, it is one of this test's [`PluginStandIn::runs`].
    ///
    /// # Panics
    ///
    /// When it cannot, as when the stand-in's executable is not built.
    pub fn place(&self, program: &Path) {
        let folder = program.parent().expect("a path in a folder");
        let folder = folder.canonicalize().expect("the folder exists");
        let name = program.file_name().expect("a file's name");
        let address_file = wire::address_file(&folder.join(name));
        fs::write(&address_file, self.address.to_string()).expect("write the test's address");
        self.placed().push(address_file);
        let mut partial = program.as_os_str().to_owned();
        partial.push(".partial");
        let partial = PathBuf::from(partial);
        copy(&built(), &partial);
        mode(&partial, 0o755);
        fs::rename(&partial, program).expect("place the stand-in");
    }

    fn placed(&self) -> MutexGuard<'_, Vec<PathBuf>> {
        self.placed.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Says what one more start does. Starts take these in the order they
    /// were given, and are exact once none is left.
    pub fn next(&self, behaviour: Behaviour) {
        self.shared.lock().next.push_back(behaviour);
    }

    /// Says what every start does for which [`PluginStandIn::next`] says
    /// nothing.
    pub fn always(&self, behaviour: Behaviour) {
        self.shared.lock().always = Some(behaviour);
    }

    /// Says what every run with no `serve` does.
    pub fn by_hand(&self, does: ByHand) {
        self.shared.lock().by_hand = does;
    }

    /// Waits until every process that has connected so far is in the
    /// record. A stand-in connects before it does anything else, so a
    /// program that was run and is gone again is still found.
    fn catch_up(&self) {
        let number = {
            let mut state = self.shared.lock();
            state.commands += 1;
            state.commands
        };
        let own = TcpStream::connect(self.address).expect("reach the test's own listener");
        wire::send(&own, &FromProgram::Recorded(number));
        let what = "the record to catch up";
        self.shared
            .wait_for(what, |state| (state.recorded >= number).then_some(()));
    }

    /// Every time one of the programs was run so far, the oldest first:
    /// by a host, or in any other way.
    pub fn runs(&self) -> Vec<Run> {
        self.catch_up();
        let runs: Vec<usize> = self.shared.lock().runs().collect();
        runs.into_iter().map(|index| self.run(index)).collect()
    }

    /// The `nth` run, from 1, waited for.
    ///
    /// # Panics
    ///
    /// When none such comes in five minutes.
    pub fn wait_for_run(&self, nth: usize) -> Run {
        let skipped = nth.checked_sub(1).expect("runs count from 1");
        let what = format!("run {nth} of a stand-in");
        let index = self
            .shared
            .wait_for(&what, |state| state.runs().nth(skipped));
        self.run(index)
    }

    fn run(&self, index: usize) -> Run {
        Run(Process {
            shared: self.shared.clone(),
            index,
        })
    }

    /// The processes of this test that still run, each described: every
    /// stand-in and every process one started is asked, and is running if
    /// it answers and gone if its connection ends instead.
    ///
    /// # Panics
    ///
    /// When one does neither in five minutes.
    pub fn left_running(&self) -> Vec<String> {
        self.catch_up();
        let asked: Vec<(usize, u64)> = {
            let state = self.shared.lock();
            let open = state.processes.iter().enumerate();
            let open = open.filter(|(_, process)| !process.gone);
            open.map(|(index, process)| {
                wire::send(&process.program, &ToProgram::Ping);
                (index, process.answers)
            })
            .collect()
        };
        let mut running = Vec::new();
        for (index, before) in asked {
            let what = "a process to answer or be gone";
            let runs = self.shared.wait_for(what, |state| {
                let process = &state.processes[index];
                (process.gone || process.answers > before).then_some(!process.gone)
            });
            if runs {
                running.push(self.shared.lock().processes[index].kind.describe());
            }
        }
        running
    }

    /// Every process so far whose console had a window, each described.
    fn windows(&self) -> Vec<String> {
        let state = self.shared.lock();
        let kinds = state.processes.iter().map(|process| &process.kind);
        let shown = kinds.filter(|kind| match kind {
            Kind::Run(started) => started.console.window,
            Kind::Child(started) => started.console.window,
        });
        shown.map(Kind::describe).collect()
    }

    /// The blanket checks that follow every Plugin-layer scenario
    /// (transport plugin acceptance, "Blanket checks"), made once the
    /// scenario's host has stopped or killed its plugins:
    ///
    /// - no stand-in and no process one started still runs;
    /// - no console of theirs had a window;
    /// - none of `secrets` is in a file under one of `places`, such as the
    ///   climon2 home, or in one of `texts`, such as a log or a screen.
    ///
    /// # Panics
    ///
    /// When one does not hold, naming the process or the place, and never
    /// the secret.
    pub fn check(&self, places: &[&Path], texts: &[String], secrets: &[&str]) {
        let left = self.left_running();
        assert!(left.is_empty(), "left running after the scenario: {left:?}");
        let shown = self.windows();
        assert!(shown.is_empty(), "a console window was shown: {shown:?}");
        let mut files = Vec::new();
        for place in places {
            gather(place, &mut files);
        }
        for secret in secrets {
            for file in &files {
                let held = fs::read(file).unwrap_or_default();
                let mut parts = held.windows(secret.len());
                let found = parts.any(|part| part == secret.as_bytes());
                assert!(!found, "a secret of the scenario is in {}", file.display());
            }
            let shown = texts.iter().any(|text| text.contains(secret));
            assert!(!shown, "a secret of the scenario is in a log or a screen");
        }
    }
}

/// Every file under `place`, into `files`.
fn gather(place: &Path, files: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(place) else {
        return files.push(place.to_owned());
    };
    for entry in entries.flatten() {
        gather(&entry.path(), files);
    }
}

impl Drop for PluginStandIn {
    fn drop(&mut self) {
        let mut state = self.shared.lock();
        state.dropped = true;
        for process in &state.processes {
            let _ = process.program.shutdown(Shutdown::Both);
        }
        drop(state);
        // Wakes the listening thread, which sees `dropped` and ends.
        let _ = TcpStream::connect(self.address);
        for file in self.placed().drain(..) {
            let _ = fs::remove_file(file);
        }
    }
}

impl Kind {
    fn describe(&self) -> String {
        match self {
            Self::Run(started) => format!(
                "the stand-in {} run with {:?}",
                started.pid, started.arguments
            ),
            Self::Child(ChildStarted { of, pid, .. }) => {
                format!("the process {pid} that the stand-in {of} started")
            }
        }
    }

    fn pid(&self) -> u32 {
        match self {
            Self::Run(started) => started.pid,
            Self::Child(started) => started.pid,
        }
    }
}

/// One process of a test: a stand-in, or a process one started.
struct Process {
    shared: Arc<Shared>,
    index: usize,
}

impl Process {
    fn read<T>(&self, read: impl FnOnce(&Record) -> T) -> T {
        read(&self.shared.lock().processes[self.index])
    }

    fn wait_for<T>(&self, what: &str, mut poll: impl FnMut(&Record) -> Option<T>) -> T {
        self.shared
            .wait_for(what, |state| poll(&state.processes[self.index]))
    }

    /// Waits until this side has recorded all that the process told of so
    /// far. A process tells of a line as it reads it, by a way of its own,
    /// so what comes of its answer can be seen first. It answers this in
    /// turn, after every line it has read.
    fn catch_up(&self) {
        let before = self.read(|process| {
            if !process.gone {
                wire::send(&process.program, &ToProgram::Ping);
            }
            process.answers
        });
        self.wait_for("a process to answer or be gone", |process| {
            (process.gone || process.answers > before).then_some(())
        });
    }

    /// Whether it has ended by now. The record hears of an end a moment
    /// after the system has made it, so one with no end in the record is
    /// asked, as in [`Process::catch_up`] (#2655).
    fn gone(&self) -> bool {
        self.catch_up();
        self.read(|process| process.gone)
    }

    fn wait_until_gone(&self) {
        let what = self.read(|process| process.kind.describe());
        self.wait_for(&format!("{what} to be gone"), |process| {
            process.gone.then_some(())
        });
    }
}

/// One run of an installed stand-in, running or ended, and its record.
pub struct Run(Process);

impl Run {
    /// How it was run: its arguments, environment, working directory and
    /// the descriptors it was given.
    pub fn started(&self) -> Started {
        self.0.read(|process| match &process.kind {
            Kind::Run(started) => started.clone(),
            Kind::Child(_) => unreachable!("a run is a stand-in"),
        })
    }

    /// Every line its host wrote that it has read by now, whole.
    pub fn heard(&self) -> Vec<String> {
        self.0.catch_up();
        self.0.read(|process| process.heard.clone())
    }

    /// The first message its host wrote with `method`, waited for.
    pub fn wait_for_message(&self, method: &str) -> Value {
        let what = format!("the message `{method}`");
        self.0.wait_for(&what, |process| {
            let lines = process.heard.iter();
            let mut messages = lines.filter_map(|line| serde_json::from_str::<Value>(line).ok());
            messages.find(|message| message["method"] == method)
        })
    }

    /// Waits until it has seen its standard input close.
    pub fn wait_for_closed_input(&self) {
        self.0.wait_for("the standard input to close", |process| {
            process.input_closed.then_some(())
        });
    }

    /// Sends the command `command` makes of its number, and gives the
    /// number.
    fn does(&self, command: impl FnOnce(u64) -> ToProgram) -> u64 {
        let mut state = self.0.shared.lock();
        state.commands += 1;
        let number = state.commands;
        wire::send(&state.processes[self.0.index].program, &command(number));
        number
    }

    fn tell(&self, command: &ToProgram) {
        self.0.read(|process| wire::send(&process.program, command));
    }

    /// Writes `bytes` to its standard output, as they are, and returns
    /// once they are written, or it is gone. Bytes its host does not read
    /// hold this up once the pipe is full.
    pub fn say(&self, bytes: &[u8]) {
        let bytes = bytes.to_vec();
        let number = self.does(|number| ToProgram::Say { number, bytes });
        self.0.wait_for("bytes to be written", |process| {
            (process.gone || process.done.contains(&number)).then_some(())
        });
    }

    /// Writes `message` as one line.
    pub fn send(&self, message: &Value) {
        self.say(format!("{message}\n").as_bytes());
    }

    /// Sends the notification `method` with `params`.
    pub fn notify(&self, method: &str, params: &Value) {
        self.send(&json!({"jsonrpc": "2.0", "method": method, "params": params}));
    }

    /// Starts writing `bytes` to its standard error `times` over, and
    /// gives the number [`Run::done`] takes: its host must read while it
    /// writes more than a pipe holds.
    pub fn complain(&self, bytes: &[u8], times: u32) -> u64 {
        let bytes = bytes.to_vec();
        self.does(|number| ToProgram::Complain {
            number,
            bytes,
            times,
        })
    }

    /// Whether the command of this number is done.
    pub fn done(&self, number: u64) -> bool {
        self.0.read(|process| process.done.contains(&number))
    }

    /// Acknowledges the `start` it left unanswered.
    pub fn acknowledge(&self) {
        self.tell(&ToProgram::Acknowledge);
    }

    /// Answers the oldest `resolve` it left unanswered with `candidates`.
    pub fn offer(&self, candidates: &Value) {
        self.tell(&ToProgram::Offer(candidates.clone()));
    }

    /// Makes it exit at once, as a plugin that crashes does, leaving what
    /// it started. Returns once it is gone.
    pub fn crash(&self) {
        self.tell(&ToProgram::Crash);
        self.0.wait_until_gone();
    }

    /// Every line it read from its console, when it pries.
    pub fn typed(&self) -> Vec<String> {
        self.0.read(|process| process.typed.clone())
    }

    /// Waits until its wish to start a process outside its job is refused,
    /// and gives the system's error.
    pub fn wait_until_held_in(&self) -> i32 {
        let what = "a process outside the job to be refused";
        self.0.wait_for(what, |process| process.held_in)
    }

    /// The process it started, waited for.
    pub fn wait_for_child(&self) -> Child {
        let of = self.0.read(|process| process.kind.pid());
        let what = "the stand-in's own process";
        let index = self.0.shared.wait_for(what, |state| {
            let mut processes = state.processes.iter();
            processes
                .position(|process| matches!(&process.kind, Kind::Child(child) if child.of == of))
        });
        Child(Process {
            shared: self.0.shared.clone(),
            index,
        })
    }

    /// Whether it has seen its standard input close.
    pub fn input_closed(&self) -> bool {
        self.0.read(|process| process.input_closed)
    }

    /// Whether it has ended: one that has not answers that it runs.
    pub fn gone(&self) -> bool {
        self.0.gone()
    }

    /// Waits until it has ended.
    pub fn wait_until_gone(&self) {
        self.0.wait_until_gone();
    }
}

/// A process that a stand-in started.
pub struct Child(Process);

impl Child {
    pub fn pid(&self) -> u32 {
        self.0.read(|process| process.kind.pid())
    }

    /// Its console: only on Windows.
    pub fn console(&self) -> Console {
        self.0.read(|process| match &process.kind {
            Kind::Child(started) => started.console.clone(),
            Kind::Run(started) => started.console.clone(),
        })
    }

    /// Every line it read from its console, when it pries.
    pub fn typed(&self) -> Vec<String> {
        self.0.read(|process| process.typed.clone())
    }

    /// Whether it has ended: one that has not answers that it runs.
    pub fn gone(&self) -> bool {
        self.0.gone()
    }

    /// Waits until it has ended.
    pub fn wait_until_gone(&self) {
        self.0.wait_until_gone();
    }
}

/// Records each process in the order it connected. A stand-in says what
/// it is at once, so its first message is read here, before the next
/// connection is taken.
fn accept(listener: &TcpListener, shared: &Arc<Shared>) {
    for program in listener.incoming().flatten() {
        if shared.lock().dropped {
            return;
        }
        let Ok(reading) = program.try_clone() else {
            continue;
        };
        let mut reading = BufReader::new(reading);
        let first = wire::receive(&mut reading);
        let Some(index) = admit(shared, program, first) else {
            continue;
        };
        let shared = shared.clone();
        thread::spawn(move || serve(&shared, index, reading));
    }
}

/// Keeps the record of the process `index` until it is gone.
fn serve(shared: &Shared, index: usize, mut reading: BufReader<TcpStream>) {
    while let Some(message) = wire::receive(&mut reading) {
        note(&mut shared.lock().processes[index], message);
        shared.changed.notify_all();
    }
    shared.lock().processes[index].gone = true;
    shared.changed.notify_all();
}

/// Records the process that said `first`, and tells a stand-in a host
/// started what to do.
fn admit(shared: &Shared, program: TcpStream, first: Option<FromProgram>) -> Option<usize> {
    let mut state = shared.lock();
    let kind = match first? {
        FromProgram::Run(started) => Kind::Run(started),
        FromProgram::Child(started) => Kind::Child(started),
        FromProgram::Recorded(number) => {
            state.recorded = state.recorded.max(number);
            shared.changed.notify_all();
            return None;
        }
        _ => return None,
    };
    if state.dropped {
        return None;
    }
    if let Kind::Run(started) = &kind {
        wire::send(&program, &state.told(started));
    }
    state.processes.push(Record {
        kind,
        program,
        heard: Vec::new(),
        typed: Vec::new(),
        held_in: None,
        input_closed: false,
        done: BTreeSet::new(),
        answers: 0,
        gone: false,
    });
    shared.changed.notify_all();
    Some(state.processes.len() - 1)
}

fn note(process: &mut Record, message: FromProgram) {
    match message {
        FromProgram::Run(_) | FromProgram::Child(_) | FromProgram::Recorded(_) => {}
        FromProgram::Heard(line) => process.heard.push(line),
        FromProgram::HeldIn(error) => process.held_in = Some(error),
        FromProgram::Typed(line) => process.typed.push(line),
        FromProgram::InputClosed => process.input_closed = true,
        FromProgram::Did(number) => {
            process.done.insert(number);
        }
        FromProgram::Alive => process.answers += 1,
    }
}

/// The stand-in's executable, which Cargo leaves beside the folder of the
/// running test's.
fn built() -> PathBuf {
    let test = std::env::current_exe().expect("locate the test executable");
    let name = format!("climon2-plugin-stand-in{EXE_SUFFIX}");
    let path = test
        .ancestors()
        .nth(2)
        .expect("the build's folder")
        .join(name);
    assert!(
        path.is_file(),
        "missing {}; build it with `cargo test -p climon2-plugin-stand-in --no-run`",
        path.display()
    );
    path
}

/// Copies the executable. On Unix only `cp` opens the copy for writing:
/// Linux refuses to run a file that any process holds open so, and a child
/// another test thread forks holds this process's descriptors until it
/// execs.
fn copy(from: &Path, to: &Path) {
    if cfg!(unix) {
        let status = std::process::Command::new("cp").arg(from).arg(to).status();
        assert!(status.expect("run cp").success(), "copy the stand-in");
    } else {
        fs::copy(from, to).expect("copy the stand-in");
    }
}

/// Gives `path` exactly `mode`, whatever the umask, where files have one.
#[cfg(unix)]
fn mode(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).expect("set the mode");
}

#[cfg(not(unix))]
fn mode(_path: &Path, _mode: u32) {}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whether a process that is asked is said to be gone: one that
    /// answers, or one that ends instead, of which the record has not heard.
    fn gone(answers: bool) -> bool {
        let shared = Arc::<Shared>::default();
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let process = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (program, _) = listener.accept().unwrap();
        let reading = BufReader::new(program.try_clone().unwrap());
        let started = ChildStarted {
            of: 1,
            pid: 2,
            console: Console::default(),
        };
        let index = admit(&shared, program, Some(FromProgram::Child(started))).unwrap();
        let recording = shared.clone();
        thread::spawn(move || serve(&recording, index, reading));
        thread::spawn(move || {
            let mut told = BufReader::new(process.try_clone().unwrap());
            while let Some(ToProgram::Ping) = wire::receive(&mut told) {
                if !answers {
                    return;
                }
                wire::send(&process, &FromProgram::Alive);
            }
        });
        Child(Process { shared, index }).gone()
    }

    /// #2655: a process that ended is gone though the record has yet to
    /// hear of it, and one that runs is not.
    #[test]
    fn a_process_that_ended_is_gone_before_the_record_hears_of_it() {
        assert!(gone(false), "said to run");
        assert!(!gone(true), "said to be gone");
    }
}
