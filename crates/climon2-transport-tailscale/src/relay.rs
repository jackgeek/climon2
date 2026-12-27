//! The relay end (#2419): the relay stays on loopback, and Tailscale
//! forwards the same port of this machine's place in the tailnet to it. A
//! relay that already listens there needs no forward, and gets none. Either
//! way a hub dials this machine's tailnet name and the port, with no plugin
//! of its own.
use crate::{
    listening::listened_at,
    serve::Serve,
    status::Status,
    tailnet::{NAMELESS, Tailnet, Told},
    watch::Watch,
};
use climon2_plugin_base::{Candidate, Code, Event, Host, State, Trouble};
use std::time::Duration;

pub struct Relay {
    port: u16,
    tailnet: Tailnet,
    serve: Serve,
    /// Whether the relay was found not to listen in the tailnet itself. It
    /// never changes where it listens, so that is found once.
    forwards: bool,
    /// This machine's name in the tailnet, at the last status that Tailscale
    /// gave while it ran.
    name: Option<String>,
    told: Told,
}

impl Relay {
    pub fn new(port: u16, watch: Watch) -> Self {
        let forward = [
            "serve",
            &format!("--tcp={port}"),
            &format!("tcp://127.0.0.1:{port}"),
        ];
        Self {
            port,
            tailnet: Tailnet::new(watch),
            serve: Serve::new(forward.map(str::to_owned).into()),
            forwards: false,
            name: None,
            told: Told::default(),
        }
    }

    pub fn turn(&mut self, now: Duration, event: &Event, host: &mut Host) {
        self.serve.turn(now, event, host);
        if self.tailnet.turn(now, event, host) {
            self.looked(now, host);
        }
        self.told.tell(self.state(), host);
    }

    pub fn wakes(&self) -> Option<Duration> {
        let wakes = [self.tailnet.wakes(), self.serve.wakes()];
        wakes.into_iter().flatten().min()
    }

    /// Forwards while Tailscale runs, and not while it says that it does
    /// not. While it says nothing a forward is left alone, and the links
    /// through it with it.
    fn looked(&mut self, now: Duration, host: &mut Host) {
        if self.tailnet.is_down() {
            self.serve.off(host);
        }
        let Some(status) = self.tailnet.running() else {
            return;
        };
        self.name = status.name();
        self.forwards = self.forwards || !listens(status, self.port);
        if let Some(program) = self.tailnet.program().filter(|_| self.forwards) {
            self.serve.on(now, program, host);
        }
    }

    fn state(&self) -> State {
        let forward = || self.serve.state().filter(|_| self.forwards);
        let waits = self.tailnet.state().or_else(forward);
        waits.unwrap_or_else(|| self.reached())
    }

    /// The state while a hub can reach the relay.
    fn reached(&self) -> State {
        let trouble = || State::Retrying(Trouble::new(Code::ProviderError, NAMELESS));
        self.name.clone().map_or_else(trouble, |host| {
            let port = self.port;
            State::UpAt {
                addresses: vec![Candidate { host, port }],
            }
        })
    }
}

/// Whether the relay listens on `port` in the tailnet itself, at one of
/// this machine's addresses there or at every address.
fn listens(status: &Status, port: u16) -> bool {
    let mut own = status.own_addresses().iter();
    own.any(|ip| listened_at((*ip, port).into()))
}
