//! The closed state value each row, the selected session and the links
//! dialog's STATE column carry beside their label (#848; the redesign's
//! "Status as data" seam, #618): one of `ST-01` to `ST-21` of
//! docs/for-humans/behaviour/session-status.md. The library decides the
//! state and keeps the label's text; a consumer's theme maps the state to
//! a colour and style, and never parses a label.

/// A state a label shows, by its ID in the state table.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum SessionState {
    /// ST-01, `Needs attention`.
    NeedsAttention,
    /// ST-02, `Acknowledged`.
    Acknowledged,
    /// ST-03, `Running`.
    Running,
    /// ST-04, `Idle`.
    Idle,
    /// ST-05, `Failed (exit <code>)`, or `Failed (0x<NTSTATUS>)` for an
    /// exit code with its high bit set (#658).
    FailedExit,
    /// ST-06, `Failed (signal <number>)`.
    FailedSignal,
    /// ST-07, `Succeeded`.
    Succeeded,
    /// ST-08, `Starting`.
    Starting,
    /// ST-09, `Awaiting resources`.
    AwaitingResources,
    /// ST-10, `Unavailable`.
    Unavailable,
    /// ST-11, `Disconnected`: the session's own connection was lost.
    Disconnected,
    /// ST-12, `Link lost`.
    LinkLost,
    /// ST-13, `On hold`.
    OnHold,
    /// ST-14, `Upgrade`.
    Upgrade,
    /// ST-15, `Disconnected`: its relay is not dialled. Same text as
    /// ST-11, another state.
    LinkDisconnected,
    /// ST-16, `Dialling`.
    Dialling,
    /// ST-17, `Terminating`.
    Terminating,
    /// ST-18, `Removing`.
    Removing,
    /// ST-19, `Relay full`.
    RelayFull,
    /// ST-20, `Pair again`: only a relay in the links dialog shows it.
    PairAgain,
    /// ST-21, `No transport`: only a relay's own state shows it.
    NoTransport,
}

impl SessionState {
    /// Every state, in ID order.
    pub const ALL: [Self; 21] = [
        Self::NeedsAttention,
        Self::Acknowledged,
        Self::Running,
        Self::Idle,
        Self::FailedExit,
        Self::FailedSignal,
        Self::Succeeded,
        Self::Starting,
        Self::AwaitingResources,
        Self::Unavailable,
        Self::Disconnected,
        Self::LinkLost,
        Self::OnHold,
        Self::Upgrade,
        Self::LinkDisconnected,
        Self::Dialling,
        Self::Terminating,
        Self::Removing,
        Self::RelayFull,
        Self::PairAgain,
        Self::NoTransport,
    ];

    /// Its ID in the state table: `ST-01` to `ST-21`.
    pub fn id(self) -> String {
        let number = Self::ALL.iter().position(|state| *state == self);
        format!("ST-{:02}", number.expect("every state is listed") + 1)
    }

    /// The text of its label: for the two failed states, the text before
    /// the exact code or signal number.
    pub(crate) fn text(self) -> &'static str {
        TEXTS[self as usize]
    }

    /// Its status letter, which stands for the label where a session shows
    /// as one block, such as the collapsed sessions drawer
    /// (docs/for-humans/behaviour/monitor/sessions-drawer.md, "The
    /// collapsed drawer"). None for `Pair again` and `No transport`, which
    /// no session's row shows.
    pub fn letter(self) -> Option<char> {
        LETTERS[self as usize]
    }
}

/// Each state's letter, in the order of their IDs. States a reader need not
/// tell apart in a block share one: both `Failed`, both `Disconnected`, and
/// `Link lost` with `Dialling`.
const LETTERS: [Option<char>; 21] = [
    Some('N'),
    Some('A'),
    Some('R'),
    Some('I'),
    Some('F'),
    Some('F'),
    Some('S'),
    Some('B'),
    Some('W'),
    Some('U'),
    Some('D'),
    Some('L'),
    Some('H'),
    Some('G'),
    Some('D'),
    Some('L'),
    Some('T'),
    Some('X'),
    Some('Q'),
    None,
    None,
];

/// Each state's label, or its prefix for the failed states, in the order
/// of their IDs.
const TEXTS: [&str; 21] = [
    "Needs attention",
    "Acknowledged",
    "Running",
    "Idle",
    "Failed (exit ",
    "Failed (signal ",
    "Succeeded",
    "Starting",
    "Awaiting resources",
    "Unavailable",
    "Disconnected",
    "Link lost",
    "On hold",
    "Upgrade",
    "Disconnected",
    "Dialling",
    "Terminating",
    "Removing",
    "Relay full",
    "Pair again",
    "No transport",
];

/// Whether `label` is a label the state table gives `state`, written from
/// the table rather than from [`SessionState::text`], so a test that reads
/// rows checks each label against its state.
#[cfg(test)]
pub(crate) fn labels(state: SessionState, label: &str) -> bool {
    let numbered = |start: &str| {
        let number = label
            .strip_prefix(start)
            .and_then(|rest| rest.strip_suffix(')'));
        number.is_some_and(|number| number.parse::<u32>().is_ok())
    };
    match state {
        SessionState::FailedExit => numbered("Failed (exit ") || ntstatus(label),
        SessionState::FailedSignal => numbered("Failed (signal "),
        _ => TABLE.contains(&(state, label)),
    }
}

/// Whether `label` is an NTSTATUS exit's: `Failed (0x<code>)`, the code
/// eight upper-case hexadecimal digits with its high bit set (#658).
#[cfg(test)]
fn ntstatus(label: &str) -> bool {
    let digits = label
        .strip_prefix("Failed (0x")
        .and_then(|rest| rest.strip_suffix(')'))
        .filter(|digits| digits.len() == 8 && !digits.chars().any(|c| c.is_ascii_lowercase()));
    digits
        .is_some_and(|digits| u32::from_str_radix(digits, 16).is_ok_and(|code| code >= 0x8000_0000))
}

/// Each state's label in the state table, but the failed ones.
#[cfg(test)]
const TABLE: [(SessionState, &str); 19] = [
    (SessionState::NeedsAttention, "Needs attention"),
    (SessionState::Acknowledged, "Acknowledged"),
    (SessionState::Running, "Running"),
    (SessionState::Idle, "Idle"),
    (SessionState::Succeeded, "Succeeded"),
    (SessionState::Starting, "Starting"),
    (SessionState::AwaitingResources, "Awaiting resources"),
    (SessionState::Unavailable, "Unavailable"),
    (SessionState::Disconnected, "Disconnected"),
    (SessionState::LinkLost, "Link lost"),
    (SessionState::OnHold, "On hold"),
    (SessionState::Upgrade, "Upgrade"),
    (SessionState::LinkDisconnected, "Disconnected"),
    (SessionState::Dialling, "Dialling"),
    (SessionState::Terminating, "Terminating"),
    (SessionState::Removing, "Removing"),
    (SessionState::RelayFull, "Relay full"),
    (SessionState::PairAgain, "Pair again"),
    (SessionState::NoTransport, "No transport"),
];

#[cfg(test)]
mod tests {
    use super::{SessionState, labels};

    /// Every state's own text is a label the table gives it.
    #[test]
    fn each_states_text_is_its_label() {
        for state in SessionState::ALL {
            let text = state.text();
            let label = match state {
                SessionState::FailedExit | SessionState::FailedSignal => format!("{text}2)"),
                _ => text.to_owned(),
            };
            assert!(labels(state, &label), "{state:?} {label:?}");
        }
        assert!(!labels(SessionState::Running, "Idle"));
        assert!(!labels(SessionState::FailedExit, "Failed (exit x)"));
        assert!(labels(SessionState::FailedExit, "Failed (0xC000013A)"));
        assert!(!labels(SessionState::FailedExit, "Failed (0xc000013a)"));
        assert!(!labels(SessionState::FailedExit, "Failed (0x7FFFFFFF)"));
        assert!(!labels(SessionState::FailedExit, "Failed (0xC00013A)"));
        assert!(!labels(SessionState::FailedSignal, "Failed (0xC000013A)"));
        assert!(!labels(SessionState::FailedExit, "Failed (signal 9)"));
        assert!(!labels(SessionState::FailedSignal, "Failed (signal 9"));
    }

    /// DRW-12 (Library, #1478): every state has the letter the collapsed
    /// drawer's table gives its status; `Pair again` and `No transport`
    /// have none.
    #[test]
    fn drw_12_each_state_has_its_statuss_letter() {
        use SessionState as S;
        let table = [
            (S::NeedsAttention, 'N'),
            (S::Running, 'R'),
            (S::Idle, 'I'),
            (S::Succeeded, 'S'),
            (S::FailedExit, 'F'),
            (S::FailedSignal, 'F'),
            (S::Acknowledged, 'A'),
            (S::Starting, 'B'),
            (S::LinkLost, 'L'),
            (S::Dialling, 'L'),
            (S::Disconnected, 'D'),
            (S::LinkDisconnected, 'D'),
            (S::Terminating, 'T'),
            (S::Removing, 'X'),
            (S::AwaitingResources, 'W'),
            (S::OnHold, 'H'),
            (S::Unavailable, 'U'),
            (S::RelayFull, 'Q'),
            (S::Upgrade, 'G'),
        ];
        for state in S::ALL {
            let listed = table.iter().find(|(each, _)| *each == state);
            assert_eq!(
                state.letter(),
                listed.map(|(_, letter)| *letter),
                "{state:?}"
            );
        }
        assert_eq!(S::PairAgain.letter(), None);
        assert_eq!(S::NoTransport.letter(), None);
    }

    /// Every state has its own ID, in table order.
    #[test]
    fn each_state_has_its_id() {
        let ids: Vec<_> = SessionState::ALL.iter().map(|state| state.id()).collect();
        let wanted: Vec<_> = (1..=21).map(|number| format!("ST-{number:02}")).collect();
        assert_eq!(ids, wanted);
        assert_eq!(SessionState::NoTransport.id(), "ST-21");
    }
}
