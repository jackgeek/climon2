//! The user's login as this machine's `devtunnel` shows it: the program is
//! found, then asked every 5 seconds who is signed in.
use crate::{
    program::DEVTUNNEL,
    user::{self, Standing},
};
use climon2_plugin_base::{Answer, Event, Finder, Found, Host, Options, Question, RunEnd, Trouble};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

/// How long after one answer the next is asked for.
const POLL: Duration = Duration::from_secs(5);

/// What one look showed: how the user stands, or what is wrong, for the
/// state `retrying`.
pub type Seen = Result<Standing, Trouble>;

/// Watches the login from the start of the plugin to its end.
pub struct Watch {
    finder: Finder,
    /// The program, once it is found.
    program: Option<PathBuf>,
    asking: Option<Question>,
    poll: Option<Duration>,
}

impl Watch {
    /// A watch that has not begun.
    ///
    /// # Errors
    ///
    /// When the options name the program by no full path.
    pub fn new(options: &Options) -> Result<Self, String> {
        Ok(Self {
            finder: Finder::new(&DEVTUNNEL, options)?,
            program: None,
            asking: None,
            poll: None,
        })
    }

    /// Begins, at the plugin's start.
    pub fn begin(&mut self, now: Duration, host: &mut Host) -> Option<Seen> {
        self.program = None;
        let found = self.finder.look(now, host)?;
        self.found(now, found, host)
    }

    /// Goes on, and gives what it saw if `event` or the time showed it
    /// something.
    pub fn turn(&mut self, now: Duration, event: &Event, host: &mut Host) -> Option<Seen> {
        if let Some(question) = &mut self.asking {
            let answer = question.turn(now, event, host)?;
            self.asking = None;
            return self.answered(now, &answer, host);
        }
        self.find_or_ask(now, event, host)
    }

    /// Goes on while nothing is asked.
    fn find_or_ask(&mut self, now: Duration, event: &Event, host: &mut Host) -> Option<Seen> {
        if self.program.is_none() {
            let found = self.finder.turn(now, event, host)?;
            return self.found(now, found, host);
        }
        if self.poll.is_some_and(|due| due <= now) {
            self.ask(now, host);
        }
        None
    }

    /// The program that gave the last answer.
    pub fn program(&self) -> Option<&Path> {
        self.program.as_deref()
    }

    /// When it wants a turn whatever happens.
    pub fn wakes(&self) -> Option<Duration> {
        if let Some(question) = &self.asking {
            return Some(question.wakes());
        }
        self.poll.or_else(|| self.finder.wakes())
    }

    fn found(&mut self, now: Duration, found: Found, host: &mut Host) -> Option<Seen> {
        match found {
            Found::Program(program) => {
                self.program = Some(program);
                self.ask(now, host);
                None
            }
            Found::Missing(trouble) => Some(Err(trouble)),
        }
    }

    fn ask(&mut self, now: Duration, host: &mut Host) {
        self.poll = None;
        self.asking = self.program.as_ref().map(|program| {
            let mut command = DEVTUNNEL.command(program);
            command.args(["user", "show", "--json"]);
            Question::ask(now, command, host)
        });
    }

    fn answered(&mut self, now: Duration, answer: &Answer, host: &mut Host) -> Option<Seen> {
        if answer.end == Some(RunEnd::NotStarted) {
            // It was there and is not any more, as when it is removed.
            return self.begin(now, host);
        }
        self.poll = Some(now + POLL);
        Some(user::standing(answer))
    }
}
