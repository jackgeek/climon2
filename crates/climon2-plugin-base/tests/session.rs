//! The plugin's side of the exchange, line by line, at times the test
//! gives, and the loop that carries it over pipes on a clock of the test's.
mod sample;

use climon2_plugin_base::{
    Broken, Clock, Code, Host, Next, Reach, Reads, Session, State, System, Trouble, WebAddress,
    serve,
};
use sample::{POLL, SAMPLE, Sample};
use serde_json::{Value, json};
use std::{
    cell::Cell,
    fs,
    io::{self, BufRead, BufReader, Write},
    path::Path,
    sync::mpsc::{Receiver, RecvTimeoutError, channel},
    thread,
    time::Duration,
};

/// No moment is special: the clock does not begin at zero.
const NOW: Duration = Duration::from_millis(86_400_123);
const MILLISECOND: Duration = Duration::from_millis(1);

struct Exchange(Session<Sample>);

impl Exchange {
    fn new() -> Self {
        Self(Session::new(&SAMPLE))
    }

    fn hears(&mut self, message: Value) -> Result<Next, Broken> {
        self.0.hear(NOW, message.to_string().as_bytes())
    }

    /// The answer to a request the exchange goes on after.
    fn asked(&mut self, id: i64, method: &str, params: Value) -> Vec<Value> {
        let line = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        assert_eq!(self.hears(line), Ok(Next::Goes));
        self.said()
    }

    fn said(&mut self) -> Vec<Value> {
        let said = String::from_utf8(self.0.said()).unwrap();
        let lines = said.lines();
        lines
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    fn greeted(role: Value) -> Self {
        let mut exchange = Self::new();
        let said = exchange.asked(1, "hello", role);
        assert_eq!(said[0]["result"]["name"], "sample");
        exchange
    }

    fn hub() -> Self {
        let mut exchange = Self::greeted(json!({"versions": [1], "role": "link", "end": "hub"}));
        exchange.asked(2, "start", json!({"options": {}}));
        exchange
    }
}

fn error(id: i64, number: i64, code: &str, message: &str) -> Value {
    let error = json!({"code": number, "message": message, "data": {"code": code}});
    json!({"jsonrpc": "2.0", "id": id, "error": error})
}

fn internal(id: i64, message: &str) -> Value {
    error(id, -32000, "internal", message)
}

fn state(params: Value) -> Value {
    json!({"jsonrpc": "2.0", "method": "state", "params": params})
}

#[test]
fn start_hands_over_what_is_served_and_nothing_is_said_before_its_answer() {
    let web = json!({"versions": [2, 1], "role": "web", "capabilities": ["later"]});
    let relay = json!({"versions": [1], "role": "link", "end": "relay"});
    let hub = json!({"versions": [1], "role": "link", "end": "hub"});
    for (role, start, serving) in [
        (
            web,
            json!({"port": 8080, "options": {}}),
            "Web { port: 8080 }",
        ),
        (
            relay,
            json!({"port": 7222, "options": {}}),
            "Relay { port: 7222 }",
        ),
        (hub, json!({"options": {}, "port": 7222}), "Hub"),
    ] {
        let mut exchange = Exchange::greeted(role);
        let expected = [
            json!({"jsonrpc": "2.0", "id": 9, "result": {}}),
            state(json!({"state": "starting"})),
            state(json!({"state": "retrying", "code": "not-ready", "message": serving})),
        ];
        assert_eq!(exchange.asked(9, "start", start), expected);
    }
}

/// Rule 4: `hello` has no effect, and rule 6: what is missing is an error.
#[test]
fn a_hello_it_cannot_use_is_an_error_and_never_read_as_any() {
    for (params, wrong) in [
        (json!({"role": "web"}), "hello has no versions"),
        (
            json!({"versions": 1, "role": "web"}),
            "hello has no versions",
        ),
        (json!({"versions": [1]}), "hello has no role it knows"),
        (
            json!({"versions": [1], "role": "all"}),
            "hello has no role it knows",
        ),
        (
            json!({"versions": [1], "role": "link"}),
            "hello has no role it knows",
        ),
        (
            json!({"versions": [1], "role": "link", "end": "both"}),
            "hello has no role it knows",
        ),
    ] {
        let mut exchange = Exchange::new();
        assert_eq!(exchange.asked(1, "hello", params), [internal(1, wrong)]);
    }
}

#[test]
fn a_version_it_does_not_speak_ends_it() {
    let mut exchange = Exchange::new();
    let params = json!({"versions": [2, 3], "role": "web"});
    let hello = json!({"jsonrpc": "2.0", "id": 1, "method": "hello", "params": params});
    assert_eq!(exchange.hears(hello), Ok(Next::Ends));
    let speaks = "this plugin speaks version 1";
    let expected = error(1, -32000, "unsupported-version", speaks);
    assert_eq!(exchange.said(), [expected]);
}

#[test]
fn a_start_it_cannot_use_is_an_error_and_starts_nothing() {
    let web = || Exchange::greeted(json!({"versions": [1], "role": "web"}));
    for (params, wrong) in [
        (json!({"options": {}}), "start has no port"),
        (json!({"port": "8080", "options": {}}), "start has no port"),
        (json!({"port": 0, "options": {}}), "start has no port"),
        (json!({"port": 65_536, "options": {}}), "start has no port"),
        (json!({"port": 8080}), "start has no options"),
        (json!({"port": 8080, "options": []}), "start has no options"),
    ] {
        let mut exchange = web();
        assert_eq!(exchange.asked(2, "start", params), [internal(2, wrong)]);
        assert_eq!(exchange.0.wakes(), None);
    }
}

#[test]
fn options_are_judged_by_the_list_and_then_by_the_transport() {
    let port = "port must be a port number from 1 to 65535";
    for (options, wrong) in [
        (json!({"publik": true}), "unknown option publik"),
        (json!({"public": "true"}), "public must be true or false"),
        (json!({"mark": 1}), "mark must be text that is not empty"),
        (json!({"mark": ""}), "mark must be text that is not empty"),
        // A retired option keeps its type.
        (json!({"port": 0}), port),
        (json!({"port": 65_536}), port),
        (json!({"port": -1}), port),
        (json!({"port": 443, "zone": 1}), "unknown option zone"),
        (json!({"mark": "nowhere"}), "mark must be somewhere"),
    ] {
        let mut exchange = Exchange::greeted(json!({"versions": [1], "role": "web"}));
        let said = exchange.asked(2, "start", json!({"port": 1, "options": options}));
        assert_eq!(said, [error(2, -32000, "bad-options", wrong)]);
    }
    let mut exchange = Exchange::greeted(json!({"versions": [1], "role": "web"}));
    let good = json!({"public": true, "port": 65_535});
    let said = exchange.asked(2, "start", json!({"port": 65_535, "options": good}));
    assert_eq!(said[0]["result"], json!({}));
}

#[test]
fn a_message_out_of_order_is_an_error() {
    let hello = json!({"versions": [1], "role": "web"});
    let mut exchange = Exchange::new();
    let start = json!({"port": 1, "options": {}});
    let early = internal(1, "start came out of order");
    assert_eq!(exchange.asked(1, "start", start.clone()), [early]);
    let mut exchange = Exchange::greeted(hello.clone());
    let twice = internal(2, "hello came twice");
    assert_eq!(exchange.asked(2, "hello", hello), [twice]);
    exchange.asked(3, "start", start.clone());
    let again = internal(4, "start came out of order");
    assert_eq!(exchange.asked(4, "start", start), [again]);
    // The web role is never asked for a relay.
    let resolve = json!({"relay": "a", "address": "b", "label": "c"});
    let wrong = internal(5, "resolve came out of order");
    assert_eq!(exchange.asked(5, "resolve", resolve), [wrong]);
}

#[test]
fn the_hub_end_is_asked_about_each_relay() {
    let mut exchange = Exchange::hub();
    let resolve = json!({"relay": "5f0c", "address": "my-pc:7420", "label": "my box"});
    let said = exchange.asked(3, "resolve", resolve.clone());
    let expected = error(3, -32000, "not-ready", "5f0c my-pc:7420 my box");
    assert_eq!(said, [expected]);
    for missing in ["relay", "address", "label"] {
        let mut resolve = resolve.clone();
        resolve.as_object_mut().unwrap().remove(missing);
        let said = exchange.asked(4, "resolve", resolve);
        assert_eq!(said, [internal(4, "resolve lacks a field")], "{missing}");
    }
}

/// Rule 5: the contract may grow.
#[test]
fn what_it_does_not_know_is_refused_or_ignored_and_it_goes_on() {
    let mut exchange = Exchange::hub();
    let said = exchange.asked(7, "later", json!({}));
    assert_eq!(said, [error(7, -32601, "unsupported", "Method not found")]);
    for line in [
        json!({"jsonrpc": "2.0", "method": "later", "params": {"a": 1}}),
        json!({"jsonrpc": "2.0", "id": 8, "result": {}}),
        json!({"jsonrpc": "2.0", "id": 9, "error": {"code": 1, "message": ""}}),
    ] {
        assert_eq!(exchange.hears(line), Ok(Next::Goes));
        assert_eq!(exchange.said(), [] as [Value; 0]);
    }
}

#[test]
fn stop_ends_it_and_a_line_that_is_no_message_breaks_it() {
    let mut exchange = Exchange::new();
    let stop = json!({"jsonrpc": "2.0", "method": "stop"});
    assert_eq!(exchange.hears(stop), Ok(Next::Ends));
    for broken in ["", "x", "[]", "{\"id\":\"1\",\"method\":\"hello\"}"] {
        let broken = Exchange::new().0.hear(NOW, broken.as_bytes());
        assert_eq!(broken, Err(Broken));
    }
}

/// The pair of checks every timer of a plugin gets: a millisecond short of
/// its bound nothing happens, and at the bound it acts, once.
#[test]
fn a_transport_is_woken_at_the_time_it_asked_for_and_not_before() {
    let mut exchange = Exchange::new();
    exchange.0.wake(NOW);
    assert_eq!(exchange.0.wakes(), None);
    let mut exchange = Exchange::hub();
    assert_eq!(exchange.0.wakes(), Some(NOW + POLL));
    exchange.0.wake(NOW + POLL - MILLISECOND);
    assert_eq!(exchange.said(), [] as [Value; 0]);
    exchange.0.wake(NOW + POLL);
    assert_eq!(exchange.said(), [state(json!({"state": "up"}))]);
    exchange.0.wake(NOW + POLL);
    assert_eq!(exchange.said(), [] as [Value; 0]);
}

/// Every state and every code in the contract's words.
#[test]
fn a_state_and_its_code_are_said_in_the_contracts_words() {
    let trouble = |code| Trouble::new(code, "words");
    let codes = [
        (Code::UnsupportedVersion, "unsupported-version"),
        (Code::Unsupported, "unsupported"),
        (Code::BadOptions, "bad-options"),
        (Code::NotSignedIn, "not-signed-in"),
        (Code::ProviderMissing, "provider-missing"),
        (Code::ProviderError, "provider-error"),
        (Code::NotReady, "not-ready"),
        (Code::Internal, "internal"),
    ];
    for (code, word) in codes {
        let failed = json!({"state": "failed", "code": word, "message": "words"});
        assert_eq!(shown(&State::Failed(trouble(code))), failed);
    }
    assert_eq!(
        shown(&State::SignInNeeded { message: None }),
        json!({"state": "sign-in-needed"})
    );
}

/// An address of the web role says who reads and who reaches it, each a
/// field of its own.
#[test]
fn a_web_address_is_said_with_its_two_facts() {
    let provider = Reads::Provider("Microsoft".to_owned());
    for (reads, reach, facts) in [
        (
            Reads::Devices,
            Reach::Gated,
            json!({"reads": "devices", "reach": "gated"}),
        ),
        (
            provider,
            Reach::Open,
            json!({"reads": "provider", "provider": "Microsoft", "reach": "open"}),
        ),
    ] {
        let origin = "https://my-pc.example".to_owned();
        let mut address = facts;
        address["origin"] = json!(origin);
        let addresses = vec![WebAddress {
            origin,
            reads,
            reach,
        }];
        let up = json!({"state": "up", "addresses": [address]});
        assert_eq!(shown(&State::UpOn { addresses }), up);
    }
}

/// The `state` a transport says, through a session of its own.
fn shown(say: &State) -> Value {
    thread_local!(static SAYS: Cell<Option<State>> = const { Cell::new(None) });
    struct Says;
    impl climon2_plugin_base::Transport for Says {
        fn new(
            _: climon2_plugin_base::Serving,
            _: climon2_plugin_base::Options,
        ) -> Result<Self, String> {
            Ok(Self)
        }
        fn turn(&mut self, _: Duration, _: climon2_plugin_base::Event, host: &mut Host) {
            host.state(&SAYS.take().unwrap());
        }
        fn wakes(&self) -> Option<Duration> {
            None
        }
    }
    SAYS.set(Some(say.clone()));
    let mut session = Session::<Says>::new(&SAMPLE);
    for line in [
        json!({"id": 1, "method": "hello", "params": {"versions": [1], "role": "web"}}),
        json!({"id": 2, "method": "start", "params": {"port": 1, "options": {}}}),
    ] {
        session.hear(NOW, line.to_string().as_bytes()).unwrap();
    }
    let said = String::from_utf8(session.said()).unwrap();
    let last: Value = serde_json::from_str(said.lines().last().unwrap()).unwrap();
    last["params"].clone()
}

/// A clock on which the time a loop waits for has come as soon as nothing
/// else has.
struct Jumping(Cell<Duration>);

impl Clock for Jumping {
    fn now(&self) -> Duration {
        self.0.get()
    }

    fn wait<M>(&self, inbox: &Receiver<M>, until: Option<Duration>) -> Result<M, RecvTimeoutError> {
        let Some(until) = until else {
            return inbox.recv().map_err(RecvTimeoutError::from);
        };
        inbox.try_recv().map_err(|_| {
            self.0.set(until);
            RecvTimeoutError::Timeout
        })
    }
}

/// A sample plugin whose loop runs on a thread, and the two ends its host
/// holds.
struct Running {
    input: Option<io::PipeWriter>,
    output: BufReader<io::PipeReader>,
    served: thread::JoinHandle<io::Result<()>>,
}

impl Running {
    fn start(mark: &Path) -> Self {
        let (input, host_writes) = io::pipe().unwrap();
        let (host_reads, output) = io::pipe().unwrap();
        let clock = Jumping(Cell::new(NOW));
        let served = thread::spawn(move || serve::<Sample>(&SAMPLE, input, output, &clock));
        let mut running = Self {
            input: Some(host_writes),
            output: BufReader::new(host_reads),
            served,
        };
        let options = json!({"mark": mark.to_str().unwrap()});
        running.say(json!({"id": 1, "method": "hello",
            "params": {"versions": [1], "role": "link", "end": "hub"}}));
        running.say(json!({"id": 2, "method": "start", "params": {"options": options}}));
        running
    }

    fn say(&mut self, message: Value) {
        let input = self.input.as_mut().unwrap();
        input.write_all(format!("{message}\n").as_bytes()).unwrap();
    }

    /// Reads until the sample has said it is up, which its timer does.
    fn until_up(&mut self) {
        let mut line = String::new();
        while !line.contains("\"up\"") {
            line.clear();
            assert_ne!(self.output.read_line(&mut line).unwrap(), 0);
        }
    }
}

/// Rules 20 and 21: `stop` and the input closing each take everything down
/// before the plugin is gone, and `stop` needs no closed input.
#[test]
fn a_running_plugin_is_down_after_stop_or_its_input_closing() {
    let folder = tempfile::tempdir().unwrap();
    for stopped in [true, false] {
        let mark = folder.path().join(format!("down-{stopped}"));
        let mut running = Running::start(&mark);
        running.until_up();
        assert!(!mark.exists());
        if stopped {
            running.say(json!({"jsonrpc": "2.0", "method": "stop"}));
        } else {
            running.input = None;
        }
        running.served.join().unwrap().unwrap();
        assert_eq!(fs::read_to_string(mark).unwrap(), "down");
    }
}

/// A line at the contract's limit is read and one byte more is the end, as
/// is a line cut off.
#[test]
fn a_line_is_read_up_to_the_contracts_limit() {
    let padded = |length: usize| {
        let line = json!({"id": 5, "method": "later", "params": {"pad": ""}}).to_string();
        let pad = "x".repeat(length - line.len() - 1);
        line.replace("\"pad\":\"\"", &format!("\"pad\":\"{pad}\"")) + "\n"
    };
    let cut = padded(100).trim_end().to_owned();
    for (line, answers) in [(padded(65_536), 1), (padded(65_537), 0), (cut, 0)] {
        let mut output = Vec::new();
        let input = io::Cursor::new(line.into_bytes());
        serve::<Sample>(&SAMPLE, input, &mut output, &Jumping(Cell::new(NOW))).unwrap();
        let said = String::from_utf8(output).unwrap();
        assert_eq!(said.lines().count(), answers);
    }
}

#[test]
fn a_host_that_takes_no_more_output_ends_it() {
    let folder = tempfile::tempdir().unwrap();
    let mark = folder.path().join("down");
    let mut running = Running::start(&mark);
    running.until_up();
    drop(running.output);
    let mut input = running.input.unwrap();
    input
        .write_all(b"{\"id\":3,\"method\":\"later\"}\n")
        .unwrap();
    assert!(running.served.join().unwrap().is_err());
    assert!(mark.exists());
}

/// The system's clock keeps the clock's promises: it waits no shorter than
/// asked, gives a message that is there, and knows when none can come.
#[test]
fn the_systems_clock_waits_until_the_time_asked_for() {
    let clock = System::start();
    let (sender, inbox) = channel();
    let until = clock.now() + MILLISECOND;
    assert_eq!(
        clock.wait(&inbox, Some(until)),
        Err(RecvTimeoutError::Timeout)
    );
    assert!(clock.now() >= until);
    // A time long past is no wait.
    let past = Some(Duration::ZERO);
    assert_eq!(clock.wait(&inbox, past), Err(RecvTimeoutError::Timeout));
    for until in [None, Some(Duration::MAX), past] {
        sender.send(until).unwrap();
        assert_eq!(clock.wait(&inbox, until), Ok(until));
    }
    drop(sender);
    assert_eq!(
        clock.wait(&inbox, None),
        Err(RecvTimeoutError::Disconnected)
    );
}
