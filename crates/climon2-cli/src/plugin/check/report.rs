//! What `c2 plugin check` reports: one line for each check, then the rules
//! for authors that it does not test.
use super::{still_running, tap::Seen};
use climon2_plugin_host::{
    HELLO_WITHIN, MOST_ADDRESSES, RESOLVE_WITHIN, Role, START_WITHIN, STOP_WITHIN,
};
use std::{collections::BTreeMap, fmt, io};

/// One thing a run checks, in the order it is reported: what the default run
/// does, and then what a live one does (#2436).
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Check {
    Files,
    OptionTables,
    OptionsFile,
    ByHand,
    HelloWeb,
    HelloHub,
    HelloRelay,
    OtherVersions,
    Order,
    Messages,
    NewFields,
    NewRequest,
    NewNotification,
    UnknownOption,
    HelloTime,
    StartTime,
    Stop,
    ClosedInput,
    LeftRunning,
    LiveStart,
    LiveOrder,
    LiveMessages,
    States,
    Addresses,
    Prompts,
    Resolved,
    KeepsRunning,
    LiveStop,
    LiveLeftRunning,
}

/// What a line says of a check: its name, the rule for authors it tests
/// (docs/for-humans/protocol/transport-plugin/rules.md), if one covers it,
/// and what is expected.
type Said = (&'static str, Option<u8>, &'static str);

const HELLO: &str = "a reply with a version climon2 offered, the plugin's own name, and every role and end its metadata file states";

const ORDER: &str = "nothing before the reply to `hello`, and no state, show, ask or ready before the answer to `start`";
const MESSAGES: &str =
    "one JSON-RPC message on each line of stdout, ended by a single line feed, and nothing else";
const STOP: &str = "an exit within 5 seconds";
const NONE_LEFT: &str = "nothing the plugin started still running when it has exited";

/// In the order of [`Check`].
const SAID: [Said; 29] = [
    (
        "files",
        None,
        "files that pass the check before every start, and a role in the metadata file",
    ),
    (
        "option tables",
        None,
        "a description and either a default or an example in each [options.<key>] table",
    ),
    (
        "options file",
        None,
        "an options file climon2 can hand over, or none",
    ),
    (
        "run by hand",
        Some(23),
        "one line, and an exit, when run without `serve`",
    ),
    ("`hello`, web role", Some(3), HELLO),
    ("`hello`, hub end", Some(3), HELLO),
    ("`hello`, relay end", Some(3), HELLO),
    (
        "unknown versions",
        Some(3),
        "the error unsupported-version when `hello` offers only versions it cannot know",
    ),
    ("order", Some(2), ORDER),
    ("messages", Some(1), MESSAGES),
    (
        "unknown fields",
        Some(5),
        "the usual reply to a `hello` with fields it does not know",
    ),
    (
        "unknown request",
        Some(5),
        "the error -32601 with the code unsupported",
    ),
    (
        "unknown notification",
        Some(5),
        "no reaction, and an answer to the request that follows",
    ),
    (
        "unknown option",
        Some(15),
        "the error bad-options, with a message that names the option",
    ),
    ("time to answer `hello`", None, "a reply within 10 seconds"),
    (
        "time to answer `start`",
        None,
        "an answer within 10 seconds",
    ),
    ("`stop`", Some(21), STOP),
    (
        "closed stdin",
        Some(20),
        "an exit within 5 seconds of stdin closing without a `stop`",
    ),
    ("processes", Some(21), NONE_LEFT),
    (
        "`start` with your options",
        None,
        "an answer that accepts them",
    ),
    ("order", Some(2), ORDER),
    ("messages", Some(1), MESSAGES),
    (
        "states",
        None,
        "one of the five states in each `state`, and with `failed` a code of the contract",
    ),
    (
        "addresses",
        None,
        "at most 4 addresses with `up`, each in the form its role has",
    ),
    (
        "prompts",
        None,
        "the fields of the contract in each `show` and `ask`, in their form",
    ),
    (
        "`resolve`",
        None,
        "an answer within 30 seconds, and only addresses climon2 can dial",
    ),
    (
        "keeps running",
        None,
        "a plugin that runs until it is stopped",
    ),
    ("`stop`", Some(21), STOP),
    ("processes", Some(21), NONE_LEFT),
];

/// The times the lines above name are the host's.
const _: () = {
    assert!(HELLO_WITHIN.as_secs() == 10);
    assert!(START_WITHIN.as_secs() == 10);
    assert!(STOP_WITHIN.as_secs() == 5);
    assert!(RESOLVE_WITHIN.as_secs() == 30);
    assert!(MOST_ADDRESSES == 4);
};

/// The checks that hold the plugin to a time.
const TIMED: [Check; 5] = [
    Check::HelloTime,
    Check::StartTime,
    Check::Stop,
    Check::ClosedInput,
    Check::LiveStop,
];

/// The checks of every live run, and why one that nothing came of was not
/// made.
const LIVE: [(Check, &str); 8] = [
    (Check::LiveStart, "the plugin did not come that far"),
    (Check::LiveOrder, "the plugin did not come that far"),
    (Check::LiveMessages, "the plugin did not come that far"),
    (Check::States, "it sent none"),
    (Check::Prompts, "none was shown"),
    (Check::KeepsRunning, "it ended for another reason"),
    (Check::LiveStop, "it was not left to stop by itself"),
    (Check::LiveLeftRunning, "it did not exit by itself"),
];

/// The checks made of every plugin, whatever its roles.
const ALWAYS: [Check; 16] = [
    Check::Files,
    Check::OptionTables,
    Check::OptionsFile,
    Check::ByHand,
    Check::OtherVersions,
    Check::Order,
    Check::Messages,
    Check::NewFields,
    Check::NewRequest,
    Check::NewNotification,
    Check::UnknownOption,
    Check::HelloTime,
    Check::StartTime,
    Check::Stop,
    Check::ClosedInput,
    Check::LeftRunning,
];

impl Check {
    /// The check of `hello` for `role`.
    pub(super) fn hello(role: Role) -> Self {
        match role {
            Role::Web => Self::HelloWeb,
            Role::Hub => Self::HelloHub,
            Role::Relay => Self::HelloRelay,
        }
    }

    /// Whether it is a check of `hello` as climon2 sends it.
    pub(super) fn is_hello(self) -> bool {
        (Self::HelloWeb..=Self::HelloRelay).contains(&self)
    }

    /// The name of its line.
    pub fn name(self) -> &'static str {
        SAID[self as usize].0
    }
}

/// What came of one check.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Verdict {
    Passed,
    /// What was seen in place of what was expected.
    Failed(String),
    /// Why it was not made.
    Skipped(&'static str),
}

const NOT_REACHED: Verdict = Verdict::Skipped("not made, since another check failed");
const NOT_TIMED: Verdict = Verdict::Skipped("the time is not checked with --no-deadlines");
const NOT_LISTED: Verdict = Verdict::Skipped("the processes could not be listed");

/// The verdict on each check of one plugin.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Findings {
    timed: bool,
    found: BTreeMap<Check, Verdict>,
}

impl Findings {
    /// Nothing checked yet. The checks of a time are never made unless
    /// `timed`.
    pub(super) fn new(timed: bool) -> Self {
        let found = ALWAYS.map(|check| (check, NOT_REACHED));
        Self {
            timed,
            found: found.into(),
        }
    }

    /// Nothing seen yet of a live run as `role`, which is asked about an
    /// address if `resolves`.
    pub(super) fn live(role: Role, resolves: bool, timed: bool) -> Self {
        let mut found: BTreeMap<_, _> = LIVE
            .map(|(check, why)| (check, Verdict::Skipped(why)))
            .into();
        if role != Role::Hub {
            found.insert(Check::Addresses, Verdict::Skipped("it gave none"));
        }
        if resolves {
            found.insert(Check::Resolved, Verdict::Skipped("it gave no address"));
        }
        Self { timed, found }
    }

    /// The plugin declares `role`, so its `hello` is to be checked.
    pub(super) fn declares(&mut self, role: Role) {
        self.found.insert(Check::hello(role), NOT_REACHED);
    }

    /// `check` was made and held. One that failed before stays failed.
    pub(super) fn passed(&mut self, check: Check) {
        if self.has_failed(check) {
            return;
        }
        let unchecked = !self.timed && TIMED.contains(&check);
        let verdict = if unchecked {
            NOT_TIMED
        } else {
            Verdict::Passed
        };
        self.found.insert(check, verdict);
    }

    /// `check` did not hold: `seen` is what was there instead. The first
    /// failure of a check is the one kept.
    pub(super) fn failed(&mut self, check: Check, seen: impl Into<String>) {
        if !self.has_failed(check) {
            self.found.insert(check, Verdict::Failed(seen.into()));
        }
    }

    /// `check` held, or did not for what was seen.
    pub(super) fn settle(&mut self, check: Check, judged: Result<(), String>) {
        match judged {
            Ok(()) => self.passed(check),
            Err(seen) => self.failed(check, seen),
        }
    }

    /// How the plugin went once its standard input was closed, which `stop`
    /// is of, and what it left behind, which `left` is of. One that crashed
    /// or was killed before that shows nothing of it.
    pub(super) fn ended(&mut self, stop: Check, left: Check, seen: &Seen) {
        if seen.closing {
            let late = || still_running(STOP_WITHIN);
            self.settle(stop, seen.exited.then_some(()).ok_or_else(late));
        }
        if let Some(behind) = &seen.left {
            self.left_running(left, behind);
        }
    }

    /// The plugin exited by itself and left so many processes behind, which
    /// `check` is of.
    pub(super) fn left_running(&mut self, check: Check, left: &io::Result<usize>) {
        match left {
            Ok(0) => self.passed(check),
            Ok(left) => self.failed(check, format!("{left} still running")),
            Err(_) if self.has_failed(check) => {}
            Err(_) => {
                self.found.insert(check, NOT_LISTED);
            }
        }
    }

    pub(super) fn has_passed(&self, check: Check) -> bool {
        self.found.get(&check) == Some(&Verdict::Passed)
    }

    /// Whether `check` was made, whatever came of it.
    pub(super) fn was_made(&self, check: Check) -> bool {
        self.has_passed(check) || self.has_failed(check)
    }

    fn has_failed(&self, check: Check) -> bool {
        matches!(self.found.get(&check), Some(Verdict::Failed(_)))
    }

    /// Whether any check failed.
    pub fn any_failed(&self) -> bool {
        self.found.keys().any(|check| self.has_failed(*check))
    }

    /// The line of each check, without the end of the report.
    pub(super) fn lines(&self) -> String {
        self.verdicts()
            .map(|(check, verdict)| line(check, verdict))
            .collect()
    }

    /// Every check of this plugin with its verdict, in the order of the
    /// report.
    pub fn verdicts(&self) -> impl Iterator<Item = (Check, &Verdict)> {
        self.found.iter().map(|(check, verdict)| (*check, verdict))
    }
}

/// The end of the report: every rule for authors that no check is of.
pub(super) const UNTESTED: &str = "\nNot tested: rules 4, 6 to 14, 16 to 19, 22 and 24 to 34 for authors. Only the \
plugin's author can tell whether it keeps them:\n\
https://github.com/jackgeek/climon2/blob/main/docs/for-humans/protocol/transport-plugin/rules.md\n";

impl fmt::Display for Findings {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}{UNTESTED}", self.lines())
    }
}

fn line(check: Check, verdict: &Verdict) -> String {
    let (name, rule, expected) = SAID[check as usize];
    let rule = rule.map(|rule| format!(" (rule {rule})"));
    let rule = rule.unwrap_or_default();
    match verdict {
        Verdict::Passed => format!("ok       {name}{rule}\n"),
        Verdict::Failed(seen) => {
            format!("FAILED   {name}{rule}: expected {expected}; seen: {seen}\n")
        }
        Verdict::Skipped(why) => format!("skipped  {name}{rule}: {why}\n"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn processes_that_cannot_be_listed_are_not_said_to_be_gone() {
        let mut findings = Findings::new(true);
        findings.left_running(
            Check::LeftRunning,
            &Err(io::ErrorKind::PermissionDenied.into()),
        );
        let line = "\nskipped  processes (rule 21): the processes could not be listed\n";
        assert!(findings.to_string().contains(line), "{findings}");
        assert!(!findings.any_failed());
    }

    /// Each run of the plugin lists its processes anew.
    #[test]
    fn processes_left_running_stay_a_failure_when_a_later_run_cannot_list_them() {
        let mut findings = Findings::new(true);
        findings.left_running(Check::LeftRunning, &Ok(1));
        findings.left_running(
            Check::LeftRunning,
            &Err(io::ErrorKind::PermissionDenied.into()),
        );
        assert!(findings.any_failed(), "{findings}");
    }
}
