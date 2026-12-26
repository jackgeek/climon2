//! The host's half of a replay: the host is given what the transcript says
//! its plugin and its own user did, and must write the recorded lines.
use super::file::{Act, Step, Transcript};
use crate::support::{
    Installed,
    harness::EVERYTHING,
    metadata, name,
    stand_in::{Hello, Memory, Resolve, StandIn, Start, Stop},
};
use climon2_plugin_host::{
    Answer, Event, Host, Options, PromptNumber, Reply, Report, Serving, Started, State,
};
use serde_json::Value;
use std::{cell::RefCell, rc::Rc, time::Duration};

/// No deadline is part of a transcript, so the clock stands still.
const NOW: Duration = Duration::from_millis(86_400_123);

struct Replay {
    host: Host<Memory>,
    plugin: Rc<RefCell<StandIn>>,
    /// Each recorded handle with the one this host drew in its place.
    handles: Vec<(String, Option<String>)>,
    /// The address of each relay asked about: its place is its number.
    relays: Vec<String>,
    /// How many of the host's lines have been compared, and whether its
    /// closing of the plugin's input has.
    compared: usize,
    closed: bool,
}

/// Replays `transcript` to the host and fails at the first step the host
/// does not do as recorded.
pub fn replay(transcript: &Transcript) {
    let mut replay = Replay::start(transcript);
    let steps = &transcript.steps;
    let ends = [Step::HostCloses, Step::PluginCloses];
    assert!(steps.ends_with(&ends), "{}: its end", transcript.name);
    let mut at = 0;
    while at < steps.len() {
        if !steps[at].is_the_hosts() {
            replay.give(&steps[at], &steps[at + 1..]);
            at += 1;
        }
        let shown = steps[at..].iter().take_while(|step| step.is_the_hosts());
        let shown: Vec<Step> = shown.cloned().collect();
        at += shown.len();
        assert_eq!(replay.shown(), shown, "{}, step {at}", transcript.name);
    }
    let over = matches!(replay.host.state(), State::Stopped | State::NotLoaded(_));
    assert!(over && replay.host.finished(), "{}", transcript.name);
    let drawn = replay.handles.iter().all(|(_, drawn)| drawn.is_some());
    assert!(drawn, "{}: a handle is never used", transcript.name);
}

impl Replay {
    /// A host that starts the plugin `example` as the transcript's own
    /// `hello` and `start` say.
    fn start(transcript: &Transcript) -> Self {
        let sent = |method: &str| {
            let mut sent = transcript.steps.iter().filter_map(Step::message);
            let found = sent.find(|(host, message)| *host && message["method"] == method);
            found.map_or(Value::Null, |(_, message)| message["params"].clone())
        };
        let started = Started {
            name: name("example"),
            serving: serving(&sent("hello"), &sent("start")),
            metadata: metadata(EVERYTHING),
            options: options(&sent("start")["options"]),
        };
        // It does nothing by itself: the replay writes every line of its.
        let silent = StandIn::exact()
            .hello(Hello::Silent)
            .start(Start::Silent)
            .resolving(Resolve::Silent)
            .stop(Stop::Ignores);
        let plugin = Rc::new(RefCell::new(silent));
        let handles = transcript.handles.iter().cloned();
        Self {
            host: Host::open(Memory(plugin.clone()), started, NOW),
            plugin,
            handles: handles.map(|recorded| (recorded, None)).collect(),
            relays: Vec::new(),
            compared: 0,
            closed: false,
        }
    }

    /// Gives the host one step that is not its own. `next` is what
    /// follows, which holds what the host's caller hands over in an act.
    fn give(&mut self, step: &Step, next: &[Step]) {
        match step {
            Step::HostDoes(act) => {
                let line = next.first().and_then(Step::message);
                self.act(*act, &line.map_or(Value::Null, |(_, message)| message));
            }
            Step::PluginSends(line) => {
                self.plugin.borrow_mut().say(format!("{line}\n").as_bytes());
                let events = self.host.turn(NOW);
                self.accepted(line, &events);
            }
            Step::PluginCloses => {
                self.plugin.borrow_mut().exit();
                self.host.turn(NOW);
            }
            Step::HostSends(_) | Step::HostCloses => unreachable!("the host's own"),
        }
    }

    fn act(&mut self, act: Act, line: &Value) {
        let params = &line["params"];
        match act {
            Act::Resolve => {
                let (address, label) = (text(&params["address"]), text(&params["label"]));
                let relay = self.relay(address);
                assert!(self.host.resolve(NOW, relay, address, label), "{line}");
            }
            Act::Release => {
                let relay = self.held(text(&params["relay"]));
                self.host.release(relay);
            }
            Act::Dismiss => self.reply(Reply::Dismissed),
            Act::Answer => {
                let typed = text(&line["result"]["answer"]);
                self.reply(Reply::Line(Answer::line(typed).unwrap()));
            }
            Act::BackOut => self.reply(Reply::Cancelled),
            Act::CannotPrompt => self.host.cannot_prompt(),
            Act::Stop => self.host.stop(NOW),
        }
    }

    /// The caller's number for the relay at `address`.
    fn relay(&mut self, address: &str) -> u64 {
        let known = self.relays.iter().position(|known| known == address);
        let place = known.unwrap_or_else(|| {
            self.relays.push(address.to_owned());
            self.relays.len() - 1
        });
        place as u64
    }

    /// The number of the relay last asked about under `handle`.
    fn held(&mut self, handle: &str) -> u64 {
        let drawn = self.handles.iter().find(|(recorded, _)| recorded == handle);
        let drawn = drawn.unwrap().1.clone().unwrap();
        let plugin = self.plugin.borrow();
        let asked = plugin.heard.iter().rev().map(|line| parsed(line));
        let resolve =
            |line: &Value| line["method"] == "resolve" && line["params"]["relay"] == drawn;
        let address = asked.into_iter().find(resolve).unwrap()["params"]["address"].clone();
        drop(plugin);
        self.relay(text(&address))
    }

    fn reply(&mut self, reply: Reply) {
        let number: PromptNumber = self.host.prompt().unwrap().number();
        assert!(self.host.answer(number, reply));
    }

    /// What the host has written and closed since this was last asked, as
    /// the transcript records it.
    fn shown(&mut self) -> Vec<Step> {
        let plugin = self.plugin.borrow();
        let (lines, closed) = (plugin.heard[self.compared..].to_vec(), plugin.closed);
        drop(plugin);
        self.compared += lines.len();
        let mut shown: Vec<Step> = lines.iter().map(|line| self.recorded(line)).collect();
        if closed && !self.closed {
            shown.push(Step::HostCloses);
        }
        self.closed = closed;
        shown
    }

    /// The host's `line` with each handle it drew replaced by the recorded
    /// one. A handle not seen before takes the next recorded one's place.
    fn recorded(&mut self, line: &str) -> Step {
        let message = parsed(line);
        if let Some(handle) = message["params"]["relay"].as_str() {
            let digits = |byte: u8| matches!(byte, b'0'..=b'9' | b'a'..=b'f');
            assert!(handle.len() == 16 && handle.bytes().all(digits), "{line}");
            let known = |(_, drawn): &(String, Option<String>)| drawn.as_deref() == Some(handle);
            if !self.handles.iter().any(known) {
                let next = self.handles.iter_mut().find(|(_, drawn)| drawn.is_none());
                next.expect("a handle the transcript lacks").1 = Some(handle.to_owned());
            }
        }
        let mut line = line.strip_suffix('\n').unwrap().to_owned();
        for (recorded, drawn) in &self.handles {
            if let Some(drawn) = drawn {
                line = line.replace(drawn, recorded);
            }
        }
        Step::HostSends(line)
    }

    /// The host took the plugin's `line` as the contract means it.
    fn accepted(&self, line: &str, events: &[Event]) {
        let message = parsed(line);
        let state = self.host.state();
        assert!(!matches!(state, State::Broken(_)), "{line}: {state:?}");
        let taken = match (message["method"].as_str(), events) {
            (Some("state"), [Event::Reported]) => reported(&message["params"], state),
            (Some("ready"), [Event::Ready]) | (Some("prompt-done"), [Event::Unprompted(_)]) => true,
            (Some("show" | "ask"), [Event::Prompted(_)]) => true,
            // Refused: the host's next line is the error.
            (Some("show" | "ask" | "later"), []) => true,
            // The answers to `hello` and `start` are in the host's state.
            (None, []) => message["id"].as_u64() <= Some(2),
            (None, [Event::Resolved { answer, .. }]) => match answer {
                Ok(read) => {
                    let sent = message["result"]["candidates"].as_array().unwrap();
                    read.addresses.len() == sent.len()
                }
                Err(_) => message["error"].is_object(),
            },
            _ => false,
        };
        assert!(taken, "{line}: {events:?}");
    }
}

/// Whether the host kept the notice with `params`, every address of it.
fn reported(params: &Value, state: &State) -> bool {
    let State::Loaded(report) = state else {
        return false;
    };
    let sent = params["addresses"].as_array().map_or(0, Vec::len);
    match report {
        Report::Starting => params["state"] == "starting",
        Report::SignInNeeded => params["state"] == "sign-in-needed",
        Report::Up(up) => params["state"] == "up" && up.addresses.len() == sent,
        Report::Retrying(_) => params["state"] == "retrying",
        Report::Failed(_) => params["state"] == "failed",
    }
}

fn parsed(line: &str) -> Value {
    serde_json::from_str(line).unwrap()
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap()
}

/// What the host starts the plugin for. A plugin refused at `hello` gets no
/// `start` that names a port, and any will do.
fn serving(hello: &Value, start: &Value) -> Serving {
    let port = start["port"]
        .as_u64()
        .map_or(1, |port| port.try_into().unwrap());
    match (hello["role"].as_str(), hello["end"].as_str()) {
        (Some("web"), None) => Serving::Web { port },
        (Some("link"), Some("hub")) => Serving::Hub,
        (Some("link"), Some("relay")) => Serving::Relay { port },
        other => panic!("no plugin serves {other:?}"),
    }
}

/// `given` by way of an options file, as the host has a user's options.
fn options(given: &Value) -> Options {
    let installed = Installed::new();
    if given.is_object() {
        installed.write_options(toml::to_string(given).unwrap());
    }
    installed.snapshot().of(&name("foo")).unwrap()
}
