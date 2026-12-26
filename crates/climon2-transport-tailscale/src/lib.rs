//! climon2's own transport plugin for Tailscale (spec #2370, "Tailscale").
//!
//! It reaches Tailscale through its command-line program alone, and never
//! turns it on or off:
//!
//! - `program` says which program that is, and where;
//! - `status` reads what `tailscale status --json` prints;
//! - `watch` finds the program and asks it again and again;
//! - `sign_in` signs the machine in through the host's prompts (#2418);
//! - `hub` is the hub end (#2417).
//!
//! The relay end (#2419) and the web role (#2420) say that they are not
//! built and start nothing.
mod hub;
mod program;
mod sign_in;
mod status;
mod watch;

use climon2_plugin_base::{
    Code, End, Event, Fixed, Host, Kind, Opt, Options, Plugin, Serving, Shown, State, Transport,
    Trouble,
};
use hub::Hub;
use std::time::Duration;
use watch::Watch;

/// The plugin, whose metadata file is `climon2-transport-tailscale.toml`.
pub const PLUGIN: Plugin = Plugin {
    name: "tailscale",
    web: true,
    link: &[End::Hub, End::Relay],
    options: &[
        Opt {
            key: "program",
            kind: Kind::Text,
            description: "The full path of the tailscale program; found by itself when absent",
            shown: Shown::Example(Fixed::Text("/usr/bin/tailscale")),
            retired: false,
        },
        Opt {
            key: "https_port",
            kind: Kind::Port,
            description: "The HTTPS port of the web monitor's address; the relay does not use it",
            shown: Shown::Default(Fixed::Port(443)),
            retired: false,
        },
        Opt {
            key: "funnel",
            kind: Kind::Flag,
            description: "true lets anyone on the internet reach the web monitor's address; \
                          false keeps it to your tailnet; the relay does not use it",
            shown: Shown::Default(Fixed::Flag(false)),
            retired: false,
        },
    ],
};

/// What the user reads after the host's sentence in the roles that are not
/// built yet.
const NOT_YET: &str = "this climon2 cannot set up a Tailscale path yet";

/// The started transport.
pub enum Tailscale {
    Hub(Box<Hub>),
    /// The web role and the relay end, which start nothing yet.
    NotYet,
}

impl Transport for Tailscale {
    fn new(serving: Serving, options: Options) -> Result<Self, String> {
        // The place of the program is judged in every role.
        let watch = Watch::new(&options)?;
        Ok(match serving {
            Serving::Hub => Self::Hub(Box::new(Hub::new(watch))),
            Serving::Web { .. } | Serving::Relay { .. } => Self::NotYet,
        })
    }

    fn turn(&mut self, now: Duration, event: Event, host: &mut Host) {
        match self {
            Self::Hub(hub) => hub.turn(now, event, host),
            Self::NotYet => {
                host.state(&State::Failed(Trouble::new(Code::Unsupported, NOT_YET)));
            }
        }
    }

    fn wakes(&self) -> Option<Duration> {
        match self {
            Self::Hub(hub) => hub.wakes(),
            Self::NotYet => None,
        }
    }
}
