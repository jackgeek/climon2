//! The browser filter (ADR 0012): what the web monitor takes out of a
//! session's terminal bytes before any of them reaches a browser.
//!
//! The page draws those bytes with a terminal emulator that acts on more
//! than the session's grid needs. So only this passes: C0 controls, text,
//! and an Escape with the byte that finishes its escape, unless that
//! begins a string. An Escape never passes alone: it is held until that
//! byte comes, and the controls that come before it pass first. What
//! never passes:
//!
//! - A C1 control, a character from U+0080 to U+009F, which that emulator
//!   reads as the start of a sequence.
//! - A string sequence, whole: an operating-system command (OSC), a device
//!   control string, an application program command, a privacy message and
//!   a start of string, from the Escape that begins it to its end.
//! - A byte that is no part of well-formed UTF-8, so that nothing reaches
//!   the browser that it could decode another way than this filter did.
//!
//! The filter reads bytes as they come, in pieces of any size, and holds
//! at most the four bytes of one character between two pieces. It keeps no
//! terminal model: it does not know what a sequence that passes means.
use std::mem;

const ESCAPE: u8 = 0x1b;
const BELL: u8 = 0x07;
const CANCEL: u8 = 0x18;
const SUBSTITUTE: u8 = 0x1a;

/// Where the filter is in the bytes it was given so far.
#[derive(Debug, Default)]
enum State {
    /// In text.
    #[default]
    Text,
    /// After an Escape, which is held until the next byte says what it
    /// begins.
    Escaped,
    /// In a string sequence, of which nothing passes.
    String,
    /// After an Escape in a string sequence.
    StringEscaped,
    /// In a character of several bytes: those held so far, and how many
    /// it has in all.
    Character(Vec<u8>, usize),
}

/// One session's bytes on their way to one browser, from a `show` on.
#[derive(Debug, Default)]
pub(crate) struct Filter {
    state: State,
}

impl Filter {
    /// What passes of `bytes`, which follow those given before.
    pub(crate) fn pass(&mut self, bytes: &[u8]) -> Vec<u8> {
        let mut passed = Vec::with_capacity(bytes.len());
        for byte in bytes {
            self.take(*byte, &mut passed);
        }
        passed
    }

    /// Takes the next byte, and puts what passes now in `passed`.
    fn take(&mut self, byte: u8, passed: &mut Vec<u8>) {
        match mem::take(&mut self.state) {
            State::Text => self.text(byte, passed),
            State::Escaped => self.escaped(byte, passed),
            in_string @ (State::String | State::StringEscaped) => {
                self.string(&in_string, byte, passed);
            }
            State::Character(held, length) => self.character(held, length, byte, passed),
        }
    }

    /// A byte in text: an Escape is held, a character of one byte passes,
    /// one of several bytes is begun, and a byte that begins none is
    /// dropped.
    fn text(&mut self, byte: u8, passed: &mut Vec<u8>) {
        match (byte, length(byte)) {
            (ESCAPE, _) => self.state = State::Escaped,
            (_, Some(1)) => passed.push(byte),
            (_, Some(length)) => self.state = State::Character(vec![byte], length),
            (_, None) => {}
        }
    }

    /// The byte after an Escape, which is still held. A control does not
    /// finish the escape. One that begins a string sequence begins it,
    /// and nothing of it passes. Before any other ASCII byte the Escape
    /// passes with that byte. An Escape before anything else begins
    /// nothing and is dropped, so that no Escape ever passes beside a
    /// byte that was not judged with it.
    fn escaped(&mut self, byte: u8, passed: &mut Vec<u8>) {
        if byte.is_ascii_control() {
            return self.interrupted(byte, passed);
        }
        match length(byte) {
            Some(1) if begins_string(byte) => self.state = State::String,
            Some(1) => passed.extend([ESCAPE, byte]),
            _ => self.text(byte, passed),
        }
    }

    /// A C0 control or a delete after an Escape. A cancel and a
    /// substitute pass and end the escape, so the Escape that was held is
    /// dropped. After any other the terminal still waits for the byte
    /// that finishes the escape, so one Escape stays held and that byte
    /// is judged with it: another Escape takes the place of the first,
    /// and any other control passes at once.
    fn interrupted(&mut self, control: u8, passed: &mut Vec<u8>) {
        if control != ESCAPE {
            passed.push(control);
        }
        if ![CANCEL, SUBSTITUTE].contains(&control) {
            self.state = State::Escaped;
        }
    }

    /// A byte in a string sequence, which was at `at`. After an Escape,
    /// a backslash ends the string with it, and any other byte follows an
    /// Escape that ended the string and begins something new.
    fn string(&mut self, at: &State, byte: u8, passed: &mut Vec<u8>) {
        match (at, byte) {
            (State::String, _) => self.state = in_string(byte),
            (_, b'\\') => {}
            _ => self.escaped(byte, passed),
        }
    }

    /// The next byte of a character of `length` bytes, of which `held`
    /// came before. A byte that does not continue it ends it unfinished:
    /// what was held is dropped, and that byte is read as text.
    fn character(&mut self, mut held: Vec<u8>, length: usize, byte: u8, passed: &mut Vec<u8>) {
        if !continues(byte) {
            return self.text(byte, passed);
        }
        held.push(byte);
        if held.len() < length {
            self.state = State::Character(held, length);
        } else if passes(&held) {
            passed.extend(held);
        }
    }
}

/// How many bytes the character has that `first` begins: one for ASCII,
/// two to four for the others. None for a byte that begins no character.
fn length(first: u8) -> Option<usize> {
    if first.is_ascii() {
        return Some(1);
    }
    let mut firsts = [(0xc2..=0xdf, 2), (0xe0..=0xef, 3), (0xf0..=0xf4, 4)].into_iter();
    let found = firsts.find(|(firsts, _)| firsts.contains(&first));
    found.map(|(_, length)| length)
}

/// Whether `byte` is one that follows the first byte of a character.
fn continues(byte: u8) -> bool {
    (0x80..=0xbf).contains(&byte)
}

/// Whether the whole character `bytes` passes: it is well-formed UTF-8
/// and no C1 control.
fn passes(bytes: &[u8]) -> bool {
    let character = str::from_utf8(bytes)
        .ok()
        .and_then(|text| text.chars().next());
    match character {
        Some('\u{80}'..='\u{9f}') | None => false,
        Some(_) => true,
    }
}

/// Whether an Escape and then `byte` begin a string sequence: an
/// operating-system command, a device control string, a start of string,
/// a privacy message or an application program command.
fn begins_string(byte: u8) -> bool {
    b"]PX^_".contains(&byte)
}

/// Where a string sequence is after `byte`: a bell, a cancel and a
/// substitute end it, and an Escape may.
fn in_string(byte: u8) -> State {
    match byte {
        BELL | CANCEL | SUBSTITUTE => State::Text,
        ESCAPE => State::StringEscaped,
        _ => State::String,
    }
}

#[cfg(test)]
pub(crate) mod tests {
    // WTERM-02 of the web monitor acceptance documents, in the crate: each
    // expectation is written from ADR 0012's "The browser filter" and
    // from the row itself.
    use super::*;

    /// What passes of `bytes`, given whole.
    fn passed(bytes: &[u8]) -> Vec<u8> {
        Filter::default().pass(bytes)
    }

    /// What passes of `text`, as text.
    fn kept(text: &str) -> String {
        String::from_utf8(passed(text.as_bytes())).unwrap()
    }

    /// Text, C0 controls and the sequences that draw cells pass as they
    /// are: a control sequence, a two-byte escape and a character set.
    #[test]
    fn wterm_02_text_and_cell_control_pass_unchanged() {
        for plain in [
            "plain text\r\n\ttabbed\u{8}\u{7}",
            "\u{1b}[1;31mred\u{1b}[0m \u{1b}[2J\u{1b}[10;20H",
            "\u{1b}7saved\u{1b}8 \u{1b}M \u{1b}(B \u{1b}=",
            "\u{1b}[?1049h\u{1b}[?25l\u{1b}[3 q",
            "é 界 😀 \u{a0}\u{ff}\u{100}\u{7ff}\u{800}\u{ffff}\u{10000}\u{10ffff}",
            "",
        ] {
            assert_eq!(kept(plain), plain);
        }
        let controls: Vec<u8> = (0..0x20).filter(|byte| *byte != ESCAPE).collect();
        assert_eq!(passed(&controls), controls);
        assert_eq!(passed(&[0x7f]), [0x7f]);
    }

    /// No C1 control passes, whichever of the 32 it is, and the text on
    /// both sides of it does.
    #[test]
    fn wterm_02_no_one_byte_control_passes() {
        for control in '\u{80}'..='\u{9f}' {
            assert_eq!(kept(&format!("a{control}b")), "ab", "{control:?}");
        }
        // The one-byte forms of a control sequence and of a command: what
        // was in them is text now, which draws cells and nothing more.
        assert_eq!(kept("\u{9b}31mx"), "31mx");
        assert_eq!(kept("\u{9d}0;title\u{9c}x"), "0;titlex");
        // The characters beside them are no controls.
        assert_eq!(kept("\u{7f}\u{a0}"), "\u{7f}\u{a0}");
    }

    /// Nothing of a string sequence passes, however it ends, and what
    /// follows it does: a title, a link, a clipboard write, an image and
    /// the other strings.
    #[test]
    fn wterm_02_no_operating_system_command_or_other_string_passes() {
        for string in [
            "\u{1b}]0;a title\u{7}",
            "\u{1b}]2;a title\u{1b}\\",
            "\u{1b}]8;;https://example.net/\u{1b}\\",
            "\u{1b}]52;c;aGVsbG8=\u{7}",
            "\u{1b}]1337;File=inline=1:AAAA\u{7}",
            "\u{1b}P1$r0m\u{1b}\\",
            "\u{1b}_Gf=100;AAAA\u{1b}\\",
            "\u{1b}^private\u{1b}\\",
            "\u{1b}Xstring\u{1b}\\",
            "\u{1b}]0;cancelled\u{18}",
            "\u{1b}]0;substituted\u{1a}",
            "\u{1b}]\u{7}",
        ] {
            assert_eq!(kept(&format!("a{string}b")), "ab", "{string:?}");
        }
        // A bell ends any of them.
        assert_eq!(kept("\u{1b}Pq\u{7}shown"), "shown");
        // One that has not ended passes nothing yet.
        assert_eq!(kept("a\u{1b}]0;not ended"), "a");
        // An Escape before what is no ASCII begins nothing: it is dropped,
        // and never passes beside a byte that follows what was dropped.
        assert_eq!(kept("\u{1b}é"), "é");
        assert_eq!(passed(b"\x1b\x80]0;t\x07x"), b"]0;t\x07x");
        assert_eq!(passed(b"\x1b\xc2\x9b]x"), b"]x");
    }

    /// An Escape inside a string ends it: what it begins is read anew, so
    /// it passes as cell control, or is a string of which nothing passes.
    #[test]
    fn wterm_02_an_escape_in_a_string_begins_something_new() {
        assert_eq!(kept("\u{1b}]0;t\u{1b}[1mbold"), "\u{1b}[1mbold");
        assert_eq!(kept("\u{1b}]0;t\u{1b}]2;u\u{7}x"), "x");
        assert_eq!(kept("\u{1b}]0;t\u{1b}\u{1b}\\x"), "\u{1b}\\x");
        assert_eq!(kept("\u{1b}]0;t\u{1b}Px\u{1b}\\y"), "y");
        // After its end a backslash is text again.
        assert_eq!(kept("\u{1b}]0;t\u{1b}\\\\x"), "\\x");
        // An Escape before an Escape is dropped, and the second is read
        // anew: no Escape passes without the byte that finishes it.
        assert_eq!(kept("\u{1b}\u{1b}]0;t\u{7}x"), "x");
        assert_eq!(kept("\u{1b}\u{1b}[m"), "\u{1b}[m");
        assert_eq!(kept("\u{1b}\u{1b}]0;t\u{7}P_\\x"), "P_\\x");
    }

    /// A control between an Escape and the byte that finishes the
    /// escape passes at once, and the Escape stays held for that byte: a
    /// string that begins so passes no more than any other. A cancel and
    /// a substitute end the escape, and what follows them is text.
    #[test]
    fn wterm_02_a_control_does_not_finish_an_escape() {
        for control in (0..0x20).chain([0x7f]) {
            let passes = match control {
                CANCEL | SUBSTITUTE => vec![b'a', control, b']', b'x', BELL, b'b'],
                ESCAPE => vec![b'a', b'b'],
                _ => vec![b'a', control, b'b'],
            };
            let string = [b'a', ESCAPE, control, b']', b'x', BELL, b'b'];
            assert_eq!(passed(&string), passes, "{control:x}");
            // The same after an Escape in a string.
            let nested = [&b"\x1b]0;t"[..], &string[1..]].concat();
            assert_eq!(passed(&nested), passes[1..], "{control:x}");
        }
        // The Escape passes with the byte that finishes it, after the
        // controls that came between.
        assert_eq!(kept("\u{1b}\r\n[1mbold"), "\r\n\u{1b}[1mbold");
        assert_eq!(kept("\u{1b}\u{7f}\u{0}7"), "\u{7f}\u{0}\u{1b}7");
        assert_eq!(kept("\u{1b}\u{7}\u{8}P1$r\u{1b}\\x"), "\u{7}\u{8}x");
        assert_eq!(kept("\u{1b}\u{18}[m"), "\u{18}[m");
        // Cut anywhere, it is the same.
        let mut filter = Filter::default();
        let pieces = [&b"\x1b"[..], b"\x07", b"\x7f", b"_G1", b"\x1b", b"\\x"];
        let all: Vec<u8> = pieces.iter().flat_map(|piece| filter.pass(piece)).collect();
        assert_eq!(all, b"\x07\x7fx");
    }

    /// Bytes that are no well-formed UTF-8 do not pass: a byte that
    /// begins no character, a character cut short, one written longer
    /// than it is, a surrogate and one past the last. The text around
    /// them passes.
    #[test]
    fn wterm_02_bytes_that_are_no_text_do_not_pass() {
        for wrong in [
            &[0x80][..],
            &[0x9b],
            &[0xbf],
            &[0xc0, 0x80],
            &[0xc1, 0xbf],
            &[0xc2],
            &[0xe0, 0x82, 0x9b],
            &[0xe2, 0x82],
            &[0xed, 0xa0, 0x80],
            &[0xf0, 0x80, 0x82, 0x9b],
            &[0xf0, 0x9f, 0x98],
            &[0xf4, 0x90, 0x80, 0x80],
            &[0xf5, 0x80, 0x80, 0x80],
            &[0xff],
        ] {
            let bytes = [b"a", wrong, b"b"].concat();
            // A continuation byte after a byte that begins nothing is
            // dropped with it.
            assert_eq!(passed(&bytes), b"ab", "{wrong:x?}");
        }
        // A character cut short by an Escape: the Escape still begins
        // what follows it.
        assert_eq!(passed(b"\xe2\x82\x1b[m"), b"\x1b[m");
        assert_eq!(passed(b"\xe2\x82\x1b]0;t\x07x"), b"x");
        // One cut short by the first byte of another: the other passes.
        assert_eq!(passed("\u{e2}".as_bytes()), "\u{e2}".as_bytes());
        assert_eq!(passed(b"\xe2\xc3\xa9"), "é".as_bytes());
        // The last character of each length passes, and the first after
        // the C1 controls.
        assert_eq!(
            kept("\u{7ff}\u{ffff}\u{10ffff}"),
            "\u{7ff}\u{ffff}\u{10ffff}"
        );
    }

    /// Hostile and plain bytes of every kind, one after the other.
    pub(crate) const MIXED: &str = "a\u{1b}]0;title\u{7}b\u{9b}31mc\u{1b}[1md\u{1b}P1$r\u{1b}\\e\
                                    \u{1b}]8;;https://example.net\u{1b}\\link\u{1b}]8;;\u{1b}\\\
                                    界\u{85}😀\u{1b}_G1\u{1b}\\\u{1b}7f\u{1b}";

    /// What passes of [`MIXED`]. Its last Escape is held for what follows.
    pub(crate) const MIXED_PASSED: &str = "ab31mc\u{1b}[1mdelink界😀\u{1b}7f";

    /// The filter gives the same bytes however the session's bytes are
    /// cut into pieces: between any two bytes, and one byte at a time.
    #[test]
    fn wterm_02_what_passes_does_not_depend_on_how_the_bytes_are_cut() {
        let bytes = MIXED.as_bytes();
        assert_eq!(kept(MIXED), MIXED_PASSED);
        for cut in 0..=bytes.len() {
            let mut filter = Filter::default();
            let mut all = filter.pass(&bytes[..cut]);
            all.extend(filter.pass(&bytes[cut..]));
            assert_eq!(String::from_utf8(all).unwrap(), MIXED_PASSED, "{cut}");
        }
        let mut filter = Filter::default();
        let one_by_one: Vec<u8> = bytes
            .iter()
            .flat_map(|byte| filter.pass(&[*byte]))
            .collect();
        assert_eq!(String::from_utf8(one_by_one).unwrap(), MIXED_PASSED);
        // The Escape that was held passes with what follows it.
        assert_eq!(filter.pass(b"[m"), b"\x1b[m");
    }

    /// Whether a terminal that is given `text` comes to read a string
    /// sequence or a one-byte control, by the rules a terminal reads an
    /// escape with: after an Escape it waits for the byte that finishes
    /// the escape. A cancel or a substitute ends the wait, another Escape
    /// begins it again, and any other control leaves it waiting.
    pub(crate) fn asks_outside_the_grid(text: &str) -> bool {
        let mut waiting = false;
        for character in text.chars() {
            if ('\u{80}'..='\u{9f}').contains(&character)
                || (waiting && "]PX^_".contains(character))
            {
                return true;
            }
            waiting = match character {
                '\u{1b}' => true,
                '\u{18}' | '\u{1a}' => false,
                control if control < ' ' || control == '\u{7f}' => waiting,
                _ => false,
            };
        }
        false
    }

    /// The model itself: what begins a string for a terminal, and what
    /// does not.
    #[test]
    fn a_terminal_waits_for_the_end_of_an_escape_through_controls() {
        for asks in [
            "\u{1b}]",
            "a\u{1b}P",
            "\u{1b}\u{1b}_",
            "\u{1b}\u{7}]",
            "\u{1b}\n\u{0}\u{7f}^",
            "\u{1b}\u{18}\u{1b}X",
            "\u{9b}",
        ] {
            assert!(asks_outside_the_grid(asks), "{asks:?}");
        }
        for plain in [
            "]PX^_",
            "\u{1b}[]",
            "\u{1b} ]",
            "\u{1b}\u{18}]",
            "\u{1b}\u{7}\u{1a}P",
            "\u{1b}a]",
            "\u{1b}é]",
        ] {
            assert!(!asks_outside_the_grid(plain), "{plain:?}");
        }
    }

    /// Bytes of every kind that a terminal reads differently after an
    /// Escape, and bytes that begin and end strings and characters.
    const KINDS: &[u8] = b"\x00\x07\x08\x0a\x0d\x0e\x18\x1a\x1b\x1c\x1f\x7f !#/0;?@AP[\\]X^_`am~\
                           \x80\x90\x9b\x9c\x9d\xa0\xc2\xe2\xf0\xff";

    /// Whatever bytes it is given, what passes is text that leads no
    /// terminal to read a string sequence or a one-byte control: every
    /// pair of bytes after each of a few beginnings, and every run of
    /// up to four bytes of each kind, each followed by what would be a
    /// string if an Escape were still waiting.
    #[test]
    fn wterm_02_nothing_that_passes_begins_a_string_or_is_a_one_byte_control() {
        let holds = |bytes: &[u8]| {
            let mut filter = Filter::default();
            let mut all = Vec::new();
            for part in [bytes, b"]0;t\x07P_\\x"] {
                all.extend(filter.pass(part));
            }
            let text = String::from_utf8(all).expect("UTF-8 passes alone");
            assert!(!asks_outside_the_grid(&text), "{bytes:x?}: {text:?}");
        };
        let beginnings: [&[u8]; 7] = [
            b"",
            b"\x1b",
            b"\x1b]",
            b"\xe2",
            b"\xf0\x9f",
            b"\x1b[1",
            b"\x1b ",
        ];
        for beginning in beginnings {
            for first in 0..=u8::MAX {
                for second in 0..=u8::MAX {
                    holds(&[beginning, &[first, second]].concat());
                }
            }
        }
        let mut runs: Vec<Vec<u8>> = vec![Vec::new()];
        for _ in 0..4 {
            let longer = runs
                .iter()
                .flat_map(|run| KINDS.iter().map(move |kind| [&run[..], &[*kind]].concat()));
            runs = longer.collect();
            runs.iter().for_each(|run| holds(run));
        }
    }

    /// What the filter passes, written down for the page's own tests. The
    /// pinned emulator of the page reads each line of it in
    /// `page/tests/emulator.test.ts`, which holds that it never comes to read a
    /// string sequence. So the filter is judged by the program that it
    /// protects, and not only by a model of it.
    ///
    /// The file is generated: `CLIMON2_FILTERED=write cargo test -p climon2-web
    /// the_pages_tests` writes it anew.
    const PAGES_FILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/page/tests/filtered.txt");

    /// Bytes of each kind that a terminal reads differently after an Escape,
    /// and bytes that begin and end strings, and characters of two bytes.
    const PAGES_KINDS: &[u8] = b"\x07\x18\x1b\n]P[\\a\xc2\x9d";

    /// What passes of every run of three of [`PAGES_KINDS`], each followed by what
    /// would be a string if an Escape were still waiting: each once, in
    /// hexadecimal.
    fn passed_of_short_runs() -> String {
        use std::fmt::Write as _;
        let mut runs: Vec<Vec<u8>> = vec![Vec::new()];
        for _ in 0..3 {
            let longer = runs.iter().flat_map(|run| {
                PAGES_KINDS
                    .iter()
                    .map(move |kind| [&run[..], &[*kind]].concat())
            });
            runs = longer.collect();
        }
        let passed: std::collections::BTreeSet<Vec<u8>> = runs
            .iter()
            .map(|run| Filter::default().pass(&[&run[..], b"]0;t\x07_\\x"].concat()))
            .collect();
        passed.iter().fold(String::new(), |mut lines, bytes| {
            for byte in bytes {
                write!(lines, "{byte:02x}").unwrap();
            }
            lines + "\n"
        })
    }

    #[test]
    fn wterm_02_the_pages_tests_have_what_the_filter_passes() {
        let passed = passed_of_short_runs();
        if std::env::var("CLIMON2_FILTERED").as_deref() == Ok("write") {
            std::fs::write(PAGES_FILE, &passed).unwrap();
        }
        let written = std::fs::read_to_string(PAGES_FILE).unwrap_or_default();
        assert!(
            written == passed,
            "page/tests/filtered.txt is not what the filter passes: write it anew with \
             CLIMON2_FILTERED=write cargo test -p climon2-web the_pages_tests"
        );
    }
}
