//! This machine in its tailnet, as every role needs it: how Tailscale
//! stands, and the sign-in when there is none (#2417, #2418). A role adds
//! what it does while Tailscale runs, and tells its host of both.
use crate::{
    sign_in::SignIn,
    status::{Standing, Status},
    watch::{Seen, Watch},
};
use climon2_plugin_base::{Event, Host, State};
use std::{path::Path, time::Duration};

/// Why a machine that has no name in its tailnet has no address there.
pub const NAMELESS: &str = "Tailscale gives this machine no name in your tailnet";

pub struct Tailnet {
    watch: Watch,
    sign_in: SignIn,
    /// How Tailscale stood at the last look, once there was one.
    standing: Option<Standing>,
    /// The status the last look gave, if it gave one.
    status: Option<Status>,
}

impl Tailnet {
    pub fn new(watch: Watch) -> Self {
        Self {
            watch,
            sign_in: SignIn::default(),
            standing: None,
            status: None,
        }
    }

    /// Goes on, and says whether it looked at Tailscale anew. The start is
    /// told to the host here, which is where [`Told`] begins.
    pub fn turn(&mut self, now: Duration, event: &Event, host: &mut Host) -> bool {
        self.sign_in.turn(now, event, host);
        let seen = match event {
            Event::Started => {
                host.state(&State::Starting);
                self.watch.begin(now, host)
            }
            event => self.watch.turn(now, event, host),
        };
        let looked = seen.is_some();
        if let Some(seen) = seen {
            self.take(now, seen, host);
        }
        looked
    }

    pub fn wakes(&self) -> Option<Duration> {
        self.watch.wakes()
    }

    fn take(&mut self, now: Duration, seen: Seen, host: &mut Host) {
        let (standing, status) = match seen {
            Seen::Status(status) => {
                let standing = status.standing();
                self.sign_in.saw(now, &standing, self.watch.program(), host);
                (standing, Some(status))
            }
            Seen::Unanswered(trouble) => {
                self.sign_in.unanswered(host);
                (Standing::NotUp(trouble), None)
            }
            Seen::Missing(trouble) => {
                self.sign_in.over(host);
                (Standing::NotUp(trouble), None)
            }
        };
        self.status = status;
        self.standing = Some(standing);
    }

    /// The program that gave the last status.
    pub fn program(&self) -> Option<&Path> {
        self.watch.program()
    }

    /// The last status, while Tailscale runs.
    pub fn running(&self) -> Option<&Status> {
        let runs = self.standing == Some(Standing::Running);
        self.status.as_ref().filter(|_| runs)
    }

    /// Whether Tailscale itself said that it does not run. It said nothing
    /// when it was not found or did not answer.
    pub fn is_down(&self) -> bool {
        self.status.is_some() && self.running().is_none()
    }

    /// The state of the transport while Tailscale does not run, and while
    /// it waits for a sign-in, why. None while it runs.
    pub fn state(&self) -> Option<State> {
        Some(match &self.standing {
            None => State::Starting,
            Some(Standing::Running) => return None,
            Some(Standing::NotUp(trouble)) => State::Retrying(trouble.clone()),
            Some(Standing::SignedOut | Standing::Expired | Standing::Unapproved) => {
                let message = self.sign_in.message();
                State::SignInNeeded { message }
            }
        })
    }
}

/// The state the host was told last.
pub struct Told(State);

impl Default for Told {
    fn default() -> Self {
        Self(State::Starting)
    }
}

impl Told {
    /// Tells the host `state`, and says whether it did: not when it is what
    /// it was told last.
    pub fn tell(&mut self, state: State, host: &mut Host) -> bool {
        let new = self.0 != state;
        if new {
            host.state(&state);
            self.0 = state;
        }
        new
    }
}
