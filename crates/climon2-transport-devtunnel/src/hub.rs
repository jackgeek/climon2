//! The hub end. So far it finds `devtunnel`, signs the user in and says
//! how that stands; reaching a relay through its tunnel is #2424's, and
//! until then every relay is refused.
use crate::{
    settings::Account,
    sign_in::SignIn,
    user::Standing,
    watch::{Seen, Watch},
};
use climon2_plugin_base::{Code, Event, Host, Resolve, State, Trouble};
use std::time::Duration;

/// What the user reads after the host's sentence when a relay is asked
/// for.
const NO_RELAY_YET: &str = "this climon2 cannot reach a relay through a dev tunnel yet";

pub struct Hub {
    watch: Watch,
    sign_in: SignIn,
    /// What the last look showed, once there was one.
    seen: Option<Seen>,
    /// The state the host was last told.
    told: State,
}

impl Hub {
    pub fn new(watch: Watch, account: Account) -> Self {
        Self {
            watch,
            sign_in: SignIn::new(account),
            seen: None,
            told: State::Starting,
        }
    }

    pub fn turn(&mut self, now: Duration, event: Event, host: &mut Host) {
        match event {
            Event::Resolve(asked) => self.resolve(&asked, host),
            // Nothing was started for the relay.
            Event::Release(_) => {}
            event => {
                self.sign_in.turn(&event, host);
                if let Some(seen) = self.look(now, &event, host) {
                    self.sign_in.saw(&seen, self.watch.program(), host);
                    self.seen = Some(seen);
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

    /// The state of the transport: up once the program is there and a user
    /// is signed in.
    fn state(&self) -> State {
        match &self.seen {
            None => State::Starting,
            Some(Ok(Standing::SignedIn)) => State::Up,
            Some(Ok(Standing::SignedOut)) => State::SignInNeeded {
                message: self.sign_in.message(),
            },
            Some(Err(trouble)) => State::Retrying(trouble.clone()),
        }
    }

    /// Tells the host the state, when it is not the one it was told last.
    /// `ready` follows every sign-in: no relay could be answered for
    /// before it.
    fn report(&mut self, host: &mut Host) {
        let state = self.state();
        if state == self.told {
            return;
        }
        host.state(&state);
        if state == State::Up {
            host.ready();
        }
        self.told = state;
    }

    /// No relay is reached yet: one asked for before a user is signed in
    /// is worth asking for again, and after that the answer is final.
    fn resolve(&self, asked: &Resolve, host: &mut Host) {
        let trouble = match self.told {
            State::Up => Trouble::new(Code::Unsupported, NO_RELAY_YET),
            _ => Trouble::new(Code::NotReady, ""),
        };
        host.refuse(asked.request, &trouble);
    }
}
