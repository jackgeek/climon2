//! The tips a start of the monitor may share in a toast (#2082;
//! docs/for-humans/behaviour/monitor/toasts.md, "Tips"): what each says,
//! when it applies, and which one a start shows. Pure: the counts, the keys,
//! the environment and the random number are all given to it.
use climon2_monitor::command::{Command, ConsumerCommand, LibraryCommand};
use std::{
    ffi::OsString,
    hash::{BuildHasher, Hasher, RandomState},
    time::Duration,
};

/// How often each tip shows, at most.
pub(crate) const SHOWINGS: u16 = 2;
/// How long a tip stays once its text is on the screen, whatever
/// `tui.animation_ms.toast_hold` says: it is longer to read than an event.
pub(crate) const HOLD: Duration = Duration::from_secs(8);

/// One tip.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Tip {
    AttentionJump,
    NameAndColour,
    SnapshotMode,
    MachineLinks,
    VsCodeTitle,
}

/// How often each tip has shown, in the order [`Tip`] declares them.
pub(crate) type Showings = [u16; TIPS.len()];

/// What a tip is about, which decides when it applies.
#[derive(Clone, Copy)]
enum About {
    /// A command's first key, `Press <key> to` and this: only while key
    /// hints are on and the command has a key.
    Key(Command, &'static str),
    /// Something that is there whatever the settings say.
    Always(&'static str),
    /// VS Code's terminal: only there.
    VsCode(&'static str),
}

/// Every tip, in the order [`Tip`] declares them, with the field that
/// counts it in the preferences file.
const TIPS: [(Tip, &str, About); 5] = [
    (
        Tip::AttentionJump,
        "tip_attention_jump_shown",
        About::Key(
            Command::Library(LibraryCommand::Jump),
            "jump to a session that needs attention",
        ),
    ),
    (
        Tip::NameAndColour,
        "tip_name_and_colour_shown",
        About::Key(
            Command::Consumer(ConsumerCommand::Annotations),
            "name and colour a session",
        ),
    ),
    (
        Tip::SnapshotMode,
        "tip_snapshot_mode_shown",
        About::Always(
            "Toggle snapshot mode, in the command palette, freezes the screen to copy text from it",
        ),
    ),
    (
        Tip::MachineLinks,
        "tip_machine_links_shown",
        About::Key(
            Command::Consumer(ConsumerCommand::Links),
            "link another machine and see its sessions here",
        ),
    ),
    (
        Tip::VsCodeTitle,
        "tip_vscode_title_shown",
        About::VsCode(
            "VS Code: add ${sequence} to terminal.integrated.tabs.title to see on the tab how many sessions need attention",
        ),
    ),
];

impl Tip {
    /// Every tip, in the order it is declared.
    pub(crate) fn all() -> impl Iterator<Item = Self> {
        TIPS.iter().map(|(tip, ..)| *tip)
    }

    /// The field of the preferences file that counts this tip.
    pub(crate) fn field(self) -> &'static str {
        TIPS[self as usize].1
    }

    /// The tip the field `name` counts, if it counts one.
    pub(crate) fn counted_by(name: &str) -> Option<Self> {
        let found = TIPS.iter().find(|(_, field, _)| *field == name);
        found.map(|(tip, ..)| *tip)
    }
}

/// What a start of the monitor takes in from outside for its tip.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Start {
    /// Whether the host is VS Code's terminal ([`in_vscode`]).
    pub(crate) vscode: bool,
    /// The random number that chooses among the tips there are.
    pub(crate) random: u64,
}

impl Start {
    /// A start on a host that is VS Code's or not, with a new random number,
    /// unless tips are off.
    pub(crate) fn drawn(on: bool, vscode: bool) -> Option<Self> {
        let random = || RandomState::new().build_hasher().finish();
        on.then(|| Self {
            vscode,
            random: random(),
        })
    }
}

/// Whether the `variable`s of the monitor's environment say that its host
/// is VS Code's terminal, which names itself in `TERM_PROGRAM`. Inside a
/// multiplexer or a climon2 session (`nested`) it is not, whatever was
/// inherited: another terminal may show those by now.
pub(crate) fn in_vscode(variable: impl Fn(&str) -> Option<OsString>, nested: bool) -> bool {
    let multiplexed = ["TMUX", "STY", "ZELLIJ"].map(&variable);
    let named = variable("TERM_PROGRAM").is_some_and(|program| program == "vscode");
    named && !nested && multiplexed.iter().all(Option::is_none)
}

/// The tip this start shows and what it says: one, by its random number,
/// of those that apply and have shown fewer than [`SHOWINGS`] times. `key`
/// spells a command's first key, if it has one and key hints are on.
pub(crate) fn choose(
    start: Start,
    shown: Showings,
    key: impl Fn(Command) -> Option<String>,
) -> Option<(Tip, String)> {
    let left = TIPS
        .iter()
        .filter(|(tip, ..)| shown[*tip as usize] < SHOWINGS);
    let said = left.filter_map(|(tip, _, about)| Some((*tip, says(*about, start.vscode, &key)?)));
    let mut said: Vec<_> = said.collect();
    let at = start.random.checked_rem(said.len() as u64)?;
    Some(said.swap_remove(at as usize))
}

/// What a tip about `about` says, if it applies.
fn says(about: About, vscode: bool, key: impl Fn(Command) -> Option<String>) -> Option<String> {
    match about {
        About::Key(command, what) => key(command).map(|key| format!("Press {key} to {what}")),
        About::Always(text) => Some(text.to_owned()),
        About::VsCode(text) => vscode.then(|| text.to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const JUMP: &str = "Press K to jump to a session that needs attention";
    const NAME: &str = "Press K to name and colour a session";
    const SNAPSHOT: &str =
        "Toggle snapshot mode, in the command palette, freezes the screen to copy text from it";
    const LINKS: &str = "Press K to link another machine and see its sessions here";
    const VSCODE: &str = "VS Code: add ${sequence} to terminal.integrated.tabs.title to see on the tab how many sessions need attention";

    fn keyed(_: Command) -> Option<String> {
        Some("K".to_owned())
    }

    /// What each random number from 0 to 9 chooses.
    fn chosen(
        vscode: bool,
        shown: Showings,
        key: impl Fn(Command) -> Option<String>,
    ) -> Vec<String> {
        let say = |random| choose(Start { vscode, random }, shown, &key);
        (0..10).filter_map(say).map(|(_, said)| said).collect()
    }

    /// TST-09 (pure supplement): the random number decides evenly among the
    /// tips that apply, VS Code's only there.
    #[test]
    fn tst_09_the_random_number_chooses_among_the_tips_that_apply() {
        let here = [JUMP, NAME, SNAPSHOT, LINKS];
        let ten = |tips: &[&str]| -> Vec<String> {
            let tips = tips.iter().cycle().take(10);
            tips.map(|tip| (*tip).to_owned()).collect()
        };
        assert_eq!(chosen(false, [0; 5], keyed), ten(&here));
        let there = [JUMP, NAME, SNAPSHOT, LINKS, VSCODE];
        assert_eq!(chosen(true, [0; 5], keyed), ten(&there));
    }

    /// TST-09 (pure supplement): a tip shown twice, or more by a file's
    /// count, is left out, and with none left there is none.
    #[test]
    fn tst_09_a_tip_shown_twice_is_never_chosen() {
        assert_eq!(chosen(true, [2, 1, 3, 2, 65535], keyed), [NAME; 10]);
        assert_eq!(chosen(true, [2; 5], keyed), [""; 0]);
        assert_eq!(chosen(false, [2, 2, 2, 2, 0], keyed), [""; 0]);
    }

    /// TST-09 (pure supplement): a tip about a key is left out where its
    /// command has none to show; each names its own command's.
    #[test]
    fn tst_09_a_tip_names_its_commands_key_or_is_left_out() {
        assert_eq!(chosen(false, [0; 5], |_| None), [SNAPSHOT; 10]);
        for (command, tip) in [
            (Command::Library(LibraryCommand::Jump), JUMP),
            (Command::Consumer(ConsumerCommand::Annotations), NAME),
            (Command::Consumer(ConsumerCommand::Links), LINKS),
        ] {
            let only = |asked| (asked == command).then(|| "K".to_owned());
            assert_eq!(chosen(false, [0, 0, 2, 0, 0], only), [tip; 10]);
        }
    }

    /// TST-10 (pure supplement): each tip is counted by a field of its own.
    #[test]
    fn tst_10_each_tip_has_its_own_field() {
        for (at, (tip, field, _)) in TIPS.into_iter().enumerate() {
            assert_eq!((tip as usize, tip.field()), (at, field));
            assert_eq!(Tip::counted_by(field), Some(tip));
        }
        assert_eq!(Tip::counted_by("small_width"), None);
    }

    /// TST-09 (pure supplement): with tips off a start has none to draw;
    /// otherwise each draws a number of its own.
    #[test]
    fn tst_09_each_start_draws_a_number_unless_tips_are_off() {
        assert!(Start::drawn(false, true).is_none());
        let drawn = [true, false, false].map(|vscode| Start::drawn(true, vscode).unwrap());
        assert_eq!(drawn.map(|start| start.vscode), [true, false, false]);
        let numbers = drawn.map(|start| start.random);
        assert!(numbers.iter().any(|number| *number != numbers[0]));
    }

    /// TST-09 (pure supplement): VS Code's terminal is known by
    /// `TERM_PROGRAM` alone, and a multiplexer inside it is not VS Code's.
    #[test]
    fn tst_09_vscode_is_known_by_its_name_outside_a_multiplexer() {
        let within = |set: &[(&str, &str)], nested| {
            let variable = |name: &str| {
                let found = set.iter().find(|(each, _)| *each == name);
                found.map(|(_, value)| value.into())
            };
            in_vscode(variable, nested)
        };
        let said = |set: &[(&str, &str)]| within(set, false);
        let vscode = ("TERM_PROGRAM", "vscode");
        assert!(said(&[vscode]));
        assert!(!within(&[vscode], true), "in a session");
        assert!(!said(&[]));
        assert!(!said(&[("TERM_PROGRAM", "tmux")]));
        for multiplexer in ["TMUX", "STY", "ZELLIJ"] {
            assert!(!said(&[vscode, (multiplexer, "0")]), "{multiplexer}");
        }
    }
}
