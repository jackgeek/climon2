//! Text selection (#1505; docs/for-humans/behaviour/monitor/text-selection.md):
//! the run or rectangle of a session's text the user marks with the mouse,
//! and its copy. A text selection is tied to the session's lines, its
//! history's and then its screen's, so scrolling moves it with them. Its
//! copy is what is shown, as plain text: soft wraps joined, hard breaks
//! kept, trailing spaces trimmed only where a line really ends, a concealed
//! cell as a space and nothing for a character that draws nothing; over
//! [`CAP`] bytes it is refused whole. Nothing here writes anything: the
//! interface writes a copy, and only when a right-click asked for it. Pure.
use crate::mouse::{Cell, Mouse, Stroke};
use climon2_monitor::view::{self as vt, Content};

/// The most bytes a copy holds: 64 KiB.
pub(crate) const CAP: usize = 65_536;
/// What the notice says of a copy over [`CAP`], of which nothing is written.
pub(crate) const TOO_LARGE: &str = "Selection too large to copy (over 64 KiB)";

/// A cell of a session's lines.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) struct Point {
    /// The line, from 0: the oldest history row kept, then each newer one,
    /// then the screen's rows.
    line: usize,
    /// The column, from 0.
    column: usize,
}

/// A session's lines as a view holds them: the normal screen's history,
/// oldest first, then the active screen's rows. The alternate screen has no
/// history.
#[derive(Clone, Copy)]
pub(crate) struct Lines<'a> {
    history: Option<vt::Rows<'a>>,
    screen: vt::Rows<'a>,
    /// How many rows the canvas is scrolled back.
    scrolled: usize,
}

impl<'a> Lines<'a> {
    pub(crate) fn of(view: &vt::View<'a>) -> Self {
        let (screen, history) = match view.screen() {
            vt::Screen::Normal { rows, history } => (rows, Some(history.rows)),
            vt::Screen::Alternate { rows } => (rows, None),
        };
        Self {
            history,
            screen,
            scrolled: view.scrolled(),
        }
    }

    /// How many history rows come before the screen's.
    fn kept(&self) -> usize {
        self.history
            .map(|history| history.len())
            .unwrap_or_default()
    }

    fn line(&self, line: usize) -> Option<vt::Row<'a>> {
        match line.checked_sub(self.kept()) {
            Some(row) => self.screen.get(row),
            None => self.history.and_then(|history| history.get(line)),
        }
    }

    /// The point the canvas shows at `cell`; on the truncation notice, the
    /// oldest line's.
    fn point(&self, cell: Cell) -> Point {
        let row = usize::from(cell.row.saturating_sub(1));
        Point {
            line: (self.kept() + row).saturating_sub(self.scrolled),
            column: usize::from(cell.column.saturating_sub(1)),
        }
    }

    /// The canvas row, from 0, that shows `line`, if one does.
    fn row(&self, line: usize) -> Option<u16> {
        let row = (line + self.scrolled).checked_sub(self.kept())?;
        u16::try_from(row).ok().filter(|_| row < self.screen.len())
    }
}

/// What a text selection covers between its two ends.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Shape {
    /// Every cell from one end to the other, in reading order.
    Run,
    /// The same columns of every line from one end to the other.
    Rectangle,
}

/// A text selection: where its press landed, where its drag has reached,
/// and the screen it was made on, the only one it marks anything on.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct TextSelection {
    shape: Shape,
    anchor: Point,
    head: Point,
    alternate: bool,
}

/// The selected cells of one line.
struct Span<'a> {
    line: usize,
    cells: Vec<vt::Cell<'a>>,
    /// The first and the last selected column.
    from: usize,
    to: usize,
    /// Whether the line carries on to the next: a soft wrap.
    wraps: bool,
}

impl Span<'_> {
    /// The selected cells as shown. Where the line really ends in them,
    /// with no soft wrap and nothing but blanks after, their trailing
    /// spaces go.
    fn text(&self) -> String {
        let mut cells = self.cells.iter().skip(self.from);
        let selected = cells.by_ref().take(self.to + 1 - self.from);
        let mut text: String = selected.map(shown).collect();
        let ends = !self.wraps
            && cells
                .map(shown)
                .all(|rest| rest.trim_end_matches(' ').is_empty());
        if ends {
            text.truncate(text.trim_end_matches(' ').len());
        }
        text
    }
}

/// What `cell` shows, as text: its character and the marks on it; a space
/// for each column of a concealed cell, or of one whose character draws
/// nothing; nothing for a mark that draws nothing, or for the second column
/// of a wide character.
fn shown(cell: &vt::Cell<'_>) -> String {
    let Some((glyph, columns)) = glyph(cell.content) else {
        return String::new();
    };
    if cell.rendition.hidden || !draws(glyph.character) {
        return " ".repeat(columns);
    }
    let marks = glyph.combining.iter().copied().filter(|mark| draws(*mark));
    std::iter::once(glyph.character).chain(marks).collect()
}

/// The character `content` holds and the columns it covers, unless it is
/// the second column of a wide one.
fn glyph(content: Content<'_>) -> Option<(vt::Glyph<'_>, usize)> {
    match content {
        Content::Narrow(glyph) => Some((glyph, 1)),
        Content::Wide(glyph) => Some((glyph, 2)),
        Content::Spacer => None,
    }
}

/// The characters that draw nothing: those Unicode says a display ignores
/// by default (`Default_Ignorable_Code_Point`), such as the zero-width
/// space and joiners, the direction marks and overrides, the variation
/// selectors and the tag characters. Each range's first and last.
const UNDRAWN: [(u32, u32); 17] = [
    (0x00AD, 0x00AD),
    (0x034F, 0x034F),
    (0x061C, 0x061C),
    (0x115F, 0x1160),
    (0x17B4, 0x17B5),
    (0x180B, 0x180F),
    (0x200B, 0x200F),
    (0x202A, 0x202E),
    (0x2060, 0x206F),
    (0x3164, 0x3164),
    (0xFE00, 0xFE0F),
    (0xFEFF, 0xFEFF),
    (0xFFA0, 0xFFA0),
    (0xFFF0, 0xFFF8),
    (0x1BCA0, 0x1BCA3),
    (0x1D173, 0x1D17A),
    (0xE0000, 0xE0FFF),
];

/// Whether `character` draws anything.
fn draws(character: char) -> bool {
    let code = u32::from(character);
    !UNDRAWN
        .iter()
        .any(|(first, last)| (*first..=*last).contains(&code))
}

/// What a right-click on a text selection asks the interface for.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Copy {
    /// Write this text to the host's clipboard, once.
    Text(String),
    /// Write nothing, and say the text selection is too large.
    TooLarge,
}

impl TextSelection {
    /// The columns selected on `line`, before any line's width is known.
    fn columns(&self, line: usize) -> (usize, usize) {
        let (start, end) = (self.anchor.min(self.head), self.anchor.max(self.head));
        match self.shape {
            Shape::Rectangle => (
                self.anchor.column.min(self.head.column),
                self.anchor.column.max(self.head.column),
            ),
            Shape::Run => (
                [0, start.column][usize::from(line == start.line)],
                [usize::MAX, end.column][usize::from(line == end.line)],
            ),
        }
    }

    /// The selected cells of `line`, if it is still there and has any: a
    /// wide character is selected whole, by either of its columns.
    fn span<'a>(&self, lines: &Lines<'a>, line: usize) -> Option<Span<'a>> {
        let row = lines.line(line)?;
        let cells: Vec<_> = row.cells().collect();
        let (from, to) = self.columns(line);
        let to = to.min(cells.len().saturating_sub(1));
        let spacer = cells.get(from)?.content == Content::Spacer;
        let wide = matches!(cells.get(to)?.content, Content::Wide(_));
        Some(Span {
            line,
            from: from.saturating_sub(usize::from(spacer)),
            to: to + usize::from(wide),
            wraps: row.wraps(),
            cells,
        })
    }

    /// Each line's selected cells, top first: none on the other screen
    /// than the one the text selection was made on.
    fn spans<'a>(&self, lines: &Lines<'a>) -> Vec<Span<'a>> {
        if self.alternate != lines.history.is_none() {
            return Vec::new();
        }
        let first = self.anchor.line.min(self.head.line);
        let last = self.anchor.line.max(self.head.line);
        (first..=last)
            .filter_map(|line| self.span(lines, line))
            .collect()
    }

    /// The text selection as text: a run's soft-wrapped lines joined, and a
    /// line break after every other line but the last.
    fn text(&self, lines: &Lines<'_>) -> String {
        let spans = self.spans(lines);
        let mut text = String::new();
        for (index, span) in spans.iter().enumerate() {
            text.push_str(&span.text());
            let joined = self.shape == Shape::Run && span.wraps;
            if index + 1 < spans.len() && !joined {
                text.push('\n');
            }
        }
        text
    }

    /// What copying asks for: nothing when no text is selected.
    fn copy(&self, lines: &Lines<'_>) -> Option<Copy> {
        let text = self.text(lines);
        match text.len() {
            0 => None,
            bytes if bytes > CAP => Some(Copy::TooLarge),
            _ => Some(Copy::Text(text)),
        }
    }

    /// The cells the canvas shows selected: each canvas row, from 0, with
    /// its first and last selected column.
    pub(crate) fn marks(&self, lines: &Lines<'_>) -> Vec<(u16, u16, u16)> {
        let spans = self.spans(lines);
        let marks = spans.iter().filter_map(|span| {
            let columns = u16::try_from(span.from)
                .ok()
                .zip(u16::try_from(span.to).ok());
            lines.row(span.line).zip(columns)
        });
        marks.map(|(row, (from, to))| (row, from, to)).collect()
    }
}

/// The text selection and the press that may yet drag one out, each with
/// the session it is on, `T`.
pub(crate) struct Selecting<T> {
    /// The left button's press, until its release: a drag selects from it.
    pressed: Option<(T, TextSelection)>,
    selection: Option<(T, TextSelection)>,
}

impl<T> Default for Selecting<T> {
    fn default() -> Self {
        Self {
            pressed: None,
            selection: None,
        }
    }
}

impl<T: Clone + PartialEq> Selecting<T> {
    /// Whether `mouse`, a report in the session's area, is the text
    /// selection's and not the session's program's (text-selection.md, "Who
    /// owns a press"). A press is, only while the program takes no mouse
    /// reports, `off`, whatever is held with it; any other report is while
    /// it is `within` a gesture whose press was.
    pub(crate) fn owns(&mut self, mouse: Mouse, within: bool, off: bool) -> bool {
        if mouse.pressed() {
            self.pressed = None;
            return off;
        }
        within && self.pressed.is_some()
    }

    /// Takes `mouse`, a report the text selection [owns](Self::owns), at
    /// `cell` of the canvas of session `home`, which shows `lines`. The left
    /// button's press ends any text selection, and its drag selects from
    /// the press to `cell`: a run, or with Alt held at the press a
    /// rectangle. The right button's press ends the text selection, and
    /// returns its copy if it is this session's and holds any text.
    pub(crate) fn report(
        &mut self,
        mouse: Mouse,
        cell: Cell,
        (home, lines): (&T, &Lines<'_>),
    ) -> Option<Copy> {
        let point = lines.point(cell);
        match mouse.stroke() {
            Stroke::Press { alt } => {
                let pressed = TextSelection {
                    shape: [Shape::Run, Shape::Rectangle][usize::from(alt)],
                    anchor: point,
                    head: point,
                    alternate: lines.history.is_none(),
                };
                self.selection = None;
                self.pressed = Some((home.clone(), pressed));
            }
            Stroke::Copy => return self.copy(home, lines),
            held => self.held(held, home, point),
        }
        None
    }

    /// What follows a press: its drag reaches `point`, or its release ends
    /// it.
    fn held(&mut self, stroke: Stroke, home: &T, point: Point) {
        match stroke {
            Stroke::Drag => self.drag(home, point),
            Stroke::Release => self.pressed = None,
            _ => {}
        }
    }

    /// Ends the text selection, and returns its copy if it is on `home`:
    /// what a right-click asks for, and the Copy selection command (#1507).
    pub(crate) fn copy(&mut self, home: &T, lines: &Lines<'_>) -> Option<Copy> {
        let (on, selection) = self.selection.take()?;
        selection.copy(lines).filter(|_| on == *home)
    }

    /// The drag of a press on `home` reaches `point`.
    fn drag(&mut self, home: &T, point: Point) {
        let pressed = self.pressed.clone().filter(|(on, _)| on == home);
        if let Some((on, pressed)) = pressed {
            let selection = TextSelection {
                head: point,
                ..pressed
            };
            self.selection = Some((on, selection));
        }
    }

    /// The text selection to draw while session `home` shows.
    pub(crate) fn shown(&self, home: Option<&T>) -> Option<&TextSelection> {
        let selection = self.selection.as_ref();
        let shown = selection.filter(|(on, _)| Some(on) == home);
        shown.map(|(_, selection)| selection)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use climon2_vt::{Geometry, Limits, Model, Parser};

    /// A model `cols` by `rows`, keeping 1,000 rows of history, that took
    /// `bytes`.
    pub(crate) fn model(cols: u16, rows: u16, bytes: &[u8]) -> Model {
        let limits = Limits {
            bytes: 64 << 20,
            history_rows: 1_000,
        };
        let mut model = Model::new(Geometry::for_host(cols, rows).unwrap(), limits).unwrap();
        model.feed(&mut Parser::new(), bytes).unwrap();
        model
    }

    /// A report with button code `code`; where it is comes with it.
    fn mouse(code: u16, released: bool) -> Mouse {
        Mouse {
            code,
            column: 1,
            row: 1,
            released,
        }
    }

    const PRESS: u16 = 0;
    const ALT: u16 = 8;
    const DRAG: u16 = 32;
    const RIGHT: u16 = 2;

    fn cell(column: u16, row: u16) -> Cell {
        Cell { column, row }
    }

    /// Session `home` takes a press with button code `press` at canvas cell
    /// `from`, a drag to `to` and the release, as `model` shows it.
    fn drag_on(
        selecting: &mut Selecting<u8>,
        (home, model): (u8, &Model),
        press: u16,
        (from, to): (Cell, Cell),
    ) {
        let view = model.view();
        let on = (&home, &Lines::of(&view));
        assert_eq!(selecting.report(mouse(press, false), from, on), None);
        assert_eq!(selecting.report(mouse(DRAG, false), to, on), None);
        assert_eq!(selecting.report(mouse(PRESS, true), to, on), None);
    }

    /// What a right-click on session `home`, showing `model`, asks for.
    fn right_click(selecting: &mut Selecting<u8>, home: u8, model: &Model) -> Option<Copy> {
        let view = model.view();
        selecting.report(mouse(RIGHT, false), cell(1, 1), (&home, &Lines::of(&view)))
    }

    /// The text selection a press with code `press` at `from` and a drag to
    /// `to` make on `model`.
    pub(crate) fn dragged(model: &Model, press: u16, ends: (Cell, Cell)) -> TextSelection {
        let mut selecting = Selecting::default();
        drag_on(&mut selecting, (1, model), press, ends);
        *selecting.shown(Some(&1)).expect("a drag selects")
    }

    /// The text a right-click copies after that press and drag.
    fn copied(model: &Model, press: u16, ends: (Cell, Cell)) -> Option<Copy> {
        let mut selecting = Selecting::default();
        drag_on(&mut selecting, (1, model), press, ends);
        right_click(&mut selecting, 1, model)
    }

    fn text(text: &str) -> Option<Copy> {
        Some(Copy::Text(text.to_owned()))
    }

    /// CLP-04 (pure supplement, #1505): a drag selects the run from its
    /// press to where it has reached, in reading order whichever way it
    /// went, hard breaks kept; an Alt-drag the same columns of each line,
    /// one line each. Spaces inside a line stay.
    #[test]
    fn clp_04_a_drag_copies_a_run_and_an_alt_drag_a_rectangle() {
        let model = model(12, 4, b"one two\r\nthree four\r\nfive");
        let run = text("two\nthree four\nfiv");
        assert_eq!(copied(&model, PRESS, (cell(5, 1), cell(3, 3))), run);
        assert_eq!(copied(&model, PRESS, (cell(3, 3), cell(5, 1))), run);
        assert_eq!(copied(&model, PRESS, (cell(2, 2), cell(4, 2))), text("hre"));
        assert_eq!(copied(&model, PRESS, (cell(4, 2), cell(2, 2))), text("hre"));
        assert_eq!(copied(&model, PRESS, (cell(6, 2), cell(6, 2))), text(" "));
        let rectangle = text("ne \nhre\nive");
        assert_eq!(copied(&model, ALT, (cell(2, 1), cell(4, 3))), rectangle);
        assert_eq!(copied(&model, ALT, (cell(4, 3), cell(2, 1))), rectangle);
        assert_eq!(copied(&model, ALT, (cell(4, 1), cell(2, 3))), rectangle);
        // Shift and Control held with the press change nothing.
        assert_eq!(copied(&model, 4 + 16, (cell(5, 1), cell(3, 3))), run);
    }

    /// CLP-04 (pure supplement, #1505): a run's soft-wrapped rows are joined
    /// with no line break, every space of theirs kept, and a rectangle's
    /// never; trailing spaces go only where a line really ends, the
    /// program's own included, and stay before more text.
    #[test]
    fn clp_04_soft_wraps_are_joined_and_spaces_trimmed_only_at_line_ends() {
        let model = model(6, 6, b"abcdefghij\r\nxy   \r\nab    cd\r\nz");
        let all = (cell(1, 1), cell(6, 6));
        let whole = text("abcdefghij\nxy\nab    cd\nz");
        assert_eq!(copied(&model, PRESS, all), whole);
        assert_eq!(
            copied(&model, PRESS, (cell(5, 1), cell(2, 2))),
            text("efgh")
        );
        // The run ends on the wrapped row: nothing follows it.
        assert_eq!(
            copied(&model, PRESS, (cell(1, 4), cell(6, 4))),
            text("ab    ")
        );
        assert_eq!(
            copied(&model, PRESS, (cell(1, 4), cell(4, 4))),
            text("ab  ")
        );
        assert_eq!(
            copied(&model, ALT, (cell(1, 1), cell(2, 2))),
            text("ab\ngh")
        );
        assert_eq!(
            copied(&model, ALT, (cell(1, 4), cell(6, 5))),
            text("ab    \ncd")
        );
        // Past the line's end, short of the row's.
        assert_eq!(copied(&model, PRESS, (cell(1, 3), cell(4, 3))), text("xy"));
        assert_eq!(copied(&model, ALT, (cell(2, 3), cell(4, 3))), text("y"));
        let model = super::tests::model(12, 2, b"one two");
        assert_eq!(
            copied(&model, PRESS, (cell(1, 1), cell(4, 1))),
            text("one ")
        );
        // Only blank cells: no text, so no copy.
        assert_eq!(copied(&model, PRESS, (cell(9, 1), cell(12, 1))), None);
    }

    /// CLP-04 (pure supplement, #1505): the copy is what is shown. A
    /// concealed cell is a space, a wide one two; a mark that draws keeps to
    /// its character, and one that draws nothing is left out; a wide
    /// character is copied whole from either of its columns.
    #[test]
    fn clp_04_the_copy_is_what_is_shown() {
        let row = |bytes: &str, from: u16, to: u16| {
            let model = model(12, 2, bytes.as_bytes());
            copied(&model, PRESS, (cell(from, 1), cell(to, 1)))
        };
        assert_eq!(row("a\x1b[8mbc\x1b[0md", 1, 4), text("a  d"));
        assert_eq!(row("\x1b[8m世\x1b[0mx", 1, 3), text("  x"));
        assert_eq!(row("e\u{301}f", 1, 2), text("e\u{301}f"));
        assert_eq!(row("a\u{200b}b\u{202e}c\u{e0041}d", 1, 4), text("abcd"));
        assert_eq!(row("世界x", 1, 5), text("世界x"));
        assert_eq!(row("世界x", 2, 3), text("世界"));
        assert_eq!(row("世界x", 2, 2), text("世"));
        assert_eq!(row("世界x", 1, 1), text("世"));
        assert_eq!(row("a\tb", 1, 9), text("a       b"));
        // A character that draws nothing in a cell of its own is a blank.
        let filler = Cell_::narrow('\u{ffa0}');
        assert_eq!(shown(&filler.cell()), " ");
        let filler = Cell_::wide('\u{3164}');
        assert_eq!(shown(&filler.cell()), "  ");
        assert_eq!(shown(&Cell_::wide('世').cell()), "世");
    }

    /// A cell holding one character, of one column or two.
    struct Cell_(char, bool);

    impl Cell_ {
        fn narrow(character: char) -> Self {
            Self(character, false)
        }

        fn wide(character: char) -> Self {
            Self(character, true)
        }

        fn cell(&self) -> vt::Cell<'static> {
            let glyph = vt::Glyph {
                character: self.0,
                combining: &[],
            };
            vt::Cell {
                content: [Content::Narrow(glyph), Content::Wide(glyph)][usize::from(self.1)],
                foreground: vt::Colour::Default,
                background: vt::Colour::Default,
                underline: vt::Colour::Default,
                rendition: vt::Rendition::default(),
            }
        }
    }

    /// CLP-04 (pure supplement, #1505): the characters that draw nothing
    /// are those Unicode says a display ignores by default, each range to
    /// its ends and no further.
    #[test]
    fn clp_04_the_characters_a_display_ignores_draw_nothing() {
        let ignored: [(u32, u32); 17] = [
            (0xAD, 0xAD),
            (0x34F, 0x34F),
            (0x61C, 0x61C),
            (0x115F, 0x1160),
            (0x17B4, 0x17B5),
            (0x180B, 0x180F),
            (0x200B, 0x200F),
            (0x202A, 0x202E),
            (0x2060, 0x206F),
            (0x3164, 0x3164),
            (0xFE00, 0xFE0F),
            (0xFEFF, 0xFEFF),
            (0xFFA0, 0xFFA0),
            (0xFFF0, 0xFFF8),
            (0x1BCA0, 0x1BCA3),
            (0x1D173, 0x1D17A),
            (0xE0000, 0xE0FFF),
        ];
        let draws = |code: u32| draws(char::from_u32(code).unwrap());
        for (first, last) in ignored {
            assert!(!draws(first) && !draws(last), "{first:x} to {last:x}");
            assert!(!draws(u32::midpoint(first, last)), "{first:x} to {last:x}");
            assert!(draws(first - 1) && draws(last + 1), "{first:x} to {last:x}");
        }
        for drawn in ['a', ' ', '\u{301}', '世', '\u{2800}', '\u{600}'] {
            assert!(draws(u32::from(drawn)), "{drawn:?}");
        }
    }

    /// CLP-04 (pure supplement, #1505): a text selection is tied to the
    /// session's lines, so one made across a scrolled history is whole. A
    /// copy of 65,536 bytes is written, and one byte more is refused.
    #[test]
    fn clp_04_a_copy_over_64_kib_is_refused_whole() {
        for (bytes, copy) in [
            (65_536, text(&"é".repeat(32_768))),
            (65_537, Some(Copy::TooLarge)),
        ] {
            // Two bytes a character, but for the odd one.
            let said = "x".repeat(bytes % 2) + &"é".repeat(bytes / 2);
            let copy = copy.map(|copy| match copy {
                Copy::Text(_) => Copy::Text(said.clone()),
                Copy::TooLarge => Copy::TooLarge,
            });
            let mut model = model(100, 10, said.as_bytes());
            let rows = said.chars().count().div_ceil(100);
            let mut selecting = Selecting::default();
            model.scroll(isize::try_from(rows).unwrap() - 10);
            let view = model.view();
            let on = (&1, &Lines::of(&view));
            selecting.report(mouse(PRESS, false), cell(1, 1), on);
            model.scroll(-1_000);
            let view = model.view();
            let on = (&1, &Lines::of(&view));
            selecting.report(mouse(DRAG, false), cell(100, 10), on);
            assert_eq!(right_click(&mut selecting, 1, &model), copy, "{bytes}");
            assert_eq!(selecting.shown(Some(&1)), None, "a copy ends it");
        }
    }

    /// CLP-04 and INP-05 (pure supplement, #1505): a press is the text
    /// selection's only while the program takes no mouse reports, and what
    /// follows a press that was until its release, whatever the program
    /// asks for meanwhile; after a press that was not, or outside a
    /// gesture, nothing is.
    #[test]
    fn clp_04_a_press_owns_its_gesture_until_release() {
        let model = model(12, 2, b"one two");
        let view = model.view();
        let on = (&1, &Lines::of(&view));
        let mut selecting = Selecting::<u8>::default();
        let (press, drag, release) = (mouse(PRESS, false), mouse(DRAG, false), mouse(PRESS, true));
        for held in [0, 4, 8, 16, 28] {
            let (left, right) = (mouse(PRESS + held, false), mouse(RIGHT + held, false));
            assert!(!selecting.owns(left, false, false), "{held}");
            assert!(!selecting.owns(right, false, false), "{held}");
            assert!(selecting.owns(right, false, true), "{held}");
            assert!(selecting.owns(left, false, true), "{held}");
        }
        assert!(!selecting.owns(drag, true, true), "no press was taken");
        assert!(selecting.owns(press, false, true));
        selecting.report(press, cell(1, 1), on);
        assert!(selecting.owns(drag, true, true));
        assert!(selecting.owns(drag, true, false), "the program asked since");
        assert!(selecting.owns(release, true, false));
        assert!(
            !selecting.owns(drag, false, true),
            "its gesture was dropped"
        );
        selecting.report(release, cell(1, 1), on);
        assert!(!selecting.owns(drag, true, true), "released");
        // A press the program takes ends the wait for a drag.
        selecting.report(press, cell(1, 1), on);
        assert!(!selecting.owns(press, true, false));
        assert!(!selecting.owns(drag, true, false));
        assert!(!selecting.owns(release, true, false));
        // So does a right-click.
        selecting.report(press, cell(1, 1), on);
        assert!(selecting.owns(mouse(RIGHT, false), true, true));
        assert!(!selecting.owns(drag, true, true));
    }

    /// CLP-04 (pure supplement, #1505): a press alone selects nothing and
    /// ends a text selection; a drag selects, and nothing after the release
    /// moves it. A right-click copies a text selection once, ending it, and
    /// without one does nothing; other buttons do nothing.
    #[test]
    fn clp_04_a_drag_selects_and_a_right_click_copies_once() {
        let model = model(12, 2, b"one two");
        let view = model.view();
        let on = (&1, &Lines::of(&view));
        let mut selecting = Selecting::<u8>::default();
        assert_eq!(right_click(&mut selecting, 1, &model), None);
        assert_eq!(selecting.report(mouse(PRESS, false), cell(1, 1), on), None);
        assert_eq!(selecting.shown(Some(&1)), None, "a press alone");
        assert_eq!(right_click(&mut selecting, 1, &model), None);
        drag_on(&mut selecting, (1, &model), PRESS, (cell(1, 1), cell(3, 1)));
        let selected = *selecting.shown(Some(&1)).unwrap();
        assert_eq!(selecting.report(mouse(DRAG, false), cell(7, 1), on), None);
        for other in [1, 33, 34, 35, 64, 65] {
            assert_eq!(selecting.report(mouse(other, false), cell(7, 1), on), None);
        }
        assert_eq!(selecting.report(mouse(RIGHT, true), cell(7, 1), on), None);
        assert_eq!(selecting.shown(Some(&1)), Some(&selected), "kept as it was");
        assert_eq!(right_click(&mut selecting, 1, &model), text("one"));
        assert_eq!(selecting.shown(Some(&1)), None);
        assert_eq!(right_click(&mut selecting, 1, &model), None, "once");
        // A new press ends the text selection before any drag.
        drag_on(&mut selecting, (1, &model), PRESS, (cell(1, 1), cell(3, 1)));
        assert_eq!(selecting.report(mouse(PRESS, false), cell(5, 1), on), None);
        assert_eq!(selecting.shown(Some(&1)), None);
        assert_eq!(selecting.report(mouse(DRAG, false), cell(7, 1), on), None);
        assert_eq!(right_click(&mut selecting, 1, &model), text("two"));
    }

    /// CLP-04 (pure supplement, #1505): a text selection is its session's
    /// alone, on the screen it was made on. It is not drawn over another
    /// session, a drag there does not move it and a right-click there
    /// copies nothing and ends it; on the other screen of its own session
    /// it marks and copies nothing; and it survives a narrower screen.
    #[test]
    fn clp_04_a_text_selection_stays_with_its_session_and_screen() {
        let model = model(12, 2, b"one two");
        let mut selecting = Selecting::<u8>::default();
        drag_on(&mut selecting, (1, &model), PRESS, (cell(1, 1), cell(3, 1)));
        assert_eq!(selecting.shown(Some(&2)), None);
        assert_eq!(selecting.shown(None), None);
        assert!(selecting.shown(Some(&1)).is_some());
        assert_eq!(right_click(&mut selecting, 2, &model), None);
        assert_eq!(selecting.shown(Some(&1)), None, "ended");
        // A press on one session and a drag on another select nothing.
        let view = model.view();
        let lines = Lines::of(&view);
        selecting.report(mouse(PRESS, false), cell(1, 1), (&1, &lines));
        selecting.report(mouse(DRAG, false), cell(3, 1), (&2, &lines));
        assert_eq!(selecting.shown(Some(&1)), None);
        assert_eq!(selecting.shown(Some(&2)), None);

        let ends = (cell(9, 1), cell(3, 2));
        let wide = super::tests::model(12, 2, b"one two 0123\r\nxyz");
        let selection = dragged(&wide, PRESS, ends);
        assert_eq!(selection.marks(&lines), [(0, 8, 11), (1, 0, 2)]);
        let alternate =
            super::tests::model(12, 2, b"one two 0123\r\nxyz\x1b[?1049h\x1b[HALTERNATE");
        let view = alternate.view();
        assert_eq!(selection.marks(&Lines::of(&view)), []);
        assert_eq!(selection.copy(&Lines::of(&view)), None);
        let selection = dragged(&alternate, PRESS, (cell(1, 1), cell(3, 1)));
        assert_eq!(selection.copy(&Lines::of(&view)), text("ALT"));
        assert_eq!(selection.copy(&lines), None, "back on the normal screen");
        // On a screen too narrow for its first line, the rest is left.
        let narrow = super::tests::model(4, 2, b"ab\r\ncd");
        let view = narrow.view();
        let selection = dragged(&wide, PRESS, ends);
        assert_eq!(selection.marks(&Lines::of(&view)), [(1, 0, 2)]);
        assert_eq!(selection.copy(&Lines::of(&view)), text("cd"));
    }

    /// CLP-04 (pure supplement, #1505): the marks are the selected cells
    /// the canvas shows, a wide character's two columns together. Scrolled
    /// back, the same lines are marked lower down, those out of view not at
    /// all; a press on the truncation notice selects from the oldest line.
    #[test]
    fn clp_04_the_marks_follow_the_lines_the_canvas_shows() {
        let mut model = model(8, 3, b"h0\r\nh1\r\n\xe4\xb8\x96\xe7\x95\x8cab\r\ns1\r\ns2");
        let run = dragged(&model, PRESS, (cell(2, 1), cell(1, 3)));
        let rectangle = dragged(&model, ALT, (cell(4, 1), cell(5, 2)));
        let marks = |model: &Model, selection: TextSelection| {
            let view = model.view();
            selection.marks(&Lines::of(&view))
        };
        assert_eq!(marks(&model, run), [(0, 0, 7), (1, 0, 7), (2, 0, 0)]);
        assert_eq!(marks(&model, rectangle), [(0, 2, 4), (1, 3, 4)]);
        model.scroll(1);
        assert_eq!(marks(&model, run), [(1, 0, 7), (2, 0, 7)]);
        model.scroll(1);
        assert_eq!(marks(&model, run), [(2, 0, 7)]);
        let top = dragged(&model, PRESS, (cell(1, 1), cell(2, 2)));
        assert_eq!(marks(&model, top), [(0, 0, 7), (1, 0, 1)]);
        model.scroll(-2);
        assert_eq!(marks(&model, top), []);
        assert_eq!(copied(&model, PRESS, (cell(1, 1), cell(1, 1))), text("世"));
        // One row past the oldest: the notice shows above line 0.
        let limits = Limits {
            bytes: 64 << 20,
            history_rows: 2,
        };
        let mut model = Model::new(Geometry::for_host(8, 2).unwrap(), limits).unwrap();
        let mut parser = Parser::new();
        model.feed(&mut parser, b"h0\r\nh1\r\ns0\r\ns1").unwrap();
        model.scroll(2);
        model.feed(&mut parser, b"\r\ns2").unwrap();
        let notice = dragged(&model, PRESS, (cell(2, 1), cell(1, 2)));
        assert_eq!(marks(&model, notice), [(1, 0, 1)]);
        let view = model.view();
        assert_eq!(notice.copy(&Lines::of(&view)), text("h1"));
    }
}
