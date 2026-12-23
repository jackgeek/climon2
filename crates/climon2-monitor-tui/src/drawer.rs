//! The small sessions drawer (#857;
//! docs/for-humans/behaviour/monitor/sessions-drawer.md): the list on the
//! left that shrinks the session. `Ctrl+S` opens it with the focus in it,
//! moves the focus into it, then closes it. While it has the focus its keys
//! move a highlight that never wraps and never switches, Enter switches to
//! the highlighted row and Escape gives the focus back; `+`, `-` and a drag
//! of its right border change its width, which the session takes once per
//! change. A click on a row switches to it, and the wheel scrolls the list
//! without moving the highlight. Pure.
use crate::{
    dialog,
    mouse::{Gesture, Mouse},
    router::{Key, Routed},
};
use climon2_core::config::tui::Width;
use climon2_monitor::{SessionAt, View};
use ratatui::layout::{Position, Rect};

mod draw;
mod heights;
mod keys;
mod large;
mod mouse;

pub(crate) use draw::{Look, empty};
use draw::{coloured, frame, marker};
use heights::{fitting_back, lines};
pub(crate) use keys::keyed;
use large::{Large, Said};

/// Each row's lines: its status, its title and a separator, and a named
/// session's name between its status and its title (#861).
const LINES: u16 = 3;

/// The sessions list's most cells across.
const WIDEST: u16 = 110;
/// The least width of the drawer, in cells.
const LEAST: u16 = 8;
/// The host columns the session always keeps beside the drawer.
const KEPT: u16 = 10;

/// What `Ctrl+S` did.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Stepped {
    /// The drawer opened with the focus in it.
    Opened,
    /// The open drawer took the focus.
    Focused,
    /// The drawer closed, the focus back in the session.
    Closed,
}

/// What the interface does after the drawer took input.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Asked {
    Nothing,
    /// Switch to this row; the focus is back in the session.
    Switch(SessionAt),
    /// Enter on this row in the large drawer: the library acts on its
    /// condition, acquiring a connected row even when it is selected.
    Enter(SessionAt),
    /// The focus is back in the session.
    Returned,
    /// The small width is now this many cells: save it and resize the
    /// session.
    Width(u16),
    /// Open the drawer large, with the search focused.
    Large,
    /// Open the Delete confirmation for the highlighted row.
    Delete,
}

/// Where the drawer is drawn: its area, and what sets it apart from the
/// session.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Place {
    pub(crate) area: Rect,
    pub(crate) edge: Edge,
}

/// What sets the drawer apart from the session (chrome.md, "Chrome on and
/// off", and sessions-drawer.md, "What a row shows").
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Edge {
    /// The large drawer, a [dialog](crate::dialog), with a line round it
    /// while chrome is on.
    Dialog { lined: bool },
    /// The small drawer: a bright black `─` rule along its top, under the
    /// band's heading. Beside the session frame, which is its edge, nothing
    /// else; otherwise the tint or the `│` edge as well.
    Ruled { framed: bool },
}

impl Place {
    /// Whether it is the large drawer's.
    pub(crate) fn is_large(self) -> bool {
        matches!(self.edge, Edge::Dialog { .. })
    }

    /// The rows' area: inside a dialog's line or under its heading,
    /// otherwise below the small drawer's rule and all but its right edge.
    pub(crate) fn list(self) -> Rect {
        let area = self.area;
        if let Edge::Dialog { lined } = self.edge {
            return dialog::inside(area, true, lined).across;
        }
        let ruled = area.height.min(1);
        Rect {
            y: area.y + ruled,
            width: area.width.saturating_sub(1),
            height: area.height - ruled,
            ..area
        }
    }
}

/// The sessions drawer, hidden, small or large.
pub(crate) struct SessionsDrawer {
    /// Small, or, while large, whether it came from small.
    open: bool,
    /// The small drawer has the focus, or, while large, had it before.
    focused: bool,
    /// The large drawer, while it is open over the small state it came
    /// from (#858).
    large: Option<Large>,
    /// The large width setting, and the large search's limit in bytes.
    large_width: Width,
    limit: usize,
    /// Whether the large drawer keeps a line for a hub monitor's strip.
    strip: bool,
    /// The highlighted row's identity, kept while rows reorder.
    highlight: Option<SessionAt>,
    /// The first row in view.
    top: usize,
    /// The small width: the setting's until the user changes it.
    width: Width,
    /// The width the drawer follows while its border is dragged.
    dragging: Option<u16>,
}

impl SessionsDrawer {
    /// The drawer as it was saved, `open` small or hidden, at `width`,
    /// with the focus in the session.
    pub(crate) fn new(open: bool, width: Width) -> Self {
        Self {
            open,
            focused: false,
            large: None,
            large_width: Width::Percent(80),
            limit: 4096,
            strip: false,
            highlight: None,
            top: 0,
            width,
            dragging: None,
        }
    }

    /// This drawer, opening large at the `large` width setting with a
    /// search of at most `limit` bytes.
    pub(crate) fn with_large(self, large: Width, limit: usize) -> Self {
        Self {
            large_width: large,
            limit,
            ..self
        }
    }

    /// Whether the large drawer is open.
    pub(crate) fn is_large(&self) -> bool {
        self.large.is_some()
    }

    /// Keeps a line in the large drawer for a hub monitor's status strip
    /// while `strip` says there is one (#511, #513).
    pub(crate) fn keep_strip(&mut self, strip: bool) {
        self.strip = strip;
        if let Some(large) = &mut self.large {
            large.keep_strip(strip);
        }
    }

    /// Opens the drawer large over the state it is in, the highlight on the
    /// selected session's row or the first; [`SessionsDrawer::reveal`]
    /// brings it into view once the drawer has its place. An open large
    /// drawer stays as it is.
    pub(crate) fn enlarge(&mut self, rows: &[View], selected: Option<&SessionAt>) {
        if self.large.is_none() {
            self.dragging = None;
            self.large = Some(Large::new((self.limit, self.strip), rows, selected));
        }
    }

    /// Closes the large drawer back to the state it came from, the focus
    /// in the session.
    pub(crate) fn close_large(&mut self) {
        if self.large.take().is_some() {
            self.focused = false;
        }
    }

    /// Input for the open large drawer in `place`: Enter or a click on a
    /// row switches to it, the drawer back in the state it came from and
    /// the focus in the session; Escape closes it back to that state and
    /// its focus; Delete asks for the confirmation.
    pub(crate) fn large_input(&mut self, input: &Routed, rows: &[View], place: Place) -> Asked {
        let Some(large) = &mut self.large else {
            return Asked::Nothing;
        };
        match large.input(input, rows, place) {
            Said::Nothing => Asked::Nothing,
            Said::Delete => Asked::Delete,
            Said::Switch(id) => {
                self.close_large();
                Asked::Enter(id)
            }
            Said::Closed => self.closed_large(),
        }
    }

    /// The large drawer closed back to the state it came from: back in the
    /// session, unless that is the focused small drawer.
    fn closed_large(&mut self) -> Asked {
        self.large = None;
        if self.focused {
            Asked::Nothing
        } else {
            Asked::Returned
        }
    }

    #[cfg(test)]
    pub(crate) fn is_open(&self) -> bool {
        self.open
    }

    pub(crate) fn is_focused(&self) -> bool {
        self.focused
    }

    /// The highlighted row: the large drawer's while it is open.
    pub(crate) fn highlight(&self) -> Option<&SessionAt> {
        match &self.large {
            Some(large) => large.highlight(),
            None => self.highlight.as_ref(),
        }
    }

    /// Whether the session gives the drawer its small width: while it is
    /// small, a large drawer over it included. A large drawer opened from
    /// hidden covers the full-width session (owner decision of 2026-12-12
    /// on #858).
    fn narrows(&self) -> bool {
        self.open
    }

    /// The columns the session gives the drawer on a host `cols` wide:
    /// none while it is hidden, and its width once a drag ends.
    pub(crate) fn cells(&self, cols: u16) -> u16 {
        [0, clamped(self.width, cols)][usize::from(self.narrows())]
    }

    /// The columns it is drawn across: the dragged width during a drag;
    /// while large, the sessions list's width: the large setting's, never
    /// less than the small one, opened from hidden too, and at most 110, or
    /// the whole host on one too small for a cell free on each side.
    pub(crate) fn shown(&self, cols: u16) -> u16 {
        let cells = self.cells(cols);
        if self.large.is_some() {
            let wanted = clamped(self.large_width, cols).max(cells);
            return dialog::across(cols, wanted.min(WIDEST));
        }
        self.dragging
            .filter(|_| self.narrows())
            .map_or(cells, |width| clamped(Width::Cells(width), cols))
    }

    /// The small width while the session gives it to the drawer.
    pub(crate) fn committed(&self) -> Option<Width> {
        self.narrows().then_some(self.width)
    }

    /// Whether its border is being dragged.
    pub(crate) fn is_dragging(&self) -> bool {
        self.dragging.is_some()
    }

    /// `Ctrl+S`: opens the drawer with the focus in it, moves the focus
    /// into it, or closes it. The focus arrives on the selected session's
    /// row, or the first row; [`SessionsDrawer::reveal`] brings it into
    /// view once the drawer has its place.
    pub(crate) fn step(&mut self, rows: &[View], selected: Option<&SessionAt>) -> Stepped {
        let stepped = match (self.open, self.focused) {
            (true, true) => Stepped::Closed,
            (true, false) => Stepped::Focused,
            (false, _) => Stepped::Opened,
        };
        self.open = stepped != Stepped::Closed;
        self.focused = self.open;
        self.dragging = None;
        if self.focused {
            let row = rows.iter().find(|row| Some(&row.id) == selected);
            self.highlight = row.or(rows.first()).map(|row| row.id.clone());
        }
        stepped
    }

    /// The focus goes back to the session, the drawer staying open.
    pub(crate) fn unfocus(&mut self) {
        self.focused = false;
    }

    /// The highlighted row's identity, while it is listed (and, in the
    /// large drawer, matches its search).
    pub(crate) fn highlighted(&self, rows: &[View]) -> Option<SessionAt> {
        if let Some(large) = &self.large {
            return large.highlighted(rows);
        }
        self.index(rows).map(|index| rows[index].id.clone())
    }

    /// The width is `cells` from `was`: a change, unless they are the same
    /// or there is no room for the drawer.
    fn resized(&mut self, cells: u16, was: u16) -> Asked {
        if cells == was || cells == 0 {
            return Asked::Nothing;
        }
        self.width = Width::Cells(cells);
        Asked::Width(cells)
    }

    fn index(&self, rows: &[View]) -> Option<usize> {
        let id = self.highlight.as_ref()?;
        rows.iter().position(|row| &row.id == id)
    }

    /// Scrolls the list so the highlighted row is in view.
    pub(crate) fn reveal(&mut self, rows: &[View], place: Place) {
        if let Some(large) = &mut self.large {
            return large.reveal(rows, place);
        }
        if let Some(index) = self.index(rows) {
            let visible = fitting_back(rows, index, place.list().height);
            self.top = self.top.min(index).max((index + 1).saturating_sub(visible));
        }
    }

    /// The first row in view: never so far down that rows could show and
    /// do not.
    fn first(&self, rows: &[View], place: Place) -> usize {
        self.top.min(place.last_top(rows))
    }

    /// After rows changed: a highlighted row that is gone loses the
    /// highlight until the user moves it or clicks a row.
    pub(crate) fn update(&mut self, rows: &[View]) {
        if let Some(large) = &mut self.large {
            large.update(rows);
        }
        let id = self.highlight.as_ref();
        self.highlight = id
            .filter(|id| rows.iter().any(|row| &row.id == *id))
            .cloned();
    }

    /// A confirmed Delete removed `id` (#117): a highlight on it falls back
    /// to the row now at its place, else the one before it.
    pub(crate) fn dismissed(&mut self, id: &SessionAt, before: &[View], after: &[View]) {
        if let Some(large) = &mut self.large {
            large.dismissed(id, before, after);
        }
        if self.highlight.as_ref() == Some(id) {
            let before: Vec<_> = before.iter().map(|row| &row.id).collect();
            let after: Vec<_> = after.iter().map(|row| &row.id).collect();
            self.highlight = climon2_monitor::fallback(id, &before, &after);
        }
    }
}

/// `width` on a host `cols` wide: a percentage of it rounded down, then at
/// least 8 cells and at most the host less 10; none when that leaves no
/// room.
pub(crate) fn clamped(width: Width, cols: u16) -> u16 {
    let wanted = match width {
        Width::Cells(cells) => cells,
        Width::Percent(percent) => (u32::from(cols) * u32::from(percent) / 100) as u16,
    };
    let most = cols.saturating_sub(KEPT);
    if most < LEAST {
        return 0;
    }
    wanted.clamp(LEAST, most)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::theme::Theme;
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

    /// Rows of `(status, state, machine, title)`.
    fn rows(rows: &[(&str, SessionState, Option<&str>, &str)]) -> Vec<View> {
        rows.iter()
            .enumerate()
            .map(|(index, (status, state, machine, label))| View {
                id: id(index),
                status: (*status).to_owned(),
                state: *state,
                machine: machine.map(str::to_owned),
                label: (*label).to_owned(),
                since: SystemTime::UNIX_EPOCH,
                annotations: Default::default(),
            })
            .collect()
    }

    /// `count` running rows titled a, b, c and so on.
    pub(crate) fn letters(count: u8) -> Vec<View> {
        let titles: Vec<String> = (b'a'..b'a' + count)
            .map(|letter| char::from(letter).to_string())
            .collect();
        let shown: Vec<_> = titles
            .iter()
            .map(|title| ("Running", SessionState::Running, None, title.as_str()))
            .collect();
        rows(&shown)
    }

    /// A bordered drawer 20 wide showing two rows (8 lines inside).
    pub(super) const PLACE: Place = Place {
        area: Rect::new(0, 1, 20, 8),
        edge: crate::drawer::Edge::Dialog { lined: true },
    };

    pub(super) fn key(drawer: &mut SessionsDrawer, key: Key, rows: &[View]) -> Asked {
        drawer.key(&key, rows, PLACE, 120)
    }

    pub(super) fn bytes(bytes: &[u8]) -> Key {
        Key::Bytes(bytes.to_vec())
    }

    pub(super) fn highlighted(drawer: &SessionsDrawer) -> Option<SessionAt> {
        drawer.highlight().cloned()
    }

    /// DRW-01 (pure supplement; owner decision of 2026-12-12 on #858): the
    /// large drawer takes no columns from the session, so opened from
    /// hidden it leaves the session its full width and opened from small
    /// it keeps the small width's; it is drawn at its own width either way,
    /// never less than the small one.
    #[test]
    fn the_large_drawer_never_takes_the_session_s_columns() {
        let rows = letters(1);
        let mut drawer = SessionsDrawer::new(false, Width::Cells(20));
        drawer.enlarge(&rows, None);
        assert_eq!((drawer.cells(120), drawer.shown(120)), (0, 96));
        assert_eq!(drawer.committed(), None);
        drawer.close_large();
        let mut small = SessionsDrawer::new(true, Width::Cells(100));
        small.enlarge(&rows, None);
        assert_eq!((small.cells(120), small.shown(120)), (100, 100));
        assert_eq!(small.committed(), Some(Width::Cells(100)));
    }

    /// DRW-02 (pure supplement, #511): a new drawer opened large lists rows
    /// down to its last line, keeping none for a hub monitor's strip until
    /// told there is one.
    #[test]
    fn a_new_drawer_keeps_no_line_for_a_strip_until_told() {
        let rows = letters(7);
        let place = Place {
            area: Rect::new(0, 0, 20, 7),
            edge: Edge::Dialog { lined: true },
        };
        let mut drawer = SessionsDrawer::new(false, Width::Percent(20));
        drawer.enlarge(&rows, None);
        let listed = lines(&drawn(&drawer, &rows, place, (None, None)));
        assert!(listed[5].contains(" c"), "{listed:?}");
        drawer.keep_strip(true);
        let kept = lines(&drawn(&drawer, &rows, place, (None, None)));
        assert_eq!(kept[5], format!("│{:18}│", ""), "{kept:?}");
    }

    /// DRW-02, DRW-03 and DRW-08 (pure supplement, #858): the large
    /// drawer's input asks nothing while it is closed; open, a move asks
    /// nothing, Delete asks for the confirmation, Enter closes it and asks
    /// to enter the highlighted row, and Escape closes it back to the
    /// session, or to the small drawer's focus when it came from there.
    #[test]
    fn the_large_drawer_asks_for_delete_enter_and_its_return() {
        let rows = letters(3);
        let large = |bytes: &[u8]| Routed::Key(Key::Bytes(bytes.to_vec()));
        let mut drawer = SessionsDrawer::new(false, Width::Percent(20));
        let input =
            |drawer: &mut SessionsDrawer, input: &Routed| drawer.large_input(input, &rows, PLACE);
        assert_eq!(input(&mut drawer, &large(b"\r")), Asked::Nothing);
        drawer.enlarge(&rows, Some(&id(1)));
        assert_eq!(
            input(&mut drawer, &Routed::Key(Key::Cursor(b'B'))),
            Asked::Nothing
        );
        assert_eq!(input(&mut drawer, &large(b"\x1b[3~")), Asked::Delete);
        assert_eq!(input(&mut drawer, &large(b"\r")), Asked::Enter(id(2)));
        assert!(!drawer.is_large());
        drawer.enlarge(&rows, Some(&id(1)));
        assert_eq!(
            input(&mut drawer, &Routed::Key(Key::Escape)),
            Asked::Returned
        );
        assert!(!drawer.is_large());
        assert_eq!(drawer.step(&rows, Some(&id(1))), Stepped::Opened);
        drawer.enlarge(&rows, Some(&id(1)));
        assert_eq!(
            input(&mut drawer, &Routed::Key(Key::Escape)),
            Asked::Nothing
        );
        assert!(drawer.is_focused());
    }

    /// DRW-01 (pure supplement): `Ctrl+S` opens the hidden drawer with the
    /// focus in it, on the selected session's row or the first, moves the
    /// focus into an open drawer, and closes a focused one; Escape and
    /// Enter give the focus back and leave it open.
    #[test]
    fn ctrl_s_opens_focuses_then_closes_the_drawer() {
        let rows = letters(3);
        let mut drawer = SessionsDrawer::new(false, Width::Percent(20));
        assert_eq!((drawer.is_open(), drawer.is_focused()), (false, false));
        assert_eq!(drawer.step(&rows, Some(&id(1))), Stepped::Opened);
        assert_eq!((drawer.is_open(), drawer.is_focused()), (true, true));
        assert_eq!(highlighted(&drawer), Some(id(1)));
        assert_eq!(key(&mut drawer, Key::Escape, &rows), Asked::Returned);
        assert_eq!((drawer.is_open(), drawer.is_focused()), (true, false));
        assert_eq!(drawer.step(&rows, None), Stepped::Focused);
        assert_eq!(highlighted(&drawer), Some(id(0)), "the first row");
        assert_eq!(key(&mut drawer, bytes(b"\r"), &rows), Asked::Switch(id(0)));
        assert!(drawer.is_open() && !drawer.is_focused());
        drawer.step(&rows, None);
        assert_eq!(drawer.step(&rows, None), Stepped::Closed);
        assert_eq!((drawer.is_open(), drawer.is_focused()), (false, false));
        let saved = SessionsDrawer::new(true, Width::Percent(20));
        assert_eq!((saved.is_open(), saved.is_focused()), (true, false));
    }

    pub(super) fn report(code: u16, column: u16, row: u16, released: bool) -> Mouse {
        Mouse {
            code,
            column: column + 1,
            row: row + 1,
            released,
        }
    }

    pub(super) fn click(column: u16, row: u16) -> Mouse {
        report(0, column, row, false)
    }

    /// The text of `buffer`'s lines, a wide character once.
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

    pub(super) fn drawn(
        drawer: &SessionsDrawer,
        rows: &[View],
        place: Place,
        look: (Option<Color>, Option<&SessionAt>),
    ) -> Buffer {
        let mut buffer = Buffer::empty(place.area);
        let (tint, selected) = look;
        let look = Look {
            rows,
            theme: Theme::new(None),
            tint,
            line: ratatui::style::Color::DarkGray,
            selected,
            strip: None,
        };
        drawer.render(&look, place, &mut buffer);
        buffer
    }

    use ratatui::style::Color;

    /// DRW-02 (pure supplement, small layout): each row is its status
    /// line, title and a bright black separator; a remote session's
    /// machine sits on the right one space from the border, a local one's
    /// nowhere; the machine is cut first, then the label, with `…`;
    /// every label takes its width and a space each side; the border
    /// is rounded and bright black with ` sessions ` in its top.
    #[test]
    fn drw_02_small_rows_are_status_title_and_separator() {
        let rows = rows(&[
            (
                "Running",
                SessionState::Running,
                Some("laptop"),
                "vim notes",
            ),
            (
                "Failed (exit 2)",
                SessionState::FailedExit,
                Some("local"),
                "make test",
            ),
            (
                "Awaiting resources",
                SessionState::AwaitingResources,
                Some("build-server"),
                "a very long title",
            ),
            ("Idle", SessionState::Idle, None, "a title too long to fit"),
            ("Idle", SessionState::Idle, None, "日本語のタイトル"),
        ]);
        let drawer = SessionsDrawer::new(true, Width::Cells(20));
        let place = Place {
            area: Rect::new(0, 0, 20, 17),
            edge: crate::drawer::Edge::Dialog { lined: true },
        };
        let buffer = drawn(&drawer, &rows, place, (None, None));
        assert_eq!(
            lines(&buffer),
            [
                "╭─ sessions ───────╮",
                "│  Running  laptop │",
                "│ vim notes        │",
                "│ ─────────────────│",
                "│  Failed (exit 2) │",
                "│ make test        │",
                "│ ─────────────────│",
                "│  Awaiting resou… │",
                "│ a very long title│",
                "│ ─────────────────│",
                "│  Idle            │",
                "│ a title too long…│",
                "│ ─────────────────│",
                "│  Idle            │",
                "│ 日本語のタイトル │",
                "│ ─────────────────│",
                "╰──────────────────╯",
            ]
        );
        assert_eq!(buffer[(0, 0)].fg, Color::DarkGray);
        assert_eq!(buffer[(3, 3)].fg, Color::DarkGray, "separator");
        let label = &buffer[(2, 1)];
        assert_eq!(
            (label.fg, label.modifier),
            (Color::Green, Modifier::empty())
        );
        assert_eq!(buffer[(11, 1)].fg, Color::Reset, "the machine");
        let narrow = Place {
            area: Rect::new(0, 0, 20, 5),
            edge: crate::drawer::Edge::Dialog { lined: true },
        };
        let mut short = rows[..1].to_vec();
        short[0].machine = Some("a-long-machine".to_owned());
        let buffer = drawn(&drawer, &short, narrow, (None, None));
        assert_eq!(lines(&buffer)[1], "│  Running  a-lon… │");
        // One cell of room left for the machine shows its `…`.
        let one = Place {
            area: Rect::new(0, 0, 15, 5),
            ..narrow
        };
        let buffer = drawn(&drawer, &short, one, (None, None));
        assert_eq!(lines(&buffer)[1], "│  Running  … │");
    }

    /// CHR-02, CHR-03 and CHR-08 (pure supplement; chrome.md, "The band"):
    /// the small drawer's rows start under a bright black `─` rule along
    /// its top, under the band's heading; beside the session frame that is
    /// all that sets it apart, with no edge and no tint, and otherwise it
    /// keeps its tint, or its `│` edge without one.
    #[test]
    fn chr_02_the_small_drawer_starts_under_a_rule() {
        let rows = letters(1);
        let drawer = SessionsDrawer::new(true, Width::Cells(12));
        let place = |framed| Place {
            area: Rect::new(0, 1, 12, 5),
            edge: crate::drawer::Edge::Ruled { framed },
        };
        assert_eq!(place(true).list(), Rect::new(0, 2, 11, 4));
        let framed = drawn(&drawer, &rows, place(true), (None, None));
        assert_eq!(
            lines(&framed),
            [
                "────────────",
                "  Running   ",
                " a          ",
                " ────────── ",
                "            ",
            ]
        );
        assert_eq!(framed[(0, 1)].fg, Color::DarkGray, "the rule");
        let edged = drawn(&drawer, &rows, place(false), (None, None));
        assert_eq!(lines(&edged)[0], "────────────");
        assert_eq!(lines(&edged)[1], "  Running  │");
        let tint = Color::Rgb(20, 20, 20);
        let tinted = drawn(&drawer, &rows, place(false), (Some(tint), None));
        assert_eq!((tinted[(0, 1)].bg, tinted[(11, 5)].bg), (tint, tint));
        assert_eq!(framed[(11, 5)].bg, Color::Reset);
        let empty = Place {
            area: Rect::new(0, 1, 12, 0),
            edge: crate::drawer::Edge::Ruled { framed: true },
        };
        assert_eq!(empty.list(), Rect::new(0, 1, 11, 0));
    }

    /// DRW-02 (pure supplement): the highlighted row is reversed on all its
    /// lines but for its status label, which keeps its state's style; the
    /// selected session's lines carry a magenta `▌` and its title is bold;
    /// with chrome off the drawer is tinted, or has a bright black edge
    /// without a tint.
    #[test]
    fn drw_02_the_highlight_and_the_selected_marker_are_styled() {
        let rows = letters(2);
        let mut drawer = SessionsDrawer::new(false, Width::Cells(12));
        drawer.step(&rows, Some(&id(1)));
        let place = Place {
            area: Rect::new(0, 0, 12, 7),
            edge: crate::drawer::Edge::Ruled { framed: false },
        };
        let buffer = drawn(&drawer, &rows, place, (None, Some(&id(1))));
        assert_eq!(
            lines(&buffer),
            [
                "────────────",
                "  Running  │",
                " a         │",
                " ──────────│",
                "▌ Running  │",
                "▌b         │",
                "▌──────────│",
            ]
        );
        let reversed = |x: u16, y: u16| buffer[(x, y)].modifier.contains(Modifier::REVERSED);
        for y in 4..7 {
            assert!(reversed(10, y), "highlighted line {y}");
            assert!(!reversed(0, y), "the marker");
            assert_eq!(buffer[(0, y)].fg, Color::Magenta);
            assert!(!reversed(10, y - 3), "not highlighted");
        }
        assert_eq!(buffer[(11, 1)].fg, Color::DarkGray, "the edge");
        let label = theme_status(SessionState::Running);
        assert_eq!(buffer[(2, 4)].modifier, label.add_modifier, "label alone");
        assert!(
            buffer[(1, 5)].modifier.contains(Modifier::BOLD),
            "selected title"
        );
        assert!(!buffer[(1, 2)].modifier.contains(Modifier::BOLD));
        let tinted = drawn(&drawer, &rows, place, (Some(Color::Rgb(1, 2, 3)), None));
        assert_eq!(tinted[(11, 1)].bg, Color::Rgb(1, 2, 3));
        assert_eq!(tinted[(11, 1)].symbol(), " ");
        let hidden = SessionsDrawer::new(false, Width::Cells(12));
        let blank = drawn(&hidden, &rows, place, (None, None));
        assert_eq!(blank, Buffer::empty(place.area));
    }

    fn theme_status(state: SessionState) -> ratatui::style::Style {
        Theme::new(None).status(state)
    }

    /// DRW-02 (pure supplement): a row the list has no room for whole is
    /// drawn as far as the list goes, and no further.
    #[test]
    fn drw_02_the_last_row_is_cut_where_the_list_ends() {
        let rows = letters(2);
        let mut drawer = SessionsDrawer::new(false, Width::Cells(12));
        drawer.step(&rows, None);
        let place = Place {
            area: Rect::new(0, 0, 12, 5),
            edge: crate::drawer::Edge::Ruled { framed: false },
        };
        assert_eq!(
            lines(&drawn(&drawer, &rows, place, (None, None))),
            [
                "────────────",
                "  Running  │",
                " a         │",
                " ──────────│",
                "  Running  │",
            ]
        );
    }

    /// DRW-09 (pure supplement): any new width is a change to save, but not
    /// the width it has nor that of a host with no room for the drawer.
    #[test]
    fn only_a_new_width_with_room_is_a_change() {
        let mut drawer = SessionsDrawer::new(true, Width::Cells(20));
        assert_eq!(drawer.resized(20, 20), Asked::Nothing);
        assert_eq!(drawer.resized(0, 20), Asked::Nothing);
        assert_eq!(drawer.committed(), Some(Width::Cells(20)));
        assert_eq!(drawer.resized(1, 20), Asked::Width(1));
        assert_eq!(drawer.committed(), Some(Width::Cells(1)));
    }

    /// DRW-02 and DSC-05 (pure supplement): the list scrolls to keep the
    /// highlight in view, and a confirmed Delete of the highlighted row
    /// moves the highlight to the row now at its place.
    #[test]
    fn the_list_follows_the_highlight_and_a_delete_moves_it() {
        let rows = letters(4);
        let mut drawer = SessionsDrawer::new(false, Width::Cells(20));
        drawer.step(&rows, Some(&id(3)));
        drawer.reveal(&rows, PLACE);
        let shown = lines(&drawn(&drawer, &rows, PLACE, (None, None)));
        assert_eq!(shown[2].trim_matches(['│', ' ']), "c");
        assert_eq!(shown[5].trim_matches(['│', ' ']), "d");
        drawer.dismissed(&id(3), &rows, &rows[..3]);
        assert_eq!(highlighted(&drawer), Some(id(2)));
        drawer.dismissed(&id(0), &rows, &rows[1..]);
        assert_eq!(highlighted(&drawer), Some(id(2)), "another row went");
        assert!(keyed(&Routed::Focus(true)).is_none());
        assert_eq!(keyed(&Routed::Key(Key::Escape)), Some(&Key::Escape));
    }
}
