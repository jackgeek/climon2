//! What a user types at an open prompt (#2402; #938, items 19 and 20):
//! bytes from a raw terminal become the text of an answer, and the
//! [`Reply`] that ends the prompt. Enter sends the line or dismisses the
//! message, and Escape backs out. Where and how it is drawn is the
//! surface's own: [`Entry::shown`] is all a surface may draw of an answer.
//! A surface that reads its terminal's keys for more than a prompt gives
//! them one by one instead of the bytes (#2409).
use crate::{Answer, LONGEST_ANSWER, Prompt, PromptKind, Reply};
use climon2_core::utf8;

const ESCAPE: char = '\u{1b}';
const DELETE: char = '\u{7f}';
const BACKSPACE: char = '\u{8}';

/// What stands for one character of a hidden answer.
const UNSEEN: &str = "•";

/// The keys of one prompt so far. It holds an answer that may be a secret,
/// so it has no debug print.
pub struct Entry {
    /// What an `ask` wants: whether its answer is hidden. A `show` takes no
    /// text.
    hidden: Option<bool>,
    answer: String,
    /// The start of a character whose rest has not been read.
    partial: Vec<u8>,
    keys: Keys,
}

/// Where the bytes read so far stand in a key that takes several.
#[derive(Clone, Copy, Eq, PartialEq)]
enum Keys {
    /// Between two keys.
    Between,
    /// After an Escape: the key itself, or the start of another.
    Escape,
    /// In a sequence such as an arrow key's, after its `[`.
    Sequence,
    /// Before the last character of a sequence that began with `O`.
    Last,
}

impl Entry {
    /// Nothing typed yet at `prompt`.
    pub fn new(prompt: &Prompt) -> Self {
        let hidden = match prompt.kind() {
            PromptKind::Show { .. } => None,
            PromptKind::Ask { hidden } => Some(*hidden),
        };
        Self {
            hidden,
            answer: String::new(),
            partial: Vec::new(),
            keys: Keys::Between,
        }
    }

    /// Takes `bytes` as they were read from the terminal: the reply, once
    /// they hold the key that gives it. What comes after that key is for no
    /// prompt and is dropped, so a paste of several lines answers only one.
    ///
    /// An Escape may begin another key, so one that ends `bytes` is taken
    /// for itself only by [`Entry::paused`].
    pub fn typed(&mut self, bytes: &[u8]) -> Option<Reply> {
        self.partial.extend_from_slice(bytes);
        let whole = utf8::whole_characters(&self.partial);
        let whole: Vec<u8> = self.partial.drain(..whole).collect();
        let text = String::from_utf8_lossy(&whole).into_owned();
        text.chars().find_map(|character| self.take(character))
    }

    /// Nothing more was typed for a while after what was read last: an
    /// Escape that waited was the key itself, which backs out.
    pub fn paused(&mut self) -> Option<Reply> {
        let waited = std::mem::replace(&mut self.keys, Keys::Between);
        (waited == Keys::Escape).then_some(Reply::Cancelled)
    }

    /// The answer so far as a surface may draw it: of a hidden one only its
    /// length, one dot for each character.
    pub fn shown(&self) -> String {
        if self.hidden == Some(true) {
            UNSEEN.repeat(self.answer.chars().count())
        } else {
            self.answer.clone()
        }
    }

    fn take(&mut self, character: char) -> Option<Reply> {
        let keys = self.keys.after(character);
        let before = std::mem::replace(&mut self.keys, keys);
        let alone = before == Keys::Between && keys == Keys::Between;
        alone.then(|| self.key(character))?
    }

    /// Acts on a key that is one character.
    fn key(&mut self, character: char) -> Option<Reply> {
        match character {
            '\r' | '\n' => return self.entered(),
            DELETE | BACKSPACE => self.erase(),
            text => self.add(text),
        }
        None
    }

    /// Takes `text`, for a surface that has read its terminal's keys itself
    /// (#2409): each character as if it were typed, but none of them a key.
    pub fn text(&mut self, text: &str) {
        text.chars().for_each(|character| self.add(character));
    }

    /// Backspace: takes the last character back.
    pub fn erase(&mut self) {
        self.answer.pop();
    }

    /// Enter: the line, or the message dismissed.
    pub fn entered(&self) -> Option<Reply> {
        match self.hidden {
            Some(_) => Answer::line(&self.answer).map(Reply::Line),
            None => Some(Reply::Dismissed),
        }
    }

    /// Adds `character` to the answer, if it is text and there is room.
    fn add(&mut self, character: char) {
        let text = !character.is_control() && character != char::REPLACEMENT_CHARACTER;
        let room = self.answer.chars().count() < LONGEST_ANSWER;
        if self.hidden.is_some() && text && room {
            self.answer.push(character);
        }
    }
}

impl Keys {
    /// Where the keys stand once `character` has come. A key of several
    /// characters ends with its last, and is none a prompt takes.
    fn after(self, character: char) -> Self {
        if character == ESCAPE {
            return Self::Escape;
        }
        match self {
            Self::Escape => Self::begun(character),
            Self::Sequence if !('@'..='~').contains(&character) => Self::Sequence,
            _ => Self::Between,
        }
    }

    /// Where they stand after an Escape and `character`.
    fn begun(character: char) -> Self {
        match character {
            '[' => Self::Sequence,
            'O' => Self::Last,
            _ => Self::Between,
        }
    }
}
