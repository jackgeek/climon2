//! The plugin at work: it finds ngrok, starts it to learn whether it has a
//! login, and has the user give it one. Opening an endpoint is #2427's and
//! #2428's: until then the plugin says so once there is a login.
use crate::{
    Surroundings,
    attempt::{Attempt, Outcome},
    configuration::Configuration,
    program::NGROK,
    sign_in::{SignIn, Wrong},
    token::Token,
};
use climon2_plugin_base::{Code, Event, Finder, Found, Host, Options, Question, State, Trouble};
use std::{path::PathBuf, time::Duration};

/// How long after a start that came to nothing the next one is.
const RETRY: Duration = Duration::from_secs(60);

/// How long after one look at ngrok's configuration file the next is. A
/// change brings the next start forward.
const POLL: Duration = Duration::from_secs(5);

/// What the user reads after the host's sentence once ngrok has a login.
const NOT_YET: &str = "this climon2 cannot open an ngrok endpoint yet";

/// What the plugin is doing.
enum At {
    /// Looking for the program.
    Finding,
    Trying(Attempt),
    /// The last start came to nothing.
    Waiting {
        /// When to look at the configuration file.
        look: Duration,
        /// When to start ngrok whether or not the file changed.
        again: Duration,
    },
    /// ngrok saves the user's authtoken. Its answer is never told.
    Saving(Question),
    /// ngrok has a login, and there is nothing more to do yet.
    Done,
}

impl At {
    /// When it wants a turn, but for the finder's own times.
    fn wakes(&self) -> Option<Duration> {
        match self {
            Self::Trying(attempt) => Some(attempt.wakes()),
            Self::Waiting { look, again } => Some(*look.min(again)),
            Self::Saving(question) => Some(question.wakes()),
            Self::Finding | Self::Done => None,
        }
    }
}

pub struct Agent {
    finder: Finder,
    /// The program, once it is found.
    program: PathBuf,
    configuration: Configuration,
    sign_in: SignIn,
    at: At,
    /// The state the host was last told.
    told: Option<State>,
}

impl Agent {
    /// # Errors
    ///
    /// When the options name the program by no full path.
    pub fn new(surroundings: Surroundings, options: &Options) -> Result<Self, String> {
        Ok(Self {
            finder: Finder::new(&NGROK, options)?,
            program: PathBuf::new(),
            configuration: Configuration::at(surroundings.configuration),
            sign_in: SignIn::new(surroundings.token),
            at: At::Finding,
            told: None,
        })
    }

    pub fn turn(&mut self, now: Duration, event: &Event, host: &mut Host) {
        if let Event::Started = event {
            self.tell(State::Starting, host);
            self.find(now, host);
        } else if let Some(token) = self.sign_in.turn(event, host) {
            self.save(now, token, host);
        } else if let At::Finding = self.at {
            let found = self.finder.turn(now, event, host);
            self.looked(now, found, host);
        } else {
            self.go_on(now, event, host);
        }
    }

    pub fn wakes(&self) -> Option<Duration> {
        if let At::Finding = self.at {
            self.finder.wakes()
        } else {
            self.at.wakes()
        }
    }

    fn go_on(&mut self, now: Duration, event: &Event, host: &mut Host) {
        match &mut self.at {
            At::Trying(attempt) => {
                let outcome = attempt.turn(now, event, host);
                self.tried(now, outcome, host);
            }
            At::Waiting { look, again } => {
                let (look, again) = (*look, *again);
                self.wait(now, look, again, host);
            }
            At::Saving(question) => {
                let answer = question.turn(now, event, host);
                self.saved(now, answer.map(|answer| answer.succeeded()), host);
            }
            At::Finding | At::Done => {}
        }
    }

    fn find(&mut self, now: Duration, host: &mut Host) {
        self.at = At::Finding;
        let found = self.finder.look(now, host);
        self.looked(now, found, host);
    }

    /// Takes in what a look for the program gave, if it is over.
    fn looked(&mut self, now: Duration, found: Option<Found>, host: &mut Host) {
        match found {
            None => {}
            Some(Found::Program(program)) => {
                self.program = program;
                self.start(now, host);
            }
            Some(Found::Missing(trouble)) => self.tell(State::Retrying(trouble), host),
        }
    }

    /// Starts ngrok to learn whether it has a login.
    fn start(&mut self, now: Duration, host: &mut Host) {
        match self.configuration.begin() {
            Ok(settings) => {
                self.at = At::Trying(Attempt::start(now, &self.program, settings, host));
            }
            Err(_) => {
                let message = "it cannot write to a temporary folder of its own";
                self.failed(now, Trouble::new(Code::Internal, message), host);
            }
        }
    }

    /// Takes in how a start came out, if it has.
    fn tried(&mut self, now: Duration, outcome: Option<Outcome>, host: &mut Host) {
        if let Some(outcome) = outcome {
            self.came_out(now, outcome, host);
        }
    }

    fn came_out(&mut self, now: Duration, outcome: Outcome, host: &mut Host) {
        match outcome {
            Outcome::SignedIn => self.signed_in(host),
            Outcome::Refused(wrong) => self.refused(now, wrong, host),
            Outcome::Failed(trouble) => self.failed(now, trouble, host),
            Outcome::Gone => self.find(now, host),
        }
    }

    fn signed_in(&mut self, host: &mut Host) {
        self.at = At::Done;
        self.sign_in.over(host);
        let not_yet = Trouble::new(Code::Unsupported, NOT_YET);
        self.tell(State::Failed(not_yet), host);
    }

    fn refused(&mut self, now: Duration, wrong: Wrong, host: &mut Host) {
        self.rest(now);
        let message = Some(self.sign_in.message(wrong));
        self.tell(State::SignInNeeded { message }, host);
        self.sign_in.refused(wrong, host);
    }

    /// The sign-in is left as it is: this says nothing of the login.
    fn failed(&mut self, now: Duration, trouble: Trouble, host: &mut Host) {
        self.rest(now);
        self.tell(State::Retrying(trouble), host);
    }

    fn rest(&mut self, now: Duration) {
        self.at = At::Waiting {
            look: now + POLL,
            again: now + RETRY,
        };
    }

    fn wait(&mut self, now: Duration, look: Duration, again: Duration, host: &mut Host) {
        if again <= now || (look <= now && self.configuration.changed()) {
            self.start(now, host);
        } else if look <= now {
            let look = now + POLL;
            self.at = At::Waiting { look, again };
        }
    }

    /// Hands `token` to ngrok, in place of whatever start is under way: that
    /// one would not know it.
    fn save(&mut self, now: Duration, token: Token, host: &mut Host) {
        match &self.at {
            // The program went away while the user was asked.
            At::Finding => return self.sign_in.unsaved(host),
            At::Trying(attempt) => attempt.end(host),
            _ => {}
        }
        self.at = At::Saving(token.save(&self.program, now, host));
    }

    /// Takes in whether ngrok saved the authtoken, if that is known.
    fn saved(&mut self, now: Duration, saved: Option<bool>, host: &mut Host) {
        match saved {
            None => {}
            Some(true) => {
                self.sign_in.saved();
                self.start(now, host);
            }
            Some(false) => {
                self.sign_in.unsaved(host);
                self.rest(now);
            }
        }
    }

    /// Tells the host the state, when it is not the one it was told last.
    fn tell(&mut self, state: State, host: &mut Host) {
        if self.told.as_ref() != Some(&state) {
            host.state(&state);
            self.told = Some(state);
        }
    }
}
