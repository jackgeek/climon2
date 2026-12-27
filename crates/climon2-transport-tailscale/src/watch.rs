//! Tailscale as this machine's program shows it: the program is found, then
//! asked for its status every 5 seconds. Each role reads the same watch.
use crate::{program::TAILSCALE, status::Status};
use climon2_plugin_base::{
    Answer, Code, Event, Finder, Found, Host, Options, Question, RunEnd, Trouble,
};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

/// How long after one status the next is asked for.
const POLL: Duration = Duration::from_secs(5);

/// The most characters of Tailscale's own line that are passed on.
const LONGEST_LINE: usize = 300;

/// Watches Tailscale from the start of the plugin to its end.
pub struct Watch {
    finder: Finder,
    /// The program, once it is found.
    program: Option<PathBuf>,
    asking: Option<Question>,
    poll: Option<Duration>,
}

/// What one look at Tailscale showed.
pub enum Seen {
    Status(Status),
    /// The program is there and gave no status: what is wrong, for the state
    /// `retrying`, as in the next.
    Unanswered(Trouble),
    /// There is no program to ask.
    Missing(Trouble),
}

impl Watch {
    /// A watch that has not begun.
    ///
    /// # Errors
    ///
    /// When the options name the program by no full path.
    pub fn new(options: &Options) -> Result<Self, String> {
        Ok(Self {
            finder: Finder::new(&TAILSCALE, options)?,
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

    /// Goes on while no status is asked for.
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

    /// The program that gave the last status.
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
            Found::Missing(trouble) => Some(Seen::Missing(trouble)),
        }
    }

    fn ask(&mut self, now: Duration, host: &mut Host) {
        self.poll = None;
        self.asking = self.program.as_ref().map(|program| {
            let mut command = TAILSCALE.command(program);
            command.args(["status", "--json"]);
            Question::ask(now, command, host)
        });
    }

    fn answered(&mut self, now: Duration, answer: &Answer, host: &mut Host) -> Option<Seen> {
        if answer.end == Some(RunEnd::NotStarted) {
            // It was there and is not any more, as when it is removed.
            return self.begin(now, host);
        }
        self.poll = Some(now + POLL);
        Some(seen(answer))
    }
}

fn seen(answer: &Answer) -> Seen {
    if !answer.succeeded() {
        let said = answer.errors.lines().find(|line| !line.trim().is_empty());
        let said = said.map(|line| line.trim().chars().take(LONGEST_LINE).collect::<String>());
        let message = said.map_or_else(
            || "Tailscale did not answer".to_owned(),
            |said| format!("Tailscale did not answer: {said}"),
        );
        return unanswered(message);
    }
    let status = Status::read(&answer.output);
    status.map_or_else(
        || unanswered("Tailscale's status is not in a form this plugin knows".to_owned()),
        Seen::Status,
    )
}

fn unanswered(message: String) -> Seen {
    Seen::Unanswered(Trouble::new(Code::ProviderError, message))
}
