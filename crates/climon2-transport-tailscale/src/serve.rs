//! One foreground `tailscale serve`, kept running. Tailscale forwards for
//! as long as the command runs and takes the forward down with it, however
//! it ends (measured, #944), so nothing here is ever cleaned up. It is never
//! run with `--bg`, which would outlive the plugin. For the same reason it
//! gets no time to end by itself where ending it at once can be chosen.
//!
//! What it forwards, and whether it is `tailscale serve` or `tailscale
//! funnel`, is the role's to say, in its arguments.
use crate::program::TAILSCALE;
use climon2_plugin_base::{Code, Event, Host, Run, State, Stopping, Stream, Trouble};
use std::{
    env::consts::OS,
    path::{Path, PathBuf},
    time::Duration,
};

/// How long the command has to say that it serves. One that waits for
/// something else says so nowhere this plugin reads.
const PATIENCE: Duration = Duration::from_secs(15);

/// How long after a command that failed the next is run: this, then twice
/// as long each time, up to [`LONGEST_WAIT`].
const FIRST_WAIT: Duration = Duration::from_secs(1);

/// The longest of those waits, and how long a command serves before the next
/// wait is the first again.
const LONGEST_WAIT: Duration = Duration::from_secs(60);

/// How the line begins that the command prints once it serves.
const SERVES: &str = "Press Ctrl+C to exit";

/// The most characters of Tailscale's own line that are passed on.
const LONGEST_LINE: usize = 300;

pub struct Serve {
    arguments: Vec<String>,
    /// The program that is to serve, once one is.
    program: PathBuf,
    /// The command that runs, if one does.
    command: Option<Command>,
    /// When the next is run, after one that failed.
    again: Option<Duration>,
    /// How long the next wait is.
    wait: Duration,
    /// Why the last command failed.
    trouble: Option<Trouble>,
}

/// One run of `tailscale serve`.
struct Command {
    run: Run,
    /// When it must have said that it serves.
    until: Duration,
    /// When it said so.
    serves: Option<Duration>,
    said: Said,
}

/// What the command printed as its errors.
#[derive(Default)]
struct Said {
    /// Whether Tailscale refused this user.
    denied: bool,
    /// The line that says why the command ends: the refusal, or else the
    /// last one that is not empty.
    why: Option<String>,
}

impl Serve {
    /// One that runs `tailscale` with `arguments`, and nothing yet.
    pub fn new(arguments: Vec<String>) -> Self {
        Self {
            arguments,
            program: PathBuf::new(),
            command: None,
            again: None,
            wait: FIRST_WAIT,
            trouble: None,
        }
    }

    /// Has `program` serve from now on. One that serves already goes on.
    pub fn on(&mut self, now: Duration, program: &Path, host: &mut Host) {
        self.program = program.to_owned();
        if self.command.is_none() && self.again.is_none() {
            self.run(now, host);
        }
    }

    /// Serves no more, with nothing left of what went wrong.
    pub fn off(&mut self, host: &mut Host) {
        if let Some(command) = &self.command {
            host.end(command.run);
        }
        *self = Self::new(std::mem::take(&mut self.arguments));
    }

    /// Takes in what `event` says of the command, and what is due at `now`.
    pub fn turn(&mut self, now: Duration, event: &Event, host: &mut Host) {
        let over = |command: &mut Command| command.is_over(now, event, host);
        if let Some(command) = self.command.take_if(over) {
            self.failed(now, &command);
        }
        if self.again.is_some_and(|due| due <= now) {
            self.run(now, host);
        }
    }

    pub fn wakes(&self) -> Option<Duration> {
        let command = self.command.as_ref();
        command.map_or(self.again, Command::wakes)
    }

    /// The state of the transport while Tailscale does not serve. None
    /// while it does.
    pub fn state(&self) -> Option<State> {
        let serves = self.command.as_ref().and_then(|command| command.serves);
        if serves.is_some() {
            return None;
        }
        let trouble = self.trouble.clone();
        Some(trouble.map_or(State::Starting, State::Retrying))
    }

    fn run(&mut self, now: Duration, host: &mut Host) {
        let mut command = TAILSCALE.command(&self.program);
        command.args(&self.arguments);
        self.again = None;
        self.command = Some(Command {
            run: host.run(command, Stopping::AtOnce),
            until: now + PATIENCE,
            serves: None,
            said: Said::default(),
        });
    }

    /// `command` came to nothing, or serves no more.
    fn failed(&mut self, now: Duration, command: &Command) {
        let lasted = |since| now >= since + LONGEST_WAIT;
        if command.serves.is_some_and(lasted) {
            self.wait = FIRST_WAIT;
        }
        self.trouble = Some(Trouble::new(Code::ProviderError, command.said.told(OS)));
        self.again = Some(now + self.wait);
        self.wait = LONGEST_WAIT.min(self.wait * 2);
    }
}

impl Command {
    /// Takes in `event`, and says whether nothing more comes of the command:
    /// it ended, or it is ended here because it does not serve.
    fn is_over(&mut self, now: Duration, event: &Event, host: &mut Host) -> bool {
        match event {
            Event::Printed { run, stream, line } if *run == self.run => {
                self.printed(now, *stream, line.trim());
            }
            Event::Ended { run, .. } if *run == self.run => return true,
            _ => {}
        }
        let late = self.wakes().is_some_and(|due| due <= now);
        if late {
            host.end(self.run);
        }
        late
    }

    fn wakes(&self) -> Option<Duration> {
        self.serves.is_none().then_some(self.until)
    }

    fn printed(&mut self, now: Duration, stream: Stream, line: &str) {
        if line.starts_with(SERVES) {
            self.serves = self.serves.or(Some(now));
            // What was said before did not end it.
            self.said = Said::default();
        } else if stream == Stream::Errors {
            self.said.hear(line);
        }
    }
}

impl Said {
    fn hear(&mut self, line: &str) {
        // What follows a refusal is advice.
        if !self.denied && !line.is_empty() {
            self.why = Some(line.chars().take(LONGEST_LINE).collect());
        }
        self.denied |= line.contains("Access denied");
    }

    /// What the user is told of it on `system`. Windows has no operator to
    /// set: its own line says who holds Tailscale.
    fn told(&self, system: &str) -> String {
        if self.denied && system != "windows" {
            return "Tailscale does not let this user serve a port. \
                    Run once: sudo tailscale set --operator=$USER"
                .to_owned();
        }
        match &self.why {
            Some(line) => format!("Tailscale did not serve the port: {line}"),
            None => "Tailscale did not serve the port".to_owned(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The operator is a setting of Unix alone.
    #[test]
    fn a_refusal_names_the_operator_setting_on_unix_alone() {
        let mut said = Said::default();
        said.hear("Access denied: serve config denied");
        said.hear("To not require root, use 'sudo tailscale set --operator=$USER' once.");
        for system in ["linux", "macos"] {
            let why = said.told(system);
            assert!(why.ends_with("sudo tailscale set --operator=$USER"));
        }
        let own = "Tailscale did not serve the port: Access denied: serve config denied";
        assert_eq!(said.told("windows"), own);
    }
}
