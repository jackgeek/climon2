//! A transport plugin's prompt in a plain terminal (#2402; #938, items 18
//! and 20): what a command that takes no other typing writes at once, and
//! how it echoes what is typed there. It is text for a terminal in raw
//! mode; reading and writing the terminal is its owner's.
//!
//! Every word of the plugin's in it was made plain and bounded by the
//! host's plugin code, and climon2's own first line says whose they are.
use climon2_plugin_host::{Entry, Prompt, PromptKind, PromptNumber, Reply};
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

    /// What to write when the plugin takes the prompt back.
    pub fn withdrawn(&self) -> String {
        let plugin = &self.plugin;
        format!("{LINE}climon2: transport {plugin} no longer needs an answer{LINE}")
    }
}

/// The lines of `prompt`, up to where its answer is typed.
fn opening(prompt: &Prompt) -> String {
    let (heading, text) = (prompt.heading(), prompt.text());
    let rest = match prompt.kind() {
        PromptKind::Show { url, code } => message(url.as_deref(), code.as_deref()),
        PromptKind::Ask { hidden: true } => "Answer (hidden): ".to_owned(),
        PromptKind::Ask { hidden: false } => "Answer: ".to_owned(),
    };
    format!("{heading}{LINE}  {text}{LINE}{rest}")
}

/// What follows a message's text: its address and its code, each on a line
/// of its own, and the keys that end it.
fn message(url: Option<&str>, code: Option<&str>) -> String {
    let line = |name: &str, value: Option<&str>| {
        let value = value.map(|value| format!("  {name}  {value}{LINE}"));
        value.unwrap_or_default()
    };
    let (open, code) = (line("Open", url), line("Code", code));
    format!("{open}{code}Enter Done  Esc Cancel")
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
