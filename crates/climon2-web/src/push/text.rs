//! What a notification says (resolution #927, items 8 to 10, 12, 13 and
//! 28; #1130, item 2): a title and a body as plain text, where to go when it
//! is tapped, and a key that asks the device to replace the session's
//! older notification. It is one payload in the declarative format of
//! Web Push, which a browser shows as it is.
//!
//! The title is the session's label, which the session chooses, so it is
//! cleaned and cut here before it reaches a lock screen: control
//! characters and the characters that change the direction of text are
//! removed, and at most [`TITLE_MOST`] characters are kept. A browser
//! that asked for names to be hidden gets fixed words instead, and
//! nothing of the session.
use crate::browsers::DaysLeft;
use serde_json::json;

/// The most characters of a title.
pub(crate) const TITLE_MOST: usize = 100;
/// The title of a notification that names no session.
const NAMELESS: &str = "climon2";
/// What the test notification says.
const TEST: &str = "Notifications are on";
/// What the notification says that stands for every event there was no room
/// for (resolution #1134, item 33).
const MORE: &str = "More events occurred. Open climon2";
/// What the other browsers are told when a browser was paired (resolution
/// #927, item 12). It names nobody.
const PAIRED: &str = "A browser was paired";
/// The format's own number, which says that a payload is declarative.
const DECLARATIVE: u64 = 8030;

/// What a session did that the user is told of.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Kind {
    Attention,
    Succeeded,
    Failed,
    /// Nothing: a browser turned notifications on, and is shown that they
    /// arrive (resolution #927, item 14).
    Test,
    /// Nothing of one session: more happened in a minute than one browser is
    /// told of (resolution #1134, item 33).
    More,
    /// Nothing of a session: a browser was paired, and the others are told
    /// (resolution #927, item 12).
    Paired,
    /// Nothing of a session: the pairing of the browser that is told ends
    /// unless it is used, and this is left of it (resolution #927, item 13;
    /// #2285).
    Expiry(DaysLeft),
}

/// What a browser is told whose pairing ends without use, when `left` is
/// left of it.
fn ends(left: DaysLeft) -> &'static str {
    match left {
        DaysLeft::ThreeDays => "This browser's pairing ends in 3 days. Open climon2 to keep it",
        DaysLeft::TwoDays => "This browser's pairing ends in 2 days. Open climon2 to keep it",
        DaysLeft::OneDay => "This browser's pairing ends in 1 day. Open climon2 to keep it",
        DaysLeft::Hours => {
            "This browser's pairing ends in less than a day. Open climon2 to keep it"
        }
    }
}

impl Kind {
    /// The body under a session's label: its status.
    fn status(self) -> &'static str {
        match self {
            Self::Attention => "Needs attention",
            Self::Succeeded => "Succeeded",
            Self::Failed => "Failed",
            _ => self.of_no_session(),
        }
    }

    /// The fixed words for a browser that hides session names.
    fn fixed(self) -> &'static str {
        match self {
            Self::Attention => "A session needs attention",
            Self::Succeeded => "A session succeeded",
            Self::Failed => "A session failed",
            _ => self.of_no_session(),
        }
    }

    /// What one that is about no session says to every browser.
    fn of_no_session(self) -> &'static str {
        match self {
            Self::More => MORE,
            Self::Paired => PAIRED,
            Self::Expiry(left) => ends(left),
            _ => TEST,
        }
    }

    /// Whether it is about no session.
    fn is_of_no_session(self) -> bool {
        match self {
            Self::Attention | Self::Succeeded | Self::Failed => false,
            Self::Test | Self::More | Self::Paired | Self::Expiry(_) => true,
        }
    }

    /// The kind a record of a send names (resolution #1132, item 11).
    pub(crate) fn word(self) -> &'static str {
        match self {
            Self::Attention => "attention",
            Self::Succeeded | Self::Failed => "outcome",
            Self::Test => "test",
            other => other.apart(),
        }
    }

    /// The kind a record names for one that is about no one session and
    /// is no test.
    fn apart(self) -> &'static str {
        match self {
            Self::Paired => "pairing",
            Self::Expiry(_) => "expiry",
            _ => "more",
        }
    }
}

/// Whether `character` changes the direction text is drawn in: the marks,
/// embeddings, overrides and isolates of the Unicode bidirectional
/// algorithm.
fn directs(character: char) -> bool {
    matches!(
        character,
        '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
    )
}

/// `label` as a title: without control and direction-changing characters,
/// and cut to [`TITLE_MOST`] characters, the last of them `…` when
/// something was cut.
fn title(label: &str) -> String {
    let mut kept = label
        .chars()
        .filter(|character| !character.is_control() && !directs(*character));
    let title: String = kept.by_ref().take(TITLE_MOST).collect();
    if kept.next().is_none() {
        return title;
    }
    let mut cut: String = title.chars().take(TITLE_MOST - 1).collect();
    cut.push('…');
    cut
}

/// The payload of the notification that a session labelled `label` did
/// `kind`: JSON in the declarative format. A tap goes to `navigate`, and
/// `tag` asks the device to replace the older notification that has the
/// same one. With `hidden`, it holds fixed words and nothing of `label`.
/// The test notification, the one that says that more occurred, the one of
/// a pairing and the warning of a pairing's end are about no session, and
/// name none either way.
pub(crate) fn payload(kind: Kind, label: &str, hidden: bool, navigate: &str, tag: &str) -> String {
    let title = if hidden || kind.is_of_no_session() {
        NAMELESS.to_owned()
    } else {
        title(label)
    };
    let body = if hidden { kind.fixed() } else { kind.status() };
    let notification = json!({ "title": title, "body": body, "navigate": navigate, "tag": tag });
    json!({ "web_push": DECLARATIVE, "notification": notification }).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    const HERE: &str = "http://localhost:7280/#notification=41";

    fn read(payload: &str) -> Value {
        serde_json::from_str(payload).unwrap()
    }

    /// N8, N34, K2: one declarative payload, whose title is the label and
    /// whose body is the status, with the address a tap opens and the key
    /// that replaces the session's older one, and no other member.
    #[test]
    fn wpush_02_a_payload_says_the_label_and_the_status_in_the_declarative_format() {
        for (kind, status) in [
            (Kind::Attention, "Needs attention"),
            (Kind::Succeeded, "Succeeded"),
            (Kind::Failed, "Failed"),
        ] {
            let payload = read(&payload(kind, "web • npm run dev", false, HERE, "41"));
            let expected = json!({
                "web_push": 8030,
                "notification": {
                    "title": "web • npm run dev",
                    "body": status,
                    "navigate": HERE,
                    "tag": "41",
                },
            });
            assert_eq!(payload, expected);
        }
    }

    /// N10: a browser that hides names gets fixed words and nothing of
    /// the label.
    #[test]
    fn wpush_02_hidden_names_give_fixed_words() {
        for (kind, words) in [
            (Kind::Attention, "A session needs attention"),
            (Kind::Succeeded, "A session succeeded"),
            (Kind::Failed, "A session failed"),
        ] {
            let text = payload(kind, "secret-project", true, HERE, "41");
            assert!(!text.contains("secret"));
            let payload = read(&text);
            assert_eq!(payload["notification"]["title"], "climon2");
            assert_eq!(payload["notification"]["body"], words);
            assert_eq!(payload["notification"]["navigate"], HERE);
            assert_eq!(payload["notification"]["tag"], "41");
        }
    }

    /// N14: the test notification says that notifications are on, and
    /// nothing of any session, whether or not its browser hides names.
    #[test]
    fn wpush_01_the_test_notification_says_that_notifications_are_on() {
        for hidden in [false, true] {
            let payload = read(&payload(Kind::Test, "secret-project", hidden, HERE, "41"));
            let expected = json!({
                "web_push": 8030,
                "notification": {
                    "title": "climon2",
                    "body": "Notifications are on",
                    "navigate": HERE,
                    "tag": "41",
                },
            });
            assert_eq!(payload, expected);
        }
    }

    /// WPUSH-05 (M33): the one that says more occurred says that, and nothing
    /// of any session, whether or not its browser hides names.
    #[test]
    fn wpush_05_the_one_that_says_more_occurred_names_no_session() {
        for hidden in [false, true] {
            let payload = read(&payload(Kind::More, "secret-project", hidden, HERE, "0"));
            let expected = json!({
                "web_push": 8030,
                "notification": {
                    "title": "climon2",
                    "body": "More events occurred. Open climon2",
                    "navigate": HERE,
                    "tag": "0",
                },
            });
            assert_eq!(payload, expected);
        }
    }

    /// WPUSH-05, WPUSH-08 (N12, N13): the notification of a pairing and the
    /// warning of a pairing's end say their fixed words, and nothing of any
    /// session or browser, whether or not their browser hides names.
    #[test]
    fn wpush_08_a_pairing_and_the_end_of_one_are_said_in_fixed_words() {
        let said = [
            (Kind::Paired, "A browser was paired"),
            (
                Kind::Expiry(DaysLeft::ThreeDays),
                "This browser's pairing ends in 3 days. Open climon2 to keep it",
            ),
            (
                Kind::Expiry(DaysLeft::TwoDays),
                "This browser's pairing ends in 2 days. Open climon2 to keep it",
            ),
            (
                Kind::Expiry(DaysLeft::OneDay),
                "This browser's pairing ends in 1 day. Open climon2 to keep it",
            ),
            (
                Kind::Expiry(DaysLeft::Hours),
                "This browser's pairing ends in less than a day. Open climon2 to keep it",
            ),
        ];
        for (kind, body) in said {
            for hidden in [false, true] {
                let payload = read(&payload(kind, "secret-project", hidden, HERE, "41"));
                let expected = json!({
                    "web_push": 8030,
                    "notification": {
                        "title": "climon2",
                        "body": body,
                        "navigate": HERE,
                        "tag": "41",
                    },
                });
                assert_eq!(payload, expected);
            }
        }
    }

    /// D11: a record of a send names the kind: attention, an outcome,
    /// that more occurred, or the test.
    #[test]
    fn wlog_07_each_kind_has_its_word_in_a_record() {
        let words = [
            (Kind::Attention, "attention"),
            (Kind::Succeeded, "outcome"),
            (Kind::Failed, "outcome"),
            (Kind::More, "more"),
            (Kind::Test, "test"),
            (Kind::Paired, "pairing"),
            (Kind::Expiry(DaysLeft::Hours), "expiry"),
        ];
        for (kind, word) in words {
            assert_eq!(kind.word(), word);
        }
    }

    fn titled(label: &str) -> String {
        let payload = read(&payload(Kind::Failed, label, false, HERE, "41"));
        payload["notification"]["title"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    /// N9: control characters and every character that changes the
    /// direction of text are removed, and other text is kept as it is.
    #[test]
    fn wpush_02_control_and_direction_characters_are_removed() {
        assert_eq!(
            titled("a\u{0}b\tc\nd\re\u{1b}[2Jf\u{7f}g\u{85}h\u{9f}i"),
            "abcde[2Jfghi"
        );
        let directing = [
            '\u{061c}', '\u{200e}', '\u{200f}', '\u{202a}', '\u{202b}', '\u{202c}', '\u{202d}',
            '\u{202e}', '\u{2066}', '\u{2067}', '\u{2068}', '\u{2069}',
        ];
        for character in directing {
            assert_eq!(titled(&format!("a{character}b")), "ab", "{character:?}");
        }
        // Their neighbours are ordinary characters.
        for kept in [
            '\u{061b}', '\u{061d}', '\u{200d}', '\u{2010}', '\u{2029}', '\u{202f}', '\u{2065}',
            '\u{206a}', ' ', '\u{a0}',
        ] {
            assert_eq!(
                titled(&format!("a{kept}b")),
                format!("a{kept}b"),
                "{kept:?}"
            );
        }
        assert_eq!(
            titled("été • 日本語 \"q\" \\ <b>"),
            "été • 日本語 \"q\" \\ <b>"
        );
        assert_eq!(titled(""), "");
    }

    /// N9: a title has at most 100 characters, counted after cleaning. A
    /// longer one keeps its first 99 and ends with `…`.
    #[test]
    fn wpush_02_a_long_label_is_cut_at_100_characters() {
        let exact = "é".repeat(100);
        assert_eq!(titled(&exact), exact);
        let long = "é".repeat(101);
        assert_eq!(titled(&long), format!("{}…", "é".repeat(99)));
        // Removed characters do not count.
        let cleaned = format!("\u{202e}{}\u{1b}", "x".repeat(100));
        assert_eq!(titled(&cleaned), "x".repeat(100));
        let trailing = format!("{}\u{1b}y", "x".repeat(100));
        assert_eq!(titled(&trailing), format!("{}…", "x".repeat(99)));
    }
}
