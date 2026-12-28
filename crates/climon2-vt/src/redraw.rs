//! A restoration serialized from a monitor model (#1316): the canonical
//! restoration's bytes, for a fresh terminal of the model's geometry, made
//! from the model alone and under a byte budget. The screen is counted
//! first, then history from the newest row back, cut at a whole row; the
//! bytes still print the history before the screen, as a fresh terminal
//! needs them.

use crate::{
    engine::Core,
    modes::model_cursor_style,
    render::{self, cells, saved_cursor, wrapped},
    restore::{PROLOGUE, after_rows, enter_alternate, history_row, modes, painted},
};
use alacritty_terminal::{Grid, event::EventListener, grid::Dimensions, term::cell::Cell};

/// A model's restoration: bytes that redraw its screen, cursor, modes and
/// history in a fresh terminal of its geometry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Redraw {
    pub bytes: Vec<u8>,
    /// Older history than the bytes hold exists, or existed: the budget
    /// left it out, or the model had already discarded it.
    pub older_omitted: bool,
}

/// The screen alone, with its cursor, modes and unfinished sequence, needs more than the budget,
/// so nothing is restored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScreenTooLarge {
    /// The bytes a restoration with no history needs.
    pub needed: usize,
    pub budget: usize,
}

/// The restoration of the model whose engine is `core`, which shows at most
/// `shown` history rows and has discarded older ones if `truncated`. It
/// ends with `unfinished`, the sequence the model was fed only the
/// beginning of: the bytes after the restoration are its rest (#1317).
pub(crate) fn redraw<L: EventListener>(
    core: &mut Core<L>,
    shown: usize,
    truncated: bool,
    unfinished: &[u8],
    budget: usize,
) -> Result<Redraw, ScreenTooLarge> {
    let screen = screen(core);
    let needed = PROLOGUE.len() + screen.len() + unfinished.len();
    if needed > budget {
        return Err(ScreenTooLarge { needed, budget });
    }
    let history = core.on_normal(|core| History::within(core.active(), shown, budget - needed));
    Ok(Redraw {
        bytes: [PROLOGUE, &history.bytes, &screen, unfinished].concat(),
        older_omitted: truncated || history.cut,
    })
}

/// C2 to C5 in Direct presentation: the normal screen and its cursors, a
/// pending wrap included so that entering the alternate screen saves it,
/// the alternate screen over it if active, with its saved cursor, then every
/// mode and what later output relies on, after which the active screen's
/// cursor is placed.
fn screen<L: EventListener>(core: &mut Core<L>) -> Vec<u8> {
    let mut out = Vec::new();
    let sets = core.on_normal(|core| {
        painted(core.active(), true, &mut out);
        core.active().cursor.charsets
    });
    if core.alternate() {
        enter_alternate(sets, true, &mut out);
        render::screen(core.active(), &mut out);
        saved_cursor(core.active(), true, &mut out);
    }
    let style = model_cursor_style(core.cursor_style());
    modes(&style, &core.onward(), true, &mut out);
    out
}

/// Phase B and C1 of the restoration: the newest history rows that fit,
/// printed oldest first from the top of the fresh terminal, then scrolled
/// off into its history.
struct History {
    bytes: Vec<u8>,
    /// Rows the model shows were left out.
    cut: bool,
}

impl History {
    /// The newest of the normal screen's `shown` history rows in `grid`
    /// whose bytes fit in `room`.
    fn within(grid: &Grid<Cell>, shown: usize, room: usize) -> Self {
        let held = grid.history_size().min(shown);
        let height = grid.screen_lines() as u16;
        // The newest row is printed last, so it alone may leave the cursor
        // on a soft wrap.
        let soft = held > 0 && wrapped(cells(grid, -1));
        let mut rows: Vec<Vec<u8>> = Vec::new();
        let mut used = 0;
        for age in 0..held {
            let row = row(grid, age);
            if used + row.len() + tail(soft, height, rows.len() + 1).len() > room {
                break;
            }
            used += row.len();
            rows.push(row);
        }
        let mut bytes: Vec<u8> = rows.iter().rev().flatten().copied().collect();
        bytes.extend(tail(soft, height, rows.len()));
        Self {
            bytes,
            cut: rows.len() < held,
        }
    }
}

/// The history row `age` rows above the screen, as phase B prints it.
fn row(grid: &Grid<Cell>, age: usize) -> Vec<u8> {
    let mut out = Vec::new();
    history_row(cells(grid, -1 - age as i32), true, &mut out);
    out
}

/// C1 after `printed` history rows: nothing when none were printed.
fn tail(soft: bool, height: u16, printed: usize) -> Vec<u8> {
    let mut out = Vec::new();
    if printed > 0 {
        after_rows(soft, height, printed, &mut out);
    }
    out
}
