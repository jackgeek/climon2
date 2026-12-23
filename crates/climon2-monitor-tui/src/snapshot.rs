//! Snapshot mode (#1508;
//! docs/for-humans/behaviour/monitor/text-selection.md, "Snapshot mode"):
//! the monitor's whole screen, frozen as one frame showed it, and the text
//! selection the user marks on it. The [`Picture`] holds only what each
//! host cell of that frame showed, as plain text, taken once: nothing a
//! session does afterwards reaches it, so a copy is always text the frame
//! showed. Each screen row copies as one line, without styles: a concealed
//! cell as a space, nothing for a character that draws nothing, and no
//! control character. Over [`selection::CAP`] bytes a copy is refused
//! whole. Nothing here writes anything: the interface writes a copy, and
//! only when the user asked for it.
use crate::mouse::{Mouse, Stroke};
use crate::screen::{Freeze, Frozen, Stretch, Subject};
use crate::selection::{self, Copy};
use ratatui::buffer::{Buffer, Cell, CellWidth};
use ratatui::style::Modifier;

/// What turning Snapshot mode on says where the band has no control slot
/// to say it in (chrome.md, "The header").
pub(crate) const CUE: &str = "Snapshot: select and right-click to copy, type to return";

/// A host cell, by its row and then its column, from 0: in reading order.
type At = (u16, u16);

/// A text selection on the picture: a run from one cell to another in
/// reading order, or the rectangle between them.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Marked {
    rectangle: bool,
    anchor: At,
    head: At,
}

impl Marked {
    /// The first and the last column selected on `row`, before the row's
    /// width is known.
    fn columns(&self, row: u16) -> (u16, u16) {
        let (start, end) = (self.anchor.min(self.head), self.anchor.max(self.head));
        if self.rectangle {
            return (
                self.anchor.1.min(self.head.1),
                self.anchor.1.max(self.head.1),
            );
        }
        (
            [0, start.1][usize::from(row == start.0)],
            [u16::MAX, end.1][usize::from(row == end.0)],
        )
    }

    /// The rows it covers, top first.
    fn rows(&self) -> std::ops::RangeInclusive<u16> {
        self.anchor.0.min(self.head.0)..=self.anchor.0.max(self.head.0)
    }
}

/// One row's cells: what each showed, or nothing for the second column of
/// a wide character.
type Row = Vec<Option<String>>;

/// What every host cell of one frame showed, as text, and the text
/// selection the user marks on it.
#[derive(Debug, Default)]
pub(crate) struct Picture {
    rows: Vec<Row>,
    /// The left button's press, until its release: a drag selects from it.
    pressed: Option<Marked>,
    marked: Option<Marked>,
}

/// What `cell` showed, as text: its character and the marks on it that
/// draw; a space for each of its columns where it is concealed or its
/// character draws nothing.
fn shown(cell: &Cell) -> String {
    let blank = " ".repeat(usize::from(cell.cell_width().max(1)));
    if cell.modifier.contains(Modifier::HIDDEN) {
        return blank;
    }
    let mut characters = cell.symbol().chars().filter(|each| !each.is_control());
    let first = characters.next().filter(|first| selection::draws(*first));
    first.map_or(blank, |first| {
        let marks = characters.filter(|mark| selection::draws(*mark));
        std::iter::once(first).chain(marks).collect()
    })
}

/// The cells of host row `y` of `buffer`.
fn row(buffer: &Buffer, y: u16) -> Row {
    let mut covered = 0;
    let columns = buffer.area.left()..buffer.area.right();
    columns
        .map(|x| {
            if covered > 0 {
                covered -= 1;
                return None;
            }
            let cell = &buffer[(x, y)];
            covered = cell.cell_width().saturating_sub(1);
            Some(shown(cell))
        })
        .collect()
}

/// The cells `from` to `to` of `cells` as one line. Where nothing but
/// blanks follows them, their trailing spaces go: the row ends there.
fn line(cells: &[Option<String>], from: usize, to: usize) -> String {
    let text = |cells: &[Option<String>]| cells.iter().flatten().cloned().collect::<String>();
    let mut selected = text(&cells[from..=to]);
    if text(&cells[to + 1..]).trim_end_matches(' ').is_empty() {
        selected.truncate(selected.trim_end_matches(' ').len());
    }
    selected
}

impl Picture {
    /// What `buffer`, a frame's cells, shows.
    pub(crate) fn of(buffer: &Buffer) -> Self {
        let rows = buffer.area.top()..buffer.area.bottom();
        Self {
            rows: rows.map(|y| row(buffer, y)).collect(),
            ..Self::default()
        }
    }

    /// The cell of the picture nearest host cell `(column, row)`, if the
    /// picture has any.
    fn at(&self, (column, row): (u16, u16)) -> Option<At> {
        let last = self.rows.len().checked_sub(1)?;
        let row = usize::from(row).min(last);
        let last = self.rows[row].len().checked_sub(1)?;
        let column = usize::from(column).min(last);
        u16::try_from(row).ok().zip(u16::try_from(column).ok())
    }

    /// The cells `marked` selects on `row`: the row, with its first and
    /// last selected column, a wide character whole by either of its
    /// columns.
    fn span(&self, marked: &Marked, row: u16) -> Option<Stretch> {
        let cells = self.rows.get(usize::from(row))?;
        let last = u16::try_from(cells.len().checked_sub(1)?).unwrap_or(u16::MAX);
        let (from, to) = marked.columns(row);
        let (from, to) = (from.min(last), to.min(last));
        // A row's first cell is never a wide character's second column.
        let covered = |column: &u16| cells[usize::from(*column)].is_none();
        let from = (0..=from).rev().find(|column| !covered(column))?;
        let to = (to + 1..=last).find(|column| !covered(column));
        Some((row, from, to.map_or(last, |next| next - 1)))
    }

    /// The cells `marked` selects: each row with its first and last
    /// selected column, top first.
    fn spans(&self, marked: &Marked) -> Vec<Stretch> {
        let rows = marked.rows();
        rows.filter_map(|row| self.span(marked, row)).collect()
    }

    /// The whole picture, as a run from its first cell to its last.
    fn whole(&self) -> Marked {
        let last = self.rows.len().saturating_sub(1);
        Marked {
            rectangle: false,
            anchor: (0, 0),
            head: (u16::try_from(last).unwrap_or(u16::MAX), u16::MAX),
        }
    }

    /// `marked` as text: each screen row one line, with a line break
    /// between two.
    fn text(&self, marked: &Marked) -> String {
        let spans = self.spans(marked);
        let lines = spans.iter().map(|(row, from, to)| {
            line(&self.rows[usize::from(*row)], (*from).into(), (*to).into())
        });
        lines.collect::<Vec<_>>().join("\n")
    }

    /// Takes `mouse`, any report while Snapshot mode is on and nothing
    /// covers the picture. The left button's press ends the text
    /// selection, and its drag selects from the press to where it is: a
    /// run, or with Alt held at the press a rectangle. The right button's
    /// press returns a [copy](Self::copy). The wheel and anything else do
    /// nothing.
    pub(crate) fn report(&mut self, mouse: Mouse) -> Option<Copy> {
        let at = self.at(mouse.host_cell())?;
        let stroke = mouse.stroke();
        if stroke == Stroke::Copy {
            return self.copy();
        }
        self.stroke(stroke, at);
        None
    }

    /// The left button's `stroke` at cell `at`; any other does nothing.
    fn stroke(&mut self, stroke: Stroke, at: At) {
        match stroke {
            Stroke::Press { alt } => {
                self.marked = None;
                self.pressed = Some(Marked {
                    rectangle: alt,
                    anchor: at,
                    head: at,
                });
            }
            Stroke::Drag => {
                let dragged = self.pressed.map(|pressed| Marked {
                    head: at,
                    ..pressed
                });
                self.marked = dragged.or(self.marked);
            }
            Stroke::Release => self.pressed = None,
            Stroke::Copy | Stroke::Other => {}
        }
    }

    /// Ends the text selection and returns its copy, or, with none, the
    /// copy of the whole picture: what a right-click and the Copy
    /// selection command ask for in Snapshot mode.
    pub(crate) fn copy(&mut self) -> Option<Copy> {
        self.pressed = None;
        let marked = self.marked.take().unwrap_or_else(|| self.whole());
        Copy::of(self.text(&marked))
    }

    /// The cells drawn as selected: each host row, from 0, with its first
    /// and last selected column.
    pub(crate) fn marks(&self) -> Vec<Stretch> {
        let marked = self.marked.as_ref();
        marked.map_or_else(Vec::new, |marked| self.spans(marked))
    }

    /// Whether there is a text selection on the picture.
    pub(crate) fn selected(&self) -> bool {
        self.marked.is_some()
    }
}

/// Snapshot mode while it is on: the frame it froze, what that frame
/// showed as text, and what it was a frame of.
pub(crate) struct Snapshot {
    frozen: Frozen,
    pub(crate) picture: Picture,
    pub(crate) subject: Subject,
}

impl Snapshot {
    /// Snapshot mode on `frozen`, a frame of `subject`.
    pub(crate) fn of(frozen: Frozen, subject: Subject) -> Self {
        Self {
            picture: Picture::of(frozen.buffer()),
            frozen,
            subject,
        }
    }

    /// What a frame draws of it: the frozen frame, and the cells of the
    /// text selection on it.
    pub(crate) fn freeze(&self) -> Freeze<'_> {
        Freeze {
            frozen: &self.frozen,
            marks: self.picture.marks(),
        }
    }

    /// Whether the frozen frame has no control slot to say the mode in,
    /// but a status bar for a notice to say it.
    pub(crate) fn notices(&self) -> bool {
        self.frozen.notices()
    }

    /// Whether the picture has outlived what it was a frame of: another
    /// session is selected, or none, or the session stopped being live, or
    /// became live (text-selection.md, "What turns it off").
    pub(crate) fn outlived(&self, now: &Subject) -> bool {
        self.subject != *now
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use ratatui::layout::Rect;
    use ratatui::style::{Color, Style};

    /// A frame's cells, `width` columns wide, showing `lines` from its
    /// top row.
    pub(crate) fn buffer(width: u16, lines: &[&str]) -> Buffer {
        let rows = u16::try_from(lines.len()).unwrap();
        let mut buffer = Buffer::empty(Rect::new(0, 0, width, rows));
        for (row, line) in (0..).zip(lines) {
            buffer.set_string(0, row, line, Style::default());
        }
        buffer
    }

    /// A report with button code `code` at host cell `column`, `row`, from
    /// 1.
    pub(crate) fn at(code: u16, column: u16, row: u16) -> Mouse {
        Mouse {
            code,
            column,
            row,
            released: false,
        }
    }

    /// The left button pressed at `from` with `held` added to its code,
    /// dragged to `to` and released there: cells by column and row, from 1.
    pub(crate) fn drag(picture: &mut Picture, held: u16, from: (u16, u16), to: (u16, u16)) {
        assert_eq!(picture.report(at(held, from.0, from.1)), None);
        assert_eq!(picture.report(at(held + 32, to.0, to.1)), None);
        let release = Mouse {
            released: true,
            ..at(held, to.0, to.1)
        };
        assert_eq!(picture.report(release), None);
    }

    fn text(text: &str) -> Option<Copy> {
        Some(Copy::Text(text.to_owned()))
    }

    const RIGHT: u16 = 2;
    const ALT: u16 = 8;

    /// CLP-05 (pure supplement): a right-click with no text selection, and
    /// Copy selection, copy the whole picture, each screen row one line
    /// without the blanks that end it, and again each time: a copy changes
    /// nothing. A picture of no cells copies nothing.
    #[test]
    fn clp_05_with_no_text_selection_the_whole_screen_copies() {
        let mut picture = Picture::of(&buffer(8, &["one  two", "  three", "", "four"]));
        assert!(!picture.selected());
        assert_eq!(picture.marks(), []);
        let whole = text("one  two\n  three\n\nfour");
        assert_eq!(picture.report(at(RIGHT, 3, 2)), whole);
        assert_eq!(picture.copy(), whole);
        assert_eq!(picture.report(at(RIGHT, 1, 1)), whole);
        let mut none = Picture::of(&Buffer::empty(Rect::new(0, 0, 0, 0)));
        assert_eq!(none.report(at(RIGHT, 1, 1)), None);
        assert_eq!(none.report(at(0, 1, 1)), None);
        assert_eq!(none.copy(), None);
        let mut blank = Picture::of(&buffer(4, &["", ""]));
        assert_eq!(blank.copy(), text("\n"));
    }

    /// CLP-05 (pure supplement): a drag selects a run in reading order,
    /// whichever way it went, across rows to each row's end; the copy is
    /// its text and ends it, so the next copy is the whole screen's. A
    /// press alone selects nothing and ends the text selection.
    #[test]
    fn clp_05_a_drag_selects_a_run_across_the_whole_screen() {
        let lines = ["alpha  x", "beta", "gamma   "];
        let mut picture = Picture::of(&buffer(8, &lines));
        drag(&mut picture, 0, (3, 1), (2, 3));
        assert!(picture.selected());
        assert_eq!(picture.marks(), [(0, 2, 7), (1, 0, 7), (2, 0, 1)]);
        assert_eq!(picture.report(at(RIGHT, 8, 3)), text("pha  x\nbeta\nga"));
        assert!(!picture.selected(), "a copy ends the text selection");
        assert_eq!(picture.copy(), text("alpha  x\nbeta\ngamma"));

        drag(&mut picture, 0, (2, 3), (3, 1));
        assert_eq!(picture.marks(), [(0, 2, 7), (1, 0, 7), (2, 0, 1)]);
        drag(&mut picture, 0, (6, 1), (7, 1));
        assert_eq!(picture.marks(), [(0, 5, 6)]);
        assert_eq!(picture.copy(), text("  "), "blanks before text stay");
        drag(&mut picture, 0, (2, 2), (4, 2));
        assert_eq!(picture.report(at(0, 1, 1)), None);
        assert!(!picture.selected(), "a press ends the text selection");
        assert_eq!(picture.marks(), []);
    }

    /// CLP-05 (pure supplement): with Alt held at the press the drag
    /// selects the rectangle between its ends, whatever else is held, and
    /// its copy is one line a row; a drag with no press before it, another
    /// button, motion alone and the wheel select nothing.
    #[test]
    fn clp_05_alt_selects_a_rectangle_and_the_wheel_does_nothing() {
        let lines = ["abcdefgh", "ij", "klmnopqr"];
        let mut picture = Picture::of(&buffer(8, &lines));
        drag(&mut picture, ALT, (6, 3), (3, 1));
        assert_eq!(picture.marks(), [(0, 2, 5), (1, 2, 5), (2, 2, 5)]);
        assert_eq!(picture.copy(), text("cdef\n\nmnop"));
        drag(&mut picture, ALT + 4, (2, 2), (1, 3));
        assert_eq!(picture.copy(), text("ij\nkl"));

        for code in [32, 64, 65, 1, 35, 33] {
            assert_eq!(picture.report(at(code, 4, 2)), None);
            assert!(!picture.selected(), "{code}");
        }
        drag(&mut picture, 0, (1, 1), (2, 1));
        for code in [64, 65, 1, 35] {
            assert_eq!(picture.report(at(code, 4, 2)), None);
            assert_eq!(picture.marks(), [(0, 0, 1)], "{code}");
        }
        // After the release a drag continues nothing.
        assert_eq!(picture.report(at(32, 8, 3)), None);
        assert_eq!(picture.marks(), [(0, 0, 1)]);
    }

    /// CLP-05 (pure supplement): a report past the picture's last row or
    /// column counts at the nearest cell, and a wide character is selected
    /// and copied whole by either of its columns.
    #[test]
    fn clp_05_a_wide_character_is_whole_and_reports_stay_on_the_picture() {
        let mut picture = Picture::of(&buffer(6, &["a\u{6f22}\u{5b57}b", "cd"]));
        drag(&mut picture, 0, (3, 1), (4, 1));
        assert_eq!(picture.marks(), [(0, 1, 4)]);
        assert_eq!(picture.copy(), text("\u{6f22}\u{5b57}"));
        drag(&mut picture, ALT, (2, 1), (2, 2));
        assert_eq!(picture.marks(), [(0, 1, 2), (1, 1, 1)]);
        assert_eq!(picture.copy(), text("\u{6f22}\nd"));
        drag(&mut picture, ALT, (3, 1), (3, 1));
        assert_eq!(picture.marks(), [(0, 1, 2)]);
        drag(&mut picture, 0, (5, 1), (90, 70));
        assert_eq!(picture.marks(), [(0, 3, 5), (1, 0, 5)]);
        assert_eq!(picture.copy(), text("\u{5b57}b\ncd"));
        drag(&mut picture, 0, (0, 0), (1, 1));
        assert_eq!(picture.marks(), [(0, 0, 0)]);
    }

    /// CLP-05 (pure supplement): the copy is the characters shown and
    /// nothing else: no style, a concealed cell a space for each of its
    /// columns, a character that draws nothing dropped or, in a cell of
    /// its own, a space, and never a control character.
    #[test]
    fn clp_05_a_copy_is_the_characters_shown_without_styles_or_controls() {
        let mut cells = buffer(12, &[""]);
        let red = Style::default().fg(Color::Red);
        cells.set_string(0, 0, "re\u{301}d", red);
        cells[(3, 0)]
            .set_symbol("x")
            .set_style(Style::default().add_modifier(Modifier::HIDDEN));
        cells[(4, 0)].set_symbol("\u{6f22}").modifier = Modifier::HIDDEN;
        cells[(5, 0)].set_symbol(" ");
        cells[(6, 0)].set_symbol("\u{200b}");
        // A control character counts as a column of its cell.
        cells[(7, 0)].set_symbol("a\u{200d}\u{7}");
        cells[(9, 0)].set_symbol("\u{9b}");
        cells[(10, 0)].set_symbol("");
        cells[(11, 0)].set_symbol("z");
        let mut picture = Picture::of(&cells);
        assert_eq!(picture.copy(), text("re\u{301}d    a  z"));
    }

    /// CLP-05 (pure supplement): a copy of exactly 64 KiB is written, and
    /// one byte more is refused whole; either way the text selection ends.
    #[test]
    fn clp_05_a_copy_over_the_cap_is_refused_whole() {
        let (first, line) = ("w".repeat(256), "w".repeat(255));
        let mut lines = vec![line.as_str(); 257];
        lines[0] = &first;
        let mut picture = Picture::of(&buffer(256, &lines));
        drag(&mut picture, 0, (1, 1), (256, 256));
        let copy = picture.copy();
        let Some(Copy::Text(text)) = copy else {
            panic!("{copy:?}");
        };
        assert_eq!(text.len(), selection::CAP);
        drag(&mut picture, 0, (2, 1), (1, 257));
        assert_eq!(picture.copy(), Some(Copy::TooLarge), "one byte over");
        assert!(!picture.selected());
        assert_eq!(picture.copy(), Some(Copy::TooLarge), "the whole screen");
    }
}
