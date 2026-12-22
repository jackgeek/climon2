//! The approval dialog of `c2 web pair`: the check number and the address
//! of the browser that entered the code, its name, and two buttons,
//! Approve and Cancel. Pure: it reads no terminal and writes none. It is
//! given what was typed or clicked as bytes, and gives the screen to draw.
//!
//! What it holds to, so that nothing but the user's own choice approves:
//!
//! - Cancel is the button chosen at the start, so Enter alone pairs
//!   nobody.
//! - Only two things approve: Enter with Approve chosen, and a click that
//!   is both pressed and let go on Approve.
//! - Pasted text never chooses or presses a button: the terminal is asked
//!   to mark a paste, and between the marks only characters count, which
//!   go into the name.
//! - Typing changes the name and never presses a button. Escape and
//!   Ctrl+C cancel, and so does input that cannot be read as a key.
//! - The buttons are always in the same place, whatever a browser called
//!   itself: no line of the dialog wraps, and its name is on one line.
//!   A terminal too small to show both buttons whole gets no clicks.
use crate::supplied::Supplied;

/// The size of a terminal.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Size {
    pub(crate) columns: u16,
    pub(crate) rows: u16,
}

/// Something the user did, as the terminal reports it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Key {
    /// A character that was typed.
    Typed(char),
    Backspace,
    Enter,
    /// Tab, with or without Shift: the other button.
    Tab,
    Left,
    Right,
    Escape,
    /// Ctrl+C.
    Interrupt,
    /// The left mouse button went down at this column and row, counted
    /// from 1.
    Pressed(u16, u16),
    /// It came up there.
    Released(u16, u16),
    /// The terminal's mark before pasted text, and the one after it.
    PasteBegins,
    PasteEnds,
    /// Anything else: it does nothing.
    Other,
}

const ESCAPE: u8 = 0x1b;

/// The keys that `bytes` hold: what one read of a terminal in raw mode
/// gave. An escape that nothing follows is the Escape key, and one that
/// begins nothing known is taken as the Escape key too, so what cannot be
/// read cancels.
pub(crate) fn keys(mut bytes: &[u8]) -> Vec<Key> {
    let mut keys = Vec::new();
    while let Some((key, rest)) = key(bytes) {
        keys.push(key);
        bytes = rest;
    }
    keys
}

/// The first key of `bytes`, and what follows it.
fn key(bytes: &[u8]) -> Option<(Key, &[u8])> {
    let (first, rest) = bytes.split_first()?;
    let single = SINGLE.iter().find(|(byte, _)| byte == first);
    Some(match single {
        Some((_, key)) => (*key, rest),
        None => longer(*first, bytes, rest),
    })
}

/// The key that `bytes` begin with `first`, which is no key of one byte:
/// an escape and what follows it, a control character, which is no key
/// here, or a character.
fn longer<'a>(first: u8, bytes: &'a [u8], rest: &'a [u8]) -> (Key, &'a [u8]) {
    if first == ESCAPE {
        escaped(rest)
    } else if first.is_ascii_control() {
        (Key::Other, rest)
    } else {
        typed(bytes)
    }
}

/// The keys that are one byte each.
const SINGLE: [(u8, Key); 6] = [
    (b'\r', Key::Enter),
    (b'\n', Key::Enter),
    (b'\t', Key::Tab),
    (0x7f, Key::Backspace),
    (0x08, Key::Backspace),
    (0x03, Key::Interrupt),
];

/// The key that an escape followed by `rest` begins.
fn escaped(rest: &[u8]) -> (Key, &[u8]) {
    match rest.split_first() {
        Some((b'[', sequence)) => control(sequence),
        Some((b'O', [letter, rest @ ..])) => (arrow(*letter), rest),
        _ => (Key::Escape, rest),
    }
}

/// The key of a cursor sequence's last byte.
fn arrow(letter: u8) -> Key {
    match letter {
        b'C' => Key::Right,
        b'D' => Key::Left,
        b'Z' => Key::Tab,
        _ => Key::Other,
    }
}

/// The key of the control sequence whose parameters and last byte begin
/// `sequence`. One that has no last byte is no key.
fn control(sequence: &[u8]) -> (Key, &[u8]) {
    let last = sequence
        .iter()
        .position(|byte| (0x40..=0x7e).contains(byte));
    let Some(last) = last else {
        return (Key::Other, &[]);
    };
    let (parameters, rest) = (&sequence[..last], &sequence[last + 1..]);
    let key = match parameters.strip_prefix(b"<") {
        Some(report) => clicked(report, sequence[last]),
        None => plain(parameters, sequence[last]),
    };
    (key, rest)
}

/// The key of a mouse report with the parameters `report` and the last
/// byte `letter`: the button went down or came up.
fn clicked(report: &[u8], letter: u8) -> Key {
    match letter {
        b'M' => mouse(report, Key::Pressed),
        b'm' => mouse(report, Key::Released),
        _ => Key::Other,
    }
}

/// The key of a sequence that is no mouse report, with `parameters` and
/// the last byte `letter`: one of the two marks around pasted text, a
/// cursor key, which has no parameters, or no key here.
fn plain(parameters: &[u8], letter: u8) -> Key {
    match (parameters, letter) {
        (b"200", b'~') => Key::PasteBegins,
        (b"201", b'~') => Key::PasteEnds,
        (b"", letter) => arrow(letter),
        _ => Key::Other,
    }
}

/// The most bytes of an escape sequence that has not ended and is kept
/// for the next read.
const HELD_MOST: usize = 16;

/// Where the escape sequence begins that ends `bytes` unfinished: a lone
/// escape, or one with parameters and no last byte yet. The length of
/// `bytes` when they end with none, or with one too long to be a key.
fn unfinished(bytes: &[u8]) -> usize {
    let whole = bytes.len();
    let Some(escape) = bytes.iter().rposition(|byte| *byte == ESCAPE) else {
        return whole;
    };
    if ended(&bytes[escape + 1..]) || whole - escape > HELD_MOST {
        whole
    } else {
        escape
    }
}

/// Whether the escape sequence that `after` follows an escape to make has
/// its last byte.
fn ended(after: &[u8]) -> bool {
    match after {
        [] => false,
        [b'[', sequence @ ..] => sequence.iter().any(|byte| (0x40..=0x7e).contains(byte)),
        _ => true,
    }
}

/// The key of a mouse report with the parameters `report`: the left
/// button alone, with no key held, at a column and a row.
fn mouse(report: &[u8], key: fn(u16, u16) -> Key) -> Key {
    let text = std::str::from_utf8(report).unwrap_or_default();
    let mut numbers = text.split(';').map(str::parse::<u16>);
    match (
        numbers.next(),
        numbers.next(),
        numbers.next(),
        numbers.next(),
    ) {
        (Some(Ok(0)), Some(Ok(column)), Some(Ok(row)), None) => key(column, row),
        _ => Key::Other,
    }
}

/// The character that begins `bytes`, which is no control character. What
/// is no whole character is skipped a byte at a time.
fn typed(bytes: &[u8]) -> (Key, &[u8]) {
    let length =
        (1..=bytes.len().min(4)).find(|length| std::str::from_utf8(&bytes[..*length]).is_ok());
    let Some(length) = length else {
        return (Key::Other, &bytes[1..]);
    };
    let text = std::str::from_utf8(&bytes[..length]).unwrap_or_default();
    let key = text.chars().next().map_or(Key::Other, Key::Typed);
    (key, &bytes[length..])
}

/// One of the two buttons.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Button {
    Approve,
    Cancel,
}

impl Button {
    const BOTH: [Self; 2] = [Self::Approve, Self::Cancel];

    fn other(self) -> Self {
        match self {
            Self::Approve => Self::Cancel,
            Self::Cancel => Self::Approve,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Approve => "Approve",
            Self::Cancel => "Cancel",
        }
    }

    /// The button as it is drawn, `chosen` or not: the same width both
    /// ways.
    fn drawn(self, chosen: bool) -> String {
        if chosen {
            format!("[> {} <]", self.label())
        } else {
            format!("[  {}  ]", self.label())
        }
    }

    /// The first and the last column of the button, counted from 1.
    fn columns(self) -> (u16, u16) {
        // A button is its label between two marks of three columns each.
        let width = |button: Self| button.label().len() as u16 + 6;
        let first = match self {
            Self::Approve => INDENT + 1,
            Self::Cancel => INDENT + 1 + width(Self::Approve) + GAP,
        };
        (first, first + width(self) - 1)
    }
}

/// What a key that ends the dialog without a button decides: Ctrl+C
/// ends the command, and Escape cancels.
fn stops(key: Key) -> Verdict {
    if key == Key::Interrupt {
        Verdict::Interrupt
    } else {
        Verdict::Cancel
    }
}

/// What the user decided.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Verdict {
    /// Approve the browser under this name.
    Approve(Supplied),
    Cancel,
    /// Ctrl+C: end the command.
    Interrupt,
}

/// A screen of the dialog.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Frame {
    /// What to write to the terminal: it clears the screen and draws
    /// every line at its own row.
    pub(crate) text: String,
    /// Whether a click can press a button: both are shown whole.
    pub(crate) clickable: bool,
}

/// The columns before the buttons, and between them.
const INDENT: u16 = 2;
const GAP: u16 = 3;
/// The rows of the name and of the buttons, counted from 1.
const NAME_ROW: u16 = 8;
const BUTTON_ROW: u16 = 11;
/// What begins the name's line.
const NAME: &str = "  Name: ";
/// The most bytes of a name that is typed: what a paired browser's name
/// keeps.
const NAME_MOST: usize = 64;

/// The dialog and what the user has done in it so far.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Approval {
    /// The address the browser used, and its check number as shown.
    address: Supplied,
    number: String,
    /// The name the browser suggested for itself.
    suggested: Supplied,
    /// The name as the user has it now.
    name: String,
    chosen: Button,
    /// The button the mouse went down on and has not come up from.
    pressed: Option<Button>,
    /// Whether what comes now is pasted text.
    pasting: bool,
    /// The start of an escape sequence that a read ended in the middle
    /// of.
    held: Vec<u8>,
}

impl Approval {
    /// The dialog for a browser at `address` with the check number
    /// `number`, which suggests `suggested` as its name. Cancel is chosen.
    pub(crate) fn new(address: Supplied, number: String, suggested: Supplied) -> Self {
        Self {
            address,
            number,
            name: suggested.text().to_owned(),
            suggested,
            chosen: Button::Cancel,
            pressed: None,
            pasting: false,
            held: Vec::new(),
        }
    }

    /// The name the browser is approved under: what the user has typed,
    /// or what the browser suggested when nothing of that is left.
    pub(crate) fn name(&self) -> Supplied {
        Supplied::name(&self.name).unwrap_or_else(|| self.suggested.clone())
    }

    /// Whether a terminal of `size` shows both buttons whole, so that a
    /// click on one can be told from a click elsewhere.
    fn clickable(size: Size) -> bool {
        let (_, last) = Button::Cancel.columns();
        size.rows >= BUTTON_ROW && size.columns >= last
    }

    /// The button at `column` and `row` of a terminal of `size`.
    fn button_at(column: u16, row: u16, size: Size) -> Option<Button> {
        let within = |button: &Button| {
            let (first, last) = button.columns();
            (first..=last).contains(&column)
        };
        let on_row = row == BUTTON_ROW && Self::clickable(size);
        Button::BOTH.into_iter().filter(|_| on_row).find(within)
    }

    /// What pressing `button` decides.
    fn press(&self, button: Button) -> Verdict {
        match button {
            Button::Approve => Verdict::Approve(self.name()),
            Button::Cancel => Verdict::Cancel,
        }
    }

    /// Takes `bytes`, what one read of the terminal gave, in a terminal
    /// of `size`, and gives the first thing they decided, if anything. An
    /// escape sequence that the read ended in the middle of waits for the
    /// next read. An escape alone at the end is the Escape key, except in
    /// pasted text, where it may begin the mark that ends the paste.
    pub(crate) fn take(&mut self, bytes: &[u8], size: Size) -> Option<Verdict> {
        let mut all = std::mem::take(&mut self.held);
        all.extend_from_slice(bytes);
        let cut = unfinished(&all);
        let (whole, tail) = all.split_at(cut);
        let decided = self.all(whole, size);
        if decided.is_some() {
            return decided;
        }
        if tail.len() > 1 || self.pasting {
            self.held = tail.to_vec();
            return None;
        }
        self.all(tail, size)
    }

    /// Takes every key of `bytes` up to the first that decides.
    fn all(&mut self, bytes: &[u8], size: Size) -> Option<Verdict> {
        let mut keys = keys(bytes).into_iter();
        keys.find_map(|key| self.heard(key, size))
    }

    /// Takes `key`, typed or pasted. Of pasted text only the characters
    /// count, and they go into the name: nothing pasted chooses a button,
    /// presses one or cancels.
    fn heard(&mut self, key: Key, size: Size) -> Option<Verdict> {
        if key == Key::PasteBegins || key == Key::PasteEnds {
            self.pasting = key == Key::PasteBegins;
        } else if !self.pasting {
            return self.key(key, size);
        } else if let Key::Typed(character) = key {
            self.typed(character);
        }
        None
    }

    /// Takes `key`, which was typed or clicked, in a terminal of `size`,
    /// and gives what it decided, if anything.
    pub(crate) fn key(&mut self, key: Key, size: Size) -> Option<Verdict> {
        match key {
            Key::Enter => Some(self.press(self.chosen)),
            Key::Released(column, row) => self.released(column, row, size),
            Key::Escape | Key::Interrupt => Some(stops(key)),
            other => {
                self.moved(other, size);
                None
            }
        }
    }

    /// Takes a key that decides nothing: one that chooses a button, or
    /// one that changes the name.
    fn moved(&mut self, key: Key, size: Size) {
        match key {
            Key::Tab => self.chosen = self.chosen.other(),
            Key::Left => self.chosen = Button::Approve,
            Key::Right => self.chosen = Button::Cancel,
            other => self.edited(other, size),
        }
    }

    /// Takes a key that is none of the keyboard's choosing keys: the
    /// mouse going down, or one that changes the name.
    fn edited(&mut self, key: Key, size: Size) {
        match key {
            Key::Pressed(column, row) => self.pressed(column, row, size),
            Key::Typed(character) => self.typed(character),
            Key::Backspace => drop(self.name.pop()),
            _ => {}
        }
    }

    /// The mouse went down: on a button, that button is chosen, and
    /// anywhere else Cancel is.
    fn pressed(&mut self, column: u16, row: u16, size: Size) {
        self.pressed = Self::button_at(column, row, size);
        self.chosen = self.pressed.unwrap_or(Button::Cancel);
    }

    /// The mouse came up: on the button it went down on, that button is
    /// pressed. Anywhere else nothing is pressed and Cancel is the chosen
    /// one again, so a click that slid off Approve leaves no Enter that
    /// approves.
    fn released(&mut self, column: u16, row: u16, size: Size) -> Option<Verdict> {
        let pressed = self.pressed.take()?;
        if Self::button_at(column, row, size) == Some(pressed) {
            return Some(self.press(pressed));
        }
        self.chosen = Button::Cancel;
        None
    }

    /// A character was typed: it joins the name while the name has room.
    fn typed(&mut self, character: char) {
        let fits = self.name.len() + character.len_utf8() <= NAME_MOST;
        if fits && !character.is_control() {
            self.name.push(character);
        }
    }

    /// The lines of the dialog, from the first row down.
    fn lines(&self, clickable: bool) -> Vec<String> {
        let approve = Button::Approve.drawn(self.chosen == Button::Approve);
        let cancel = Button::Cancel.drawn(self.chosen == Button::Cancel);
        let click = if clickable {
            " A click presses one too."
        } else {
            ""
        };
        vec![
            "A browser entered the pairing code.".to_owned(),
            String::new(),
            format!("  Address it used: {}", self.address),
            format!("  Check number:    {}", self.number),
            String::new(),
            "Approve only if that browser shows the same check number.".to_owned(),
            String::new(),
            format!("{NAME}{}", Supplied::new(&self.name)),
            "        Type to change the name.".to_owned(),
            String::new(),
            format!("  {approve}   {cancel}"),
            String::new(),
            format!("Tab or an arrow key chooses a button, and Enter presses it.{click}"),
            "Escape or Ctrl+C cancels.".to_owned(),
        ]
    }

    /// The dialog as a terminal of `size` shows it: each line at its own
    /// row and cut to the terminal's width, and the cursor after the name.
    pub(crate) fn frame(&self, size: Size) -> Frame {
        let clickable = Self::clickable(size);
        let mut text = "\u{1b}[2J".to_owned();
        for (row, line) in (1..).zip(self.lines(clickable)) {
            let cut: String = line.chars().take(usize::from(size.columns)).collect();
            text.push_str(&format!("\u{1b}[{row};1H{cut}"));
        }
        let shown = Supplied::new(&self.name).to_string();
        let after = NAME.len() + shown.chars().count();
        let column = after.min(usize::from(size.columns));
        text.push_str(&format!("\u{1b}[{NAME_ROW};{column}H"));
        Frame { text, clickable }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) const WIDE: Size = Size {
        columns: 100,
        rows: 30,
    };

    pub(crate) fn approval(name: &str) -> Approval {
        Approval::new(
            Supplied::new("http://localhost:7280"),
            "041 977".to_owned(),
            Supplied::name(name).unwrap(),
        )
    }

    /// What a terminal shows of `frame`: each line at its row, without
    /// the sequences that place it.
    pub(crate) fn shown(frame: &Frame) -> Vec<String> {
        let text = frame.text.strip_prefix("\u{1b}[2J").expect("it clears");
        let mut lines = Vec::new();
        for (row, placed) in (1..).zip(text.split("\u{1b}[").skip(1)) {
            let (place, line) = placed.split_once('H').expect("a place");
            if place == format!("{row};1") {
                lines.push(line.to_owned());
            }
        }
        lines
    }

    fn approve(name: &str) -> Option<Verdict> {
        Some(Verdict::Approve(Supplied::name(name).unwrap()))
    }

    /// Takes every key of `bytes`, and gives the first verdict.
    fn after(approval: &mut Approval, bytes: &[u8]) -> Option<Verdict> {
        approval.take(bytes, WIDE)
    }

    /// Pasted text never chooses or presses a button and never cancels:
    /// between the terminal's two marks only characters count, and they
    /// go into the name. The marks are known however the reads cut them.
    #[test]
    fn pasted_text_presses_nothing_and_goes_into_the_name() {
        let pasted = "\u{1b}[200~ two\t\r\n\u{1b}\u{3}\u{1b}[D\u{1b}[<0;5;11M\u{1b}[<0;5;11m\u{7f}\u{1b}[201~";
        let mut dialog = approval("Safari");
        assert_eq!(after(&mut dialog, pasted.as_bytes()), None);
        assert_eq!((dialog.chosen, dialog.pressed), (Button::Cancel, None));
        assert_eq!(dialog.name, "Safari two");
        // After the paste the keys count again.
        assert_eq!(after(&mut dialog, b"\r"), Some(Verdict::Cancel));
        assert_eq!(after(&mut dialog, b"\t\r"), approve("Safari two"));

        // Cut anywhere after the first byte, the paste is the same paste.
        // An escape alone before any paste is the Escape key, which only
        // cancels.
        let first = after(&mut approval("Safari"), &pasted.as_bytes()[..1]);
        assert_eq!(first, Some(Verdict::Cancel));
        for cut in 2..pasted.len() {
            let mut dialog = approval("Safari");
            let (first, second) = pasted.as_bytes().split_at(cut);
            assert_eq!(after(&mut dialog, first), None, "cut at {cut}");
            assert_eq!(after(&mut dialog, second), None, "cut at {cut}");
            assert!(!dialog.pasting, "cut at {cut}");
            assert_eq!(dialog.chosen, Button::Cancel, "cut at {cut}");
            assert_eq!(dialog.name, "Safari two", "cut at {cut}");
        }
        // A paste that has not ended yet has pressed nothing either, and
        // a second mark that begins one changes nothing.
        let mut dialog = approval("Safari");
        assert_eq!(after(&mut dialog, b"\x1b[200~\x1b[200~\t\r"), None);
        assert_eq!(after(&mut dialog, b"\t\r\x1b"), None);
        assert_eq!(after(&mut dialog, b"\x1b[201~\r"), Some(Verdict::Cancel));
    }

    /// A key whose bytes two reads share is that key, and an escape that
    /// ends a read alone is the Escape key. What is too long to be a key
    /// is not waited for.
    #[test]
    fn a_key_that_two_reads_share_is_that_key() {
        let mut dialog = approval("Safari");
        assert_eq!(after(&mut dialog, b"\x1b["), None);
        assert_eq!(after(&mut dialog, b"D"), None);
        assert_eq!(dialog.chosen, Button::Approve);
        assert_eq!(after(&mut dialog, b"\x1b[<0;20;1"), None);
        assert_eq!(after(&mut dialog, b"1M\x1b[<0;20;11"), None);
        assert_eq!(after(&mut dialog, b"m"), Some(Verdict::Cancel));
        assert_eq!(
            after(&mut approval("Safari"), b"\t\x1b"),
            Some(Verdict::Cancel)
        );
        assert_eq!(unfinished(b"ab"), 2);
        assert_eq!(unfinished(b"ab\x1b"), 2);
        assert_eq!(unfinished(b"\x1b[Dab\x1b[20"), 5);
        assert_eq!(unfinished(b"\x1b[D"), 3);
        assert_eq!(unfinished(b"\x1bx"), 2);
        assert_eq!(unfinished(b"a\x1b[;;;;;;;;;;;;;;"), 1, "16 bytes are kept");
        assert_eq!(unfinished(b"a\x1b[;;;;;;;;;;;;;;;"), 18, "17 are not");
        let mut dialog = approval("Safari");
        assert_eq!(after(&mut dialog, b"\x1b[;;;;;;;;;;;;;;;"), None);
        assert!(dialog.held.is_empty());
    }

    /// The dialog shows the address, the check number, the name and the
    /// two buttons, each line at its own row, with Cancel chosen.
    #[test]
    fn the_dialog_shows_the_check_number_the_name_and_two_buttons() {
        let frame = approval("Safari, iPhone").frame(WIDE);
        assert!(frame.clickable);
        assert_eq!(
            shown(&frame),
            [
                "A browser entered the pairing code.",
                "",
                "  Address it used: \"http://localhost:7280\"",
                "  Check number:    041 977",
                "",
                "Approve only if that browser shows the same check number.",
                "",
                "  Name: \"Safari, iPhone\"",
                "        Type to change the name.",
                "",
                "  [  Approve  ]   [> Cancel <]",
                "",
                "Tab or an arrow key chooses a button, and Enter presses it. A click presses one \
                 too.",
                "Escape or Ctrl+C cancels.",
            ]
        );
        assert!(frame.text.ends_with("\u{1b}[8;24H"), "{:?}", frame.text);
    }

    /// Cancel is chosen at the start, so Enter alone pairs nobody. Tab
    /// and the arrows choose, and Enter presses what is chosen.
    #[test]
    fn enter_presses_the_chosen_button_and_cancel_is_chosen_first() {
        assert_eq!(after(&mut approval("Safari"), b"\r"), Some(Verdict::Cancel));
        assert_eq!(after(&mut approval("Safari"), b"\n"), Some(Verdict::Cancel));
        for chooses in [
            &b"\t"[..],
            b"\x1b[Z",
            b"\x1b[D",
            b"\x1bOD",
            b"\t\t\t",
            b"\x1b[C\x1b[D",
            b"\x1b[D\x1b[D",
        ] {
            let mut approval = approval("Safari");
            assert_eq!(after(&mut approval, chooses), None);
            let line = &shown(&approval.frame(WIDE))[10];
            assert_eq!(line, "  [> Approve <]   [  Cancel  ]", "{chooses:?}");
            assert_eq!(
                after(&mut approval, b"\r"),
                approve("Safari"),
                "{chooses:?}"
            );
        }
        for stays in [
            &b""[..],
            b"\t\t",
            b"\x1b[C",
            b"\x1bOC",
            b"\x1b[D\x1b[C",
            b"\x1b[A\x1b[B",
        ] {
            let mut approval = approval("Safari");
            assert_eq!(after(&mut approval, stays), None);
            assert_eq!(
                after(&mut approval, b"\r"),
                Some(Verdict::Cancel),
                "{stays:?}"
            );
        }
    }

    /// Escape cancels and Ctrl+C interrupts, whatever is chosen, and what
    /// follows a verdict is not looked at.
    #[test]
    fn escape_cancels_and_ctrl_c_interrupts() {
        for chosen in [&b""[..], b"\t"] {
            let mut dialog = approval("Safari");
            after(&mut dialog, chosen);
            assert_eq!(after(&mut dialog.clone(), b"\x1b"), Some(Verdict::Cancel));
            assert_eq!(
                after(&mut dialog.clone(), b"\x03"),
                Some(Verdict::Interrupt)
            );
            assert_eq!(after(&mut dialog, b"\x1bx\t\r"), Some(Verdict::Cancel));
        }
    }

    /// Typing changes the name and presses nothing: not `y`, not `yes`,
    /// not a space. The browser is approved under the name as typed,
    /// trimmed, or under the suggested one when nothing is left of it.
    #[test]
    fn typing_changes_the_name_and_presses_nothing() {
        let mut dialog = approval("Safari");
        assert_eq!(after(&mut dialog, b"yes y Y \x7f"), None);
        assert_eq!(shown(&dialog.frame(WIDE))[7], "  Name: \"Safariyes y Y\"");
        assert_eq!(after(&mut dialog, b"\r"), Some(Verdict::Cancel));

        let mut dialog = approval("Safari");
        let erase = [0x7f; 6];
        assert_eq!(after(&mut dialog, &erase), None);
        assert_eq!(shown(&dialog.frame(WIDE))[7], "  Name: \"\"");
        assert_eq!(dialog.name().text(), "Safari", "nothing is left");
        assert_eq!(after(&mut dialog, b"\x08\x08"), None, "nothing to erase");
        assert_eq!(after(&mut dialog, "  B\u{fc}ro-Laptop  ".as_bytes()), None);
        assert_eq!(after(&mut dialog, b"\t\r"), approve("B\u{fc}ro-Laptop"));
    }

    /// A name takes 64 bytes and no more, whole characters only, and no
    /// control character.
    #[test]
    fn a_name_takes_64_bytes_of_whole_characters() {
        let mut dialog = approval("S");
        assert_eq!(after(&mut dialog, "a".repeat(62).as_bytes()), None);
        assert_eq!(dialog.name.len(), 63);
        assert_eq!(after(&mut dialog, "\u{e9}".as_bytes()), None);
        assert_eq!(dialog.name.len(), 63, "two bytes do not fit");
        assert_eq!(after(&mut dialog, b"bc"), None);
        assert_eq!(dialog.name.len(), 64);
        assert!(dialog.name.ends_with("ab"));
        let mut dialog = approval("S");
        dialog.typed('\u{9b}');
        dialog.typed('\u{7}');
        assert_eq!(dialog.name, "S");
        assert_eq!(after(&mut dialog, b"\x01\x02\x1f"), None);
        assert_eq!(dialog.name, "S");
    }

    fn click(column: u16, row: u16) -> Vec<u8> {
        format!("\u{1b}[<0;{column};{row}M\u{1b}[<0;{column};{row}m").into_bytes()
    }

    /// A click presses the button it is on: every column of the button
    /// and none beside it, on the buttons' row alone.
    #[test]
    fn a_click_presses_the_button_it_is_on() {
        assert_eq!(Button::Approve.columns(), (3, 15));
        assert_eq!(Button::Cancel.columns(), (19, 30));
        for column in 1..=40 {
            let verdict = after(&mut approval("Safari"), &click(column, 11));
            let expected = match column {
                3..=15 => approve("Safari"),
                19..=30 => Some(Verdict::Cancel),
                _ => None,
            };
            assert_eq!(verdict, expected, "column {column}");
            for row in [10, 12] {
                assert_eq!(after(&mut approval("Safari"), &click(column, row)), None);
            }
        }
    }

    /// The mouse must go down and come up on the same button: a press
    /// that is let go elsewhere, a release without a press, another mouse
    /// button and a click with a key held press nothing. A press chooses
    /// its button until the mouse comes up elsewhere or goes down beside
    /// the buttons: then Cancel is chosen again, and Enter pairs nobody.
    #[test]
    fn the_mouse_must_go_down_and_come_up_on_the_same_button() {
        let nothing: [&[u8]; 9] = [
            b"\x1b[<0;5;11M",
            b"\x1b[<0;5;11m",
            b"\x1b[<0;5;11M\x1b[<0;20;11m",
            b"\x1b[<0;20;11M\x1b[<0;5;11m",
            b"\x1b[<0;5;11M\x1b[<0;5;10m\x1b[<0;5;11m",
            b"\x1b[<1;5;11M\x1b[<1;5;11m",
            b"\x1b[<2;5;11M\x1b[<2;5;11m",
            b"\x1b[<4;5;11M\x1b[<4;5;11m",
            b"\x1b[<0;5;11;1M\x1b[<0;5;11;1m",
        ];
        for bytes in nothing {
            assert_eq!(after(&mut approval("Safari"), bytes), None, "{bytes:?}");
        }
        let mut dialog = approval("Safari");
        after(&mut dialog, b"\x1b[<0;5;11M");
        assert_eq!(dialog.chosen, Button::Approve);
        after(&mut dialog, b"\x1b[<0;40;11M");
        assert_eq!((dialog.chosen, dialog.pressed), (Button::Cancel, None));
        after(&mut dialog, b"\x1b[<0;20;11M");
        assert_eq!(dialog.chosen, Button::Cancel);
        for slid in [&b"\x1b[<0;5;11M\x1b[<0;5;10m\r"[..], b"\t\x1b[<0;40;5M\r"] {
            let cancelled = after(&mut approval("Safari"), slid);
            assert_eq!(cancelled, Some(Verdict::Cancel), "{slid:?}");
        }
        // Without the mouse the choice stays as the keys left it.
        let chosen = after(&mut approval("Safari"), b"\t\x1b[<0;40;5m\r");
        assert_eq!(chosen, approve("Safari"));
    }

    /// A terminal that does not show both buttons whole takes no click,
    /// and says nothing of clicks. Its lines are cut to its width.
    #[test]
    fn a_terminal_too_small_for_the_buttons_takes_no_click() {
        let fits = Size {
            columns: 30,
            rows: 11,
        };
        for (size, clickable) in [
            (fits, true),
            (
                Size {
                    columns: 29,
                    ..fits
                },
                false,
            ),
            (Size { rows: 10, ..fits }, false),
        ] {
            let mut dialog = approval("Safari");
            let frame = dialog.frame(size);
            assert_eq!(frame.clickable, clickable, "{size:?}");
            let keys = keys(&click(5, 11));
            let verdict = keys.into_iter().find_map(|key| dialog.key(key, size));
            assert_eq!(verdict.is_some(), clickable, "{size:?}");
            let lines = shown(&frame);
            assert!(lines.iter().all(|line| line.chars().count() <= 30));
            assert!(!lines[12].contains("click"));
            assert_eq!(
                lines[12],
                "Tab or an arrow key chooses a "[..usize::from(size.columns)]
            );
        }
        let narrow = Size {
            columns: 12,
            rows: 30,
        };
        let frame = approval("Safari, iPhone").frame(narrow);
        assert_eq!(shown(&frame)[7], "  Name: \"Saf");
        assert!(frame.text.ends_with("\u{1b}[8;12H"));
    }

    /// A browser's own text cannot move the buttons or draw anything: it
    /// is shown cleaned, in quotes, on its one line.
    #[test]
    fn a_browsers_text_is_cleaned_and_stays_on_its_line() {
        let dialog = Approval::new(
            Supplied::new("http://localhost:7280\r\n\u{1b}[1A"),
            "041 977".to_owned(),
            Supplied::name("\u{1b}[2JEvil\"\r\n[> Approve <]").unwrap(),
        );
        let frame = dialog.frame(WIDE);
        let lines = shown(&frame);
        assert_eq!(lines.len(), 14);
        assert_eq!(lines[2], "  Address it used: \"http://localhost:7280[1A\"");
        assert_eq!(lines[7], "  Name: \"[2JEvil\\\"[> Approve <]\"");
        assert_eq!(lines[10], "  [  Approve  ]   [> Cancel <]");
        assert_eq!(frame.text.matches('\u{1b}').count(), 16);
        assert!(!frame.text.contains(['\r', '\n']));
    }

    /// Each key is read from the bytes a terminal sends for it, and what
    /// is no key this dialog knows does nothing or cancels.
    #[test]
    fn keys_are_read_from_the_bytes_a_terminal_sends() {
        use Key::{Backspace, Enter, Escape, Interrupt, Left, Other, Right, Tab, Typed};
        assert_eq!(keys(b""), []);
        assert_eq!(
            keys("a\u{e9}\u{20ac}\u{1f600} ".as_bytes()),
            [
                Typed('a'),
                Typed('\u{e9}'),
                Typed('\u{20ac}'),
                Typed('\u{1f600}'),
                Typed(' ')
            ]
        );
        assert_eq!(
            keys(b"\r\n\t\x7f\x08\x03"),
            [Enter, Enter, Tab, Backspace, Backspace, Interrupt]
        );
        assert_eq!(keys(b"\x1b"), [Escape]);
        assert_eq!(keys(b"\x1b\x1b"), [Escape, Escape]);
        assert_eq!(keys(b"\x1bx"), [Escape, Typed('x')]);
        assert_eq!(keys(b"\x1bO"), [Escape, Typed('O')]);
        assert_eq!(
            keys(b"\x1b[C\x1b[D\x1b[Z\x1bOC\x1bOD"),
            [Right, Left, Tab, Right, Left]
        );
        assert_eq!(
            keys(b"\x1b[A\x1b[B\x1bOA\x1b[H"),
            [Other, Other, Other, Other]
        );
        assert_eq!(keys(b"\x1b[1;5C\x1b[3~a"), [Other, Other, Typed('a')]);
        assert_eq!(
            keys(b"\x1b[200~\x1b[201~\x1b[20~\x1b[2000~"),
            [Key::PasteBegins, Key::PasteEnds, Other, Other]
        );
        assert_eq!(keys(b"\x1b[<0;5"), [Other], "a sequence cut short");
        assert_eq!(keys(b"\x1b["), [Other]);
        assert_eq!(keys(b"\x00\x01\x1f"), [Other, Other, Other]);
        assert_eq!(keys(b"\xffa\xc3"), [Other, Typed('a'), Other]);
        assert_eq!(
            keys(b"\x1b[<0;3;11M\x1b[<0;65535;1m"),
            [Key::Pressed(3, 11), Key::Released(65535, 1)]
        );
        for other in [
            &b"\x1b[<0;3M"[..],
            b"\x1b[<0;3;x M",
            b"\x1b[<0;3;65536M",
            b"\x1b[<;3;11M",
            b"\x1b[<32;3;11M",
            b"\x1b[<0;3;11;M",
            b"\x1b[0;3;11M",
            b"\x1b[<0;3;\xff1M",
        ] {
            assert_eq!(keys(other)[0], Other, "{other:?}");
        }
    }
}
