//! Prompts (#905, items 35 to 40; #654, items 15 and 16): a plugin asks
//! its host to show its user a message or to ask them for one line. The
//! host keeps the one prompt a plugin has open and hands it to whichever
//! surface draws it; the surface hands back its user's reply.
//!
//! A prompt's words are the plugin's, so they are checked and bounded
//! before they are kept, and a prompt always names its plugin. A reply's
//! line is a secret: it is written to the plugin that asked and kept
//! nowhere.
use super::{Event, Host, State};
use crate::{
    Code, Pipes, WebAddress,
    envelope::{self, Id},
};
use climon2_core::plugin::PluginName;
use serde::Serialize;
use serde_json::Value;
use std::{
    fmt,
    sync::atomic::{AtomicU64, Ordering},
};

/// The most characters a prompt's text may have once it is made plain.
pub const LONGEST_PROMPT_TEXT: usize = 1_000;

/// The most characters the address of a `show` may have.
pub const LONGEST_PROMPT_URL: usize = 2_048;

/// The most characters the code of a `show` may have.
pub const LONGEST_PROMPT_CODE: usize = 64;

/// The most characters the line a user gives an `ask` may have.
pub const LONGEST_ANSWER: usize = 4_096;

/// The host's name for one prompt. No two prompts of one climon2 process
/// share one, whichever plugins sent them, so a reply meant for one prompt
/// is never taken for another.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct PromptNumber(u64);

/// The number the next prompt of this process gets.
static NEXT: AtomicU64 = AtomicU64::new(1);

impl PromptNumber {
    fn next() -> Self {
        Self(NEXT.fetch_add(1, Ordering::Relaxed))
    }
}

/// A prompt that waits for its user. Only a host makes one, from what its
/// plugin sent and it has checked.
#[derive(Clone, Eq, PartialEq)]
pub struct Prompt {
    number: PromptNumber,
    plugin: PluginName,
    text: String,
    kind: PromptKind,
}

/// What a prompt wants of its user.
#[derive(Clone, Eq, PartialEq)]
pub enum PromptKind {
    /// `show`: to read it and dismiss it.
    Show {
        /// An `https` address to open in a browser, in printable ASCII.
        /// climon2 shows it and never opens it.
        url: Option<String>,
        /// A code to type at that address, in printable ASCII.
        code: Option<String>,
    },
    /// `ask`: one line of text.
    Ask {
        /// Whether what the user types is to stay unseen on the screen.
        hidden: bool,
    },
}

impl Prompt {
    pub fn number(&self) -> PromptNumber {
        self.number
    }

    /// The plugin whose words these are. Every surface says so.
    pub fn plugin(&self) -> &PluginName {
        &self.plugin
    }

    /// The line every surface draws above a prompt (#938, item 20). It is
    /// climon2's own; nothing a plugin sends can stand before it.
    pub fn heading(&self) -> String {
        let plugin = &self.plugin;
        format!("From the transport plugin {plugin}, not from climon2:")
    }

    /// The plugin's words, as one paragraph: at most
    /// [`LONGEST_PROMPT_TEXT`] characters, with no line break, no control
    /// character and none that is unseen or turns the direction of text.
    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn kind(&self) -> &PromptKind {
        &self.kind
    }
}

/// A prompt may carry a sign-in address or code, which belong on no
/// surface but the one its user opens: a debug print holds none of its
/// words.
impl fmt::Debug for Prompt {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { number, plugin, .. } = self;
        write!(formatter, "Prompt({}, {plugin}, {:?})", number.0, self.kind)
    }
}

impl fmt::Debug for PromptKind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Show { .. } => "show",
            Self::Ask { .. } => "ask",
        })
    }
}

/// The line a user gave an `ask`. It is a secret: it can be made and handed
/// to [`Host::answer`], and neither read back, copied nor printed.
pub struct Answer(String);

impl Answer {
    /// The first line of `typed`, without its line ending. There is no
    /// answer in more than [`LONGEST_ANSWER`] characters.
    pub fn line(typed: &str) -> Option<Self> {
        let line = typed.split(['\n', '\r']).next().unwrap_or_default();
        let fits = line.chars().count() <= LONGEST_ANSWER;
        fits.then(|| Self(line.to_owned()))
    }
}

impl fmt::Debug for Answer {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Answer(not shown)")
    }
}

/// What the user did with a prompt.
#[derive(Debug)]
pub enum Reply {
    /// Read a `show` and dismissed it.
    Dismissed,
    /// Gave an `ask` its line.
    Line(Answer),
    /// Backed out of either: the plugin is answered `cancelled`.
    Cancelled,
}

/// A prompt as the host holds it: with the id the plugin gave its request.
struct Open {
    id: Id,
    prompt: Prompt,
}

/// One plugin's prompts: never more than the one that is open.
#[derive(Default)]
pub(super) struct Prompts {
    open: Option<Open>,
    /// Whether the host has nowhere to show a prompt.
    unsupported: bool,
}

/// The host's error answer to a prompt: JSON-RPC's number, a code of the
/// closed list and the host's own words.
type Refusal = (i64, Code, &'static str);

/// JSON-RPC's number for an error it has no number for.
const OTHER: i64 = -32000;

/// JSON-RPC's own number for "invalid params".
const INVALID: i64 = -32602;

const UNSUPPORTED: Refusal = (
    OTHER,
    Code::Unsupported,
    "this climon2 has nowhere to show a prompt",
);
const SECOND: Refusal = (OTHER, Code::NotReady, "a prompt of this plugin is open");
const CANCELLED: Refusal = (OTHER, Code::Cancelled, "the user backed out");
const WITHDRAWN: Refusal = (OTHER, Code::Cancelled, "the plugin withdrew the prompt");

const BAD_TEXT: &str = "text must be a string of 1 to 1000 characters";
const BAD_URL: &str = "url must be an https address with a host name, in printable ASCII";
const BAD_CODE: &str = "code must be 1 to 64 printable ASCII characters";
const BAD_HIDDEN: &str = "hidden must be true or false";

/// What `show` answers when it is dismissed.
#[derive(Serialize)]
struct Dismissed {}

/// What `ask` answers.
#[derive(Serialize)]
struct Line<'a> {
    answer: &'a str,
}

impl Prompts {
    /// Whether a prompt may open now, or what its plugin is answered.
    fn free(&self) -> Result<(), Refusal> {
        if self.unsupported {
            return Err(UNSUPPORTED);
        }
        self.open.as_ref().map_or(Ok(()), |_| Err(SECOND))
    }

    /// The line that hands `reply` to the plugin, if the prompt `to` is the
    /// one open and `reply` is one its kind takes.
    fn line(&self, to: PromptNumber, reply: &Reply) -> Option<String> {
        let open = self.open.as_ref();
        open.filter(|open| open.prompt.number == to)
            .and_then(|open| open.handing(reply))
    }
}

impl Open {
    /// The line that answers this prompt with `reply`, if its kind takes
    /// that reply.
    fn handing(&self, reply: &Reply) -> Option<String> {
        match (reply, &self.prompt.kind) {
            (Reply::Dismissed, PromptKind::Show { .. }) => {
                Some(envelope::result(self.id, &Dismissed {}))
            }
            (Reply::Line(Answer(answer)), PromptKind::Ask { .. }) => {
                Some(envelope::result(self.id, &Line { answer }))
            }
            (Reply::Cancelled, _) => Some(refused(self.id, CANCELLED)),
            _ => None,
        }
    }
}

fn refused(id: Id, (number, code, message): Refusal) -> String {
    envelope::refusal(id, number, message, code)
}

impl<P: Pipes> Host<P> {
    /// The prompt that waits for this plugin's user, if one does. A plugin
    /// has one at most, and one that is not loaded has none.
    pub fn prompt(&self) -> Option<&Prompt> {
        let open = self.prompts.open.as_ref();
        open.filter(|_| self.prompting()).map(|open| &open.prompt)
    }

    /// Hands the plugin its user's `reply` to the prompt `to`, which is
    /// then over. An [`Answer`] goes to this plugin and nowhere else.
    ///
    /// Whether the plugin was handed it. It is not when `to` is no longer
    /// this plugin's open prompt, or `reply` is not one the prompt's kind
    /// takes; the prompt then stays as it was and the reply is dropped.
    #[must_use]
    pub fn answer(&mut self, to: PromptNumber, reply: Reply) -> bool {
        let line = self.prompt().and(self.prompts.line(to, &reply));
        line.is_some_and(|line| self.close(&line))
    }

    /// This host has nowhere to show a prompt: every prompt of the plugin,
    /// one that is open among them, is answered `unsupported` at once, and
    /// none ever waits.
    pub fn cannot_prompt(&mut self) {
        self.prompts.unsupported = true;
        if let Some(id) = self
            .prompt()
            .and(self.prompts.open.as_ref().map(|open| open.id))
        {
            self.close(&refused(id, UNSUPPORTED));
        }
    }

    /// Ends the open prompt by writing `line`, the answer to it.
    fn close(&mut self, line: &str) -> bool {
        self.prompts.open = None;
        self.write(line);
        true
    }

    /// A request of the plugin's: `show` or `ask` opens a prompt or is
    /// answered with an error, and any other is one the host does not know.
    pub(super) fn prompted(&mut self, id: Id, method: &str, params: &Value) -> Option<Event> {
        let Some(kind) = kind(method, params) else {
            self.write(&envelope::not_found(id));
            return None;
        };
        match self.checked(kind, params) {
            Ok(prompt) => {
                let number = prompt.number;
                self.prompts.open = Some(Open { id, prompt });
                Some(Event::Prompted(number))
            }
            Err(refusal) => {
                self.write(&refused(id, refusal));
                None
            }
        }
    }

    /// The prompt to open for a request of `kind`, or the error it gets.
    fn checked(
        &self,
        kind: Result<PromptKind, &'static str>,
        params: &Value,
    ) -> Result<Prompt, Refusal> {
        self.prompts.free()?;
        let invalid = |message| (INVALID, Code::Internal, message);
        Ok(Prompt {
            kind: kind.map_err(invalid)?,
            text: text(params).map_err(invalid)?,
            plugin: self.started.name.clone(),
            number: PromptNumber::next(),
        })
    }

    /// A notification other than `state`: `ready`, or `prompt-done`, which
    /// withdraws the open prompt. Its request is answered `cancelled`, so
    /// that every request has had one answer.
    pub(super) fn signalled(&mut self, method: &str) -> Option<Event> {
        match method {
            "ready" => self.ready(),
            "prompt-done" => {
                let open = self.prompts.open.take()?;
                self.write(&refused(open.id, WITHDRAWN));
                Some(Event::Unprompted(open.prompt.number))
            }
            _ => None,
        }
    }

    /// A plugin that is no longer loaded has no prompt: the one it had
    /// open is dropped, and nothing answers it.
    pub(super) fn end_prompt(&mut self, events: &mut Vec<Event>) {
        if self.prompting() {
            return;
        }
        let open = self.prompts.open.take();
        events.extend(open.map(|open| Event::Unprompted(open.prompt.number)));
    }

    /// Only a loaded plugin prompts.
    fn prompting(&self) -> bool {
        matches!(self.state, State::Loaded(_))
    }
}

/// What the prompt `method` names wants, read from `params`. A method
/// that is no prompt gives none.
fn kind(method: &str, params: &Value) -> Option<Result<PromptKind, &'static str>> {
    match method {
        "show" => Some(show(params)),
        "ask" => Some(ask(params)),
        _ => None,
    }
}

fn show(params: &Value) -> Result<PromptKind, &'static str> {
    Ok(PromptKind::Show {
        url: optional(params.get("url"), url).ok_or(BAD_URL)?,
        code: optional(params.get("code"), code).ok_or(BAD_CODE)?,
    })
}

fn ask(params: &Value) -> Result<PromptKind, &'static str> {
    let hidden = params.get("hidden").and_then(Value::as_bool);
    Ok(PromptKind::Ask {
        hidden: hidden.ok_or(BAD_HIDDEN)?,
    })
}

/// A field a `show` may leave out or set to null. One that is there is
/// kept only if `read` takes it: there is none to give otherwise.
fn optional(given: Option<&Value>, read: fn(&str) -> Option<String>) -> Option<Option<String>> {
    match given {
        None | Some(Value::Null) => Some(None),
        Some(given) => given.as_str().and_then(read).map(Some),
    }
}

const HTTPS: &str = "https://";

/// The host of an address ends where its path, query or fragment begins.
const AFTER_HOST: [char; 3] = ['/', '?', '#'];

/// An `https` address the user is to open: printable ASCII, and before its
/// path a host name with an optional port and nothing else, so that the
/// host a user reads is the host a browser goes to.
fn url(given: &str) -> Option<String> {
    let printable = given.bytes().all(|byte| byte.is_ascii_graphic());
    let fits = given.len() <= LONGEST_PROMPT_URL;
    let host = given.strip_prefix(HTTPS)?.split(AFTER_HOST).next();
    let named = WebAddress::read(&format!("{HTTPS}{}", host.unwrap_or_default()));
    (printable && fits && named.is_some()).then(|| given.to_owned())
}

fn code(given: &str) -> Option<String> {
    let fits = (1..=LONGEST_PROMPT_CODE).contains(&given.len());
    let printable = given.bytes().all(|byte| byte.is_ascii_graphic());
    (fits && printable).then(|| given.to_owned())
}

/// The text every prompt carries, made plain. One that is missing, empty
/// or too long is refused whole: a question cut short is not the question
/// its plugin asked.
fn text(params: &Value) -> Result<String, &'static str> {
    let given = params.get("text").and_then(Value::as_str);
    let text = plain(given.ok_or(BAD_TEXT)?);
    let fits = (1..=LONGEST_PROMPT_TEXT).contains(&text.chars().count());
    fits.then_some(text).ok_or(BAD_TEXT)
}

/// A plugin's `words` as one paragraph: each run of white space and line
/// breaks is one space, and no character is a control character, unseen,
/// or one that turns the direction of text.
fn plain(words: &str) -> String {
    let spaced = words.chars().map(|character| {
        if character.is_whitespace() {
            ' '
        } else {
            character
        }
    });
    let seen: String = spaced.filter(|character| !unseen(*character)).collect();
    let words: Vec<&str> = seen.split(' ').filter(|word| !word.is_empty()).collect();
    words.join(" ")
}

/// The characters, other than control characters, that draw nothing or
/// change how the text around them is drawn, as inclusive ranges.
const UNSEEN: [(char, char); 10] = [
    ('\u{ad}', '\u{ad}'),
    ('\u{61c}', '\u{61c}'),
    ('\u{180b}', '\u{180f}'),
    ('\u{200b}', '\u{200b}'),
    ('\u{200e}', '\u{200f}'),
    ('\u{202a}', '\u{202e}'),
    ('\u{2060}', '\u{206f}'),
    ('\u{feff}', '\u{feff}'),
    ('\u{fff9}', '\u{fffb}'),
    ('\u{e0000}', '\u{e007f}'),
];

fn unseen(character: char) -> bool {
    let within = |(first, last): &(char, char)| (*first..=*last).contains(&character);
    character.is_control() || UNSEEN.iter().any(within)
}
