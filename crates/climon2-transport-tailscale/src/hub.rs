//! The hub end: where in the tailnet a relay can be dialled. It starts
//! nothing for a relay. It says which addresses the relay's machine has,
//! and the hub monitor dials them itself.
use crate::{
    tailnet::{Tailnet, Told},
    watch::Watch,
};
use climon2_plugin_base::{Candidate, Code, Event, Host, Resolve, State, Trouble};
use std::{net::Ipv6Addr, time::Duration};

pub struct Hub {
    tailnet: Tailnet,
    told: Told,
}

impl Hub {
    pub fn new(watch: Watch) -> Self {
        Self {
            tailnet: Tailnet::new(watch),
            told: Told::default(),
        }
    }

    pub fn turn(&mut self, now: Duration, event: Event, host: &mut Host) {
        match event {
            Event::Resolve(asked) => self.resolve(&asked, host),
            // Nothing was started for the relay.
            Event::Release(_) => {}
            event => {
                self.tailnet.turn(now, &event, host);
                self.report(host);
            }
        }
    }

    pub fn wakes(&self) -> Option<Duration> {
        self.tailnet.wakes()
    }

    /// Tells the host the state, when it is not the one it was told last.
    /// `ready` follows every start of Tailscale: no relay could be answered
    /// for before it.
    fn report(&mut self, host: &mut Host) {
        let state = self.tailnet.state().unwrap_or(State::Up);
        let up = state == State::Up;
        if self.told.tell(state, host) && up {
            host.ready();
        }
    }

    fn resolve(&self, asked: &Resolve, host: &mut Host) {
        match self.candidates(&asked.address) {
            Ok(candidates) => host.candidates(asked.request, &candidates),
            Err(trouble) => host.refuse(asked.request, &trouble),
        }
    }

    /// The addresses of the tailnet's machine that `address` names, or
    /// `address` itself when it names none.
    fn candidates(&self, address: &str) -> Result<Vec<Candidate>, Trouble> {
        let (host, port) = parts(address).ok_or_else(|| {
            let needs = "a relay's address here is a machine's name and a port, as my-pc:7222";
            Trouble::new(Code::Unsupported, needs)
        })?;
        let status = self.tailnet.running();
        let status = status.ok_or_else(|| Trouble::new(Code::NotReady, ""))?;
        let candidate = |host| Candidate { host, port };
        let addresses = status.addresses(host).into_iter();
        let mut candidates: Vec<_> = addresses.map(|ip| candidate(ip.to_string())).collect();
        if candidates.is_empty() {
            candidates.push(candidate(host.to_owned()));
        }
        Ok(candidates)
    }
}

/// The host and the port of an address as a relay's is stored: an IPv6
/// address stands in brackets.
fn parts(address: &str) -> Option<(&str, u16)> {
    let (host, port) = address.rsplit_once(':')?;
    Some((host_of(host)?, port_of(port)?))
}

fn port_of(text: &str) -> Option<u16> {
    let digits = text.bytes().all(|byte| byte.is_ascii_digit());
    let port = digits.then(|| text.parse().ok())?;
    port.filter(|port| *port != 0)
}

fn host_of(text: &str) -> Option<&str> {
    match text.strip_prefix('[') {
        Some(text) => text
            .strip_suffix(']')
            .filter(|host| host.parse::<Ipv6Addr>().is_ok()),
        None => Some(text).filter(|host| is_name(host)),
    }
}

/// Whether `host` has only what a DNS name or an IPv4 address has.
fn is_name(host: &str) -> bool {
    let of_a_name = |byte: u8| byte.is_ascii_alphanumeric() || b"-.".contains(&byte);
    !host.is_empty() && host.bytes().all(of_a_name)
}
