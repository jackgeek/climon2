//! The HTTPS certificates a tailnet must have before Tailscale can serve the
//! web monitor. They are turned on once, by an administrator of the tailnet,
//! on Tailscale's own site. The plugin only says so, and waits: it never runs
//! Tailscale's own way of turning them on.
use climon2_plugin_base::{Address, Code, Event, Host, Prompt, Reply, Show, State, Trouble};

/// Tailscale's page on turning them on.
const PAGE: &str = "https://tailscale.com/docs/how-to/set-up-https-certificates";

const NEEDED: &str = "HTTPS certificates must be enabled for your tailnet before Tailscale can \
                      serve the web monitor. This page says how.";

/// The prompt for them.
#[derive(Default)]
pub struct Certificates {
    open: Option<Prompt>,
    /// Whether the user was asked since the certificates were last missing.
    asked: bool,
    /// Whether the host has nowhere to show a prompt.
    mute: bool,
}

impl Certificates {
    /// Takes what `event` says of a prompt.
    pub fn turn(&mut self, event: &Event) {
        if let Event::Answered { prompt, reply } = event {
            self.mute |= *reply == Reply::Unsupported;
            self.open.take_if(|open| open == prompt);
        }
    }

    /// They are missing: the user is asked, once.
    pub fn missing(&mut self, host: &mut Host) {
        if !self.asked && !self.mute {
            self.asked = true;
            self.open = Some(host.show(&Show {
                text: NEEDED.to_owned(),
                address: Address::parse(PAGE),
                code: None,
            }));
        }
    }

    /// They are there, or nobody knows: nothing is asked any more.
    pub fn over(&mut self, host: &mut Host) {
        if let Some(prompt) = self.open.take() {
            host.withdraw(prompt);
        }
        self.asked = false;
    }

    /// The state while they are missing. It repeats the prompt once that is
    /// gone, or was never shown.
    pub fn state(&self) -> State {
        if self.open.is_some() {
            return State::Starting;
        }
        let message = format!("{NEEDED} {PAGE}");
        State::Retrying(Trouble::new(Code::ProviderError, message))
    }
}
