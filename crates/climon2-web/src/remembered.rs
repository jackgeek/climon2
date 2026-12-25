//! What a web monitor that restarts in place for an upgrade remembers for
//! the web monitor that takes its place (#1415; ADR 0019; resolution #915,
//! item 9; #238, item 13): the control period under which each session was
//! last shown, by the session's reference, and nothing else. It holds
//! nothing that a session showed, no name, no key and nothing of a browser.
//!
//! It crosses the restart as a memo (`climon2_platform::memo`), which is
//! in memory only. There it is one line a session: the session reference,
//! a space, the period in decimal, and a line feed. What is read back must
//! be exactly that, or none of it is used: a session that is not
//! remembered is taken back by nobody, and its user takes control.

/// The most bytes a session reference has: a relay's key in hexadecimal,
/// a slash and a session ID are fewer.
const REFERENCE_MOST: usize = 128;

/// The control periods remembered, each with its session's reference.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct Remembered(Vec<(String, u64)>);

impl Remembered {
    pub(crate) fn of(periods: Vec<(String, u64)>) -> Self {
        Self(periods)
    }

    /// Each session's reference, and its period.
    pub(crate) fn periods(self) -> Vec<(String, u64)> {
        self.0
    }

    /// It as a memo holds it: one part a session, in order.
    pub(crate) fn parts(&self) -> Vec<Vec<u8>> {
        let line = |(session, period): &(String, u64)| format!("{session} {period}\n");
        self.0.iter().map(line).map(String::into_bytes).collect()
    }

    /// What `memo` holds, if it is what [`Self::parts`] makes, in whole
    /// lines. An empty memo remembers nothing.
    pub(crate) fn read(memo: &[u8]) -> Option<Self> {
        let text = std::str::from_utf8(memo).ok()?;
        let lines = text.split_inclusive('\n');
        lines.map(period).collect::<Option<_>>().map(Self)
    }
}

/// The session reference and the period that `line` holds.
fn period(line: &str) -> Option<(String, u64)> {
    let (session, period) = line.strip_suffix('\n')?.split_once(' ')?;
    let period = period.parse().ok().filter(|_| written(session, period))?;
    Some((session.to_owned(), period))
}

/// Whether `session` and `period` are written as [`Remembered::parts`]
/// writes a session reference and a period.
fn written(session: &str, period: &str) -> bool {
    named(session) && period.bytes().all(|byte| byte.is_ascii_digit())
}

/// Whether `session` may be a session reference: printable, with no
/// space, and no longer than one is.
fn named(session: &str) -> bool {
    !session.is_empty()
        && session.len() <= REFERENCE_MOST
        && session.bytes().all(|byte| byte.is_ascii_graphic())
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOCAL: &str = "0d5c0000-0000-4000-8000-000000000001";

    fn remembered(periods: &[(&str, u64)]) -> Remembered {
        let owned = |(session, period): &(&str, u64)| ((*session).to_owned(), *period);
        Remembered::of(periods.iter().map(owned).collect())
    }

    /// Y9: a memo holds one line a session, the reference and the period
    /// and nothing else, and what is read back is what was remembered.
    #[test]
    fn a_period_is_one_line_of_its_sessions_reference_and_its_number() {
        let relayed = format!("{}/{LOCAL}", "ab".repeat(32));
        let periods = remembered(&[(LOCAL, 0), (&relayed, u64::MAX), ("a", 7)]);
        let parts = periods.parts();
        assert_eq!(
            parts,
            [
                format!("{LOCAL} 0\n"),
                format!("{relayed} 18446744073709551615\n"),
                "a 7\n".to_owned(),
            ]
            .map(String::into_bytes)
        );
        assert!(parts.iter().all(|part| part.len() <= 512), "a memo's part");
        assert_eq!(Remembered::read(&parts.concat()), Some(periods.clone()));
        let expected = [(LOCAL.to_owned(), 0), (relayed, u64::MAX), ("a".into(), 7)];
        assert_eq!(periods.periods(), expected);
    }

    /// Nothing remembered is an empty memo, and reads as nothing.
    #[test]
    fn nothing_remembered_is_an_empty_memo() {
        assert_eq!(Remembered::default().parts(), Vec::<Vec<u8>>::new());
        assert_eq!(Remembered::read(b""), Some(Remembered::default()));
    }

    /// A memo that is not whole lines of a reference and a period is not
    /// used at all, also where its first lines are.
    #[test]
    fn a_memo_that_is_anything_else_is_not_used() {
        let longest = "a".repeat(REFERENCE_MOST);
        let kept = format!("{longest} 4\n");
        assert_eq!(
            Remembered::read(kept.as_bytes()),
            Some(remembered(&[(&longest, 4)]))
        );
        let long = format!("a{longest} 4\n");
        for refused in [
            "a",
            "a 4",
            "a 4\na 5",
            "a  4\n",
            " 4\n",
            "a \n",
            "a x\n",
            "a +4\n",
            "a -4\n",
            "a 4 5\n",
            "a 4\n\n",
            "\n",
            "a\t4\n",
            "a\tb 4\n",
            "a\u{e9} 4\n",
            "a 18446744073709551616\n",
            "a 4\r\n",
            &long,
        ] {
            assert_eq!(Remembered::read(refused.as_bytes()), None, "{refused:?}");
        }
        assert_eq!(Remembered::read(b"a 4\n\xff 5\n"), None, "not text");
    }
}
