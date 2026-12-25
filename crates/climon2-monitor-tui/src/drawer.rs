//! The small sessions drawer (#857;
//! docs/for-humans/behaviour/monitor/sessions-drawer.md): the list on the
//! left that shrinks the session. `Ctrl+S` opens it with the focus in it,
//! moves the focus into it, then collapses it. While it has the focus its keys
//! move a highlight that never wraps and never switches, Enter switches to
//! the highlighted row and Escape gives the focus back; `+`, `-` and a drag
//! of its right border change its width, which the session takes once per
//! change. A click on a row switches to it, and the wheel scrolls the list
//! without moving the highlight. Collapsed (#1478), it shows each session
//! as one block with its status letter, and does all of that but change its
//! width; a narrow host shows it so too (#1480), and a short one gives each
//! row one line (#1481). Pure.
use crate::{
    dialog,
    mouse::{Gesture, Mouse},
    router::{Key, Routed},
};
use climon2_core::{config::tui::Width, protocol::TerminalSize};
use climon2_monitor::{SessionAt, View};
use ratatui::layout::Rect;

mod beside;
mod blocks;
mod draw;
mod keys;
mod large;
mod mouse;
mod out_of_sight;
mod rows;

pub(crate) use beside::{Beside, Shape};
use beside::{Small, chosen};
pub(crate) use draw::Look;
use draw::{coloured, frame};
pub(crate) use keys::keyed;
use large::{Large, Said};

/// The sessions list's most cells across.
const WIDEST: u16 = 110;
/// The least width of the drawer, in cells.
const LEAST: u16 = 8;
/// The host columns the session always keeps beside the drawer.
const KEPT: u16 = 10;

/// What the focus commands changed as the small drawer took the focus.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct Entered {
    /// It was closed.
    pub(crate) opened: bool,
    /// It was collapsed, and is no more.
    pub(crate) restored: bool,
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
    /// Give the keys to the next stop, or, if not forward, the one before.
    Walk(bool),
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
    /// The small drawer, or the collapsed one, as its `shape` says: a bright
    /// black `─` rule along its top, under the band's heading. Beside the
    /// session frame, which is its edge, nothing else; otherwise the tint or
    /// the `│` edge as well.
    Ruled { framed: bool, shape: Shape },
}

impl Place {
    /// Whether it is the large drawer's.
    pub(crate) fn is_large(self) -> bool {
        matches!(self.edge, Edge::Dialog { .. })
    }

    /// How the drawer beside the session shows its rows here.
    pub(crate) fn shape(self) -> Shape {
        match self.edge {
            Edge::Dialog { .. } => Shape::Lines,
            Edge::Ruled { shape, .. } => shape,
        }
    }

    /// The rows' area: inside a dialog's line or under its heading,
    /// otherwise below the small drawer's rule: up to the session frame, or
    /// all but the drawer's right edge without one. The collapsed drawer's
    /// marks take its edge's column too.
    pub(crate) fn list(self) -> Rect {
        let area = self.area;
        let whole = match self.edge {
            Edge::Dialog { lined } => return dialog::inside(area, true, lined).across,
            Edge::Ruled { framed, shape } => framed || shape == Shape::Blocks,
        };
        let ruled = area.height.min(1);
        Rect {
            y: area.y + ruled,
            width: area.width.saturating_sub(u16::from(!whole)),
            height: area.height - ruled,
            ..area
        }
    }
}

/// The sessions drawer, hidden, small or large.
pub(crate) struct SessionsDrawer {
    /// Small or collapsed, or, while large, whether it came from there.
    open: bool,
    /// Whether the user collapsed it, kept while it is hidden or large and
    /// whatever the host's width. What is drawn is [`Beside::shape`]'s.
    collapsed: bool,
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
    /// The row last kept in sight, its index and the room it had, so that
    /// only a change of them scrolls the list back to it.
    followed: Option<(SessionAt, usize, usize)>,
    /// The small width: the setting's until the user changes it.
    small: Small,
    /// The width the drawer follows while its border is dragged.
    dragging: Option<u16>,
}

impl SessionsDrawer {
    /// The drawer as it was saved, `open` small or hidden, at `width`,
    /// with the focus in the session.
    pub(crate) fn new(open: bool, width: Width) -> Self {
        Self {
            open,
            collapsed: false,
            focused: false,
            large: None,
            large_width: Width::Percent(80),
            limit: 4096,
            strip: false,
            highlight: None,
            top: 0,
            followed: None,
            small: Small {
                width,
                least: LEAST,
            },
            dragging: None,
        }
    }

    /// This drawer, a percentage of the host giving its small width at
    /// `least` cells: `small.min_width`.
    pub(crate) fn at_least(mut self, least: u16) -> Self {
        self.small.least = least;
        self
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

    /// This drawer as it was saved, `collapsed` or not.
    pub(crate) fn folded(self, collapsed: bool) -> Self {
        Self { collapsed, ..self }
    }

    /// Collapses the drawer, or restores it to its width, open or not, the
    /// focus and the highlight where they are. Says whether it is collapsed
    /// now.
    pub(crate) fn fold(&mut self) -> bool {
        self.collapsed = !self.collapsed;
        self.dragging = None;
        self.collapsed
    }

    /// Toggle collapsed sessions drawer (#1479), with the drawers not all
    /// hidden: small and collapsed swap, by the user's choice whatever the
    /// host's width shows; a closed drawer opens collapsed, without the
    /// focus; and a large one closes to collapsed, the focus moving into
    /// it. Says whether the drawer was closed, or large over closed.
    pub(crate) fn toggle(&mut self, rows: &[View], selected: Option<&SessionAt>) -> bool {
        let opened = !self.open;
        let listed = self.large.take().is_some();
        self.collapsed = opened || listed || !self.collapsed;
        self.dragging = None;
        self.open = true;
        if listed {
            self.arrive(rows, selected);
        }
        opened
    }

    /// The drawer beside the session as the user left it, open or not.
    fn beside(&self) -> Beside {
        Beside {
            small: self.small,
            collapsed: self.collapsed,
        }
    }

    /// Whether the user collapsed it, so that `≫` restores it.
    pub(crate) fn is_folded(&self) -> bool {
        self.collapsed
    }

    /// How it shows its rows beside the session on a host of `size`, open
    /// or not.
    pub(crate) fn shape(&self, size: TerminalSize) -> Shape {
        self.beside().shape(size)
    }

    /// How it is drawn `width` columns wide beside the session, as it
    /// slides or rests, on a host of `size`.
    pub(crate) fn drawn_shape(&self, size: TerminalSize, width: u16) -> Shape {
        self.beside().drawn(size, width)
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
    pub(crate) fn top(&self) -> usize {
        self.top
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
        [0, self.beside().cells(cols)][usize::from(self.narrows())]
    }

    /// The columns it is drawn across: the dragged width during a drag,
    /// unless the host narrowed so far meanwhile that it shows collapsed;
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
            .filter(|_| self.narrows() && !self.beside().collapses(cols))
            .map_or(cells, |width| chosen(width, cols))
    }

    /// The drawer the session gives columns to, while it does.
    pub(crate) fn committed(&self) -> Option<Beside> {
        self.narrows().then(|| self.beside())
    }

    /// Whether its border is being dragged.
    pub(crate) fn is_dragging(&self) -> bool {
        self.dragging.is_some()
    }

    /// `Ctrl+S` with the focus in the drawer at its width: collapses it, the
    /// focus back in the session. Says whether it did, which it does not
    /// from the session or from a collapsed drawer: there `Ctrl+S` does as
    /// [`SessionsDrawer::focus_small`].
    pub(crate) fn shrink(&mut self) -> bool {
        let shrinks = self.focused && !self.collapsed;
        if shrinks {
            self.fold();
            self.focused = false;
        }
        shrinks
    }

    /// `Ctrl+S` and the focus commands (#1499) from the session: the focus
    /// moves into the small drawer, a closed one opening and a collapsed one
    /// restored to its width. It arrives on the selected session's row, or
    /// the first row; [`SessionsDrawer::reveal`] brings it into view once
    /// the drawer has its place.
    pub(crate) fn focus_small(&mut self, rows: &[View], selected: Option<&SessionAt>) -> Entered {
        let entered = Entered {
            opened: !self.open,
            restored: self.collapsed,
        };
        self.collapsed = false;
        self.arrive(rows, selected);
        entered
    }

    /// The open drawer has the focus, on the row `id`, or the first; a drag
    /// of its border ends.
    pub(crate) fn arrive(&mut self, rows: &[View], id: Option<&SessionAt>) {
        self.dragging = None;
        self.open = true;
        self.focused = true;
        let row = rows.iter().find(|row| Some(&row.id) == id);
        self.highlight = row.or(rows.first()).map(|row| row.id.clone());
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
        self.small.width = Width::Cells(cells);
        Asked::Width(cells)
    }

    fn index(&self, rows: &[View]) -> Option<usize> {
        let id = self.highlight.as_ref()?;
        rows.iter().position(|row| &row.id == id)
    }

    /// The row the small drawer keeps in sight: the highlighted one, which
    /// there is only while the drawer has the focus, or else the `selected`
    /// one.
    fn target(&self, rows: &[View], selected: Option<&SessionAt>) -> Option<usize> {
        let highlighted = self.index(rows).filter(|_| self.focused);
        highlighted.or_else(|| rows.iter().position(|row| Some(&row.id) == selected))
    }

    /// Scrolls the list so the highlighted row, or else the `selected` one,
    /// is in view.
    pub(crate) fn reveal(&mut self, rows: &[View], selected: Option<&SessionAt>, place: Place) {
        if let Some(large) = &mut self.large {
            return large.reveal(rows, place);
        }
        if let Some(index) = self.target(rows, selected) {
            self.scroll_to(index, rows.len(), place);
        }
    }

    /// As [`SessionsDrawer::reveal`] for the small drawer in `place`, but
    /// only once that row is another one, or has moved in the list, or has
    /// other room: the wheel may scroll it out of sight meanwhile.
    pub(crate) fn follow(&mut self, rows: &[View], selected: Option<&SessionAt>, place: Place) {
        if place.is_large() {
            return;
        }
        let target = self.target(rows, selected);
        let target = target.map(|at| (rows[at].id.clone(), at, room(at, rows.len(), place)));
        if target != self.followed {
            self.reveal(rows, selected, place);
            self.followed = target;
        }
    }

    /// Scrolls the list so row `index` of `count` is in view, clear of a
    /// `▼`.
    fn scroll_to(&mut self, index: usize, count: usize, place: Place) {
        let least = (index + 1).saturating_sub(room(index, count, place));
        self.top = self.top.min(index).max(least);
    }

    /// The first row in view: never so far down that rows could show and
    /// do not.
    fn first(&self, rows: &[View], place: Place) -> usize {
        self.top.min(place.last_top(rows.len()))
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

/// How many rows the list in `place` shows with row `index` of `count` as
/// its last whole one: a `▼` is under it, unless it is the last of them all.
fn room(index: usize, count: usize, place: Place) -> usize {
    let last = index + 1 == count;
    [place.page(), place.visible()][usize::from(last)]
}

/// The cells `width` asks for on a host `cols` wide: a percentage of it is
/// rounded down.
fn wanted(width: Width, cols: u16) -> u16 {
    match width {
        Width::Cells(cells) => cells,
        Width::Percent(percent) => (u32::from(cols) * u32::from(percent) / 100) as u16,
    }
}

/// `width` on a host `cols` wide, within a drawer's limits.
fn clamped(width: Width, cols: u16) -> u16 {
    limited(wanted(width, cols), cols)
}

/// `cells` on a host `cols` wide: at least 8 and at most the host less 10;
/// none when that leaves no room.
fn limited(cells: u16, cols: u16) -> u16 {
    let most = cols.saturating_sub(KEPT);
    if most < LEAST {
        return 0;
    }
    cells.clamp(LEAST, most)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::theme::Theme;
    use climon2_monitor::{
        SessionState,
        annotations::{Color as Colour, Name},
    };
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

    /// A host `cols` wide with just enough rows for three-line rows.
    pub(super) fn host(cols: u16) -> TerminalSize {
        TerminalSize { cols, rows: 14 }
    }

    /// A drawer `width` wide beside the session frame, whose list of rows
    /// shown as `shape` has `list` lines.
    pub(super) fn listing(shape: Shape, width: u16, list: u16) -> Place {
        Place {
            area: Rect::new(0, 1, width, 1 + list),
            edge: Edge::Ruled {
                framed: true,
                shape,
            },
        }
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

    /// A small drawer 20 wide beside the session frame, showing two rows.
    pub(super) const PLACE: Place = Place {
        area: Rect::new(0, 1, 20, 9),
        edge: Edge::Ruled {
            framed: true,
            shape: Shape::Lines,
        },
    };

    /// A large drawer with its line round it.
    const LARGE: Place = Place {
        area: Rect::new(0, 1, 20, 8),
        edge: Edge::Dialog { lined: true },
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
        let mut small =
            SessionsDrawer::new(true, Width::Cells(60)).with_large(Width::Cells(20), 64);
        small.enlarge(&rows, None);
        assert_eq!((small.cells(120), small.shown(120)), (60, 60));
        assert_eq!(
            small.committed(),
            SessionsDrawer::new(true, Width::Cells(60)).committed()
        );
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
            |drawer: &mut SessionsDrawer, input: &Routed| drawer.large_input(input, &rows, LARGE);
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
        drawer.arrive(&rows, Some(&id(1)));
        drawer.enlarge(&rows, Some(&id(1)));
        assert_eq!(
            input(&mut drawer, &Routed::Key(Key::Escape)),
            Asked::Nothing
        );
        assert!(drawer.is_focused());
    }

    /// DRW-01 (pure supplement): the hidden drawer opens with the focus in
    /// it, on the selected session's row or the first; Escape and Enter give
    /// the focus back and leave it open. `Ctrl+S` collapses the drawer only
    /// at its width with the focus in it, which goes back to the session.
    #[test]
    fn drw_01_the_drawer_opens_focused_and_ctrl_s_in_it_collapses_it() {
        let rows = letters(3);
        let mut drawer = SessionsDrawer::new(false, Width::Percent(20));
        let state = |drawer: &SessionsDrawer| {
            let shape = (drawer.is_open(), drawer.is_folded());
            (shape, drawer.is_focused())
        };
        assert!(!drawer.shrink(), "closed");
        assert_eq!(state(&drawer), ((false, false), false));
        drawer.focus_small(&rows, Some(&id(1)));
        assert_eq!(state(&drawer), ((true, false), true));
        assert_eq!(highlighted(&drawer), Some(id(1)));
        assert_eq!(key(&mut drawer, Key::Escape, &rows), Asked::Returned);
        assert_eq!(state(&drawer), ((true, false), false));
        assert!(!drawer.shrink(), "the session has the focus");
        assert_eq!(state(&drawer), ((true, false), false));
        drawer.focus_small(&rows, None);
        assert_eq!(highlighted(&drawer), Some(id(0)), "the first row");
        assert_eq!(key(&mut drawer, bytes(b"\r"), &rows), Asked::Switch(id(0)));
        assert_eq!(state(&drawer), ((true, false), false));
        drawer.focus_small(&rows, None);
        assert!(drawer.shrink());
        assert_eq!(state(&drawer), ((true, true), false));
        drawer.arrive(&rows, None);
        assert!(!drawer.shrink(), "collapsed, with the focus in it");
        assert_eq!(state(&drawer), ((true, true), true));
        drawer.focus_small(&rows, None);
        assert_eq!(state(&drawer), ((true, false), true));
        let saved = SessionsDrawer::new(true, Width::Percent(20));
        assert_eq!(state(&saved), ((true, false), false));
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
            track: ratatui::style::Color::DarkGray,
            selected,
            keys: true,
            strip: None,
            unsupported: false,
        };
        drawer.render(&look, place, &mut buffer);
        buffer
    }

    use ratatui::style::Color;

    /// `rows`, each named and coloured as the entry of `given` at its place
    /// says.
    fn named(mut rows: Vec<View>, given: &[(&str, Option<Colour>)]) -> Vec<View> {
        for (row, (name, colour)) in rows.iter_mut().zip(given) {
            row.annotations.name = Name::new((*name).to_owned());
            row.annotations.color = *colour;
        }
        rows
    }

    /// A small drawer `width` wide beside the session frame, tall enough
    /// for `rows` rows.
    fn tall(width: u16, rows: u16) -> Place {
        Place {
            area: Rect::new(0, 0, width, 1 + 4 * rows),
            edge: Edge::Ruled {
                framed: true,
                shape: Shape::Lines,
            },
        }
    }

    /// DRW-02 and monitor-link SEL-04's small rows (pure supplement,
    /// #1476): each row is three lines, whatever it holds: the name, or an
    /// unnamed session's title, and the status; a blank line; a named
    /// session's title and a remote session's machine in bright black;
    /// then a bright black rule. The name is bold in its colour, an
    /// unnamed session's title bold in the default colour, and the third
    /// line's title plain. The machine is cut first, then the title.
    #[test]
    fn drw_02_small_rows_are_three_lines_and_a_rule() {
        use SessionState::{AwaitingResources, FailedExit, Idle, Running};
        let rows = named(
            rows(&[
                ("Running", Running, Some("laptop"), "npm run dev"),
                ("Running", Running, None, "cargo test --workspace"),
                ("Failed (exit 2)", FailedExit, Some("local"), "make test"),
                ("Idle", Idle, Some("build-server"), "cargo build --all"),
                (
                    "Awaiting resources",
                    AwaitingResources,
                    Some("build-server"),
                    "a title much too long to fit",
                ),
                ("Idle", Idle, Some("a-machine-with-a-long-name"), "make all"),
            ]),
            &[
                ("web", Some(Colour::Cyan)),
                ("", None),
                ("日本語", None),
                ("deploy", None),
                ("a long name", None),
                ("", Some(Colour::Red)),
            ],
        );
        let drawer = SessionsDrawer::new(true, Width::Cells(30));
        let buffer = drawn(&drawer, &rows, tall(30, 6), (None, None));
        assert_eq!(
            lines(&buffer),
            [
                "─".repeat(30).as_str(),
                " web                 Running  ",
                "                              ",
                " npm run dev           laptop ",
                "─".repeat(30).as_str(),
                " cargo test --work…  Running  ",
                "                              ",
                "                              ",
                "─".repeat(30).as_str(),
                " 日本語      Failed (exit 2)  ",
                "                              ",
                " make test                    ",
                "─".repeat(30).as_str(),
                " deploy                 Idle  ",
                "                              ",
                " cargo build --all build-ser… ",
                "─".repeat(30).as_str(),
                " a long…  Awaiting resources  ",
                "                              ",
                " a title much too long … bui… ",
                "─".repeat(30).as_str(),
                " make all               Idle  ",
                "                              ",
                "   a-machine-with-a-long-name ",
                "─".repeat(30).as_str(),
            ]
        );
        let cell = |x: u16, y: u16| {
            let cell = &buffer[(x, y)];
            (cell.fg, cell.modifier)
        };
        let (bold, plain) = (Modifier::BOLD, Modifier::empty());
        assert_eq!(cell(1, 1), (Color::Cyan, bold), "the name");
        assert_eq!(cell(1, 3), (Color::Reset, plain), "the title");
        assert_eq!(cell(23, 3), (Color::DarkGray, plain), "the machine");
        assert_eq!(cell(1, 5), (Color::Reset, bold), "an unnamed session");
        assert_eq!(
            cell(1, 21),
            (Color::Reset, bold),
            "its colour is its name's"
        );
        assert_eq!(cell(22, 1), (Color::Green, plain), "the status");
        assert_eq!(cell(0, 4), (Color::DarkGray, plain), "a rule");
        // STA-10 (#1474): the machine is plain bright black text, never a
        // chip, and on a row highlighted by reversing it the whole of the
        // row's text has the row's own style.
        let machine = |buffer: &Buffer| {
            let cells = (23..29).map(|x| &buffer[(x, 3)]);
            let cells = cells.map(|cell| (cell.fg, cell.modifier.contains(Modifier::REVERSED)));
            cells.collect::<Vec<_>>()
        };
        assert_eq!(machine(&buffer), [(Color::DarkGray, false); 6]);
        let mut highlighting = SessionsDrawer::new(true, Width::Cells(30));
        highlighting.arrive(&rows, Some(&rows[0].id));
        let highlighted = drawn(&highlighting, &rows, tall(30, 6), (None, None));
        assert_eq!(machine(&highlighted), [(Color::Reset, true); 6]);
    }

    /// DRW-02 (pure supplement, #1476): on a drawer with too little room the
    /// status label stays whole and the name gives way; a label too wide
    /// for the drawer is cut itself, inside its own padding.
    #[test]
    fn drw_02_a_narrow_row_keeps_its_status() {
        let rows = rows(&[("Awaiting resources", SessionState::Running, None, "vim")]);
        let first = |width| {
            let drawer = SessionsDrawer::new(true, Width::Cells(width));
            let buffer = drawn(&drawer, &rows, tall(width, 1), (None, None));
            lines(&buffer).swap_remove(1)
        };
        assert_eq!(first(26), " vim  Awaiting resources  ");
        assert_eq!(first(24), " …  Awaiting resources  ");
        assert_eq!(first(22), "  Awaiting resources  ");
        assert_eq!(first(12), "  Awaitin…  ");
    }

    /// DRW-02, DRW-10 and STA-09 (pure supplement, #1476): the selected row
    /// is framed in half blocks in its colour, over the rules above and
    /// below it and across the drawer, with `▶ ◀` inside on its middle line;
    /// its text keeps a blank cell from the frame and its title is bold.
    /// Only `Needs attention` is solid, and no other row changes.
    #[test]
    fn drw_02_the_selected_row_is_framed_like_a_tab() {
        let state = SessionState::NeedsAttention;
        let given = rows(&[
            ("Running", SessionState::Running, None, "cargo test"),
            ("Needs attention", state, Some("laptop"), "vim notes.txt"),
            ("Running", SessionState::Running, None, "npm run dev"),
        ]);
        let given = named(
            given,
            &[("", None), ("api", Some(Colour::Cyan)), ("web", None)],
        );
        let drawer = SessionsDrawer::new(true, Width::Cells(30));
        let shown = |selected| drawn(&drawer, &given, tall(30, 3), (None, Some(&id(selected))));
        let buffer = shown(1);
        assert_eq!(
            lines(&buffer),
            [
                "─".repeat(30).as_str(),
                " cargo test          Running  ",
                "                              ",
                "                              ",
                "▄".repeat(30).as_str(),
                "█ api       Needs attention  █",
                "█▶                          ◀█",
                "█ vim notes.txt       laptop █",
                "▀".repeat(30).as_str(),
                " web                 Running  ",
                "                              ",
                " npm run dev                  ",
                "─".repeat(30).as_str(),
            ]
        );
        for at in [(0, 4), (29, 4), (0, 5), (29, 7), (1, 6), (28, 6), (0, 8)] {
            assert_eq!(buffer[at].fg, Color::Cyan, "{at:?}");
        }
        assert!(
            buffer[(2, 7)].modifier.contains(Modifier::BOLD),
            "the title"
        );
        assert!(!buffer[(1, 11)].modifier.contains(Modifier::BOLD));
        let solid: Vec<_> = (0..13)
            .flat_map(|y| (0..30).map(move |x| (x, y)))
            .filter(|at| buffer[*at].modifier.contains(Modifier::REVERSED))
            .collect();
        let label: Vec<_> = (11..28).map(|x| (x, 5)).collect();
        assert_eq!(solid, label, "only Needs attention");
        // The first row's frame takes the rule under the band.
        let buffer = shown(0);
        assert_eq!(lines(&buffer)[0], "▄".repeat(30));
        assert_eq!(
            buffer[(0, 0)].fg,
            Color::DarkGray,
            "a session with no colour"
        );
        assert_eq!(buffer[(3, 1)].fg, Color::Reset, "its title is no line");
    }

    /// DRW-02 (pure supplement, #1476): a selected row the list cuts off
    /// keeps what shows of its frame, and one scrolled out above leaves the
    /// top rule to its cue.
    #[test]
    fn drw_02_a_selected_row_cut_off_keeps_the_frame_that_shows() {
        let rows = letters(3);
        let mut drawer = SessionsDrawer::new(true, Width::Cells(16));
        let place = Place {
            area: Rect::new(0, 0, 16, 7),
            edge: Edge::Ruled {
                framed: true,
                shape: Shape::Lines,
            },
        };
        let shown = |drawer: &SessionsDrawer, selected| {
            lines(&drawn(drawer, &rows, place, (None, Some(&id(selected)))))
        };
        let two = Some(&id(1));
        let cut = lines(&drawn(&drawer, &rows[..2], place, (None, two)));
        let frame = ["▄".repeat(16), "█ b   Running  █".to_owned()];
        assert_eq!(cut[4..6], frame);
        assert_eq!(cut[6], format!("█▶{:12}◀█", ""));
        drawer.top = 1;
        assert_eq!(shown(&drawer, 0)[0], "─── ▲ 1 more ───");
    }

    /// CHR-02, CHR-03 and CHR-08 (pure supplement; chrome.md, "The band"):
    /// the small drawer's rows start under a bright black `─` rule along
    /// its top, under the band's heading; beside the session frame that is
    /// all that sets it apart, with no edge and no tint, and otherwise it
    /// keeps its tint, or its `│` edge without one.
    #[test]
    fn chr_02_the_small_drawer_starts_under_a_rule() {
        let rows = letters(1);
        let drawer = SessionsDrawer::new(true, Width::Cells(13));
        let place = |framed| Place {
            area: Rect::new(0, 1, 13, 5),
            edge: crate::drawer::Edge::Ruled {
                framed,
                shape: Shape::Lines,
            },
        };
        assert_eq!(place(true).list(), Rect::new(0, 2, 13, 4));
        assert_eq!(place(false).list(), Rect::new(0, 2, 12, 4));
        let framed = drawn(&drawer, &rows, place(true), (None, None));
        assert_eq!(
            lines(&framed),
            [
                "─────────────",
                " a  Running  ",
                "             ",
                "             ",
                "─────────────",
            ]
        );
        assert_eq!(framed[(0, 1)].fg, Color::DarkGray, "the rule");
        let edged = drawn(&drawer, &rows, place(false), (None, None));
        assert_eq!(lines(&edged)[0], "─────────────");
        assert_eq!(lines(&edged)[1], "   Running  │");
        assert_eq!(lines(&edged)[4], "────────────│");
        let tint = Color::Rgb(20, 20, 20);
        let tinted = drawn(&drawer, &rows, place(false), (Some(tint), None));
        assert_eq!((tinted[(0, 1)].bg, tinted[(12, 5)].bg), (tint, tint));
        assert_eq!(framed[(12, 5)].bg, Color::Reset);
        let empty = Place {
            area: Rect::new(0, 1, 13, 0),
            edge: crate::drawer::Edge::Ruled {
                framed: true,
                shape: Shape::Lines,
            },
        };
        assert_eq!(empty.list(), Rect::new(0, 1, 13, 0));
    }

    /// DRW-02 (pure supplement): the highlighted row is reversed on its
    /// three lines inside the margins, never on a rule or the frame, but
    /// for its status label, which keeps its state's style; with chrome off
    /// the drawer is tinted, or has a bright black edge without a tint,
    /// beside the selected row's frame.
    #[test]
    fn drw_02_the_highlight_fills_a_row_inside_its_margins() {
        let rows = letters(2);
        let mut drawer = SessionsDrawer::new(false, Width::Cells(20));
        drawer.arrive(&rows, Some(&id(1)));
        let place = Place {
            area: Rect::new(0, 0, 20, 9),
            edge: Edge::Ruled {
                framed: false,
                shape: Shape::Lines,
            },
        };
        let buffer = drawn(&drawer, &rows, place, (None, Some(&id(0))));
        assert_eq!(
            lines(&buffer),
            [
                "▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄─",
                "█ a      Running  █│",
                "█▶               ◀█│",
                "█                 █│",
                "▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀│",
                " b        Running  │",
                "                   │",
                "                   │",
                "───────────────────│",
            ]
        );
        let reversed: Vec<_> = (0..9)
            .flat_map(|y| (0..20).map(move |x| (x, y)))
            .filter(|at| buffer[*at].modifier.contains(Modifier::REVERSED))
            .collect();
        let label = 9..18;
        let filled: Vec<_> = (5..8)
            .flat_map(|y| (1..18).map(move |x| (x, y)))
            .filter(|(x, y)| *y != 5 || !label.contains(x))
            .collect();
        assert_eq!(reversed, filled);
        assert_eq!(buffer[(19, 1)].fg, Color::DarkGray, "the edge");
        let running = theme_status(SessionState::Running);
        assert_eq!(
            buffer[(10, 5)].modifier,
            running.add_modifier,
            "label alone"
        );
        let tinted = drawn(&drawer, &rows, place, (Some(Color::Rgb(1, 2, 3)), None));
        assert_eq!(tinted[(19, 1)].bg, Color::Rgb(1, 2, 3));
        assert_eq!(tinted[(19, 1)].symbol(), " ");
        let hidden = SessionsDrawer::new(false, Width::Cells(20));
        let blank = drawn(&hidden, &rows, place, (None, None));
        assert_eq!(blank, Buffer::empty(place.area));
    }

    /// CHR-09 and CHR-10 (pure supplement, #1210, #1476): a black session's
    /// name is bright black, to be read, and its frame black; a bright
    /// black session has bright black for both. On a host whose bright
    /// black is unreadable the name takes the default foreground, and the
    /// frame does not change.
    #[test]
    fn chr_10_a_black_sessions_name_is_bright_black_and_its_frame_black() {
        use crate::{
            palette::{Reply, Slot},
            theme::Colours,
        };
        let drawer = SessionsDrawer::new(true, Width::Cells(20));
        let unreadable = [(Slot::Index(8), [0x30; 3]), (Slot::Background, [0; 3])];
        for (replies, text) in [
            (&unreadable[..0], Color::DarkGray),
            (&unreadable, Color::Reset),
        ] {
            let mut colours = Colours::new(None);
            for (slot, rgb) in replies.iter().copied() {
                colours.reply(Reply { slot, rgb });
            }
            for (colour, line) in [
                (Colour::Black, Color::Black),
                (Colour::BrightBlack, Color::DarkGray),
            ] {
                let rows = named(letters(1), &[("api", Some(colour))]);
                let look = Look {
                    rows: &rows,
                    theme: colours.theme(),
                    tint: None,
                    line: Color::Rgb(7, 7, 7),
                    track: Color::DarkGray,
                    selected: Some(&rows[0].id),
                    keys: true,
                    strip: None,
                    unsupported: false,
                };
                let mut buffer = Buffer::empty(PLACE.area);
                drawer.render(&look, PLACE, &mut buffer);
                let cell = |x, y| (buffer[(x, y)].symbol(), buffer[(x, y)].fg);
                assert_eq!(cell(2, 2), ("a", text), "the name");
                assert_eq!(cell(2, 4), ("a", Color::Reset), "the title");
                assert_eq!(cell(0, 2), ("█", line), "the frame");
                assert_eq!(cell(1, 3), ("▶", line), "its mark");
            }
        }
    }

    fn theme_status(state: SessionState) -> ratatui::style::Style {
        Theme::new(None).status(state)
    }

    /// DRW-02 (pure supplement): a row the list has no room for whole is
    /// drawn as far as the list goes, and no further: its title, on its
    /// third line, waits below.
    #[test]
    fn drw_02_the_last_row_is_cut_where_the_list_ends() {
        let rows = named(letters(2), &[("x", None), ("y", None)]);
        let drawer = SessionsDrawer::new(true, Width::Cells(15));
        let place = Place {
            area: Rect::new(0, 0, 15, 7),
            edge: Edge::Ruled {
                framed: false,
                shape: Shape::Lines,
            },
        };
        assert_eq!(
            lines(&drawn(&drawer, &rows, place, (None, None))),
            [
                "───────────────",
                " x   Running  │",
                "              │",
                " a            │",
                "──────────────│",
                " y   Running  │",
                "              │",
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
        assert_eq!(
            drawer.committed(),
            SessionsDrawer::new(true, Width::Cells(20)).committed()
        );
        assert_eq!(drawer.resized(1, 20), Asked::Width(1));
        assert_eq!(
            drawer.committed(),
            SessionsDrawer::new(true, Width::Cells(1)).committed()
        );
    }

    /// DRW-13 (pure supplement, #1481): the list keeps the highlighted row
    /// in sight while the drawer has the focus, and otherwise, or with none
    /// highlighted, the selected one.
    #[test]
    fn drw_13_the_list_keeps_the_highlighted_or_else_the_selected_row_in_sight() {
        let rows = letters(6);
        let mut drawer = SessionsDrawer::new(true, Width::Cells(20));
        let top = |drawer: &mut SessionsDrawer, selected: usize| {
            drawer.reveal(&rows, Some(&id(selected)), PLACE);
            drawer.top()
        };
        assert_eq!(top(&mut drawer, 3), 2);
        drawer.arrive(&rows, Some(&id(5)));
        assert_eq!(top(&mut drawer, 0), 4, "the highlight");
        drawer.unfocus();
        assert_eq!(top(&mut drawer, 0), 0, "the highlight is not shown");
        drawer.arrive(&rows, Some(&id(5)));
        drawer.update(&rows[..5]);
        assert_eq!(top(&mut drawer, 2), 1, "none highlighted");
        drawer.reveal(&rows, None, PLACE);
        assert_eq!(drawer.top(), 1, "nor selected");
    }

    /// DRW-13 and DRW-04 (pure supplement, #1481): before a frame the list
    /// goes back to that row only once it is another one, has moved or has
    /// other room, so the wheel may scroll it out of sight; a large drawer
    /// leaves the list as it is.
    #[test]
    fn drw_13_the_list_goes_back_to_its_row_once_that_changes() {
        let rows = letters(6);
        let mut drawer = SessionsDrawer::new(true, Width::Cells(20));
        let followed = |drawer: &mut SessionsDrawer, rows: &[View], selected, place| {
            drawer.top = 0;
            drawer.follow(rows, Some(&id(selected)), place);
            drawer.top()
        };
        assert_eq!(followed(&mut drawer, &rows, 5, LARGE), 0);
        assert_eq!(followed(&mut drawer, &rows, 5, PLACE), 4);
        assert_eq!(followed(&mut drawer, &rows, 5, PLACE), 0, "scrolled away");
        let shorter = listing(Shape::Lines, 20, 4);
        assert_eq!(followed(&mut drawer, &rows, 5, shorter), 5, "less room");
        assert_eq!(followed(&mut drawer, &rows, 3, shorter), 3, "another row");
        assert_eq!(followed(&mut drawer, &rows[1..], 3, shorter), 2, "it moved");
        // The last block needs no line after it until another follows it.
        let blocks = listing(Shape::Blocks, 5, 5);
        assert_eq!(followed(&mut drawer, &rows[..3], 2, blocks), 0);
        assert_eq!(followed(&mut drawer, &rows[..4], 2, blocks), 1);
    }

    /// DRW-02 and DSC-05 (pure supplement): the list scrolls to keep the
    /// highlight in view, and a confirmed Delete of the highlighted row
    /// moves the highlight to the row now at its place.
    #[test]
    fn the_list_follows_the_highlight_and_a_delete_moves_it() {
        let rows = letters(4);
        let mut drawer = SessionsDrawer::new(false, Width::Cells(20));
        drawer.arrive(&rows, Some(&id(3)));
        drawer.reveal(&rows, None, PLACE);
        let shown = lines(&drawn(&drawer, &rows, PLACE, (None, None)));
        assert!(shown[1].starts_with(" c "), "{shown:?}");
        assert!(shown[5].starts_with(" d "), "{shown:?}");
        drawer.dismissed(&id(3), &rows, &rows[..3]);
        assert_eq!(highlighted(&drawer), Some(id(2)));
        drawer.dismissed(&id(0), &rows, &rows[1..]);
        assert_eq!(highlighted(&drawer), Some(id(2)), "another row went");
        assert!(keyed(&Routed::Focus(true)).is_none());
        assert_eq!(keyed(&Routed::Key(Key::Escape)), Some(&Key::Escape));
    }
}
