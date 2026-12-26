//! climon2's own transport plugin for Tailscale (spec #2370, "Tailscale").
//!
//! It keeps the contract, and does not drive Tailscale yet: started, it
//! says so and starts nothing. The hub end comes with #2417, the sign-in
//! with #2418, the relay end with #2419 and the web role with #2420.
use climon2_plugin_base::{
    Code, End, Event, Fixed, Host, Kind, Opt, Options, Plugin, Serving, Shown, State, Transport,
    Trouble,
};
use std::time::Duration;

/// The plugin, whose metadata file is `climon2-transport-tailscale.toml`.
pub const PLUGIN: Plugin = Plugin {
    name: "tailscale",
    web: true,
    link: &[End::Hub, End::Relay],
    options: &[
        Opt {
            key: "program",
            kind: Kind::Text,
            description: "Where the tailscale program is; found by itself when absent",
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

/// What the user reads after the host's sentence.
const NOT_YET: &str = "this climon2 cannot set up a Tailscale path yet";

/// The started transport.
pub struct Tailscale;

impl Transport for Tailscale {
    fn new(_serving: Serving, _options: Options) -> Result<Self, String> {
        Ok(Self)
    }

    fn turn(&mut self, _now: Duration, event: Event, host: &mut Host) {
        let trouble = Trouble::new(Code::Unsupported, NOT_YET);
        match event {
            Event::Resolve(resolve) => host.refuse(resolve.request, &trouble),
            Event::Started | Event::Due => host.state(&State::Failed(trouble)),
        }
    }

    fn wakes(&self) -> Option<Duration> {
        None
    }
}
