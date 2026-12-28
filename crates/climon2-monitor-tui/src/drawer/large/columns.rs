//! The sessions list's columns (#1490; sessions-drawer.md, "The sessions
//! list"): the name, the title, the machine and the status, each as wide as
//! what it holds within its cap and the title the rest, and what gives way
//! on a narrow list: the gaps, then the machine, then the name, which the
//! title's column then takes in as `name • title`. Pure.
use crate::{dialog, theme};
use climon2_monitor::{LOCAL, View, truncate};
use ratatui::layout::Rect;
use unicode_width::UnicodeWidthStr;

/// The most cells the name column takes.
const NAME: usize = 24;
/// The fewest cells the title keeps before another column gives way.
const TITLE: u16 = 10;
/// The least cells inside the dialog that part the columns by two cells.
const ROOMY: u16 = 80;

/// How wide each column is, one of no cells not shown, and the cells
/// between two columns.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Columns {
    name: u16,
    title: u16,
    machine: u16,
    status: u16,
    gap: u16,
}

/// Where one row's columns are on its line.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Cells {
    /// None once the name shares the title's column, or no row has one.
    pub(super) name: Rect,
    pub(super) title: Rect,
    pub(super) machine: Rect,
    pub(super) status: Rect,
}

impl Columns {
    /// The columns for `rows` in `list`, the box the list has inside the
    /// dialog.
    pub(super) fn of(rows: &[View], list: Rect) -> Self {
        let widest = |width: fn(&View) -> usize| {
            let widths = rows.iter().map(width);
            dialog::cells(widths.max().unwrap_or_default())
        };
        let room = inside(list).width;
        let name = widest(|row| named(row).width().min(NAME));
        let machine = widest(|row| chip(row).map_or(0, |chip| chip.width()));
        let status = widest(|row| theme::padded(&row.status).width()).min(room);
        let gap = 1 + u16::from(list.width >= ROOMY);
        let taken = |width: u16| [0, width + gap][usize::from(width > 0)];
        let with = |(name, machine)| {
            let others = taken(name) + taken(machine) + taken(status);
            Self {
                name,
                title: room.saturating_sub(others),
                machine,
                status,
                gap,
            }
        };
        let narrowing = [(name, machine), (name, 0)].map(with).into_iter();
        let mut fits = narrowing.filter(|columns| columns.title >= TITLE);
        fits.next().unwrap_or_else(|| with((0, 0)))
    }

    /// Where the columns are on `line` of the list.
    pub(super) fn on(self, line: Rect) -> Cells {
        let mut left = inside(line);
        let mut take = |width: u16| {
            let column = Rect { width, ..left };
            let past = [0, width + self.gap][usize::from(width > 0)].min(left.width);
            left.x += past;
            left.width -= past;
            column
        };
        Cells {
            name: take(self.name),
            title: take(self.title),
            machine: take(self.machine),
            status: take(self.status),
        }
    }
}

/// Where a line of the list holds text: a cell in from each side of the
/// dialog, the first of which marks the selected session.
pub(super) fn inside(line: Rect) -> Rect {
    let margin = line.width.min(1);
    Rect {
        x: line.x + margin,
        width: line.width.saturating_sub(2),
        ..line
    }
}

/// `row`'s name, empty for an unnamed session.
pub(super) fn named(row: &View) -> &str {
    let name = row.annotations.name.as_ref();
    name.map_or("", |name| name.as_str())
}

/// A remote `row`'s machine as a chip; none for a local session, or while
/// no relay is remembered.
pub(super) fn chip(row: &View) -> Option<String> {
    let machine = row.machine.as_deref().filter(|machine| *machine != LOCAL);
    machine.and_then(|machine| theme::chip(machine, theme::CHIP_CELLS))
}

/// `row`'s status label in a column of `cells`: with a space each side, cut
/// with `…` between them where the column is narrower.
pub(super) fn label(row: &View, cells: u16) -> String {
    let status = truncate(&row.status, usize::from(cells).saturating_sub(2));
    theme::padded(&status)
}

#[cfg(test)]
mod tests {
    use super::super::tests::rows;
    use super::*;
    use climon2_monitor::annotations::Name;

    /// The columns' widths and gap in a list `width` cells wide.
    fn widths(rows: &[View], width: u16) -> ([u16; 4], u16) {
        let columns = Columns::of(rows, Rect::new(0, 0, width, 3));
        let Columns {
            name,
            title,
            machine,
            status,
            gap,
        } = columns;
        ([name, title, machine, status], gap)
    }

    /// A row named `name` on `machine`, whose status label takes 6 cells.
    fn row(name: &str, machine: Option<&str>) -> Vec<View> {
        let mut rows = rows(&[("Idle", machine, "a title"), ("On", None, "b")]);
        rows[0].annotations.name = Name::new(name.to_owned());
        rows
    }

    /// DRW-02 (pure supplement, the sessions list): the name, machine and
    /// status columns are as wide as the longest of each, a name at most 24
    /// cells and a chip 16, and the title takes the rest; the gaps are two
    /// cells from 80 inside and one under that. A column no row fills is
    /// not there, nor its gap.
    #[test]
    fn drw_02_each_column_is_as_wide_as_what_it_holds() {
        let named = row("api", Some("laptop"));
        assert_eq!(widths(&named, 80), ([3, 55, 8, 6], 2));
        assert_eq!(widths(&named, 79), ([3, 57, 8, 6], 1));
        let long = row("a-very-long-session-name-", Some("a-very-long-machine"));
        assert_eq!(widths(&long, 100), ([24, 46, 16, 6], 2));
        let wide = row("日本語", Some("日本"));
        assert_eq!(widths(&wide, 100), ([6, 74, 6, 6], 2));
        assert_eq!(widths(&row("", Some(LOCAL)), 100), ([0, 90, 0, 6], 2));
        assert_eq!(widths(&row("x", None), 100), ([1, 87, 0, 6], 2));
        assert_eq!(widths(&[], 100), ([0, 98, 0, 0], 2));
    }

    /// DRW-02 and SEL-04 (pure supplement, the sessions list): the machine
    /// column goes once the title would get under 10 cells, then the name
    /// joins the title in one column; with no machine to go, the name joins
    /// it at once. The status is the last to be cut.
    #[test]
    fn drw_02_a_narrow_list_drops_the_machine_then_joins_name_and_title() {
        let named = row("api", Some("laptop"));
        assert_eq!(widths(&named, 32), ([3, 10, 8, 6], 1));
        assert_eq!(widths(&named, 31), ([3, 18, 0, 6], 1));
        assert_eq!(widths(&named, 23), ([3, 10, 0, 6], 1));
        assert_eq!(widths(&named, 22), ([0, 13, 0, 6], 1));
        assert_eq!(widths(&named, 10), ([0, 1, 0, 6], 1));
        let local = row("api", None);
        assert_eq!(widths(&local, 23), ([3, 10, 0, 6], 1));
        assert_eq!(widths(&local, 22), ([0, 13, 0, 6], 1));
        assert_eq!(widths(&named, 6), ([0, 0, 0, 4], 1));
        for none in [0, 1, 2] {
            assert_eq!(widths(&named, none), ([0, 0, 0, 0], 1));
        }
        assert_eq!(label(&named[0], 6), " Idle ");
        assert_eq!(label(&named[0], 5), " Id… ");
    }

    /// DRW-02 (pure supplement, the sessions list): the columns lie side by
    /// side on their line, a gap between them, clear of the first cell, the
    /// mark's, and of the last; none reaches past the line.
    #[test]
    fn drw_02_the_columns_lie_side_by_side_inside_the_line() {
        let list = |width| Rect::new(3, 5, width, 4);
        let line = |width| Rect::new(3, 7, width, 1);
        let spans = |rows: &[View], width| {
            let cells = Columns::of(rows, list(width)).on(line(width));
            [cells.name, cells.title, cells.machine, cells.status].map(|cells| {
                assert_eq!((cells.y, cells.height), (7, 1));
                (cells.x, cells.right())
            })
        };
        let named = row("api", Some("laptop"));
        assert_eq!(spans(&named, 80), [(4, 7), (9, 64), (66, 74), (76, 82)]);
        let one = row("x", None);
        assert_eq!(spans(&one, 32), [(4, 5), (6, 27), (28, 28), (28, 34)]);
        assert_eq!(spans(&named, 32), [(4, 7), (8, 18), (19, 27), (28, 34)]);
        assert_eq!(spans(&named, 31), [(4, 7), (8, 26), (27, 27), (27, 33)]);
        assert_eq!(spans(&named, 22), [(4, 4), (4, 17), (18, 18), (18, 24)]);
        assert_eq!(spans(&named, 6), [(4, 4), (4, 4), (4, 4), (4, 8)]);
        assert_eq!(inside(line(0)), Rect::new(3, 7, 0, 1));
        assert_eq!(inside(line(1)), Rect::new(4, 7, 0, 1));
    }
}
