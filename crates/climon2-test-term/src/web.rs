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
//!   printed. One that a test leaves running is killed when dropped.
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
//! home's `web` folder, and its listeners. It runs on macOS and Linux; the
//! Windows web monitor comes with
//! [#1433](https://github.com/jackgeek/climon2/issues/1433).
use crate::{Isolation, blanket, give_up, process_command};
use nix::{
    sys::signal::{self, Signal},
    unistd::Pid,
};
use portable_pty::CommandBuilder;
use std::{
    fs,
    io::{self, Read, Write},
    net::{Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{Child, Output, Stdio},
    sync::Mutex,
    thread::{self, JoinHandle},
};

mod contacts;
mod kept;
#[cfg(target_os = "linux")]
#[path = "web/linux.rs"]
mod native;
#[cfg(target_os = "macos")]
#[path = "web/macos.rs"]
mod native;

pub use contacts::{Held, beyond};
pub use kept::{Kept, Kind, exposed, kept};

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
    pub version: String,
}

impl State {
    /// The state `text` holds: one JSON object with exactly these six
    /// members. `None` for anything else.
    pub fn parse(text: &str) -> Option<Self> {
        let value: serde_json::Value = serde_json::from_str(text).ok()?;
        let object = value.as_object().filter(|object| object.len() == 6)?;
        let addresses = object.get("addresses")?.as_array()?.iter();
        let addresses = addresses.map(|address| Some(address.as_str()?.to_owned()));
        Some(Self {
            addresses: addresses.collect::<Option<_>>()?,
            pid: u32::try_from(object.get("pid")?.as_u64()?).ok()?,
            port: u16::try_from(object.get("port")?.as_u64()?).ok()?,
            since: object.get("since")?.as_u64()?,
            socket: PathBuf::from(object.get("socket")?.as_str()?),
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
    /// The process the test started: the web monitor itself, because the
    /// launcher and the CLI become it without starting a new process.
    /// Locked, so that a check can ask whether it has ended while the
    /// test only borrows the web monitor.
    child: Mutex<Child>,
    stdout: JoinHandle<Vec<u8>>,
    stderr: JoinHandle<Vec<u8>>,
    state: State,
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
        let mut child = process
            .spawn()
            .unwrap_or_else(|error| panic!("run {argv:?}: {error}"));
        let stdout = drain(child.stdout.take().expect("piped stdout"));
        let stderr = drain(child.stderr.take().expect("piped stderr"));
        let home = isolation.climon2_home();
        let state_file = state_file(&home);
        let pid = child.id();
        let started = give_up::wait_for("the web monitor to serve or to end", || {
            let serving = fs::read_to_string(&state_file).ok();
            let serving = serving.and_then(|text| State::parse(&text));
            if let Some(state) = serving.filter(|state| state.pid == pid) {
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

    pub fn pid(&self) -> u32 {
        self.child.lock().expect("the web monitor's process").id()
    }

    /// The port its state file names.
    pub fn port(&self) -> u16 {
        self.state.port
    }

    /// What its state file said when it began to serve.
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
    /// lists them, in order.
    pub fn listeners(&self) -> Vec<SocketAddr> {
        listeners(self.pid())
    }

    /// Whether the process still runs.
    pub fn runs(&mut self) -> bool {
        self.process_mut()
            .try_wait()
            .expect("poll the web monitor")
            .is_none()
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

    /// Sends it `signal`, after the blanket checks of what it has contacted
    /// ([`Self::check_contacts`]) and of what it keeps
    /// ([`Self::check_kept`]).
    pub fn signal(&self, signal: Signal) {
        self.check_contacts();
        self.check_kept();
        signal::kill(self.process(), signal).expect("signal the web monitor");
    }

    fn process_mut(&mut self) -> &mut Child {
        self.child.get_mut().expect("the web monitor's process")
    }

    fn process(&self) -> Pid {
        Pid::from_raw(i32::try_from(self.pid()).expect("a process ID"))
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
        if let Some(beyond) = reaches_beyond(self.pid(), || self.has_ended()) {
            panic!("the web monitor {beyond}");
        }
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
    /// the group and everyone else have no permission on it. The harness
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
        let user = nix::unistd::geteuid().as_raw();
        let exposed = exposed(&self.kept(), user);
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
        if !failed {
            self.check_contacts();
        }
        // Looked at while it runs, and said once it is ended.
        let exposed = self.exposed().filter(|_| !failed);
        let _ = self.process_mut().kill();
        let _ = self.process_mut().wait();
        if let Some(exposed) = exposed {
            panic!("{exposed}");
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

/// The blanket check of what a web monitor of the climon2 home `home`
/// printed: neither a secret nor session text that the run used is in it.
fn check_printed(home: &Path, stdout: &[u8], stderr: &[u8]) {
    for printed in [stdout, stderr] {
        blanket::web::check_held(home, printed, "the web monitor's terminal output");
    }
}

/// The web monitor's clock in a test build: the file that the test hook
/// `CLIMON2_WEB_CLOCK` names to it, which the test writes before the web
/// monitor starts. The clock stands still from the start, and reads the
/// milliseconds past the start that the file holds; its date moves on as
/// far from the system's date at the start. A release archive has no hook
/// and reads no such file.
///
/// The web monitor writes each time it read to the file's `.ack` sibling
/// once the turn that read it ends, which [`WebMonitor::move_clock`] waits
/// for.
pub struct WebClock {
    file: PathBuf,
}

impl WebClock {
    /// The clock of `file`, standing at the web monitor's start.
    pub fn stopped(file: PathBuf) -> Self {
        let clock = Self { file };
        clock.set(0);
        clock
    }

    /// The clock whose file `command` names, if it names one. The variable
    /// is known by the end of its name: a hook's whole name in a library
    /// is taken for a shipped one, which `xtask/tests/test_hooks.rs` would
    /// then guard no longer.
    fn named_in(command: &CommandBuilder) -> Option<Self> {
        let mut set = command.iter_full_env_as_str();
        let (_, file) = set.find(|(name, _)| name.ends_with("_WEB_CLOCK"))?;
        let file = PathBuf::from(file);
        Some(Self { file })
    }

    /// The file, for the hook variable that names it.
    pub fn file(&self) -> &Path {
        &self.file
    }

    /// From now on the clock reads `millis` past the start. The file holds
    /// that all at once: no reading finds it half written.
    pub fn set(&self, millis: u64) {
        let written = self.file.with_extension("new");
        fs::write(&written, millis.to_string()).expect("write the web clock");
        fs::rename(&written, &self.file).expect("replace the web clock");
    }

    /// The clock reads `millis` more than it did.
    fn move_on(&self, millis: u64) {
        let stood = fs::read_to_string(&self.file).ok();
        let stood = stood.and_then(|text| text.trim().parse::<u64>().ok());
        self.set(stood.unwrap_or_default().saturating_add(millis));
    }

    /// The last time a turn of the web monitor read and ended at, if any.
    fn acknowledged(&self) -> Option<String> {
        let mut acknowledged = self.file.clone().into_os_string();
        acknowledged.push(".ack");
        fs::read_to_string(acknowledged).ok()
    }
}

/// What a web monitor printed: each line without its local date and time,
/// which every line starts with, as `2026-12-22 14:03:05 `.
///
/// # Panics
///
/// When a line does not start with a date and time.
pub fn lines(printed: &[u8]) -> Vec<String> {
    let text = String::from_utf8(printed.to_vec()).expect("UTF-8 on stdout");
    let undated = |line: &str| {
        let (stamp, rest) = line.split_at_checked(20).unwrap_or((line, ""));
        let shape: String = stamp
            .chars()
            .map(|c| if c.is_ascii_digit() { '0' } else { c })
            .collect();
        assert_eq!(shape, "0000-00-00 00:00:00 ", "{text}");
        rest.to_owned()
    };
    text.lines().map(undated).collect()
}

/// The line a web monitor on `port` prints once it listens, without its
/// date and time (see [`lines`]).
pub fn start_line(port: u16) -> String {
    let addresses: Vec<_> = loopback_addresses(port)
        .iter()
        .map(ToString::to_string)
        .collect();
    format!(
        "c2 web: listening on {}. Press Ctrl+C to stop.",
        addresses.join(" and ")
    )
}

/// The advice every start ends with (resolution #1014, item 31), as a line
/// without its date and time.
pub const ADVICE_LINE: &str = "c2 web: Stop the transport when you stop the web monitor, and \
    take particular care on a machine other people can log in to.";

/// The lines a web monitor on `port` prints of `localhost` when it starts,
/// without their dates and times: the address, and what the web monitor
/// cannot tell of it.
pub fn localhost_lines(port: u16) -> [String; 2] {
    [
        format!("c2 web:   http://localhost:{port}"),
        "c2 web:       The web monitor cannot tell what forwards to this port: whatever does \
         is served as localhost, and only a paired browser gets in."
            .to_owned(),
    ]
}

/// What a web monitor prints of notifications when it starts in a home
/// where no browser has them on and the setting lists no host, without
/// its date and time (see [`lines`]).
pub const NOTIFICATIONS_LINE: &str = "c2 web: notifications: browsers that have them on: 0. They \
    go only to the push services of Apple, Google, Microsoft and Mozilla.";

/// Everything a web monitor on `port` with no public address prints once
/// it listens, without the dates and times: [`start_line`], the lines of
/// `localhost`, the advice and [`NOTIFICATIONS_LINE`].
pub fn start_lines(port: u16) -> Vec<String> {
    let [address, forwarded] = localhost_lines(port);
    vec![
        start_line(port),
        address,
        forwarded,
        ADVICE_LINE.to_owned(),
        NOTIFICATIONS_LINE.to_owned(),
    ]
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

/// Connects to `address`, sends `request` and reads the answer until the
/// other side ends the connection. A connection it reset sent no more.
///
/// # Panics
///
/// When nothing listens at `address`, or the answer does not end within
/// the give-up limit.
pub fn ask(address: SocketAddr, request: &[u8]) -> Vec<u8> {
    ask_in_pieces(address, request, request.len().max(1))
}

/// As [`ask`], with `request` written `piece` bytes at a time, each piece
/// sent on its own, as a slow client's arrives. Nothing waits between
/// the pieces.
///
/// # Panics
///
/// As [`ask`].
pub fn ask_in_pieces(address: SocketAddr, request: &[u8], piece: usize) -> Vec<u8> {
    let mut stream =
        TcpStream::connect(address).unwrap_or_else(|error| panic!("connect to {address}: {error}"));
    give_up::limit_tcp_reads(&stream);
    stream
        .set_nodelay(true)
        .unwrap_or_else(|error| panic!("send pieces to {address} at once: {error}"));
    // The other side may end the connection before it has read everything.
    let _ = request
        .chunks(piece)
        .try_for_each(|piece| stream.write_all(piece));
    let mut answer = Vec::new();
    match stream.read_to_end(&mut answer) {
        Err(error) if error.kind() != io::ErrorKind::ConnectionReset => {
            panic!("read the answer of {address}: {error}")
        }
        _ => answer,
    }
}

/// An HTTP answer, taken apart.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Answer {
    /// The first line, such as `HTTP/1.1 404 Not Found`.
    pub status: String,
    /// Each header's name and value, in order, as sent.
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Answer {
    /// The answer `bytes` hold: a first line and headers, each ended by
    /// CR LF, a blank line and the body. `None` for anything else.
    pub fn parse(bytes: &[u8]) -> Option<Self> {
        let end = bytes.windows(4).position(|window| window == b"\r\n\r\n")?;
        let top = std::str::from_utf8(&bytes[..end]).ok()?;
        let mut lines = top.split("\r\n");
        let status = lines.next()?.to_owned();
        let headers = lines
            .map(|line| {
                let (name, value) = line.split_once(": ")?;
                Some((name.to_owned(), value.to_owned()))
            })
            .collect::<Option<Vec<_>>>()?;
        Some(Self {
            status,
            headers,
            body: bytes[end + 4..].to_vec(),
        })
    }

    /// The value of the one header named `name`, whatever its case.
    pub fn header(&self, name: &str) -> Option<&str> {
        let mut named = self
            .headers
            .iter()
            .filter(|(header, _)| header.eq_ignore_ascii_case(name));
        let (_, value) = named.next()?;
        named.next().is_none().then_some(value.as_str())
    }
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

    #[test]
    fn a_state_is_exactly_its_six_members() {
        let text = "{\"addresses\":[\"https://web.example.com\"],\"pid\":41873,\"port\":7280,\"since\":1797498720,\
                    \"socket\":\"/run/user/1000/climon2/web.sock\",\"version\":\"1.2.3\"}\n";
        let state = State {
            addresses: vec!["https://web.example.com".to_owned()],
            pid: 41873,
            port: 7280,
            since: 1_797_498_720,
            socket: PathBuf::from("/run/user/1000/climon2/web.sock"),
            version: "1.2.3".to_owned(),
        };
        assert_eq!(State::parse(text), Some(state));
        for wrong in [
            "",
            "{}",
            "[]",
            "{\"addresses\":[],\"pid\":41873,\"port\":7280,\"since\":1,\"socket\":\"/s\",\"version\":\"1.2.3\",\"more\":1}",
            "{\"addresses\":[],\"pid\":41873,\"port\":65536,\"since\":1,\"socket\":\"/s\",\"version\":\"1.2.3\"}",
            "{\"addresses\":[],\"pid\":\"41873\",\"port\":7280,\"since\":1,\"socket\":\"/s\",\"version\":\"1.2.3\"}",
            "{\"addresses\":[],\"pid\":41873,\"port\":7280,\"since\":1,\"socket\":\"/s\",\"version\":1}",
            "{\"addresses\":[],\"pid\":41873,\"port\":7280,\"since\":1,\"socket\":7,\"version\":\"1.2.3\"}",
            "{\"addresses\":[],\"pid\":41873,\"port\":7280,\"since\":1,\"version\":\"1.2.3\"}",
            "{\"addresses\":[],\"pid\":41873,\"port\":7280,\"since\":1,\"socket\":\"/s\"}",
            "{\"pid\":41873,\"port\":7280,\"since\":1,\"socket\":\"/s\",\"version\":\"1.2.3\"}",
            "{\"addresses\":[7],\"pid\":41873,\"port\":7280,\"since\":1,\"socket\":\"/s\",\"version\":\"1.2.3\"}",
            "{\"addresses\":\"\",\"pid\":41873,\"port\":7280,\"since\":1,\"socket\":\"/s\",\"version\":\"1.2.3\"}",
        ] {
            assert_eq!(State::parse(wrong), None, "{wrong}");
        }
    }

    /// A web clock's file holds the milliseconds it was last set to, all
    /// at once, and its acknowledgement is what the web monitor last wrote
    /// beside it.
    #[test]
    fn a_web_clocks_file_holds_the_time_it_was_set_to() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("clock");
        let clock = WebClock::stopped(file.clone());
        assert_eq!(clock.file(), file);
        assert_eq!(fs::read_to_string(&file).unwrap(), "0");
        clock.set(86_400_000);
        assert_eq!(fs::read_to_string(&file).unwrap(), "86400000");
        let mut command = CommandBuilder::new("web");
        assert!(WebClock::named_in(&command).is_none());
        command.env("A_WEB_CLOCK", &file);
        WebClock::named_in(&command).unwrap().move_on(1000);
        assert_eq!(fs::read_to_string(&file).unwrap(), "86401000");
        clock.set(86_400_000);
        let left: Vec<_> = fs::read_dir(folder.path()).unwrap().collect();
        assert_eq!(left.len(), 1, "{left:?}");
        assert_eq!(clock.acknowledged(), None);
        fs::write(folder.path().join("clock.ack"), "86400000").unwrap();
        assert_eq!(clock.acknowledged().as_deref(), Some("86400000"));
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

    #[test]
    fn an_answer_is_read_until_its_connection_ends() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let address = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0; 5];
            stream.read_exact(&mut request).unwrap();
            stream.write_all(b"answer to ").unwrap();
            stream.write_all(&request).unwrap();
        });
        assert_eq!(ask(address, b"hello"), b"answer to hello");
        server.join().unwrap();
    }

    #[test]
    fn an_answer_is_taken_apart_at_its_blank_line() {
        let answer = Answer::parse(
            b"HTTP/1.1 404 Not Found\r\nContent-Type: text/plain\r\nX-Twice: 1\r\nx-twice: 2\r\n\r\nNot found\n",
        )
        .unwrap();
        assert_eq!(answer.status, "HTTP/1.1 404 Not Found");
        assert_eq!(answer.headers.len(), 3);
        assert_eq!(answer.header("content-type"), Some("text/plain"));
        assert_eq!(answer.header("Server"), None);
        assert_eq!(answer.header("X-Twice"), None);
        assert_eq!(answer.body, b"Not found\n");
        let bare = Answer::parse(b"HTTP/1.1 204 No Content\r\n\r\n").unwrap();
        assert_eq!((bare.headers.len(), bare.body.len()), (0, 0));
        for wrong in [
            &b""[..],
            b"HTTP/1.1 200 OK\r\n",
            b"HTTP/1.1 200 OK\r\nno colon\r\n\r\n",
        ] {
            assert_eq!(Answer::parse(wrong), None, "{}", wrong.escape_ascii());
        }
    }
}
