//! A plugin's runs of its provider's program, as its transport sees them,
//! with a provider stand-in as the program.
mod runner;

use climon2_plugin_base::{
    Ask, Clock, Code, Event, Host, Next, Options, RunEnd, Serving, Session, State, Stopping,
    Transport, Trouble, serve,
};
use climon2_provider_stand_in::End;
use runner::{RUNNER, Runner, started};
use serde_json::json;
use std::{
    cell::Cell,
    io::Cursor,
    process::Command,
    sync::mpsc::{Receiver, RecvTimeoutError},
    time::Duration,
};

#[test]
fn a_run_is_told_line_by_line_and_then_its_end() {
    let run = json!([{"stdout": "one\r\ntwo\n"}, {"wait": "more"}, {"stderr": "last"}]);
    let mut started = started(run, json!({"exit": 7}), json!({}));
    let answer = started.run("a", "http --log stdout", "terminate");
    let hosts = json!([1, 2, 3, 4].map(|port| json!({"host": "runner", "port": port})));
    assert_eq!(answer["result"], json!({"candidates": hosts}));
    let printed =
        |stream, line| format!("Printed {{ run: Run(1), stream: {stream}, line: {line:?} }}");
    assert_eq!(started.told(), printed("Output", "one"));
    assert_eq!(started.told(), printed("Output", "two"));
    let call = started.provider.wait_for_call(&["http"], 1);
    assert_eq!(call.arguments(), ["http", "--log", "stdout"]);
    assert_eq!(call.environment("RUNNER").as_deref(), Some("terminate"));
    call.release("more");
    assert_eq!(started.told(), printed("Errors", "last"));
    let ended = "Ended { run: Run(1), end: Exited(Some(7)) }";
    assert_eq!(started.told(), ended);
    started.served.close();
    started.served.over();
}

#[test]
fn a_program_that_cannot_be_started_is_told_as_a_run_that_ended() {
    // The second is on `PATH` here, and is not looked for.
    let nowhere = std::env::temp_dir().join("climon2-no-such-program");
    for program in [json!(nowhere), json!("cargo")] {
        let options = json!({"program": program});
        let mut served = runner::served::Served::hub::<Runner>(&RUNNER, options);
        let asked = json!({"relay": "a", "address": "version", "label": ""});
        served.ask("resolve", asked);
        let told = served.next();
        let ended = "Ended { run: Run(1), end: NotStarted }";
        assert_eq!(told["params"]["message"], ended);
        served.close();
        served.over();
    }
}

/// On every system the runs are over when the loop is.
#[test]
fn every_run_ends_with_the_plugin() {
    let mut started = started(json!([]), json!("stays"), json!({}));
    started.run("a", "one", "terminate");
    started.run("b", "two", "interrupt");
    let calls = ["one", "two"].map(|word| started.provider.wait_for_call(&[word], 1));
    started.served.notify("stop", json!({}));
    started.served.over();
    for call in calls {
        let end = call.wait_for_end();
        assert!(matches!(end, End::Signalled(_) | End::Killed), "{end:?}");
    }
}

/// Runs its program, which is not there, each time it is woken, and says
/// so: whatever it has the loop start is seen in what the plugin said.
struct Waking(Duration);

/// The time between two messages of the host, on the clock below.
const STEP: Duration = Duration::from_secs(1);

impl Transport for Waking {
    fn new(_: Serving, _: Options) -> Result<Self, String> {
        Ok(Self(Duration::ZERO))
    }

    fn turn(&mut self, now: Duration, event: Event, host: &mut Host) {
        match event {
            Event::Started => self.0 = now + STEP,
            Event::Due => {
                self.0 = now + STEP;
                let nowhere = std::env::temp_dir().join("climon2-no-such-program");
                host.run(Command::new(nowhere), Stopping::Terminate);
            }
            told => {
                let told = format!("{told:?}");
                host.state(&State::Retrying(Trouble::new(Code::NotReady, told)));
            }
        }
    }

    fn wakes(&self) -> Option<Duration> {
        Some(self.0)
    }
}

/// A clock that moves on by [`STEP`] with each message, all of which are
/// there: a timer of the plugin's is due in the turn of each.
struct Stepping(Cell<Duration>);

impl Clock for Stepping {
    fn now(&self) -> Duration {
        self.0.get()
    }

    fn wait<M>(&self, inbox: &Receiver<M>, _: Option<Duration>) -> Result<M, RecvTimeoutError> {
        self.0.set(self.0.get() + STEP);
        inbox.recv().map_err(RecvTimeoutError::from)
    }
}

/// #2536: a timer that is due in the turn that hears `stop`, or that the
/// input has closed, starts no program any more. In the turn before, it
/// does.
#[test]
fn nothing_is_started_in_the_turn_that_ends_the_plugin() {
    let hello = json!({"versions": [1], "role": "link", "end": "hub"});
    let program = json!({"options": {"program": "/opt/provider"}});
    let opening = [
        json!({"id": 1, "method": "hello", "params": hello}),
        json!({"id": 2, "method": "start", "params": program}),
        json!({"method": "later"}),
    ];
    for last in ["", "{\"method\": \"stop\"}\n"] {
        let lines: String = opening.iter().map(|line| format!("{line}\n")).collect();
        let mut said = Vec::new();
        let input = Cursor::new(lines + last);
        let clock = Stepping(Cell::new(STEP));
        serve::<Waking>(&RUNNER, input, &mut said, &clock).unwrap();
        let said = String::from_utf8(said).unwrap();
        let ran = said.matches("NotStarted").count();
        assert_eq!(ran, 1, "{last:?}: {said}");
    }
}

/// Without a process: what a transport asks for is there to take, once, and
/// what became of it is told by whoever took it.
#[test]
fn a_session_hands_out_what_the_transport_asks_for() {
    let now = Duration::from_secs(9);
    let mut session = Session::<Runner>::new(&RUNNER);
    let hello = json!({"versions": [1], "role": "link", "end": "hub"});
    let start = json!({"options": {"program": "/opt/provider"}});
    let relay = json!({"relay": "a", "address": "http 1", "label": ""});
    for (id, method, params) in [
        (1, "hello", hello),
        (2, "start", start),
        (3, "resolve", relay),
    ] {
        let line = json!({"id": id, "method": method, "params": params}).to_string();
        assert_eq!(session.hear(now, line.as_bytes()), Ok(Next::Goes));
    }
    let Some(Ask::Start(run, command, _)) = session.asked() else {
        panic!("no run was asked for");
    };
    assert_eq!(command.get_program(), "/opt/provider");
    assert!(session.asked().is_none());
    session.said();
    let end = RunEnd::Exited(None);
    session.ran(now, Event::Ended { run, end });
    let said = String::from_utf8(session.said()).unwrap();
    assert!(
        said.contains("Ended { run: Run(1), end: Exited(None) }"),
        "{said}"
    );
}

/// The relay's handle is all a `release` carries, and only the hub end has
/// one.
#[test]
fn a_release_is_told_to_the_hub_end_and_one_that_names_no_relay_is_nothing() {
    let ready = json!({"jsonrpc": "2.0", "method": "ready"});
    let mut started = started(json!([]), json!("stays"), json!({}));
    for (params, said) in [
        (json!({"relay": "a"}), vec![ready]),
        (json!({}), vec![]),
        (json!({"relay": 1}), vec![]),
    ] {
        started.served.notify("release", params);
        assert_eq!(started.served.idle(), said);
        if !said.is_empty() {
            started.served.next();
        }
    }
    let mut session = Session::<Runner>::new(&RUNNER);
    for line in [
        json!({"id": 1, "method": "hello", "params": {"versions": [1], "role": "web"}}),
        json!({"id": 2, "method": "start",
            "params": {"port": 1, "options": {"program": "/opt/provider"}}}),
        json!({"method": "release", "params": {"relay": "a"}}),
    ] {
        let now = Duration::ZERO;
        assert_eq!(
            session.hear(now, line.to_string().as_bytes()),
            Ok(Next::Goes)
        );
    }
    assert!(!String::from_utf8(session.said()).unwrap().contains("ready"));
}
