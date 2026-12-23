//! The unchanged Alacritty engine behind a small private seam: feeding steps,
//! draining events, history capacity and reading grids.

use crate::{carried::Carried, classify::Policy, geometry::Geometry, onward::Onward, token::Kind};
use alacritty_terminal::{
    Grid, Term,
    event::{Event, EventListener},
    grid::{Dimensions, Scroll},
    index::Column,
    term::{Config, Osc52, TermMode, cell::Cell},
    vte::ansi::{CursorStyle, Handler, NamedPrivateMode, PrivateMode, Processor, Timeout},
};
use std::{cell::RefCell, mem, rc::Rc, time::Duration};

#[derive(Clone, Default)]
struct Listener(Rc<RefCell<Vec<Event>>>);

impl EventListener for Listener {
    fn send_event(&self, event: Event) {
        self.0.borrow_mut().push(event);
    }
}

/// Never pending, so the engine never buffers a synchronized update; the
/// adapter's own first-begin latch owns synchronized output.
#[derive(Default)]
struct Unbuffered;

impl Timeout for Unbuffered {
    fn set_timeout(&mut self, _: Duration) {}

    fn clear_timeout(&mut self) {}

    fn pending_timeout(&self) -> bool {
        false
    }
}

/// A new or reset engine has a tab stop every so many columns.
const USUAL_TABS: usize = 8;

struct Size(Geometry);

impl Dimensions for Size {
    fn total_lines(&self) -> usize {
        self.screen_lines()
    }

    fn screen_lines(&self) -> usize {
        usize::from(self.0.rows())
    }

    fn columns(&self) -> usize {
        usize::from(self.0.cols())
    }
}

fn config(history: usize, unset: CursorStyle) -> Config {
    Config {
        scrolling_history: history,
        kitty_keyboard: false,
        osc52: Osc52::Disabled,
        default_cursor_style: unset,
        ..Config::default()
    }
}

/// vte's parser for the engine. A monitor shares one among all its models
/// (#166): every token it is fed is complete, so it holds nothing from one
/// model when the next is fed, except the preceding character vte repeats
/// for `CSI n b`, which models therefore repeat themselves.
pub struct Parser(Processor<Unbuffered>);

impl Parser {
    /// What a parser allocates: vte's synchronized-update buffer, which
    /// `Processor::new` allocates whole. A monitor counts it once, beside its
    /// models' footprints.
    pub const BYTES: usize = 2 * 1024 * 1024;

    pub fn new() -> Self {
        Self(Processor::new())
    }
}

impl Default for Parser {
    fn default() -> Self {
        Self::new()
    }
}

/// The unchanged engine, as the daemon's virtual terminal and a monitor
/// model both run it, fed by a parser it is given.
pub(crate) struct Core<L> {
    term: Term<L>,
    /// The cursor style the engine reports while the application has set
    /// none.
    unset: CursorStyle,
    carried: Carried,
}

impl<L: EventListener> Core<L> {
    pub(crate) fn new(geometry: Geometry, history: usize, listener: L, unset: CursorStyle) -> Self {
        let mut core = Self {
            term: Term::new(config(history, unset), &Size(geometry), listener),
            unset,
            carried: Carried::new(usize::from(geometry.rows())),
        };
        core.reset();
        core
    }

    /// Start, or restart after RIS (`ESC c`), with alternate scroll off, as
    /// xterm does; Alacritty's own engine turns it on (#179).
    pub(crate) fn reset(&mut self) {
        self.term
            .unset_private_mode(PrivateMode::Named(NamedPrivateMode::AlternateScroll));
    }

    pub(crate) fn advance(&mut self, parser: &mut Parser, bytes: &[u8]) {
        parser.0.advance(&mut self.term, bytes);
    }

    /// Follow a token whose `bytes` were just executed in what a
    /// restoration carries.
    pub(crate) fn follow(&mut self, kind: Kind, bytes: &[u8], policy: &Policy) {
        let rows = self.term.screen_lines();
        self.carried.follow(kind, bytes, policy, rows);
    }

    pub(crate) fn carried(&self) -> Carried {
        self.carried
    }

    /// What a host that shows both screens needs for later output to paint
    /// there as it does here.
    pub(crate) fn onward(&mut self) -> Onward<'_> {
        let tabs = self.tab_stops();
        Onward {
            mode: self.mode(),
            active: self.active(),
            carried: self.carried,
            tabs,
        }
    }

    /// The columns of the tab stops, unless they are the usual ones. The
    /// engine keeps them private, so its cursor is moved between them and put
    /// back. A stop in the last column, where a tab stops anyway, is not
    /// seen: it would count only once the terminal was widened.
    fn tab_stops(&mut self) -> Option<Vec<usize>> {
        let usual = |column: &usize| column.is_multiple_of(USUAL_TABS);
        let cursor = self.term.grid().cursor.clone();
        let last = self.term.columns() - 1;
        self.term.grid_mut().cursor.point.column = Column(1);
        self.term.move_backward_tabs(1);
        let first = Some(0).filter(|_| self.column() == 0);
        self.term.grid_mut().cursor.point.column = Column(0);
        let rest = std::iter::from_fn(|| {
            self.term.move_forward_tabs(1);
            Some(self.column()).filter(|&column| column < last)
        });
        let stops: Vec<usize> = first.into_iter().chain(rest).collect();
        self.term.grid_mut().cursor = cursor;
        (!stops.iter().copied().eq((0..last).filter(usual))).then_some(stops)
    }

    /// The cursor's column on the active screen, counted from 0.
    fn column(&self) -> usize {
        self.active().cursor.point.column.0
    }

    /// Print `character` `count` times, as vte does for `CSI n b`.
    pub(crate) fn repeat(&mut self, character: char, count: usize) {
        (0..count).for_each(|_| self.term.input(character));
    }

    /// Change the normal screen's history capacity, dropping its oldest rows
    /// beyond it.
    pub(crate) fn set_history(&mut self, rows: usize) {
        self.term.set_options(config(rows, self.unset));
    }

    pub(crate) fn alternate(&self) -> bool {
        self.term.mode().contains(TermMode::ALT_SCREEN)
    }

    pub(crate) fn mode(&self) -> TermMode {
        *self.term.mode()
    }

    pub(crate) fn cursor_style(&self) -> CursorStyle {
        self.term.cursor_style()
    }

    /// History rows the normal screen holds, when it is the active screen.
    pub(crate) fn normal_history(&self) -> Option<usize> {
        (!self.alternate()).then(|| self.term.grid().history_size())
    }

    /// Start counting the rows the next step pushes into the active
    /// screen's history. The engine moves a display scrolled back into
    /// history back by every row it pushes there, up to the history's
    /// limit, and by every row a scroll region below the top row scrolls,
    /// so the caller counts only for a region that starts at the top row.
    /// The display is never shown: it starts one row back, since the engine
    /// moves no display at the live screen, and needs a row of history; what
    /// it is left at between counts moves no cell.
    pub(crate) fn count_pushes(&mut self) {
        let grid = self.term.grid_mut();
        grid.scroll_display(Scroll::Bottom);
        grid.scroll_display(Scroll::Delta(1));
    }

    /// The rows pushed since [`Core::count_pushes`], at most one less than
    /// the history's limit.
    pub(crate) fn pushed(&self) -> usize {
        self.term.grid().display_offset().saturating_sub(1)
    }

    pub(crate) fn active(&self) -> &Grid<Cell> {
        self.term.grid()
    }

    /// Drop the active screen's storage rows beyond the history it shows,
    /// and their cell data, which the engine keeps after history shrinks.
    pub(crate) fn truncate(&mut self) {
        self.term.grid_mut().truncate();
    }

    /// Lower the normal screen's history limit to `rows`, releasing at once
    /// the rows it drops and their cell data, then read the normal screen;
    /// true with what was read when rows were dropped.
    pub(crate) fn lower_history<R>(
        &mut self,
        rows: usize,
        read: impl FnOnce(&Grid<Cell>) -> R,
    ) -> (R, bool) {
        self.on_normal(|core| {
            let held = core.term.grid().history_size();
            core.set_history(rows);
            // Truncating when no row was dropped would let the engine's next
            // growth add a whole chunk of storage beyond the lower limit.
            let dropped = held.min(rows) < held;
            if dropped {
                core.truncate();
            }
            (read(core.active()), dropped)
        })
    }

    /// Run `f` with the normal screen active. While the alternate screen is
    /// active, its grid is moved aside and a two-cell placeholder, which the
    /// swap back resets instead, takes its place, so no screen is copied;
    /// the swap back sets the normal saved cursor to its current cursor (E1).
    pub(crate) fn on_normal<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> R {
        if !self.alternate() {
            return f(self);
        }
        let placeholder = placeholder(self.term.grid());
        let alternate = mem::replace(self.term.grid_mut(), placeholder);
        self.term.swap_alt();
        let result = f(self);
        self.term.swap_alt();
        *self.term.grid_mut() = alternate;
        result
    }
}

/// A two-cell stand-in for the alternate grid while it is moved aside, as
/// empty of history as the alternate screen always is.
fn placeholder(alternate: &Grid<Cell>) -> Grid<Cell> {
    Grid::new(1, 2, alternate.history_size())
}

/// A grid's cursor as a 1-based (row, column).
fn position(grid: &Grid<Cell>) -> (usize, usize) {
    let point = grid.cursor.point;
    (point.line.0 as usize + 1, point.column.0 + 1)
}

pub(crate) struct Engine {
    core: Core<Listener>,
    parser: Parser,
    events: Rc<RefCell<Vec<Event>>>,
    signals: Signals,
    normal_cursor: (usize, usize),
}

/// What the engine reported through events: the application's title
/// (`None` for the default) and how many bells rang.
#[derive(Default)]
struct Signals {
    title: Option<String>,
    bells: u64,
}

impl Engine {
    pub(crate) fn new(geometry: Geometry, history: usize) -> Self {
        let listener = Listener::default();
        let events = listener.0.clone();
        Self {
            core: Core::new(geometry, history, listener, CursorStyle::default()),
            parser: Parser::new(),
            events,
            signals: Signals::default(),
            normal_cursor: (1, 1),
        }
    }

    /// Feed one step and collect the replies it produced.
    pub(crate) fn advance(&mut self, bytes: &[u8], replies: &mut Vec<u8>) {
        self.core.advance(&mut self.parser, bytes);
        self.remember_cursor();
        let events = std::mem::take(&mut *self.events.borrow_mut());
        events
            .into_iter()
            .for_each(|event| self.event(event, replies));
    }

    fn remember_cursor(&mut self) {
        if !self.alternate() {
            self.normal_cursor = position(self.active());
        }
    }

    pub(crate) fn normal_cursor(&self) -> (usize, usize) {
        self.normal_cursor
    }

    fn event(&mut self, event: Event, replies: &mut Vec<u8>) {
        match event {
            Event::PtyWrite(text) => replies.extend_from_slice(text.as_bytes()),
            Event::Bell => self.signals.bells += 1,
            other => self.retitle(other),
        }
    }

    fn retitle(&mut self, event: Event) {
        match event {
            Event::Title(title) => self.signals.title = Some(title),
            Event::ResetTitle => self.signals.title = None,
            _ => {}
        }
    }

    /// The application's title; `None` means the default title.
    pub(crate) fn title(&self) -> Option<&str> {
        self.signals.title.as_deref()
    }

    pub(crate) fn bells(&self) -> u64 {
        self.signals.bells
    }

    /// After `ESC c`, which clears the engine's title without an event and
    /// restarts its modes as Alacritty starts: restart them as xterm does.
    pub(crate) fn reset(&mut self) {
        self.signals.title = None;
        self.core.reset();
    }

    pub(crate) fn mode(&self) -> TermMode {
        self.core.mode()
    }

    /// See [`Core::follow`].
    pub(crate) fn follow(&mut self, kind: Kind, bytes: &[u8], policy: &Policy) {
        self.core.follow(kind, bytes, policy);
    }

    /// See [`Core::onward`].
    pub(crate) fn onward(&mut self) -> Onward<'_> {
        self.core.onward()
    }

    /// Change the normal screen's history capacity, dropping its oldest rows
    /// beyond it. The title event `set_options` always emits is discarded.
    pub(crate) fn set_history(&mut self, rows: usize) {
        self.core.set_history(rows);
        self.events.borrow_mut().clear();
    }

    pub(crate) fn resize(&mut self, geometry: Geometry) {
        self.core.term.resize(Size(geometry));
        self.core.carried.resized(usize::from(geometry.rows()));
        self.remember_cursor();
    }

    pub(crate) fn alternate(&self) -> bool {
        self.core.alternate()
    }

    /// History rows the normal screen holds, when it is the active screen.
    pub(crate) fn normal_history(&self) -> Option<usize> {
        self.core.normal_history()
    }

    pub(crate) fn cursor_style(&self) -> CursorStyle {
        self.core.cursor_style()
    }

    pub(crate) fn active(&self) -> &Grid<Cell> {
        self.core.active()
    }

    /// Read the normal screen's grid, remembering its cursor. While the
    /// alternate screen is active this swaps screens and back, leaving the
    /// alternate grid exactly as it was; the swap sets the normal saved
    /// cursor to its current cursor (E1).
    pub(crate) fn normal<R>(&mut self, read: impl FnOnce(&Grid<Cell>) -> R) -> R {
        let (cursor, result) = self
            .core
            .on_normal(|core| (position(core.active()), read(core.active())));
        self.normal_cursor = cursor;
        result
    }
}
