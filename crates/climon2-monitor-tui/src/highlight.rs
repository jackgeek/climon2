//! The highlight, the mark on the row the keys would act on (#1477;
//! chrome.md, "Fill and brighten"): the terminal's background moved 22%
//! toward its foreground, every character keeping its colour and any fill
//! of its own brightened with the row, where the host reported its colours
//! and takes 24-bit colour; reversed otherwise. Pure.
use crate::palette::{Ground, Palette};
use ratatui::{
    buffer::{Buffer, Cell},
    layout::Rect,
    style::{Color, Modifier, Style},
};

/// How a highlighted row is drawn.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Highlight {
    /// What its cells have before its text is drawn over them: reversed,
    /// where it is not brightened.
    under: Style,
    /// The host's colours, both default ones known, where it is brightened.
    host: Option<Palette>,
}

impl Highlight {
    /// A highlight whose cells are `under` its text, brightened on the
    /// colours of `host`, if any.
    pub(crate) fn new(under: Style, host: Option<Palette>) -> Self {
        Self { under, host }
    }

    /// Whether it draws its row reversed, so that a label to stand apart
    /// from the row, as the machine chip does, is drawn the other way about.
    pub(crate) fn reverses(self) -> bool {
        self.under.add_modifier.contains(Modifier::REVERSED)
    }

    /// Brightens the cells of `area`, which had `rest` behind them before
    /// their text was drawn.
    fn brighten(self, area: Rect, rest: Color, buffer: &mut Buffer) {
        let Some(host) = self.host else {
            return;
        };
        for position in area.intersection(buffer.area).positions() {
            brighten(&host, &mut buffer[position], rest);
        }
    }

    /// Marks the cells of `area` as selected text (#1505;
    /// text-selection.md, "Drawing"): each takes the highlight's fill, the
    /// terminal's background brightened, behind its character, which keeps
    /// its colour; where the highlight is not brightened, each is reversed.
    pub(crate) fn select(self, area: Rect, buffer: &mut Buffer) {
        for position in area.intersection(buffer.area).positions() {
            let cell = &mut buffer[position];
            match self.host {
                Some(host) => fill(&host, cell),
                None => cell.modifier.toggle(Modifier::REVERSED),
            }
        }
    }
}

/// Puts the brightened fill behind the character of `cell`: a reversed
/// cell's fill is its foreground.
fn fill(host: &Palette, cell: &mut Cell) {
    let fill = brighter(host, Color::Reset, Ground::Back);
    if cell.modifier.contains(Modifier::REVERSED) {
        cell.fg = fill;
    } else {
        cell.bg = fill;
    }
}

/// Draws a row with `draw`, highlighted over `area` with `highlight`, if
/// any. A label `draw` gives a style of its own alone, as
/// [`crate::theme::restyle`] does, is not reversed with the row.
pub(crate) fn lit(
    highlight: Option<Highlight>,
    area: Rect,
    buffer: &mut Buffer,
    draw: impl FnOnce(&mut Buffer),
) {
    let Some(highlight) = highlight else {
        return draw(buffer);
    };
    let first = buffer.cell(area.as_position());
    let rest = first.map_or(Color::Reset, |cell| cell.bg);
    buffer.set_style(area, highlight.under);
    draw(buffer);
    highlight.brighten(area, rest, buffer);
}

/// Brightens what `cell` has behind its character, which keeps its colour:
/// the terminal's background where that is `rest`, the row's own, and
/// otherwise the fill of a label. A reversed cell's fill is its foreground.
fn brighten(host: &Palette, cell: &mut Cell, rest: Color) {
    if cell.modifier.contains(Modifier::REVERSED) {
        cell.fg = brighter(host, cell.fg, Ground::Fore);
    } else {
        let behind = [cell.bg, Color::Reset][usize::from(cell.bg == rest)];
        cell.bg = brighter(host, behind, Ground::Back);
    }
}

/// `colour`, drawn as `ground`, brightened: as it is while the host has not
/// said what it is.
fn brighter(host: &Palette, colour: Color, ground: Ground) -> Color {
    let brightened = host.brightened(colour, ground);
    brightened.map_or(colour, |[r, g, b]| Color::Rgb(r, g, b))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::palette::{Reply, Slot};

    /// A host with a foreground of 200, a background of 100 and a yellow of
    /// (100, 0, 200).
    fn host() -> Palette {
        let mut palette = Palette::default();
        for (slot, rgb) in [
            (Slot::Foreground, [200; 3]),
            (Slot::Background, [100; 3]),
            (Slot::Index(3), [100, 0, 200]),
        ] {
            palette.keep(Reply { slot, rgb });
        }
        palette
    }

    /// The background moved 22% toward the foreground.
    const FILL: Color = Color::Rgb(122, 122, 122);
    const ROW: Rect = Rect::new(1, 1, 7, 1);

    /// A 9 by 3 buffer on `rest`, whose highlighted middle row, a cell in
    /// from each edge, reads `aRYFx`: plain, reversed, reversed yellow, on
    /// a fill of (0, 100, 200), and reversed green, unknown to the host.
    fn drawn(highlight: Option<Highlight>, rest: Color) -> Buffer {
        let mut buffer = Buffer::empty(Rect::new(0, 0, 9, 3));
        buffer.set_style(buffer.area, Style::new().bg(rest));
        lit(highlight, ROW, &mut buffer, |buffer| {
            let reversed = Style::new().reversed();
            let fill = Style::new().fg(Color::Red).bg(Color::Rgb(0, 100, 200));
            for (x, text, style) in [
                (1, "a", Style::new().fg(Color::Cyan)),
                (2, "R", reversed),
                (3, "Y", reversed.fg(Color::Yellow)),
                (4, "F", fill),
                (5, "x", reversed.fg(Color::Green)),
            ] {
                buffer.set_string(x, 1, text, style);
            }
        });
        buffer
    }

    /// DRW-02 (pure supplement, #1477): under the brightened highlight every
    /// character keeps its colour: the row's background, tinted or not, is
    /// the terminal's moved 22% toward its foreground, and a label's fill,
    /// solid or quiet, moves as far; a solid label's text keeps the row's
    /// background, one whose colour the host did not say is as it was, and
    /// nothing outside the row changes.
    #[test]
    fn drw_02_the_highlight_brightens_the_row_and_its_labels() {
        let highlight = Highlight::new(Style::new().bold(), Some(host()));
        for rest in [Color::Reset, Color::Rgb(108, 108, 108)] {
            let buffer = drawn(Some(highlight), rest);
            let cell = |x| {
                let cell = &buffer[(x, 1)];
                (cell.symbol(), cell.fg, cell.bg)
            };
            assert_eq!(cell(1), ("a", Color::Cyan, FILL));
            assert_eq!(cell(2), ("R", Color::Rgb(200, 200, 200), rest));
            assert_eq!(cell(3), ("Y", Color::Rgb(122, 44, 200), rest));
            assert_eq!(cell(4), ("F", Color::Red, Color::Rgb(44, 122, 200)));
            assert_eq!(cell(5), ("x", Color::Green, rest));
            assert_eq!(cell(7), (" ", Color::Reset, FILL), "its last cell");
            assert!(buffer[(1, 1)].modifier.contains(Modifier::BOLD));
            for at in [(0, 1), (8, 1), (1, 0), (1, 2)] {
                assert_eq!((buffer[at].fg, buffer[at].bg), (Color::Reset, rest));
            }
        }
    }

    /// DRW-02 (pure supplement, #1477): a highlight that cannot be
    /// brightened is what its style says, no colour changed; a row that is
    /// not highlighted is drawn as it is.
    #[test]
    fn drw_02_the_highlight_is_reversed_where_it_cannot_brighten() {
        let reversed = Highlight::new(Style::new().reversed(), None);
        let (plain, buffer) = (
            drawn(None, Color::Reset),
            drawn(Some(reversed), Color::Reset),
        );
        for x in 0..9 {
            let (was, now) = (&plain[(x, 1)], &buffer[(x, 1)]);
            assert_eq!((now.fg, now.bg), (was.fg, was.bg), "{x}");
            let inside = (1..8).contains(&x);
            assert_eq!(now.modifier.contains(Modifier::REVERSED), inside, "{x}");
        }
        assert!(!plain[(1, 1)].modifier.contains(Modifier::REVERSED));
        // A row that shows none of its cells highlights nothing.
        let mut nothing = Buffer::empty(Rect::ZERO);
        lit(Some(reversed), Rect::ZERO, &mut nothing, |_| {});
        assert_eq!(nothing, Buffer::empty(Rect::ZERO));
    }

    /// CLP-04 (pure supplement, #1505): selected text takes the brightened
    /// fill behind each character, whatever fill the cell had, and every
    /// character keeps its colour, a reversed one too; where the highlight
    /// cannot brighten, each cell is reversed, a reversed one back. Nothing
    /// outside the cells changes.
    #[test]
    fn clp_04_selected_text_takes_the_fill_and_keeps_its_colours() {
        let look = |buffer: &Buffer, x: u16| {
            let cell = &buffer[(x, 1)];
            let reversed = cell.modifier.contains(Modifier::REVERSED);
            (cell.symbol().to_owned(), cell.fg, cell.bg, reversed)
        };
        let plain = drawn(None, Color::Reset);
        let cells = Rect::new(1, 1, 4, 1);
        let mut bright = plain.clone();
        Highlight::new(Style::new(), Some(host())).select(cells, &mut bright);
        let cell = |x| look(&bright, x);
        assert_eq!(cell(1), ("a".to_owned(), Color::Cyan, FILL, false));
        assert_eq!(cell(2), ("R".to_owned(), FILL, Color::Reset, true));
        assert_eq!(cell(3), ("Y".to_owned(), FILL, Color::Reset, true));
        assert_eq!(cell(4), ("F".to_owned(), Color::Red, FILL, false));
        let mut reversed = plain.clone();
        Highlight::new(Style::new(), None).select(cells, &mut reversed);
        for x in 0..9 {
            let (symbol, fg, bg, was) = look(&plain, x);
            let now = was != (1..5).contains(&x);
            assert_eq!(look(&reversed, x), (symbol, fg, bg, now), "{x}");
            if !(1..5).contains(&x) {
                assert_eq!(look(&bright, x), look(&plain, x), "{x}");
            }
        }
        for y in [0, 2] {
            assert_eq!(bright[(1, y)], plain[(1, y)]);
            assert_eq!(reversed[(1, y)], plain[(1, y)]);
        }
        // Cells the buffer does not have are not marked.
        let outside = Rect::new(7, 2, 9, 9);
        Highlight::new(Style::new(), None).select(outside, &mut reversed);
        assert!(reversed[(8, 2)].modifier.contains(Modifier::REVERSED));
    }
}
