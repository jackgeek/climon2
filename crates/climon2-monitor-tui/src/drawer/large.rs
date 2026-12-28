//! The large sessions drawer (#858; sessions-drawer.md, "The sessions
//! list", "Keys", "Mouse" and "Search"): modal, it covers the session with a
//! search over a list of four columns (#1490) and the highlighted session's
//! annotations under it (#1491). Typing, pastes, Backspace, Left, Right, Home and
//! End edit the search, which keeps the rows it matches in row order; Up,
//! Down, PageUp and PageDown move the highlight among them without
//! wrapping; Enter switches to the highlighted row and Escape closes;
//! Delete asks for the Delete confirmation. A click on a row switches to
//! it, a click elsewhere does nothing, and a wheel notch moves the
//! highlight a row. Pure.
use super::Place;
use crate::{
    dialog,
    mouse::{Gesture, Mouse},
    query,
    router::{Begin, Key, Pasted, Routed},
};
use climon2_monitor::{
    SessionAt, View,
    search::{Edit, Search},
};
use ratatui::layout::{Position, Rect};

mod columns;
mod draw;
mod keys;
mod mouse;
mod pane;

/// The least rows the annotations pane takes, its rule included.
const PANE_ROWS: u16 = 5;
/// The least rows of the list that let the pane stay.
const LIST_ROWS: u16 = 6;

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

/// Where the open large drawer's parts are, from the top, each across the
/// inside of the dialog.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Parts {
    /// The search line.
    search: Rect,
    /// The rule under the search.
    separator: Rect,
    list: Rect,
    /// The rule over the annotations pane, and the pane, while there is one.
    divider: Rect,
    pane: Rect,
    /// The rule over the last line, while there is one.
    rule: Rect,
    /// The last line, for the strip or a refusal.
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

    /// The drawer's parts in `place`: the search line, the rule under it,
    /// the list, a rule and the annotations pane, and while the last line
    /// holds the strip or a refusal, a rule and that line. As the drawer
    /// gets shorter the pane goes first, with its rule, then the last
    /// line's rule, then the list, then the last line.
    pub(super) fn parts(&self, place: Place) -> Parts {
        let inner = place.list();
        let mut left = inner;
        let mut take = |height: u16| {
            let part = Rect {
                height: height.min(left.height),
                ..left
            };
            left.y += part.height;
            left.height -= part.height;
            part
        };
        let (search, separator) = (take(1), take(1));
        let under = inner.height - search.height - separator.height;
        let bottom = u16::from(self.strip || self.refused).min(under);
        let rule = u16::from(under > 2).min(bottom);
        let above = under - rule - bottom;
        let pane = pane_rows(under, above);
        let divider = pane.min(1);
        Parts {
            search,
            separator,
            list: take(above - pane),
            divider: take(divider),
            pane: take(pane - divider),
            rule: take(rule),
            bottom: take(bottom),
        }
    }
}

/// The rows of the annotations pane, its rule included: 30% of `under`,
/// the drawer's rows below the search and its rule, and at least 5; none
/// where that would leave the list under 6 of the `above` rows the two share.
fn pane_rows(under: u16, above: u16) -> u16 {
    let wanted = dialog::cells(usize::from(under) * 3 / 10).max(PANE_ROWS);
    [0, wanted][usize::from(above >= wanted + LIST_ROWS)]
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

    /// A bordered drawer 40 wide with no annotations pane.
    const WIDE: Place = Place {
        area: Rect::new(0, 0, 40, 9),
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
            track: ratatui::style::Color::DarkGray,
            selected,
            keys: true,
            strip,
            unsupported: false,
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

    /// DRW-02 (pure supplement, the sessions list, chrome on): the search
    /// first, with its cursor; a rule under it joined to the dialog's line;
    /// one line per row; another rule, and a hub monitor's strip last, a
    /// cell in as the rest, or why the search refused an edit.
    #[test]
    fn drw_02_the_search_comes_first_and_the_strip_last_between_rules() {
        let mut rows = rows(&[("Running", None, "Alpha"), ("Idle", None, "日本語ラベル")]);
        rows[0].state = SessionState::Running;
        let mut large = Large::new((4, true), &rows, Some(&id(1)));
        typed(&mut large, "l", &rows);
        rows[1].label = "l日本語ラベル".to_owned();
        let place = Place {
            area: Rect::new(0, 0, 26, 8),
            edge: crate::drawer::Edge::Dialog { lined: true },
        };
        let (buffer, cursor) = drawn(&large, &rows, place, (Some(&id(0)), Some("● laptop")));
        let rule = format!("├{}┤", "─".repeat(24));
        assert_eq!(
            lines(&buffer),
            [
                format!("╭─ sessions {}╮", "─".repeat(13)),
                format!("│ [ l{:17} ] │", ""),
                rule.clone(),
                "│▶Alpha         Running  │".to_owned(),
                "│ l日本語ラベ…  Idle     │".to_owned(),
                rule,
                format!("│ ● laptop{:15}│", ""),
                format!("╰{}╯", "─".repeat(24)),
            ]
        );
        assert_eq!(
            cursor,
            Some(HostCursor {
                column: 5,
                row: 1,
                style: 0
            })
        );
        typed(&mut large, "abcd", &rows);
        let (buffer, _) = drawn(&large, &rows, place, (None, None));
        assert_eq!(lines(&buffer)[6], "│ Search is limited to … │");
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
            shown.iter().all(|line| !line.contains("Search is")),
            "{shown:?}"
        );
    }

    /// DRW-02 (pure supplement, the sessions list, #1490, #1491): the
    /// annotations pane takes 30% of the lines below the search, its rule
    /// included, and at least 5; the strip and its rule take two; the list
    /// has the rest. As the drawer gets shorter the pane goes first, once
    /// the list would get under 6 lines, then the strip's rule, then the
    /// list, then the strip.
    #[test]
    fn drw_02_a_short_drawer_drops_the_pane_then_the_rule_then_the_list() {
        let rows = letters(7);
        let heights = |strip, inside: u16| {
            let place = Place {
                area: Rect::new(4, 2, 20, inside + 2),
                edge: crate::drawer::Edge::Dialog { lined: true },
            };
            let parts = Large::new((4096, strip), &rows, None).parts(place);
            let parts = [
                parts.search,
                parts.separator,
                parts.list,
                parts.divider,
                parts.pane,
                parts.rule,
                parts.bottom,
            ];
            let mut y = 3;
            for part in parts {
                assert_eq!((part.x, part.y, part.width), (5, y, 18));
                y += part.height;
            }
            assert_eq!(y, 3 + inside, "every line is a part's");
            parts.map(|part| part.height)
        };
        assert_eq!(heights(false, 42), [1, 1, 28, 1, 11, 0, 0], "30%");
        assert_eq!(heights(true, 42), [1, 1, 26, 1, 11, 1, 1]);
        assert_eq!(heights(false, 22), [1, 1, 14, 1, 5, 0, 0], "30% is 6");
        assert_eq!(heights(false, 21), [1, 1, 14, 1, 4, 0, 0], "at least 5");
        assert_eq!(heights(false, 13), [1, 1, 6, 1, 4, 0, 0]);
        assert_eq!(heights(false, 12), [1, 1, 10, 0, 0, 0, 0], "the pane goes");
        assert_eq!(heights(true, 15), [1, 1, 6, 1, 4, 1, 1]);
        assert_eq!(heights(true, 14), [1, 1, 10, 0, 0, 1, 1], "the pane goes");
        assert_eq!(heights(true, 5), [1, 1, 1, 0, 0, 1, 1]);
        assert_eq!(heights(true, 4), [1, 1, 1, 0, 0, 0, 1]);
        assert_eq!(heights(true, 3), [1, 1, 0, 0, 0, 0, 1]);
        assert_eq!(heights(true, 2), [1, 1, 0, 0, 0, 0, 0]);
        assert_eq!(heights(true, 1), [1, 0, 0, 0, 0, 0, 0]);
        assert_eq!(heights(true, 0), [0; 7]);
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

    /// DRW-02 (pure supplement, the sessions list, #1489): the empty search
    /// shows its placeholder, gone at the first character and back once
    /// that is deleted; a list with no session says so, and one whose
    /// search matches none says that, in italic, on its first line.
    #[test]
    fn drw_02_an_empty_search_and_an_empty_list_say_what_they_are() {
        let shown = |large: &Large, rows: &[View]| {
            let (buffer, cursor) = drawn(large, rows, WIDE, (None, None));
            let lines = lines(&buffer);
            let italic = |y: u16| {
                let cells = (0..40).map(|x| &buffer[(x, y)]);
                let cells = cells.filter(|cell| cell.modifier == Modifier::ITALIC);
                cells.map(|cell| cell.symbol()).collect::<String>()
            };
            let at = |y: usize| lines[y].trim_matches(['│', ' ']).to_owned();
            assert_eq!(cursor.map(|cursor| cursor.row), Some(1));
            ([at(1), at(3), at(4)], italic(1), italic(3))
        };
        let search = |text: &str| format!("[ {text:32} ]");
        let empty = search(" Search sessions");
        let rows = letters(1);
        let mut large = Large::new((4096, false), &rows, None);
        let title = format!("a{}Running", " ".repeat(27));
        let listed = shown(&large, &rows);
        assert_eq!(listed.0, [empty.clone(), title, String::new()]);
        assert_eq!((listed.1, listed.2), ("Search sessions".into(), "".into()));
        typed(&mut large, "z", &rows);
        let none = "No session matches";
        let unmatched = [search("z"), none.to_owned(), String::new()];
        assert_eq!(shown(&large, &rows), (unmatched, "".into(), none.into()));
        large.input(&bytes(b"\x7f"), &rows, WIDE);
        assert_eq!(shown(&large, &rows).0[0], empty);
        let nothing = "No sessions to show.".to_owned();
        assert_eq!(
            shown(&large, &[]).0,
            [empty, nothing.clone(), String::new()]
        );
        typed(&mut large, "z", &[]);
        let (said, _, italic) = shown(&large, &[]);
        assert_eq!((&said[1], italic), (&nothing, String::new()));
        // A host with no line or no column shows nothing.
        for area in [Rect::ZERO, Rect::new(0, 0, 40, 0), Rect::new(0, 0, 0, 9)] {
            let nowhere = Place { area, ..WIDE };
            assert_eq!(drawn(&large, &rows, nowhere, (None, None)).1, None);
        }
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
                "│ [  Search ses… ] │".to_owned(),
                format!("╰{}╯", "─".repeat(18)),
            ]
        );
        assert_eq!(
            cursor,
            Some(HostCursor {
                column: 4,
                row: 1,
                style: 0
            })
        );
    }

    /// DRW-02 and CHR-08 (pure supplement, the sessions list, chrome off):
    /// the bold heading stands over the search, the rules stop a cell short
    /// of the sides, and the rows and the strip start under them.
    #[test]
    fn drw_02_with_chrome_off_the_parts_stand_under_the_heading() {
        let rows = rows(&[("Running", None, "Alpha"), ("Idle", None, "Beta")]);
        let large = Large::new((4096, true), &rows, Some(&id(1)));
        let place = Place {
            area: Rect::new(0, 0, 61, 7),
            edge: crate::drawer::Edge::Dialog { lined: false },
        };
        let (buffer, _) = drawn(&large, &rows, place, (Some(&id(1)), Some("● laptop")));
        let rule = format!(" {} ", "─".repeat(59));
        assert_eq!(
            lines(&buffer),
            [
                format!("{:61}", " sessions"),
                format!(" [ {:55} ] ", " Search sessions"),
                rule.clone(),
                format!("{:51} Running  ", " Alpha"),
                format!("{:51} Idle     ", "▶Beta"),
                rule,
                format!("{:61}", " ● laptop"),
            ]
        );
        assert_eq!(buffer[(1, 2)].fg, ratatui::style::Color::DarkGray);
        assert!(buffer[(1, 0)].modifier.contains(Modifier::BOLD));
    }
}
