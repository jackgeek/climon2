//! What a page reports of its content security policy (web view protocol,
//! `policy_violation`; spec #1300, Records, D10): the browser refused the
//! page something, and the page says which rule and which origin.
//!
//! A report comes from a browser, so nothing of it is trusted. Of its two
//! texts only a rule's name and an origin are kept ([`Case`]), each
//! without control characters and cut. Anything else a report holds, a
//! path or what follows it among it, is never kept, so that no record has
//! an address with a secret in it or the text of a session.
//!
//! Reports never decide how much the log holds. A connection has a record
//! for each of its first [`CASES_MOST`] distinct cases ([`Seen`]), all
//! connections together have [`LISTED_MOST`] records a minute, and every
//! other report adds one to a number that leaves once a minute
//! ([`Violations`], and [`crate::records`]).
use crate::supplied::Supplied;

/// The most distinct cases that one connection has a record for.
pub(crate) const CASES_MOST: usize = 8;

/// The most records of a case that all connections have in one minute.
pub(crate) const LISTED_MOST: usize = 16;

/// What stands for a text that is neither a rule's name nor an origin.
const OTHER: &str = "other";

/// One case of a violation: the rule that was broken and where what the
/// browser refused would have come from, both as they are recorded.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Case {
    pub(crate) directive: Supplied,
    pub(crate) blocked: Supplied,
}

impl Case {
    /// The case that a report with `directive` and `blocked` is of. Each
    /// text is cleaned and cut first, and of what is left `directive`
    /// keeps a word and `blocked` a word or an origin: neither holds
    /// anything else that the page wrote.
    pub(crate) fn of(directive: &str, blocked: &str) -> Self {
        let (directive, blocked) = (Supplied::new(directive), Supplied::new(blocked));
        let named = Some(directive.text()).filter(|text| is_word(text));
        Self {
            directive: Supplied::new(named.unwrap_or(OTHER)),
            blocked: Supplied::new(origin(blocked.text()).unwrap_or(OTHER)),
        }
    }
}

/// Whether `text` is a word as a browser names a rule or a kind of
/// content: lower-case letters and hyphens, and at least one.
fn is_word(text: &str) -> bool {
    let lettered = |character: char| character.is_ascii_lowercase() || character == '-';
    !text.is_empty() && text.chars().all(lettered)
}

/// What `text` says of where something came from: `text` itself when it
/// is a word, and the scheme, host and port of an address. None when it
/// is neither.
fn origin(text: &str) -> Option<&str> {
    if is_word(text) {
        return Some(text);
    }
    let (scheme, rest) = text.split_once("://")?;
    let host = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let named = is_scheme(scheme) && is_host(&rest[..host]);
    named.then(|| &text[..scheme.len() + "://".len() + host])
}

/// Whether `text` is the scheme of an address.
fn is_scheme(text: &str) -> bool {
    let allowed = |character: char| is_plain(character) || character == '+';
    !text.is_empty() && text.chars().all(allowed)
}

/// Whether `text` is a host, with or without a port, and names no user.
fn is_host(text: &str) -> bool {
    let allowed =
        |character: char| is_plain(character) || [':', '[', ']', '_'].contains(&character);
    !text.is_empty() && text.chars().all(allowed)
}

/// Whether `character` is one that a scheme and a host both have.
fn is_plain(character: char) -> bool {
    character.is_ascii_lowercase() || character.is_ascii_digit() || ['.', '-'].contains(&character)
}

/// The cases that one connection has reported, [`CASES_MOST`] at most.
#[derive(Debug, Default)]
pub(crate) struct Seen(Vec<Case>);

impl Seen {
    /// Whether `case` is new to this connection, which remembers it from
    /// now on. A connection that remembers as many as it may takes none
    /// for new.
    fn is_new(&mut self, case: &Case) -> bool {
        let new = self.0.len() < CASES_MOST && !self.0.contains(case);
        if new {
            self.0.push(case.clone());
        }
        new
    }
}

/// What all connections reported since the last whole minute: how many
/// cases have a record, and how many reports have none.
#[derive(Debug, Default, Eq, PartialEq)]
pub(crate) struct Violations {
    listed: usize,
    counted: u64,
}

impl Violations {
    /// A connection that has `seen` its cases reported `case`. Gives the
    /// case when it is to have a record: it is new to the connection, and
    /// the minute has room for one more. Any other report is counted.
    pub(crate) fn reported(&mut self, seen: &mut Seen, case: Case) -> Option<Case> {
        if seen.is_new(&case) && self.listed < LISTED_MOST {
            self.listed += 1;
            return Some(case);
        }
        self.counted = self.counted.saturating_add(1);
        None
    }

    /// A minute is over: how many reports had no record in it, when there
    /// were any. The next minute has room for its records again.
    pub(crate) fn take(&mut self) -> Option<u64> {
        let counted = std::mem::take(self).counted;
        (counted != 0).then_some(counted)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A case as its record shows it.
    fn shown(directive: &str, blocked: &str) -> (String, String) {
        let case = Case::of(directive, blocked);
        (case.directive.to_string(), case.blocked.to_string())
    }

    fn blocked(text: &str) -> String {
        shown("img-src", text).1
    }

    fn directive(text: &str) -> String {
        shown(text, "inline").0
    }

    /// D10: a rule's name and an origin are kept as they came.
    #[test]
    fn wreq_17_a_rule_and_an_origin_are_kept() {
        assert_eq!(
            shown("script-src-elem", "https://other.example"),
            (
                "\"script-src-elem\"".to_owned(),
                "\"https://other.example\"".to_owned()
            )
        );
        for origin in [
            "http://localhost:7280",
            "wss://a-b.c_d.example:443",
            "https://[::1]:8443",
            "a+b.c-9://h",
            "inline",
            "trusted-types-sink",
            "-",
        ] {
            assert_eq!(blocked(origin), format!("\"{origin}\""));
        }
        for word in ["a", "z", "style-src-attr", "-"] {
            assert_eq!(directive(word), format!("\"{word}\""));
        }
    }

    /// D10, D9: of an address only its origin is kept: no path, and
    /// nothing that follows one.
    #[test]
    fn wreq_17_only_the_origin_of_an_address_is_kept() {
        for address in [
            "https://other.example/path/of/it",
            "https://other.example?query=1",
            "https://other.example#part",
            "https://other.example/",
            "https://other.example/?a#b://c",
        ] {
            assert_eq!(blocked(address), "\"https://other.example\"", "{address}");
        }
        assert_eq!(blocked("ws://h:1/a://b"), "\"ws://h:1\"");
    }

    /// D10: control characters are removed before a text is judged, and
    /// a text is cut to 64 bytes.
    #[test]
    fn wreq_17_a_text_is_cleaned_and_cut() {
        assert_eq!(
            shown("img\u{7}-src\r\n", "https://oth\u{1b}er.exa\0mple\t/pa\nth"),
            (
                "\"img-src\"".to_owned(),
                "\"https://other.example\"".to_owned()
            )
        );
        let long = format!("https://{}", "a".repeat(100));
        assert_eq!(blocked(&long), format!("\"https://{}\"", "a".repeat(56)));
        let long = "b".repeat(65);
        assert_eq!(directive(&long), format!("\"{}\"", "b".repeat(64)));
        // What is cut away is not judged.
        let long = format!("{}/é", "c".repeat(64));
        assert_eq!(blocked(&long), format!("\"{}\"", "c".repeat(64)));
    }

    /// What is neither a rule's name nor an origin leaves one fixed word,
    /// and nothing of itself.
    #[test]
    fn wreq_17_any_other_text_is_not_kept() {
        for text in [
            "", "Img-src", "img src", "img_src", "img-src2", "img-src;", "naïve", "{", "`",
        ] {
            assert_eq!(directive(text), "\"other\"", "{text}");
        }
        for text in [
            "",
            "two words",
            "Inline",
            "data:text/plain,secret",
            "://host",
            "https://",
            "https:///path",
            "https://user@other.example",
            "https://user:pass@other.example/",
            "https://other.example\\path",
            "https://Other.example",
            "Https://other.example",
            "ht tps://other.example",
            "ht_tps://other.example",
            "ht:tps://other.example",
            "https://oth er.example",
            "https://other.example:80 80",
            "https://ot+her.example",
            "https://other.exämple",
            "https://{",
            "https://`",
            "{://h",
            "`://h",
            "/://h",
            "::://h",
        ] {
            assert_eq!(blocked(text), "\"other\"", "{text}");
        }
    }

    fn case(number: usize) -> Case {
        Case::of("img-src", &format!("https://{number}.example"))
    }

    /// D10: a connection has a record for each distinct case, once, and
    /// every other report is counted.
    #[test]
    fn wreq_17_a_case_is_listed_once_for_a_connection_and_then_counted() {
        let (mut violations, mut seen) = (Violations::default(), Seen::default());
        assert_eq!(violations.take(), None);
        assert_eq!(violations.reported(&mut seen, case(1)), Some(case(1)));
        assert_eq!(violations.reported(&mut seen, case(1)), None);
        assert_eq!(violations.reported(&mut seen, case(2)), Some(case(2)));
        let other = Case::of("font-src", "https://1.example");
        assert_eq!(
            violations.reported(&mut seen, other.clone()),
            Some(other.clone())
        );
        assert_eq!(violations.reported(&mut seen, other), None);
        assert_eq!(violations.reported(&mut seen, case(1)), None);
        // Another connection has its own.
        let mut second = Seen::default();
        assert_eq!(violations.reported(&mut second, case(1)), Some(case(1)));
        assert_eq!(violations.take(), Some(3));
        assert_eq!(violations.take(), None);
        // What a connection reported once stays reported.
        assert_eq!(violations.reported(&mut seen, case(2)), None);
        assert_eq!(violations.take(), Some(1));
    }

    /// A connection has a record for 8 cases at most, whatever it reports.
    #[test]
    fn wreq_17_a_connection_has_8_records_at_most() {
        let (mut violations, mut seen) = (Violations::default(), Seen::default());
        for number in 0..8 {
            assert_eq!(
                violations.reported(&mut seen, case(number)),
                Some(case(number))
            );
        }
        assert_eq!(violations.reported(&mut seen, case(8)), None);
        assert_eq!(violations.reported(&mut seen, case(9)), None);
        assert_eq!(violations.reported(&mut seen, case(8)), None);
        assert_eq!(violations.take(), Some(3));
        // Not in a later minute either.
        assert_eq!(violations.reported(&mut seen, case(10)), None);
    }

    /// All connections together have 16 records in a minute, and the
    /// next minute has room again. A case that had no record for want of
    /// room is still one that its connection reported.
    #[test]
    fn wreq_17_a_minute_has_16_records_at_most() {
        let mut violations = Violations::default();
        let mut connections: Vec<Seen> = (0..3).map(|_| Seen::default()).collect();
        let reports = (0..17).map(|number| (number / 8, case(number)));
        let listed: Vec<bool> = reports
            .map(|(connection, case)| {
                let listed = violations.reported(&mut connections[connection], case);
                listed.is_some()
            })
            .collect();
        let expected: Vec<bool> = (0..17).map(|number| number < 16).collect();
        assert_eq!(listed, expected);
        assert_eq!(violations.take(), Some(1));
        assert_eq!(violations.reported(&mut connections[2], case(16)), None);
        assert_eq!(
            violations.reported(&mut connections[2], case(17)),
            Some(case(17))
        );
        assert_eq!(violations.take(), Some(1));
        assert_eq!(violations, Violations::default());
    }

    /// A number that is full stays full.
    #[test]
    fn a_full_number_stays_full() {
        let mut violations = Violations {
            listed: 0,
            counted: u64::MAX - 1,
        };
        let mut seen = Seen::default();
        violations.reported(&mut seen, case(1));
        for _ in 0..2 {
            violations.reported(&mut seen, case(1));
        }
        assert_eq!(violations.take(), Some(u64::MAX));
    }
}
