//! Whether a secret a scenario typed shows in what a terminal received.
//!
//! A PIN field must not echo its PIN. A scenario checks that by looking for
//! the PIN in every byte its terminal received, and a failure names which
//! form of it was found and shows the text around it, so that a run can be
//! judged afterwards. The PIN's last four digits are looked for only where
//! they stand alone: four digits come up by chance in what a monitor draws,
//! in the year of a date, a port, or a group of a key fingerprint.

/// The 40 characters each side of byte `at` of `text`, control characters
/// shown as escapes, for a failure to show where a secret was found.
fn around(text: &str, at: usize) -> String {
    let floor = |mut index: usize| {
        while !text.is_char_boundary(index) {
            index -= 1;
        }
        index
    };
    let from = floor(at.saturating_sub(40));
    let to = floor((at + 40).min(text.len()));
    text[from..to].escape_debug().to_string()
}

/// `text` with every terminal control sequence replaced by a space, so that
/// what was written before and after one does not read as one word.
fn plain(text: &str) -> String {
    let mut plain = String::new();
    let mut rest = text.chars().peekable();
    while let Some(next) = rest.next() {
        if next != '\x1b' {
            plain.push(next);
            continue;
        }
        match rest.next() {
            // A control sequence ends at its final byte, 0x40 to 0x7e.
            Some('[') => while rest.next().is_some_and(|byte| !('@'..='~').contains(&byte)) {},
            // An operating system command ends at BEL, or at ESC and a
            // backslash.
            Some(']') => {
                while let Some(byte) = rest.next() {
                    if byte == '\x07' || (byte == '\x1b' && rest.next_if_eq(&'\\').is_some()) {
                        break;
                    }
                }
            }
            _ => {}
        }
        plain.push(' ');
    }
    plain
}

/// Where `digits` stands alone in what the terminal received: not as part
/// of a longer word of letters, digits, `:`, `.` or `-`. Four digits come
/// up by chance inside a date, a port or a key fingerprint, and those are
/// no echo of a PIN; a PIN field that echoed them would show them alone.
/// The text around the first such place.
pub fn alone(received: &str, digits: &str) -> Option<String> {
    let plain = plain(received);
    let worded = |side: Option<char>| {
        side.is_some_and(|side| side.is_alphanumeric() || ":.-".contains(side))
    };
    plain.match_indices(digits).find_map(|(at, _)| {
        let before = plain[..at].chars().next_back();
        let after = plain[at + digits.len()..].chars().next();
        (!worded(before) && !worded(after)).then(|| around(&plain, at))
    })
}

/// Which form of a PIN shows in `received`, what a terminal received, with
/// the text around it: the PIN `shown` as its box shows it, its `digits`
/// run together, or its last four digits standing alone ([`alone`]). None
/// when none does.
pub fn pin(received: &str, shown: &str, digits: &str) -> Option<String> {
    let anywhere = [(shown, "the PIN as shown"), (digits, "its 8 digits")];
    let found = anywhere.into_iter().find_map(|(secret, what)| {
        let at = received.find(secret)?;
        Some((what, around(received, at)))
    });
    let last = &digits[digits.len().saturating_sub(4)..];
    let found = found.or_else(|| Some(("the PIN's last four digits", alone(received, last)?)));
    found.map(|(what, around)| format!("{what} reached the terminal: {around}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Four digits inside a date, a port or a fingerprint are not a PIN shown;
    /// alone they are, whatever control sequences stand around them.
    #[test]
    fn four_digits_count_as_shown_only_where_they_stand_alone() {
        for chance in [
            "last linked 2026-12-02",
            "127.0.0.1:52026",
            "7134:2026:0797",
            "\x1b[38;5;2026m",
            "\x1b]0;title 12026\x07",
        ] {
            assert_eq!(alone(chance, "2026"), None, "{chance:?}");
        }
        for shown in ["PIN  2026 ", "\x1b[1m2026\x1b[0m", "1234 2026", "2026"] {
            assert!(alone(shown, "2026").is_some(), "{shown:?}");
        }
        assert_eq!(around("ab\x1b[1mcd", 2), "ab\\u{1b}[1mcd");
    }

    /// The PIN as shown and its 8 digits count anywhere; the failure says
    /// which was found and shows what stands around it.
    #[test]
    fn a_pin_shown_is_named_with_what_stands_around_it() {
        let (pin, digits) = ("1234 5678", "12345678");
        assert_eq!(
            super::pin("paired 2026-12-02 port 15678", pin, digits),
            None
        );
        let whole = super::pin("PIN 1234 5678 ok", pin, digits).unwrap();
        assert_eq!(
            whole,
            "the PIN as shown reached the terminal: PIN 1234 5678 ok"
        );
        let run = super::pin("x12345678x", pin, digits).unwrap();
        assert_eq!(run, "its 8 digits reached the terminal: x12345678x");
        let half = super::pin("PIN  5678 ", pin, digits).unwrap();
        assert_eq!(
            half,
            "the PIN's last four digits reached the terminal: PIN  5678 "
        );
    }
}
