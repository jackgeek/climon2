//! The large sessions drawer (#858; sessions-drawer.md, "Large layout",
//! "Keys", "Mouse" and "Search"): modal, it covers the session with every
//! column and a search. Typing, pastes, Backspace, Left, Right, Home and
//! End edit the search, which keeps the rows it matches in row order; Up,
//! Down, PageUp and PageDown move the highlight among them without
//! wrapping; Enter switches to the highlighted row and Escape closes;
//! Delete asks for the Delete confirmation. A click on a row switches to
//! it, a click elsewhere does nothing, and a wheel notch moves the
//! highlight a row. Pure.
use super::Place;
use crate::{
    mouse::{Gesture, Mouse},
    router::{Begin, Key, Pasted, Routed},
};
use climon2_monitor::{
    SessionAt, View,
    search::{Edit, Search},
};
use ratatui::layout::{Position, Rect};

mod draw;
mod keys;
mod mouse;

/// The least cells inside the drawer that make room for the annotations
/// pane on the right.
const PANE_CELLS: u16 = 60;

/// What the large drawer asks of the interface after taking input.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Said {
    Nothing,
    /// Switch to this row and close.
    Switch(SessionAt),
    /// Close, the selected session unchanged.
    Closed,
    /// Open the Delete confirmation for the highlighted row.
    Delete,
}

/// The large drawer's search, highlight and scroll.
pub(crate) struct Large {
    search: Search,
    /// The highlighted row's identity, kept while rows reorder.
    highlight: Option<SessionAt>,
    /// An update cleared the highlight since the search last changed, so
    /// a row that comes to match does not take it (#663).
    cleared: bool,
    /// The first matching row in view, as far as the list allows.
    top: usize,
    /// Whether its last line holds a hub monitor's status strip.
    strip: bool,
    /// The latest search edit was refused for its length.
    refused: bool,
}

/// Where the open large drawer's parts are.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Parts {
    /// The search line, across both halves.
    search: Rect,
    /// The line under the search.
    separator: Rect,
    /// The list, the left half while there is a right one.
    list: Rect,
    /// The highlighted row's annotations, with 60 cells or more inside.
    pane: Option<Rect>,
    /// The last line, for the strip or a refusal, across both halves.
    bottom: Rect,
}

impl Large {
    /// Opens with an empty search of at most `limit` bytes, the strip's
    /// line kept while `strip`, highlighting `selected` when it is listed
    /// and otherwise the first row; [`Large::reveal`] brings it into view
    /// once the drawer has its place.
    pub(crate) fn new(
        (limit, strip): (usize, bool),
        rows: &[View],
        selected: Option<&SessionAt>,
    ) -> Self {
        let row = rows.iter().find(|row| Some(&row.id) == selected);
        let highlight = row.or(rows.first()).map(|row| row.id.clone());
        Self {
            search: Search::new(limit),
            highlight,
            cleared: false,
            top: 0,
            strip,
            refused: false,
        }
    }

    /// Keeps a line for a hub monitor's status strip while `strip` says
    /// there is one (#511, #513).
    pub(crate) fn keep_strip(&mut self, strip: bool) {
        self.strip = strip;
    }

    /// The highlighted row's identity, while it is listed and matches.
    pub(crate) fn highlighted(&self, rows: &[View]) -> Option<SessionAt> {
        let matching = self.matching(rows);
        self.index(&matching)
            .map(|index| matching[index].id.clone())
    }

    /// The highlighted row's identity, as last kept.
    pub(crate) fn highlight(&self) -> Option<&SessionAt> {
        self.highlight.as_ref()
    }

    /// Input for the drawer in `place`: keys, pastes and mouse reports.
    pub(crate) fn input(&mut self, input: &Routed, rows: &[View], place: Place) -> Said {
        match input {
            Routed::Key(key) => self.key(key, rows, place),
            Routed::Paste(pasted) => self.paste(pasted, rows, place),
            Routed::Mouse(mouse) => self.mouse(*mouse, rows, place),
            _ => Said::Nothing,
        }
    }

    /// The rows the search matches, in row order.
    fn matching<'a>(&self, rows: &'a [View]) -> Vec<&'a View> {
        rows.iter().filter(|row| self.search.matches(row)).collect()
    }

    /// The highlighted row's index among `matching`, if it is there.
    fn index(&self, matching: &[&View]) -> Option<usize> {
        let id = self.highlight.as_ref()?;
        matching.iter().position(|row| &row.id == id)
    }

    /// Scrolls the list so the highlighted row is in view.
    pub(crate) fn reveal(&mut self, rows: &[View], place: Place) {
        if let Some(index) = self.index(&self.matching(rows)) {
            let visible = self.visible(place);
            self.top = self.top.min(index).max((index + 1).saturating_sub(visible));
        }
    }

    /// How many rows the list shows in `place`, at least one.
    fn visible(&self, place: Place) -> usize {
        usize::from(self.parts(place).list.height).max(1)
    }

    /// The first of `count` matching rows in view: never so far down that
    /// rows could show and do not.
    fn first(&self, count: usize, place: Place) -> usize {
        self.top.min(count.saturating_sub(self.visible(place)))
    }

    /// After rows changed: a highlighted row that is gone or no longer
    /// matches loses the highlight until the user moves it or clicks a
    /// row. With nothing highlighted since the search last changed, the
    /// first row that has come to match takes it (#663).
    pub(crate) fn update(&mut self, rows: &[View]) {
        let kept = self.highlighted(rows);
        self.cleared |= self.highlight.is_some() && kept.is_none();
        self.highlight = match kept {
            None if !self.cleared => self.matching(rows).first().map(|row| row.id.clone()),
            kept => kept,
        };
    }

    /// A confirmed Delete removed `id` (#117): a highlight on it falls back
    /// to the matching row now at its place, else the one before it.
    pub(crate) fn dismissed(&mut self, id: &SessionAt, before: &[View], after: &[View]) {
        if self.highlight.as_ref() == Some(id) {
            let ids = |rows| -> Vec<&SessionAt> {
                self.matching(rows).into_iter().map(|row| &row.id).collect()
            };
            self.highlight = climon2_monitor::fallback(id, &ids(before), &ids(after));
        }
    }

    /// The drawer's parts in `place`: inside it, the search line, the
    /// separator under it, the list, and the last line while it holds the
    /// strip or a refusal; the list's right half is the annotations pane
    /// while there are 60 cells inside.
    pub(super) fn parts(&self, place: Place) -> Parts {
        let inner = place.list();
        let line = |y: u16, room: bool| Rect {
            y,
            height: u16::from(room),
            ..inner
        };
        let bottom = u16::from(self.strip || self.refused).min(inner.height.saturating_sub(2));
        let list = Rect {
            y: inner.y + inner.height.min(2),
            height: inner.height.saturating_sub(2 + bottom),
            ..inner
        };
        let (list, pane) = split(list);
        Parts {
            search: line(inner.y, inner.height >= 1),
            separator: line(inner.y + 1, inner.height >= 2),
            list,
            pane,
            bottom: line(inner.bottom().saturating_sub(1), bottom == 1),
        }
    }
}

/// `list` split down the middle by a one-cell divider while it is 60 cells
/// wide or more: the left half, and the right half after the divider.
fn split(list: Rect) -> (Rect, Option<Rect>) {
    if list.width < PANE_CELLS {
        return (list, None);
    }
    let left = (list.width - 1) / 2;
    let pane = Rect {
        x: list.x + left + 1,
        width: list.width - left - 1,
        ..list
    };
    (
        Rect {
            width: left,
            ..list
        },
        Some(pane),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{drawer::Look, mouse::sgr, paint::HostCursor, theme::Theme};
    use climon2_monitor::SessionState;
    use ratatui::{buffer::Buffer, style::Modifier};
    use std::time::SystemTime;
    use unicode_width::UnicodeWidthStr;

    pub(super) fn id(index: usize) -> SessionAt {
        SessionAt::local(
            format!("00000000-0000-4000-8000-0000000000{index:02x}")
                .parse()
                .unwrap(),
        )
    }

    /// Rows of `(status, machine, title)`, each Starting, whose label is
    /// not inverted.
    pub(super) fn rows(rows: &[(&str, Option<&str>, &str)]) -> Vec<View> {
        rows.iter()
            .enumerate()
            .map(|(index, (status, machine, label))| View {
                id: id(index),
                status: (*status).to_owned(),
                state: SessionState::Starting,
                machine: machine.map(str::to_owned),
                label: (*label).to_owned(),
                since: SystemTime::UNIX_EPOCH,
                annotations: Default::default(),
            })
            .collect()
    }

    /// `count` running rows titled a, b, c and so on.
    pub(super) fn letters(count: u8) -> Vec<View> {
        let titles: Vec<String> = (b'a'..b'a' + count)
            .map(|letter| char::from(letter).to_string())
            .collect();
        let shown: Vec<_> = titles
            .iter()
            .map(|title| ("Running", None, title.as_str()))
            .collect();
        rows(&shown)
    }

    /// A bordered drawer 20 wide whose list shows three rows.
    pub(super) const PLACE: Place = Place {
        area: Rect::new(0, 1, 20, 7),
        edge: crate::drawer::Edge::Dialog { lined: true },
    };

    pub(super) fn opened(rows: &[View], selected: Option<usize>) -> Large {
        let selected = selected.map(id);
        let mut large = Large::new((4096, false), rows, selected.as_ref());
        large.reveal(rows, PLACE);
        large
    }

    pub(super) fn bytes(bytes: &[u8]) -> Routed {
        Routed::Key(Key::Bytes(bytes.to_vec()))
    }

    pub(super) fn cursor(last: u8) -> Routed {
        Routed::Key(Key::Cursor(last))
    }

    pub(super) fn typed(large: &mut Large, text: &str, rows: &[View]) {
        for byte in text.bytes() {
            assert_eq!(large.input(&bytes(&[byte]), rows, PLACE), Said::Nothing);
        }
    }

    pub(super) fn click(column: u16, row: u16, code: u16) -> Routed {
        let report = format!("<{code};{};{}M", column + 1, row + 1);
        Routed::Mouse(sgr(report.as_bytes()).unwrap())
    }

    pub(super) fn lines(buffer: &Buffer) -> Vec<String> {
        let area = buffer.area;
        (area.y..area.bottom())
            .map(|y| {
                let mut line = String::new();
                let mut skip = 0;
                for x in area.x..area.right() {
                    if skip > 0 {
                        skip -= 1;
                        continue;
                    }
                    let symbol = buffer[(x, y)].symbol();
                    skip = symbol.width().saturating_sub(1);
                    line.push_str(symbol);
                }
                line
            })
            .collect()
    }

    fn drawn(
        large: &Large,
        rows: &[View],
        place: Place,
        (selected, strip): (Option<&SessionAt>, Option<&str>),
    ) -> (Buffer, Option<HostCursor>) {
        let mut buffer = Buffer::empty(place.area);
        let look = Look {
            rows,
            theme: Theme::new(None),
            tint: None,
            line: ratatui::style::Color::DarkGray,
            selected,
            keys: true,
            strip,
        };
        let cursor = large.render(&look, place, &mut buffer);
        (buffer, cursor)
    }

    /// DRW-06 (pure supplement, live updates): reordering keeps the
    /// highlighted row; one removed, or no longer matching, loses the
    /// highlight until the user moves it; a confirmed Delete's fallback
    /// takes the matching row now in its place.
    #[test]
    fn updates_keep_the_highlight_until_its_row_goes_or_stops_matching() {
        let rows = letters(3);
        let mut large = opened(&rows, Some(1));
        let reordered: Vec<View> = rows.iter().rev().cloned().collect();
        large.update(&reordered);
        assert_eq!(large.highlighted(&reordered), Some(id(1)));
        let fewer = vec![rows[0].clone(), rows[2].clone()];
        large.update(&fewer);
        assert_eq!(large.highlighted(&fewer), None);
        large.update(&rows);
        assert_eq!(large.highlighted(&rows), None, "until the user moves it");
        large.input(&cursor(b'B'), &rows, PLACE);
        assert_eq!(large.highlighted(&rows), Some(id(0)));
        let mut renamed = rows.clone();
        typed(&mut large, "a", &rows);
        renamed[0].label = "z".to_owned();
        large.update(&renamed);
        assert_eq!(large.highlighted(&renamed), None, "no longer matching");
        let mut matching_again = renamed.clone();
        matching_again[1].label = "a".to_owned();
        large.update(&matching_again);
        assert_eq!(large.highlighted(&matching_again), None, "stays cleared");
        let mut large = opened(&rows, Some(1));
        large.dismissed(&id(1), &rows, &fewer);
        assert_eq!(large.highlighted(&fewer), Some(id(2)));
    }

    /// DRW-06 (pure supplement, live updates, #663): with nothing
    /// highlighted since the search last changed, the first row an update
    /// brings to match it is highlighted, as a changed search highlights
    /// its first match, so Enter switches to it; the same holds for the
    /// first rows listed after opening on none.
    #[test]
    fn a_row_that_comes_to_match_an_unanswered_search_is_highlighted() {
        let rows = letters(3);
        let mut large = opened(&rows, None);
        typed(&mut large, "alpha", &rows);
        assert_eq!(large.highlighted(&rows), None, "nothing matches yet");
        large.update(&rows);
        assert_eq!(large.highlighted(&rows), None, "still nothing");
        let mut titled = rows.clone();
        titled[1].label = "Alpha".to_owned();
        titled[2].label = "alphabet".to_owned();
        large.update(&titled);
        assert_eq!(large.highlighted(&titled), Some(id(1)), "the first match");
        let said = large.input(&bytes(b"\r"), &titled, PLACE);
        assert_eq!(said, Said::Switch(id(1)));
        let mut large = opened(&[], None);
        large.update(&rows);
        assert_eq!(large.highlighted(&rows), Some(id(0)), "the first row");
    }

    /// DRW-06 (pure supplement, live updates, #1018): an untitled row is
    /// labelled by its command, which a search can match by its letters
    /// alone. Typed while two rows are untitled, the search keeps the
    /// highlight on the first; that row's title then stops it matching,
    /// so the highlight is cleared, and the other row's title does not
    /// bring it back. Down then highlights the one match and stays on it.
    #[test]
    fn a_highlight_lost_to_a_title_stays_cleared_until_down() {
        let command = |script: &str| {
            format!(
                "C:\\Program Files\\PowerShell\\7\\pwsh.exe -NoLogo -NoProfile \
                 -ExecutionPolicy Bypass -File C:\\work\\{script}.ps1 C:\\work"
            )
        };
        let mut rows = letters(2);
        rows[0].label = command("session-0");
        rows[1].label = command("session-1");
        let mut large = opened(&rows, None);
        typed(&mut large, "Alpha", &rows);
        assert_eq!(large.matching(&rows).len(), 2, "both commands match");
        assert_eq!(large.highlighted(&rows), Some(id(0)));
        rows[0].label = "RELAYED".to_owned();
        large.update(&rows);
        assert_eq!(large.highlighted(&rows), None, "no longer matching");
        rows[1].label = "Alpha".to_owned();
        large.update(&rows);
        assert_eq!(large.highlighted(&rows), None, "stays cleared");
        assert_eq!(large.input(&bytes(b"\r"), &rows, PLACE), Said::Nothing);
        for _ in 0..2 {
            large.input(&cursor(b'B'), &rows, PLACE);
            assert_eq!(large.highlighted(&rows), Some(id(1)));
        }
        let said = large.input(&bytes(b"\r"), &rows, PLACE);
        assert_eq!(said, Said::Switch(id(1)));
    }

    /// Too short for its list, the drawer keeps the search line from one
    /// line inside and the separator from two; PageDown still moves one
    /// row.
    #[test]
    fn a_drawer_too_short_for_rows_keeps_its_search_and_pages_by_one() {
        let rows = letters(3);
        let inside = |height: u16| Place {
            area: Rect::new(0, 0, 20, height + 2),
            edge: crate::drawer::Edge::Dialog { lined: true },
        };
        let mut large = opened(&rows, None);
        let none = large.parts(inside(0));
        assert_eq!((none.search.height, none.separator.height), (0, 0));
        let two = large.parts(inside(2));
        assert_eq!((two.search.height, two.separator.height), (1, 1));
        assert_eq!(two.list.height, 0);
        large.input(&bytes(b"\x1b[6~"), &rows, inside(2));
        assert_eq!(large.highlighted(&rows), Some(id(1)));
    }

    /// DRW-02 (pure supplement, large layout, chrome on, under 60 cells
    /// inside): the search first, with its cursor; a bright black line
    /// under it joined to the border; one line per row with the status
    /// and machine columns, each label padded, and the title, cut with
    /// `…`; the highlighted
    /// row reversed but for its status label, the selected one marked;
    /// a hub monitor's strip last, or why the search refused an edit.
    #[test]
    fn the_large_layout_draws_search_rows_and_strip() {
        let mut rows = rows(&[
            ("Running", Some("laptop"), "Alpha"),
            ("Idle", Some("local"), "日本語ラベル"),
        ]);
        rows[0].state = SessionState::Running;
        let mut large = Large::new((4, true), &rows, Some(&id(1)));
        typed(&mut large, "l", &rows);
        let place = Place {
            area: Rect::new(0, 0, 26, 7),
            edge: crate::drawer::Edge::Dialog { lined: true },
        };
        let (buffer, cursor) = drawn(&large, &rows, place, (Some(&id(0)), Some("● laptop")));
        assert_eq!(
            lines(&buffer),
            [
                format!("╭─ sessions {}╮", "─".repeat(13)),
                format!("│ l{:22}│", ""),
                format!("├{}┤", "─".repeat(24)),
                "│▌ Running   laptop  Alp…│".to_owned(),
                "│  Idle              日… │".to_owned(),
                format!("│● laptop{:16}│", ""),
                format!("╰{}╯", "─".repeat(24)),
            ]
        );
        assert_eq!(
            cursor,
            Some(HostCursor {
                column: 3,
                row: 1,
                style: 0
            })
        );
        let reversed = |x: u16, y: u16| buffer[(x, y)].modifier.contains(Modifier::REVERSED);
        assert!(reversed(23, 4) && !reversed(2, 4), "all but the label");
        assert!(!reversed(22, 3) && !reversed(2, 3), "not highlighted");
        assert!(reversed(12, 3), "the machine's chip");
        assert_eq!(buffer[(2, 3)].fg, ratatui::style::Color::Green, "Running");
        assert!(buffer[(21, 3)].modifier.contains(Modifier::BOLD));
        typed(&mut large, "abcd", &rows);
        let (buffer, _) = drawn(&large, &rows, place, (None, None));
        assert_eq!(lines(&buffer)[5], "│Search is limited to 4 …│");
    }

    /// DRW-03 (pure supplement, large layout): opened on the first row,
    /// it lists from the top, and its last line says nothing of the
    /// search until an edit is refused.
    #[test]
    fn it_opens_listing_from_the_top_with_no_refusal() {
        let rows = letters(7);
        let large = Large::new((4096, false), &rows, None);
        let (buffer, _) = drawn(&large, &rows, PLACE, (None, None));
        let shown = lines(&buffer);
        assert!(shown[3].contains(" a"), "{shown:?}");
        assert!(shown[5].contains(" c"), "{shown:?}");
        assert!(
            shown.iter().all(|line| !line.contains("Search")),
            "{shown:?}"
        );
    }

    /// DRW-02 (pure supplement, large layout): with a hub monitor's strip
    /// on its last line the list keeps to the rows above it.
    #[test]
    fn the_strip_takes_the_last_line_from_the_list() {
        let rows = letters(7);
        let large = Large::new((4096, true), &rows, None);
        let (buffer, _) = drawn(&large, &rows, PLACE, (None, Some("● hub")));
        let shown = lines(&buffer);
        assert!(shown[3].contains(" a"), "{shown:?}");
        assert!(shown[4].contains(" b"), "{shown:?}");
        assert_eq!(shown[5], format!("│● hub{:13}│", ""));
        assert_eq!(shown[6], format!("╰{}╯", "─".repeat(18)));
    }

    /// DRW-06 (pure supplement, large layout): a search edit that changes
    /// the matches scrolls the list back to its top, as far as the
    /// highlighted row allows.
    #[test]
    fn a_changed_search_scrolls_back_to_the_top() {
        let rows = rows(&[
            ("Idle", None, "xa"),
            ("Idle", None, "xb"),
            ("Idle", None, "c"),
            ("Idle", None, "d"),
            ("Idle", None, "xe"),
            ("Idle", None, "xf"),
        ]);
        let mut large = opened(&rows, Some(4));
        let before = lines(&drawn(&large, &rows, PLACE, (None, None)).0);
        assert!(before[3].contains("c"), "{before:?}");
        typed(&mut large, "x", &rows);
        assert_eq!(large.highlighted(&rows), Some(id(4)));
        let after = lines(&drawn(&large, &rows, PLACE, (None, None)).0);
        assert!(after[3].contains("xa"), "{after:?}");
        assert!(after[5].contains("xe"), "{after:?}");
    }

    /// DRW-02 (pure supplement, large layout): with one row inside its
    /// border there is room for the search alone, and no line under it
    /// breaks the border below.
    #[test]
    fn one_row_inside_shows_the_search_alone() {
        let rows = letters(2);
        let large = opened(&rows, None);
        let place = Place {
            area: Rect::new(0, 0, 20, 3),
            edge: crate::drawer::Edge::Dialog { lined: true },
        };
        let (buffer, cursor) = drawn(&large, &rows, place, (None, None));
        assert_eq!(
            lines(&buffer),
            [
                format!("╭─ sessions {}╮", "─".repeat(7)),
                format!("│{:18}│", ""),
                format!("╰{}╯", "─".repeat(18)),
            ]
        );
        assert_eq!(
            cursor,
            Some(HostCursor {
                column: 2,
                row: 1,
                style: 0
            })
        );
    }

    /// DRW-02 and CHR-08 (pure supplement, large layout, 60 cells or more
    /// inside): the list takes the left half, a `│` in the dialog's line
    /// splits off the right, which shows the highlighted row's name and
    /// note, `Unnamed` and `No note` in italic; the search spans both
    /// halves, and the rule under it and, with chrome on, the bottom line
    /// join the split. With chrome off the bold heading stands over them
    /// and nothing edges the box; without a highlight the right half is
    /// empty.
    #[test]
    fn sixty_cells_split_off_the_highlighted_rows_annotations() {
        let rows = rows(&[("Running", None, "Alpha"), ("Idle", None, "Beta")]);
        let large = opened(&rows, Some(1));
        let place = |(width, height), lined| Place {
            area: Rect::new(0, 0, width, height),
            edge: crate::drawer::Edge::Dialog { lined },
        };
        let bare = place((61, 5), false);
        let (buffer, _) = drawn(&large, &rows, bare, (None, None));
        let shown = lines(&buffer);
        let split = |left: &str, right: &str| format!("{left:30}│ {right:29}");
        assert_eq!(shown[0], format!("{:61}", " sessions"));
        assert_eq!(shown[1].trim(), "");
        let rule = format!(" {}┬{} ", "─".repeat(29), "─".repeat(29));
        assert_eq!(shown[2], rule);
        assert_eq!(shown[3], split("  Running  Alpha", "Unnamed"));
        assert_eq!(shown[4], split("  Idle     Beta", "No note"));
        assert!(buffer[(32, 3)].modifier.contains(Modifier::ITALIC));
        let (buffer, _) = drawn(&large, &rows, place((63, 6), true), (None, None));
        let shown = lines(&buffer);
        let line = |cells| "─".repeat(cells);
        assert_eq!(shown[0], format!("╭─ sessions {}╮", line(50)));
        assert_eq!(shown[2], format!("├{}┬{}┤", line(30), line(30)));
        let row = split("  Running  Alpha", "Unnamed");
        assert_eq!(shown[3], format!("│{row}│"));
        assert_eq!(shown[5], format!("╰{}┴{}╯", line(30), line(30)));
        for cell in [(0, 0), (31, 2), (31, 3), (31, 5)] {
            assert_eq!(buffer[cell].fg, ratatui::style::Color::DarkGray);
        }
        let narrow = place((59, 5), false);
        let (buffer, _) = drawn(&large, &rows, narrow, (None, None));
        assert_eq!(lines(&buffer)[3], format!("{:59}", "  Running  Alpha"));
        let mut large = opened(&rows, Some(1));
        typed(&mut large, "zz", &rows);
        let (buffer, _) = drawn(&large, &rows, bare, (None, None));
        assert_eq!(lines(&buffer)[3], split("", ""));
    }

    /// DRW-02 (pure supplement, #861): a named row's name shows in its
    /// colour and bold, and its note is wrapped to the pane, its last row
    /// cut with `…` when more follows.
    #[test]
    fn the_annotations_pane_shows_the_name_and_the_wrapped_note() {
        use climon2_monitor::annotations::{Color, Name, Note};
        let mut rows = rows(&[("Running", None, "Alpha")]);
        rows[0].annotations.name = Name::new("api".to_owned());
        rows[0].annotations.color = Some(Color::Cyan);
        let note = format!("{}\nsecond\nthird", "x".repeat(40));
        rows[0].annotations.note = Note::new(note);
        let large = opened(&rows, Some(1));
        let place = Place {
            area: Rect::new(0, 0, 61, 6),
            edge: crate::drawer::Edge::Dialog { lined: false },
        };
        let (buffer, _) = drawn(&large, &rows, place, (None, None));
        let shown = lines(&buffer);
        assert_eq!(
            shown[3],
            format!("{:30}│ {:29}", "  Running  api • Alpha", "api")
        );
        assert_eq!(shown[4], format!("{:30}│ {:29}", "", "x".repeat(29)));
        assert_eq!(
            shown[5],
            format!("{:30}│ {:29}", "", format!("{}…", "x".repeat(11)))
        );
        let name = &buffer[(32, 3)];
        assert_eq!(name.fg, ratatui::style::Color::Cyan);
        assert!(name.modifier.contains(Modifier::BOLD));
    }

    /// STA-10 (pure supplement, #1474): the annotations pane draws a name
    /// and a note plain, whatever they hold: a machine's name padded like
    /// a chip or before `: `, wide and combining characters. No cell of
    /// the pane is reversed, beside a highlighted row that is.
    #[test]
    fn sta_10_the_annotations_pane_reverses_no_name_or_note() {
        use climon2_monitor::annotations::{Name, Note};
        let mut rows = rows(&[("Running", Some("laptop"), "Alpha")]);
        rows[0].annotations.name = Name::new("laptop: api".to_owned());
        let note = " laptop  psql\nlaptop: 東京 e\u{301}\n laptop ";
        rows[0].annotations.note = Note::new(note.to_owned());
        let large = opened(&rows, Some(1));
        let place = Place {
            area: Rect::new(0, 0, 61, 7),
            edge: crate::drawer::Edge::Dialog { lined: false },
        };
        let (buffer, _) = drawn(&large, &rows, place, (None, None));
        let shown = lines(&buffer);
        assert!(
            shown[3].ends_with(&format!("│ {:29}", "laptop: api")),
            "{shown:?}"
        );
        assert!(
            shown[4].ends_with(&format!("│ {:29}", " laptop  psql")),
            "{shown:?}"
        );
        let reversed = |x: u16, y: u16| buffer[(x, y)].modifier.contains(Modifier::REVERSED);
        for y in 0..7 {
            let pane: Vec<u16> = (30..61).filter(|x| reversed(*x, y)).collect();
            assert_eq!(pane, [0u16; 0], "row {y}");
        }
        assert!(reversed(29, 3), "the highlighted row beside it");
    }
}
