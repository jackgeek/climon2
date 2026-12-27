//! The relay's keys: one letter per action, as its key bar lists them, and
//! the keys that work its boxes: Escape, Enter and the arrows. The box of a
//! transport plugin's question takes the same reads as text (#2409).
use crate::authority::State;
use climon2_core::utf8::whole_characters;

/// What a key asks of the relay.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Key {
    /// Mint a link invitation (P6, X6).
    Pair,
    /// Cut the link and hold, while a hub monitor is linked (U8, RT11).
    Cut,
    /// Accept links again, while on hold (U9, RT11).
    Accept,
    /// Open the forget box (RT12).
    Forget,
    /// Open the prompt the transport plugin has waiting (#2409).
    SignIn,
    /// Stop the relay.
    Stop,
    /// Close a box, or cancel the invitation the pair box shows (RT10).
    Escape,
    Enter,
    Up,
    Down,
    Left,
    Right,
    Backspace,
}

/// What the key bar lists in `state`, in its order: the cut item only
/// while a hub monitor is linked, accept links in its place on hold, and
/// the sign-in only while the transport plugin `asks`.
pub(crate) fn bar(state: &State, asks: bool) -> String {
    let link = match state {
        State::Listening | State::Lost(_) | State::Incompatible(_) => "",
        State::Linked(..) => "c Cut the link  ",
        State::OnHold(_) => "a Accept links  ",
    };
    let sign_in = ["", "i Sign in  "][usize::from(asks)];
    format!(" p Pair  {link}f Forget  {sign_in}s Stop")
}

/// One thing the user did at the keyboard. It may be part of an answer that
/// is a secret, so only a test can print one.
#[derive(Clone, Eq, PartialEq)]
#[cfg_attr(test, derive(Debug))]
pub(crate) enum Stroke {
    /// A key that is no text.
    Key(Key),
    /// A character typed.
    Typed(char),
    /// Text pasted, or a part of it, without its control characters.
    Pasted(String),
}

impl Stroke {
    /// The dashboard's key for this stroke. Pasted text is none.
    pub(crate) fn key(&self) -> Option<Key> {
        match self {
            Self::Key(key) => Some(*key),
            Self::Typed(typed) => key(&TYPED, *typed),
            Self::Pasted(_) => None,
        }
    }
}

const ESCAPE: u8 = 0x1b;
/// Each key that is a letter.
const TYPED: [(char, Key); 6] = [
    ('p', Key::Pair),
    ('s', Key::Stop),
    ('c', Key::Cut),
    ('a', Key::Accept),
    ('f', Key::Forget),
    ('i', Key::SignIn),
];
/// Each key typed as one control character. A terminal sends either of the
/// last two for Backspace.
const CONTROLS: [(char, Key); 3] = [
    ('\r', Key::Enter),
    ('\x7f', Key::Backspace),
    ('\x08', Key::Backspace),
];
/// Each arrow by the last byte of its escape sequence.
const ARROWS: [(u8, Key); 4] = [
    (b'A', Key::Up),
    (b'B', Key::Down),
    (b'C', Key::Right),
    (b'D', Key::Left),
];

/// What a terminal puts before pasted text, after an Escape.
const PASTE: &[u8] = b"[200~";
/// What it puts after it.
const PASTED: &[u8] = b"\x1b[201~";
/// The most bytes one character has.
const LONGEST_CHARACTER: usize = 4;

/// The user's strokes, out of the terminal's reads. A read may end within a
/// paste or a character, which the next one goes on with.
#[derive(Default)]
pub(crate) struct Typing {
    pasting: bool,
    /// The end of the last read, when it was the start of a character or of
    /// what stands before or after a paste.
    held: Vec<u8>,
}

impl Typing {
    /// Every stroke in `input`, one read from the terminal, in order. An
    /// escape ends where its sequence does: `ESC [` and its parameters run
    /// to their final byte, `ESC O` takes the one byte after it, and `ESC`
    /// and any other printable byte is Alt and that key. Only the plain
    /// arrows among them are keys; the rest, whatever letters they carry, do
    /// nothing. An Escape the read ends with, or that a control byte
    /// follows, is the Escape key, and a control byte inside a sequence
    /// breaks it and is read afresh, as the monitor's input router reads
    /// them.
    pub(crate) fn read(&mut self, input: &[u8]) -> Vec<Stroke> {
        let bytes = [&std::mem::take(&mut self.held), input].concat();
        let mut strokes = Vec::new();
        let mut rest = &bytes[..];
        while !rest.is_empty() {
            let (stroke, next) = self.next(rest);
            strokes.extend(stroke);
            rest = next;
        }
        strokes
    }

    /// The stroke `rest` begins with, if it begins with one, and the bytes
    /// after it.
    fn next<'a>(&mut self, rest: &'a [u8]) -> (Option<Stroke>, &'a [u8]) {
        if self.pasting {
            return self.pasted(rest);
        }
        match rest.strip_prefix(&[ESCAPE]) {
            Some(after) => self.escape(rest, after),
            None => self.character(rest),
        }
    }

    /// What the Escape that `rest` begins with is, given the bytes `after`
    /// it. A read that ends within a paste's opening mark is held.
    fn escape<'a>(&mut self, rest: &'a [u8], after: &'a [u8]) -> (Option<Stroke>, &'a [u8]) {
        if !after.is_empty() && PASTE.starts_with(after) {
            return (None, self.hold(rest, rest.len()).1);
        }
        if let Some(text) = after.strip_prefix(PASTE) {
            self.pasting = true;
            return (None, text);
        }
        let (key, next) = escaped(after);
        (key.map(Stroke::Key), next)
    }

    /// Pasted text to its end, or to that of the read.
    fn pasted<'a>(&mut self, rest: &'a [u8]) -> (Option<Stroke>, &'a [u8]) {
        let end = rest.windows(PASTED.len()).position(|at| at == PASTED);
        let (text, next) = match end {
            Some(at) => (&rest[..at], &rest[at + PASTED.len()..]),
            None => self.hold(rest, ending(rest).max(unfinished(rest))),
        };
        self.pasting = end.is_none();
        let text = String::from_utf8_lossy(text);
        let text = text.chars().filter(|character| !character.is_control());
        let text: String = text.collect();
        ((!text.is_empty()).then_some(Stroke::Pasted(text)), next)
    }

    /// The character `rest` begins with. A byte that is of none is passed
    /// over.
    fn character<'a>(&mut self, rest: &'a [u8]) -> (Option<Stroke>, &'a [u8]) {
        let head = &rest[..rest.len().min(LONGEST_CHARACTER)];
        let valid = head.utf8_chunks().next().map_or("", |chunk| chunk.valid());
        if let Some(first) = valid.chars().next() {
            return (typed(first), &rest[first.len_utf8()..]);
        }
        if unfinished(rest) == rest.len() {
            return (None, self.hold(rest, rest.len()).1);
        }
        (None, &rest[1..])
    }

    /// Keeps the last `count` bytes of `rest` for the next read. Gives the
    /// bytes before them, and none after.
    fn hold<'a>(&mut self, rest: &'a [u8], count: usize) -> (&'a [u8], &'a [u8]) {
        let (now, later) = rest.split_at(rest.len() - count);
        self.held = later.to_vec();
        (now, &[])
    }
}

/// The stroke of one character that no escape sequence holds.
fn typed(character: char) -> Option<Stroke> {
    if character.is_control() {
        return key(&CONTROLS, character).map(Stroke::Key);
    }
    Some(Stroke::Typed(character))
}

/// How many bytes at the end of `text` may be the start of a paste's end.
fn ending(text: &[u8]) -> usize {
    let begun = |count: &usize| text.ends_with(&PASTED[..*count]);
    (1..PASTED.len()).rfind(begun).unwrap_or_default()
}

/// How many bytes at the end of `text` are a character without its last
/// bytes.
fn unfinished(text: &[u8]) -> usize {
    text.len() - whole_characters(text)
}

/// The key an Escape begins, given the bytes `after` it, and the bytes
/// after that key.
fn escaped(after: &[u8]) -> (Option<Key>, &[u8]) {
    match after {
        [introducer @ (b'[' | b'O'), body @ ..] => sequence(*introducer, body),
        [byte, rest @ ..] if printable(*byte) => (None, rest),
        _ => (Some(Key::Escape), after),
    }
}

/// The arrow the sequence `introducer` begins in `body` is, if it is one,
/// and the bytes after the sequence: those from a control byte that breaks
/// it, or none if the read ends first.
fn sequence(introducer: u8, body: &[u8]) -> (Option<Key>, &[u8]) {
    let length = body
        .iter()
        .position(|byte| ends(introducer, *byte))
        .unwrap_or(body.len());
    let (parameters, rest) = body.split_at(length);
    match rest {
        [last, rest @ ..] if printable(*last) => (arrow(parameters, *last), rest),
        _ => (None, rest),
    }
}

/// Whether `byte` ends the sequence `introducer` begins: a control byte
/// breaks any, `ESC O` takes one byte, and `ESC [` runs to its final byte.
fn ends(introducer: u8, byte: u8) -> bool {
    !printable(byte) || introducer == b'O' || (0x40..=0x7e).contains(&byte)
}

/// The arrow a sequence with no parameters and the final byte `last` is.
fn arrow(parameters: &[u8], last: u8) -> Option<Key> {
    match parameters {
        [] => key(&ARROWS, last),
        _ => None,
    }
}

/// A byte a sequence may hold: printable ASCII.
fn printable(byte: u8) -> bool {
    (0x20..=0x7e).contains(&byte)
}

fn key<T: PartialEq>(keys: &[(T, Key)], typed: T) -> Option<Key> {
    let found = keys.iter().find(|(key, _)| *key == typed);
    found.map(|(_, key)| *key)
}

#[cfg(test)]
mod tests {
    use super::*;

    use Key::*;

    /// The dashboard's keys in `input`, one whole read.
    fn actions(input: &[u8]) -> Vec<Key> {
        let strokes = Typing::default().read(input);
        strokes.iter().filter_map(Stroke::key).collect()
    }

    fn pasted(text: &str) -> Stroke {
        Stroke::Pasted(text.to_owned())
    }

    /// PRM-03: a paste is text and none of the dashboard's keys, whatever
    /// letters and control characters are in it, and the keys after it act.
    #[test]
    fn prm_03_pasted_text_is_no_key() {
        assert_eq!(actions(b"\x1b[200~sfp\rs\x1b[201~p"), [Pair]);
        let strokes = Typing::default().read("a\x1b[200~s\r\né\x1b[A\x1b[201~\r".as_bytes());
        assert_eq!(
            strokes,
            [Stroke::Typed('a'), pasted("sé[A"), Stroke::Key(Enter)]
        );
        assert_eq!(Typing::default().read(b"\x1b[200~\r\x1b[201~"), []);
    }

    /// PRM-03: a paste or a character cut in two by the end of a read is
    /// the same text, wherever the cut is after the Escape that begins it. A
    /// read that ends with that Escape is the Escape key.
    #[test]
    fn prm_03_text_is_the_same_wherever_a_read_ends() {
        let whole = "\x1b[200~s界\x1b[2é\x1b[201~é𝄞p".as_bytes();
        for cut in 2..=whole.len() {
            let mut typing = Typing::default();
            let mut strokes = typing.read(&whole[..cut]);
            strokes.extend(typing.read(&whole[cut..]));
            let (mut paste, mut typed) = (String::new(), String::new());
            for stroke in strokes {
                match stroke {
                    Stroke::Pasted(text) => paste += &text,
                    Stroke::Typed(character) => typed.push(character),
                    Stroke::Key(key) => panic!("{key:?} at {cut}"),
                }
            }
            assert_eq!((&*paste, &*typed), ("s界[2é", "é𝄞p"), "at {cut}");
        }
    }

    /// A character whose rest never comes is passed over, and what follows
    /// it is read. Either Backspace is the key.
    #[test]
    fn an_unfinished_character_is_dropped_and_backspace_has_two_codes() {
        let mut typing = Typing::default();
        assert_eq!(typing.read(b"\xe7\x95"), []);
        assert_eq!(
            typing.read(b"s\x1b"),
            [Stroke::Typed('s'), Stroke::Key(Escape)]
        );
        assert_eq!(typing.read(b"\xff\x80s"), [Stroke::Typed('s')]);
        assert_eq!(actions(b"\x7f\x08"), [Backspace, Backspace]);
    }

    #[test]
    fn the_stop_key_stops_and_the_pair_key_pairs() {
        assert_eq!(actions(b"s"), [Stop]);
        assert_eq!(actions(b"xs"), [Stop]);
        assert_eq!(actions(b"sx"), [Stop]);
        assert_eq!(actions(b"p"), [Pair]);
        assert_eq!(actions(b"xp"), [Pair]);
    }

    #[test]
    fn the_cut_accept_and_forget_keys_are_their_letters() {
        assert_eq!(actions(b"c"), [Cut]);
        assert_eq!(actions(b"a"), [Accept]);
        assert_eq!(actions(b"f"), [Forget]);
        assert_eq!(actions(b"i"), [SignIn]);
        assert_eq!(actions(b"\x1bc"), []);
    }

    /// RT10, RT12-13: the boxes are worked with Escape, Enter and the
    /// arrows, as a terminal sends them in normal and application mode.
    #[test]
    fn escape_enter_and_the_arrows_work_the_boxes() {
        assert_eq!(actions(b"\x1b"), [Escape]);
        assert_eq!(actions(b"\r"), [Enter]);
        assert_eq!(actions(b"x\r"), [Enter]);
        for (input, key) in [
            (&b"\x1b[A"[..], Up),
            (b"\x1b[B", Down),
            (b"\x1b[C", Right),
            (b"\x1b[D", Left),
            (b"\x1bOA", Up),
            (b"\x1bOB", Down),
            (b"x\x1b[D", Left),
        ] {
            assert_eq!(actions(input), [key], "{input:?}");
        }
    }

    /// RT3, RT11: the bar lists forget always, the cut item only while a
    /// hub monitor is linked, and accept links in its place on hold.
    #[test]
    fn the_bar_lists_cut_only_while_linked_and_accept_only_on_hold() {
        use crate::authority::{Cut, Linked, Lost, Sessions};
        let linked = Linked {
            name: "laptop".into(),
            fingerprint: String::new(),
            address: ([127, 0, 0, 1], 9).into(),
            since: 0,
            release: String::new(),
        };
        let lost = Lost {
            name: "laptop".into(),
            fingerprint: String::new(),
            since: 0,
        };
        let cut = Cut {
            name: "laptop".into(),
            at: 0,
        };
        assert_eq!(bar(&State::Listening, false), " p Pair  f Forget  s Stop");
        assert_eq!(bar(&State::Lost(lost), false), " p Pair  f Forget  s Stop");
        assert_eq!(
            bar(&State::Linked(linked.into(), Sessions::default()), false),
            " p Pair  c Cut the link  f Forget  s Stop"
        );
        assert_eq!(
            bar(&State::OnHold(Some(cut)), false),
            " p Pair  a Accept links  f Forget  s Stop"
        );
        assert_eq!(
            bar(&State::OnHold(None), true),
            " p Pair  a Accept links  f Forget  i Sign in  s Stop"
        );
    }

    /// #1825: every key in a read acts, in order, however many arrive
    /// together.
    #[test]
    fn every_key_in_a_read_acts_in_order() {
        assert_eq!(actions(b"ps"), [Pair, Stop]);
        assert_eq!(actions(b"sp"), [Stop, Pair]);
        assert_eq!(actions(b"f\r"), [Forget, Enter]);
        assert_eq!(actions(b"\rs"), [Enter, Stop]);
        assert_eq!(actions(b"cafx\rp"), [Cut, Accept, Forget, Enter, Pair]);
        assert_eq!(
            actions(b"\x1b[A\x1b[B\x1bOC\x1b[D"),
            [Up, Down, Right, Left]
        );
    }

    #[test]
    fn other_keys_do_nothing() {
        for input in [
            &b""[..],
            b"x",
            b"S",
            b"P",
            b"F",
            b"\x03",
            b"\n",
            b"\t",
            b"q",
            b"t",
            b"r",
            b"C",
            b"A",
            b"\xc3\xa9",
        ] {
            assert_eq!(actions(input), [], "{input:?}");
        }
    }

    /// X10: an escape sequence, or Alt and a key, does nothing whatever
    /// letters it carries.
    #[test]
    fn an_escape_sequence_carrying_the_letter_does_nothing() {
        for input in [
            &b"\x1bs"[..],
            b"\x1b[s",
            b"x\x03q\x1bs",
            b"x\x1b[1;5s",
            b"\x1b[1;5A",
            b"\x1b[",
            b"\x1bO",
            b"\x1bp",
            b"\x1bxA",
            b"\x1b[E",
            b"\x1b[ s",
            b"\x1b[?25s",
            b"\x1bO1",
            b"\x1b~",
        ] {
            assert_eq!(actions(input), [], "{input:?}");
        }
    }

    /// #1825: an escape ends with its sequence, and the keys after it in
    /// the same read act.
    #[test]
    fn the_keys_after_an_escape_sequence_act() {
        assert_eq!(actions(b"\x1bsp"), [Pair]);
        assert_eq!(actions(b"\x1b[Bs"), [Down, Stop]);
        assert_eq!(actions(b"\x1b[1;5Ap"), [Pair]);
        assert_eq!(actions(b"\x1bOAs"), [Up, Stop]);
        assert_eq!(actions(b"\x1bO1s"), [Stop]);
        assert_eq!(actions(b"\x1b s"), [Stop]);
        assert_eq!(actions(b"\x1b~p"), [Pair]);
        assert_eq!(actions(b"\x1b[As\x1bcp"), [Up, Stop, Pair]);
    }

    /// #1825: an Escape a control byte follows is the Escape key, and the
    /// byte after it is read afresh, as a control byte that breaks a
    /// sequence is.
    #[test]
    fn an_escape_before_a_control_byte_is_the_escape_key() {
        assert_eq!(actions(b"\x1b\x1b"), [Escape, Escape]);
        assert_eq!(actions(b"\x1b\r"), [Escape, Enter]);
        assert_eq!(actions(b"\x1b\x1b[A"), [Escape, Up]);
        assert_eq!(actions(b"\x1b[1\rp"), [Enter, Pair]);
        assert_eq!(actions(b"\x1b[1;\x1b[B"), [Down]);
        assert_eq!(actions(b"\x1bO\x1b"), [Escape]);
        assert_eq!(actions(b"\x1b[1\xc3s"), [Stop]);
    }

    #[test]
    fn a_key_before_an_escape_sequence_acts() {
        assert_eq!(actions(b"s\x1b[A"), [Stop, Up]);
        assert_eq!(actions(b"xs\x1bs"), [Stop]);
        assert_eq!(actions(b"p\x1b[A"), [Pair, Up]);
    }
}
