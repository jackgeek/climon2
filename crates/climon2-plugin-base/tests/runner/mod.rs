//! A plugin whose host tells it what to run, for the tests of its runs: a
//! `resolve` starts the provider stand-in with the words of its address, and
//! the `release` of that relay ends the run. It reports what it is told.
#![allow(dead_code)]
#[path = "../checks/served.rs"]
pub mod served;

use climon2_plugin_base::{
    Candidate, Code, End, Event, Fixed, Host, Kind, Opt, Options, Plugin, Run, Serving, Shown,
    State, Stopping, Transport, Trouble,
};
use climon2_provider_stand_in::{Program, ProviderStandIn, Script};
use serde_json::{Value, json};
use served::Served;
use std::{collections::BTreeMap, process::Command, time::Duration};

pub const RUNNER: Plugin = Plugin {
    name: "runner",
    web: false,
    link: &[End::Hub],
    options: &[Opt {
        key: "program",
        kind: Kind::Text,
        description: "What it runs",
        shown: Shown::Example(Fixed::Text("/opt/provider")),
        retired: false,
    }],
};

pub struct Runner {
    program: String,
    runs: BTreeMap<String, Run>,
}

impl Transport for Runner {
    fn new(_: Serving, options: Options) -> Result<Self, String> {
        let program = options.get("program").and_then(Value::as_str);
        Ok(Self {
            program: program.unwrap().to_owned(),
            runs: BTreeMap::new(),
        })
    }

    fn turn(&mut self, _: Duration, event: Event, host: &mut Host) {
        match event {
            Event::Resolve(asked) => {
                let mut command = Command::new(&self.program);
                command.args(asked.address.split(' '));
                command.env("RUNNER", &asked.label);
                let stopping = match asked.label.as_str() {
                    "interrupt" => Stopping::Interrupt,
                    "at once" => Stopping::AtOnce,
                    _ => Stopping::Terminate,
                };
                self.runs.insert(asked.relay, host.run(command, stopping));
                // One more than the contract's 4.
                let candidates = [1, 2, 3, 4, 5].map(|port| Candidate {
                    host: "runner".to_owned(),
                    port,
                });
                host.candidates(asked.request, &candidates);
            }
            Event::Release(relay) => {
                if let Some(run) = self.runs.get(&relay) {
                    host.end(*run);
                }
                host.ready();
            }
            Event::Started | Event::Due => {}
            told => {
                let told = format!("{told:?}");
                host.state(&State::Retrying(Trouble::new(Code::NotReady, told)));
            }
        }
    }

    fn wakes(&self) -> Option<Duration> {
        None
    }
}

/// The runner and the stand-in it runs.
pub struct Started {
    pub provider: ProviderStandIn,
    pub served: Served,
    _folder: tempfile::TempDir,
}

/// Starts a runner whose stand-in plays `script` for every call.
pub fn started(run: Value, then: Value, signals: Value) -> Started {
    let folder = tempfile::tempdir().unwrap();
    let provider = ProviderStandIn::install(Program::Ngrok, folder.path());
    let mut script = json!({
        "program": "ngrok",
        "source": {"by-hand": "a test of the plugin base"},
        "run": run,
        "then": then,
    });
    if signals != json!({}) {
        script["signals"] = signals;
    }
    provider.answer(&[], Script::parse(&script.to_string()).unwrap());
    let program = json!({"program": provider.path()});
    Started {
        served: Served::hub::<Runner>(&RUNNER, program),
        provider,
        _folder: folder,
    }
}

impl Started {
    /// Has it run the stand-in for `relay` with `words`.
    pub fn run(&mut self, relay: &str, words: &str, label: &str) -> Value {
        let asked = json!({"relay": relay, "address": words, "label": label});
        self.served.ask("resolve", asked)
    }

    pub fn release(&mut self, relay: &str) {
        self.served.notify("release", json!({"relay": relay}));
    }

    /// What the transport was told next, as it debugs it.
    pub fn told(&mut self) -> String {
        let said = self.served.next();
        said["params"]["message"]
            .as_str()
            .unwrap_or_else(|| panic!("{said}"))
            .to_owned()
    }
}
