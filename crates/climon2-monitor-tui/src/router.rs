//! The input router (spec #73, "Input router"; #109): pure, with no I/O. It
//! classifies raw host bytes into keys, prefix actions and the terminal
//! events that bypass them, and never translates a key into a lossy event:
//! a key that reaches an application is its host bytes, re-encoded only for
//! the application's cursor and keypad modes.
//!
//! Classification never depends on how the host splits its reads, and no
//! timer is involved: a sequence waits for its next byte whatever read
//! brings it. A lone Escape, which also begins every sequence, waits for
//! the byte after it too (owner decision on #109): `[`, `O`, `]`, `P`, `_`
//! or `^` begins a sequence, and anything else makes it a bare Escape
//! followed by that key. So in the selector and the key introduction
//! Escape takes effect when the next key arrives. A lone Escape bound for an
//! application is instead released to it at once ([`Router::release`]):
//! applications do their own Escape timing, and the rest of a sequence that
//! follows goes after it.
use crate::{
    keys::decode,
    mouse::{self, Mouse},
    palette::{self, Reply},
};
use climon2_core::keys::ControlKey;
use climon2_monitor::{
    command::{Command, KeyMode, Keymap, Resolved},
    view::Modes,
};

/// A key, as the host sent it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Key {
    /// A bare Escape.
    Escape,
    /// An unmodified cursor key, by its final byte: A, B, C or D, or H or F
    /// (Home and End). It is sent as each application's cursor mode expects.
    Cursor(u8),
    /// An application keypad key (`ESC O` and its final byte). It is sent as
    /// each application's keypad mode expects.
    Keypad(u8),
    /// Any other key, exactly as the host sent it.
    Bytes(Vec<u8>),
}

/// What host input means.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Routed {
    /// A key that runs a command, as the command registry resolves it in
    /// the key mode (#851).
    Command(Command),
    /// A key for the session: outside a prefix, after one in its place
    /// (Direct mode's prefix and a command's Ctrl key), or the one literal
    /// prefix a doubled prefix is.
    Key(Key),
    /// The prefix byte and a key that runs no command: an application
    /// receives both, a modal neither.
    Unknown(u8, Key),
    /// The rest of a key whose Escape was released to the application
    /// before the rest arrived: an application receives the key without its
    /// leading Escape, a modal nothing.
    Rest(Key),
    /// Part of a bracketed paste, as one read brought it.
    Paste(Pasted),
    /// A mouse report.
    Mouse(Mouse),
    /// The host's focus report: true when it gained focus.
    Focus(bool),
    /// A colour the host reported, in its reply to a colour query (#848).
    Colour(Reply),
}

/// Part of a bracketed paste: data, never keys.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Pasted {
    pub(crate) begin: Begin,
    /// The pasted bytes, exactly; bytes that may begin the end marker wait
    /// for the bytes after them.
    pub(crate) bytes: Vec<u8>,
    /// The end marker ends the paste here.
    pub(crate) ends: bool,
}

/// Whether a paste begins with this part.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Begin {
    /// It began in an earlier part.
    Continued,
    Started,
    /// It began after a pending prefix, which it discarded: an application
    /// receives that prefix once, a modal nothing.
    Prefixed(u8),
}

impl Begin {
    /// The prefix this paste discarded, if it did.
    pub(crate) fn prefix(self) -> Option<u8> {
        match self {
            Self::Prefixed(prefix) => Some(prefix),
            Self::Continued | Self::Started => None,
        }
    }
}

/// Classifies host input, however the host splits its reads.
pub(crate) struct Router {
    prefix: u8,
    /// Each command's keys, which say what a key does.
    keymap: Keymap,
    mode: KeyMode,
    /// A lone prefix waits for the key after it.
    pending: bool,
    scan: Scan,
    /// The Escape that began the current sequence already reached the
    /// application.
    released: bool,
}

/// Where the host's bytes stand.
#[derive(Debug, Default)]
enum Scan {
    #[default]
    Ground,
    /// A lone Escape: the next byte decides.
    Escape,
    /// A control sequence after `ESC` and its introducer (`[` or `O`): its
    /// bytes so far, or none while an overlong one is skipped.
    Sequence(u8, Option<Vec<u8>>),
    /// Data until its end: never keys.
    Data(Data),
}

/// Data the host sends between markers.
#[derive(Debug)]
enum Data {
    /// An OSC, DCS, APC or PM string, which only a host reply sends: true
    /// just after an Escape inside it, and an OSC string's bytes so far, or
    /// none for another string or one too long for a colour reply.
    Text(bool, Option<Vec<u8>>),
    /// A bracketed paste, until its end marker: the pasted bytes that may
    /// begin it.
    Paste(Vec<u8>),
}

/// What the scan finds.
#[derive(Debug, Eq, PartialEq)]
enum Token {
    Key(Key),
    Pasted(Pasted),
    /// What a key whose Escape was released already, or a report, means.
    Through(Routed),
}

const ESC: u8 = 0x1b;
const BEL: u8 = 0x07;
/// No key's control sequence is longer; a longer one is skipped through its
/// final byte, never forwarded.
const SEQUENCE_BYTES: usize = 64;
/// No colour reply's string is longer (`4;255;rgb:ffff/ffff/ffff`); a
/// longer one is still swallowed, unread.
const REPLY_BYTES: usize = 64;
const PASTE_START: &[u8] = b"200~";
pub(crate) const PASTE_END: &[u8] = b"\x1b[201~";
/// The final bytes of the cursor keys that DECCKM changes.
const CURSOR: &[u8] = b"ABCDHF";
/// Each application keypad key's final byte, and what the key sends in
/// numeric keypad mode.
const KEYPAD: [(u8, u8); 18] = [
    (b'p', b'0'),
    (b'q', b'1'),
    (b'r', b'2'),
    (b's', b'3'),
    (b't', b'4'),
    (b'u', b'5'),
    (b'v', b'6'),
    (b'w', b'7'),
    (b'x', b'8'),
    (b'y', b'9'),
    (b'j', b'*'),
    (b'k', b'+'),
    (b'l', b','),
    (b'm', b'-'),
    (b'n', b'.'),
    (b'o', b'/'),
    (b'M', b'\r'),
    (b'X', b'='),
];
/// Control sequences that are never keys, by their bytes after `ESC [`: SGR
/// mouse reports and replies with a private marker, replies with an
/// intermediate byte or a reply's final byte (device attributes, status and
/// window reports) and a paste end without its start.
const BYPASS: [fn(&[u8]) -> bool; 4] = [
    |body| b"<=>?".contains(&body[0]),
    |body| body.iter().any(|byte| (0x20..=0x2f).contains(byte)),
    |body| body.last().is_some_and(|last| b"cnty".contains(last)),
    |body| body == b"201~",
];

impl Router {
    pub(crate) fn new(prefix: ControlKey, keymap: Keymap, mode: KeyMode) -> Self {
        Self {
            prefix: prefix.byte(),
            keymap,
            mode,
            pending: false,
            scan: Scan::Ground,
            released: false,
        }
    }

    /// What one host read means, in order.
    pub(crate) fn read(&mut self, bytes: &[u8]) -> Vec<Routed> {
        let mut tokens = Vec::new();
        for &byte in bytes {
            self.scan(byte, &mut tokens);
        }
        self.route(tokens)
    }

    /// The key mode the keys after this read are resolved in.
    pub(crate) fn switch(&mut self, mode: KeyMode) {
        self.mode = mode;
    }

    /// A target change (spec #73, "Target changes"): a pending prefix is
    /// discarded.
    pub(crate) fn retarget(&mut self) {
        self.pending = false;
    }

    /// After a read whose keys go to an application: a lone Escape it ended
    /// with is released to the application at once, unless it may be the
    /// prefix or a prefix's key. The byte after it still decides whether a
    /// sequence follows; if one does, only its rest is sent.
    pub(crate) fn release(&mut self) -> Option<Routed> {
        let lone = matches!(self.scan, Scan::Escape) && !self.released;
        let releasable = lone && !self.pending && self.prefix != ESC;
        self.released |= releasable;
        releasable.then_some(Routed::Key(Key::Escape))
    }

    fn route(&mut self, tokens: Vec<Token>) -> Vec<Routed> {
        tokens
            .into_iter()
            .filter_map(|token| self.token(token))
            .collect()
    }

    /// Reports never touch a pending prefix; a paste discards one.
    fn token(&mut self, token: Token) -> Option<Routed> {
        match token {
            Token::Key(key) => self.key(key),
            Token::Pasted(pasted) => Some(Routed::Paste(self.pasted_after(pasted))),
            Token::Through(routed) => Some(routed),
        }
    }

    /// A paste that begins after a pending prefix discards it: it is
    /// [`Begin::Prefixed`], and no prefix is pending after it.
    fn pasted_after(&mut self, mut pasted: Pasted) -> Pasted {
        if std::mem::take(&mut self.pending) {
            pasted.begin = Begin::Prefixed(self.prefix);
        }
        pasted
    }

    /// Applies the prefix and the key mode, as the registry resolves the
    /// key; a key it cannot name is no command's.
    fn key(&mut self, key: Key) -> Option<Routed> {
        let pending = std::mem::take(&mut self.pending);
        let resolved = decode(&key).map_or(
            [Resolved::Send, Resolved::SendPrefixed][usize::from(pending)],
            |decoded| self.keymap.resolve(self.mode, pending, decoded),
        );
        match resolved {
            Resolved::Await => {
                self.pending = true;
                None
            }
            Resolved::Run(command) => Some(Routed::Command(command)),
            Resolved::SendPrefixed => Some(Routed::Unknown(self.prefix, key)),
            Resolved::Send => Some(Routed::Key(self.literal(pending, key))),
        }
    }

    /// The key a session receives for `key`: a doubled prefix is one
    /// literal prefix, a bare Escape's byte when Ctrl+[ is the prefix.
    fn literal(&self, pending: bool, key: Key) -> Key {
        match key {
            Key::Escape if pending && self.prefix == ESC => Key::Bytes(vec![ESC]),
            key => key,
        }
    }

    fn scan(&mut self, byte: u8, tokens: &mut Vec<Token>) {
        match std::mem::take(&mut self.scan) {
            Scan::Ground => self.ground(byte, tokens),
            Scan::Escape => self.escaped(byte, tokens),
            Scan::Sequence(introducer, body) => self.sequence(introducer, body, byte, tokens),
            Scan::Data(data) => self.data(data, byte, tokens),
        }
    }

    /// A byte of a host reply's string or of a paste.
    fn data(&mut self, data: Data, byte: u8, tokens: &mut Vec<Token>) {
        match data {
            Data::Text(escaped, body) => self.text(escaped, body, byte, tokens),
            Data::Paste(held) => self.pasted(held, byte, tokens),
        }
    }

    fn ground(&mut self, byte: u8, tokens: &mut Vec<Token>) {
        if byte == ESC {
            self.scan = Scan::Escape;
        } else {
            tokens.push(Token::Key(Key::Bytes(vec![byte])));
        }
    }

    /// The byte after a lone Escape: a sequence's introducer, or the next
    /// key after a bare Escape (unless it was released already).
    fn escaped(&mut self, byte: u8, tokens: &mut Vec<Token>) {
        match byte {
            b'[' | b'O' => self.scan = Scan::Sequence(byte, Some(Vec::new())),
            b']' | b'P' | b'_' | b'^' => {
                self.released = false;
                let osc = (byte == b']').then(Vec::new);
                self.scan = Scan::Data(Data::Text(false, osc));
            }
            _ => {
                if !std::mem::take(&mut self.released) {
                    tokens.push(Token::Key(Key::Escape));
                }
                self.ground(byte, tokens);
            }
        }
    }

    /// A control or non-ASCII byte breaks a sequence: its bytes so far are a
    /// key, and the byte is read afresh.
    fn sequence(
        &mut self,
        introducer: u8,
        body: Option<Vec<u8>>,
        byte: u8,
        tokens: &mut Vec<Token>,
    ) {
        if !(0x20..=0x7e).contains(&byte) {
            let released = std::mem::take(&mut self.released);
            tokens.extend(body.map(|body| literal(introducer, &body, released)));
            return self.ground(byte, tokens);
        }
        let ends = introducer == b'O' || (0x40..=0x7e).contains(&byte);
        match body {
            Some(mut body) => {
                body.push(byte);
                self.grown(introducer, body, ends, tokens);
            }
            None => self.skipped(introducer, ends),
        }
    }

    /// An overlong sequence is skipped through its final byte.
    fn skipped(&mut self, introducer: u8, ends: bool) {
        if ends {
            self.released = false;
        } else {
            self.scan = Scan::Sequence(introducer, None);
        }
    }

    /// A sequence one byte longer: complete at its final byte, otherwise
    /// waiting for more unless it is now too long for any key.
    fn grown(&mut self, introducer: u8, body: Vec<u8>, ends: bool, tokens: &mut Vec<Token>) {
        if ends {
            return self.complete(introducer, &body, tokens);
        }
        let kept = (body.len() < SEQUENCE_BYTES).then_some(body);
        self.scan = Scan::Sequence(introducer, kept);
    }

    /// A complete sequence; a key whose Escape was released is only its rest.
    fn complete(&mut self, introducer: u8, body: &[u8], tokens: &mut Vec<Token>) {
        let token = if introducer == b'O' {
            Some(Token::Key(ss3(body[0])))
        } else {
            csi(body)
        };
        if matches!(token, Some(Token::Pasted(_))) {
            self.scan = Scan::Data(Data::Paste(Vec::new()));
        }
        let released = std::mem::take(&mut self.released);
        tokens.extend(token.map(|token| rest(token, released)));
    }

    /// A host reply's string ends at BEL or ST, giving the colour an OSC
    /// colour reply reports; an Escape followed by anything else begins a
    /// new sequence.
    fn text(&mut self, escaped: bool, body: Option<Vec<u8>>, byte: u8, tokens: &mut Vec<Token>) {
        match (escaped, byte) {
            (_, BEL) | (true, b'\\') => {
                let reply = body.as_deref().and_then(palette::reply);
                tokens.extend(reply.map(|reply| Token::Through(Routed::Colour(reply))));
            }
            (true, _) => self.escaped(byte, tokens),
            (false, ESC) => self.scan = Scan::Data(Data::Text(true, body)),
            (false, _) => {
                let body = body.filter(|body| body.len() < REPLY_BYTES);
                let body = body.map(|body| [body, vec![byte]].concat());
                self.scan = Scan::Data(Data::Text(false, body));
            }
        }
    }

    /// Pasted bytes are data until the end marker. Those that may begin it
    /// are held until the bytes after them decide; the rest join this
    /// read's part of the paste.
    fn pasted(&mut self, mut held: Vec<u8>, byte: u8, tokens: &mut Vec<Token>) {
        held.push(byte);
        if held == PASTE_END {
            return joined(tokens, &[], true);
        }
        let at = (0..held.len())
            .find(|&at| PASTE_END.starts_with(&held[at..]))
            .unwrap_or(held.len());
        joined(tokens, &held[..at], false);
        held.drain(..at);
        self.scan = Scan::Data(Data::Paste(held));
    }
}

/// Adds pasted `bytes`, and whether the paste `ends`, to this read's part
/// of the paste under way: the last token, or a new part of a paste that
/// began in an earlier read. Nothing to add adds no part.
fn joined(tokens: &mut Vec<Token>, bytes: &[u8], ends: bool) {
    if bytes.is_empty() && !ends {
        return;
    }
    match tokens.last_mut() {
        Some(Token::Pasted(part)) => {
            part.bytes.extend_from_slice(bytes);
            part.ends = ends;
        }
        _ => tokens.push(Token::Pasted(Pasted {
            begin: Begin::Continued,
            bytes: bytes.to_vec(),
            ends,
        })),
    }
}

/// A complete `ESC [` sequence: a paste's start, a mouse or focus report,
/// nothing for a sequence that bypasses keys, a cursor key, or any other
/// key as its bytes.
fn csi(body: &[u8]) -> Option<Token> {
    if let Some(report) = report(body) {
        return Some(report);
    }
    if BYPASS.iter().any(|bypasses| bypasses(body)) {
        return None;
    }
    let key = match body {
        [last] if CURSOR.contains(last) => Key::Cursor(*last),
        _ => Key::Bytes([&[ESC, b'['], body].concat()),
    };
    Some(Token::Key(key))
}

/// A paste's start, an SGR mouse report or a focus report.
fn report(body: &[u8]) -> Option<Token> {
    match body {
        PASTE_START => Some(Token::Pasted(Pasted {
            begin: Begin::Started,
            bytes: Vec::new(),
            ends: false,
        })),
        b"I" => Some(Token::Through(Routed::Focus(true))),
        b"O" => Some(Token::Through(Routed::Focus(false))),
        _ => mouse::sgr(body).map(|mouse| Token::Through(Routed::Mouse(mouse))),
    }
}

/// A complete `ESC O` key.
fn ss3(last: u8) -> Key {
    if CURSOR.contains(&last) {
        Key::Cursor(last)
    } else if KEYPAD.iter().any(|(key, _)| *key == last) {
        Key::Keypad(last)
    } else {
        Key::Bytes(vec![ESC, b'O', last])
    }
}

/// A broken sequence's bytes, as one key.
fn literal(introducer: u8, body: &[u8], released: bool) -> Token {
    rest(
        Token::Key(Key::Bytes([&[ESC, introducer], body].concat())),
        released,
    )
}

/// `token`, as only its rest when its Escape was released.
fn rest(token: Token, released: bool) -> Token {
    match token {
        Token::Key(key) if released => Token::Through(Routed::Rest(key)),
        token => token,
    }
}

impl Key {
    /// Appends the key as an application in `modes` expects it.
    pub(crate) fn encode(&self, modes: &Modes, out: &mut Vec<u8>) {
        match self {
            Self::Escape => out.push(ESC),
            Self::Cursor(last) => cursor(*last, modes.application_cursor_keys, out),
            Self::Keypad(last) => keypad(*last, modes.application_keypad, out),
            Self::Bytes(bytes) => out.extend_from_slice(bytes),
        }
    }
}

/// A cursor key as an application expects it: `ESC O` in application cursor
/// mode, otherwise `ESC [`.
fn cursor(last: u8, application: bool, out: &mut Vec<u8>) {
    let introducer = if application { b'O' } else { b'[' };
    out.extend_from_slice(&[ESC, introducer, last]);
}

/// An application keypad key as an application expects it: unchanged in
/// application keypad mode, otherwise what the key sends in numeric mode.
fn keypad(last: u8, application: bool, out: &mut Vec<u8>) {
    let numeric = KEYPAD
        .iter()
        .find(|(key, _)| *key == last)
        .map(|(_, numeric)| *numeric);
    match numeric.filter(|_| !application) {
        Some(numeric) => out.push(numeric),
        None => out.extend_from_slice(&[ESC, b'O', last]),
    }
}

impl Routed {
    /// Appends what an application in `modes` receives for this, if
    /// anything: every key, and the prefix with a key that runs no
    /// command.
    pub(crate) fn encode(&self, modes: &Modes, out: &mut Vec<u8>) {
        match self {
            Self::Command(_)
            | Self::Paste(_)
            | Self::Mouse(_)
            | Self::Focus(_)
            | Self::Colour(_) => {}
            Self::Key(key) => key.encode(modes, out),
            Self::Unknown(prefix, key) => {
                out.push(*prefix);
                key.encode(modes, out);
            }
            Self::Rest(key) => {
                let mut whole = Vec::new();
                key.encode(modes, &mut whole);
                let rest = whole.strip_prefix(&[ESC]).unwrap_or(&whole);
                out.extend_from_slice(rest);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Begin, Key, Pasted, Routed, Router};
    use crate::mouse::Mouse;
    use climon2_core::{
        config::tui::KeySettings,
        keys::{ControlKey, TakeControlKey},
    };
    use climon2_monitor::{
        command::{Command, ConsumerCommand, KeyMode, Keymap, LibraryCommand},
        view::{Modes, MouseEncoding, MouseReporting},
    };

    const fn consumer(command: ConsumerCommand) -> Routed {
        Routed::Command(Command::Consumer(command))
    }

    const fn library(command: LibraryCommand) -> Routed {
        Routed::Command(Command::Library(command))
    }

    const EXIT: Routed = consumer(ConsumerCommand::Exit);
    const JUMP: Routed = library(LibraryCommand::Jump);
    const LIST: Routed = consumer(ConsumerCommand::SessionsList);
    const HELP: Routed = consumer(ConsumerCommand::KeyBindings);
    const LINKS: Routed = consumer(ConsumerCommand::Links);
    const ESCAPE: Routed = Routed::Key(Key::Escape);

    fn moded(prefix: &str, mode: KeyMode) -> Router {
        let prefix = ControlKey::from_name(prefix).unwrap();
        let take = TakeControlKey::from_name("t").unwrap();
        let keymap = Keymap::new(prefix, take, &KeySettings::default());
        Router::new(prefix, keymap, mode)
    }

    fn router(prefix: &str) -> Router {
        moded(prefix, KeyMode::Direct)
    }

    fn bytes(bytes: &[u8]) -> Routed {
        Routed::Key(Key::Bytes(bytes.to_vec()))
    }

    fn typed(text: &[u8]) -> Vec<Routed> {
        text.iter().map(|byte| bytes(&[*byte])).collect()
    }

    fn modes(cursor: bool, keypad: bool) -> Modes {
        Modes {
            application_cursor_keys: cursor,
            application_keypad: keypad,
            bracketed_paste: false,
            mouse_reporting: MouseReporting::Off,
            mouse_encoding: MouseEncoding::Default,
            focus_reporting: false,
            alternate_scroll: false,
        }
    }

    /// What an application in `modes` receives for `routed`.
    fn sent(routed: &[Routed], modes: &Modes) -> Vec<u8> {
        let mut out = Vec::new();
        for routed in routed {
            routed.encode(modes, &mut out);
        }
        out
    }

    impl Router {
        /// Everything `reads` mean, read one after another.
        fn reads(&mut self, reads: &[&[u8]]) -> Vec<Routed> {
            reads.iter().flat_map(|read| self.read(read)).collect()
        }
    }

    fn pasted(begin: Begin, bytes: &[u8], ends: bool) -> Routed {
        Routed::Paste(Pasted {
            begin,
            bytes: bytes.to_vec(),
            ends,
        })
    }

    fn mouse(code: u16, column: u16, row: u16, released: bool) -> Routed {
        Routed::Mouse(Mouse {
            code,
            column,
            row,
            released,
        })
    }

    /// `routed` with each paste's parts joined into one, as a whole read
    /// would bring it.
    fn joined(routed: Vec<Routed>) -> Vec<Routed> {
        let mut joined: Vec<Routed> = Vec::new();
        for routed in routed {
            match (joined.last_mut(), routed) {
                (Some(Routed::Paste(whole)), Routed::Paste(part))
                    if part.begin == Begin::Continued =>
                {
                    whole.bytes.extend(part.bytes);
                    whole.ends = part.ends;
                }
                (_, routed) => joined.push(routed),
            }
        }
        joined
    }

    /// Every way to split `input` into two reads, and one read per byte.
    fn splits(input: &[u8]) -> Vec<Vec<&[u8]>> {
        let mut splits: Vec<Vec<&[u8]>> = (0..=input.len())
            .map(|at| vec![&input[..at], &input[at..]])
            .collect();
        splits.push(input.chunks(1).collect());
        splits
    }

    /// INP-01 (pure input-router supplement, amended by #851): the
    /// registry's prefix commands run after the prefix, with the default
    /// prefix and a custom one; only the configured prefix begins one, and
    /// Shift and a letter is another key, here bound to nothing.
    #[test]
    fn the_prefix_and_a_prefix_commands_key_run_the_command() {
        assert_eq!(
            router("Ctrl+]").read(b"\x1dg\x1dx\x1dj\x1dl\x1d?\x1dc"),
            [
                LIST,
                EXIT,
                JUMP,
                LINKS,
                HELP,
                consumer(ConsumerCommand::Colour)
            ]
        );
        assert_eq!(
            router("Ctrl+]").read(b"\x1dL"),
            [Routed::Unknown(0x1d, Key::Bytes(b"L".to_vec()))]
        );
        assert_eq!(router("Ctrl+B").read(b"\x02g\x02x"), [LIST, EXIT]);
        assert_eq!(router("Ctrl+B").read(b"\x1dx"), typed(b"\x1dx"));
    }

    /// KEY-01 (pure input-router supplement): in Direct mode a bound Ctrl or
    /// Alt key runs its command and after the prefix goes alone to the
    /// session; in Prefixed mode it goes to the session and after the
    /// prefix runs; a switch of mode applies to the next key.
    #[test]
    fn key_01_ctrl_and_alt_keys_follow_the_key_mode() {
        let drawer = consumer(ConsumerCommand::SessionsDrawer);
        let next = library(LibraryCommand::NextSession);
        let mut direct = router("Ctrl+]");
        assert_eq!(
            direct.read(b"\x13\x1b[1;3B"),
            [drawer.clone(), next.clone()]
        );
        assert_eq!(direct.read(b"\x1d\x13"), typed(b"\x13"));
        assert_eq!(direct.read(b"\x1d\x1b[1;3B"), [bytes(b"\x1b[1;3B")]);
        assert_eq!(direct.read(b"\x1d\x1b[B"), std::slice::from_ref(&next));
        let mut prefixed = moded("Ctrl+]", KeyMode::Prefixed);
        assert_eq!(prefixed.read(b"\x13"), typed(b"\x13"));
        assert_eq!(
            prefixed.read(b"\x1d\x13\x1d\x1b[1;3B"),
            [drawer.clone(), next]
        );
        prefixed.switch(KeyMode::Direct);
        assert_eq!(prefixed.read(b"\x13"), [drawer]);
    }

    /// INP-01 (pure input-router supplement): a doubled prefix is one literal
    /// prefix, and the key after it is an ordinary key again.
    #[test]
    fn a_doubled_prefix_is_one_literal_prefix() {
        assert_eq!(
            router("Ctrl+]").read(b"\x1d\x1dx\x1d\x1d\x1d\x1d"),
            typed(b"\x1dx\x1d\x1d")
        );
    }

    /// INP-01 (pure input-router supplement): an unknown suffix, including
    /// f, m, q, z, uppercase J, S, X, C, a Ctrl key bound to nothing (Ctrl+T),
    /// Escape and a whole cursor key bound to nothing, is the prefix and
    /// that key, never a command; the key after it is ordinary again.
    #[test]
    fn an_unknown_suffix_is_the_prefix_and_that_key() {
        let mut router = router("Ctrl+]");
        let unknown: Vec<_> = b"fmqzJSXC\x14 \r"
            .iter()
            .map(|byte| Routed::Unknown(0x1d, Key::Bytes(vec![*byte])))
            .collect();
        let read: Vec<u8> = b"fmqzJSXC\x14 \r"
            .iter()
            .flat_map(|byte| [0x1d, *byte])
            .collect();
        assert_eq!(router.read(&read), unknown);
        assert_eq!(
            router.read(b"\x1d\x1b[Cx"),
            [Routed::Unknown(0x1d, Key::Cursor(b'C')), bytes(b"x")]
        );
        assert_eq!(
            router.read(b"\x1d\x1bx"),
            [Routed::Unknown(0x1d, Key::Escape), bytes(b"x")]
        );
    }

    /// INP-01 (pure input-router supplement): a lone prefix waits for the key
    /// after it, and is never released to an application.
    #[test]
    fn a_lone_prefix_waits_indefinitely() {
        let mut router = router("Ctrl+]");
        assert_eq!(router.read(b"\x1d"), []);
        assert_eq!(router.release(), None);
        assert_eq!(router.read(b"x"), [EXIT]);
    }

    /// INP-02 (pure input-router supplement): prefixes, actions, keys,
    /// sequences, reports and pastes mean the same however the host splits
    /// its reads, down to one byte per read.
    #[test]
    fn every_split_of_the_reads_routes_identically() {
        let input: &[u8] = b"a\x1d\x1d\x1dg\x1b[A\x1bOB\x1b[1;5C\x1b[3~\x1bOP\x1bOp\x03\
            \x1b[<0;5;5M\x1b[I\x1b[?1;2c\x1b]11;rgb:0/0/0\x07\x1bP1$r0m\x1b\\\
            \x1b[200~\x1dx\x1b[201~\x1b\x1bx\x1dJ\xff\x00";
        let whole = router("Ctrl+]").read(input);
        assert_eq!(
            whole,
            [
                bytes(b"a"),
                bytes(b"\x1d"),
                LIST,
                Routed::Key(Key::Cursor(b'A')),
                Routed::Key(Key::Cursor(b'B')),
                bytes(b"\x1b[1;5C"),
                bytes(b"\x1b[3~"),
                bytes(b"\x1bOP"),
                Routed::Key(Key::Keypad(b'p')),
                bytes(b"\x03"),
                mouse(0, 5, 5, false),
                Routed::Focus(true),
                Routed::Colour(crate::palette::Reply {
                    slot: crate::palette::Slot::Background,
                    rgb: [0, 0, 0],
                }),
                pasted(Begin::Started, b"\x1dx", true),
                ESCAPE,
                ESCAPE,
                bytes(b"x"),
                Routed::Unknown(0x1d, Key::Bytes(b"J".to_vec())),
                bytes(b"\xff"),
                bytes(b"\x00"),
            ]
        );
        for reads in splits(input) {
            let routed = joined(router("Ctrl+]").reads(&reads));
            assert_eq!(routed, whole, "{reads:?}");
        }
    }

    /// INP-02 (pure input-router supplement): a cursor key split across two
    /// reads, after its Escape or after its introducer, is still one cursor
    /// key, never an Escape.
    #[test]
    fn a_split_cursor_key_is_never_an_escape() {
        let mut router = router("Ctrl+]");
        assert_eq!(router.read(b"\x1b"), []);
        assert_eq!(router.read(b"[B"), [Routed::Key(Key::Cursor(b'B'))]);
        assert_eq!(router.read(b"\x1b["), []);
        assert_eq!(router.read(b"A"), [Routed::Key(Key::Cursor(b'A'))]);
    }

    /// INP-02 (pure input-router supplement): Escape and a key in one read are
    /// Escape, then that key: identical to Alt and that key.
    #[test]
    fn escape_and_a_key_in_one_read_are_escape_then_that_key() {
        assert_eq!(router("Ctrl+]").read(b"\x1bx"), [ESCAPE, bytes(b"x")]);
        assert_eq!(router("Ctrl+]").read(b"\x1b\x1dx"), [ESCAPE, EXIT]);
    }

    /// INP-02 (pure input-router supplement): with no timer, a lone Escape
    /// waits for the byte after it: `[`, `O`, `]`, `P`, `_` or `^` begins a
    /// sequence, and any other byte makes it a bare Escape and then that
    /// key.
    #[test]
    fn a_lone_escape_waits_for_the_next_byte() {
        let mut router = router("Ctrl+]");
        assert_eq!(router.read(b"\x1b"), []);
        assert_eq!(router.read(b"q"), [ESCAPE, bytes(b"q")]);
        for introducer in [&b"]0;t\x07"[..], b"P1$r\x1b\\", b"_G\x07", b"^x\x07"] {
            assert_eq!(router.read(b"\x1b"), []);
            assert_eq!(router.read(introducer), [], "{introducer:?}");
        }
        assert_eq!(router.read(b"\x1b"), []);
        assert_eq!(router.read(b"\x1b"), [ESCAPE]);
        assert_eq!(router.read(b"OA"), [Routed::Key(Key::Cursor(b'A'))]);
    }

    /// INP-02 and COM-04 (pure input-router supplement): a lone Escape that
    /// ends a read bound for an application is released to it at once, once;
    /// the byte after it still decides, so a sequence's rest follows without
    /// a second Escape, encoded for the application's modes, and any other
    /// key follows alone. A lone prefix, a prefix's key and, with Ctrl+[ as
    /// the prefix, Escape itself are never released.
    #[test]
    fn a_lone_escape_for_an_application_is_released_at_once() {
        let mut router = router("Ctrl+]");
        assert_eq!(router.release(), None);
        assert_eq!(router.read(b"\x1b"), []);
        assert_eq!(router.release(), Some(ESCAPE));
        assert_eq!(router.release(), None);
        let rest = router.read(b"[A");
        assert_eq!(rest, [Routed::Rest(Key::Cursor(b'A'))]);
        assert_eq!(sent(&rest, &modes(true, false)), b"OA");
        assert_eq!(sent(&rest, &modes(false, false)), b"[A");
        assert_eq!(router.read(b"\x1b"), []);
        assert_eq!(router.release(), Some(ESCAPE));
        assert_eq!(router.read(b"x"), [bytes(b"x")]);
        assert_eq!(router.read(b"\x1b"), []);
        assert_eq!(router.release(), Some(ESCAPE));
        assert_eq!(
            router.read(b"[1\x03"),
            [Routed::Rest(Key::Bytes(b"\x1b[1".to_vec())), bytes(b"\x03")]
        );
        assert_eq!(router.read(b"\x1b"), []);
        assert_eq!(router.release(), Some(ESCAPE));
        assert_eq!(router.read(b"[<0;1;1M\x1b"), [mouse(0, 1, 1, false)]);
        assert_eq!(router.release(), Some(ESCAPE));
        assert_eq!(router.read(b"]0;t\x07\x1b"), []);
        assert_eq!(router.release(), Some(ESCAPE));
        let overlong = [&b"["[..], &[b'1'; 64], b"~\x1b"].concat();
        assert_eq!(router.read(&overlong), []);
        assert_eq!(router.release(), Some(ESCAPE));
        assert_eq!(router.read(b"\x1d"), []);
        assert_eq!(router.read(b"\x1b"), []);
        assert_eq!(router.release(), None);
        let mut escape = self::router("Ctrl+[");
        assert_eq!(escape.read(b"\x1b"), []);
        assert_eq!(escape.release(), None);
    }

    /// INP-02 (pure input-router supplement): what an application receives is
    /// the same for every split of the reads, even with a lone Escape at the
    /// end of a read released to it at once, in either cursor mode. (Its
    /// keypad is in application mode: a keypad key split after its released
    /// Escape cannot become a numeric key.)
    #[test]
    fn an_application_receives_the_same_bytes_for_every_split() {
        let input: &[u8] = b"a\x1b[A\x1bOB\x1bOp\x1b[1;5C\x1bx\x1b\x1b[3~\x1d\x1bq\x1b\x1dd\xff";
        for modes in [modes(false, true), modes(true, true)] {
            let whole = sent(&router("Ctrl+]").read(input), &modes);
            for reads in splits(input) {
                let mut router = router("Ctrl+]");
                let mut routed = Vec::new();
                for read in reads.iter() {
                    routed.extend(router.read(read));
                    routed.extend(router.release());
                }
                assert_eq!(sent(&routed, &modes), whole, "{reads:?}");
            }
        }
    }

    /// INP-02 (pure input-router supplement), with Ctrl+[ as the prefix: a
    /// bare Escape waits as the prefix, the legacy Alt+g, Alt+x, Alt+j and
    /// Alt+? encodings are the commands, a doubled Escape is one literal
    /// Escape (never a bare one), and cursor keys stay keys.
    #[test]
    fn with_escape_as_the_prefix_bare_escape_waits_and_alt_keys_are_actions() {
        let mut router = router("Ctrl+[");
        assert_eq!(
            router.read(b"\x1bg\x1bx\x1bj\x1b?"),
            [LIST, EXIT, JUMP, HELP]
        );
        assert_eq!(router.read(b"\x1b"), []);
        assert_eq!(router.release(), None);
        assert_eq!(router.read(b"x"), [EXIT]);
        assert_eq!(router.read(b"\x1b\x1b"), []);
        assert_eq!(router.read(b"q"), [bytes(b"\x1b"), bytes(b"q")]);
        assert_eq!(
            router.read(b"\x1b[A\x1bz"),
            [
                Routed::Key(Key::Cursor(b'A')),
                Routed::Unknown(0x1b, Key::Bytes(b"z".to_vec()))
            ]
        );
    }

    /// TRM-02 (pure input-router supplement): host replies (device
    /// attributes, status, mode and window reports, OSC, DCS and APC
    /// strings), a malformed SGR mouse report and a stray paste end never
    /// reach shortcuts or applications, and never complete or clear a
    /// pending prefix.
    #[test]
    fn replies_reports_and_pastes_are_never_keys() {
        let mut router = router("Ctrl+]");
        let bypassing: &[&[u8]] = &[
            b"\x1b[?62;22c",
            b"\x1b[>1;10;0c",
            b"\x1b[0n",
            b"\x1b[?1;2$y",
            b"\x1b[8;24;80t",
            b"\x1b]10;?\x07",
            b"\x1bP1$r0m\x1b\\",
            b"\x1b_Gi=1;OK\x1b\\",
            b"\x1b[<0;6M",
            b"\x1b[201~",
        ];
        for reply in bypassing {
            assert_eq!(router.read(reply), [], "{reply:?}");
            assert_eq!(router.read(b"\x1d"), []);
            assert_eq!(router.read(reply), [], "{reply:?}");
            assert_eq!(router.read(b"x"), [EXIT], "{reply:?}");
        }
    }

    /// CHR-09 (pure input-router supplement, #848): an OSC 4, 10 or 11
    /// colour reply, ended by BEL or ST and however the host splits it,
    /// gives its colour, never a key, and leaves a pending prefix pending;
    /// any other string, or one too long, gives nothing.
    #[test]
    fn colour_replies_give_their_colour() {
        use crate::palette::{Reply, Slot};
        let mut router = router("Ctrl+]");
        let bright_black = Routed::Colour(Reply {
            slot: Slot::Index(8),
            rgb: [0x80, 0x80, 0x80],
        });
        assert_eq!(
            router.read(b"\x1b]4;8;rgb:8080/8080/8080\x1b\\"),
            std::slice::from_ref(&bright_black)
        );
        assert_eq!(router.read(b"\x1d\x1b]4;8;rgb:80"), []);
        assert_eq!(router.read(b"80/8080/8080\x07"), [bright_black]);
        assert_eq!(router.read(b"x"), [EXIT]);
        let background = Routed::Colour(Reply {
            slot: Slot::Background,
            rgb: [0, 0, 0],
        });
        assert_eq!(
            router.read(b"\x1b]11;rgb:0/0/0\x07a"),
            [background, bytes(b"a")]
        );
        // A reply of the most bytes the router collects, 64 after `ESC ]`,
        // is read; one byte more is not.
        let zeros = |count| "0".repeat(count);
        let most = format!("\x1b]4;{}8;rgb:ffff/ffff/ffff\x07", zeros(42));
        let white = Routed::Colour(Reply {
            slot: Slot::Index(8),
            rgb: [0xff; 3],
        });
        assert_eq!(router.read(most.as_bytes()), [white]);
        let long = format!("\x1b]4;{}8;rgb:ffff/ffff/ffff\x07", zeros(43));
        for unread in [
            &b"\x1b]10;?\x07"[..],
            b"\x1b]0;4;8;rgb:0/0/0\x07",
            b"\x1bP4;8;rgb:0/0/0\x1b\\",
            b"\x1b_11;rgb:0/0/0\x1b\\",
            b"\x1b]11;rgb:0/0/0\x1b[A",
            long.as_bytes(),
        ] {
            let routed = router.read(unread);
            let coloured = routed
                .iter()
                .any(|routed| matches!(routed, Routed::Colour(_)));
            assert!(!coloured, "{unread:?}");
        }
    }

    /// INP-05 and FOC-01 (pure input-router supplement): SGR mouse reports
    /// and the host's focus reports are reports, never keys: they never
    /// complete or clear a pending prefix.
    #[test]
    fn mouse_and_focus_reports_never_complete_or_clear_a_pending_prefix() {
        let mut router = router("Ctrl+]");
        for (report, routed) in [
            (&b"\x1b[<0;6;7M"[..], mouse(0, 6, 7, false)),
            (b"\x1b[<35;6;7m", mouse(35, 6, 7, true)),
            (b"\x1b[I", Routed::Focus(true)),
            (b"\x1b[O", Routed::Focus(false)),
        ] {
            assert_eq!(router.read(report), std::slice::from_ref(&routed));
            assert_eq!(router.read(b"\x1d"), []);
            assert_eq!(router.read(report), [routed]);
            assert_eq!(router.read(b"x"), [EXIT], "{report:?}");
        }
    }

    /// INP-03 (pure input-router supplement): a paste is data, never keys,
    /// exactly as pasted, nested markers, prefixes, cursor keys and broken
    /// end markers included; only its end marker ends it. It discards a
    /// pending prefix, as [`Begin::Prefixed`], and leaves none pending.
    #[test]
    fn a_paste_discards_a_pending_prefix_and_leaves_none() {
        let mut router = router("Ctrl+]");
        assert_eq!(
            router.read(b"\x1d\x1b[200~x\x1b[201~x"),
            [pasted(Begin::Prefixed(0x1d), b"x", true), bytes(b"x")]
        );
        assert_eq!(
            router.read(b"\x1b[200~\x1d\x1b[201~x"),
            [pasted(Begin::Started, b"\x1d", true), bytes(b"x")]
        );
        assert_eq!(
            router.read(b"\x1b[200~\x1b[200~\x1b[20\x1b]x\x1dx\x1b[A\r\x1b[201~y"),
            [
                pasted(Begin::Started, b"\x1b[200~\x1b[20\x1b]x\x1dx\x1b[A\r", true),
                bytes(b"y")
            ]
        );
        let mut escape = self::router("Ctrl+[");
        assert_eq!(
            escape.read(b"\x1b\x1b[200~\x1b\x1b[201~\x1bx"),
            [pasted(Begin::Prefixed(0x1b), b"\x1b", true), EXIT]
        );
    }

    /// INP-03 (pure input-router supplement): each read brings its own part
    /// of a paste, and bytes that may begin the end marker wait for the
    /// bytes after them, so a part is exact whichever read the marker's
    /// pieces arrive in; a read holding only such bytes brings no part.
    #[test]
    fn each_read_brings_its_part_of_a_paste() {
        let mut router = router("Ctrl+]");
        assert_eq!(
            router.read(b"\x1b[200~ab\x1b[2"),
            [pasted(Begin::Started, b"ab", false)]
        );
        assert_eq!(router.read(b"01"), []);
        assert_eq!(
            router.read(b"~c"),
            [pasted(Begin::Continued, b"", true), bytes(b"c")]
        );
        assert_eq!(
            router.read(b"\x1b[200~"),
            [pasted(Begin::Started, b"", false)]
        );
        assert_eq!(
            router.read(b"\x1b[20x\x1b"),
            [pasted(Begin::Continued, b"\x1b[20x", false)]
        );
        assert_eq!(
            router.read(b"\x1b[201~"),
            [pasted(Begin::Continued, b"\x1b", true)]
        );
    }

    /// INP-03 (pure input-router supplement): pasted bytes, binary and
    /// broken end markers included, are exactly the same whichever way the
    /// host splits its reads, down to one byte per read.
    #[test]
    fn pasted_bytes_are_exact_however_reads_split() {
        let input: &[u8] = b"a\x1d\x1b[200~\x00\xff\x1b[201\x1b[20x\x1dx\x1b\x1b[201~b";
        let whole = router("Ctrl+]").read(input);
        assert_eq!(
            whole,
            [
                bytes(b"a"),
                pasted(
                    Begin::Prefixed(0x1d),
                    b"\x00\xff\x1b[201\x1b[20x\x1dx\x1b",
                    true
                ),
                bytes(b"b")
            ]
        );
        for reads in splits(input) {
            let routed = joined(router("Ctrl+]").reads(&reads));
            assert_eq!(routed, whole, "{reads:?}");
        }
    }

    /// INP-04 (pure input-router supplement): a target change discards a
    /// pending prefix, so the key after it is ordinary.
    #[test]
    fn a_target_change_discards_a_pending_prefix() {
        let mut router = router("Ctrl+]");
        assert_eq!(router.read(b"\x1d"), []);
        router.retarget();
        assert_eq!(router.read(b"x"), typed(b"x"));
        assert_eq!(router.read(b"\x1d"), []);
        assert_eq!(router.read(b"x"), [EXIT]);
    }

    /// INP-03 (pure input-router supplement): only the whole end marker
    /// ends a paste, the first paste or a later one: pasted text that
    /// begins like the marker without its Escape, or a pasted Escape
    /// straight before the marker, stays pasted.
    #[test]
    fn only_the_whole_end_marker_ends_a_paste() {
        let mut router = router("Ctrl+]");
        let paste = b"\x1b[200~[201~x\x1b\x1b[201~y";
        let routed = [pasted(Begin::Started, b"[201~x\x1b", true), bytes(b"y")];
        assert_eq!(router.read(paste), routed);
        assert_eq!(router.read(paste), routed);
    }

    /// INP-02 (pure input-router supplement): a sequence that a control
    /// byte breaks is its bytes so far, then that control; an Escape
    /// breaking a string starts a new sequence.
    #[test]
    fn a_broken_sequence_is_its_bytes() {
        assert_eq!(
            router("Ctrl+]").read(b"\x1b[1\x03\x1bO\x1dx"),
            [bytes(b"\x1b[1"), bytes(b"\x03"), bytes(b"\x1bO"), EXIT]
        );
        assert_eq!(
            router("Ctrl+]").read(b"\x1b]0;t\x1b[Bq"),
            [Routed::Key(Key::Cursor(b'B')), bytes(b"q")]
        );
    }

    /// INP-02 (pure input-router supplement): a control sequence longer than
    /// any key's is discarded at its final byte, at the limit and one past.
    #[test]
    fn an_overlong_sequence_is_discarded() {
        let at_limit = [&b"\x1b["[..], &[b'1'; 63], b"~"].concat();
        assert_eq!(router("Ctrl+]").read(&at_limit), [bytes(&at_limit)]);
        let past = [&b"\x1b["[..], &[b'1'; 64], b"~x"].concat();
        assert_eq!(router("Ctrl+]").read(&past), typed(b"x"));
    }

    /// INP-02 (pure input-router supplement): cursor keys follow the
    /// application's cursor mode, whichever form the host sent; modified
    /// cursor keys, function keys and everything else pass unchanged.
    #[test]
    fn cursor_keys_follow_the_application_cursor_mode() {
        let input = b"\x1b[A\x1bOB\x1b[C\x1bOD\x1b[H\x1bOF\x1b[1;2A\x1bOP\x1b[5~";
        let routed = router("Ctrl+]").read(input);
        assert_eq!(
            sent(&routed, &modes(false, false)),
            b"\x1b[A\x1b[B\x1b[C\x1b[D\x1b[H\x1b[F\x1b[1;2A\x1bOP\x1b[5~"
        );
        assert_eq!(
            sent(&routed, &modes(true, false)),
            b"\x1bOA\x1bOB\x1bOC\x1bOD\x1bOH\x1bOF\x1b[1;2A\x1bOP\x1b[5~"
        );
    }

    /// INP-02 (pure input-router supplement): application keypad keys follow
    /// the application's keypad mode: as sent in application mode, and as
    /// the digit, operator or Enter in numeric mode.
    #[test]
    fn keypad_keys_follow_the_application_keypad_mode() {
        let input = b"\x1bOp\x1bOq\x1bOr\x1bOs\x1bOt\x1bOu\x1bOv\x1bOw\x1bOx\x1bOy\
            \x1bOj\x1bOk\x1bOl\x1bOm\x1bOn\x1bOo\x1bOM\x1bOX";
        let routed = router("Ctrl+]").read(input);
        assert_eq!(sent(&routed, &modes(false, true)), input);
        assert_eq!(sent(&routed, &modes(false, false)), b"0123456789*+,-./\r=");
    }

    /// COM-04 and EXT-03 (pure input-router supplement): typed bytes reach an
    /// application exactly, NUL, Ctrl+C, invalid UTF-8 and all, with an
    /// unknown suffix as both its bytes and a doubled prefix as one.
    #[test]
    fn typed_bytes_reach_the_application_exactly() {
        let input = b"\x00\xff\x41\x03\xc3\x28\x1b\x1bx\x1dz\x1d\x1d\t\x7f\r";
        let routed = router("Ctrl+]").read(input);
        assert_eq!(
            sent(&routed, &modes(true, true)),
            b"\x00\xff\x41\x03\xc3\x28\x1b\x1bx\x1dz\x1d\t\x7f\r"
        );
        let actions = router("Ctrl+]").read(b"\x1dg\x1dj\x1d?");
        assert_eq!(sent(&actions, &modes(false, false)), b"");
    }
}
