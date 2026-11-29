//! The prefix actions (spec #73, "Global actions"): the keys that complete
//! them after the configured prefix, and how the key introduction lists them.

/// What a key completes after the prefix.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Action {
    Exit,
    /// Jumps to the session that needs attention (#114).
    Jump,
    /// Opens the selector.
    SessionList,
    /// Opens the links dialog (#512).
    Links,
    /// Sends the active session's held copy to the host's clipboard (#476).
    Copy,
    KeyIntroduction,
}

/// A prefix action: the key that completes it after the prefix, and how the
/// key introduction describes it.
#[derive(Clone, Copy)]
pub(crate) struct Binding {
    pub(crate) key: u8,
    pub(crate) action: Action,
    pub(crate) label: &'static str,
}

/// Prefix+x, which the empty state's key hint also names.
pub(crate) const EXIT: Binding = Binding {
    key: b'x',
    action: Action::Exit,
    label: "Exit the monitor",
};

/// Every prefix action, in the order the key introduction lists them
/// (selector document, "Key introduction and help"; owner decision on #114:
/// help lists prefix+j too; the links dialog resolution of #474, item 1:
/// help lists prefix+l; #476: and prefix+c).
pub(crate) const BINDINGS: [Binding; 6] = [
    EXIT,
    Binding {
        key: b's',
        action: Action::SessionList,
        label: "Open the session list",
    },
    Binding {
        key: b'j',
        action: Action::Jump,
        label: "Jump to the session that needs attention",
    },
    Binding {
        key: b'l',
        action: Action::Links,
        label: "Open the links dialog",
    },
    Binding {
        key: b'c',
        action: Action::Copy,
        label: "Send the session's last copy to your clipboard",
    },
    Binding {
        key: b'?',
        action: Action::KeyIntroduction,
        label: "Show this dialog",
    },
];

/// The action `byte` completes after a prefix, if any: only lowercase s,
/// x, j, l, c and ?.
pub(crate) fn action(byte: u8) -> Option<Action> {
    BINDINGS
        .iter()
        .find(|binding| binding.key == byte)
        .map(|binding| binding.action)
}
