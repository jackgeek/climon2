//! What the tests of this plugin share: the scripts a provider stand-in
//! plays as `tailscale` 1.104.2, the plugin at the hub end over pipes on a
//! clock the test moves, and the plugin with no loop at all.
#![allow(dead_code)]
#[path = "../../../climon2-plugin-base/tests/checks/served.rs"]
mod served;

use climon2_plugin_base::{Ask, Event, Next, Run, RunEnd, Session, Stream};
use climon2_provider_stand_in::{Program, ProviderStandIn, Script};
use climon2_transport_tailscale::{PLUGIN, Tailscale};
use serde_json::{Value, json};
pub use served::Served;
use std::{path::Path, time::Duration};

pub const POLL: Duration = Duration::from_secs(5);
pub const RECHECK: Duration = Duration::from_secs(60);
pub const PATIENCE: Duration = Duration::from_secs(15);
pub const MILLISECOND: Duration = Duration::from_millis(1);

pub const STATUS: &[&str] = &["status", "--json"];
pub const NOTHING: [Value; 0] = [];

pub fn script(name: &str) -> Script {
    let scripts = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/scripts");
    Script::read(&scripts.join(format!("{name}.json")))
}

pub const LOGIN: &[&str] = &["login"];

/// A stand-in in `folder` that plays the version 1.104.2 and `status`, and
/// a sign-in that waits to be released as `signed-in`.
pub fn provider(folder: &Path, status: &str) -> ProviderStandIn {
    let provider = ProviderStandIn::install(Program::Tailscale, folder);
    provider.answer(&["version"], script("version"));
    provider.answer(STATUS, script(status));
    provider.answer(LOGIN, script("login"));
    provider
}

pub fn state(params: Value) -> Value {
    json!({"jsonrpc": "2.0", "method": "state", "params": params})
}

pub fn retrying(code: &str, message: &str) -> Value {
    state(json!({"state": "retrying", "code": code, "message": message}))
}

pub fn up() -> Value {
    state(json!({"state": "up"}))
}

pub fn ready() -> Value {
    json!({"jsonrpc": "2.0", "method": "ready"})
}

/// The state while a sign-in is needed, with why if it says so.
pub fn needed(message: Option<&str>) -> Value {
    let mut params = json!({"state": "sign-in-needed"});
    if let Some(message) = message {
        params["message"] = message.into();
    }
    state(params)
}

/// The request `id` of the plugin's to show `text`, with `url` if it has
/// one.
pub fn show(id: i64, text: &str, url: Option<&str>) -> Value {
    let mut params = json!({"text": text});
    if let Some(url) = url {
        params["url"] = url.into();
    }
    json!({"jsonrpc": "2.0", "id": id, "method": "show", "params": params})
}

pub fn done() -> Value {
    json!({"jsonrpc": "2.0", "method": "prompt-done"})
}

/// The host's answer to a prompt that its user dismissed.
pub fn dismissed(id: i64) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": {}})
}

/// The host's refusal of a prompt with `code`.
pub fn refused(id: i64, code: &str) -> Value {
    let error = json!({"code": -32000, "message": "words", "data": {"code": code}});
    json!({"jsonrpc": "2.0", "id": id, "error": error})
}

/// What the user reads above the address to sign in at.
pub const SIGN_IN: &str =
    "Sign in to Tailscale at this address to connect this machine to your tailnet.";

/// The address the script `login` prints.
pub const ADDRESS: &str = "https://login.tailscale.com/a/1a2b3c4d5e6f";

pub const UNAPPROVED: &str =
    "Tailscale is waiting for an administrator of your tailnet to approve this machine.";

pub const BY_HAND: &str = "Tailscale gave no sign-in address that can be shown here. \
                           Sign in with: tailscale login";

/// What a user whom Tailscale refuses the sign-in reads: `sudo` where
/// there is one.
pub fn denied() -> &'static str {
    if cfg!(windows) {
        BY_HAND
    } else {
        "Tailscale does not let this user sign in. Run: sudo tailscale login"
    }
}

pub const PORT: u16 = 49_152;

/// The forward of the relay end, to the relay's port on loopback.
pub const SERVE: &[&str] = &["serve", "--tcp=49152", "tcp://127.0.0.1:49152"];

/// What the command says once it serves.
pub const SERVES: &str = "Press Ctrl+C to exit.";

/// The state once a hub can dial the relay at `host` and `port`.
pub fn up_at(host: &str, port: u16) -> Value {
    state(json!({"state": "up", "addresses": [{"host": host, "port": port}]}))
}

/// This machine's name in the statuses the scripts play.
pub const NAME: &str = "my-laptop.tail0a1b2.ts.net";

/// What a user whom Tailscale lets serve nothing reads.
pub fn not_the_operator() -> String {
    if cfg!(windows) {
        "Tailscale did not serve the port: \
         sending serve config: Access denied: serve config denied"
            .to_owned()
    } else {
        "Tailscale does not let this user serve a port. \
         Run once: sudo tailscale set --operator=$USER"
            .to_owned()
    }
}

/// What an address of the web role leads to by either command.
pub const TARGET: &str = "http://127.0.0.1:49152";

/// The state once a browser can reach the web monitor at `origin`, which
/// the user's own devices alone can read.
pub fn up_on(origin: &str, reach: &str) -> Value {
    let address = json!({"origin": origin, "reads": "devices", "reach": reach});
    state(json!({"state": "up", "addresses": [address]}))
}

pub const CERTIFICATES: &str = "HTTPS certificates must be enabled for your tailnet before \
                                Tailscale can serve the web monitor. This page says how.";
pub const CERTIFICATES_PAGE: &str = "https://tailscale.com/docs/how-to/set-up-https-certificates";

/// The state while the certificates are missing and no prompt says so.
pub fn uncertified() -> Value {
    let message = format!("{CERTIFICATES} {CERTIFICATES_PAGE}");
    retrying("provider-error", &message)
}

pub fn silent() -> Value {
    retrying("provider-error", "Tailscale did not answer")
}

/// The plugin at the hub end, driving `provider`.
pub struct Hub {
    pub served: Served,
    pub provider: ProviderStandIn,
    _folder: tempfile::TempDir,
}

impl Hub {
    pub fn new(status: &str) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let provider = provider(folder.path(), status);
        let program = json!({"program": provider.path()});
        let mut served = Served::hub::<Tailscale>(&PLUGIN, program);
        assert_eq!(served.next(), state(json!({"state": "starting"})));
        Self {
            served,
            provider,
            _folder: folder,
        }
    }

    pub fn running(status: &str) -> Self {
        let mut hub = Self::new(status);
        assert_eq!([hub.served.next(), hub.served.next()], [up(), ready()]);
        hub
    }

    /// The next status plays `status`.
    pub fn becomes(&mut self, status: &str) {
        self.provider.answer(STATUS, script(status));
        self.served.advance(POLL);
    }

    pub fn finish(mut self) {
        self.served.close();
        self.served.over();
    }
}

/// The plugin at the relay end, for a relay on [`PORT`], driving
/// `provider`.
pub struct Relay {
    pub served: Served,
    pub provider: ProviderStandIn,
    _folder: tempfile::TempDir,
}

impl Relay {
    pub fn new(status: &str, serve: &str) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let provider = provider(folder.path(), status);
        provider.answer(&["serve"], script(serve));
        let program = json!({"program": provider.path()});
        let mut served = Served::relay::<Tailscale>(&PLUGIN, PORT, program);
        assert_eq!(served.next(), state(json!({"state": "starting"})));
        Self {
            served,
            provider,
            _folder: folder,
        }
    }

    /// The next status plays `status`.
    pub fn becomes(&mut self, status: &str) {
        self.provider.answer(STATUS, script(status));
        self.served.advance(POLL);
    }
}

/// The plugin in the web role, for a web monitor on [`PORT`], driving
/// `provider`.
pub struct Web {
    pub served: Served,
    pub provider: ProviderStandIn,
    _folder: tempfile::TempDir,
}

impl Web {
    /// `serve` plays every command that serves, `tailscale serve` or
    /// `tailscale funnel`.
    pub fn new(status: &str, serve: &str, mut options: Value) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let provider = provider(folder.path(), status);
        for command in ["serve", "funnel"] {
            provider.answer(&[command], script(serve));
        }
        options["program"] = json!(provider.path());
        let mut served = Served::web::<Tailscale>(&PLUGIN, PORT, options);
        assert_eq!(served.next(), state(json!({"state": "starting"})));
        Self {
            served,
            provider,
            _folder: folder,
        }
    }

    /// The next status plays `status`.
    pub fn becomes(&mut self, status: &str) {
        self.provider.answer(STATUS, script(status));
        self.served.advance(POLL);
    }

    /// Every command that was to serve, in order.
    pub fn serves(&self) -> Vec<Vec<String>> {
        let calls = self.provider.calls().into_iter();
        let arguments = calls.map(|call| call.arguments().to_vec());
        arguments
            .filter(|arguments| arguments != &["version"] && arguments != STATUS)
            .collect()
    }

    pub fn finish(mut self) {
        self.served.close();
        self.served.over();
    }
}

/// The plugin with no loop and no process: the test plays its loop.
pub struct Bare {
    pub session: Session<Tailscale>,
    pub now: Duration,
}

impl Bare {
    pub fn started(program: &Path) -> Self {
        let options = json!({"options": {"program": program}});
        Self::serving(json!({"role": "link", "end": "hub"}), options)
    }

    /// The plugin in the role `hello` asks for, which `start` starts.
    fn serving(mut hello: Value, start: Value) -> Self {
        let mut bare = Self {
            session: Session::new(&PLUGIN),
            now: Duration::from_millis(86_400_123),
        };
        hello["versions"] = json!([1]);
        for (id, method, params) in [(1, "hello", hello), (2, "start", start)] {
            let line = json!({"id": id, "method": method, "params": params}).to_string();
            let next = bare.session.hear(bare.now, line.as_bytes());
            assert_eq!(next, Ok(Next::Goes));
        }
        bare
    }

    /// The run it asks for with `arguments`.
    pub fn asked(&mut self, arguments: &[&str]) -> Run {
        let Some(Ask::Start(run, command, _)) = self.session.asked() else {
            panic!("no run was asked for");
        };
        assert_eq!(command.get_args().collect::<Vec<_>>(), arguments);
        run
    }

    pub fn answers(&mut self, run: Run, output: &str) {
        for line in output.lines() {
            let (stream, line) = (Stream::Output, line.to_owned());
            self.session
                .ran(self.now, Event::Printed { run, stream, line });
        }
        let end = RunEnd::Exited(Some(0));
        self.session.ran(self.now, Event::Ended { run, end });
    }

    /// Holds that it next acts `after` from now, not a millisecond sooner.
    pub fn acts(&mut self, after: Duration) {
        let due = self.now + after;
        assert_eq!(self.session.wakes(), Some(due));
        self.session.wake(due - MILLISECOND);
        assert!(self.session.asked().is_none());
        assert_eq!(self.session.wakes(), Some(due));
        self.now = due;
        self.session.wake(due);
    }

    /// The plugin at the hub end with `tailscale` found, before its first
    /// status.
    pub fn watching() -> Self {
        Self::found(Self::started(&std::env::current_exe().unwrap()))
    }

    /// The same at the relay end, for a relay on `port`.
    pub fn forwarding(port: u16, mut options: Value) -> Self {
        options["program"] = json!(std::env::current_exe().unwrap());
        let start = json!({"port": port, "options": options});
        let relay = json!({"role": "link", "end": "relay"});
        Self::found(Self::serving(relay, start))
    }

    /// The same in the web role, for a web monitor on [`PORT`].
    pub fn publishing(mut options: Value) -> Self {
        options["program"] = json!(std::env::current_exe().unwrap());
        let start = json!({"port": PORT, "options": options});
        Self::found(Self::serving(json!({"role": "web"}), start))
    }

    fn found(mut bare: Self) -> Self {
        let run = bare.asked(&["version"]);
        bare.answers(run, "1.104.2");
        bare.said();
        bare
    }

    /// What it said to its host since this was last asked.
    pub fn said(&mut self) -> Vec<Value> {
        let lines = String::from_utf8(self.session.said()).unwrap();
        let lines = lines.lines();
        lines
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    /// Answers the status it asks for now with `status`, and gives what it
    /// says to that.
    pub fn status(&mut self, status: &Value) -> Vec<Value> {
        let run = self.asked(STATUS);
        self.answers(run, &status.to_string());
        self.said()
    }

    /// The same for the status it asks for 5 seconds from now.
    pub fn poll(&mut self, status: &Value) -> Vec<Value> {
        self.acts(POLL);
        self.status(status)
    }

    /// The status it asks for 5 seconds from now does not come in its 15
    /// seconds. Gives what it says to that.
    pub fn misses(&mut self) -> Vec<Value> {
        self.acts(POLL);
        let asked = self.asked(STATUS);
        self.acts(PATIENCE);
        assert_eq!(self.ended(), asked);
        self.said()
    }

    /// Has `run` print `line` on its standard error.
    pub fn prints(&mut self, run: Run, line: &str) {
        let (stream, line) = (Stream::Errors, line.to_owned());
        self.session
            .ran(self.now, Event::Printed { run, stream, line });
    }

    pub fn ends(&mut self, run: Run, end: RunEnd) {
        self.session.ran(self.now, Event::Ended { run, end });
    }

    /// Its host says `line`. Gives what it says to that.
    pub fn hears(&mut self, line: &Value) -> Vec<Value> {
        let next = self.session.hear(self.now, line.to_string().as_bytes());
        assert_eq!(next, Ok(Next::Goes));
        self.said()
    }

    /// The run it asks to be ended.
    pub fn ended(&mut self) -> Run {
        match self.session.asked() {
            Some(Ask::End(run)) => run,
            _ => panic!("no run was ended"),
        }
    }

    /// Holds that it asks for nothing.
    pub fn rests(&mut self) {
        assert!(self.session.asked().is_none());
    }
}
