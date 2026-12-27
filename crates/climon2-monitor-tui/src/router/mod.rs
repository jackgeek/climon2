//! The input router (spec #73, "Input router"; #109): pure, with no I/O. It
//! classifies raw host bytes into keys, prefix actions and the terminal
//! events that bypass them, and never translates a key into a lossy event:
//! a key that reaches an application is its host bytes, re-encoded only for
//! the application's cursor and keypad modes.
//!
//! A sequence waits for its next byte whatever read brings it, with no
//! timer. A lone Escape, which also begins every sequence, waits for the
//! byte after it too: `[`, `O`, `]`, `P`, `_` or `^` begins a sequence, and
//! anything else makes it a bare Escape followed by that key. Where nothing
//! comes for a moment, the interface, which has the clock, asks for it as
//! the Escape key ([`Router::lone`], owner decision on #2385), so Escape
//! closes a drawer or a dialog by itself. A lone Escape bound for an
//! application is instead released to it at once ([`Router::release`]):
//! applications do their own Escape timing, and the rest of a sequence that
//! follows goes after it. The host's reads end with an Escape only when no
//! more input waits behind it ([`crate::host`], #2316), so the Escape of a
//! sequence that has arrived is never released.
use crate::{
    click_paste::ClickPaste,
    keys::{decode, same_byte},
    mouse::Mouse,
    palette::Reply,
    queries::Answer,
};
use climon2_core::keys::ControlKey;
use climon2_monitor::command::{Command, KeyMode, Keymap, Resolved, Routing};

mod encode;
mod kitty;
mod scan;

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
    /// A key pressed alone that runs a command, and is also an element's
    /// own: inside that element its command has the key (ANN-04).
    Shared(Command, Key),
    /// A key for the session, pressed alone.
    Key(Key),
    /// A key the user sent on to the session: after the prefix in its place
    /// (Direct mode's prefix and a command's Ctrl key), the one literal
    /// prefix a doubled prefix is, or the key Send next key awaited. The
    /// session gets it even while the small sessions drawer has the focus
    /// (KEY-05); elsewhere it is a key as any other.
    Sent(Key),
    /// The prefix byte and a key that runs no command: an application
    /// receives both, a modal neither. Last, the key it names, decoded
    /// from the kitty keyboard protocol on a kitty host (#1503).
    Unknown(u8, Key, Option<climon2_monitor::command::Key>),
    /// Ctrl+Break, which has no byte: the console of the session taking
    /// input gets it (#2295). It runs no command and leaves a pending
    /// prefix pending, as the console event for it does.
    Break,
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
    /// An answer to one of the monitor's own queries (#854).
    Answer(Answer),
    /// A key the key bindings screen captures, as the host sent it, with
    /// the key it names, decoded from the kitty keyboard protocol on a
    /// kitty host (#853, #854).
    Captured(Key, Option<climon2_monitor::command::Key>),
}

impl Routed {
    /// A key for the session as one the user sent on to it; anything else
    /// as it is.
    fn sent_on(self) -> Self {
        match self {
            Self::Key(key) => Self::Sent(key),
            routed => routed,
        }
    }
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
    /// The library's routing rules: the key mode, each command's keys, a
    /// pending prefix and Send next key to session (#1321).
    routing: Routing,
    /// Every key goes on as the host sent it, running no command and
    /// starting no prefix: the key bindings screen captures one (#853).
    capturing: bool,
    scan: Scan,
    /// The Escape that began the current sequence already reached the
    /// application.
    released: bool,
    /// The host speaks the kitty keyboard protocol with the disambiguate
    /// flag the monitor pushed (#854).
    kitty: bool,
    /// The paste a host may make of a right-click that copied (#2048),
    /// which a lone Escape may begin.
    pub(crate) click_paste: ClickPaste,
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
    /// A key a kitty host told apart: the legacy key a session receives,
    /// and the key the registry resolves, if it names one.
    Enhanced(Key, Option<climon2_monitor::command::Key>),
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
            routing: Routing::new(keymap, mode),
            capturing: false,
            scan: Scan::Ground,
            released: false,
            kitty: false,
            click_paste: ClickPaste::default(),
        }
    }

    /// The kitty disambiguate flag is pushed: the keys after it are read
    /// as a kitty host sends them (#854).
    pub(crate) fn enhance(&mut self) {
        self.kitty = true;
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
        self.routing.switch(mode);
    }

    /// The keys after this read are resolved by `keymap` (#853).
    pub(crate) fn rebind(&mut self, keymap: Keymap) {
        self.routing.rebind(keymap);
    }

    /// While `capturing`, every key after this read goes on as the host
    /// sent it (#853).
    pub(crate) fn capture(&mut self, capturing: bool) {
        self.capturing = capturing;
        if capturing {
            self.routing.drop_prefix();
        }
    }

    /// Whether the prefix was pressed and the next key is awaited (KEY-15).
    pub(crate) fn waiting(&self) -> bool {
        self.routing.pending()
    }

    /// A target change (spec #73, "Target changes"): a pending prefix is
    /// discarded.
    pub(crate) fn retarget(&mut self) {
        self.routing.retarget();
    }

    /// Send next key to session (#852): the next key after this read goes
    /// to the session unchanged, whatever it is bound to. A target change
    /// or a paste first discards it, as it does a pending prefix.
    pub(crate) fn send_next(&mut self) {
        self.routing.send_next();
    }

    /// After a read whose keys go to an application: a lone Escape it ended
    /// with is released to the application at once, unless it may be the
    /// prefix or a prefix's key, or the host speaks the kitty protocol,
    /// whose Escape key is a sequence of its own, so a lone Escape byte
    /// always begins one. Nor is one that may begin the paste a host makes of
    /// a right-click (#2048). The byte after it still decides whether a
    /// sequence follows; if one does, only its rest is sent.
    pub(crate) fn release(&mut self) -> Option<Routed> {
        let releasable = self.lone_escape() && !self.routing.pending() && self.prefix != ESC;
        self.released |= releasable;
        releasable.then_some(Routed::Key(Key::Escape))
    }

    /// The lone Escape the reads so far end with, as the key it is once
    /// nothing has come after it for a while: the bytes after it are read
    /// afresh. One that may be more than a key waits on, as for
    /// [`Router::release`], but for a pending prefix, whose key it is.
    pub(crate) fn lone(&mut self) -> Option<Routed> {
        if !self.lone_escape() || self.prefix == ESC {
            return None;
        }
        self.scan = Scan::Ground;
        self.token(Token::Key(Key::Escape))
    }

    /// Whether the reads so far end with an Escape not yet released that
    /// begins no sequence the host is known to send.
    fn lone_escape(&self) -> bool {
        let unreleased = matches!(self.scan, Scan::Escape) && !self.released;
        unreleased && !self.kitty && !self.click_paste.awaited()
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
            Token::Key(key) => {
                let decoded = decode(&key);
                self.key(key, decoded)
            }
            Token::Enhanced(key, decoded) => self.key(key, decoded),
            Token::Pasted(pasted) => Some(Routed::Paste(self.pasted_after(pasted))),
            Token::Through(routed) => Some(routed),
        }
    }

    /// A paste that begins after a pending prefix discards it: it is
    /// [`Begin::Prefixed`], and no prefix is pending after it.
    fn pasted_after(&mut self, mut pasted: Pasted) -> Pasted {
        if self.routing.paste() {
            pasted.begin = Begin::Prefixed(self.prefix);
        }
        pasted
    }

    /// What `key` does as the library's routing resolves `decoded`, the
    /// key `key` names; a key it cannot name is no command's. A key the
    /// key bindings screen captures goes to it with the key it names.
    fn key(&mut self, key: Key, decoded: Option<climon2_monitor::command::Key>) -> Option<Routed> {
        let decoded = decoded.map(|decoded| self.or_prefix(decoded));
        if self.capturing {
            return Some(Routed::Captured(key, decoded));
        }
        let (resolved, completed, sent) = self.press(decoded);
        let routed = self.routed(resolved, completed, (key, decoded))?;
        Some(if sent { routed.sent_on() } else { routed })
    }

    /// `key`, or the prefix where Tab sends its byte: with `Ctrl+I` as the
    /// prefix, Tab is the prefix.
    fn or_prefix(&self, key: climon2_monitor::command::Key) -> climon2_monitor::command::Key {
        let prefix = ControlKey::from_byte(self.prefix).map(Into::into);
        same_byte(key)
            .filter(|same| Some(*same) == prefix)
            .unwrap_or(key)
    }

    /// What the library's routing makes of the key `decoded`, whether it
    /// followed a prefix, and whether the user sent it on to the session:
    /// after a prefix, or as the key Send next key awaited, which leaves a
    /// pending prefix pending.
    fn press(&mut self, decoded: Option<climon2_monitor::command::Key>) -> (Resolved, bool, bool) {
        let (pending, awaited) = (self.routing.pending(), self.routing.sending());
        let resolved = self.routing.press(decoded);
        let completed = pending && !self.routing.pending();
        (resolved, completed, completed || awaited)
    }

    /// `command` as `key`, named `decoded`, runs it: a key pressed alone may
    /// also be an element's own.
    fn run(
        &self,
        command: Command,
        completed: bool,
        (key, decoded): (Key, Option<climon2_monitor::command::Key>),
    ) -> Routed {
        let local = decoded.is_some_and(|key| self.routing.is_local(key));
        if local && !completed {
            Routed::Shared(command, key)
        } else {
            Routed::Command(command)
        }
    }

    /// What `key`, named `decoded`, means as `resolved`, `completed` when it
    /// followed a prefix.
    fn routed(
        &self,
        resolved: Resolved,
        completed: bool,
        (key, decoded): (Key, Option<climon2_monitor::command::Key>),
    ) -> Option<Routed> {
        match resolved {
            Resolved::Await => None,
            Resolved::Run(command) => Some(self.run(command, completed, (key, decoded))),
            Resolved::SendPrefixed => Some(Routed::Unknown(self.prefix, key, decoded)),
            Resolved::Send => Some(Routed::Key(self.literal(completed, key))),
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
}

#[cfg(test)]
mod tests {
    use super::{Begin, Key, Pasted, Routed, Router};
    use crate::mouse::Mouse;
    use climon2_core::keys::{ControlKey, TakeControlKey};
    use climon2_monitor::{
        command::{Command, ConsumerCommand, KeyMode, Keymap, LibraryCommand},
        view::{Modes, MouseEncoding, MouseReporting},
    };

    /// The generated key cases' replay (#1321).
    mod cases;

    pub(super) const fn consumer(command: ConsumerCommand) -> Routed {
        Routed::Command(Command::Consumer(command))
    }

    pub(super) const fn library(command: LibraryCommand) -> Routed {
        Routed::Command(Command::Library(command))
    }

    pub(super) const EXIT: Routed = consumer(ConsumerCommand::Exit);
    pub(super) const JUMP: Routed = library(LibraryCommand::Jump);
    pub(super) const LIST: Routed = consumer(ConsumerCommand::SessionsList);
    pub(super) const NOTE: Routed = consumer(ConsumerCommand::Note);
    pub(super) const HELP: Routed = consumer(ConsumerCommand::KeyBindings);
    pub(super) const LINKS: Routed = consumer(ConsumerCommand::Links);
    pub(super) const ESCAPE: Routed = Routed::Key(Key::Escape);

    /// The prefix byte and an unbound key a legacy host sent.
    pub(super) fn unbound(prefix: u8, key: Key) -> Routed {
        let named = crate::keys::decode(&key);
        Routed::Unknown(prefix, key, named)
    }

    pub(super) fn moded(prefix: &str, mode: KeyMode) -> Router {
        let prefix = ControlKey::from_name(prefix).unwrap();
        let take = TakeControlKey::from_name("t").unwrap();
        let keymap = Keymap::new(prefix, take);
        Router::new(prefix, keymap, mode)
    }

    pub(super) fn router(prefix: &str) -> Router {
        moded(prefix, KeyMode::Direct)
    }

    pub(super) fn bytes(bytes: &[u8]) -> Routed {
        Routed::Key(Key::Bytes(bytes.to_vec()))
    }

    pub(super) fn typed(text: &[u8]) -> Vec<Routed> {
        text.iter().map(|byte| bytes(&[*byte])).collect()
    }

    /// `key` sent on to the session after the prefix or by Send next key.
    pub(super) fn sent_on(key: &[u8]) -> Routed {
        Routed::Sent(Key::Bytes(key.to_vec()))
    }

    pub(super) fn modes(cursor: bool, keypad: bool) -> Modes {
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
    pub(super) fn sent(routed: &[Routed], modes: &Modes) -> Vec<u8> {
        let mut out = Vec::new();
        for routed in routed {
            routed.encode(modes, &mut out);
        }
        out
    }

    pub(super) fn pasted(begin: Begin, bytes: &[u8], ends: bool) -> Routed {
        Routed::Paste(Pasted {
            begin,
            bytes: bytes.to_vec(),
            ends,
        })
    }

    pub(super) fn mouse(code: u16, column: u16, row: u16, released: bool) -> Routed {
        Routed::Mouse(Mouse {
            code,
            column,
            row,
            released,
        })
    }

    /// `routed` with each paste's parts joined into one, as a whole read
    /// would bring it.
    pub(super) fn joined(routed: Vec<Routed>) -> Vec<Routed> {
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
    pub(super) fn splits(input: &[u8]) -> Vec<Vec<&[u8]>> {
        let mut splits: Vec<Vec<&[u8]>> = (0..=input.len())
            .map(|at| vec![&input[..at], &input[at..]])
            .collect();
        splits.push(input.chunks(1).collect());
        splits
    }

    /// KEY-09 (pure input-router supplement, #853): while the key bindings
    /// screen captures, every key, the prefix and a command's key
    /// included, goes on as the host sent it; afterwards keys run commands
    /// again, by the keymap it was last given.
    #[test]
    fn while_capturing_every_key_goes_on_as_sent() {
        let mut router = router("Ctrl+]");
        router.capture(true);
        let captured = |sent: &[u8], named| {
            let key = Some(climon2_monitor::command::Key::parse(named).unwrap());
            Routed::Captured(Key::Bytes(sent.to_vec()), key)
        };
        assert_eq!(
            router.read(b"\x1d\x10x"),
            [
                captured(b"\x1d", "Ctrl+]"),
                captured(b"\x10", "Ctrl+P"),
                captured(b"x", "X")
            ]
        );
        router.capture(false);
        assert_eq!(router.read(b"\x1dx"), [EXIT]);
        let prefix = ControlKey::from_name("Ctrl+]").unwrap();
        let take = TakeControlKey::from_name("t").unwrap();
        let saved = [(
            Command::Consumer(ConsumerCommand::Exit),
            vec![climon2_monitor::command::Key::parse("Q").unwrap()],
        )];
        router.rebind(Keymap::with_saved(prefix, take, &saved));
        assert_eq!(router.read(b"\x1dq"), [EXIT]);
    }

    /// The key bindings screen says after every key whether it captures:
    /// while it does not, a prefix read alone still begins a command with
    /// the next read's key; starting a capture discards it.
    #[test]
    fn a_pending_prefix_waits_out_a_capture_that_stays_off() {
        let mut router = router("Ctrl+]");
        assert_eq!(router.read(b"\x1d"), []);
        router.capture(false);
        assert_eq!(router.read(b"x"), [EXIT]);
        assert_eq!(router.read(b"\x1d"), []);
        router.capture(true);
        router.capture(false);
        assert_ne!(router.read(b"x"), [EXIT]);
    }

    /// INP-01 (pure input-router supplement, amended by #851): the
    /// registry's prefix commands run after the prefix, with the default
    /// prefix and a custom one; only the configured prefix begins one, and
    /// Shift and a letter is another key, here bound to nothing.
    #[test]
    fn the_prefix_and_a_prefix_commands_key_run_the_command() {
        assert_eq!(
            router("Ctrl+]").read(b"\x1d1\x1dx\x1dn\x1d2"),
            [
                consumer(ConsumerCommand::DirectMode),
                EXIT,
                NOTE,
                consumer(ConsumerCommand::PrefixedMode)
            ]
        );
        assert_eq!(
            router("Ctrl+]").read(b"\x1dL"),
            [unbound(0x1d, Key::Bytes(b"L".to_vec()))]
        );
        assert_eq!(router("Ctrl+B").read(b"\x02n\x02x"), [NOTE, EXIT]);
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
        assert_eq!(direct.read(b"\x1d\x13"), [sent_on(b"\x13")]);
        assert_eq!(direct.read(b"\x1d\x1b[1;3B"), [sent_on(b"\x1b[1;3B")]);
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

    /// KEY-11 and INP-01 (pure input-router supplement): the byte each
    /// default Ctrl key sends runs its command alone in Direct mode and
    /// after the prefix in Prefixed mode; the prefix then the key in Direct
    /// mode, and the key alone in Prefixed mode, go to the session.
    #[test]
    fn key_11_each_default_ctrl_key_runs_its_command_in_both_modes() {
        let ran = [
            JUMP,
            LINKS,
            HELP,
            LIST,
            consumer(ConsumerCommand::Annotations),
            consumer(ConsumerCommand::HideDrawers),
            consumer(ConsumerCommand::Delete),
            consumer(ConsumerCommand::Rename),
            consumer(ConsumerCommand::Colour),
            consumer(ConsumerCommand::Palette),
        ];
        // Ctrl+R alone is Revert field in the annotations editor.
        let mut pressed = ran.clone();
        pressed[7] = Routed::Shared(
            Command::Consumer(ConsumerCommand::Rename),
            Key::Bytes(vec![0x12]),
        );
        let alone = b"\x06\x0c\x02\x07\x05\x0f\x0b\x12\x15\x10";
        let prefixed: Vec<u8> = alone.iter().flat_map(|byte| [0x1d, *byte]).collect();
        let mut direct = router("Ctrl+]");
        assert_eq!(direct.read(alone), pressed);
        let on: Vec<Routed> = alone.iter().map(|byte| sent_on(&[*byte])).collect();
        assert_eq!(direct.read(&prefixed), on);
        let mut after = moded("Ctrl+]", KeyMode::Prefixed);
        assert_eq!(after.read(&prefixed), ran);
        assert_eq!(after.read(alone), typed(alone));
    }

    /// KEY-07 (pure input-router supplement, #852): after Send next key to
    /// session, the next key reaches the session unchanged, a command's key
    /// or the prefix included, and only that key; a target change or a
    /// paste discards it first.
    #[test]
    fn send_next_key_passes_one_key_through_unchanged() {
        let mut direct = router("Ctrl+]");
        direct.send_next();
        assert_eq!(
            direct.read(b"\x10\x10"),
            [sent_on(b"\x10"), consumer(ConsumerCommand::Palette)]
        );
        direct.send_next();
        assert_eq!(direct.read(b"\x1d"), [sent_on(b"\x1d")]);
        assert_eq!(direct.read(b"\x1dx"), [EXIT]);
        direct.send_next();
        direct.retarget();
        assert_eq!(direct.read(b"\x10"), [consumer(ConsumerCommand::Palette)]);
        direct.send_next();
        let pasted = direct.read(b"\x1b[200~p\x1b[201~\x10");
        assert_eq!(pasted[1], consumer(ConsumerCommand::Palette));
    }

    /// INP-01 (pure input-router supplement): a doubled prefix is one literal
    /// prefix, and the key after it is an ordinary key again.
    #[test]
    fn a_doubled_prefix_is_one_literal_prefix() {
        assert_eq!(
            router("Ctrl+]").read(b"\x1d\x1dx\x1d\x1d\x1d\x1d"),
            [
                sent_on(b"\x1d"),
                bytes(b"x"),
                sent_on(b"\x1d"),
                sent_on(b"\x1d")
            ]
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
            .map(|byte| unbound(0x1d, Key::Bytes(vec![*byte])))
            .collect();
        let read: Vec<u8> = b"fmqzJSXC\x14 \r"
            .iter()
            .flat_map(|byte| [0x1d, *byte])
            .collect();
        assert_eq!(router.read(&read), unknown);
        assert_eq!(
            router.read(b"\x1d\x1b[Cx"),
            [unbound(0x1d, Key::Cursor(b'C')), bytes(b"x")]
        );
        assert_eq!(
            router.read(b"\x1d\x1bx"),
            [unbound(0x1d, Key::Escape), bytes(b"x")]
        );
    }

    /// INP-01 (pure input-router supplement): a lone prefix waits for the key
    /// after it, and is never released to an application.
    #[test]
    fn a_lone_prefix_waits_indefinitely() {
        let mut router = router("Ctrl+]");
        assert!(!router.waiting());
        assert_eq!(router.read(b"\x1d"), []);
        assert_eq!(router.release(), None);
        assert!(router.waiting(), "KEY-15's cue");
        assert_eq!(router.read(b"x"), [EXIT]);
        assert!(!router.waiting());
        router.read(b"\x1d\x1d");
        assert!(!router.waiting(), "a doubled prefix");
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

    /// INP-02 (pure input-router supplement, #2385): a lone Escape asked for
    /// is the Escape key, once, and what follows is read afresh; it is a
    /// pending prefix's key and a captured one as any key is. One released
    /// already, the prefix `Ctrl+[`, one of a kitty host, one that may begin
    /// a right-click's paste and a sequence under way are not given.
    #[test]
    fn a_lone_escape_asked_for_is_the_escape_key() {
        let mut router = router("Ctrl+]");
        assert_eq!(router.lone(), None);
        assert_eq!(router.read(b"\x1b"), []);
        assert_eq!(router.lone(), Some(ESCAPE));
        assert_eq!(router.lone(), None);
        assert_eq!(router.read(b"[A"), [bytes(b"["), bytes(b"A")]);
        assert_eq!(router.read(b"\x1d\x1b"), []);
        assert_eq!(router.lone(), Some(unbound(0x1d, Key::Escape)));
        assert!(!router.waiting());
        router.capture(true);
        assert_eq!(router.read(b"\x1b"), []);
        assert!(matches!(
            router.lone(),
            Some(Routed::Captured(Key::Escape, _))
        ));
        router.capture(false);
        assert_eq!(router.read(b"\x1b"), []);
        assert_eq!(router.release(), Some(ESCAPE));
        assert_eq!(router.lone(), None);
        assert_eq!(router.read(b"[A\x1b["), [Routed::Rest(Key::Cursor(b'A'))]);
        assert_eq!(router.lone(), None);
        assert_eq!(router.read(b"A\x1b"), [Routed::Key(Key::Cursor(b'A'))]);
        router.click_paste.clicked(true);
        assert_eq!(router.lone(), None);
        router.click_paste = Default::default();
        router.enhance();
        assert_eq!(router.lone(), None);
        let mut escape = self::router("Ctrl+[");
        assert_eq!(escape.read(b"\x1b"), []);
        assert_eq!(escape.lone(), None);
    }

    /// INP-02 (pure input-router supplement), with Ctrl+[ as the prefix: a
    /// bare Escape waits as the prefix, the legacy Alt+n, Alt+x and Alt+1
    /// encodings are the commands, a doubled Escape is one literal
    /// Escape (never a bare one), and cursor keys stay keys.
    #[test]
    fn with_escape_as_the_prefix_bare_escape_waits_and_alt_keys_are_actions() {
        let mut router = router("Ctrl+[");
        assert_eq!(
            router.read(b"\x1bn\x1bx\x1b1"),
            [NOTE, EXIT, consumer(ConsumerCommand::DirectMode)]
        );
        assert_eq!(router.read(b"\x1b"), []);
        assert_eq!(router.release(), None);
        assert_eq!(router.read(b"x"), [EXIT]);
        assert_eq!(router.read(b"\x1b\x1b"), []);
        assert_eq!(router.read(b"q"), [sent_on(b"\x1b"), bytes(b"q")]);
        assert_eq!(
            router.read(b"\x1b[A\x1bz"),
            [
                Routed::Key(Key::Cursor(b'A')),
                unbound(0x1b, Key::Bytes(b"z".to_vec()))
            ]
        );
    }

    /// KEY-07 (pure input-router supplement, #852), with Ctrl+[ as the
    /// prefix: Send next key passes a bare Escape on as the Escape key,
    /// never as a doubled prefix's literal byte.
    #[test]
    fn send_next_passes_a_bare_escape_on_as_escape() {
        let mut router = router("Ctrl+[");
        router.send_next();
        assert_eq!(
            router.read(b"\x1bx"),
            [Routed::Sent(Key::Escape), bytes(b"x")]
        );
    }

    /// INP-04 (pure input-router supplement): a target change discards a
    /// pending prefix, so the key after it is ordinary.
    #[test]
    fn a_target_change_discards_a_pending_prefix() {
        let mut router = router("Ctrl+]");
        assert_eq!(router.read(b"\x1d"), []);
        router.retarget();
        assert!(!router.waiting());
        assert_eq!(router.read(b"x"), typed(b"x"));
        assert_eq!(router.read(b"\x1d"), []);
        assert_eq!(router.read(b"x"), [EXIT]);
    }
}
