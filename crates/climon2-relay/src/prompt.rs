//! The box `i Sign in` opens on the dashboard (#2409; spec #2370, Prompts):
//! the one prompt the relay's transport plugin has waiting. It opens with
//! climon2's own line, which says that the words under it are the plugin's
//! and not climon2's, and draws those words as plain text. What is typed
//! into a hidden question shows as one dot for each character.
//!
//! An answer is a secret, hidden or not. It is held here while it is typed,
//! handed to the plugin that asked and dropped: [`Opened`] has no debug
//! print, and [`Shown`], which the screen is drawn from, has none of a
//! hidden answer and prints nothing of any.
//!
//! The box shows the whole of a prompt or none of it: what does not fit is
//! scrolled to, under the same first line, and a terminal too small for
//! that shows no part of it and takes no answer.
use crate::{
    fit::clip,
    keys::{Key, Stroke},
};
use climon2_core::protocol::TerminalSize;
use climon2_plugin_host::{Answer, LONGEST_ANSWER, Prompt, PromptKind, PromptNumber, Reply};
use std::fmt;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

/// The rows of the terminal the box cannot have: the status bar, the detail
/// row and the key bar, and its own borders.
const ROWS_TAKEN: u16 = 5;
/// The cells of a row it cannot have: its borders and a space inside each.
const CELLS_TAKEN: u16 = 4;
/// What stands before an answer, and where the next character goes.
const BEFORE: &str = "> ";
const CURSOR: char = '▏';
const DOT: char = '•';

/// The box while it is open.
pub(crate) enum Opened {
    Waits(Box<Waiting>),
    /// Its plugin withdrew the question, or went, while its user was
    /// answering. The box stays until they close it, so that what they are
    /// typing does nothing on the dashboard.
    Withdrawn {
        plugin: String,
    },
}

/// The prompt in the box and what its user has done with it so far.
pub(crate) struct Waiting {
    prompt: Prompt,
    typed: String,
    /// The first row of the plugin's words shown.
    top: usize,
}

/// What the user did with a prompt as they closed its box.
pub(crate) type Replied = Option<(PromptNumber, Reply)>;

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

impl Opened {
    pub(crate) fn new(prompt: Prompt) -> Self {
        Self::Waits(Box::new(Waiting {
            prompt,
            typed: String::new(),
            top: 0,
        }))
    }

    /// The box once `waiting` is the prompt its plugin has open. A message
    /// that is no longer needed closes by itself; a question that is gone
    /// takes what was typed with it.
    pub(crate) fn still(self, waiting: Option<PromptNumber>) -> Option<Self> {
        match self {
            Self::Waits(open) if waiting != Some(open.prompt.number()) => open.withdrawn(),
            open => Some(open),
        }
    }

    /// Takes one `stroke` of the user's on a terminal of `size`. Gives
    /// their reply when it closes the box, which is none for a prompt that
    /// had gone already.
    pub(crate) fn take(&mut self, stroke: &Stroke, size: TerminalSize) -> Option<Replied> {
        match self {
            Self::Waits(open) => open.take(stroke, size).map(Some),
            Self::Withdrawn { .. } => {
                let closes = matches!(stroke, Stroke::Key(Key::Enter | Key::Escape));
                closes.then_some(None)
            }
        }
    }

    pub(crate) fn shown(&self, size: TerminalSize) -> Shown {
        let (plugin, lines) = match self {
            Self::Waits(open) => (open.prompt.plugin().as_str(), open.lines(size)),
            Self::Withdrawn { plugin } => (plugin.as_str(), withdrawn()),
        };
        Shown {
            title: format!(" transport {plugin} "),
            lines,
        }
    }
}

fn withdrawn() -> Vec<String> {
    vec![
        "The plugin no longer asks this. What you typed is gone.".into(),
        String::new(),
        "Esc Close".into(),
    ]
}

/// What stands in the box when the terminal has no room for the prompt.
fn too_small() -> Vec<String> {
    vec!["Enlarge the terminal".into(), "Esc Cancel".into()]
}

impl Waiting {
    /// Whether what is typed is hidden, for a question; none for a message.
    fn hidden(&self) -> Option<bool> {
        match self.prompt.kind() {
            PromptKind::Ask { hidden } => Some(*hidden),
            PromptKind::Show { .. } => None,
        }
    }

    fn withdrawn(&self) -> Option<Opened> {
        let plugin = self.prompt.plugin().to_string();
        self.hidden().map(|_| Opened::Withdrawn { plugin })
    }

    /// Escape always backs out. Nothing else is taken while the box has no
    /// room to show whose question it is.
    fn take(&mut self, stroke: &Stroke, size: TerminalSize) -> Option<(PromptNumber, Reply)> {
        if *stroke == Stroke::Key(Key::Escape) {
            return Some((self.prompt.number(), Reply::Cancelled));
        }
        let last = self.laid(size)?.last();
        if *stroke == Stroke::Key(Key::Enter) {
            return self.reply().map(|reply| (self.prompt.number(), reply));
        }
        self.edit(stroke, last);
        None
    }

    /// What Enter answers: nothing yet while the answer is too long.
    fn reply(&self) -> Option<Reply> {
        match self.hidden() {
            Some(_) => Answer::line(&self.typed).map(Reply::Line),
            None => Some(Reply::Dismissed),
        }
    }

    fn edit(&mut self, stroke: &Stroke, last: usize) {
        match stroke {
            Stroke::Typed(character) => self.typed(character.encode_utf8(&mut [0; 4])),
            Stroke::Pasted(text) => self.typed(text),
            Stroke::Key(Key::Backspace) => drop(self.typed.pop()),
            Stroke::Key(key) => self.scroll(*key, last),
        }
    }

    /// Moves over the plugin's words, which scroll as far as `last`.
    fn scroll(&mut self, key: Key, last: usize) {
        let top = self.top.min(last);
        match key {
            Key::Up => self.top = top.saturating_sub(1),
            Key::Down => self.top = (top + 1).min(last),
            _ => {}
        }
    }

    /// Adds `text` to the answer of a question, up to one character more
    /// than an answer may have: that one says it is too long.
    fn typed(&mut self, text: &str) {
        if self.hidden().is_some() {
            let room = (LONGEST_ANSWER + 1).saturating_sub(self.typed.chars().count());
            self.typed.extend(text.chars().take(room));
        }
    }

    /// The prompt in a terminal of `size`, if there is room for climon2's
    /// line, a row of the plugin's words and what answers it.
    fn laid(&self, size: TerminalSize) -> Option<Laid> {
        let cells = usize::from(size.cols.saturating_sub(CELLS_TAKEN));
        let rows = usize::from(size.rows.saturating_sub(ROWS_TAKEN));
        let head = wrapped(&self.prompt.heading(), cells);
        let words = self.words(cells);
        let room = rows.saturating_sub(head.len() + self.foot(cells, false).len());
        let room = room.min(words.len());
        (room > 0).then_some(Laid { head, words, room })
    }

    /// The plugin's text, and a message's address and code, each whole.
    fn words(&self, cells: usize) -> Vec<String> {
        let mut words = wrapped(self.prompt.text(), cells);
        if let PromptKind::Show { url, code } = self.prompt.kind() {
            words.extend(url.iter().flat_map(|url| wrapped(url, cells)));
            let code = code.iter().map(|code| format!("Code {code}"));
            words.extend(code.flat_map(|code| wrapped(&code, cells)));
        }
        words
    }

    /// The rows under the plugin's words: the answer so far, and the keys.
    fn foot(&self, cells: usize, scrolls: bool) -> Vec<String> {
        let scroll = ["", "↑/↓ Scroll  "][usize::from(scrolls)];
        match self.hidden() {
            None => vec![String::new(), format!("{scroll}Enter Dismiss  Esc Cancel")],
            Some(hidden) => vec![
                String::new(),
                self.answer(hidden, cells),
                self.too_long(),
                format!("{scroll}Enter Send  Esc Cancel"),
            ],
        }
    }

    /// The end of the answer that fits, a dot for each character of a
    /// hidden one.
    fn answer(&self, hidden: bool, cells: usize) -> String {
        let shown = if hidden {
            self.typed.chars().map(|_| DOT).collect()
        } else {
            self.typed.clone()
        };
        let room = cells.saturating_sub(BEFORE.width() + 1);
        format!("{BEFORE}{}{CURSOR}", ending(&shown, room))
    }

    fn too_long(&self) -> String {
        let long = self.typed.chars().count() > LONGEST_ANSWER;
        let said = long.then(|| format!("An answer has at most {LONGEST_ANSWER} characters"));
        said.unwrap_or_default()
    }

    fn lines(&self, size: TerminalSize) -> Vec<String> {
        let Some(laid) = self.laid(size) else {
            return too_small();
        };
        let cells = usize::from(size.cols.saturating_sub(CELLS_TAKEN));
        let foot = self.foot(cells, laid.last() > 0);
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
    let fits = clip(text, cells).len();
    if fits == text.len() {
        return fits;
    }
    let spaces = text.match_indices(' ').map(|(at, _)| at);
    spaces.take_while(|at| *at <= fits).last().unwrap_or(fits)
}

/// The end of `text` that fits `cells` display cells.
fn ending(text: &str, cells: usize) -> &str {
    let mut left = cells;
    let fits = |character: &(usize, char)| {
        let width = character.1.width().unwrap_or_default();
        let fits = width <= left;
        left = left.saturating_sub(width);
        fits
    };
    let kept = text.char_indices().rev().take_while(fits).last();
    kept.map_or("", |(at, _)| &text[at..])
}

#[cfg(test)]
mod tests {
    use super::*;
    use climon2_core::plugin::PluginName;
    use climon2_plugin_host::{Host, Metadata, Options, Pipes, Read, Serving, Started};
    use serde_json::{Value, json};
    use std::{io, time::Duration};

    const TALL: TerminalSize = TerminalSize { cols: 80, rows: 24 };
    const HEADING: &str = "From the transport plugin foo, not from climon2:";
    const KEYS: &str = "Enter Send  Esc Cancel";

    /// A plugin's streams in memory: it says `says`, then nothing, and what
    /// it is written is dropped.
    struct Script(Vec<u8>);

    impl Pipes for Script {
        fn write(&mut self, _: &[u8]) -> io::Result<()> {
            Ok(())
        }

        fn read(&mut self) -> Read {
            match std::mem::take(&mut self.0) {
                none if none.is_empty() => Read::Nothing,
                says => Read::Bytes(says),
            }
        }

        fn kill(&mut self) {}

        fn close(&mut self) {}

        fn diagnostics(&mut self) -> Read {
            Read::Nothing
        }
    }

    /// The prompt a host holds once its plugin `foo` has sent `method` with
    /// `params`: only a host makes one.
    fn prompt(method: &str, params: &Value) -> Prompt {
        let name = PluginName::parse("foo").unwrap();
        let hello = json!({"version": 1, "name": "foo", "plugin_version": "1.0.0",
            "web": false, "link": ["relay"], "capabilities": []});
        let says = [
            json!({"jsonrpc": "2.0", "id": 1, "result": hello}),
            json!({"jsonrpc": "2.0", "id": 2, "result": {}}),
            json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}),
        ];
        let says = says.map(|line| format!("{line}\n")).concat();
        let started = Started {
            name,
            serving: Serving::Relay { port: 7222 },
            metadata: Metadata::default(),
            options: Options::default(),
        };
        let mut host = Host::open(Script(says.into_bytes()), started, Duration::ZERO);
        host.turn(Duration::ZERO);
        let waiting = host.prompt().cloned();
        waiting.unwrap_or_else(|| panic!("no prompt: {:?}", host.state()))
    }

    fn ask(text: &str, hidden: bool) -> Opened {
        Opened::new(prompt("ask", &json!({"text": text, "hidden": hidden})))
    }

    fn show(params: &Value) -> Opened {
        Opened::new(prompt("show", params))
    }

    fn number(open: &Opened) -> PromptNumber {
        match open {
            Opened::Waits(open) => open.prompt.number(),
            Opened::Withdrawn { .. } => panic!("the prompt is gone"),
        }
    }

    fn paste(open: &mut Opened, text: &str) {
        assert!(open.take(&Stroke::Pasted(text.to_owned()), TALL).is_none());
    }

    fn press(open: &mut Opened, key: Key, size: TerminalSize) -> Option<Replied> {
        open.take(&Stroke::Key(key), size)
    }

    fn lines(open: &Opened, size: TerminalSize) -> Vec<String> {
        open.shown(size).lines
    }

    /// PRM-03 (#938, items 17 and 20): the box is titled with the plugin's
    /// name and opens with climon2's line; a message's address and code each
    /// have a row of their own. Enter dismisses it.
    #[test]
    fn prm_03_a_message_shows_its_words_address_and_code_under_climon2s_line() {
        let url = "https://login.example/a/1b2c";
        let params = json!({"text": "Sign in to Foo.", "url": url, "code": "ABCD-1234"});
        let mut open = show(&params);
        let shown = open.shown(TALL);
        assert_eq!(shown.title, " transport foo ");
        let whole = [
            HEADING,
            "Sign in to Foo.",
            url,
            "Code ABCD-1234",
            "",
            "Enter Dismiss  Esc Cancel",
        ];
        assert_eq!(shown.lines, whole);
        assert!(open.take(&Stroke::Typed('x'), TALL).is_none());
        paste(&mut open, "typed");
        assert_eq!(lines(&open, TALL), whole, "a message takes no text");
        let asked = number(&open);
        let replied = press(&mut open, Key::Enter, TALL).unwrap().unwrap();
        assert_eq!(replied.0, asked);
        assert!(matches!(replied.1, Reply::Dismissed));
        let bare = show(&json!({"text": "Wait."}));
        assert_eq!(lines(&bare, TALL).len(), 4);
    }

    /// PRM-03: a hidden answer shows as one dot for each character, and
    /// Backspace takes one off. No debug print of what the screen is drawn
    /// from has a word of the prompt or of the answer.
    #[test]
    fn prm_03_a_hidden_answer_is_dots() {
        let mut open = ask("Your token?", true);
        let answering = |answer| [HEADING, "Your token?", "", answer, "", KEYS];
        assert_eq!(lines(&open, TALL), answering("> ▏"));
        open.take(&Stroke::Typed('s'), TALL);
        paste(&mut open, "é界");
        assert_eq!(lines(&open, TALL), answering("> •••▏"));
        press(&mut open, Key::Backspace, TALL);
        press(&mut open, Key::Left, TALL);
        assert_eq!(lines(&open, TALL), answering("> ••▏"));
        assert_eq!(format!("{:?}", open.shown(TALL)), "Shown(6 lines)");
        let (_, reply) = press(&mut open, Key::Enter, TALL).unwrap().unwrap();
        assert!(matches!(reply, Reply::Line(_)));
        assert_eq!(format!("{reply:?}"), "Line(Answer(not shown))");
    }

    /// PRM-03: a plain answer shows as it is typed, and its end stays in
    /// sight once it is wider than the box.
    #[test]
    fn prm_03_a_plain_answer_is_seen_and_keeps_its_end_in_sight() {
        let mut open = ask("Which account?", false);
        paste(&mut open, "sam");
        assert_eq!(lines(&open, TALL)[3], "> sam▏");
        let size = TerminalSize { cols: 24, rows: 24 };
        paste(&mut open, &"0123456789".repeat(3));
        let shown = lines(&open, size);
        assert!(
            shown.contains(&"> 34567890123456789▏".to_owned()),
            "{shown:?}"
        );
        assert_eq!(ending("a漢字", 4), "漢字");
        assert_eq!(ending("a漢字", 3), "字");
        assert_eq!(ending("a漢字", 5), "a漢字");
        assert_eq!(ending("字", 1), "");
    }

    /// An answer may have 4,096 characters. One more is said to be too long,
    /// and Enter sends nothing until it is taken off.
    #[test]
    fn an_answer_that_is_too_long_is_not_sent() {
        let mut open = ask("Your token?", true);
        paste(&mut open, &"x".repeat(LONGEST_ANSWER));
        assert_eq!(lines(&open, TALL)[4], "");
        paste(&mut open, "yyy");
        assert_eq!(
            lines(&open, TALL)[4],
            "An answer has at most 4096 characters"
        );
        assert!(press(&mut open, Key::Enter, TALL).is_none());
        press(&mut open, Key::Backspace, TALL);
        assert_eq!(lines(&open, TALL)[4], "");
        assert!(press(&mut open, Key::Enter, TALL).is_some());
    }

    /// PRM-03: Escape answers `cancelled`, whichever kind waits.
    #[test]
    fn prm_03_escape_cancels_either_kind() {
        for mut open in [ask("Token?", true), show(&json!({"text": "Look."}))] {
            let asked = number(&open);
            let replied = press(&mut open, Key::Escape, TALL).unwrap().unwrap();
            assert_eq!(replied.0, asked);
            assert!(matches!(replied.1, Reply::Cancelled));
        }
    }

    /// PRM-03: while its prompt waits a box stays as it is. A message whose
    /// prompt is gone closes. A question's box stays until Enter or Escape,
    /// without the question or the answer, and gives no reply.
    #[test]
    fn prm_03_a_prompt_that_is_gone_takes_its_words_and_the_answer_with_it() {
        let message = show(&json!({"text": "Look."}));
        let waiting = number(&message);
        let message = message.still(Some(waiting)).unwrap();
        assert_eq!(number(&message), waiting);
        assert!(message.still(None).is_none());
        for closing in [Key::Enter, Key::Escape] {
            let mut question = ask("Which account?", false);
            let next = number(&ask("Next?", false));
            paste(&mut question, "sam");
            let mut gone = question.still(Some(next)).unwrap().still(None).unwrap();
            let shown = gone.shown(TALL);
            assert_eq!(shown.title, " transport foo ");
            let note = "The plugin no longer asks this. What you typed is gone.";
            assert_eq!(shown.lines, [note, "", "Esc Close"]);
            for stroke in [Stroke::Typed('s'), Stroke::Key(Key::Down)] {
                assert!(gone.take(&stroke, TALL).is_none());
            }
            assert!(matches!(press(&mut gone, closing, TALL), Some(None)));
        }
    }

    /// PRM-03: words longer than the box are scrolled through, and climon2's
    /// line stays above whichever of them show.
    #[test]
    fn prm_03_a_long_prompt_scrolls_under_climon2s_line() {
        let words: Vec<String> = (0..8).map(|word| format!("word-number-{word}")).collect();
        let mut open = show(&json!({"text": words.join(" ")}));
        // 20 cells: climon2's line takes three rows and each word one.
        let size = TerminalSize { cols: 24, rows: 13 };
        let head = ["From the transport", "plugin foo, not from", "climon2:"];
        let at = |open: &Opened| {
            let lines = lines(open, size);
            assert_eq!(lines[..3], head);
            assert_eq!(lines.len(), 8, "the box is full: {lines:?}");
            assert_eq!(lines[7], "↑/↓ Scroll  Enter Dismiss  Esc Cancel");
            let first = lines[3].strip_prefix("word-number-").unwrap().to_owned();
            first.parse::<usize>().unwrap()
        };
        assert_eq!(at(&open), 0);
        press(&mut open, Key::Up, size);
        assert_eq!(at(&open), 0);
        for down in [1, 2, 3, 4, 5, 5, 5] {
            press(&mut open, Key::Down, size);
            assert_eq!(at(&open), down);
        }
        press(&mut open, Key::Up, size);
        assert_eq!(at(&open), 4);
        assert_eq!(lines(&open, TALL)[1].split(' ').count(), 5, "whole again");
        press(&mut open, Key::Down, TALL);
        assert_eq!(at(&open), 0, "all of it shows on the taller terminal");
    }

    /// PRM-03: a terminal too small for climon2's line and a row of the
    /// plugin's shows no part of the prompt and takes nothing but Escape.
    #[test]
    fn prm_03_a_terminal_too_small_for_climon2s_line_shows_and_takes_nothing() {
        let mut open = ask("Your token?", true);
        // One row of heading, one of words, four under them, five taken.
        let least = TerminalSize { cols: 80, rows: 11 };
        assert_eq!(lines(&open, least)[1], "Your token?");
        for size in [
            TerminalSize { cols: 80, rows: 10 },
            TerminalSize { cols: 0, rows: 0 },
        ] {
            assert_eq!(lines(&open, size), ["Enlarge the terminal", "Esc Cancel"]);
            assert!(open.take(&Stroke::Typed('x'), size).is_none());
            assert!(press(&mut open, Key::Enter, size).is_none());
        }
        assert_eq!(lines(&open, TALL)[3], "> ▏");
        let small = TerminalSize { cols: 80, rows: 10 };
        assert!(press(&mut open, Key::Escape, small).is_some());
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
