//! The web role (#2420): the web monitor stays on loopback, and Tailscale
//! serves it over HTTPS at this machine's name in the tailnet. Only machines
//! the tailnet lets through reach it. `funnel = true` in the options file is
//! the one thing that opens it to the internet, by another command; nothing
//! else here runs that one, and nothing falls back from one to the other.
use crate::{
    HTTPS_PORT,
    certificates::Certificates,
    serve::Serve,
    status::Status,
    tailnet::{NAMELESS, Tailnet, Told},
    watch::Watch,
};
use climon2_plugin_base::{Code, Event, Host, Options, Reach, Reads, State, Trouble, WebAddress};
use std::time::Duration;

/// The page is the one Tailscale's own program names.
const NO_FUNNEL: &str = "Your tailnet's policy does not let this machine use Funnel, which the \
                         option funnel = true asks for. See https://tailscale.com/s/no-funnel";

pub struct Web {
    /// The HTTPS port of the address.
    port: u16,
    funnel: bool,
    tailnet: Tailnet,
    serve: Serve,
    certificates: Certificates,
    /// The address, or what keeps this machine from having one, at the last
    /// status that Tailscale gave while it ran.
    origin: Result<String, Lack>,
    told: Told,
}

/// What this machine must have in its tailnet first.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Lack {
    Name,
    Certificates,
    Funnel,
}

impl Web {
    /// The web monitor's `port` on loopback, served as `options` say.
    pub fn new(port: u16, watch: Watch, options: &Options) -> Self {
        let https_port = options.port("https_port").unwrap_or(HTTPS_PORT);
        let funnel = options.is_on("funnel");
        let arguments = [
            if funnel { "funnel" } else { "serve" },
            &format!("--https={https_port}"),
            &format!("http://127.0.0.1:{port}"),
        ];
        Self {
            port: https_port,
            funnel,
            tailnet: Tailnet::new(watch),
            serve: Serve::new(arguments.map(str::to_owned).into()),
            certificates: Certificates::default(),
            origin: Err(Lack::Name),
            told: Told::default(),
        }
    }

    pub fn turn(&mut self, now: Duration, event: &Event, host: &mut Host) {
        self.serve.turn(now, event, host);
        self.certificates.turn(event);
        if self.tailnet.turn(now, event, host) {
            self.looked(now, host);
        }
        self.told.tell(self.state(), host);
    }

    pub fn wakes(&self) -> Option<Duration> {
        let wakes = [self.tailnet.wakes(), self.serve.wakes()];
        wakes.into_iter().flatten().min()
    }

    /// Serves while Tailscale runs and this machine lacks nothing. While
    /// Tailscale says nothing, what is served is left alone.
    fn looked(&mut self, now: Duration, host: &mut Host) {
        if self.tailnet.is_down() {
            self.serve.off(host);
            self.certificates.over(host);
        }
        let Some(status) = self.tailnet.running() else {
            return;
        };
        let origin = self.origin(status);
        if origin != self.origin {
            // Tailscale serves a machine by its name, so another name is
            // another serve.
            self.serve.off(host);
            self.origin = origin;
        }
        self.ask_for_certificates(host);
        if let Some(program) = self.tailnet.program().filter(|_| self.origin.is_ok()) {
            self.serve.on(now, program, host);
        }
    }

    fn ask_for_certificates(&mut self, host: &mut Host) {
        if self.origin == Err(Lack::Certificates) {
            self.certificates.missing(host);
        } else {
            self.certificates.over(host);
        }
    }

    /// The address this machine has while its status is `status`. It comes
    /// from the status alone, never from what a command prints.
    fn origin(&self, status: &Status) -> Result<String, Lack> {
        let name = status.name().ok_or(Lack::Name)?;
        if !status.has_certificates() {
            return Err(Lack::Certificates);
        }
        if self.funnel && !status.may_funnel() {
            return Err(Lack::Funnel);
        }
        Ok(self.address(&name))
    }

    /// The machine `name` on the port it is served on, as a browser writes
    /// it.
    fn address(&self, name: &str) -> String {
        match self.port {
            HTTPS_PORT => format!("https://{name}"),
            port => format!("https://{name}:{port}"),
        }
    }

    fn state(&self) -> State {
        let waits = self.tailnet.state();
        waits.unwrap_or_else(|| match &self.origin {
            Err(lack) => self.lacks(*lack),
            Ok(origin) => self.serve.state().unwrap_or_else(|| self.up(origin)),
        })
    }

    fn lacks(&self, lack: Lack) -> State {
        let why = match lack {
            Lack::Certificates => return self.certificates.state(),
            Lack::Name => NAMELESS,
            Lack::Funnel => NO_FUNNEL,
        };
        State::Retrying(Trouble::new(Code::ProviderError, why))
    }

    /// The state while `origin` is served, with what is so of the command
    /// that serves it. With either, the encryption ends on this machine.
    fn up(&self, origin: &str) -> State {
        let address = WebAddress {
            origin: origin.to_owned(),
            reads: Reads::Devices,
            reach: if self.funnel {
                Reach::Open
            } else {
                Reach::Gated
            },
        };
        State::UpOn {
            addresses: vec![address],
        }
    }
}
