//! The box a surface with a screen of its own draws a prompt in (#2409,
//! #2406; spec #2370, Prompts; #938, items 15 to 21): the relay's dashboard
//! and the monitor's links dialog. It opens with climon2's own line, which
//! says that the words under it are the plugin's and not climon2's, and
//! holds those words as plain text. What is typed into a hidden question
//! shows as one dot for each character.
//!
//! An answer is a secret, hidden or not. [`Entry`] holds it while it is
//! typed; it is handed to the plugin that asked and dropped. [`PromptBox`]
//! has no debug print. The rows it gives have nothing of a hidden answer,
//! but they have a plain one and the plugin's words: they are for the
//! screen alone.
//!
//! The box shows the whole of a prompt or none of it: what does not fit is
//! scrolled to, under the same first line, and a surface with too little
//! room for that shows no part of it and takes no answer.
//!
//! The surface opens it only when its user asks, draws it, hands it their
//! strokes, and tells it when its prompt is gone.
use crate::{Entry, Prompt, PromptKind, PromptNumber, Reply};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

/// What stands before an answer, and where the next character goes.
const ANSWER: &str = "Answer  ";
const CURSOR: char = '▏';

/// The box while it is open.
pub struct PromptBox(Opened);

enum Opened {
    Waits(Box<Waiting>),
    /// Its plugin withdrew the question, or went, while its user was
    /// answering. The box stays until they close it, so that what they are
    /// typing does nothing on the surface under it.
    Withdrawn {
        plugin: String,
    },
}

/// The prompt in the box and what its user has done with it so far.
struct Waiting {
    prompt: Prompt,
    entry: Entry,
    /// Whether the surface can copy a message's address.
    copies: bool,
    /// The first row of the plugin's words shown.
    top: usize,
}

/// What the user did with a prompt as they closed its box: nothing with one
/// that had gone already.
pub type Replied = Option<(PromptNumber, Reply)>;

/// One thing the user did at the keyboard, as the box takes it. It may be
/// part of an answer, so it has no debug print.
#[derive(Clone, Copy, Eq, PartialEq)]
pub enum Stroke<'a> {
    /// Typed or pasted text: none of its characters is a key.
    Text(&'a str),
    Backspace,
    Enter,
    Escape,
    Up,
    Down,
}

/// The room a surface has inside the box.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Room {
    /// The display cells of a row.
    pub cells: usize,
    pub rows: usize,
}

/// A prompt as it fits its box.
struct Laid {
    /// climon2's own line, whole.
    head: Vec<String>,
    /// The plugin's words, its address and its code.
    words: Vec<String>,
    /// How many of those rows show at once.
    room: usize,
}

impl Laid {
    /// The furthest the words scroll.
    fn last(&self) -> usize {
        self.words.len() - self.room
    }
}

impl PromptBox {
    /// Opens on `prompt`. The surface `copies` a message's address when its
    /// user asks, or cannot.
    pub fn new(prompt: Prompt, copies: bool) -> Self {
        Self(Opened::Waits(Box::new(Waiting {
            entry: Entry::new(&prompt),
            prompt,
            copies,
            top: 0,
        })))
    }

    /// The plugin whose prompt this is, which the box's title names.
    pub fn plugin(&self) -> &str {
        match &self.0 {
            Opened::Waits(open) => open.prompt.plugin().as_str(),
            Opened::Withdrawn { plugin } => plugin,
        }
    }

    /// The box, now that its prompt `waits` or not. A message that is no
    /// longer needed closes by itself; a question that is gone takes what
    /// was typed with it.
    pub fn still(self, waits: impl FnOnce(PromptNumber) -> bool) -> Option<Self> {
        match self.0 {
            Opened::Waits(open) if !waits(open.prompt.number()) => open.withdrawn(),
            open => Some(Self(open)),
        }
    }

    /// Takes one `stroke` of the user's while the box has `room`. Gives
    /// their reply when it closes the box.
    pub fn take(&mut self, stroke: Stroke<'_>, room: Room) -> Option<Replied> {
        match &mut self.0 {
            Opened::Waits(open) => open.take(stroke, room).map(Some),
            Opened::Withdrawn { .. } => {
                let closes = matches!(stroke, Stroke::Enter | Stroke::Escape);
                closes.then_some(None)
            }
        }
    }

    /// The address of a message, for the surface to copy when its user asks:
    /// none while the box offers no copy or has no `room` to show it.
    pub fn address(&self, room: Room) -> Option<&str> {
        match &self.0 {
            Opened::Waits(open) => open.laid(room).and_then(|_| open.copied()),
            Opened::Withdrawn { .. } => None,
        }
    }

    /// The rows inside the box. The last names the keys and may be wider
    /// than `room`.
    pub fn rows(&self, room: Room) -> Vec<String> {
        match &self.0 {
            Opened::Waits(open) => open.rows(room),
            Opened::Withdrawn { .. } => withdrawn(room.cells),
        }
    }
}

fn withdrawn(cells: usize) -> Vec<String> {
    let mut rows = wrapped(
        "The plugin no longer asks this. What you typed is gone.",
        cells,
    );
    rows.extend([String::new(), "Esc Close".into()]);
    rows
}

/// The row of the plugin's words one `up` or down from `top`.
fn scrolled(top: usize, up: bool, last: usize) -> usize {
    if up {
        return top.saturating_sub(1);
    }
    (top + 1).min(last)
}

/// What stands in the box when it has no room for the prompt.
fn too_small() -> Vec<String> {
    vec!["Enlarge the terminal".into(), "Esc Cancel".into()]
}

impl Waiting {
    /// Whether it wants an answer, and not only to be read.
    fn asks(&self) -> bool {
        matches!(self.prompt.kind(), PromptKind::Ask { .. })
    }

    fn withdrawn(&self) -> Option<PromptBox> {
        let plugin = self.prompt.plugin().to_string();
        self.asks()
            .then_some(PromptBox(Opened::Withdrawn { plugin }))
    }

    /// Escape always backs out. Nothing else is taken while the box has no
    /// room to show whose question it is.
    fn take(&mut self, stroke: Stroke<'_>, room: Room) -> Option<(PromptNumber, Reply)> {
        if stroke == Stroke::Escape {
            return Some((self.prompt.number(), Reply::Cancelled));
        }
        let last = self.laid(room)?.last();
        if stroke == Stroke::Enter {
            let reply = self.entry.entered();
            return reply.map(|reply| (self.prompt.number(), reply));
        }
        self.edit(stroke, last);
        None
    }

    /// Edits the answer, or moves over the plugin's words, which scroll as
    /// far as `last`: what a stroke that does not close the box does.
    fn edit(&mut self, stroke: Stroke<'_>, last: usize) {
        match stroke {
            Stroke::Text(text) => self.entry.text(text),
            Stroke::Backspace => self.entry.erase(),
            _ => self.top = scrolled(self.top.min(last), stroke == Stroke::Up, last),
        }
    }

    /// The prompt in `room`, if there is enough for climon2's line, a row of
    /// the plugin's words and what answers it.
    fn laid(&self, room: Room) -> Option<Laid> {
        let head = wrapped(&self.prompt.heading(), room.cells);
        let words = self.words(room.cells);
        let foot = self.foot(room.cells, false).len();
        let left = room.rows.saturating_sub(head.len() + foot);
        let room = left.min(words.len());
        (room > 0).then_some(Laid { head, words, room })
    }

    /// The plugin's text, and a message's address and code, each whole.
    fn words(&self, cells: usize) -> Vec<String> {
        let mut words = wrapped(self.prompt.text(), cells);
        if let PromptKind::Show { url, code } = self.prompt.kind() {
            let url = url.iter().map(|url| format!("Open  {url}"));
            let code = code.iter().map(|code| format!("Code  {code}"));
            words.extend(url.chain(code).flat_map(|line| wrapped(&line, cells)));
        }
        words
    }

    /// The address its user can have copied.
    fn copied(&self) -> Option<&str> {
        match self.prompt.kind() {
            PromptKind::Show { url, .. } if self.copies => url.as_deref(),
            _ => None,
        }
    }

    /// The rows under the plugin's words: the answer so far, and the keys.
    fn foot(&self, cells: usize, scrolls: bool) -> Vec<String> {
        let scroll = ["", "↑/↓ Scroll  "][usize::from(scrolls)];
        if self.asks() {
            let answer = self.answer(cells);
            let keys = format!("{scroll}Enter Send  Esc Cancel");
            return vec![String::new(), answer, String::new(), keys];
        }
        let copy = ["", "C Copy address  "][usize::from(self.copied().is_some())];
        let keys = format!("{scroll}Enter Done  {copy}Esc Cancel");
        vec![String::new(), keys]
    }

    /// The end of the answer that fits, as it may be drawn.
    fn answer(&self, cells: usize) -> String {
        let room = cells.saturating_sub(ANSWER.width() + 1);
        format!("{ANSWER}{}{CURSOR}", ending(&self.entry.shown(), room))
    }

    fn rows(&self, room: Room) -> Vec<String> {
        let Some(laid) = self.laid(room) else {
            return too_small();
        };
        let foot = self.foot(room.cells, laid.last() > 0);
        let top = self.top.min(laid.last());
        let words = laid.words.into_iter().skip(top).take(laid.room);
        laid.head.into_iter().chain(words).chain(foot).collect()
    }
}

/// `text` in rows of at most `cells` display cells, broken at a space where
/// there is one and within a word, such as an address, where there is not.
fn wrapped(text: &str, cells: usize) -> Vec<String> {
    let mut rows = Vec::new();
    let mut rest = text;
    while let Some(first) = rest.chars().next() {
        let (row, after) = rest.split_at(broken(rest, cells).max(first.len_utf8()));
        rows.push(row.trim_end().to_owned());
        rest = after.trim_start();
    }
    rows
}

/// Where the first row of `text` ends.
fn broken(text: &str, cells: usize) -> usize {
    let fits = fitting(text.chars(), cells);
    if fits == text.len() {
        return fits;
    }
    let spaces = text.match_indices(' ').map(|(at, _)| at);
    spaces.take_while(|at| *at <= fits).last().unwrap_or(fits)
}

/// The end of `text` that fits `cells` display cells.
fn ending(text: &str, cells: usize) -> &str {
    &text[text.len() - fitting(text.chars().rev(), cells)..]
}

/// How many bytes of `characters`, from the first, fit `cells` display
/// cells.
fn fitting(characters: impl Iterator<Item = char>, cells: usize) -> usize {
    let mut used = 0;
    let fits = characters.take_while(|character| {
        used += character.width().unwrap_or_default();
        used <= cells
    });
    fits.map(char::len_utf8).sum()
}

/// The prompts of `tests/checks/prompted.rs`, which names this crate.
#[cfg(test)]
#[path = "../tests/checks/prompted.rs"]
mod prompted;

#[cfg(test)]
mod tests {
    use super::{prompted::kind, *};
    use serde_json::{Value, json};

    const WIDE: Room = Room {
        cells: 76,
        rows: 19,
    };
    const HEADING: &str = "From the transport plugin foo, not from climon2:";
    const KEYS: &str = "Enter Send  Esc Cancel";

    fn ask(text: &str, hidden: bool) -> PromptBox {
        PromptBox::new(prompted::ask(text, hidden), true)
    }

    fn show(params: &Value) -> PromptBox {
        PromptBox::new(prompted::show(params), false)
    }

    fn number(open: &PromptBox) -> PromptNumber {
        match &open.0 {
            Opened::Waits(open) => open.prompt.number(),
            Opened::Withdrawn { .. } => panic!("the prompt is gone"),
        }
    }

    fn text(open: &mut PromptBox, text: &str) {
        assert!(open.take(Stroke::Text(text), WIDE).is_none());
    }

    /// What `stroke` replies to the prompt of `open`, which it closes.
    fn replied(open: &mut PromptBox, stroke: Stroke<'_>) -> &'static str {
        let asked = number(open);
        let (to, reply) = open.take(stroke, WIDE).unwrap().unwrap();
        assert_eq!(to, asked);
        kind(&reply)
    }

    /// PRM-03 and PRM-06 (#938, items 17 and 20): the box opens with
    /// climon2's line; a message's address and code each have a row of
    /// their own. It takes no text, and Enter dismisses it.
    #[test]
    fn prm_03_a_message_shows_its_words_address_and_code_under_climon2s_line() {
        let url = "https://login.example/a/1b2c";
        let params = json!({"text": "Sign in to Foo.", "url": url, "code": "ABCD-1234"});
        let mut open = show(&params);
        assert_eq!(open.plugin(), "foo");
        let whole = [
            HEADING,
            "Sign in to Foo.",
            &format!("Open  {url}"),
            "Code  ABCD-1234",
            "",
            "Enter Done  Esc Cancel",
        ];
        assert_eq!(open.rows(WIDE), whole);
        text(&mut open, "typed");
        assert_eq!(open.rows(WIDE), whole, "a message takes no text");
        assert_eq!(replied(&mut open, Stroke::Enter), "dismissed");
        let bare = show(&json!({"text": "Wait."}));
        assert_eq!(bare.rows(WIDE).len(), 4);
    }

    /// #938, item 20: a surface that copies offers a message's address, and
    /// nothing else of a prompt, and only while the box shows the prompt.
    #[test]
    fn prm_06_only_a_messages_address_is_offered_to_copy() {
        let url = "https://login.example/a/1b2c";
        let copying = |params: Value| PromptBox::new(prompted::show(&params), true);
        let open = copying(json!({"text": "Sign in.", "url": url, "code": "ABCD"}));
        assert_eq!(open.address(WIDE), Some(url));
        let keys = "Enter Done  C Copy address  Esc Cancel";
        assert_eq!(open.rows(WIDE).last().unwrap(), keys);
        assert_eq!(open.address(Room { rows: 3, ..WIDE }), None, "not shown");
        let gone = |open: PromptBox| open.still(|_| false);
        assert!(gone(open).is_none());

        let bare = copying(json!({"text": "Wait.", "code": "ABCD"}));
        assert_eq!(bare.address(WIDE), None);
        assert_eq!(bare.rows(WIDE).last().unwrap(), "Enter Done  Esc Cancel");
        assert_eq!(ask("Token?", false).address(WIDE), None);
        let withdrawn = gone(ask("Token?", false)).unwrap();
        assert_eq!(withdrawn.address(WIDE), None);
        let uncopied = show(&json!({"text": "Sign in.", "url": url}));
        assert_eq!(uncopied.address(WIDE), None);
    }

    /// PRM-03: a hidden answer shows as one dot for each character, and
    /// Backspace takes one off.
    #[test]
    fn prm_03_a_hidden_answer_is_dots() {
        let mut open = ask("Your token?", true);
        let answering = |answer| [HEADING, "Your token?", "", answer, "", KEYS];
        assert_eq!(open.rows(WIDE), answering("Answer  ▏"));
        text(&mut open, "s");
        text(&mut open, "é界");
        assert_eq!(open.rows(WIDE), answering("Answer  •••▏"));
        assert!(open.take(Stroke::Backspace, WIDE).is_none());
        assert_eq!(open.rows(WIDE), answering("Answer  ••▏"));
        assert_eq!(replied(&mut open, Stroke::Enter), "line");
    }

    /// PRM-03: a plain answer shows as it is typed, and its end stays in
    /// sight once it is wider than the box.
    #[test]
    fn prm_03_a_plain_answer_is_seen_and_keeps_its_end_in_sight() {
        let mut open = ask("Which account?", false);
        text(&mut open, "sam");
        assert_eq!(open.rows(WIDE)[3], "Answer  sam▏");
        let narrow = Room { cells: 20, ..WIDE };
        text(&mut open, &"0123456789".repeat(3));
        let shown = open.rows(narrow);
        assert!(
            shown.contains(&"Answer  90123456789▏".to_owned()),
            "{shown:?}"
        );
        assert_eq!(ending("a漢字", 4), "漢字");
        assert_eq!(ending("a漢字", 3), "字");
        assert_eq!(ending("a漢字", 5), "a漢字");
        assert_eq!(ending("字", 1), "");
    }

    /// PRM-03: Escape answers `cancelled`, whichever kind waits.
    #[test]
    fn prm_03_escape_cancels_either_kind() {
        for mut open in [ask("Token?", true), show(&json!({"text": "Look."}))] {
            assert_eq!(replied(&mut open, Stroke::Escape), "cancelled");
        }
    }

    /// PRM-03: while its prompt waits a box stays as it is. A message whose
    /// prompt is gone closes. A question's box stays until Enter or Escape,
    /// without the question or the answer, and gives no reply.
    #[test]
    fn prm_03_a_prompt_that_is_gone_takes_its_words_and_the_answer_with_it() {
        let message = show(&json!({"text": "Look."}));
        let waiting = number(&message);
        let message = message.still(|number| number == waiting).unwrap();
        assert_eq!(number(&message), waiting);
        assert!(message.still(|_| false).is_none());
        for closing in [Stroke::Enter, Stroke::Escape] {
            let mut question = ask("Which account?", false);
            let next = number(&ask("Next?", false));
            text(&mut question, "sam");
            let gone = question.still(|number| number == next).unwrap();
            let mut gone = gone.still(|_| false).unwrap();
            assert_eq!(gone.plugin(), "foo");
            let note = "The plugin no longer asks this. What you typed is gone.";
            assert_eq!(gone.rows(WIDE), [note, "", "Esc Close"]);
            for stroke in [Stroke::Text("s"), Stroke::Down] {
                assert!(gone.take(stroke, WIDE).is_none());
            }
            assert!(matches!(gone.take(closing, WIDE), Some(None)));
        }
    }

    /// PRM-03 and PRM-06: words longer than the box are scrolled through,
    /// and climon2's line stays above whichever of them show.
    #[test]
    fn prm_03_a_long_prompt_scrolls_under_climon2s_line() {
        let words: Vec<String> = (0..8).map(|word| format!("word-number-{word}")).collect();
        let mut open = show(&json!({"text": words.join(" ")}));
        // climon2's line takes three rows and each word one.
        let room = Room { cells: 20, rows: 8 };
        let head = ["From the transport", "plugin foo, not from", "climon2:"];
        let at = |open: &PromptBox| {
            let rows = open.rows(room);
            assert_eq!(rows[..3], head);
            assert_eq!(rows.len(), 8, "the box is full: {rows:?}");
            assert_eq!(rows[7], "↑/↓ Scroll  Enter Done  Esc Cancel");
            let first = rows[3].strip_prefix("word-number-").unwrap().to_owned();
            first.parse::<usize>().unwrap()
        };
        assert_eq!(at(&open), 0);
        open.take(Stroke::Up, room);
        assert_eq!(at(&open), 0);
        for down in [1, 2, 3, 4, 5, 5, 5] {
            open.take(Stroke::Down, room);
            assert_eq!(at(&open), down);
        }
        open.take(Stroke::Up, room);
        assert_eq!(at(&open), 4);
        assert_eq!(open.rows(WIDE)[1].split(' ').count(), 5, "whole again");
        open.take(Stroke::Down, WIDE);
        assert_eq!(at(&open), 0, "all of it shows on the taller terminal");
    }

    /// PRM-03 and PRM-06: a box too small for climon2's line and a row of
    /// the plugin's shows no part of the prompt and takes nothing but
    /// Escape.
    #[test]
    fn prm_03_a_box_too_small_for_climon2s_line_shows_and_takes_nothing() {
        let mut open = ask("Your token?", true);
        // One row of heading, one of words and four under them.
        let least = Room { rows: 6, ..WIDE };
        assert_eq!(open.rows(least)[1], "Your token?");
        for room in [Room { rows: 5, ..WIDE }, Room { cells: 0, rows: 0 }] {
            assert_eq!(open.rows(room), ["Enlarge the terminal", "Esc Cancel"]);
            assert!(open.take(Stroke::Text("x"), room).is_none());
            assert!(open.take(Stroke::Enter, room).is_none());
        }
        assert_eq!(open.rows(WIDE)[3], "Answer  ▏");
        assert!(
            open.take(Stroke::Escape, Room { rows: 5, ..WIDE })
                .is_some()
        );
    }

    /// Rows break at a space, or within a word wider than the row, and lose
    /// none of it.
    #[test]
    fn words_wrap_whole() {
        assert_eq!(wrapped("one two three", 7), ["one two", "three"]);
        assert_eq!(wrapped("one two three", 8), ["one two", "three"]);
        assert_eq!(wrapped("one two three", 6), ["one", "two", "three"]);
        assert_eq!(
            wrapped("https://a.example/xyz", 9),
            ["https://a", ".example/", "xyz"]
        );
        assert_eq!(wrapped("漢字", 1), ["漢", "字"]);
        assert_eq!(wrapped("", 5), [""; 0]);
    }
}
