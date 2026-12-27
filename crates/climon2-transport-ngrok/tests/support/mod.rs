//! What the tests of this plugin share: the scripts a provider stand-in
//! plays as `ngrok` 3.39.14, the plugin with a configuration file of the
//! test's own, and the plugin with no loop at all.
#![allow(dead_code)]
#[path = "../../../climon2-plugin-base/tests/checks/served.rs"]
mod served;

use climon2_plugin_base::{
    Ask, Event, Host, Next, Options, Run, RunEnd, Serving, Session, Stopping, Stream, Transport,
};
use climon2_provider_stand_in::{Call, Program, ProviderStandIn, Script};
use climon2_transport_ngrok::{Ngrok, PLUGIN, Surroundings};
use serde_json::{Value, json};
pub use served::Served;
use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

pub const POLL: Duration = Duration::from_secs(5);
pub const RETRY: Duration = Duration::from_secs(60);
pub const MILLISECOND: Duration = Duration::from_millis(1);

pub const VERSION: &[&str] = &["version"];
pub const START: &[&str] = &["start", "--none", "--log", "stdout", "--log-format", "json"];
pub const SAVE: &[&str] = &["config", "add-authtoken"];
pub const NOTHING: [Value; 0] = [];

/// An invented authtoken, which some scripts repeat as ngrok might.
pub const TOKEN: &str = "2pastedInvented_Token00";

const PORT: u16 = 49_152;

/// The plugin, with ngrok's configuration file and variable the test's own:
/// beside the program are the file `ngrok.yml`, and the file `variable`
/// when `NGROK_AUTHTOKEN` is to count as set.
pub struct Here(Ngrok);

impl Transport for Here {
    fn new(serving: Serving, options: Options) -> Result<Self, String> {
        let program = options.get("program").and_then(Value::as_str).unwrap();
        let folder = Path::new(program).parent().unwrap();
        let surroundings = Surroundings {
            configuration: Some(folder.join("ngrok.yml")),
            token: folder.join("variable").exists(),
        };
        Ngrok::within(surroundings, serving, &options).map(Self)
    }

    fn turn(&mut self, now: Duration, event: Event, host: &mut Host) {
        self.0.turn(now, event, host);
    }

    fn wakes(&self) -> Option<Duration> {
        self.0.wakes()
    }
}

pub fn script(name: &str) -> Script {
    let scripts = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/scripts");
    Script::read(&scripts.join(format!("{name}.json")))
}

pub fn state(params: Value) -> Value {
    json!({"jsonrpc": "2.0", "method": "state", "params": params})
}

pub fn starting() -> Value {
    state(json!({"state": "starting"}))
}

pub fn retrying(code: &str, message: &str) -> Value {
    state(json!({"state": "retrying", "code": code, "message": message}))
}

/// What it says once ngrok has a login, until an endpoint is built.
pub fn signed_in() -> Value {
    let message = "this climon2 cannot open an ngrok endpoint yet";
    state(json!({"state": "failed", "code": "unsupported", "message": message}))
}

pub fn needed(message: &str) -> Value {
    state(json!({"state": "sign-in-needed", "message": message}))
}

/// The request `id` of the plugin's for a secret.
pub fn ask(id: i64, text: &str) -> Value {
    let params = json!({"text": text, "hidden": true});
    json!({"jsonrpc": "2.0", "id": id, "method": "ask", "params": params})
}

pub fn show(id: i64, text: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "method": "show", "params": {"text": text}})
}

pub fn done() -> Value {
    json!({"jsonrpc": "2.0", "method": "prompt-done"})
}

pub fn typed(id: i64, line: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": {"answer": line}})
}

pub fn dismissed(id: i64) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": {}})
}

pub fn refused(id: i64, code: &str) -> Value {
    let error = json!({"code": -32000, "message": "words", "data": {"code": code}});
    json!({"jsonrpc": "2.0", "id": id, "error": error})
}

pub const MISSING: &str = "ngrok has no authtoken.";
pub const MALFORMED: &str = "The authtoken is malformed: it is not in the form of one.";
pub const REVOKED: &str = "The authtoken is not valid: it was reset or revoked.";

pub const YOURSELF: &str = "Save yours with: ngrok config add-authtoken TOKEN \
                            (it is on https://dashboard.ngrok.com/get-started/your-authtoken)";

/// What the user is asked, after what is wrong.
pub fn paste(wrong: &str) -> String {
    format!(
        "{wrong} Copy yours from https://dashboard.ngrok.com/get-started/your-authtoken \
         and paste it here. ngrok saves it in its own configuration; climon2 does not keep it."
    )
}

/// What the state says, after what is wrong.
pub fn by_hand(wrong: &str) -> String {
    format!("{wrong} {YOURSELF}")
}

pub fn unsaved() -> String {
    format!("ngrok did not save the authtoken. {YOURSELF}")
}

/// The state and the prompt of a login that is `wrong`, asked as `id`.
pub fn asked_for(id: i64, wrong: &str) -> [Value; 2] {
    [needed(&by_hand(wrong)), ask(id, &paste(wrong))]
}

/// The plugin at the relay end over pipes, driving `provider`.
pub struct Relay {
    pub served: Served,
    pub provider: ProviderStandIn,
    pub folder: tempfile::TempDir,
}

impl Relay {
    /// With ngrok's starts playing `start`.
    pub fn new(start: &str) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let provider = ProviderStandIn::install(Program::Ngrok, folder.path());
        provider.answer(VERSION, script("version"));
        provider.answer(START, script(start));
        provider.answer(SAVE, script("save"));
        Self {
            served: beside(&provider),
            provider,
            folder,
        }
    }

    pub fn becomes(&self, start: &str) {
        self.provider.answer(START, script(start));
    }

    /// The next `N` things it says.
    pub fn says<const N: usize>(&mut self) -> [Value; N] {
        [(); N].map(|()| self.served.next())
    }

    /// Every call whose arguments begin with `words`.
    pub fn calls(&self, words: &[&str]) -> Vec<Call> {
        let calls = self.provider.calls().into_iter();
        calls.filter(|call| begins(call, words)).collect()
    }

    pub fn finish(mut self) {
        self.served.close();
        self.served.over();
    }
}

pub fn begins(call: &Call, words: &[&str]) -> bool {
    let arguments = call.arguments();
    arguments
        .iter()
        .zip(words)
        .filter(|(is, word)| is == word)
        .count()
        == words.len()
}

/// A plugin at the relay end that drives `provider`.
pub fn beside(provider: &ProviderStandIn) -> Served {
    let options = json!({"program": provider.path()});
    let mut served = Served::relay::<Here>(&PLUGIN, PORT, options);
    assert_eq!(served.next(), starting());
    served
}

/// The plugin with no loop and no process: the test plays its loop.
pub struct Bare {
    session: Session<Here>,
    pub now: Duration,
    pub folder: tempfile::TempDir,
}

/// The lines ngrok logs.
pub fn log(message: &str, error: &str) -> String {
    json!({"lvl": "crit", "msg": message, "err": error}).to_string()
}

pub fn failure(code: &str) -> String {
    let text = format!("authentication failed: words.\nYour authtoken: {TOKEN}\r\n\r\n{code}\r\n");
    log("command failed", &text)
}

pub const SESSION: &str = r#"{"lvl":"info","msg":"tunnel session started"}"#;

impl Bare {
    /// The plugin in the `role` that `hello` asks for, which begins by
    /// looking for its program, a file that is there.
    pub fn asked_for(role: Value) -> Self {
        let folder = tempfile::tempdir().unwrap();
        fs::write(folder.path().join("ngrok"), "").unwrap();
        Self::within(folder, role)
    }

    pub fn within(folder: tempfile::TempDir, mut role: Value) -> Self {
        let mut bare = Self {
            session: Session::new(&PLUGIN),
            now: Duration::from_millis(86_400_123),
            folder,
        };
        role["versions"] = json!([1]);
        let program = bare.folder.path().join("ngrok");
        let start = json!({"port": PORT, "options": {"program": program}});
        for (id, method, params) in [(1, "hello", role), (2, "start", start)] {
            let line = json!({"id": id, "method": method, "params": params});
            let line = line.to_string();
            let next = bare.session.hear(bare.now, line.as_bytes());
            assert_eq!(next, Ok(Next::Goes));
        }
        bare
    }

    /// The plugin at the relay end, its program found and its first start
    /// asked for.
    pub fn found() -> (Self, Run) {
        let bare = Self::asked_for(json!({"role": "link", "end": "relay"}));
        bare.finds()
    }

    /// The same when `NGROK_AUTHTOKEN` is set.
    pub fn with_variable() -> (Self, Run) {
        let folder = tempfile::tempdir().unwrap();
        for file in ["ngrok", "variable"] {
            fs::write(folder.path().join(file), "").unwrap();
        }
        Self::within(folder, json!({"role": "web"})).finds()
    }

    fn finds(mut self) -> (Self, Run) {
        self.version();
        assert_eq!(self.said().last(), Some(&starting()));
        let start = self.start();
        (self, start)
    }

    /// The version it asks for now, answered with the oldest one taken.
    pub fn version(&mut self) -> Run {
        let (run, arguments) = self.asked();
        assert_eq!(arguments, VERSION);
        self.prints(run, "ngrok version 3.39.14");
        self.ends(run, 0);
        run
    }

    /// The run it asks for now, to be ended with SIGTERM, of the program and
    /// with no variable set for it, and its arguments.
    pub fn asked(&mut self) -> (Run, Vec<String>) {
        let Some(Ask::Start(run, command, Stopping::Terminate)) = self.session.asked() else {
            panic!("no run was asked for");
        };
        assert_eq!(command.get_program(), self.folder.path().join("ngrok"));
        assert_eq!(command.get_envs().count(), 0);
        let arguments = command
            .get_args()
            .map(|text| text.to_str().unwrap().to_owned());
        (run, arguments.collect())
    }

    /// The start it asks for now: of no endpoint, with a log to read and
    /// with ngrok's own file first if there is one.
    pub fn start(&mut self) -> Run {
        let (run, arguments) = self.asked();
        let (words, files) = arguments.split_at(START.len());
        assert_eq!(words, START);
        let configurations = configurations(files);
        let users = self.configuration();
        let expected = usize::from(users.exists());
        assert_eq!(configurations.len(), expected + 1);
        assert!(configurations[..expected].iter().all(|file| *file == users));
        run
    }

    /// The authtoken it hands to ngrok now.
    pub fn save(&mut self) -> (Run, String) {
        let (run, mut arguments) = self.asked();
        let token = arguments.pop().unwrap();
        assert_eq!(arguments, SAVE);
        (run, token)
    }

    /// ngrok's own configuration file, there or not.
    pub fn configuration(&self) -> PathBuf {
        self.folder.path().join("ngrok.yml")
    }

    pub fn prints(&mut self, run: Run, line: &str) {
        self.prints_on(run, Stream::Output, line);
    }

    pub fn prints_on(&mut self, run: Run, stream: Stream, line: &str) {
        let line = line.to_owned();
        let event = Event::Printed { run, stream, line };
        self.session.ran(self.now, event);
    }

    pub fn ends(&mut self, run: Run, code: i32) {
        self.ends_as(run, RunEnd::Exited(Some(code)));
    }

    pub fn ends_as(&mut self, run: Run, end: RunEnd) {
        self.session.ran(self.now, Event::Ended { run, end });
    }

    /// `run` logs that the login is wrong, by ngrok's code, and is ended.
    pub fn refuses(&mut self, run: Run, code: &str) -> Vec<Value> {
        self.prints(run, &failure(&format!("ERR_NGROK_{code}")));
        assert_eq!(self.ended(), run);
        self.said()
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

    /// Holds that it looks at the file every 5 seconds and does nothing
    /// else until it starts ngrok again after 60, which this gives.
    pub fn starts_again(&mut self) -> Run {
        for _ in 0..11 {
            self.acts(POLL);
            self.rests();
        }
        self.acts(POLL);
        self.start()
    }

    /// When it wants a turn, if ever.
    pub fn wakes(&self) -> Option<Duration> {
        self.session.wakes()
    }

    pub fn said(&mut self) -> Vec<Value> {
        let lines = String::from_utf8(self.session.said()).unwrap();
        let lines = lines.lines();
        lines
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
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

/// The files that `--config` names, in order.
pub fn configurations(arguments: &[String]) -> Vec<PathBuf> {
    let pairs = arguments.chunks(2);
    pairs
        .map(|pair| {
            assert_eq!(pair[0], "--config");
            PathBuf::from(&pair[1])
        })
        .collect()
}
