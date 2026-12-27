//! The box `i Sign in` opens on the dashboard (#2409; spec #2370, Prompts):
//! the one prompt the relay's transport plugin has waiting. What it shows
//! and takes is the host code's [`PromptBox`], which the monitor draws too;
//! here it gets the dashboard's room and the dashboard's keys.
//!
//! An answer is a secret, hidden or not. [`Opened`] has no debug print, and
//! [`Shown`], which the screen is drawn from, has none of a hidden answer
//! and prints nothing of any.
use crate::keys::{Key, Stroke};
use climon2_core::protocol::TerminalSize;
use climon2_plugin_host::{Prompt, PromptBox, PromptNumber, Replied, Room, Stroke as Touch};
use std::fmt;

/// The rows of the terminal the box cannot have: the status bar, the detail
/// row and the key bar, and its own borders.
const ROWS_TAKEN: u16 = 5;
/// The cells of a row it cannot have: its borders and a space inside each.
const CELLS_TAKEN: u16 = 4;

/// The box while it is open.
pub(crate) struct Opened(PromptBox);

/// What the screen draws of the box.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Shown {
    pub(crate) title: String,
    pub(crate) lines: Vec<String>,
}

/// A plugin's words and a plain answer are for the screen alone.
impl fmt::Debug for Shown {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "Shown({} lines)", self.lines.len())
    }
}

impl Opened {
    /// The dashboard has no way to copy an address.
    pub(crate) fn new(prompt: Prompt) -> Self {
        Self(PromptBox::new(prompt, false))
    }

    /// The box once `waiting` is the prompt its plugin has open.
    pub(crate) fn still(self, waiting: Option<PromptNumber>) -> Option<Self> {
        let open = self.0.still(|number| waiting == Some(number));
        open.map(Self)
    }

    /// Takes one `stroke` of the user's on a terminal of `size`. Gives
    /// their reply when it closes the box.
    pub(crate) fn take(&mut self, stroke: &Stroke, size: TerminalSize) -> Option<Replied> {
        let room = room(size);
        match stroke {
            Stroke::Typed(character) => {
                let text = character.encode_utf8(&mut [0; 4]).to_owned();
                self.0.take(Touch::Text(&text), room)
            }
            Stroke::Pasted(text) => self.0.take(Touch::Text(text), room),
            Stroke::Key(key) => self.0.take(touch(*key)?, room),
        }
    }

    pub(crate) fn shown(&self, size: TerminalSize) -> Shown {
        Shown {
            title: format!(" transport {} ", self.0.plugin()),
            lines: self.0.rows(room(size)),
        }
    }
}

/// The room inside the box on a terminal of `size`.
fn room(size: TerminalSize) -> Room {
    Room {
        cells: size.cols.saturating_sub(CELLS_TAKEN).into(),
        rows: size.rows.saturating_sub(ROWS_TAKEN).into(),
    }
}

/// What each key that does anything in the box does.
const TOUCHES: [(Key, Touch<'static>); 5] = [
    (Key::Escape, Touch::Escape),
    (Key::Enter, Touch::Enter),
    (Key::Backspace, Touch::Backspace),
    (Key::Up, Touch::Up),
    (Key::Down, Touch::Down),
];

/// What `key` does in the box, if anything.
fn touch(key: Key) -> Option<Touch<'static>> {
    let mut touches = TOUCHES.into_iter();
    touches.find_map(|(pressed, touch)| (pressed == key).then_some(touch))
}

/// The prompts the host's code makes for every surface's tests.
#[cfg(test)]
#[path = "../../climon2-plugin-host/tests/checks/prompted.rs"]
mod prompted;

#[cfg(test)]
mod tests {
    use super::{
        prompted::{ask, kind, show},
        *,
    };
    use serde_json::json;

    const HEADING: &str = "From the transport plugin foo, not from climon2:";

    fn sized(cols: u16, rows: u16) -> TerminalSize {
        TerminalSize { cols, rows }
    }

    /// PRM-03: typed and pasted text is the answer and Backspace takes a
    /// character off it; the other keys of the dashboard do nothing. No
    /// debug print of what the screen is drawn from has a word of it.
    #[test]
    fn prm_03_the_dashboards_strokes_answer_the_prompt() {
        let mut open = Opened::new(ask("Your token?", true));
        let pasted = Stroke::Pasted("é界".to_owned());
        let keys = [Key::Backspace, Key::Left, Key::Pair].map(Stroke::Key);
        for stroke in [Stroke::Typed('漢'), pasted].iter().chain(&keys) {
            assert!(open.take(stroke, sized(80, 24)).is_none());
        }
        let shown = open.shown(sized(80, 24));
        assert_eq!(shown.title, " transport foo ");
        assert_eq!(shown.lines[3], "Answer  ••▏");
        assert_eq!(format!("{shown:?}"), "Shown(6 lines)");
        let replied = open.take(&Stroke::Key(Key::Enter), sized(80, 24));
        let (_, reply) = replied.unwrap().unwrap();
        assert_eq!(kind(&reply), "line");
        assert_eq!(format!("{reply:?}"), "Line(Answer(not shown))");
    }

    /// PRM-03: the box stays while its own prompt waits. A message whose
    /// prompt is gone closes, and Escape cancels.
    #[test]
    fn prm_03_the_box_follows_its_own_prompt() {
        let message = show(&json!({"text": "Look."}));
        let (number, next) = (message.number(), ask("Next?", false).number());
        let open = Opened::new(message.clone()).still(Some(number));
        assert!(open.unwrap().still(Some(next)).is_none());
        assert!(Opened::new(message.clone()).still(None).is_none());
        let mut open = Opened::new(message);
        let replied = open.take(&Stroke::Key(Key::Escape), sized(80, 24));
        let (to, reply) = replied.unwrap().unwrap();
        assert_eq!((to, kind(&reply)), (number, "cancelled"));
    }

    /// PRM-03: the box leaves the dashboard its rows, scrolls under
    /// climon2's line, and on a terminal too small for that line and a row
    /// of the plugin's words shows none of the prompt.
    #[test]
    fn prm_03_the_box_fits_the_dashboard() {
        let words = ["one", "two", "three"].map(|word| word.repeat(6)).join(" ");
        let mut open = Opened::new(show(&json!({"text": words, "url": "https://a.example"})));
        let lines = |open: &Opened, size| open.shown(size).lines;
        // Five rows taken, one of climon2's line at 48 cells and two under
        // the words: one of the plugin's is left.
        let least = sized(52, 9);
        let last = "↑/↓ Scroll  Enter Done  Esc Cancel";
        let first = format!("{} {}", "one".repeat(6), "two".repeat(6));
        assert_eq!(lines(&open, least), [HEADING, &first, "", last]);
        assert!(open.take(&Stroke::Key(Key::Down), least).is_none());
        assert_eq!(lines(&open, least)[1], "three".repeat(6));
        assert!(open.take(&Stroke::Key(Key::Up), least).is_none());
        assert_eq!(lines(&open, least)[1], first);
        let small = ["Enlarge the terminal", "Esc Cancel"];
        assert_eq!(lines(&open, sized(52, 8)), small);
        assert_eq!(lines(&open, sized(51, 9)), small, "climon2's line wraps");
        assert_eq!(lines(&open, sized(0, 0)), small);
    }
}
