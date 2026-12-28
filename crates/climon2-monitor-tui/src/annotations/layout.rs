//! Where the annotations editor's rows go (annotations.md, "Layout"): at
//! the bottom of the host, under the session and beside the sessions
//! drawer, which the session makes room for. Where the host has room it is
//! the full form: a heading, captions above the fields, and the note four
//! rows tall beside the name and the colour. Elsewhere it is compact: each
//! field has a row of its own beside its label. With too few cells beside
//! the drawer it takes the host's whole width, and the drawer ends above
//! it. A 4-row host with a failed save's draft shows only the field being
//! edited and the message. Pure.
use super::{
    Part,
    picker::{ROWS, chosen_at},
};
use ratatui::layout::Rect;

/// The full form's column of the name and the colour.
pub(super) const COLUMN: u16 = 24;
/// The compact form's column of labels.
const LABELS: u16 = 7;
/// The name field's width beside its label.
const NAMED: u16 = 22;
/// The picker's cells: a bracket's either side of each swatch, shared.
const PICKER: u16 = 19;
/// The fields' distance from the drawer, or from the host's left edge.
const MARGIN: u16 = 2;
/// The rows of the full form, its note's included, and of the compact one.
const FULL_ROWS: u16 = 6;
const NOTE_ROWS: u16 = 4;
const COMPACT_ROWS: u16 = 4;
/// The least host, and the least cells beside the drawer, that show the
/// full form.
const FULL_HOST_ROWS: u16 = 16;
const FULL_WIDTH: u16 = 60;
/// The least cells beside the drawer that keep the editor beside it.
const BESIDE_WIDTH: u16 = 40;
/// The host that shows one field alone.
const ONE_FIELD_HOST_ROWS: u16 = 4;

/// What of the editor a cell shows.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Spot {
    /// The Revert cue.
    Revert,
    /// A field, in the picker off its swatches.
    Field(Part),
    /// The picker's choice of this index.
    Swatch(usize),
}

/// What of the open editor decides the rows it takes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Shown {
    /// Whether there is a message to show.
    pub(crate) message: bool,
    /// The focused field, shown alone on a 4-row host.
    pub(crate) focus: Part,
    /// Whether the drawer tint can be made.
    pub(crate) tint: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Form {
    Full,
    Compact,
    OneField,
}

/// The form on a host of `rows` with `beside` cells beside the drawer.
fn form((beside, rows): (u16, u16)) -> Form {
    if rows <= ONE_FIELD_HOST_ROWS {
        Form::OneField
    } else if rows >= FULL_HOST_ROWS && beside >= FULL_WIDTH {
        Form::Full
    } else {
        Form::Compact
    }
}

/// The first column and the cells across of an editor on a host `cols`
/// wide, `left` of them the drawer's: beside the drawer, or the host's
/// whole width where that leaves too few.
fn across(cols: u16, left: u16) -> (u16, u16) {
    let beside = cols.saturating_sub(left);
    [(left, beside), (0, cols)][usize::from(beside < BESIDE_WIDTH)]
}

impl Shown {
    /// The rows the fields and any message take on a host of `rows` with
    /// `beside` cells beside the drawer, never the band's.
    pub(crate) fn rows(self, (beside, rows): (u16, u16)) -> u16 {
        let fields = match form((beside, rows)) {
            Form::Full => FULL_ROWS,
            Form::Compact => COMPACT_ROWS,
            Form::OneField => [1, ROWS][usize::from(self.focus == Part::Colour)],
        };
        (fields + u16::from(self.message)).min(rows.saturating_sub(1))
    }
}

/// Where each part of the editor is, in host cells, for one frame.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Layout {
    /// The rows it takes, from the drawer's edge, or the host's left one
    /// where it takes the whole width, to the host's right edge.
    pub(crate) area: Rect,
    /// The bright black `─` edge along its top, with no session frame and
    /// no tint, where the host has a row for it.
    pub(crate) edge: bool,
    /// The heading's row, in the full form.
    pub(crate) heading: Option<Rect>,
    /// The Revert cue's cells at the heading's right, while it shows.
    pub(crate) cue: Option<Rect>,
    /// Each field where it shows, by [`Part`]: the name and the note with
    /// their brackets, and the picker's two rows.
    fields: [Option<Rect>; 3],
    pub(crate) message: Option<Rect>,
}

impl Layout {
    /// The layout on a host `cols` by `rows`, `left` of them the drawer's,
    /// under the session frame when `framed`.
    pub(crate) fn new((cols, rows): (u16, u16), left: u16, framed: bool, shown: Shown) -> Self {
        let beside = cols.saturating_sub(left);
        let taken = shown.rows((beside, rows));
        // A row for the edge, and at least one of the session, under the
        // band.
        let edge = !framed && !shown.tint && rows > taken + 2;
        let (x, width) = across(cols, left);
        let area = |taken| Rect::new(x, rows - taken, width, taken);
        let within = area(taken);
        let form = form((beside, rows));
        let last = taken.saturating_sub(1);
        Self {
            area: area(taken + u16::from(edge)),
            edge,
            heading: placed(within, 0, (0, 1), width).filter(|_| form == Form::Full),
            cue: None,
            fields: fields(form, within, shown),
            message: placed(within, 0, (last, 1), width).filter(|_| shown.message),
        }
    }
}

/// The cells `x` past the margin of the editor's rows `within`, on
/// `height` of them from row `y`, `width` wide or up to their right edge;
/// none where the host leaves none.
fn placed(within: Rect, x: u16, (y, height): (u16, u16), width: u16) -> Option<Rect> {
    let area = Rect::new(within.x + MARGIN + x, within.y + y, width, height);
    Some(area.intersection(within)).filter(|area| !area.is_empty())
}

/// The cells from `x` past the margin of `within` to its right edge, less
/// the last column, which is the note's scroll bar's.
fn rest(within: Rect, x: u16) -> u16 {
    within.width.saturating_sub(MARGIN + x + 1)
}

/// The fields in the editor's rows `within`, by [`Part`].
fn fields(form: Form, within: Rect, shown: Shown) -> [Option<Rect>; 3] {
    let noted = within.height >= COMPACT_ROWS + u16::from(shown.message);
    match form {
        Form::Full => [
            placed(within, 0, (2, 1), COLUMN),
            placed(within, 0, (4, ROWS), PICKER),
            placed(within, COLUMN + 2, (2, NOTE_ROWS), rest(within, COLUMN + 2)),
        ],
        // With no row for a message, it takes the note's.
        Form::Compact => [
            inline(within, Part::Name, 0),
            inline(within, Part::Colour, 1),
            inline(within, Part::Note, 3).filter(|_| noted),
        ],
        Form::OneField => {
            Part::ALL.map(|part| inline(within, part, 0).filter(|_| part == shown.focus))
        }
    }
}

/// `part`'s field beside its label, from row `y` of the editor's rows
/// `within`.
fn inline(within: Rect, part: Part, y: u16) -> Option<Rect> {
    let room = rest(within, LABELS);
    match part {
        Part::Name => placed(within, LABELS, (y, 1), NAMED.min(room)),
        Part::Colour => placed(within, LABELS - 1, (y, ROWS), PICKER),
        Part::Note => placed(within, LABELS, (y, 1), room),
    }
}

impl Layout {
    /// This layout with a Revert cue of `cells`, at the right of the heading
    /// above the note's last bracket; none without a heading.
    pub(crate) fn cued(self, cells: u16) -> Self {
        let cue = self.heading.zip(self.field(Part::Note));
        let cue = cue.map(|(heading, note)| {
            let cells = cells.min(note.right() - heading.x);
            Rect::new(note.right() - cells, heading.y, cells, 1)
        });
        Self { cue, ..self }
    }

    /// The Revert cue, the swatch or the field drawn at host cell
    /// `(column, row)`, if any.
    pub(crate) fn at(&self, cell: (u16, u16)) -> Option<Spot> {
        let holds = |area: Option<Rect>| area.is_some_and(|area| area.contains(cell.into()));
        if holds(self.cue) {
            return Some(Spot::Revert);
        }
        let drawn = |part: &Part| holds(self.field(*part));
        let part = Part::ALL.into_iter().find(drawn)?;
        let picker = self.field(Part::Colour).filter(|_| part == Part::Colour);
        let chosen = picker.and_then(|picker| swatch((cell.0 - picker.x, cell.1 - picker.y)));
        Some(chosen.map_or(Spot::Field(part), Spot::Swatch))
    }

    /// The cells of `part`'s field, which a toast keeps clear of while it
    /// is focused.
    pub(crate) fn field(&self, part: Part) -> Option<Rect> {
        self.fields[part as usize]
    }

    /// Where `part`'s caption is: above its field in the full form,
    /// otherwise in the labels' column beside it.
    pub(super) fn caption(&self, part: Part) -> Option<(u16, u16)> {
        let field = self.field(part)?;
        Some(match self.heading {
            Some(_) => (field.x, field.y - 1),
            None => (self.area.x + MARGIN, field.y),
        })
    }
}

/// The swatch `cell` cells into the picker's row `row`: each has a cell for
/// a bracket either side, which it shares with the next.
fn swatch((cell, row): (u16, u16)) -> Option<usize> {
    let place = (usize::from(cell / 2), row);
    chosen_at(place).filter(|_| cell % 2 == 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(message: bool, focus: Part) -> Shown {
        Shown {
            message,
            focus,
            tint: true,
        }
    }

    fn rect(x: u16, y: u16, width: u16, height: u16) -> Option<Rect> {
        Some(Rect::new(x, y, width, height))
    }

    fn fields(layout: &Layout) -> [Option<Rect>; 3] {
        Part::ALL.map(|part| layout.field(part))
    }

    /// ANN-02 (pure supplement, #1493): from 16 rows with 60 cells beside
    /// the drawer the editor is 6 rows at the bottom of the host, a seventh
    /// only while there is a message: the heading, the name and the picker
    /// in a column 24 cells wide, and the note four rows tall two cells to
    /// its right, up to the last column, which is its scroll bar's.
    #[test]
    fn ann_02_the_full_form_is_six_rows_and_a_message() {
        let full = Layout::new((80, 30), 20, true, shown(false, Part::Name));
        assert_eq!(full.area, Rect::new(20, 24, 60, 6));
        assert_eq!((full.edge, full.message), (false, None));
        assert_eq!(full.heading, rect(22, 24, 58, 1));
        let placed = [
            rect(22, 26, 24, 1),
            rect(22, 28, 19, 2),
            rect(48, 26, 31, 4),
        ];
        assert_eq!(fields(&full), placed);
        assert_eq!(
            Part::ALL.map(|part| full.caption(part)),
            [Some((22, 25)), Some((22, 27)), Some((48, 25))]
        );
        let said = Layout::new((80, 30), 20, true, shown(true, Part::Name));
        assert_eq!(said.area, Rect::new(20, 23, 60, 7));
        assert_eq!(said.message, rect(22, 29, 58, 1));
        assert_eq!(said.field(Part::Note), rect(48, 25, 31, 4));
        let short = Layout::new((60, 16), 0, true, shown(false, Part::Name));
        assert!(short.heading.is_some(), "the least that shows it");
        for size in [(59, 16), (60, 15)] {
            let inline = Layout::new(size, 0, true, shown(false, Part::Name));
            assert_eq!((inline.heading, inline.area.height), (None, 4), "{size:?}");
        }
    }

    /// ANN-02 (pure supplement, #1496): the Revert cue ends the heading above
    /// the note's last bracket, short of its scroll bar, no wider than the
    /// heading; the compact form has none.
    #[test]
    fn ann_02_the_revert_cue_ends_the_heading() {
        let on = |size, cells| {
            let layout = Layout::new(size, 4, true, shown(false, Part::Name));
            assert_eq!(layout.cue, None);
            layout.cued(cells).cue
        };
        assert_eq!(on((70, 20), 20), rect(49, 14, 20, 1));
        let layout = Layout::new((70, 20), 4, true, shown(false, Part::Name));
        let cells = [(48, 14), (49, 14), (68, 14), (69, 14), (49, 13)];
        let spots = cells.map(|cell| layout.cued(20).at(cell));
        let cue = Some(Spot::Revert);
        assert_eq!(spots, [None, cue, cue, None, None]);
        assert_eq!(layout.at((49, 14)), None);
        assert_eq!(on((70, 20), 90), rect(6, 14, 63, 1));
        assert_eq!(on((60, 20), 20), None);
    }

    /// ANN-02 (pure supplement, #1493): elsewhere each field has a row of
    /// its own beside its label, the picker two; at 5 rows a message takes
    /// the note's, and a host too narrow for a field shows none of it.
    #[test]
    fn ann_02_other_hosts_give_each_field_its_own_row() {
        let inline = Layout::new((50, 12), 8, true, shown(true, Part::Name));
        assert_eq!(inline.area, Rect::new(8, 7, 42, 5));
        let placed = [rect(17, 7, 22, 1), rect(16, 8, 19, 2), rect(17, 10, 32, 1)];
        assert_eq!(fields(&inline), placed);
        assert_eq!(inline.message, rect(10, 11, 40, 1));
        assert_eq!(
            Part::ALL.map(|part| inline.caption(part)),
            [Some((10, 7)), Some((10, 8)), Some((10, 10))]
        );
        let least = Layout::new((50, 5), 0, false, shown(true, Part::Note));
        assert_eq!(
            (least.area, least.message),
            (Rect::new(0, 1, 50, 4), rect(2, 4, 48, 1))
        );
        assert_eq!(
            (least.field(Part::Note), least.caption(Part::Note)),
            (None, None)
        );
        assert_eq!(least.field(Part::Name), rect(9, 1, 22, 1));
        let narrow = Layout::new((14, 12), 0, true, shown(false, Part::Name));
        assert_eq!(
            fields(&narrow),
            [rect(9, 8, 4, 1), rect(8, 9, 6, 2), rect(9, 11, 4, 1)]
        );
        let least = Layout::new((5, 12), 0, true, shown(false, Part::Name));
        assert_eq!(fields(&least), [None; 3]);
    }

    /// ANN-02 (pure supplement, #1494): with under 40 cells beside the
    /// drawer the editor takes the host's whole width, each field a row of
    /// its own, the edge too, and on a 4-row host the one field shown.
    #[test]
    fn ann_02_under_forty_cells_the_editor_takes_the_whole_width() {
        let beside = Layout::new((70, 20), 30, true, shown(true, Part::Name));
        assert_eq!(beside.area, Rect::new(30, 15, 40, 5));
        let full = Layout::new((69, 20), 30, true, shown(true, Part::Name));
        assert_eq!(full.area, Rect::new(0, 15, 69, 5));
        assert_eq!(full.heading, None, "compact however wide the host");
        let placed = [rect(9, 15, 22, 1), rect(8, 16, 19, 2), rect(9, 18, 59, 1)];
        assert_eq!(fields(&full), placed);
        assert_eq!(full.message, rect(2, 19, 67, 1));
        let untinted = Shown {
            tint: false,
            ..shown(false, Part::Note)
        };
        let edged = Layout::new((69, 7), 30, false, untinted);
        assert_eq!((edged.edge, edged.area), (true, Rect::new(0, 2, 69, 5)));
        let one = Layout::new((69, 4), 30, false, shown(true, Part::Note));
        assert_eq!(one.field(Part::Note), rect(9, 2, 59, 1));
    }

    /// ANN-02 (pure supplement, #1493): with no session frame and no tint
    /// a `─` edge has a row of its own above the editor, wherever that
    /// leaves the session a row.
    #[test]
    fn ann_02_an_edge_sets_the_editor_apart_without_the_tint() {
        let untinted = Shown {
            tint: false,
            ..shown(false, Part::Name)
        };
        let edged = Layout::new((80, 20), 0, false, untinted);
        assert_eq!((edged.edge, edged.area), (true, Rect::new(0, 13, 80, 7)));
        assert_eq!(edged.heading, rect(2, 14, 78, 1));
        let framed = Layout::new((80, 20), 0, true, untinted);
        assert_eq!((framed.edge, framed.area.y), (false, 14));
        for (rows, edge) in [(7, true), (6, false), (5, false)] {
            let layout = Layout::new((80, rows), 0, false, untinted);
            assert_eq!(layout.edge, edge, "{rows} rows");
        }
    }

    /// ANN-10 (pure supplement): a 4-row host shows only the field being
    /// edited, both rows of it for the picker, and the message row.
    #[test]
    fn ann_10_a_four_row_host_shows_the_field_being_edited() {
        for (focus, field, height) in [
            (Part::Name, rect(9, 2, 22, 1), 1),
            (Part::Colour, rect(8, 1, 19, 2), 2),
            (Part::Note, rect(9, 2, 70, 1), 1),
        ] {
            let one = Layout::new((80, 4), 0, false, shown(true, focus));
            assert_eq!(one.field(focus), field);
            assert_eq!(fields(&one).iter().flatten().count(), 1);
            assert_eq!(one.message, rect(2, 3, 78, 1));
            assert_eq!(one.area.height, height + 1);
        }
        assert_eq!(shown(false, Part::Name).rows((80, 4)), 1);
        assert_eq!(shown(true, Part::Colour).rows((80, 0)), 0);
    }

    /// ANN-04 (pure supplement): a click lands on the field drawn there,
    /// and on the picker's swatch under it; anywhere else on nothing.
    #[test]
    fn ann_04_a_click_finds_its_field_and_swatch() {
        let full = Layout::new((80, 30), 0, true, shown(false, Part::Name));
        let (name, note) = (Some(Spot::Field(Part::Name)), Some(Spot::Field(Part::Note)));
        for (cell, found) in [
            ((1, 26), None),
            ((2, 26), name),
            ((25, 26), name),
            ((26, 26), None),
            ((28, 25), None),
            ((28, 26), note),
            ((78, 29), note),
            ((79, 26), None),
            ((2, 24), None),
        ] {
            assert_eq!(full.at(cell), found, "{cell:?}");
        }
        // None and the eight colours, then each bright form under its own.
        for choice in 0..17_u16 {
            let (column, row) =
                [(choice, 28), (choice.saturating_sub(8), 29)][usize::from(choice > 8)];
            let found = full.at((3 + 2 * column, row));
            assert_eq!(found, Some(Spot::Swatch(choice.into())), "{choice}");
        }
        for cell in [(2, 28), (4, 28), (20, 28), (3, 29)] {
            assert_eq!(full.at(cell), Some(Spot::Field(Part::Colour)), "{cell:?}");
        }
    }
}
