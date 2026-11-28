//! The relay's forget box (RT12; #507): the forget key opens it over the
//! screen, listing the remembered hub monitors with their name, key
//! fingerprint, pairing date and when each last linked. Choosing one asks
//! "are you sure", and says that forgetting closes its link now and that
//! it needs a new PIN to pair again. The dashboard shapes it into a box
//! over its panes (#510).
use climon2_core::pairing::HubMonitor;
use climon2_link::{PublicKey, display_name};

/// What a key does in the box.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum BoxKey {
    Up,
    Down,
    /// Enter: choose the highlighted hub monitor.
    Choose,
    /// `y`: forget the chosen hub monitor.
    Yes,
    /// Escape or `n`: back out one step.
    Cancel,
}

/// The box key one read of the terminal's input is, if it is one: an
/// arrow key's whole escape sequence, a lone Escape, or a letter.
pub(crate) fn key(input: &[u8]) -> Option<BoxKey> {
    match input {
        b"\x1b" => Some(BoxKey::Cancel),
        [0x1b, b'[' | b'O', arrow] => arrow_key(*arrow),
        [letter] => letter_key(*letter),
        _ => None,
    }
}

/// The box key an arrow key's last byte names.
fn arrow_key(arrow: u8) -> Option<BoxKey> {
    match arrow {
        b'A' => Some(BoxKey::Up),
        b'B' => Some(BoxKey::Down),
        _ => None,
    }
}

/// The box key a single typed byte is.
fn letter_key(letter: u8) -> Option<BoxKey> {
    const LETTERS: [(u8, BoxKey); 6] = [
        (b'k', BoxKey::Up),
        (b'j', BoxKey::Down),
        (b'\r', BoxKey::Choose),
        (b'\n', BoxKey::Choose),
        (b'y', BoxKey::Yes),
        (b'n', BoxKey::Cancel),
    ];
    let found = LETTERS.iter().find(|(each, _)| *each == letter);
    found.map(|(_, key)| *key)
}

/// The forget box: the hub monitors remembered when it opened, the one
/// highlighted, and whether its user is asked to confirm.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Forget {
    hubs: Vec<HubMonitor>,
    highlighted: usize,
    confirming: bool,
}

/// What a key in the box leads to.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Outcome {
    /// The box stays open, as this.
    Open(Forget),
    /// The box closes, having forgotten nobody.
    Closed,
    /// The box closes: the hub monitor with this key is to be forgotten.
    Forgotten(PublicKey),
}

/// What the screen shows of the box: rows above the list, the list, which
/// of its rows is highlighted, and the key bar.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Shown {
    pub(crate) header: Vec<String>,
    pub(crate) entries: Vec<String>,
    pub(crate) highlighted: Option<usize>,
    pub(crate) keys: &'static str,
}

impl Forget {
    /// The box, opened on `hubs`, the first highlighted.
    pub(crate) fn open(hubs: Vec<HubMonitor>) -> Self {
        Self {
            hubs,
            highlighted: 0,
            confirming: false,
        }
    }

    /// What `key` does: in the list, the arrows move the highlight, Enter
    /// chooses and Escape closes; once chosen, `y` forgets and `n` or
    /// Escape goes back to the list.
    pub(crate) fn press(self, key: BoxKey) -> Outcome {
        match (self.confirming, key) {
            (false, BoxKey::Cancel) => Outcome::Closed,
            (true, BoxKey::Cancel) => Outcome::Open(Self {
                confirming: false,
                ..self
            }),
            (true, BoxKey::Yes) => Outcome::Forgotten(key_of(&self.hubs[self.highlighted])),
            (false, key) => Outcome::Open(self.listed(key)),
            (true, _) => Outcome::Open(self),
        }
    }

    /// The list after `key`, which is neither Escape nor `n`.
    fn listed(self, key: BoxKey) -> Self {
        let last = self.hubs.len().saturating_sub(1);
        match key {
            BoxKey::Up => Self {
                highlighted: self.highlighted.saturating_sub(1),
                ..self
            },
            BoxKey::Down => Self {
                highlighted: (self.highlighted + 1).min(last),
                ..self
            },
            BoxKey::Choose => Self {
                confirming: !self.hubs.is_empty(),
                ..self
            },
            _ => self,
        }
    }

    /// What the screen shows of the box.
    pub(crate) fn shown(&self) -> Shown {
        if self.confirming {
            return self.question();
        }
        if self.hubs.is_empty() {
            return Shown {
                header: vec![" No hub monitor is remembered".into()],
                entries: Vec::new(),
                highlighted: None,
                keys: " Esc Close",
            };
        }
        Shown {
            header: vec![" Forget which hub monitor?".into()],
            entries: self.hubs.iter().map(entry).collect(),
            highlighted: Some(self.highlighted),
            keys: " Up/Down Highlight  Enter Choose  Esc Close",
        }
    }

    /// "Are you sure", for the chosen hub monitor.
    fn question(&self) -> Shown {
        let chosen = &self.hubs[self.highlighted];
        let name = display_name(&chosen.name);
        let print = key_of(chosen).fingerprint();
        Shown {
            header: vec![
                format!(" Forget {name} {print}?"),
                " Its link closes now, and it needs a new PIN to pair again.".into(),
            ],
            entries: Vec::new(),
            highlighted: None,
            keys: " y Forget  n Cancel",
        }
    }
}

/// The key a hub monitor is remembered by.
fn key_of(hub: &HubMonitor) -> PublicKey {
    PublicKey::from_bytes(*hub.public_key.as_bytes())
}

/// A hub monitor's row in the list: its name, fingerprint, pairing date
/// and when it last linked.
fn entry(hub: &HubMonitor) -> String {
    let linked = hub.last_linked_at.map_or_else(
        || "never linked".into(),
        |at| format!("last linked {}", date(at)),
    );
    format!(
        " {}  {}  paired {}  {linked}",
        display_name(&hub.name),
        key_of(hub).fingerprint(),
        date(hub.paired_at)
    )
}

/// `at`, in seconds since the Unix epoch, as its date in UTC.
fn date(at: u64) -> String {
    let at = i64::try_from(at).unwrap_or(i64::MAX);
    time::OffsetDateTime::from_unix_timestamp(at)
        .map_or_else(|_| "?".into(), |moment| moment.date().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use climon2_core::pairing::PublicKey as Stored;

    /// 2026-11-28 12:00:00 UTC.
    const NOON: u64 = 1_795_867_200;

    fn hub(byte: u8, name: &str, last_linked_at: Option<u64>) -> HubMonitor {
        HubMonitor {
            public_key: Stored::new([byte; 32]),
            name: name.to_owned(),
            paired_at: NOON,
            last_linked_at,
        }
    }

    fn print(byte: u8) -> String {
        PublicKey::from_bytes([byte; 32]).fingerprint()
    }

    fn two() -> Forget {
        Forget::open(vec![
            hub(1, "laptop", Some(NOON + 86_400)),
            hub(2, "desk\x1btop", None),
        ])
    }

    fn open(outcome: Outcome) -> Forget {
        let Outcome::Open(forget) = outcome else {
            panic!("the box stays open: {outcome:?}");
        };
        forget
    }

    #[test]
    fn arrows_enter_escape_and_letters_are_box_keys() {
        for (input, key) in [
            (&b"\x1b[A"[..], BoxKey::Up),
            (b"\x1bOA", BoxKey::Up),
            (b"k", BoxKey::Up),
            (b"\x1b[B", BoxKey::Down),
            (b"\x1bOB", BoxKey::Down),
            (b"j", BoxKey::Down),
            (b"\r", BoxKey::Choose),
            (b"\n", BoxKey::Choose),
            (b"y", BoxKey::Yes),
            (b"\x1b", BoxKey::Cancel),
            (b"n", BoxKey::Cancel),
        ] {
            assert_eq!(super::key(input), Some(key), "{input:?}");
        }
    }

    #[test]
    fn other_input_is_no_box_key() {
        for input in [
            &b""[..],
            b"Y",
            b"f",
            b"s",
            b"p",
            b"\x1b[C",
            b"\x1b[D",
            b"\x1bx",
            b"\x1b[",
        ] {
            assert_eq!(super::key(input), None, "{input:?}");
        }
    }

    /// RT12: the box lists each remembered hub monitor with its name, its
    /// key fingerprint, its pairing date and when it last linked, the first
    /// highlighted; names carry no control characters.
    #[test]
    fn the_box_lists_each_hub_monitor_and_highlights_the_first() {
        assert_eq!(
            two().shown(),
            Shown {
                header: vec![" Forget which hub monitor?".into()],
                entries: vec![
                    format!(
                        " laptop  {}  paired 2026-11-28  last linked 2026-11-29",
                        print(1)
                    ),
                    format!(" desktop  {}  paired 2026-11-28  never linked", print(2)),
                ],
                highlighted: Some(0),
                keys: " Up/Down Highlight  Enter Choose  Esc Close",
            }
        );
    }

    #[test]
    fn with_nobody_remembered_the_box_says_so() {
        let empty = Forget::open(Vec::new());
        assert_eq!(
            empty.shown(),
            Shown {
                header: vec![" No hub monitor is remembered".into()],
                entries: Vec::new(),
                highlighted: None,
                keys: " Esc Close",
            }
        );
        let empty = open(empty.press(BoxKey::Choose));
        assert_eq!(empty.press(BoxKey::Cancel), Outcome::Closed);
    }

    #[test]
    fn the_highlight_moves_within_the_list() {
        let forget = open(two().press(BoxKey::Up));
        assert_eq!(forget.shown().highlighted, Some(0));
        let forget = open(forget.press(BoxKey::Down));
        assert_eq!(forget.shown().highlighted, Some(1));
        let forget = open(forget.press(BoxKey::Down));
        assert_eq!(forget.shown().highlighted, Some(1));
        let forget = open(forget.press(BoxKey::Yes));
        assert_eq!(forget.shown().highlighted, Some(1), "nothing is chosen");
        let forget = open(forget.press(BoxKey::Up));
        assert_eq!(forget.shown().highlighted, Some(0));
    }

    /// RT12: choosing asks "are you sure" and says what forgetting does;
    /// only `y` forgets, and `n` or Escape goes back to the list.
    #[test]
    fn choosing_asks_before_forgetting() {
        let chosen = open(open(two().press(BoxKey::Down)).press(BoxKey::Choose));
        assert_eq!(
            chosen.shown(),
            Shown {
                header: vec![
                    format!(" Forget desktop {}?", print(2)),
                    " Its link closes now, and it needs a new PIN to pair again.".into(),
                ],
                entries: Vec::new(),
                highlighted: None,
                keys: " y Forget  n Cancel",
            }
        );
        for key in [BoxKey::Up, BoxKey::Down, BoxKey::Choose] {
            assert_eq!(chosen.clone().press(key), Outcome::Open(chosen.clone()));
        }
        let back = open(chosen.clone().press(BoxKey::Cancel));
        assert_eq!(back.shown().highlighted, Some(1), "back to the list");
        assert_eq!(
            chosen.press(BoxKey::Yes),
            Outcome::Forgotten(PublicKey::from_bytes([2; 32]))
        );
    }

    /// A moment no calendar reaches is shown as unknown.
    #[test]
    fn a_date_past_every_calendar_is_unknown() {
        assert_eq!(date(NOON), "2026-11-28");
        assert_eq!(date(u64::MAX), "?");
        assert_eq!(date(1 << 40), "?");
    }

    #[test]
    fn escape_closes_the_list() {
        assert_eq!(two().press(BoxKey::Cancel), Outcome::Closed);
    }
}
