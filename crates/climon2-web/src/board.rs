//! What every web view is told of the monitor: the thread that owns the
//! monitor library ([`crate::library`]) puts the newest here, and the loop
//! that serves the browsers ([`crate::serve`]) reads it once a turn. Only
//! the newest is kept, and each side holds the lock for no longer than it
//! takes to swap a pointer, so neither a browser nor their number slows
//! the library's thread.
use crate::{showing::Exchange, socket::MESSAGE_MOST};
use serde_json::{Value, json};
use std::sync::{
    Arc, Mutex, PoisonError,
    atomic::{AtomicBool, Ordering},
};

/// The most bytes a title, a command or an error takes in a message, as
/// JSON. The rest of a row is far smaller, so a row always fits a message.
pub(crate) const TEXT_MOST: usize = 24_000;

/// One row of `sessions`, ready to be sent. It is made once and shared by
/// every web view.
#[derive(Debug, Eq, PartialEq)]
pub(crate) struct Row {
    /// The session reference it is listed by.
    pub(crate) session: String,
    /// The row as JSON.
    pub(crate) json: String,
}

/// The monitor at one moment, as web views are told of it.
#[derive(Debug, Default)]
pub(crate) struct Shown {
    /// The whole `monitor` message.
    pub(crate) monitor: String,
    /// The rows in the monitor's order.
    pub(crate) rows: Vec<Arc<Row>>,
    /// The whole `relays` message: empty where nothing is said of relays.
    pub(crate) relays: String,
}

impl Shown {
    /// The monitor that connects to `starting` (total, ready) sessions
    /// while it starts, whose last look for sessions failed with
    /// `discovery_error`, if it did, that counts `attention` connected
    /// sessions needing attention and that lists `rows`.
    pub(crate) fn new(
        starting: Option<(usize, usize)>,
        discovery_error: Option<&str>,
        attention: usize,
        rows: Vec<Arc<Row>>,
    ) -> Self {
        let starting = starting.map(|(total, ready)| json!({ "total": total, "ready": ready }));
        let monitor = json!({
            "type": "monitor",
            "starting": starting,
            "discovery_error": discovery_error.map(fitted),
            "attention": attention,
        });
        Self {
            monitor: monitor.to_string(),
            rows,
            relays: String::new(),
        }
    }

    /// It, with `relays` as the `relays` message.
    pub(crate) fn linked(self, relays: String) -> Self {
        Self { relays, ..self }
    }
}

/// The bytes `text` takes as JSON, without its quotes.
fn json_bytes(text: &str) -> usize {
    Value::from(text).to_string().len() - 2
}

/// The most bytes that the reason why a Delete failed takes in a row, as
/// JSON.
pub(crate) const REASON_MOST: usize = 1_000;

/// `text`, cut between characters and ended with `…` when it takes more
/// than [`TEXT_MOST`] bytes as JSON.
pub(crate) fn fitted(text: &str) -> String {
    within(text, TEXT_MOST)
}

/// `text`, cut between characters and ended with `…` when it takes more
/// than `most` bytes as JSON.
pub(crate) fn within(text: &str, most: usize) -> String {
    if json_bytes(text) <= most {
        return text.to_owned();
    }
    let mut left = most - '…'.len_utf8();
    let fits = |character: &char| {
        let rest = left.checked_sub(json_bytes(character.encode_utf8(&mut [u8::default(); 4])));
        left = rest.unwrap_or_default();
        rest.is_some()
    };
    let cut: String = text.chars().take_while(fits).collect();
    cut + "…"
}

/// Whether `character` changes the direction text is drawn in: the marks,
/// embeddings, overrides and isolates of the Unicode bidirectional
/// algorithm.
pub(crate) fn directs(character: char) -> bool {
    matches!(
        character,
        '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
    )
}

/// `text` without the characters that change the direction of writing:
/// for a text that the web monitor writes into a sentence of its own. A
/// page keeps a text that stands alone to itself, and cannot do so for a
/// part of one (WTERM-03).
pub(crate) fn undirected(text: &str) -> String {
    text.chars()
        .filter(|character| !directs(*character))
        .collect()
}

/// Where the newest [`Shown`] is, and where each web view and the
/// library's thread leave each other what that web view shows.
#[derive(Clone, Debug, Default)]
pub(crate) struct Board {
    newest: Arc<Mutex<Arc<Shown>>>,
    left: Arc<AtomicBool>,
    lines: Exchange,
}

impl Board {
    /// `shown` is the newest from now on.
    pub(crate) fn put(&self, shown: Shown) {
        let shown = Arc::new(shown);
        *self.newest.lock().unwrap_or_else(PoisonError::into_inner) = shown;
    }

    /// The newest that was put.
    pub(crate) fn newest(&self) -> Arc<Shown> {
        let newest = self.newest.lock().unwrap_or_else(PoisonError::into_inner);
        Arc::clone(&newest)
    }

    /// Where the web views ask for their sessions, which every clone of
    /// the board shares.
    pub(crate) fn lines(&self) -> &Exchange {
        &self.lines
    }

    /// Nothing newer comes: the library's thread has ended.
    pub(crate) fn leave(&self) {
        self.left.store(true, Ordering::Release);
    }

    /// Whether nothing newer comes.
    pub(crate) fn is_left(&self) -> bool {
        self.left.load(Ordering::Acquire)
    }
}

/// A row with every field but a title and a command at its largest leaves
/// room for both, and for what is around the rows in a message.
const _: () = assert!(2 * TEXT_MOST + ROW_REST <= MESSAGE_MOST);
/// More than the rest of a row takes: a note of 4,096 bytes and a name of
/// 256, each byte at most two as JSON, and under 4 KiB for the reference,
/// the short texts, the numbers and the names of the fields.
const ROW_REST: usize = 2 * (4096 + 256) + 4096;

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A row of the session `session` that says `says` and nothing more.
    pub(crate) fn row(session: &str, says: &str) -> Arc<Row> {
        Arc::new(Row {
            session: session.to_owned(),
            json: json!({ "session": session, "name": says }).to_string(),
        })
    }

    /// A monitor that lists `rows`, with `attention` needing attention.
    pub(crate) fn shown(attention: usize, rows: &[Arc<Row>]) -> Arc<Shown> {
        Arc::new(Shown::new(None, None, attention, rows.to_vec()))
    }

    /// Whoever reads the board gets the newest that was put there, by any
    /// of its clones, and what it already took stays as it was.
    #[test]
    fn the_board_gives_the_newest() {
        let board = Board::default();
        let put = board.clone();
        assert!(board.newest().rows.is_empty());
        put.put(Shown::new(None, None, 1, vec![row("a", "A")]));
        let first = board.newest();
        assert!(Arc::ptr_eq(&first, &board.newest()));
        put.put(Shown::new(None, None, 2, vec![]));
        assert_eq!(first.rows, [row("a", "A")]);
        assert!(board.newest().rows.is_empty());
        assert!(!board.is_left());
        put.leave();
        assert!(board.is_left());
        // What a web view asks on one clone is heard on the other.
        let _line = board.lines().line(crate::showing::tests::VIEWED);
        assert_eq!(put.lines().asked().len(), 1);
    }

    /// `monitor` says how far the start is, what went wrong and how many
    /// sessions need attention, as a count.
    #[test]
    fn the_monitor_message_says_the_start_the_error_and_the_count() {
        let message = |shown: Shown| serde_json::from_str::<Value>(&shown.monitor).unwrap();
        assert_eq!(
            message(Shown::new(Some((3, 1)), None, 0, vec![])),
            json!({
                "type": "monitor", "starting": { "total": 3, "ready": 1 },
                "discovery_error": null, "attention": 0,
            })
        );
        assert_eq!(
            message(Shown::new(None, Some("no \"list\""), 12, vec![])),
            json!({
                "type": "monitor", "starting": null,
                "discovery_error": "no \"list\"", "attention": 12,
            })
        );
    }

    /// A text of 24,000 bytes as JSON is kept whole, and one byte more is
    /// cut and says so, between characters, whatever its characters take:
    /// one byte, two for a quote, three or four.
    #[test]
    fn a_text_is_cut_only_past_its_most_and_between_characters() {
        for (character, takes) in [("a", 1), ("\"", 2), ("界", 3), ("😀", 4)] {
            let whole = character.repeat(TEXT_MOST / takes);
            assert_eq!(fitted(&whole), whole);
            let cut = fitted(&format!("{whole}a"));
            let kept = cut.strip_suffix('…').expect("it says that it is cut");
            assert_eq!(kept, character.repeat((TEXT_MOST - 3) / takes));
            assert!(json_bytes(&cut) <= TEXT_MOST);
        }
        assert_eq!(fitted(""), "");
    }

    /// WTERM-03: every character that changes the direction of writing is
    /// taken out, and nothing else: not their neighbours, not a letter of
    /// a script that is written from the right, not markup.
    #[test]
    fn wterm_03_a_text_for_a_sentence_loses_what_changes_its_direction() {
        let directing = [
            '\u{061c}', '\u{200e}', '\u{200f}', '\u{202a}', '\u{202b}', '\u{202c}', '\u{202d}',
            '\u{202e}', '\u{2066}', '\u{2067}', '\u{2068}', '\u{2069}',
        ];
        for character in directing {
            assert!(directs(character), "{character:?}");
            assert_eq!(undirected(&format!("a{character}b{character}")), "ab");
        }
        let kept =
            "\u{061b}\u{061d}\u{200d}\u{2010}\u{2029}\u{202f}\u{2065}\u{206a} <b>שלום</b> عربى";
        assert_eq!(undirected(kept), kept);
        assert!(kept.chars().all(|character| !directs(character)));
        assert_eq!(undirected(""), "");
    }
}
