//! The host's own sentence for each error code (#938, item 8), and how a
//! plugin's words follow it: always in quotes, so that they never pass for
//! climon2's own.
use crate::{Code, Fault, options};
use climon2_core::plugin::PluginName;
use std::time::Duration;

/// The host's sentence for an address outside the shapes it accepts.
pub const UNUSABLE_ADDRESS: &str = "it reported an address climon2 cannot use";

/// The host's sentence for a plugin that did not answer in time. The time
/// is the deadline's own: [`timed`] writes it in.
pub(crate) const NO_ANSWER: &str = "it did not answer within <seconds> seconds";

/// The host's sentence for a plugin whose process ended by itself.
pub(crate) const EXITED: &str = "it exited unexpectedly";

/// Where a sentence names a deadline.
const SECONDS: &str = "<seconds>";

/// `sentence` for a deadline of `within`.
pub(crate) fn timed(sentence: &str, within: Duration) -> String {
    sentence.replace(SECONDS, &within.as_secs().to_string())
}

/// Where a sentence names the plugin's options file.
const FILE: &str = "<file>";

/// The sentence for each [`Code`], in the order of its variants. The last
/// but one, `cancelled`, is the host's own answer to a plugin and is never
/// shown; from a plugin it reads as `internal` does.
const SENTENCES: [&str; 9] = [
    "it speaks no contract version this climon2 speaks",
    "it does not support this",
    "its options in <file> were not accepted",
    "sign-in was refused for this relay",
    "the program it drives is missing or too old",
    "its provider reported a fault",
    "not ready yet",
    "the plugin failed",
    "the plugin failed",
];

impl Code {
    /// The host's sentence for this code from the plugin `name`.
    pub fn sentence(self, name: &PluginName) -> String {
        SENTENCES[self as usize].replace(FILE, &options::file_name(name))
    }
}

impl Fault {
    /// What the user reads of this error from the plugin `name`: the
    /// host's sentence for its code, then the plugin's words if it sent
    /// any.
    pub fn shown(&self, name: &PluginName) -> String {
        said(&self.code.sentence(name), self.says.as_deref())
    }
}

/// `sentence`, followed by what the plugin says where it says anything.
/// Its words were made safe to stand between quotation marks when they
/// were read.
pub(crate) fn said(sentence: &str, says: Option<&str>) -> String {
    match says {
        Some(says) => format!("{sentence}; the plugin says \"{says}\""),
        None => sentence.to_owned(),
    }
}
