//! What the tests of this plugin share: the scripts a provider stand-in
//! plays as `devtunnel` 1.0.2214, the plugin at the hub end over pipes on a
//! clock the test moves, and the plugin with no loop at all.
#![allow(dead_code)]
#[path = "../../../climon2-plugin-base/tests/checks/served.rs"]
mod served;

use climon2_plugin_base::{Ask, Event, Next, Run, RunEnd, Session, Stopping, Stream};
use climon2_provider_stand_in::{Program, ProviderStandIn, Script};
use climon2_transport_devtunnel::{Devtunnel, PLUGIN};
use serde_json::{Value, json};
pub use served::Served;
use std::{path::Path, time::Duration};

pub const POLL: Duration = Duration::from_secs(5);
pub const RECHECK: Duration = Duration::from_secs(60);
pub const PATIENCE: Duration = Duration::from_secs(15);
pub const MILLISECOND: Duration = Duration::from_millis(1);

pub const VERSION: &[&str] = &["--version"];
pub const USER: &[&str] = &["user", "show", "--json"];
pub const LOGIN: &[&str] = &["user", "login", "-d"];
pub const LOGIN_GITHUB: &[&str] = &["user", "login", "-d", "-g"];
pub const NOTHING: [Value; 0] = [];

pub fn script(name: &str) -> Script {
    let scripts = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/scripts");
    Script::read(&scripts.join(format!("{name}.json")))
}

/// A stand-in in `folder` that plays the version 1.0.2214 and `user`, and
/// sign-ins that wait to be released as `signed-in`.
pub fn provider(folder: &Path, user: &str) -> ProviderStandIn {
    let provider = ProviderStandIn::install(Program::Devtunnel, folder);
    provider.answer(VERSION, script("version"));
    provider.answer(USER, script(user));
    provider.answer(LOGIN, script("login-microsoft"));
    provider.answer(LOGIN_GITHUB, script("login-github"));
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

/// The request `id` of the plugin's to show `text`, with the address and
/// the code if it has them.
pub fn show(id: i64, text: &str, offer: Option<(&str, &str)>) -> Value {
    let mut params = json!({"text": text});
    if let Some((url, code)) = offer {
        params["url"] = url.into();
        params["code"] = code.into();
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

/// What the user reads above the address and the code.
pub const SIGN_IN: &str = "Sign in to dev tunnels with your Microsoft account: \
                           open this address and enter the code.";
pub const SIGN_IN_GITHUB: &str = "Sign in to dev tunnels with your GitHub account: \
                                  open this address and enter the code.";

/// The address and the code the script `login-microsoft` prints, and
/// those of `login-github`.
pub const OFFER: (&str, &str) = ("https://microsoft.com/devicelogin", "ABCD12345");
pub const OFFER_GITHUB: (&str, &str) = ("https://github.com/login/device", "ABCD-1234");

/// The line of `login-microsoft` that holds them.
pub const SENTENCE: &str = "To sign in, use a web browser to open the page \
                            https://microsoft.com/devicelogin and enter the code ABCD12345 \
                            to authenticate.";

pub const BY_HAND: &str = "Sign in with: devtunnel user login -d";
pub const UNSHOWN: &str = "devtunnel gave no sign-in address and code that can be shown here. \
                           Sign in with: devtunnel user login -d";
pub const SPENT: &str = "The sign-in did not complete. Sign in with: devtunnel user login -d";

/// What `user show --json` answers with a login and with none.
pub const LOGGED_IN: &str = r#"{"status": "Logged in", "username": "user@example.com"}"#;
pub const NOT_LOGGED_IN: &str = r#"{"status": "Not logged in"}"#;

/// The plugin at the hub end, driving `provider`.
pub struct Hub {
    pub served: Served,
    pub provider: ProviderStandIn,
    _folder: tempfile::TempDir,
}

impl Hub {
    pub fn new(user: &str) -> Self {
        Self::with(user, json!({}))
    }

    /// With `options` beside the program's place.
    pub fn with(user: &str, mut options: Value) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let provider = provider(folder.path(), user);
        options["program"] = json!(provider.path());
        let mut served = Served::hub::<Devtunnel>(&PLUGIN, options);
        assert_eq!(served.next(), state(json!({"state": "starting"})));
        Self {
            served,
            provider,
            _folder: folder,
        }
    }

    pub fn signed_in() -> Self {
        let mut hub = Self::new("user-logged-in");
        assert_eq!([hub.served.next(), hub.served.next()], [up(), ready()]);
        hub
    }

    /// The next answer plays `user`.
    pub fn becomes(&mut self, user: &str) {
        self.provider.answer(USER, script(user));
        self.served.advance(POLL);
    }

    pub fn finish(mut self) {
        self.served.close();
        self.served.over();
    }
}

/// The plugin with no loop and no process: the test plays its loop.
pub struct Bare {
    pub session: Session<Devtunnel>,
    pub now: Duration,
}

impl Bare {
    pub fn started(program: &Path) -> Self {
        Self::with(json!({"program": program}))
    }

    pub fn with(options: Value) -> Self {
        let mut bare = Self {
            session: Session::new(&PLUGIN),
            now: Duration::from_millis(86_400_123),
        };
        let hello = json!({"versions": [1], "role": "link", "end": "hub"});
        let start = json!({"options": options});
        for (id, method, params) in [(1, "hello", hello), (2, "start", start)] {
            let line = json!({"id": id, "method": method, "params": params}).to_string();
            let next = bare.session.hear(bare.now, line.as_bytes());
            assert_eq!(next, Ok(Next::Goes));
        }
        bare
    }

    /// The run it asks for with `arguments`, to be ended as `stopping`
    /// says, with no variable set for it.
    pub fn asked_to(&mut self, arguments: &[&str], stopping: Stopping) -> Run {
        let Some(Ask::Start(run, command, asked)) = self.session.asked() else {
            panic!("no run was asked for");
        };
        assert_eq!(command.get_args().collect::<Vec<_>>(), arguments);
        assert_eq!(command.get_envs().count(), 0);
        assert_eq!(asked, stopping);
        run
    }

    /// The question it asks with `arguments`.
    pub fn asked(&mut self, arguments: &[&str]) -> Run {
        self.asked_to(arguments, Stopping::Terminate)
    }

    /// Has `run` print `line` on its standard output.
    pub fn prints(&mut self, run: Run, line: &str) {
        self.prints_on(run, Stream::Output, line);
    }

    pub fn prints_on(&mut self, run: Run, stream: Stream, line: &str) {
        let line = line.to_owned();
        self.session
            .ran(self.now, Event::Printed { run, stream, line });
    }

    pub fn ends(&mut self, run: Run, end: RunEnd) {
        self.session.ran(self.now, Event::Ended { run, end });
    }

    pub fn answers(&mut self, run: Run, output: &str) {
        for line in output.lines() {
            self.prints(run, line);
        }
        self.ends(run, RunEnd::Exited(Some(0)));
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

    /// The plugin at the hub end with `devtunnel` found, before it first
    /// asks who is signed in.
    pub fn watching() -> Self {
        let program = std::env::current_exe().unwrap();
        Self::watching_with(json!({"program": program}))
    }

    pub fn watching_with(options: Value) -> Self {
        let mut bare = Self::with(options);
        let run = bare.asked(VERSION);
        bare.answers(run, "Tunnel CLI version: 1.0.2214+0123456789");
        assert_eq!(bare.said().len(), 3);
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

    /// Answers the question it asks now with `user`, and gives what it
    /// says to that.
    pub fn user(&mut self, user: &str) -> Vec<Value> {
        let run = self.asked(USER);
        self.answers(run, user);
        self.said()
    }

    /// The same for the question it asks 5 seconds from now.
    pub fn poll(&mut self, user: &str) -> Vec<Value> {
        self.acts(POLL);
        self.user(user)
    }

    /// The question 5 seconds from now ends with `code` after a line of
    /// `errors`.
    pub fn poll_fails(&mut self, errors: &str, code: i32) -> Vec<Value> {
        self.acts(POLL);
        let run = self.asked(USER);
        self.prints_on(run, Stream::Errors, errors);
        self.ends(run, RunEnd::Exited(Some(code)));
        self.said()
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
