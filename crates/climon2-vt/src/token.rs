//! The front filter's tokenizer. It mirrors the state machine of vte 0.15.0
//! (the parser inside `alacritty_terminal` 0.26.0) so that every token it
//! completes is exactly a unit the engine would act on, and holds partial
//! tokens across reads.

/// Largest control-string or CSI body kept; a longer token is dropped. An
/// OSC 0 or 2 title is the body after its `0;` or `2;`, so a title may
/// have this many bytes.
pub const MAX_BODY: usize = 4096;
/// Largest OSC 52 clipboard write body the session daemon's tokenizer
/// ([`Tokenizer::clipboard`]) keeps for a copy of up to `bytes` bytes (#476,
/// ADR 0023): the copy's base64 characters, with the usual body's room for
/// `52;` and the selection besides.
pub const fn clipboard_body(bytes: usize) -> usize {
    MAX_BODY + bytes.div_ceil(3) * 4
}
/// Introducer bytes held before a body (`ESC [`, `ESC ]`, `ESC P`, ...).
const LIMIT: usize = MAX_BODY + 2;
/// The beginning of an OSC 52 clipboard write.
const CLIPBOARD: &[u8] = b"\x1b]52;";
/// The beginnings of an OSC that sets the title, whose `0;` or `2;` does
/// not count against [`MAX_BODY`].
const TITLES: [&[u8]; 2] = [b"\x1b]0;", b"\x1b]2;"];
const ESC: u8 = 0x1B;
const ST: &[u8] = b"\x1b\\";

/// The kind of a complete token.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Printable text and C0 controls, never ending inside a UTF-8 sequence.
    Text,
    /// `ESC` with intermediates and a final byte.
    Escape,
    /// `ESC [` with parameters, intermediates and a final byte.
    Csi,
    /// `ESC ]`, always ending in BEL or ST.
    Osc,
    /// `ESC P`, always ending in ST (or 0x9C).
    Dcs,
    /// `ESC X`, `ESC ^` or `ESC _`, always ending in ST.
    Sos,
    /// A CSI or control string whose body exceeded [`MAX_BODY`]; it carries
    /// no bytes and must reach neither the engine nor a host.
    Oversized,
    /// An OSC 52 write whose body exceeded [`clipboard_body`] while its data
    /// stayed valid [`Base64`]. It carries only the write's selection, the
    /// bytes between `52;` and the next `;`, and like [`Kind::Oversized`]
    /// must reach neither the engine nor a host. Only
    /// [`Tokenizer::clipboard`] makes one.
    ClipboardOverflow,
}

/// One complete token. `bytes` are what the engine is fed: escape sequences
/// lose bytes the parser ignores but keep the C0 controls it executes where
/// they were, even before the introducer, and a control string the parser
/// ended without ST (by CAN, SUB or another escape) gains a synthetic ST.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    pub kind: Kind,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum State {
    #[default]
    Ground,
    Escape,
    EscInter,
    Csi,
    DcsEntry,
    DcsParam,
    DcsInter,
    DcsIgnore,
    DcsPass,
    Osc,
    Sos,
    StrEsc,
}

impl State {
    const fn bit(self) -> u16 {
        1 << self as u16
    }
}

const GROUND: u16 = State::Ground.bit();
const ESCAPE: u16 = State::Escape.bit();
const ESC_INTER: u16 = State::EscInter.bit();
const CSI: u16 = State::Csi.bit();
const DCS_ENTRY: u16 = State::DcsEntry.bit();
const DCS_PARAM: u16 = State::DcsParam.bit();
const DCS_INTER: u16 = State::DcsInter.bit();
const DCS_PASS: u16 = State::DcsPass.bit();
const OSC: u16 = State::Osc.bit();
const STR_ESC: u16 = State::StrEsc.bit();
const SEQUENCE: u16 = ESCAPE | ESC_INTER | CSI;
const STRING: u16 =
    DCS_ENTRY | DCS_PARAM | DCS_INTER | State::DcsIgnore.bit() | DCS_PASS | OSC | State::Sos.bit();

type Action = fn(&mut Tokenizer, u8, &mut Vec<Token>);

struct Rule {
    states: u16,
    lo: u8,
    hi: u8,
    action: Action,
    next: Option<State>,
    /// The kind the held sequence takes when this rule fires.
    kind: Option<Kind>,
}

const fn rule(states: u16, lo: u8, hi: u8, action: Action, next: Option<State>) -> Rule {
    Rule {
        states,
        lo,
        hi,
        action,
        next,
        kind: None,
    }
}

/// A byte after `ESC` that introduces a CSI or control string of `kind`; a
/// sequence without one is an escape sequence. The parser executes C0
/// controls between `ESC` and the introducer without leaving its escape
/// state, except CAN and SUB, which cancel the sequence, and ESC, which
/// restarts it.
const fn introducer(lo: u8, hi: u8, next: State, kind: Kind) -> Rule {
    Rule {
        kind: Some(kind),
        ..rule(ESCAPE, lo, hi, Tokenizer::hold, Some(next))
    }
}

/// Transitions in priority order; the first rule covering the state and byte
/// applies. Every state ends with a catch-all, so a rule always matches.
const RULES: &[Rule] = &[
    rule(
        GROUND,
        ESC,
        ESC,
        Tokenizer::begin_escape,
        Some(State::Escape),
    ),
    rule(GROUND, 0x00, 0xFF, Tokenizer::text, None),
    rule(SEQUENCE, 0x18, 0x18, Tokenizer::abort, Some(State::Ground)),
    rule(SEQUENCE, 0x1A, 0x1A, Tokenizer::abort, Some(State::Ground)),
    rule(SEQUENCE, ESC, ESC, Tokenizer::restart, Some(State::Escape)),
    rule(SEQUENCE, 0x00, 0x1F, Tokenizer::execute_sequence, None),
    rule(
        ESCAPE | ESC_INTER,
        0x20,
        0x2F,
        Tokenizer::hold,
        Some(State::EscInter),
    ),
    introducer(b'P', b'P', State::DcsEntry, Kind::Dcs),
    introducer(b'X', b'X', State::Sos, Kind::Sos),
    introducer(b'[', b'[', State::Csi, Kind::Csi),
    introducer(b']', b']', State::Osc, Kind::Osc),
    introducer(b'^', b'_', State::Sos, Kind::Sos),
    rule(
        ESCAPE | ESC_INTER,
        0x30,
        0x7E,
        Tokenizer::finish,
        Some(State::Ground),
    ),
    rule(CSI, 0x20, 0x3F, Tokenizer::hold, None),
    rule(CSI, 0x40, 0x7E, Tokenizer::finish, Some(State::Ground)),
    rule(SEQUENCE, 0x00, 0xFF, Tokenizer::ignore, None),
    rule(
        STRING,
        0x18,
        0x18,
        Tokenizer::cancel_string,
        Some(State::Ground),
    ),
    rule(
        STRING,
        0x1A,
        0x1A,
        Tokenizer::cancel_string,
        Some(State::Ground),
    ),
    rule(STRING, ESC, ESC, Tokenizer::ignore, Some(State::StrEsc)),
    rule(OSC, 0x07, 0x07, Tokenizer::finish, Some(State::Ground)),
    rule(DCS_PASS, 0x9C, 0x9C, Tokenizer::finish, Some(State::Ground)),
    rule(
        DCS_ENTRY | DCS_PARAM | DCS_INTER,
        0x40,
        0x7E,
        Tokenizer::hold,
        Some(State::DcsPass),
    ),
    rule(
        DCS_ENTRY | DCS_PARAM,
        0x20,
        0x2F,
        Tokenizer::hold,
        Some(State::DcsInter),
    ),
    rule(
        DCS_ENTRY,
        0x30,
        0x3F,
        Tokenizer::hold,
        Some(State::DcsParam),
    ),
    rule(
        DCS_PARAM | DCS_INTER,
        0x3C,
        0x3F,
        Tokenizer::hold,
        Some(State::DcsIgnore),
    ),
    rule(
        DCS_INTER,
        0x30,
        0x3B,
        Tokenizer::hold,
        Some(State::DcsIgnore),
    ),
    rule(STRING, 0x00, 0xFF, Tokenizer::hold, None),
    rule(
        STR_ESC,
        b'\\',
        b'\\',
        Tokenizer::terminate_string,
        Some(State::Ground),
    ),
    rule(STR_ESC, 0x00, 0xFF, Tokenizer::interrupt_string, None),
];

/// Splits PTY output into complete tokens, holding a partial token (at most
/// [`MAX_BODY`] plus its introducer, or an unfinished UTF-8 sequence) until
/// a later read completes it.
#[derive(Debug, Default)]
pub struct Tokenizer {
    state: State,
    held: Vec<u8>,
    /// The kind the held sequence's introducer gave it; none for an escape
    /// sequence.
    kind: Option<Kind>,
    oversized: bool,
    /// The body bytes an OSC 52 write may hold, where it has its own bound.
    clipboard: Option<usize>,
    /// An oversized OSC 52 write that may still be a clipboard overflow.
    overflow: Option<Overflow>,
}

/// An OSC 52 write past [`clipboard_body`]: its selection, and its data
/// checked as it streams, never held.
#[derive(Debug)]
struct Overflow {
    selection: Vec<u8>,
    data: Base64,
}

impl Tokenizer {
    pub fn new() -> Self {
        Self::default()
    }

    /// The session daemon's tokenizer, which holds an OSC 52 clipboard
    /// write of a copy of up to `bytes` bytes, a body of up to
    /// [`clipboard_body`], and reports a longer one whose data is valid
    /// base64 as a [`Kind::ClipboardOverflow`].
    pub fn clipboard(bytes: usize) -> Self {
        Self {
            clipboard: Some(clipboard_body(bytes)),
            ..Self::default()
        }
    }

    /// Consume one read and return every token it completed, in order.
    pub fn push(&mut self, input: &[u8]) -> Vec<Token> {
        let mut out = Vec::new();
        input.iter().for_each(|&byte| self.byte(byte, &mut out));
        self.emit_text(incomplete_utf8(&self.held), &mut out);
        out
    }

    /// The unfinished sequence or character held: pushed to a fresh
    /// tokenizer, it leaves that one to go on as this one does. The escape
    /// that may end a control string is told by the state alone. Of a token
    /// already past its bound only the bytes within it are given.
    pub(crate) fn unfinished(&self) -> Vec<u8> {
        let mut bytes = self.held.clone();
        if self.state == State::StrEsc {
            bytes.push(ESC);
        }
        bytes
    }

    fn byte(&mut self, byte: u8, out: &mut Vec<Token>) {
        let bit = self.state.bit();
        let rule = RULES
            .iter()
            .find(|rule| rule.states & bit != 0 && rule.lo <= byte && byte <= rule.hi)
            .expect("every state has a catch-all rule");
        (rule.action)(self, byte, out);
        self.state = rule.next.unwrap_or(self.state);
        self.kind = rule.kind.or(self.kind);
    }

    fn emit_text(&mut self, keep: usize, out: &mut Vec<Token>) {
        let ready = self.held.len().saturating_sub(keep);
        if self.state == State::Ground && ready > 0 {
            out.push(Token {
                kind: Kind::Text,
                bytes: self.held.drain(..ready).collect(),
            });
        }
    }

    fn text(&mut self, byte: u8, _: &mut Vec<Token>) {
        self.held.push(byte);
    }

    fn begin_escape(&mut self, byte: u8, out: &mut Vec<Token>) {
        self.emit_text(0, out);
        self.held.push(byte);
    }

    fn execute(&mut self, byte: u8, out: &mut Vec<Token>) {
        out.push(Token {
            kind: Kind::Text,
            bytes: vec![byte],
        });
    }

    fn execute_sequence(&mut self, byte: u8, _: &mut Vec<Token>) {
        self.oversized |= self.held.len() >= LIMIT;
        if !self.oversized {
            self.held.push(byte);
        }
    }

    /// The controls the parser executed inside an abandoned sequence, as one
    /// text token, so releasing thousands of them holds one buffer.
    fn flush_controls(&mut self, out: &mut Vec<Token>) {
        let controls: Vec<u8> = self
            .held
            .iter()
            .copied()
            .filter(|&held| executed(held))
            .collect();
        if !controls.is_empty() {
            out.push(Token {
                kind: Kind::Text,
                bytes: controls,
            });
        }
    }

    fn abort(&mut self, byte: u8, out: &mut Vec<Token>) {
        self.flush_controls(out);
        self.reset();
        self.execute(byte, out);
    }

    fn restart(&mut self, byte: u8, out: &mut Vec<Token>) {
        self.flush_controls(out);
        self.reset();
        self.held.push(byte);
    }

    fn ignore(&mut self, _: u8, _: &mut Vec<Token>) {}

    fn hold(&mut self, byte: u8, _: &mut Vec<Token>) {
        if !self.oversized && self.held.len() >= self.limit() {
            self.oversized = true;
            self.overflow = self.overflowing();
        }
        if self.oversized {
            self.overflowed(byte);
        } else {
            self.held.push(byte);
        }
    }

    /// A byte past the bound: checked if it belongs to a clipboard write's
    /// data, otherwise dropped.
    fn overflowed(&mut self, byte: u8) {
        if let Some(overflow) = &mut self.overflow {
            overflow.data.push(byte);
        }
    }

    /// The body bytes the held sequence may keep as an OSC 52 write with
    /// its own bound, if it is one.
    fn holds_clipboard(&self) -> Option<usize> {
        self.clipboard.filter(|_| self.held.starts_with(CLIPBOARD))
    }

    /// The bytes a held sequence may keep: its introducer and body, and a
    /// title's `0;` or `2;` besides, or a clipboard write's own bound.
    fn limit(&self) -> usize {
        if let Some(body) = self.holds_clipboard() {
            return body + 2;
        }
        let title = TITLES.iter().any(|title| self.held.starts_with(title));
        LIMIT + usize::from(title) * 2
    }

    /// The held clipboard write that just grew past its bound, unless its
    /// selection never ended: the data held so far is checked, and the rest
    /// will be as it streams.
    fn overflowing(&self) -> Option<Overflow> {
        let body = self
            .held
            .strip_prefix(CLIPBOARD)
            .filter(|_| self.holds_clipboard().is_some())?;
        let end = body.iter().position(|&byte| byte == b';')?;
        let mut data = Base64::default();
        body[end + 1..].iter().for_each(|&byte| data.push(byte));
        Some(Overflow {
            selection: body[..end].to_vec(),
            data,
        })
    }

    fn finish(&mut self, byte: u8, out: &mut Vec<Token>) {
        self.complete(&[byte], out);
    }

    fn terminate_string(&mut self, _: u8, out: &mut Vec<Token>) {
        self.complete(ST, out);
    }

    fn cancel_string(&mut self, byte: u8, out: &mut Vec<Token>) {
        self.complete(ST, out);
        self.execute(byte, out);
    }

    /// An ESC inside a control string ends it; the ESC begins a new escape
    /// sequence that consumes this byte.
    fn interrupt_string(&mut self, byte: u8, out: &mut Vec<Token>) {
        self.complete(ST, out);
        self.held.push(ESC);
        self.state = State::Escape;
        self.byte(byte, out);
    }

    fn complete(&mut self, tail: &[u8], out: &mut Vec<Token>) {
        let overflow = self
            .overflow
            .take()
            .filter(|overflow| overflow.data.valid());
        let token = if let Some(overflow) = overflow {
            Token {
                kind: Kind::ClipboardOverflow,
                bytes: overflow.selection,
            }
        } else if self.oversized {
            Token {
                kind: Kind::Oversized,
                bytes: Vec::new(),
            }
        } else {
            self.held.extend_from_slice(tail);
            Token {
                kind: self.kind.unwrap_or(Kind::Escape),
                bytes: std::mem::take(&mut self.held),
            }
        };
        out.push(token);
        self.reset();
    }

    fn reset(&mut self) {
        self.held.clear();
        self.kind = None;
        self.oversized = false;
        self.overflow = None;
    }
}

/// Checks base64 as it streams, by the session daemon's rule for every
/// base64 it decodes (OSC 99 and OSC 52): the standard alphabet, and padding
/// that is optional but never more than its last group needs. Nothing is
/// held, so a stream of any length is checked in constant space.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Base64 {
    /// How many data characters came, modulo 4.
    phase: u8,
    /// The last data character's value.
    last: u8,
    padding: u8,
    invalid: bool,
}

impl Base64 {
    pub fn push(&mut self, byte: u8) {
        match (value(byte), byte) {
            (Some(value), _) if self.padding == 0 => {
                self.phase = (self.phase + 1) % 4;
                self.last = value;
            }
            (None, b'=') => self.padding = self.padding.saturating_add(1),
            _ => self.invalid = true,
        }
    }

    /// Whether everything pushed so far decodes: no character outside the
    /// alphabet, no data after padding, no lone character in a group, unused
    /// low bits of a final partial group clear, and at most the padding that
    /// group needs.
    pub fn valid(&self) -> bool {
        let Some((padding, unused)) = GROUPS[usize::from(self.phase)] else {
            return false;
        };
        !self.invalid && self.padding <= padding && self.last & unused == 0
    }
}

/// By how many data characters a final group holds: the padding it may
/// take and the low bits of its last character that must be clear. A lone
/// character is no group.
const GROUPS: [Option<(u8, u8)>; 4] = [Some((0, 0)), None, Some((2, 0x0f)), Some((1, 0x03))];

/// The standard base64 alphabet, in value order.
const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// A standard base64 character's value.
fn value(byte: u8) -> Option<u8> {
    let position = ALPHABET.iter().position(|&known| known == byte)?;
    u8::try_from(position).ok()
}

/// A C0 control vte executes wherever it sits, in text or inside a
/// sequence; ESC instead begins a sequence.
pub(crate) fn executed(byte: u8) -> bool {
    byte < 0x20 && byte != ESC
}

/// LF, VT or FF, each of which vte executes as a line feed.
pub(crate) fn line_feed(byte: u8) -> bool {
    matches!(byte, 0x0a..=0x0c)
}

/// Length of an unfinished but so far valid UTF-8 sequence ending the text.
pub(crate) fn incomplete_utf8(text: &[u8]) -> usize {
    (text.len().saturating_sub(3)..text.len())
        .find(|&start| is_incomplete(&text[start..]))
        .map_or(0, |start| text.len() - start)
}

fn is_incomplete(bytes: &[u8]) -> bool {
    std::str::from_utf8(bytes)
        .err()
        .is_some_and(|error| error.valid_up_to() == 0 && error.error_len().is_none())
}
