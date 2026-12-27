//! A transport plugin's prompt in a plain terminal (#2402; #938, items 18
//! and 20): what a command that takes no other typing writes at once, and
//! how it echoes what is typed there. It is text for a terminal in raw
//! mode; reading and writing the terminal is its owner's.
//! `c2 monitor pair` and `c2 plugin check --live` (#2436) show one so.
//!
//! Every word of the plugin's in it was made plain and bounded when the
//! host read it, and climon2's own first line says whose they are.
use crate::{Entry, Prompt, PromptKind, PromptNumber, Reply};
use unicode_width::UnicodeWidthStr;

/// A line ending on a raw terminal.
pub const LINE: &str = "\r\n";

/// Takes the last cell drawn back.
const BACK: &str = "\u{8} \u{8}";

/// One prompt drawn in a plain terminal, from when it is written until it
/// is over. Of a hidden answer it draws only dots.
pub struct PlainPrompt {
    number: PromptNumber,
    plugin: String,
    entry: Entry,
    /// Its last line, before anything was typed there.
    last: &'static str,
}

/// What typing at a prompt came to.
pub struct Typed {
    /// What to write: the change to the answer on screen.
    pub echo: String,
    /// The reply to hand the plugin, once the prompt is over.
    pub reply: Option<Reply>,
}

impl PlainPrompt {
    /// `prompt`, and what to write for it.
    pub fn open(prompt: &Prompt) -> (Self, String) {
        let drawn = Self {
            number: prompt.number(),
            plugin: prompt.plugin().to_string(),
            entry: Entry::new(prompt),
            last: last(prompt.kind()),
        };
        (drawn, opening(prompt))
    }

    pub fn number(&self) -> PromptNumber {
        self.number
    }

    /// Takes `bytes`, all that was read since the last call. None at all is
    /// a pause in the typing, which tells an Escape from the start of
    /// another key.
    pub fn typed(&mut self, bytes: &[u8]) -> Typed {
        let before = self.entry.shown();
        let reply = if bytes.is_empty() {
            self.entry.paused()
        } else {
            self.entry.typed(bytes)
        };
        let mut echo = changed(&before, &self.entry.shown());
        if reply.is_some() {
            echo.push_str(LINE);
        }
        Typed { echo, reply }
    }

    /// The last line of the prompt as it is on the screen now: what to write
    /// after lines of the command's own came below it.
    pub fn resumed(&self) -> String {
        format!("{}{}", self.last, self.entry.shown())
    }

    /// What to write when the plugin takes the prompt back.
    pub fn withdrawn(&self) -> String {
        let plugin = &self.plugin;
        format!("{LINE}climon2: transport {plugin} no longer needs an answer{LINE}")
    }
}

/// The lines of `prompt`, up to where its answer is typed.
fn opening(prompt: &Prompt) -> String {
    let (heading, text) = (prompt.heading(), prompt.text());
    let (details, last) = (details(prompt.kind()), last(prompt.kind()));
    format!("{heading}{LINE}  {text}{LINE}{details}{last}")
}

/// The address and the code of a message, each on a line of its own.
fn details(kind: &PromptKind) -> String {
    let PromptKind::Show { url, code } = kind else {
        return String::new();
    };
    let line = |name: &str, value: &Option<String>| {
        let value = value.as_ref();
        let value = value.map(|value| format!("  {name}  {value}{LINE}"));
        value.unwrap_or_default()
    };
    line("Open", url) + &line("Code", code)
}

/// What a prompt's last line says: the keys that end a message, or that an
/// answer goes here.
fn last(kind: &PromptKind) -> &'static str {
    match kind {
        PromptKind::Show { .. } => "Enter Done  Esc Cancel",
        PromptKind::Ask { hidden: true } => "Answer (hidden): ",
        PromptKind::Ask { hidden: false } => "Answer: ",
    }
}

/// What turns `before`, the last thing on the line, into `after`.
fn changed(before: &str, after: &str) -> String {
    let same = before
        .chars()
        .zip(after.chars())
        .take_while(|(old, new)| old == new);
    let same: usize = same.map(|(old, _)| old.len_utf8()).sum();
    let back = BACK.repeat(before[same..].width());
    format!("{back}{}", &after[same..])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prompted::{ask, kind, show};
    use serde_json::json;

    const HEADING: &str = "From the transport plugin foo, not from climon2:\r\n";

    /// PRM-04: climon2's own line first, then the plugin's words, and the
    /// address and the code each on a line of its own.
    #[test]
    fn prm_04_a_message_is_drawn_with_its_address_and_code() {
        let params = json!({"text": "Sign in.", "url": "https://a.example/x", "code": "AB-12"});
        let (mut open, opening) = PlainPrompt::open(&show(&params));
        let details = "  Open  https://a.example/x\r\n  Code  AB-12\r\n";
        let keys = "Enter Done  Esc Cancel";
        assert_eq!(opening, format!("{HEADING}  Sign in.\r\n{details}{keys}"));
        let typed = open.typed(b"no text here");
        assert_eq!((typed.echo.as_str(), typed.reply.is_none()), ("", true));
        assert_eq!(open.resumed(), keys);
        let typed = open.typed(b"\r");
        assert_eq!(typed.echo, "\r\n");
        assert_eq!(kind(&typed.reply.unwrap()), "dismissed");
        let (_, opening) = PlainPrompt::open(&show(&json!({"text": "Look."})));
        assert_eq!(opening, format!("{HEADING}  Look.\r\n{keys}"));
    }

    /// PRM-04: an answer is echoed as it is typed and taken back cell by
    /// cell, a hidden one only as dots, and it is drawn so again below other
    /// lines.
    #[test]
    fn prm_04_an_answer_is_echoed_and_a_hidden_one_as_dots() {
        for (hidden, line, echo, left) in [
            (false, "Answer: ", "a\u{754c}", "a"),
            (true, "Answer (hidden): ", "\u{2022}\u{2022}", "\u{2022}"),
        ] {
            let prompt = ask("Which?", hidden);
            let (mut open, opening) = PlainPrompt::open(&prompt);
            assert_eq!(opening, format!("{HEADING}  Which?\r\n{line}"));
            assert_eq!(open.number(), prompt.number());
            assert_eq!(open.typed("a\u{754c}".as_bytes()).echo, echo);
            assert_eq!(open.resumed(), format!("{line}{echo}"));
            let cells = [2, 1][usize::from(hidden)];
            assert_eq!(open.typed(b"\x7f").echo, "\u{8} \u{8}".repeat(cells));
            assert_eq!(open.resumed(), format!("{line}{left}"));
            let typed = open.typed(b"\r");
            assert_eq!(typed.echo, "\r\n");
            assert_eq!(kind(&typed.reply.unwrap()), "line");
        }
    }

    /// PRM-04: an Escape is the key itself once the typing pauses, and a
    /// prompt its plugin takes back says so.
    #[test]
    fn prm_04_escape_backs_out_and_a_withdrawn_prompt_says_so() {
        let (mut open, _) = PlainPrompt::open(&ask("Which?", false));
        assert!(open.typed(b"\x1b").reply.is_none());
        let typed = open.typed(b"");
        assert_eq!(typed.echo, "\r\n");
        assert_eq!(kind(&typed.reply.unwrap()), "cancelled");
        assert_eq!(
            open.withdrawn(),
            "\r\nclimon2: transport foo no longer needs an answer\r\n"
        );
    }
}
