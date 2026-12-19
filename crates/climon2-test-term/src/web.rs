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
//!
//! Every wait is for an effect, with the give-up limit ([`give_up`]): no
//! helper here waits for time to pass. The harness knows the web monitor
//! only by what it leaves on disk and on the network: its state file in the
//! home's `web` folder, and its listeners. It runs on macOS and Linux; the
//! Windows web monitor comes with
//! [#1433](https://github.com/jackgeek/climon2/issues/1433).
use crate::{Isolation, give_up, process_command};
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
    thread::{self, JoinHandle},
};

#[cfg(target_os = "linux")]
#[path = "web/linux.rs"]
mod native;
#[cfg(target_os = "macos")]
#[path = "web/macos.rs"]
mod native;

/// How often a start on a free port is tried again when another program
/// took the port between the harness finding it free and the web monitor
/// binding it.
const TRIES: usize = 10;

/// What a web monitor's state file says of it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct State {
    pub pid: u32,
    pub port: u16,
    /// When it started, in seconds since the Unix epoch.
    pub since: u64,
    pub version: String,
}

impl State {
    /// The state `text` holds: one JSON object with exactly these four
    /// members. `None` for anything else.
    pub fn parse(text: &str) -> Option<Self> {
        let value: serde_json::Value = serde_json::from_str(text).ok()?;
        let object = value.as_object().filter(|object| object.len() == 4)?;
        Some(Self {
            pid: u32::try_from(object.get("pid")?.as_u64()?).ok()?,
            port: u16::try_from(object.get("port")?.as_u64()?).ok()?,
            since: object.get("since")?.as_u64()?,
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
    child: Child,
    stdout: JoinHandle<Vec<u8>>,
    stderr: JoinHandle<Vec<u8>>,
    state: State,
    state_file: PathBuf,
}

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
        let state_file = state_file(&isolation.climon2_home());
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
                child,
                stdout,
                stderr,
                state,
                state_file,
            }),
            Err(status) => Err(Output {
                status,
                stdout: stdout.join().expect("stdout reader"),
                stderr: stderr.join().expect("stderr reader"),
            }),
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
        self.child.id()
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
        self.child
            .try_wait()
            .expect("poll the web monitor")
            .is_none()
    }

    /// Sends it `signal`.
    pub fn signal(&self, signal: Signal) {
        let pid = Pid::from_raw(i32::try_from(self.pid()).expect("a process ID"));
        signal::kill(pid, signal).expect("signal the web monitor");
    }

    /// Sends it `signal` and waits for it to end: its status, and all it
    /// printed.
    pub fn stop(self, signal: Signal) -> Output {
        self.signal(signal);
        self.ended()
    }

    /// Waits for it to end by itself: its status, and all it printed.
    pub fn ended(mut self) -> Output {
        let status = give_up::wait_for("the web monitor to end", || {
            self.child.try_wait().expect("poll the web monitor")
        });
        let empty = || thread::spawn(Vec::new);
        let stdout = std::mem::replace(&mut self.stdout, empty());
        let stderr = std::mem::replace(&mut self.stderr, empty());
        Output {
            status,
            stdout: stdout.join().expect("stdout reader"),
            stderr: stderr.join().expect("stderr reader"),
        }
    }
}

impl Drop for WebMonitor {
    /// Kills and reaps a web monitor its test left running.
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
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

/// Connects to `address`, sends `request` and reads the answer until the
/// other side ends the connection. A connection it reset sent no more.
///
/// # Panics
///
/// When nothing listens at `address`, or the answer does not end within
/// the give-up limit.
pub fn ask(address: SocketAddr, request: &[u8]) -> Vec<u8> {
    let mut stream =
        TcpStream::connect(address).unwrap_or_else(|error| panic!("connect to {address}: {error}"));
    give_up::limit_tcp_reads(&stream);
    // The other side may end the connection before it has read everything.
    let _ = stream.write_all(request);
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
    fn a_state_is_exactly_its_four_members() {
        let text = "{\"pid\":41873,\"port\":7280,\"since\":1797498720,\"version\":\"1.2.3\"}\n";
        let state = State {
            pid: 41873,
            port: 7280,
            since: 1_797_498_720,
            version: "1.2.3".to_owned(),
        };
        assert_eq!(State::parse(text), Some(state));
        for wrong in [
            "",
            "{}",
            "[]",
            "{\"pid\":41873,\"port\":7280,\"since\":1,\"version\":\"1.2.3\",\"more\":1}",
            "{\"pid\":41873,\"port\":65536,\"since\":1,\"version\":\"1.2.3\"}",
            "{\"pid\":\"41873\",\"port\":7280,\"since\":1,\"version\":\"1.2.3\"}",
            "{\"pid\":41873,\"port\":7280,\"since\":1,\"version\":1}",
            "{\"pid\":41873,\"port\":7280,\"since\":1}",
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
