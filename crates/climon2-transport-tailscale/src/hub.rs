//! The hub end: where in the tailnet a relay can be dialled. It starts
//! nothing for a relay. It says which addresses the relay's machine has,
//! and the hub monitor dials them itself.
use crate::{
    sign_in::SignIn,
    status::{Standing, Status},
    watch::{Seen, Watch},
};
use climon2_plugin_base::{Candidate, Code, Event, Host, Resolve, State, Trouble};
use std::{net::Ipv6Addr, time::Duration};

pub struct Hub {
    watch: Watch,
    sign_in: SignIn,
    /// How Tailscale stood at the last look, once there was one.
    standing: Option<Standing>,
    /// The last status, while Tailscale runs.
    running: Option<Status>,
    /// The state the host was last told.
    told: State,
}

impl Hub {
    pub fn new(watch: Watch) -> Self {
        Self {
            watch,
            sign_in: SignIn::default(),
            standing: None,
            running: None,
            told: State::Starting,
        }
    }

    pub fn turn(&mut self, now: Duration, event: Event, host: &mut Host) {
        match event {
            Event::Resolve(asked) => self.resolve(&asked, host),
            // Nothing was started for the relay.
            Event::Release(_) => {}
            event => {
                self.sign_in.turn(now, &event, host);
                if let Some(seen) = self.look(now, &event, host) {
                    self.take(now, seen, host);
                }
                self.report(host);
            }
        }
    }

    fn look(&mut self, now: Duration, event: &Event, host: &mut Host) -> Option<Seen> {
        if let Event::Started = event {
            host.state(&self.told);
            return self.watch.begin(now, host);
        }
        self.watch.turn(now, event, host)
    }

    pub fn wakes(&self) -> Option<Duration> {
        self.watch.wakes()
    }

    fn take(&mut self, now: Duration, seen: Seen, host: &mut Host) {
        let (standing, status) = match seen {
            Seen::Status(status) => (status.standing(), Some(status)),
            Seen::Nothing(trouble) => (Standing::NotUp(trouble), None),
        };
        self.sign_in.saw(now, &standing, self.watch.program(), host);
        self.running = status.filter(|_| standing == Standing::Running);
        self.standing = Some(standing);
    }

    /// The state of the transport: how Tailscale stands, and while it
    /// waits for a sign-in, why.
    fn state(&self) -> State {
        match &self.standing {
            None => State::Starting,
            Some(Standing::Running) => State::Up,
            Some(Standing::NotUp(trouble)) => State::Retrying(trouble.clone()),
            Some(Standing::SignedOut | Standing::Expired | Standing::Unapproved) => {
                let message = self.sign_in.message();
                State::SignInNeeded { message }
            }
        }
    }

    /// Tells the host the state, when it is not the one it was told last.
    fn report(&mut self, host: &mut Host) {
        let state = self.state();
        if state != self.told {
            self.tell(state, host);
        }
    }

    /// Tells the host of a new state. `ready` follows every start of
    /// Tailscale: no relay could be answered for before it.
    fn tell(&mut self, state: State, host: &mut Host) {
        host.state(&state);
        if state == State::Up {
            host.ready();
        }
        self.told = state;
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
        let status = self.running.as_ref();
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
