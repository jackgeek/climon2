//! climon2's own transport plugin for Tailscale (spec #2370, "Tailscale").
//!
//! It reaches Tailscale through its command-line program alone, and never
//! turns it on or off:
//!
//! - `program` says which program that is, and where;
//! - `status` reads what `tailscale status --json` prints;
//! - `watch` finds the program and asks it again and again;
//! - `sign_in` signs the machine in through the host's prompts (#2418);
//! - `tailnet` is those three together, which every role is built on;
//! - `hub` is the hub end (#2417);
//! - `listening` finds out whether the relay is in the tailnet already;
//! - `serve` keeps one foreground `tailscale serve` running;
//! - `relay` is the relay end (#2419);
//! - `web` is the web role (#2420), and `certificates` its one prompt.
mod certificates;
mod hub;
mod listening;
mod program;
mod relay;
mod serve;
mod sign_in;
mod status;
mod tailnet;
mod watch;
mod web;

use climon2_plugin_base::{
    End, Event, Fixed, Host, Kind, Opt, Options, Plugin, Serving, Shown, Transport,
};
use hub::Hub;
use relay::Relay;
use std::time::Duration;
use watch::Watch;
use web::Web;

/// The port of an HTTPS address that names none.
const HTTPS_PORT: u16 = 443;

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
            shown: Shown::Default(Fixed::Port(HTTPS_PORT)),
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

/// The started transport.
pub enum Tailscale {
    Hub(Box<Hub>),
    Relay(Box<Relay>),
    Web(Box<Web>),
}

impl Transport for Tailscale {
    fn new(serving: Serving, options: Options) -> Result<Self, String> {
        // The place of the program is judged in every role.
        let watch = Watch::new(&options)?;
        Ok(match serving {
            Serving::Hub => Self::Hub(Box::new(Hub::new(watch))),
            Serving::Relay { port } => Self::Relay(Box::new(Relay::new(port, watch))),
            Serving::Web { port } => Self::Web(Box::new(Web::new(port, watch, &options))),
        })
    }

    fn turn(&mut self, now: Duration, event: Event, host: &mut Host) {
        match self {
            Self::Hub(hub) => hub.turn(now, event, host),
            Self::Relay(relay) => relay.turn(now, &event, host),
            Self::Web(web) => web.turn(now, &event, host),
        }
    }

    fn wakes(&self) -> Option<Duration> {
        match self {
            Self::Hub(hub) => hub.wakes(),
            Self::Relay(relay) => relay.wakes(),
            Self::Web(web) => web.wakes(),
        }
    }
}
