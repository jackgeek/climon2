//! The Web layer's harness (spec #1300, Testing Decisions): the web monitor
//! run as the real program in a test home, and met from outside, as another
//! program on the machine meets it.
//!
//! - [`WebMonitor::start`] runs a command that starts one (`c2 web` of a
//!   package, or the executable itself) and returns once it serves, or with
//!   the command's output when it ended instead.
//! - [`WebMonitor::start_on_free_port`] does so on a port the harness finds
//!   free, so tests that run side by side never share one. A test that
//!   needs a port no web monitor can have holds one with [`taken_port`].
//! - [`WebMonitor::listeners`] asks the operating system what the process
//!   listens on. [`WebMonitor::ask`] sends one request and reads the answer
//!   to its end.
//! - [`WebMonitor::stop`] signals it and returns how it ended, with what it
//!   printed. [`WebMonitor::stopped`] does so for a test that only wants it
//!   gone. One that a test leaves running is killed when dropped.
//! - [`WebClock`] is the web monitor's clock in a test build, which stands
//!   still until the test moves it. [`WebMonitor::move_clock`] moves it and
//!   returns once the web monitor has done what was due at that time.
//!   [`WebMonitor::log`] reads the log of its run.
//!
//! - The blanket checks of every Web scenario (spec #1300, Testing
//!   Decisions) are made as a web monitor ends, by the harness and not by
//!   the test: [`WebMonitor::check_contacts`] before each signal, and the
//!   search of what it printed ([`blanket::web`]). The search of its home
//!   is made when the test's [`Isolation`] is dropped.
//!   [`WebMonitor::check_kept`] is made with them, before each signal: all
//!   that the web monitor keeps is its user's alone (the `kept` module's
//!   page).
//!
//! Every wait is for an effect, with the give-up limit ([`give_up`]): no
//! helper here waits for time to pass. The harness knows the web monitor
//! only by what it leaves on disk and on the network: its state file in the
//! home's `web` folder, and its listeners.
//!
//! It runs on macOS, Linux and Windows. What each asks of its own system is
//! in `web/linux.rs`, `web/macos.rs` and `web/windows.rs`; `web/unix.rs`
//! holds what the first two share. A [`Signal`] is one of Unix's there, and
//! on Windows an event of the console that the web monitor runs in, which
//! only a test binary that declares
//! [`console_interrupter!`](crate::console_interrupter) can send.
use crate::{Isolation, Terminal, blanket, give_up, process_command};
use portable_pty::CommandBuilder;
use std::{
    collections::BTreeSet,
    fs,
    io::{self, Read},
    net::{Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener},
    path::{Path, PathBuf},
    process::{Child, ExitStatus, Output, Stdio},
    sync::Mutex,
    thread::{self, JoinHandle},
};

mod asked;
mod clock;
mod contacts;
mod kept;
#[cfg(target_os = "linux")]
#[path = "web/linux.rs"]
mod native;
#[cfg(target_os = "macos")]
#[path = "web/macos.rs"]
mod native;
#[cfg(windows)]
#[path = "web/windows.rs"]
mod native;
mod printed;
#[cfg(unix)]
#[path = "web/unix.rs"]
mod run;
#[cfg(windows)]
use native as run;

pub use asked::{Answer, ask, ask_in_pieces};
pub use clock::WebClock;
pub use contacts::{Held, beyond};
#[cfg(unix)]
pub use kept::exposed;
pub use kept::{Kept, Kind, kept};
#[cfg(windows)]
pub use native::interrupter;
#[cfg(windows)]
pub(crate) use native::reads_raw;
pub use printed::{
    ADVICE_LINE, LAST, NOTIFICATIONS_LINE, lines, localhost_lines, start_line, start_lines,
};
pub use run::{END_OF_INPUT, INTERRUPT, STOP, Signal};

/// How often a start on a free port is tried again when another program
/// took the port between the harness finding it free and the web monitor
/// binding it.
const TRIES: usize = 10;

/// What a web monitor's state file says of it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct State {
    /// The public addresses it serves, in its own order.
    pub addresses: Vec<String>,
    pub pid: u32,
    pub port: u16,
    /// When it started, in seconds since the Unix epoch.
    pub since: u64,
    /// Where its command socket is.
    pub socket: PathBuf,
    /// When its process started, in microseconds since the Unix epoch, as
    /// its system has it.
    pub started: u64,
    pub version: String,
}

impl State {
    /// The state `text` holds: one JSON object with exactly these
    /// seven members. `None` for anything else.
    pub fn parse(text: &str) -> Option<Self> {
        let value: serde_json::Value = serde_json::from_str(text).ok()?;
        let object = value.as_object().filter(|object| object.len() == 7)?;
        let addresses = object.get("addresses")?.as_array()?.iter();
        let addresses = addresses.map(|address| Some(address.as_str()?.to_owned()));
        Some(Self {
            addresses: addresses.collect::<Option<_>>()?,
            pid: u32::try_from(object.get("pid")?.as_u64()?).ok()?,
            port: u16::try_from(object.get("port")?.as_u64()?).ok()?,
            since: object.get("since")?.as_u64()?,
            socket: PathBuf::from(object.get("socket")?.as_str()?),
            started: object.get("started")?.as_u64()?,
            version: object.get("version")?.as_str()?.to_owned(),
        })
    }
}

/// Where the web monitor of the climon2 home `home` keeps its state file.
pub fn state_file(home: &Path) -> PathBuf {
    home.join("web").join("state.json")
}

/// Whether this machine has an IPv6 loopback address to listen on. A web
/// monitor listens on IPv4 alone on one that has none.
pub fn has_ipv6_loopback() -> bool {
    TcpListener::bind((Ipv6Addr::LOCALHOST, 0)).is_ok()
}

/// The loopback addresses a web monitor on `port` listens on, on this
/// machine: IPv4, then IPv6 where the machine has it.
pub fn loopback_addresses(port: u16) -> Vec<SocketAddr> {
    let fourth = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let sixth = SocketAddr::from((Ipv6Addr::LOCALHOST, port));
    let sixth = has_ipv6_loopback().then_some(sixth);
    [Some(fourth), sixth].into_iter().flatten().collect()
}

/// A port and the listeners that hold it for the caller, one for each of
/// [`loopback_addresses`] in that order. While a listener lives no other
/// program can listen at its address; dropping it frees that address
/// alone.
///
/// A test that needs a port to be taken, or to stay unused, holds it this
/// way. A port that is only found free can be taken by any program before
/// the test uses it.
pub fn taken_port() -> (u16, Vec<TcpListener>) {
    give_up::wait_for("a port to hold on every loopback address", || {
        let fourth = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).ok()?;
        let port = fourth.local_addr().ok()?.port();
        let rest = loopback_addresses(port).into_iter().skip(1);
        let rest: io::Result<Vec<_>> = rest.map(TcpListener::bind).collect();
        let held = std::iter::once(fourth).chain(rest.ok()?).collect();
        Some((port, held))
    })
}

/// A port nothing listened on, on either loopback address, a moment ago.
/// Another program can take it before a web monitor does:
/// [`WebMonitor::start_on_free_port`] allows for that.
fn free_port() -> u16 {
    taken_port().0
}

/// A web monitor that runs in a test home.
pub struct WebMonitor {
    /// The process the test started. On macOS and Linux it is the web
    /// monitor itself, because the launcher and the CLI become it without
    /// starting a new process. On Windows it is the launcher, which waits
    /// for the web monitor and ends with its status. Locked, so that a
    /// check can ask whether it has ended while the test only borrows the
    /// web monitor.
    child: Mutex<Child>,
    stdout: JoinHandle<Vec<u8>>,
    stderr: JoinHandle<Vec<u8>>,
    state: State,
    /// The processes that had its place before it ([`Self::restarted`]). On
    /// macOS and Linux each is its own.
    before: Vec<u32>,
    state_file: PathBuf,
    /// Its climon2 home.
    home: PathBuf,
    /// Its clock, when its command named the file of one.
    clock: Option<WebClock>,
}

/// How far [`WebMonitor::stop`] moves a clock that stands still on at each
/// look, in milliseconds.
const MOVES_ON: u64 = 1000;

impl WebMonitor {
    /// Runs `command` in `isolation`'s climon2 home, with no terminal:
    /// stdin is empty and its output goes to pipes. Returns once the web
    /// monitor serves, which its state file says by naming the process.
    ///
    /// # Errors
    ///
    /// The command's status and output, when it ended without serving.
    ///
    /// # Panics
    ///
    /// When the command cannot be run, or neither serves nor ends within
    /// the give-up limit.
    pub fn start(isolation: &Isolation, command: &CommandBuilder) -> Result<Self, Output> {
        let argv = command.get_argv();
        let mut process = process_command(&argv[0]);
        process
            .args(&argv[1..])
            .env_clear()
            .envs(command.iter_full_env_as_str())
            .current_dir(isolation.home())
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        run::prepared(&mut process);
        let home = isolation.climon2_home();
        let state_file = state_file(&home);
        let read = || State::parse(&fs::read_to_string(&state_file).ok()?);
        // One that runs already, or was killed, may have left its own.
        let before = read();
        let mut child = process
            .spawn()
            .unwrap_or_else(|error| panic!("run {argv:?}: {error}"));
        let stdout = drain(child.stdout.take().expect("piped stdout"));
        let stderr = drain(child.stderr.take().expect("piped stderr"));
        let pid = child.id();
        let started = give_up::wait_for("the web monitor to serve or to end", || {
            let new = read().filter(|state| before.as_ref() != Some(state));
            if let Some(state) = new.filter(|state| run::started(pid, state.pid)) {
                return Some(Ok(state));
            }
            let ended = child.try_wait().expect("poll the web monitor");
            ended.map(Err)
        });
        match started {
            Ok(state) => Ok(Self {
                child: Mutex::new(child),
                stdout,
                stderr,
                state,
                before: Vec::new(),
                state_file,
                home,
                clock: WebClock::named_in(command),
            }),
            Err(status) => {
                let refused = Output {
                    status,
                    stdout: stdout.join().expect("stdout reader"),
                    stderr: stderr.join().expect("stderr reader"),
                };
                check_printed(&home, &refused.stdout, &refused.stderr);
                Err(refused)
            }
        }
    }

    /// [`Self::start`] on a port the harness finds free. `config` gives
    /// the whole `config.toml` for a port, which must set `web.port` to
    /// it; the harness writes it to the home before each try. When the
    /// web monitor finds the port taken after all, another port is tried.
    ///
    /// # Errors
    ///
    /// As [`Self::start`]: the last try's output.
    pub fn start_on_free_port(
        isolation: &Isolation,
        command: &CommandBuilder,
        config: impl Fn(u16) -> String,
    ) -> Result<Self, Output> {
        let mut tries = 0;
        loop {
            tries += 1;
            let port = free_port();
            let file = isolation.climon2_home().join("config.toml");
            fs::write(file, config(port)).expect("write config.toml");
            let refused = match Self::start(isolation, command) {
                Ok(web) => return Ok(web),
                Err(refused) => refused,
            };
            let taken = String::from_utf8_lossy(&refused.stderr).contains("cannot listen on");
            if !taken || tries == TRIES {
                return Err(refused);
            }
        }
    }

    /// The web monitor's own process, which its state file names.
    pub fn pid(&self) -> u32 {
        self.state.pid
    }

    /// The port its state file names.
    pub fn port(&self) -> u16 {
        self.state.port
    }

    /// What its state file said when it began to serve, or when it served
    /// again after a restart that [`Self::restarted`] saw.
    pub fn state(&self) -> &State {
        &self.state
    }

    pub fn state_file(&self) -> &Path {
        &self.state_file
    }

    /// The loopback addresses it should listen on, on this machine.
    pub fn addresses(&self) -> Vec<SocketAddr> {
        loopback_addresses(self.port())
    }

    /// Every TCP address the process listens on, as the operating system
    /// lists them, in order. Windows lists a socket under the process that
    /// made it, also once another has it, so those of the processes that had
    /// this one's place are among them.
    pub fn listeners(&self) -> Vec<SocketAddr> {
        let mut listeners: Vec<_> = self.processes().into_iter().flat_map(listeners).collect();
        listeners.sort();
        listeners
    }

    /// Its process, and each that had its place before and is another one.
    fn processes(&self) -> BTreeSet<u32> {
        let before = self.before.iter().copied();
        before.chain([self.pid()]).collect()
    }

    /// Whether the process still runs.
    pub fn runs(&mut self) -> bool {
        self.process_mut()
            .try_wait()
            .expect("poll the web monitor")
            .is_none()
    }

    /// Returns once its home's state file says what `new` knows as the web
    /// monitor that took this one's place in an upgrade restart. From then on
    /// that one is meant by everything here: its process, its port, its log.
    /// On macOS and Linux it runs in the same process, and on Windows in one
    /// that the old one started and waits for. What the old one's file said.
    ///
    /// # Panics
    ///
    /// When the web monitor ends first, or does not restart within the
    /// give-up limit.
    pub fn restarted(&mut self, new: impl Fn(&State) -> bool) -> State {
        let read = || State::parse(&fs::read_to_string(&self.state_file).ok()?);
        let found = give_up::wait_for("the web monitor to serve again after a restart", || {
            let ended = self.has_ended().then_some(None);
            read().filter(|state| new(state)).map(Some).or(ended)
        });
        let Some(state) = found else {
            let (stdout, stderr) = self.printed();
            let [stdout, stderr] = [stdout, stderr].map(|text| lines(&text));
            panic!("the web monitor ended in its restart: {stdout:?} {stderr:?}");
        };
        let before = std::mem::replace(&mut self.state, state);
        self.before.push(before.pid);
        before
    }

    /// The process that the test started: the web monitor's own on macOS and
    /// Linux, and on Windows the launcher, which waits for it.
    pub fn root(&self) -> u32 {
        self.child.lock().expect("the web monitor's process").id()
    }

    /// Moves `clock`, this web monitor's, to `millis` past its start, and
    /// returns once the web monitor has ended a turn at that time: whatever
    /// was due by then has been done, and recorded.
    ///
    /// # Panics
    ///
    /// When the web monitor ends first, or never reads the clock within the
    /// give-up limit, as one without the hook does.
    pub fn move_clock(&mut self, clock: &WebClock, millis: u64) {
        clock.set(millis);
        let at = millis.to_string();
        let what = format!("the web monitor to end a turn at {millis} ms");
        let ended = give_up::wait_for(&what, || {
            if clock.acknowledged().as_deref() == Some(at.as_str()) {
                return Some(None);
            }
            let ended = self.process_mut().try_wait().expect("poll the web monitor");
            ended.map(Some)
        });
        if let Some(status) = ended {
            panic!("the web monitor ended ({status}) before its clock reached {millis} ms");
        }
    }

    /// What the log of its run holds so far.
    ///
    /// # Panics
    ///
    /// As [`Self::log_file`] does, and when the log cannot be read.
    pub fn log(&self) -> String {
        let log = self.log_file();
        fs::read_to_string(&log).unwrap_or_else(|error| panic!("read {}: {error}", log.display()))
    }

    /// The log of its run: the one log under the `web` role that its process
    /// opened in the home's `logs/general` folder.
    ///
    /// # Panics
    ///
    /// When there is not exactly one such log.
    pub fn log_file(&self) -> PathBuf {
        let folder = self.home.join("logs").join("general");
        let ending = format!("-{}.log", self.pid());
        let logs: Vec<PathBuf> = fs::read_dir(&folder)
            .unwrap_or_else(|error| panic!("list {}: {error}", folder.display()))
            .map(|entry| entry.expect("a log").path())
            .filter(|path| {
                let name = path.file_name().and_then(|name| name.to_str());
                name.is_some_and(|name| name.starts_with("web-") && name.ends_with(&ending))
            })
            .collect();
        let [log] = logs.as_slice() else {
            panic!("not one web log of process {}: {logs:?}", self.pid());
        };
        log.clone()
    }

    /// The line it prints last when it is stopped, without its date and
    /// time, for a run whose log is [`Self::log_file`]: asked before the
    /// stop. The web monitor names the log by its climon2 home's canonical
    /// path.
    ///
    /// # Panics
    ///
    /// As [`Self::log_file`] does, and when the log is gone.
    pub fn last_line(&self) -> String {
        let log = self.log_file().canonicalize().expect("the run's log");
        format!("{LAST}{}", log.display())
    }

    /// Sends it `signal`, after the blanket checks of what it has contacted
    /// ([`Self::check_contacts`]) and of what it keeps
    /// ([`Self::check_kept`]).
    pub fn signal(&self, signal: Signal) {
        self.check_contacts();
        self.check_kept();
        run::send(self.pid(), signal);
    }

    /// Keeps it from doing anything, without ending it, until
    /// [`Self::thaw`]: its sockets stay open, and nobody gets an answer.
    /// The blanket checks come first, as before a signal.
    pub fn freeze(&self) {
        self.check_contacts();
        self.check_kept();
        run::freeze(self.pid());
    }

    /// Lets it go on after [`Self::freeze`].
    pub fn thaw(&self) {
        run::thaw(self.pid());
    }

    /// Kills it outright, after the same blanket checks: it runs nothing
    /// more, and leaves what it kept as it was.
    ///
    /// # Panics
    ///
    /// When it ended in any other way.
    pub fn kill(self) -> Output {
        self.check_contacts();
        self.check_kept();
        run::kill(self.pid());
        let ended = self.ended();
        assert!(was_killed(ended.status), "{ended:?}");
        ended
    }

    fn process_mut(&mut self) -> &mut Child {
        self.child.get_mut().expect("the web monitor's process")
    }

    /// Whether the process has ended.
    fn has_ended(&self) -> bool {
        let mut child = self.child.lock().expect("the web monitor's process");
        child.try_wait().expect("poll the web monitor").is_some()
    }

    /// The blanket check that the web monitor contacted nothing outside the
    /// machine (spec #1300, Testing Decisions): every internet socket its
    /// process holds now is bound to a loopback address, and connected to
    /// none but a loopback address. The harness makes it before each signal
    /// it sends and when it ends a web monitor that its test left running,
    /// so no scenario makes it itself. One that has ended holds nothing.
    /// The module's own page says what the check does not show.
    ///
    /// # Panics
    ///
    /// When a socket reaches beyond the machine, naming its address.
    pub fn check_contacts(&self) {
        if let Some(beyond) = self.contacted() {
            panic!("{beyond}");
        }
    }

    /// What [`Self::check_contacts`] fails with, when it fails.
    fn contacted(&self) -> Option<String> {
        let beyond = |process| reaches_beyond(process, || self.has_ended());
        let beyond = self.processes().into_iter().find_map(beyond)?;
        Some(format!("the web monitor {beyond}"))
    }

    /// Everything it keeps now, found by listing ([`kept`]): its home's
    /// `web` folder, the folder of its command socket and its logs, each
    /// with all that is in it.
    #[must_use]
    pub fn kept(&self) -> Vec<Kept> {
        kept(&self.home, &self.state.socket)
    }

    /// The blanket check that all the web monitor keeps is its user's
    /// alone (spec #1300, "owner-only files"): each file, folder and
    /// socket of [`Self::kept`] is owned by the user the test runs as, and
    /// nobody else has any permission on it. The harness
    /// makes it before each signal it sends and when it ends a web monitor
    /// that its test left running, so no scenario makes it itself.
    ///
    /// # Panics
    ///
    /// When one is not, naming each and what is wrong with it.
    pub fn check_kept(&self) {
        if let Some(exposed) = self.exposed() {
            panic!("{exposed}");
        }
    }

    /// What [`Self::check_kept`] fails with, when it fails.
    fn exposed(&self) -> Option<String> {
        let exposed = kept::exposed_to_others(&self.kept());
        let all = exposed.join("; ");
        (!exposed.is_empty())
            .then(|| format!("the web monitor keeps what is not its user's alone: {all}"))
    }

    /// Everything it has printed, once it has ended: its stdout and its
    /// stderr.
    fn printed(&mut self) -> (Vec<u8>, Vec<u8>) {
        let empty = || thread::spawn(Vec::new);
        let stdout = std::mem::replace(&mut self.stdout, empty());
        let stderr = std::mem::replace(&mut self.stderr, empty());
        (
            stdout.join().expect("stdout reader"),
            stderr.join().expect("stderr reader"),
        )
    }

    /// Sends it `signal` and waits for it to end: its status, and all it
    /// printed.
    ///
    /// A web monitor that stops gives its web views a bounded time on its
    /// clock to answer their close. A test that only wants it stopped has
    /// web views that never answer, so a clock that stands still is moved
    /// on here until the web monitor has ended. A test of the stop itself
    /// uses [`Self::signal`], moves the clock and then [`Self::ended`].
    pub fn stop(mut self, signal: Signal) -> Output {
        self.signal(signal);
        let clock = self.clock.take();
        self.ends(|| clock.iter().for_each(|clock| clock.move_on(MOVES_ON)))
    }

    /// Stops it as [`Self::stop`] does, for a test that only wants it gone:
    /// what it left, once it ended with the status of [`STOP`].
    ///
    /// # Panics
    ///
    /// When it ends with another status.
    pub fn stopped(self) -> Output {
        let (signal, status) = STOP;
        let stopped = self.stop(signal);
        assert_eq!(stopped.status.code(), Some(status), "{stopped:?}");
        stopped
    }

    /// Waits for it to end by itself: its status, and all it printed, after
    /// the blanket check of what it printed.
    pub fn ended(self) -> Output {
        self.ends(|| {})
    }

    /// [`Self::ended`], doing `meanwhile` at each look that finds it
    /// running.
    fn ends(mut self, meanwhile: impl Fn()) -> Output {
        let status = give_up::wait_for("the web monitor to end", || {
            let ended = self.process_mut().try_wait().expect("poll the web monitor");
            if ended.is_none() {
                meanwhile();
            }
            ended
        });
        let (stdout, stderr) = self.printed();
        check_printed(&self.home, &stdout, &stderr);
        Output {
            status,
            stdout,
            stderr,
        }
    }
}

impl Drop for WebMonitor {
    /// Kills and reaps a web monitor its test left running. Unless the test
    /// has already failed, it first makes the blanket checks of what the web
    /// monitor contacted and of what it keeps, and then that of what it
    /// printed.
    fn drop(&mut self) {
        let failed = thread::panicking();
        // Looked at while it runs, and said once it is ended.
        let wrong = (!failed)
            .then(|| self.contacted().or_else(|| self.exposed()))
            .flatten();
        if matches!(self.process_mut().try_wait(), Ok(None)) {
            run::end(self.state.pid);
        }
        let _ = self.process_mut().kill();
        let _ = self.process_mut().wait();
        if let Some(wrong) = wrong {
            panic!("{wrong}");
        }
        if !failed {
            let (stdout, stderr) = self.printed();
            check_printed(&self.home, &stdout, &stderr);
        }
    }
}

/// How the process `pid` reaches beyond the machine, said in words as
/// [`beyond`] says it, or `None` when every internet socket it holds stays
/// inside, or when `ended` says that it has ended. It asks the operating
/// system until each socket the process holds is one the system lists.
///
/// # Panics
///
/// When the process goes on holding a socket of a kind that is neither an
/// internet socket nor a Unix socket, at the give-up limit.
pub fn reaches_beyond(pid: u32, ended: impl Fn() -> bool) -> Option<String> {
    let what = "the web monitor to hold only sockets that its system lists";
    give_up::wait_for(what, || {
        if ended() {
            return Some(None);
        }
        let held = native::held(pid).ok()??;
        Some(beyond(&held))
    })
}

/// Whether a web monitor that ended with `status` was killed outright, by
/// [`WebMonitor::kill`] or by `c2 web revoke --all`. On Windows, which has
/// no signals, a process that is killed ends with the status 1, which
/// `c2 web` itself never ends with.
pub fn was_killed(status: ExitStatus) -> bool {
    run::was_killed(status)
}

/// Keeps the process `pid` from doing anything, without ending it, until
/// [`thaw`]: a session's daemon, say. [`WebMonitor::freeze`] is for a web
/// monitor.
pub fn freeze(pid: u32) {
    run::freeze(pid);
}

/// Lets the process `pid` go on after [`freeze`]. One that has ended
/// meanwhile stays so.
pub fn thaw(pid: u32) {
    run::thaw(pid);
}

/// Ends the process `pid` outright: it runs nothing more.
pub fn kill(pid: u32) {
    run::kill(pid);
}

/// Types `keys` at the command in `terminal` while it reads nothing, and
/// returns once its terminal holds them all. On macOS and Linux it does as
/// soon as they are sent. On Windows the console is asked: the host passes
/// keys on in its own time. No key may be one that the terminal acts on
/// itself, such as Ctrl+C.
///
/// # Panics
///
/// When the keys cannot be sent, or the command reads them.
pub fn type_ahead(terminal: &mut Terminal, keys: &str) {
    terminal.send(keys).expect("type ahead");
    run::holds(terminal, keys.chars().count());
}

/// The blanket check of what a web monitor of the climon2 home `home`
/// printed: neither a secret nor session text that the run used is in it.
fn check_printed(home: &Path, stdout: &[u8], stderr: &[u8]) {
    for printed in [stdout, stderr] {
        blanket::web::check_held(home, printed, "the web monitor's terminal output");
    }
}

/// Every TCP address the process `pid` listens on, as the operating system
/// lists them, in order.
///
/// # Panics
///
/// When the operating system's list cannot be read.
pub fn listeners(pid: u32) -> Vec<SocketAddr> {
    let mut listeners = native::listeners(pid);
    listeners.sort();
    listeners
}

fn drain(mut pipe: impl Read + Send + 'static) -> JoinHandle<Vec<u8>> {
    thread::spawn(move || {
        let mut bytes = Vec::new();
        pipe.read_to_end(&mut bytes)
            .expect("read the web monitor's output");
        bytes
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpStream;

    #[test]
    fn a_state_is_exactly_its_seven_members() {
        let text = "{\"addresses\":[\"https://web.example.com\"],\"pid\":41873,\"port\":7280,\"since\":1797498720,\
                    \"socket\":\"/run/user/1000/climon2/web.sock\",\"started\":1797498719250000,\"version\":\"1.2.3\"}\n";
        let state = State {
            addresses: vec!["https://web.example.com".to_owned()],
            pid: 41873,
            port: 7280,
            since: 1_797_498_720,
            socket: PathBuf::from("/run/user/1000/climon2/web.sock"),
            started: 1_797_498_719_250_000,
            version: "1.2.3".to_owned(),
        };
        assert_eq!(State::parse(text), Some(state));
        for wrong in [
            "",
            "{}",
            "[]",
            "{\"addresses\":[],\"pid\":41873,\"port\":7280,\"since\":1,\"socket\":\"/s\",\"started\":5,\"version\":\"1.2.3\",\"more\":1}",
            "{\"addresses\":[],\"pid\":41873,\"port\":65536,\"since\":1,\"socket\":\"/s\",\"started\":5,\"version\":\"1.2.3\"}",
            "{\"addresses\":[],\"pid\":\"41873\",\"port\":7280,\"since\":1,\"socket\":\"/s\",\"started\":5,\"version\":\"1.2.3\"}",
            "{\"addresses\":[],\"pid\":41873,\"port\":7280,\"since\":1,\"socket\":\"/s\",\"started\":5,\"version\":1}",
            "{\"addresses\":[],\"pid\":41873,\"port\":7280,\"since\":1,\"socket\":7,\"started\":5,\"version\":\"1.2.3\"}",
            "{\"addresses\":[],\"pid\":41873,\"port\":7280,\"since\":1,\"started\":5,\"version\":\"1.2.3\"}",
            "{\"addresses\":[],\"pid\":41873,\"port\":7280,\"since\":1,\"socket\":\"/s\",\"started\":5}",
            "{\"pid\":41873,\"port\":7280,\"since\":1,\"socket\":\"/s\",\"started\":5,\"version\":\"1.2.3\"}",
            "{\"addresses\":[],\"pid\":41873,\"port\":7280,\"since\":1,\"socket\":\"/s\",\"version\":\"1.2.3\"}",
            "{\"addresses\":[7],\"pid\":41873,\"port\":7280,\"since\":1,\"socket\":\"/s\",\"started\":5,\"version\":\"1.2.3\"}",
            "{\"addresses\":\"\",\"pid\":41873,\"port\":7280,\"since\":1,\"socket\":\"/s\",\"started\":5,\"version\":\"1.2.3\"}",
        ] {
            assert_eq!(State::parse(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn the_state_file_is_in_the_homes_web_folder() {
        let file = state_file(Path::new("/home/u/.climon2"));
        assert_eq!(file, Path::new("/home/u/.climon2/web/state.json"));
    }

    /// A taken port is held at every loopback address, each by its own
    /// listener.
    #[test]
    fn a_taken_port_is_held_at_every_loopback_address() {
        let (port, held) = taken_port();
        let addresses = loopback_addresses(port);
        assert_eq!(addresses[0], SocketAddr::from((Ipv4Addr::LOCALHOST, port)));
        assert_eq!(addresses.len(), 1 + usize::from(has_ipv6_loopback()));
        for address in &addresses[1..] {
            assert_eq!(*address, SocketAddr::from((Ipv6Addr::LOCALHOST, port)));
        }
        let holds: Vec<_> = held.iter().map(|one| one.local_addr().unwrap()).collect();
        assert_eq!(holds, addresses);
        for address in &addresses {
            let error = TcpListener::bind(address).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::AddrInUse, "{address}");
        }
    }

    /// The operating system's list names this process's listeners, with
    /// the address each is bound to, and none it does not have.
    #[test]
    fn the_listeners_of_a_process_are_those_it_holds() {
        let fourth = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let every = TcpListener::bind((Ipv4Addr::UNSPECIFIED, 0)).unwrap();
        let mut held = vec![fourth.local_addr().unwrap(), every.local_addr().unwrap()];
        let sixth =
            has_ipv6_loopback().then(|| TcpListener::bind((Ipv6Addr::LOCALHOST, 0)).unwrap());
        held.extend(sixth.iter().map(|sixth| sixth.local_addr().unwrap()));
        // A connection is no listener.
        let connection = TcpStream::connect(held[0]).unwrap();
        let listed = listeners(std::process::id());
        for address in &held {
            assert!(listed.contains(address), "{address} is not in {listed:?}");
        }
        assert!(
            !listed.contains(&connection.local_addr().unwrap()),
            "{listed:?}"
        );
        assert!(listed.is_sorted(), "{listed:?}");
        let closed = held[0];
        drop(fourth);
        assert!(!listeners(std::process::id()).contains(&closed));
    }

    /// The operating system's list names this process's sockets with what
    /// each is bound and connected to, and the check says which of them
    /// reaches beyond the machine.
    #[test]
    fn the_sockets_of_a_process_are_listed_with_what_they_reach() {
        let inside = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let listens = inside.local_addr().unwrap();
        let connection = TcpStream::connect(listens).unwrap();
        let dials = connection.local_addr().unwrap();
        let datagrams = std::net::UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let listed = || {
            give_up::wait_for("this process's sockets", || {
                native::held(std::process::id()).expect("this process runs")
            })
        };
        let held = listed();
        let socket = |local, remote| Held { local, remote };
        for expected in [
            socket(listens, None),
            socket(dials, Some(listens)),
            socket(datagrams.local_addr().unwrap(), None),
        ] {
            assert!(held.contains(&expected), "{expected:?} is not in {held:?}");
            assert_eq!(beyond(&[expected]), None);
        }
        let every = TcpListener::bind((Ipv4Addr::UNSPECIFIED, 0)).unwrap();
        let every = socket(every.local_addr().unwrap(), None);
        assert!(listed().contains(&every), "{every:?}");
        let said = format!(
            "holds a socket at {}, which is not a loopback address",
            every.local
        );
        assert_eq!(beyond(&[every]), Some(said));
        // One that has ended holds nothing, whatever the system lists.
        assert_eq!(reaches_beyond(std::process::id(), || true), None);
    }
}
