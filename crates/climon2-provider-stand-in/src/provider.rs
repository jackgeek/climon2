use crate::{
    End, Program, Script, Signal, give_up,
    wire::{Called, FromProgram, ToProgram, address_file, receive, send},
};
use std::{
    collections::BTreeSet,
    fs,
    io::BufReader,
    net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
    thread,
};

/// A provider stand-in installed in one folder. Dropping it ends every call
/// still playing.
pub struct ProviderStandIn {
    program: Program,
    path: PathBuf,
    address: SocketAddr,
    shared: Arc<Shared>,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    changed: Condvar,
}

#[derive(Default)]
struct State {
    /// The scripts, each with the words its calls begin with.
    answers: Vec<(Vec<String>, Script)>,
    calls: Vec<Record>,
    dropped: bool,
}

/// What is known of one call.
struct Record {
    called: Called,
    waits: BTreeSet<String>,
    program: TcpStream,
    at_waits: BTreeSet<String>,
    signals: Vec<Signal>,
    end: Option<End>,
}

impl ProviderStandIn {
    /// Installs a stand-in in `folder` under the name of `program`. It
    /// appears there whole, so a plugin that is already looking for it never
    /// finds half of one.
    ///
    /// # Panics
    ///
    /// When it cannot, as when the stand-in's executable is not built.
    pub fn install(program: Program, folder: &Path) -> Self {
        let listener =
            TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("listen for the stand-in");
        let address = listener.local_addr().expect("the listener's address");
        let path = folder.join(program.file_name());
        fs::write(address_file(&path), address.to_string()).expect("write the stand-in's address");
        let partial = folder.join(format!("{}.partial", program.name()));
        copy(&built(), &partial);
        fs::rename(&partial, &path).expect("place the stand-in");
        let shared = Arc::<Shared>::default();
        let serving = shared.clone();
        thread::spawn(move || accept(&listener, &serving));
        Self {
            program,
            path,
            address,
            shared,
        }
    }

    /// The installed program.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Plays `script` for each later call whose arguments begin with
    /// `words`; none answers every call. Of several that fit, the longest
    /// answers, and the same words again replace the script they had.
    ///
    /// # Panics
    ///
    /// When `script` is another program's.
    pub fn answer(&self, words: &[&str], script: Script) {
        assert_eq!(script.program, self.program, "the script's program");
        let words = owned(words);
        let mut state = self.shared.lock();
        state.answers.retain(|(others, _)| *others != words);
        state.answers.push((words, script));
    }

    /// Every call so far, the oldest first.
    pub fn calls(&self) -> Vec<Call> {
        let calls = 0..self.shared.lock().calls.len();
        calls.map(|index| self.call(index)).collect()
    }

    /// The `nth` call, from 1, whose arguments begin with `words`, waited
    /// for.
    ///
    /// # Panics
    ///
    /// When no script answered some call, or none such comes in five
    /// minutes.
    pub fn wait_for_call(&self, words: &[&str], nth: usize) -> Call {
        let begins = owned(words);
        let what = format!("call {nth} of {} {words:?}", self.program.name());
        let skipped = nth.checked_sub(1).expect("calls count from 1");
        let index = self.shared.wait_for(&what, |state| {
            let fits = |&index: &usize| {
                let arguments = &state.calls[index].called.arguments;
                arguments.starts_with(&begins)
            };
            (0..state.calls.len()).filter(fits).nth(skipped)
        });
        self.call(index)
    }

    fn call(&self, index: usize) -> Call {
        Call {
            shared: self.shared.clone(),
            index,
        }
    }
}

impl Drop for ProviderStandIn {
    fn drop(&mut self) {
        let mut state = self.shared.lock();
        state.dropped = true;
        for call in &state.calls {
            let _ = call.program.shutdown(Shutdown::Both);
        }
        drop(state);
        // Wakes the listening thread, which sees `dropped` and ends.
        let _ = TcpStream::connect(self.address);
    }
}

/// One call of a provider stand-in, playing or ended, and its record.
pub struct Call {
    shared: Arc<Shared>,
    index: usize,
}

impl Call {
    /// The arguments after the program's name. Bytes that are no Unicode
    /// are replaced with U+FFFD, here and in the environment.
    pub fn arguments(&self) -> Vec<String> {
        self.read(|call| call.called.arguments.clone())
    }

    /// The environment variable `name` as the call got it.
    pub fn environment(&self, name: &str) -> Option<String> {
        self.read(|call| call.called.environment.get(name).cloned())
    }

    /// The number of its process, which names it while it plays.
    pub fn pid(&self) -> u32 {
        self.read(|call| call.called.pid)
    }

    /// Lets the run go on past the wait `name`, now or when it gets there.
    ///
    /// # Panics
    ///
    /// When its script has no such wait.
    pub fn release(&self, name: &str) {
        self.read(|call| {
            assert!(call.waits.contains(name), "no wait `{name}` in the script");
            send(&call.program, &ToProgram::Release(name.to_owned()));
        });
    }

    /// Waits until the run is at the wait `name`, everything before it
    /// written.
    pub fn wait_until_at(&self, name: &str) {
        self.wait_for(&format!("the wait `{name}`"), |call| {
            call.at_waits.contains(name).then_some(())
        });
    }

    /// The signals it got, in order.
    pub fn signals(&self) -> Vec<Signal> {
        self.read(|call| call.signals.clone())
    }

    /// Waits until it got `signal`. A test that then lets the plugin kill
    /// it waits here first: a program that is killed the moment after a
    /// signal has no time to record it.
    pub fn wait_for_signal(&self, signal: Signal) {
        self.wait_for(&format!("{signal:?}"), |call| {
            call.signals.contains(&signal).then_some(())
        });
    }

    /// How it ended, `None` while it plays. Every end but
    /// [`End::Killed`] is here before the process is gone.
    pub fn end(&self) -> Option<End> {
        self.read(|call| call.end.clone())
    }

    /// How it ended, waited for.
    pub fn wait_for_end(&self) -> End {
        self.wait_for("the end of a call", |call| call.end.clone())
    }

    fn read<T>(&self, read: impl FnOnce(&Record) -> T) -> T {
        read(&self.shared.lock().calls[self.index])
    }

    fn wait_for<T>(&self, what: &str, poll: impl Fn(&Record) -> Option<T>) -> T {
        self.shared
            .wait_for(what, |state| poll(&state.calls[self.index]))
    }
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What `poll` finds, waited for. A call no script answered fails the
    /// test at once: the plugin is off the test's path, and what is waited
    /// for may never come.
    fn wait_for<T>(&self, what: &str, poll: impl Fn(&State) -> Option<T>) -> T {
        give_up::notified(what, &self.state, &self.changed, |state| {
            for call in &state.calls {
                if let Some(End::Refused(why)) = &call.end {
                    panic!("while waiting for {what}: {why}");
                }
            }
            poll(state)
        })
    }

    fn change(&self, change: impl FnOnce(&mut State)) {
        change(&mut self.lock());
        self.changed.notify_all();
    }
}

fn accept(listener: &TcpListener, shared: &Arc<Shared>) {
    for program in listener.incoming() {
        if shared.lock().dropped {
            return;
        }
        let Ok(program) = program else { continue };
        let shared = shared.clone();
        thread::spawn(move || serve(program, &shared));
    }
}

/// Records one call for as long as its program lives.
fn serve(program: TcpStream, shared: &Shared) {
    let mut from_program = BufReader::new(program.try_clone().expect("share the connection"));
    let Some(FromProgram::Called(called)) = receive(&mut from_program) else {
        return;
    };
    let Some(index) = begin(program, called, shared) else {
        return;
    };
    while let Some(message) = receive(&mut from_program) {
        shared.change(|state| note(&mut state.calls[index], message));
    }
    shared.change(|state| {
        let ended_by_test = state.dropped;
        let end = &mut state.calls[index].end;
        if end.is_none() && !ended_by_test {
            *end = Some(End::Killed);
        }
    });
}

/// Records the call and answers it, in one step, so that its record is
/// there before anything it does. `None` when the test has dropped the
/// stand-in.
fn begin(program: TcpStream, called: Called, shared: &Shared) -> Option<usize> {
    let mut index = None;
    shared.change(|state| {
        if state.dropped {
            return;
        }
        let answer = state.answer(&called.arguments);
        let refused = format!("no script answers a call with {:?}", called.arguments);
        send(
            &program,
            &answer.map_or(ToProgram::Refuse(refused.clone()), |script| {
                ToProgram::Play(script.clone())
            }),
        );
        let record = Record {
            waits: answer.map_or_else(BTreeSet::new, |script| {
                script.waits().map(str::to_owned).collect()
            }),
            end: answer.is_none().then_some(End::Refused(refused)),
            called,
            program,
            at_waits: BTreeSet::new(),
            signals: Vec::new(),
        };
        index = Some(state.calls.len());
        state.calls.push(record);
    });
    index
}

impl State {
    fn answer(&self, arguments: &[String]) -> Option<&Script> {
        let fitting = self
            .answers
            .iter()
            .filter(|(words, _)| arguments.starts_with(words));
        fitting
            .max_by_key(|(words, _)| words.len())
            .map(|(_, script)| script)
    }
}

fn note(call: &mut Record, message: FromProgram) {
    match message {
        FromProgram::Called(_) => {}
        FromProgram::AtWait(name) => {
            call.at_waits.insert(name);
        }
        FromProgram::Signal(signal) => call.signals.push(signal),
        FromProgram::Ending(end) => {
            call.end = Some(end);
            send(&call.program, &ToProgram::Noted);
        }
    }
}

fn owned(words: &[&str]) -> Vec<String> {
    words.iter().map(|&word| word.to_owned()).collect()
}

/// The stand-in's executable, which Cargo leaves beside the folder of the
/// running test's.
fn built() -> PathBuf {
    let test = std::env::current_exe().expect("locate the test executable");
    let name = format!("climon2-provider-stand-in{}", std::env::consts::EXE_SUFFIX);
    let path = test
        .ancestors()
        .nth(2)
        .expect("the build's folder")
        .join(name);
    assert!(
        path.is_file(),
        "missing {}; build it with `cargo test -p climon2-provider-stand-in --no-run`",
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
