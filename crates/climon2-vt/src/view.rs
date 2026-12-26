//! Read-only views of a monitor model's current terminal, for painting
//! (#83): its active screen's cells, its cursor, the modes the monitor's
//! input router and painter honour, and the normal screen's history. They
//! borrow the model, so it cannot change while a frame reads them, and they
//! name no engine type.

mod cell;
mod cursor;
mod modes;

pub use cell::{Ansi, Cell, Colour, Content, Glyph, Rendition, Underline};
pub(crate) use cursor::UNSET;
pub use cursor::{Cursor, CursorShape};
pub use modes::{Modes, MouseEncoding, MouseReporting};

use crate::{
    engine::Core,
    render::{cells, wrapped},
};
use alacritty_terminal::{
    Grid,
    event::VoidListener,
    grid::Dimensions,
    term::cell::{Cell as EngineCell, Flags},
};

/// The value paired with the first key in `table` that `matches`.
fn lookup<K, V: Copy>(table: &[(K, V)], matches: impl Fn(&K) -> bool) -> Option<V> {
    table
        .iter()
        .find(|(key, _)| matches(key))
        .map(|(_, value)| *value)
}

/// What a model shows, borrowed for one frame.
#[derive(Clone, Copy)]
pub struct View<'a> {
    core: &'a Core<VoidListener>,
    /// The most of the normal screen's newest history rows the model shows.
    history_limit: usize,
    /// Whether that history is truncated.
    truncated: bool,
    /// How far the normal screen's view is scrolled back.
    scrolled: usize,
    synchronizing: bool,
}

impl<'a> View<'a> {
    pub(crate) fn new(
        core: &'a Core<VoidListener>,
        history_limit: usize,
        truncated: bool,
        scrolled: usize,
        synchronizing: bool,
    ) -> Self {
        Self {
            core,
            history_limit,
            truncated,
            scrolled,
            synchronizing,
        }
    }

    /// Whether the application's synchronized update (`CSI ? 2026 h`) is
    /// open: the screen may be half drawn until its end (`CSI ? 2026 l`) or
    /// a full reset. The session daemon ends an update its controller still
    /// has open once vte's 150 ms timeout passes, so a monitor model's
    /// update ends then too.
    pub fn synchronizing(&self) -> bool {
        self.synchronizing
    }

    /// How many rows the normal screen's view is scrolled back into its
    /// history: 0 for the live screen, and for the alternate screen, which
    /// never shows history. Its top row is then the history row that many
    /// rows above the screen's top row, or, one row past the oldest row of a
    /// truncated history, the truncation notice above that row. Output
    /// keeps a scrolled view anchored on the rows it shows: each row pushed
    /// into history moves it back one. When the rows it shows are
    /// discarded (evicted beyond `Limits::history_rows`, refused by the
    /// allocation bound, shortened), it moves to the notice above the oldest
    /// row retained, never to the live screen; when the history is cleared,
    /// to the live screen. A count of the rows one engine step pushes stops
    /// one below the engine's history limit (1000 rows a chunk), so a step
    /// that pushes that many may leave a view anchored on the oldest row
    /// below the notice instead.
    pub fn scrolled(&self) -> usize {
        if self.core.alternate() {
            return 0;
        }
        self.scrolled
    }

    /// The same view with the normal screen scrolled `rows` back instead,
    /// for a reader with a position of its own: no further than the oldest
    /// row, or the truncation notice above it when older rows were
    /// discarded, as [`crate::Model::scroll`] stops. The alternate screen
    /// is never scrolled. The model's own position stays as it is.
    pub fn scrolled_to(self, rows: usize) -> Self {
        let Screen::Normal { history, .. } = self.screen() else {
            return self;
        };
        let oldest = history.rows.len() + usize::from(history.truncated);
        Self {
            scrolled: rows.min(oldest),
            ..self
        }
    }

    /// The active screen, top row first; the normal screen comes with its
    /// history.
    pub fn screen(&self) -> Screen<'a> {
        let grid = self.core.active();
        let rows = Rows {
            grid,
            top: 0,
            len: grid.screen_lines(),
        };
        if self.core.alternate() {
            return Screen::Alternate { rows };
        }
        let len = grid.history_size().min(self.history_limit);
        let history = History {
            rows: Rows {
                grid,
                top: -(len as i32),
                len,
            },
            truncated: self.truncated,
        };
        Screen::Normal { rows, history }
    }

    /// The active screen's rows as text, top first.
    pub(crate) fn screen_text(&self) -> Vec<String> {
        let (Screen::Normal { rows, .. } | Screen::Alternate { rows }) = self.screen();
        rows.text()
    }

    /// The normal screen's history as text, oldest first; none while the
    /// alternate screen is active.
    pub(crate) fn history_text(&self) -> Vec<String> {
        match self.screen() {
            Screen::Normal { history, .. } => history.rows.text(),
            Screen::Alternate { .. } => Vec::new(),
        }
    }

    /// The cursor on the active screen.
    pub fn cursor(&self) -> Cursor {
        Cursor::of(
            self.core.active(),
            self.core.mode(),
            self.core.cursor_style(),
        )
    }

    /// The modes the monitor's input router and painter honour.
    pub fn modes(&self) -> Modes {
        Modes::of(self.core.mode())
    }
}

/// The screen the application draws on.
#[derive(Clone, Copy)]
pub enum Screen<'a> {
    /// The normal screen, below the history scrolled off its top.
    Normal {
        rows: Rows<'a>,
        history: History<'a>,
    },
    /// The alternate screen (`CSI ? 1049 h`), which keeps no history; the
    /// normal screen returns with `CSI ? 1049 l`.
    Alternate { rows: Rows<'a> },
}

/// The normal screen's history: the newest rows scrolled off its top, at
/// most `Limits::history_rows`.
#[derive(Clone, Copy)]
pub struct History<'a> {
    /// Oldest first.
    pub rows: Rows<'a>,
    /// Older rows were discarded since the history was last cleared
    /// (`CSI 3 J` or `ESC c`): beyond `Limits::history_rows`, because the
    /// allocation bound refused the history room or took it back, or by
    /// `Model::shorten_history`. The engine discards the oldest row of a full
    /// history, one holding all the rows its admitted chunks hold when that
    /// is no more than `history_rows`, for each row pushed into it without
    /// reporting it, so output that leaves the history full reports it
    /// truncated even if no row was pushed out.
    pub truncated: bool,
}

/// Rows of cells, in order.
#[derive(Clone, Copy)]
pub struct Rows<'a> {
    grid: &'a Grid<EngineCell>,
    /// The first row's line in the engine's grid.
    top: i32,
    len: usize,
}

impl<'a> Rows<'a> {
    /// How many rows there are.
    pub fn len(&self) -> usize {
        self.len
    }

    /// True when there is no row.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// The row at `index`, if there is one.
    pub fn get(&self, index: usize) -> Option<Row<'a>> {
        (index < self.len).then(|| self.row(index))
    }

    /// Each row in order.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = Row<'a>> + DoubleEndedIterator + use<'a> {
        let rows = *self;
        (0..self.len).map(move |index| rows.row(index))
    }

    fn row(self, index: usize) -> Row<'a> {
        Row {
            cells: cells(self.grid, self.top + index as i32),
        }
    }

    fn text(&self) -> Vec<String> {
        self.iter().map(|row| row.text()).collect()
    }
}

/// The characters of `cells` with their combining marks, the spacer of a
/// wide one skipped.
fn printed(cells: &[EngineCell]) -> String {
    let mut text = String::new();
    for cell in cells.iter().map(Cell::of) {
        if let Content::Narrow(glyph) | Content::Wide(glyph) = cell.content {
            text.push(glyph.character);
            text.extend(glyph.combining);
        }
    }
    text
}

/// One row's cells, left to right.
#[derive(Clone, Copy)]
pub struct Row<'a> {
    cells: &'a [EngineCell],
}

impl<'a> Row<'a> {
    /// Each cell, left to right, one per column.
    pub fn cells(&self) -> impl ExactSizeIterator<Item = Cell<'a>> + DoubleEndedIterator + use<'a> {
        self.cells.iter().map(Cell::of)
    }

    /// The row as plain text: each character with its combining marks, a
    /// wide character's spacer skipped, trailing blanks trimmed.
    pub fn text(&self) -> String {
        let mut text = printed(self.cells);
        text.truncate(text.trim_end().len());
        text
    }

    /// The row as a part of a text that goes on in the next row where this
    /// one wraps: as [`Self::text`], but a row that wraps keeps its
    /// trailing blanks, which lie between its text and what follows. A last
    /// column that was left free because a wide character had no room there
    /// is no blank of the text.
    pub fn running_text(&self) -> String {
        if !self.wraps() {
            return self.text();
        }
        let left_free = |cell: &&EngineCell| cell.flags.contains(Flags::LEADING_WIDE_CHAR_SPACER);
        let free = self.cells.last().filter(left_free);
        printed(&self.cells[..self.cells.len() - free.iter().count()])
    }

    /// Whether the row wraps: the text printed on it went on past its last
    /// column onto the next row, which then continues it.
    pub fn wraps(&self) -> bool {
        wrapped(self.cells)
    }
}
