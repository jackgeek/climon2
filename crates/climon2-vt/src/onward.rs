//! The end of a restoration for a Direct host: the state later output relies
//! on though it paints nothing itself (#1892), then the cursor. Everything
//! written is a fixed sequence with numbers of the screen's own size, or one
//! character the terminal printed.

use crate::{
    carried::{Carried, SHIFT_OUT},
    modes::{DIRECT, transitions},
    render::{Pen, SPACERS, cells, designate, goto, position, reprint, wrapped_after},
};
use alacritty_terminal::{
    Grid,
    grid::Dimensions,
    term::{
        TermMode,
        cell::{Cell, Flags},
    },
};
use unicode_width::UnicodeWidthChar;

/// The state of a terminal whose screens a Direct host already shows.
pub(crate) struct Onward<'a> {
    pub(crate) mode: TermMode,
    pub(crate) active: &'a Grid<Cell>,
    pub(crate) carried: Carried,
    /// The columns of the tab stops, unless they are the usual ones.
    pub(crate) tabs: Option<Vec<usize>>,
}

/// A character to print again, so that `CSI n b` repeats it.
#[derive(Clone, Copy)]
struct Repeated {
    printed: char,
    /// What the character set in use makes of it.
    shown: char,
    /// The columns it covers, 1 or 2.
    width: usize,
}

impl Repeated {
    /// Whether printing the character over `cell`, in the cell's rendition,
    /// leaves the cell as it is.
    fn shown_by(self, cell: &Cell) -> bool {
        cell.c == self.shown
            && cell.zerowidth().is_none()
            && !cell.flags.intersects(SPACERS)
            && cell.flags.contains(Flags::WIDE_CHAR) == (self.width == 2)
    }
}

/// Where a character can be printed without the screen changing, once blank
/// cells it covered are erased again.
struct Place<'a> {
    line: usize,
    column: usize,
    cell: &'a Cell,
}

impl Onward<'_> {
    /// What prints comes before origin and insert modes, which would put it
    /// elsewhere, except at a pending wrap, which only printing in the last
    /// column makes. The cursor comes last, as most of the rest moves it.
    pub(crate) fn establish(&self, out: &mut Vec<u8>) {
        let pending = self.active.cursor.input_needs_wrap;
        self.tab_stops(out);
        if !pending {
            self.character_sets(out);
            self.repeat(out);
        }
        self.region(out);
        transitions(None, self.mode, DIRECT, out);
        if pending {
            self.pending_wrap(out);
        } else {
            position(&self.active.cursor, self.origin(), out);
        }
        out.extend(Pen::of(&self.active.cursor.template).sgr());
    }

    fn tab_stops(&self, out: &mut Vec<u8>) {
        if let Some(tabs) = &self.tabs {
            out.extend_from_slice(b"\x1b[3g");
            for column in tabs {
                out.extend(format!("\x1b[{}G\x1bH", column + 1).into_bytes());
            }
        }
    }

    /// The cursor's character sets, and the one in use.
    fn character_sets(&self, out: &mut Vec<u8>) {
        designate(self.active.cursor.charsets, out);
        if self.carried.shifted {
            out.push(SHIFT_OUT);
        }
    }

    fn region(&self, out: &mut Vec<u8>) {
        if let Some((top, bottom)) = self.carried.region.margins(self.active.screen_lines()) {
            out.extend(format!("\x1b[{top};{bottom}r").into_bytes());
        }
    }

    /// The row that positions are counted from, itself counted from 0.
    fn origin(&self) -> usize {
        if self.mode.contains(TermMode::ORIGIN) {
            self.carried.region.top()
        } else {
            0
        }
    }

    /// Print the repeated character last. It is left out when it covers no
    /// column of its own, or when the screen neither shows it nor has a
    /// blank place for it.
    fn repeat(&self, out: &mut Vec<u8>) {
        let Some(repeated) = self.repeated() else {
            return;
        };
        if let Some(place) = self.place(repeated) {
            goto(out, place.line + 1, place.column + 1);
            print(repeated, place.cell, out);
            if !repeated.shown_by(place.cell) {
                goto(out, place.line + 1, place.column + 1);
                out.extend(format!("\x1b[{}X", repeated.width).into_bytes());
            }
        }
    }

    fn repeated(&self) -> Option<Repeated> {
        let printed = self.carried.preceding?;
        let width = printed.width().filter(|&width| width > 0)?;
        Some(Repeated {
            printed,
            shown: self.active.cursor.charsets[self.carried.set()].map(printed),
            width,
        })
    }

    /// The first cell that shows the character, or else the first blank
    /// cells it fits in.
    fn place(&self, repeated: Repeated) -> Option<Place<'_>> {
        let shown = self.find(repeated.width, |cells| repeated.shown_by(&cells[0]));
        shown.or_else(|| self.find(repeated.width, blank))
    }

    /// The first `width` cells side by side that `fits` accepts.
    fn find(&self, width: usize, fits: impl Fn(&[Cell]) -> bool) -> Option<Place<'_>> {
        (0..self.active.screen_lines()).find_map(|line| {
            let row = cells(self.active, line as i32);
            let column = row.windows(width).position(&fits)?;
            Some(Place {
                line,
                column,
                cell: &row[column],
            })
        })
    }

    /// The cursor after the last column's character, which is printed again
    /// to make its wrap pending. That character is nearly always the one
    /// `CSI n b` repeats, and then is printed as it was, through its
    /// character set; otherwise the wrap is kept, not the repeated character.
    fn pending_wrap(&self, out: &mut Vec<u8>) {
        let (line, column) = wrapped_after(self.active);
        let cell = &cells(self.active, line as i32)[column];
        let repeated = self.repeated().filter(|repeated| repeated.shown_by(cell));
        if let Some(repeated) = repeated {
            self.character_sets(out);
            goto(out, line.saturating_sub(self.origin()) + 1, column + 1);
            print(repeated, cell, out);
        } else {
            reprint(self.active, self.origin(), out);
            self.character_sets(out);
        }
    }
}

/// Print the character in the rendition of `cell`.
fn print(repeated: Repeated, cell: &Cell, out: &mut Vec<u8>) {
    out.extend(Pen::of(cell).sgr());
    out.extend_from_slice(repeated.printed.to_string().as_bytes());
}

/// Whether `cells` are as erasing them in the first one's background leaves
/// them.
fn blank(cells: &[Cell]) -> bool {
    let erased = Cell::from(cells[0].bg);
    cells.iter().all(|cell| *cell == erased)
}
