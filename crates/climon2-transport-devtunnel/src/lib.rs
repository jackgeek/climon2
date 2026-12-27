//! climon2's own transport plugin for Microsoft dev tunnels (spec #2370,
//! "Dev tunnels").
//!
//! It reaches the service through Microsoft's `devtunnel` command-line
//! program alone, and keeps nothing of its own: the login stays in that
//! program's store.
//!
//! - `program` says which program that is, and where;
//! - `settings` reads the options that are not the program's place;
//! - `user` reads what `devtunnel user show --json` answers;
//! - `watch` finds the program and asks it again and again;
//! - `offer` reads the sign-in address and code out of what
//!   `devtunnel user login -d` prints;
//! - `sign_in` signs the user in through the host's prompts (#2421);
//! - `hub` is the hub end, which so far only says whether a user is signed
//!   in.
//!
//! The web role (#2422), the relay end (#2423) and the hub end's tunnels
//! (#2424) say that they are not built, and start nothing.
mod hub;
mod offer;
mod program;
mod settings;
mod sign_in;
mod user;
mod watch;

use climon2_plugin_base::{
    Code, End, Event, Fixed, Host, Kind, Opt, Options, Plugin, Serving, Shown, State, Transport,
    Trouble,
};
use hub::Hub;
use settings::Settings;
use std::time::Duration;
use watch::Watch;

/// The plugin, whose metadata file is `climon2-transport-devtunnel.toml`.
pub const PLUGIN: Plugin = Plugin {
    name: "devtunnel",
    web: true,
    link: &[End::Hub, End::Relay],
    options: &[
        Opt {
            key: "program",
            kind: Kind::Text,
            description: "The full path of the devtunnel program; found on PATH when absent",
            shown: Shown::Example(Fixed::Text("/usr/local/bin/devtunnel")),
            retired: false,
        },
        Opt {
            key: "account",
            kind: Kind::Text,
            description: "The kind of account you sign in with: microsoft or github",
            shown: Shown::Default(Fixed::Text("microsoft")),
            retired: false,
        },
        Opt {
            key: "allow_anonymous",
            kind: Kind::Flag,
            description: "true lets anyone who knows the web monitor's address reach it; \
                          false keeps it to the account you signed in with; \
                          a relay's tunnel is always kept to that account",
            shown: Shown::Default(Fixed::Flag(false)),
            retired: false,
        },
        Opt {
            key: "label",
            kind: Kind::Text,
            description: "A name that takes this machine's place in the labels its tunnels \
                          are found by: up to 39 letters, digits, hyphens and underscores; \
                          this machine's name when absent",
            shown: Shown::Example(Fixed::Text("work-laptop")),
            retired: false,
        },
    ],
};

/// What the user reads after the host's sentence in the roles that are not
/// built yet.
const NOT_YET: &str = "this climon2 cannot set up a dev tunnel yet";

/// The started transport.
pub enum Devtunnel {
    Hub(Box<Hub>),
    /// The web role and the relay end, which start nothing yet.
    NotYet,
}

impl Transport for Devtunnel {
    fn new(serving: Serving, options: Options) -> Result<Self, String> {
        // The options are judged in every role.
        let settings = Settings::read(&options)?;
        let watch = Watch::new(&options)?;
        Ok(match serving {
            Serving::Hub => Self::Hub(Box::new(Hub::new(watch, settings.account))),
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
