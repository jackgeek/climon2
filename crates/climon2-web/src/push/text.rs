//! What a notification says (resolution #927, items 8 to 10 and 28;
//! #1130, item 2): a title and a body as plain text, where to go when it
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
use serde_json::json;

/// The most characters of a title.
pub(crate) const TITLE_MOST: usize = 100;
/// The title of a notification that names no session.
const NAMELESS: &str = "climon2";
/// The format's own number, which says that a payload is declarative.
const DECLARATIVE: u64 = 8030;

/// What a session did that the user is told of.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Kind {
    Attention,
    Succeeded,
    Failed,
}

impl Kind {
    /// The body under a session's label: its status.
    fn status(self) -> &'static str {
        match self {
            Self::Attention => "Needs attention",
            Self::Succeeded => "Succeeded",
            Self::Failed => "Failed",
        }
    }

    /// The fixed words for a browser that hides session names.
    fn fixed(self) -> &'static str {
        match self {
            Self::Attention => "A session needs attention",
            Self::Succeeded => "A session succeeded",
            Self::Failed => "A session failed",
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
pub(crate) fn payload(kind: Kind, label: &str, hidden: bool, navigate: &str, tag: &str) -> String {
    let (title, body) = if hidden {
        (NAMELESS.to_owned(), kind.fixed())
    } else {
        (title(label), kind.status())
    };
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
