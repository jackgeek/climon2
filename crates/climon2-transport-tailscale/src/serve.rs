//! One foreground `tailscale serve`, kept running. Tailscale forwards for
//! as long as the command runs and takes the forward down with it, however
//! it ends (measured, #944), so nothing here is ever cleaned up. It is never
//! run with `--bg`, which would outlive the plugin.
//!
//! What it forwards is the role's to say, in its arguments. The web role
//! (#2420) can use this too.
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
    /// The program that is to serve, while one is.
    program: Option<PathBuf>,
    phase: Phase,
    /// How long the next wait is.
    wait: Duration,
    /// Why the last command failed, until one serves.
    trouble: Option<Trouble>,
}

enum Phase {
    /// No command runs and none is to.
    Off,
    Asked {
        run: Run,
        until: Duration,
        said: Said,
    },
    Serving {
        run: Run,
        since: Duration,
        said: Said,
    },
    /// The last command failed, and the next is run then.
    Waiting { until: Duration },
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
    /// One that runs `tailscale serve` with `arguments`, and nothing yet.
    pub fn new(arguments: Vec<String>) -> Self {
        Self {
            arguments,
            program: None,
            phase: Phase::Off,
            wait: FIRST_WAIT,
            trouble: None,
        }
    }

    /// Has `program` serve from now on. One that serves already goes on.
    pub fn on(&mut self, now: Duration, program: &Path, host: &mut Host) {
        self.program = Some(program.to_owned());
        if let Phase::Off = self.phase {
            self.run(now, host);
        }
    }

    /// Serves no more, with nothing left of what went wrong.
    pub fn off(&mut self, host: &mut Host) {
        if let Some(run) = self.phase.run() {
            host.end(run);
        }
        *self = Self::new(std::mem::take(&mut self.arguments));
    }

    /// Takes in what `event` says of the command, and what is due at `now`.
    pub fn turn(&mut self, now: Duration, event: &Event, host: &mut Host) {
        match event {
            Event::Printed { run, stream, line } if self.phase.run() == Some(*run) => {
                self.printed(now, *stream, line.trim());
            }
            Event::Ended { run, .. } if self.phase.run() == Some(*run) => self.failed(now),
            _ => {}
        }
        if self.wakes().is_some_and(|due| due <= now) {
            self.due(now, host);
        }
    }

    pub fn wakes(&self) -> Option<Duration> {
        match self.phase {
            Phase::Asked { until, .. } | Phase::Waiting { until } => Some(until),
            Phase::Off | Phase::Serving { .. } => None,
        }
    }

    /// The state of the transport while Tailscale does not serve. None
    /// while it does.
    pub fn state(&self) -> Option<State> {
        if let Phase::Serving { .. } = self.phase {
            return None;
        }
        let trouble = self.trouble.clone();
        Some(trouble.map_or(State::Starting, State::Retrying))
    }

    fn run(&mut self, now: Duration, host: &mut Host) {
        let Some(program) = &self.program else {
            return;
        };
        let mut command = TAILSCALE.command(program);
        command.arg("serve").args(&self.arguments);
        self.phase = Phase::Asked {
            run: host.run(command, Stopping::Terminate),
            until: now + PATIENCE,
            said: Said::default(),
        };
    }

    fn printed(&mut self, now: Duration, stream: Stream, line: &str) {
        if let Phase::Asked { run, .. } = self.phase
            && line.starts_with(SERVES)
        {
            self.trouble = None;
            self.phase = Phase::Serving {
                run,
                since: now,
                said: Said::default(),
            };
        } else if stream == Stream::Errors
            && let Phase::Asked { said, .. } | Phase::Serving { said, .. } = &mut self.phase
        {
            said.hear(line);
        }
    }

    /// The command came to nothing, or serves no more.
    fn failed(&mut self, now: Duration) {
        let said = match std::mem::replace(&mut self.phase, Phase::Off) {
            Phase::Serving { since, said, .. } => {
                if now >= since + LONGEST_WAIT {
                    self.wait = FIRST_WAIT;
                }
                said
            }
            Phase::Asked { said, .. } => said,
            Phase::Off | Phase::Waiting { .. } => Said::default(),
        };
        self.trouble = Some(Trouble::new(Code::ProviderError, said.told(OS)));
        let until = now + self.wait;
        self.phase = Phase::Waiting { until };
        self.wait = LONGEST_WAIT.min(self.wait * 2);
    }

    fn due(&mut self, now: Duration, host: &mut Host) {
        match self.phase.run() {
            Some(run) => {
                host.end(run);
                self.failed(now);
            }
            None => self.run(now, host),
        }
    }
}

impl Phase {
    fn run(&self) -> Option<Run> {
        match self {
            Self::Asked { run, .. } | Self::Serving { run, .. } => Some(*run),
            Self::Off | Self::Waiting { .. } => None,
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
