//! The seven words a user reads a transport plugin's condition by, the
//! same on every surface (spec #2370; #938, item 1). A plugin nothing needs
//! has no condition.
use serde::{Deserialize, Serialize};
use std::fmt;

/// How a transport plugin does: the five states a plugin reports, and the
/// two its host gives it. It is displayed as its word.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Condition {
    /// Started, its transport not yet up.
    Starting,
    SignInNeeded,
    Up,
    Retrying,
    Failed,
    /// Its host did not start it, or stopped it before it was of use.
    NotLoaded,
    /// It crashed or broke the contract, and its host starts it again.
    Restarting,
}

/// The word for each [`Condition`], in the order of its variants.
const WORDS: [&str; 7] = [
    "Starting",
    "Sign-in needed",
    "Up",
    "Retrying",
    "Failed",
    "Not loaded",
    "Restarting",
];

impl fmt::Display for Condition {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(WORDS[*self as usize])
    }
}
