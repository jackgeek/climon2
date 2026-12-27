//! A plugin's loop on a thread of the test, with the two ends its host
//! holds and a clock the test moves: for a plugin that runs its provider's
//! program, whose place a provider stand-in takes.
//!
//! The clock stands still until the test moves it, and no wait here is a
//! timer: the loop is woken by the next line of its host.
use climon2_plugin_base::{Clock, Plugin, Transport, serve};
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    io::{self, BufRead, BufReader, Write},
    sync::{
        Arc, Mutex,
        mpsc::{Receiver, RecvTimeoutError},
    },
    thread,
    time::Duration,
};

/// No moment is special: the clock does not begin at zero.
const BEGINS: Duration = Duration::from_millis(86_400_123);

/// The clock the test moves. A wait whose time has come is over; any other
/// lasts until a message comes.
#[derive(Clone)]
struct Moved(Arc<Mutex<Duration>>);

impl Clock for Moved {
    fn now(&self) -> Duration {
        *self.0.lock().unwrap()
    }

    fn wait<M>(&self, inbox: &Receiver<M>, until: Option<Duration>) -> Result<M, RecvTimeoutError> {
        if until.is_some_and(|until| until <= self.now()) {
            return Err(RecvTimeoutError::Timeout);
        }
        inbox.recv().map_err(RecvTimeoutError::from)
    }
}

/// A started plugin.
pub struct Served {
    input: Option<io::PipeWriter>,
    output: BufReader<io::PipeReader>,
    clock: Moved,
    /// What it said while the test waited for an answer.
    said: VecDeque<Value>,
    asked: i64,
    served: thread::JoinHandle<io::Result<()>>,
}

impl Served {
    /// Starts `plugin` at the hub end with `options`.
    pub fn hub<T: Transport>(plugin: &'static Plugin, options: Value) -> Self {
        Self::link::<T>(plugin, "hub", json!({"options": options}))
    }

    /// Starts `plugin` at the relay end, for a relay on `port`.
    pub fn relay<T: Transport>(plugin: &'static Plugin, port: u16, options: Value) -> Self {
        let start = json!({"port": port, "options": options});
        Self::link::<T>(plugin, "relay", start)
    }

    /// Starts `plugin` in the web role, for a web monitor on `port`.
    pub fn web<T: Transport>(plugin: &'static Plugin, port: u16, options: Value) -> Self {
        let start = json!({"port": port, "options": options});
        Self::start::<T>(plugin, json!({"role": "web"}), start)
    }

    fn link<T: Transport>(plugin: &'static Plugin, end: &str, start: Value) -> Self {
        Self::start::<T>(plugin, json!({"role": "link", "end": end}), start)
    }

    fn start<T: Transport>(plugin: &'static Plugin, mut hello: Value, start: Value) -> Self {
        let (input, host_writes) = io::pipe().unwrap();
        let (host_reads, output) = io::pipe().unwrap();
        let clock = Moved(Arc::new(Mutex::new(BEGINS)));
        let runs_on = clock.clone();
        let served = thread::spawn(move || serve::<T>(plugin, input, output, &runs_on));
        let mut started = Self {
            input: Some(host_writes),
            output: BufReader::new(host_reads),
            clock,
            said: VecDeque::new(),
            asked: 0,
            served,
        };
        hello["versions"] = json!([1]);
        started.ask("hello", hello);
        let answer = started.ask("start", start);
        assert_eq!(answer["result"], json!({}), "{answer}");
        started
    }

    fn write(&mut self, message: &Value) {
        let input = self.input.as_mut().expect("an open input");
        input.write_all(format!("{message}\n").as_bytes()).unwrap();
    }

    fn read(&mut self) -> Value {
        let mut line = String::new();
        assert_ne!(self.output.read_line(&mut line).unwrap(), 0, "it ended");
        serde_json::from_str(&line).unwrap()
    }

    /// Sends a request and waits for its answer. What it says meanwhile is
    /// kept for [`Served::next`].
    pub fn ask(&mut self, method: &str, params: Value) -> Value {
        self.asked += 1;
        let id = self.asked;
        self.write(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        loop {
            let message = self.read();
            // A request of the plugin's own has a method, whatever its id.
            if message["id"] == id && message.get("method").is_none() {
                return message;
            }
            self.said.push_back(message);
        }
    }

    /// Answers a request of the plugin's own, as `answer` says: a `result`
    /// or an `error`.
    pub fn answer(&mut self, request: &Value, mut answer: Value) {
        answer["jsonrpc"] = "2.0".into();
        answer["id"] = request["id"].clone();
        self.write(&answer);
    }

    pub fn notify(&mut self, method: &str, params: Value) {
        self.write(&json!({"jsonrpc": "2.0", "method": method, "params": params}));
    }

    /// The next notification it sends.
    pub fn next(&mut self) -> Value {
        let kept = self.said.pop_front();
        kept.unwrap_or_else(|| self.read())
    }

    /// Moves the clock on and has the loop notice. It has done all it does
    /// at that time when this returns.
    pub fn advance(&mut self, by: Duration) {
        self.pass(by);
        self.idle();
    }

    /// Moves the clock on and has the loop notice, also after a `stop`.
    pub fn pass(&mut self, by: Duration) {
        *self.clock.0.lock().unwrap() += by;
        self.notify("later", json!({}));
    }

    /// Has the loop finish what it is doing. Gives what it said that
    /// nobody has taken with [`Served::next`].
    pub fn idle(&mut self) -> Vec<Value> {
        self.ask("later", json!({}));
        self.said.iter().cloned().collect()
    }

    /// Closes its input, as a host that is gone does.
    pub fn close(&mut self) {
        self.input = None;
    }

    /// Waits until the loop is over, with everything it ran.
    pub fn over(self) {
        self.served.join().unwrap().unwrap();
    }
}
