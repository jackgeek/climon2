//! climon2's own transport plugin for ngrok (spec #2370, "ngrok").
//!
//! It reaches the service through the `ngrok` program alone, and keeps
//! nothing of its own: the authtoken, which is the login, stays in that
//! program's configuration file.
//!
//! - `program` says which program that is, and how the user gets it;
//! - `settings` holds the options that are not the program's place to their
//!   forms;
//! - `configuration` says where ngrok's configuration file is, sees it
//!   change, and writes the settings each run is given;
//! - `attempt` is one start of ngrok that opens no endpoint, and what its
//!   log says of the login;
//! - `token` is the authtoken the user pasted, and the one way it goes;
//! - `sign_in` asks the user for it through the host's prompts;
//! - `agent` puts them together, from the plugin's start to its end.
//!
//! The endpoints themselves (#2427, #2428) are not built: once ngrok has a
//! login the plugin says so.
mod agent;
mod attempt;
mod configuration;
mod program;
mod settings;
mod sign_in;
mod token;

use agent::Agent;
use climon2_plugin_base::{
    Code, End, Event, Fixed, Host, Kind, Opt, Options, Plugin, Serving, Shown, State, Transport,
    Trouble,
};
use std::{env, path::PathBuf, time::Duration};

/// The plugin, whose metadata file is `climon2-transport-ngrok.toml`. It has
/// no hub end: a relay's address at ngrok is one any hub can dial.
pub const PLUGIN: Plugin = Plugin {
    name: "ngrok",
    web: true,
    link: &[End::Relay],
    options: &[
        Opt {
            key: "program",
            kind: Kind::Text,
            description: "The full path of the ngrok program; found on PATH when absent",
            shown: Shown::Example(Fixed::Text("/usr/local/bin/ngrok")),
            retired: false,
        },
        Opt {
            key: "domain",
            kind: Kind::Text,
            description: "The host name of the web monitor's address, one your ngrok account \
                          has; ngrok picks one when absent",
            shown: Shown::Example(Fixed::Text("example.ngrok.app")),
            retired: false,
        },
        Opt {
            key: "tcp_address",
            kind: Kind::Text,
            description: "The TCP address reserved in your ngrok account for a relay, as \
                          host:port; ngrok picks one, which can change, when absent",
            shown: Shown::Example(Fixed::Text("1.tcp.ngrok.io:12345")),
            retired: false,
        },
        Opt {
            key: "allow_emails",
            kind: Kind::Texts,
            description: "The email addresses that may open the web monitor, after signing in \
                          with Google; nobody is let in by this when absent",
            shown: Shown::Example(Fixed::Texts(&["you@example.com"])),
            retired: false,
        },
        Opt {
            key: "public",
            kind: Kind::Flag,
            description: "true lets anyone who finds the address reach the relay, and the web \
                          monitor too unless allow_emails is set",
            shown: Shown::Default(Fixed::Flag(false)),
            retired: false,
        },
    ],
};

/// What the user reads after the host's sentence at the hub end, for which
/// no host starts this plugin.
const NO_HUB_END: &str = "a hub monitor dials an ngrok address without a plugin";

/// What the plugin takes from its own process's environment.
pub struct Surroundings {
    /// Where ngrok keeps its configuration file, there or not.
    pub configuration: Option<PathBuf>,
    /// Whether `NGROK_AUTHTOKEN` holds an authtoken, which ngrok then uses
    /// in place of the one in its file.
    pub token: bool,
}

impl Surroundings {
    fn of_this_process() -> Self {
        Self {
            configuration: configuration::place(env::consts::OS, |name| env::var_os(name)),
            token: env::var_os("NGROK_AUTHTOKEN").is_some_and(|token| !token.is_empty()),
        }
    }
}

/// The started transport.
pub enum Ngrok {
    Agent(Box<Agent>),
    /// The hub end, which it does not have.
    NoHubEnd,
}

impl Ngrok {
    /// A transport in `surroundings`, which starts nothing yet.
    ///
    /// # Errors
    ///
    /// When an option holds a value it may not: what is wrong, naming it.
    pub fn within(
        surroundings: Surroundings,
        serving: Serving,
        options: &Options,
    ) -> Result<Self, String> {
        // The options are judged in every role.
        settings::check(options)?;
        let agent = Agent::new(surroundings, options)?;
        Ok(match serving {
            Serving::Web { .. } | Serving::Relay { .. } => Self::Agent(Box::new(agent)),
            Serving::Hub => Self::NoHubEnd,
        })
    }
}

impl Transport for Ngrok {
    fn new(serving: Serving, options: Options) -> Result<Self, String> {
        Self::within(Surroundings::of_this_process(), serving, &options)
    }

    fn turn(&mut self, now: Duration, event: Event, host: &mut Host) {
        match (self, event) {
            (Self::Agent(agent), event) => agent.turn(now, &event, host),
            (Self::NoHubEnd, Event::Started) => host.state(&State::Failed(no_hub_end())),
            (Self::NoHubEnd, Event::Resolve(asked)) => host.refuse(asked.request, &no_hub_end()),
            (Self::NoHubEnd, _) => {}
        }
    }

    fn wakes(&self) -> Option<Duration> {
        match self {
            Self::Agent(agent) => agent.wakes(),
            Self::NoHubEnd => None,
        }
    }
}

fn no_hub_end() -> Trouble {
    Trouble::new(Code::Unsupported, NO_HUB_END)
}
