//! A plugin that has one of everything the base offers, for its tests.
#![allow(dead_code)]
use climon2_plugin_base::{
    Code, End, Event, Fixed, Host, Kind, Opt, Options, Plugin, Serving, Shown, State, Transport,
    Trouble,
};
use std::{fs, path::PathBuf, time::Duration};

pub const SAMPLE: Plugin = Plugin {
    name: "sample",
    web: true,
    link: &[End::Hub, End::Relay],
    options: &[
        Opt {
            key: "public",
            kind: Kind::Flag,
            description: "Let \"anyone\" in",
            shown: Shown::Default(Fixed::Flag(false)),
            retired: false,
        },
        Opt {
            key: "mark",
            kind: Kind::Text,
            description: "A file to write once everything is down",
            shown: Shown::Example(Fixed::Text("/tmp/down")),
            retired: false,
        },
        Opt {
            key: "port",
            kind: Kind::Port,
            description: "Not used any more",
            shown: Shown::Default(Fixed::Port(443)),
            retired: true,
        },
        Opt {
            key: "names",
            kind: Kind::Texts,
            description: "Not used yet",
            shown: Shown::Example(Fixed::Texts(&["ada", "bob"])),
            retired: false,
        },
    ],
};

/// How long after its start the sample is up.
pub const POLL: Duration = Duration::from_secs(5);

/// It refuses the mark `nowhere`, says `starting` and what it serves, is up
/// [`POLL`] later, and writes its mark when it is taken down.
pub struct Sample {
    serving: Serving,
    mark: Option<PathBuf>,
    due: Option<Duration>,
}

impl Transport for Sample {
    fn new(serving: Serving, options: Options) -> Result<Self, String> {
        let mark = options.get("mark").and_then(|mark| mark.as_str());
        if mark == Some("nowhere") {
            return Err("mark must be somewhere".to_owned());
        }
        Ok(Self {
            serving,
            mark: mark.map(PathBuf::from),
            due: None,
        })
    }

    fn turn(&mut self, now: Duration, event: Event, host: &mut Host) {
        match event {
            Event::Started => {
                self.due = Some(now + POLL);
                let serving = format!("{:?}", self.serving);
                host.state(&State::Starting);
                host.state(&State::Retrying(Trouble::new(Code::NotReady, serving)));
            }
            Event::Due => {
                self.due = None;
                host.state(&State::Up);
            }
            // `tests/runner` is the plugin that runs programs.
            Event::Release(_)
            | Event::Printed { .. }
            | Event::Ended { .. }
            | Event::Answered { .. } => {}
            Event::Resolve(asked) => {
                let message = format!("{} {} {}", asked.relay, asked.address, asked.label);
                host.refuse(asked.request, &Trouble::new(Code::NotReady, message));
            }
        }
    }

    fn wakes(&self) -> Option<Duration> {
        self.due
    }
}

impl Drop for Sample {
    fn drop(&mut self) {
        if let Some(mark) = &self.mark {
            // A mark that cannot be written is one nobody reads.
            let _ = fs::write(mark, "down");
        }
    }
}
