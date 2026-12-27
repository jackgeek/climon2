//! The authtoken the user pasted: a secret with one way to go, into ngrok's
//! own keeping.
use crate::program::NGROK;
use climon2_plugin_base::{Host, Question, Typed};
use std::{path::Path, time::Duration};

/// The most characters of an authtoken. Known ones have about 50.
const LONGEST: usize = 256;

/// An authtoken in the form of one. It has no debug text, cannot be copied
/// and cannot be read back: [`Token::save`] is all that can be done with
/// it, once.
pub struct Token(String);

/// Whether an authtoken may hold `part`.
pub fn of_a_token(part: char) -> bool {
    part.is_ascii_alphanumeric() || matches!(part, '_' | '-')
}

impl Token {
    /// The authtoken in `typed`, without the spaces a paste may bring, when
    /// it is letters, digits, `_` and `-` alone. One that begins with a
    /// hyphen would be read as an option.
    pub fn read(typed: &Typed) -> Option<Self> {
        let token = typed.expose().trim();
        let fits = (1..=LONGEST).contains(&token.len());
        let is_token = fits && !token.starts_with('-') && token.chars().all(of_a_token);
        is_token.then(|| Self(token.to_owned()))
    }

    /// Has the ngrok at `program` save it in its own configuration file. It
    /// is gone from this plugin once that run has begun.
    ///
    /// This is the one place where a secret is an argument (#935, item 10;
    /// THR-04): ngrok takes it in no other way. While that run lasts, other
    /// local programs may be able to read it. What the run prints may repeat
    /// it, so nobody may log it or pass it on.
    pub fn save(self, program: &Path, now: Duration, host: &mut Host) -> Question {
        let mut command = NGROK.command(program);
        command.args(["config", "add-authtoken", &self.0]);
        Question::ask(now, command, host)
    }
}
