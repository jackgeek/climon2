//! One start of ngrok's agent, to learn whether it has a login: only a
//! start shows that. It opens no endpoint, so nothing becomes reachable.
//!
//! What ngrok logs is untrusted in form, and may repeat an authtoken: a
//! line of it is passed on only with an error code of ngrok's own that is
//! not about the authtoken, and never when it may hold one.
use crate::{configuration::Settings, program::NGROK, sign_in::Wrong, token::of_a_token};
use climon2_plugin_base::{Code, Event, Host, Run, RunEnd, Stopping, Stream, Trouble};
use serde_json::Value;
use std::{path::Path, time::Duration};

/// How long ngrok has to open its session.
const PATIENCE: Duration = Duration::from_secs(60);

/// What the agent logs once the service has taken its login.
const SESSION: &str = "tunnel session started";

/// What each of ngrok's own error codes begins with.
const CODE: &str = "ERR_NGROK_";

/// The most characters of ngrok's own line that are passed on.
const LONGEST_LINE: usize = 300;

/// The fewest characters in a row that are taken for an authtoken. Known
/// ones have about 50.
const SHORTEST_TOKEN: usize = 32;

/// How a start came out.
pub enum Outcome {
    /// The service took the login.
    SignedIn,
    /// It has no login, or a wrong one.
    Refused(Wrong),
    /// Something else is wrong, for the state `retrying`.
    Failed(Trouble),
    /// The program is not there any more.
    Gone,
}

/// A start that has not come out yet.
pub struct Attempt {
    run: Run,
    until: Duration,
    /// What ngrok first said went wrong, with its code.
    said: Option<Trouble>,
    /// Read by the run, and gone with it.
    _settings: Settings,
}

impl Attempt {
    pub fn start(now: Duration, program: &Path, settings: Settings, host: &mut Host) -> Self {
        let mut command = NGROK.command(program);
        command.args(["start", "--none", "--log", "stdout", "--log-format", "json"]);
        command.args(settings.arguments());
        Self {
            run: host.run(command, Stopping::Terminate),
            until: now + PATIENCE,
            said: None,
            _settings: settings,
        }
    }

    /// How it came out, if `event` or the time shows that. Its run is over
    /// then.
    pub fn turn(&mut self, now: Duration, event: &Event, host: &mut Host) -> Option<Outcome> {
        let outcome = match event {
            Event::Ended { run, end } if *run == self.run => return Some(self.ended(*end)),
            Event::Printed {
                run,
                stream: Stream::Output,
                line,
            } if *run == self.run => self.logged(line),
            _ => None,
        };
        let outcome = outcome.or_else(|| (self.until <= now).then(|| self.silent()));
        if outcome.is_some() {
            self.end(host);
        }
        outcome
    }

    /// Ends its run, however it stands.
    pub fn end(&self, host: &mut Host) {
        host.end(self.run);
    }

    /// When its time is over.
    pub fn wakes(&self) -> Duration {
        self.until
    }

    fn logged(&mut self, line: &str) -> Option<Outcome> {
        let line: Value = serde_json::from_str(line).ok()?;
        if line["msg"] == SESSION {
            return Some(Outcome::SignedIn);
        }
        self.went_wrong(line["err"].as_str()?)
    }

    fn went_wrong(&mut self, error: &str) -> Option<Outcome> {
        let code = code(error)?;
        if let Some(wrong) = Wrong::by(code) {
            return Some(Outcome::Refused(wrong));
        }
        self.said.get_or_insert_with(|| trouble(error, code));
        None
    }

    fn ended(&mut self, end: RunEnd) -> Outcome {
        if end == RunEnd::NotStarted {
            return Outcome::Gone;
        }
        self.failed("ngrok ended with no error code of its own; run ngrok yourself to see why")
    }

    fn silent(&mut self) -> Outcome {
        self.failed(
            "ngrok opened no session within 60 seconds; it may have no network, \
             or be newer than this plugin understands",
        )
    }

    /// What ngrok said went wrong, or else `otherwise`.
    fn failed(&mut self, otherwise: &str) -> Outcome {
        let said = self.said.take();
        Outcome::Failed(said.unwrap_or_else(|| Trouble::new(Code::ProviderError, otherwise)))
    }
}

/// The number of ngrok's error code in `error`.
fn code(error: &str) -> Option<&str> {
    let (_, after) = error.split_once(CODE)?;
    let ends = after.find(|part: char| !part.is_ascii_digit());
    let number = &after[..ends.unwrap_or(after.len())];
    (!number.is_empty()).then_some(number)
}

/// ngrok's first line about it, and its code. The code alone when that line
/// may hold an authtoken.
fn trouble(error: &str, code: &str) -> Trouble {
    let first = error.lines().map(str::trim).find(|line| !line.is_empty());
    let first = first.filter(|line| !may_hold_a_token(line));
    let first =
        first.map(|line| format!(": {}", line.chars().take(LONGEST_LINE).collect::<String>()));
    let first = first.unwrap_or_default();
    let message = format!("ngrok did not start{first} ({CODE}{code})");
    Trouble::new(Code::ProviderError, message)
}

/// Whether `line` holds an unbroken run of an authtoken's characters that is
/// as long as one may be, which no word of ngrok's is.
fn may_hold_a_token(line: &str) -> bool {
    line.split(|part| !of_a_token(part))
        .any(|run| run.len() >= SHORTEST_TOKEN)
}
