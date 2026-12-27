use crate::Program;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

/// One scripted run of a provider program.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Script {
    pub(crate) program: Program,
    pub(crate) source: Source,
    pub(crate) run: Vec<Step>,
    pub(crate) then: Then,
    /// What the program does on a signal. One that is not named ends it, as
    /// a signal ends any program.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) signals: BTreeMap<Signal, Reaction>,
}

/// Where a script comes from.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub(crate) enum Source {
    /// The real program, recorded by `climon2-provider-record`.
    Recorded {
        version: String,
        platform: String,
        arguments: Vec<String>,
    },
    /// Written by hand; the text names where its words were measured.
    ByHand(String),
}

/// One step of a run. Text is written exactly as it stands, so a line holds
/// its own line ending.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Step {
    Stdout(String),
    Stderr(String),
    /// Holds the run until the test releases this name.
    Wait(String),
    /// Starts the program again as a program of its own, with this word as
    /// its one argument: another call, which its own script answers. The
    /// run goes on at once.
    Starts(String),
}

/// What follows the last step of a run.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Then {
    Exit(u8),
    /// The program stays until it is stopped.
    Stays,
}

/// A signal a provider program can catch. Windows has Ctrl+Break alone, and
/// it alone has that one.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Signal {
    SigHup,
    SigInt,
    SigTerm,
    #[serde(rename = "CTRL_BREAK")]
    CtrlBreak,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Reaction {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) run: Vec<Step>,
    pub(crate) then: After,
}

/// What follows a signal.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum After {
    Exit(u8),
    /// The signal ends the program.
    Dies,
    /// The program goes on with its run: it ignores the signal.
    GoesOn,
}

const SOURCE_RULE: &str = "a provider script's `source` names the version, platform and arguments it was `recorded` with, or marks it written `by-hand` and says where its texts come from";

impl Script {
    /// The script in the file at `path`.
    ///
    /// # Panics
    ///
    /// When it cannot be read or [`Script::parse`] refuses it.
    pub fn read(path: &Path) -> Self {
        let refused = |why: &dyn std::fmt::Display| -> ! { panic!("{}: {why}", path.display()) };
        let text = std::fs::read_to_string(path).unwrap_or_else(|error| refused(&error));
        Self::parse(&text).unwrap_or_else(|error| refused(&error))
    }

    /// The script `text` holds, or why it is refused.
    pub fn parse(text: &str) -> Result<Self, String> {
        let value: Value = serde_json::from_str(text).map_err(|error| error.to_string())?;
        checked_source(&value)?;
        let script: Self = serde_json::from_value(value).map_err(|error| error.to_string())?;
        let mut names = BTreeSet::new();
        for name in script.waits() {
            if !names.insert(name) {
                return Err(format!("two waits are named `{name}`"));
            }
        }
        Ok(script)
    }

    /// The script as the text of its file.
    pub(crate) fn text(&self) -> String {
        let text = serde_json::to_string_pretty(self).expect("a script is JSON");
        format!("{text}\n")
    }

    /// The names of the script's waits.
    pub(crate) fn waits(&self) -> impl Iterator<Item = &str> {
        let reactions = self.signals.values().flat_map(|reaction| &reaction.run);
        self.run.iter().chain(reactions).filter_map(|step| {
            let Step::Wait(name) = step else { return None };
            Some(name.as_str())
        })
    }
}

fn checked_source(script: &Value) -> Result<(), String> {
    let source = script.get("source").ok_or(SOURCE_RULE)?;
    let source = Source::deserialize(source).map_err(|error| format!("{SOURCE_RULE}: {error}"))?;
    let named = match &source {
        Source::Recorded {
            version, platform, ..
        } => !version.trim().is_empty() && !platform.trim().is_empty(),
        Source::ByHand(from) => !from.trim().is_empty(),
    };
    named.then_some(()).ok_or(SOURCE_RULE.to_owned())
}
