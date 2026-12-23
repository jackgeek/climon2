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
//! - Approve can be pressed only on a terminal that shows the address, the
//!   check number and both buttons whole, as the dialog was last drawn. A
//!   terminal too small for that shows no part of the dialog: it says
//!   that it is too small, and only Escape and Ctrl+C do anything there.
//! - A terminal that changed its size shows the dialog with Cancel chosen.
use super::keys::{Key, keys, unfinished};
use crate::supplied::{self, Supplied};

/// The size of a terminal.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Size {
    pub(crate) columns: u16,
    pub(crate) rows: u16,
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
    /// each line at its own row.
    pub(crate) text: String,
    /// Whether a click can press a button: the dialog is shown, with both
    /// buttons whole.
    pub(crate) clickable: bool,
}

/// The columns before the buttons, and between them.
const INDENT: u16 = 2;
const GAP: u16 = 3;
/// The rows of the address, the check number, the name and the buttons,
/// counted from 1.
const ADDRESS_ROW: u16 = 3;
const NUMBER_ROW: u16 = 4;
const NAME_ROW: u16 = 8;
const BUTTON_ROW: u16 = 11;
/// What a terminal too small to show the dialog shows in its place.
const TOO_SMALL: [&str; 3] = [
    "The terminal is too small to approve here.",
    "Enlarge it to see the dialog.",
    "Escape or Ctrl+C cancels.",
];
/// What begins the name's line.
const NAME: &str = "  Name: ";

/// What draws `lines` on a cleared terminal of `size`, from its first row
/// down, and leaves the cursor at the row and column `cursor`, counted
/// from 1 and kept on the screen. Each line is cut to the terminal's
/// width, and only the rows that the terminal has are written: a terminal
/// puts what is written past its last row on that row.
fn placed(lines: &[String], (row, column): (u16, usize), size: Size) -> String {
    let columns = usize::from(size.columns);
    let mut text = "\u{1b}[2J".to_owned();
    for (row, line) in (1..=size.rows).zip(lines) {
        let cut: String = line.chars().take(columns).collect();
        text.push_str(&format!("\u{1b}[{row};1H{cut}"));
    }
    text.push_str(&format!("\u{1b}[{row};{}H", column.min(columns)));
    text
}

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
    /// The size of the terminal that the dialog was last drawn on, when it
    /// was drawn whole there. None before the first drawing, and after one
    /// on a terminal too small for it.
    shown: Option<Size>,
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
            shown: None,
        }
    }

    /// The name the browser is approved under: what the user has typed,
    /// or what the browser suggested when nothing of that is left.
    pub(crate) fn name(&self) -> Supplied {
        Supplied::name(&self.name).unwrap_or_else(|| self.suggested.clone())
    }

    /// Whether a terminal of `size` has room to show whole what an
    /// approval rests on: the address, the check number and both buttons.
    /// Only then is the dialog drawn.
    fn fits(&self, size: Size) -> bool {
        let lines = self.lines();
        let needed = [ADDRESS_ROW, NUMBER_ROW, BUTTON_ROW].map(|row| &lines[usize::from(row) - 1]);
        let wide_enough = |line: &&String| line.chars().count() <= usize::from(size.columns);
        size.rows >= BUTTON_ROW && needed.iter().all(wide_enough)
    }

    /// Whether a terminal of `size` shows the dialog now: it was last
    /// drawn whole, on a terminal of this very size. Only then does a key
    /// or a click do more than cancel.
    fn shown_on(&self, size: Size) -> bool {
        self.shown == Some(size)
    }

    /// The button at `column` and `row` of the dialog.
    fn button_at(column: u16, row: u16) -> Option<Button> {
        let within = |button: &Button| {
            let (first, last) = button.columns();
            (first..=last).contains(&column)
        };
        let on_row = row == BUTTON_ROW;
        Button::BOTH.into_iter().filter(|_| on_row).find(within)
    }

    /// The terminal will show something else than it did: Cancel is the
    /// chosen button, and no click is under way.
    fn reset(&mut self) {
        self.chosen = Button::Cancel;
        self.pressed = None;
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
            None
        } else if self.pasting {
            self.pasted(key, size);
            None
        } else {
            self.key(key, size)
        }
    }

    /// Takes a key of pasted text: a character goes into the name, on a
    /// terminal that shows the dialog, and nothing else does anything.
    fn pasted(&mut self, key: Key, size: Size) {
        if let Key::Typed(character) = key
            && self.shown_on(size)
        {
            self.typed(character);
        }
    }

    /// Takes `key`, which was typed or clicked, in a terminal of `size`,
    /// and gives what it decided, if anything. Escape and Ctrl+C always
    /// decide. Anything else counts only on a terminal that shows the
    /// dialog: on one too small for it, and on one that changed its size
    /// and was not drawn on since, it is dropped.
    pub(crate) fn key(&mut self, key: Key, size: Size) -> Option<Verdict> {
        if matches!(key, Key::Escape | Key::Interrupt) {
            return Some(stops(key));
        }
        if !self.shown_on(size) {
            return None;
        }
        self.shown_key(key)
    }

    /// Takes `key` in a terminal that shows the dialog.
    fn shown_key(&mut self, key: Key) -> Option<Verdict> {
        match key {
            Key::Enter => Some(self.press(self.chosen)),
            Key::Released(column, row) => self.released(column, row),
            other => {
                self.moved(other);
                None
            }
        }
    }

    /// Takes a key that decides nothing: one that chooses a button, or
    /// one that changes the name.
    fn moved(&mut self, key: Key) {
        match key {
            Key::Tab => self.chosen = self.chosen.other(),
            Key::Left => self.chosen = Button::Approve,
            Key::Right => self.chosen = Button::Cancel,
            other => self.edited(other),
        }
    }

    /// Takes a key that is none of the keyboard's choosing keys: the
    /// mouse going down, or one that changes the name.
    fn edited(&mut self, key: Key) {
        match key {
            Key::Pressed(column, row) => self.pressed(column, row),
            Key::Typed(character) => self.typed(character),
            Key::Backspace => drop(self.name.pop()),
            _ => {}
        }
    }

    /// The mouse went down: on a button, that button is chosen, and
    /// anywhere else Cancel is.
    fn pressed(&mut self, column: u16, row: u16) {
        self.pressed = Self::button_at(column, row);
        self.chosen = self.pressed.unwrap_or(Button::Cancel);
    }

    /// The mouse came up: on the button it went down on, that button is
    /// pressed. Anywhere else nothing is pressed and Cancel is the chosen
    /// one again, so a click that slid off Approve leaves no Enter that
    /// approves.
    fn released(&mut self, column: u16, row: u16) -> Option<Verdict> {
        let pressed = self.pressed.take()?;
        if Self::button_at(column, row) == Some(pressed) {
            return Some(self.press(pressed));
        }
        self.chosen = Button::Cancel;
        None
    }

    /// A character was typed: it joins the name while the name has room.
    fn typed(&mut self, character: char) {
        let fits = self.name.len() + character.len_utf8() <= supplied::MOST;
        if fits && !character.is_control() {
            self.name.push(character);
        }
    }

    /// The lines of the dialog, from the first row down.
    fn lines(&self) -> Vec<String> {
        let approve = Button::Approve.drawn(self.chosen == Button::Approve);
        let cancel = Button::Cancel.drawn(self.chosen == Button::Cancel);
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
            "Tab or an arrow key chooses a button, and Enter presses it. A click presses one too."
                .to_owned(),
            "Escape or Ctrl+C cancels.".to_owned(),
        ]
    }

    /// Draws the dialog for a terminal of `size`, which shows it from now
    /// on: each line at its own row and cut to the terminal's width, and
    /// the cursor after the name. A terminal too small to show the dialog
    /// gets [`TOO_SMALL`] in its place. On a terminal of another size than
    /// the dialog was last drawn on, Cancel is the chosen button again.
    pub(crate) fn frame(&mut self, size: Size) -> Frame {
        let clickable = self.drawn_on(size);
        let (lines, cursor) = if clickable {
            (self.lines(), (NAME_ROW, self.after_name()))
        } else {
            (TOO_SMALL.map(str::to_owned).to_vec(), (1, 1))
        };
        Frame {
            text: placed(&lines, cursor, size),
            clickable,
        }
    }

    /// Takes note that the terminal of `size` is drawn on now, and gives
    /// whether it has room for the dialog. When it is of another size than
    /// the dialog was last drawn on, nothing that was chosen or pressed
    /// there is kept.
    fn drawn_on(&mut self, size: Size) -> bool {
        let fits = self.fits(size);
        if !self.shown_on(size) {
            self.reset();
        }
        self.shown = fits.then_some(size);
        fits
    }

    /// The column after the name as it is shown.
    fn after_name(&self) -> usize {
        NAME.len() + Supplied::new(&self.name).to_string().chars().count()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) const WIDE: Size = Size {
        columns: 100,
        rows: 30,
    };

    /// The dialog for a browser that suggests `name`, drawn on a terminal
    /// of [`WIDE`].
    pub(crate) fn approval(name: &str) -> Approval {
        let mut approval = undrawn(name);
        approval.frame(WIDE);
        approval
    }

    /// The same dialog before it is drawn anywhere.
    fn undrawn(name: &str) -> Approval {
        Approval::new(
            Supplied::new("http://localhost:7280"),
            "041 977".to_owned(),
            Supplied::name(name).unwrap(),
        )
    }

    /// What a terminal of `size` shows after it took `text`, row by row,
    /// without the blanks that end a row: the emulated host terminal that
    /// the end-to-end tests use, with no line wrapped, as the command has
    /// it while the dialog is open (`console.rs`).
    pub(crate) fn screen(text: &str, size: Size) -> Vec<String> {
        let drawn = format!("\u{1b}[?7l{text}");
        let rows = climon2_test_term::drawn_rows(drawn.as_bytes(), size.rows, size.columns);
        rows.iter().map(|row| row.trim_end().to_owned()).collect()
    }

    /// The lines of `frame` on a terminal with room for all of it.
    pub(crate) fn shown(frame: &Frame) -> Vec<String> {
        let roomy = Size {
            columns: 200,
            rows: 50,
        };
        let mut lines = screen(&frame.text, roomy);
        while lines.last().is_some_and(String::is_empty) {
            lines.pop();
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

    /// Approve can be pressed, by a key or by a click, only on a terminal
    /// that shows the address, the check number and both buttons whole. One
    /// with just room for them shows the dialog down to its buttons, and
    /// nothing over them. A smaller one shows no part of the dialog: it
    /// says that it is too small, and only Escape and Ctrl+C do anything,
    /// which is to cancel.
    #[test]
    fn a_terminal_too_small_for_the_dialog_approves_nothing() {
        let whole = shown(&approval("Safari").frame(WIDE));
        let needed = [2, 3, 10].map(|line| whole[line].chars().count());
        let fits = Size {
            columns: *needed.iter().max().unwrap() as u16,
            rows: 11,
        };
        let mut dialog = undrawn("Safari");
        let frame = dialog.frame(fits);
        assert!(frame.clickable);
        let cut = |line: &String| line.chars().take(fits.columns.into()).collect::<String>();
        let expected: Vec<String> = whole[..11].iter().map(cut).collect();
        assert_eq!(screen(&frame.text, fits), expected);
        assert_eq!(expected[2], whole[2], "the address is whole");
        assert_eq!(expected[3], whole[3], "the check number is whole");
        assert_eq!(expected[10], whole[10], "the buttons are whole");
        assert_eq!(dialog.take(b"\t\r", fits), approve("Safari"));
        let mut dialog = undrawn("Safari");
        dialog.frame(fits);
        assert_eq!(dialog.take(&click(5, 11), fits), approve("Safari"));

        for size in [
            Size {
                columns: fits.columns - 1,
                ..fits
            },
            Size { rows: 10, ..fits },
            Size { rows: 2, ..fits },
            Size {
                columns: 7,
                rows: 1,
            },
        ] {
            let mut dialog = undrawn("Safari");
            let frame = dialog.frame(size);
            assert!(!frame.clickable, "{size:?}");
            let cut = |line: &&str| line.chars().take(size.columns.into()).collect::<String>();
            let mut expected: Vec<String> = TOO_SMALL.iter().map(cut).collect();
            expected.resize(size.rows.into(), String::new());
            assert_eq!(screen(&frame.text, size), expected, "{size:?}");
            assert!(frame.text.ends_with("\u{1b}[1;1H"), "the cursor: {size:?}");
            let clicked = click(5, 11);
            let pasted = b"\x1b[200~pasted\x1b[201~";
            let tried: [&[u8]; 6] = [b"\t\r", b"\x1b[D\r", b"\r", b"yes\r", &clicked, pasted];
            for keys in tried {
                assert_eq!(dialog.take(keys, size), None, "{size:?} {keys:?}");
            }
            assert_eq!(dialog.name, "Safari", "{size:?}");
            assert_eq!(dialog.chosen, Button::Cancel, "{size:?}");
            assert_eq!(dialog.take(b"\x1b", size), Some(Verdict::Cancel));
            assert_eq!(dialog.take(b"\x03", size), Some(Verdict::Interrupt));
        }
        assert_eq!(
            TOO_SMALL,
            [
                "The terminal is too small to approve here.",
                "Enlarge it to see the dialog.",
                "Escape or Ctrl+C cancels.",
            ]
        );
    }

    /// A terminal that was too small and is enlarged shows the dialog
    /// again with Cancel chosen, whatever was chosen before, and a click
    /// that began before does not end on a button.
    #[test]
    fn an_enlarged_terminal_shows_the_dialog_with_cancel_chosen() {
        let small = Size { rows: 10, ..WIDE };
        let mut dialog = approval("Safari");
        assert_eq!(after(&mut dialog, b"\t"), None);
        assert_eq!(
            shown(&dialog.frame(WIDE))[10],
            "  [> Approve <]   [  Cancel  ]"
        );
        dialog.frame(small);
        assert_eq!(
            shown(&dialog.frame(WIDE))[10],
            "  [  Approve  ]   [> Cancel <]"
        );
        assert_eq!(after(&mut dialog, b"\r"), Some(Verdict::Cancel));

        let mut dialog = approval("Safari");
        assert_eq!(after(&mut dialog, b"\x1b[<0;5;11M"), None);
        dialog.frame(small);
        dialog.frame(WIDE);
        assert_eq!(after(&mut dialog, b"\x1b[<0;5;11m"), None);
        assert_eq!(after(&mut dialog, b"\r"), Some(Verdict::Cancel));
    }

    /// A key or a click counts only on the terminal the dialog was last
    /// drawn on. Before the first drawing, and on a terminal that changed
    /// its size since, whatever it shows, nothing is chosen, pressed or
    /// typed, and Escape and Ctrl+C still cancel. Drawn again there, the
    /// dialog has Cancel chosen.
    #[test]
    fn a_key_counts_only_where_the_dialog_was_last_drawn() {
        let other = Size { rows: 29, ..WIDE };
        let small = Size { rows: 10, ..WIDE };
        let clicked = click(5, 11);
        let pasted = b"\x1b[200~pasted\x1b[201~";
        let tried: [&[u8]; 5] = [b"\t\r", b"\x1b[D\r", b"yes", &clicked, pasted];
        // Never drawn; drawn on a terminal that was enlarged since; and
        // drawn whole on a terminal of another size than it has now.
        let mut never = undrawn("Safari");
        let mut enlarged = undrawn("Safari");
        enlarged.frame(small);
        let mut resized = undrawn("Safari");
        resized.frame(other);
        for dialog in [&mut never, &mut enlarged, &mut resized] {
            for keys in tried {
                assert_eq!(dialog.take(keys, WIDE), None, "{keys:?}");
            }
            assert_eq!(
                (dialog.name.as_str(), dialog.chosen),
                ("Safari", Button::Cancel)
            );
            assert_eq!(dialog.clone().take(b"\x1b", WIDE), Some(Verdict::Cancel));
            assert_eq!(dialog.clone().take(b"\x03", WIDE), Some(Verdict::Interrupt));
            assert!(dialog.frame(WIDE).clickable);
            assert_eq!(dialog.take(b"\t\r", WIDE), approve("Safari"));
        }
        // A choice made on a terminal of one size does not outlast it.
        let mut dialog = approval("Safari");
        assert_eq!(after(&mut dialog, b"\t"), None);
        assert_eq!(dialog.take(b"\r", other), None);
        assert_eq!(
            shown(&dialog.frame(other))[10],
            "  [  Approve  ]   [> Cancel <]"
        );
        assert_eq!(dialog.take(b"\r", other), Some(Verdict::Cancel));
    }

    /// A narrow terminal that still shows the dialog cuts the other lines
    /// at its width and keeps the cursor on the screen.
    #[test]
    fn a_long_name_is_cut_at_the_terminals_width() {
        let name = "A name that is longer than the widest line of the dialog";
        let narrow = Size {
            columns: 42,
            rows: 30,
        };
        let frame = undrawn(name).frame(narrow);
        assert!(frame.clickable);
        assert_eq!(
            screen(&frame.text, narrow)[7],
            format!("  Name: \"{}", &name[..33])
        );
        assert!(frame.text.ends_with("\u{1b}[8;42H"));
    }

    /// A browser's own text cannot move the buttons or draw anything: it
    /// is shown cleaned, in quotes, on its one line.
    #[test]
    fn a_browsers_text_is_cleaned_and_stays_on_its_line() {
        let mut dialog = Approval::new(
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
}
