//! The backdrop behind a dialog (#1485; chrome.md, "The backdrop"): every
//! cell already drawn moves toward black, half of the way behind a dialog
//! and 40% behind a confirmation, so a dialog over a dialog darkens the
//! first again. Drawn only where the host reported its colours and takes
//! 24-bit colour. Toasts are drawn after every dialog, so none is darkened.
//! Pure.
use crate::{
    mix::mix,
    palette::{Ground, Palette, Rgb},
};
use ratatui::{buffer::Buffer, style::Color};

/// How far toward black each cell behind a dialog moves.
const DIALOG: f64 = 0.5;
/// How far behind a confirmation.
const CONFIRMATION: f64 = 0.4;

/// What darkens the cells behind a dialog: the host's colours, or nothing
/// where none can be darkened.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Backdrop(Option<Palette>);

impl Backdrop {
    /// Darkens nothing.
    pub(crate) const NONE: Self = Self(None);

    /// Darkens by the host's reported colours, `palette`: nothing until
    /// both default colours are known.
    pub(crate) fn of(palette: Palette) -> Self {
        Self(Some(palette).filter(Palette::defaults))
    }

    /// Darkens all of `buffer` as what lies behind a dialog.
    pub(crate) fn behind_dialog(self, buffer: &mut Buffer) {
        self.darken(DIALOG, buffer);
    }

    /// Darkens all of `buffer` as what lies behind a confirmation.
    pub(crate) fn behind_confirmation(self, buffer: &mut Buffer) {
        self.darken(CONFIRMATION, buffer);
    }

    /// Moves every cell's colours `share` of the way to black. Reversed
    /// cells stay reversed: both of their colours move.
    fn darken(self, share: f64, buffer: &mut Buffer) {
        let Some(palette) = self.0 else {
            return;
        };
        for cell in &mut buffer.content {
            cell.fg = darker(&palette, (cell.fg, Ground::Fore), share);
            cell.bg = darker(&palette, (cell.bg, Ground::Back), share);
            // An underline in the default colour takes the text's.
            if cell.underline_color != Color::Reset {
                let underline = (cell.underline_color, Ground::Fore);
                cell.underline_color = darker(&palette, underline, share);
            }
        }
    }
}

/// `colour`, drawn as `ground`, `share` of the way to black: as it is
/// while the host has not said what it is.
fn darker(palette: &Palette, (colour, ground): (Color, Ground), share: f64) -> Color {
    let rgb = palette.rgb(colour, ground).or_else(|| standard(colour));
    let darkened = rgb.map(|rgb| mix(rgb, [0; 3], share));
    darkened.map_or(colour, |[r, g, b]| Color::Rgb(r, g, b))
}

/// The RGB value terminals give an indexed colour past the 16 ANSI ones,
/// which the monitor asks no host for: xterm's 6 by 6 by 6 cube from 16,
/// then its 24 grays from 232.
fn standard(colour: Color) -> Option<Rgb> {
    let Color::Indexed(index) = colour else {
        return None;
    };
    let step = index.checked_sub(16)?;
    if let Some(gray) = index.checked_sub(232) {
        return Some([8 + 10 * gray; 3]);
    }
    Some([step / 36, step / 6 % 6, step % 6].map(level))
}

/// A cube channel's value at `step`, 0 to 5.
fn level(step: u8) -> u8 {
    [0, 95, 135, 175, 215, 255][usize::from(step)]
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::palette::{Reply, Slot};
    use ratatui::{
        layout::Rect,
        style::{Modifier, Style},
    };

    /// A host with a foreground of 200, a background of 100 and a red of
    /// (250, 10, 0).
    pub(crate) fn host() -> Palette {
        let mut palette = Palette::default();
        for (slot, rgb) in [
            (Slot::Foreground, [200; 3]),
            (Slot::Background, [100; 3]),
            (Slot::Index(1), [250, 10, 0]),
        ] {
            palette.keep(Reply { slot, rgb });
        }
        palette
    }

    fn one(style: Style) -> Buffer {
        let mut buffer = Buffer::empty(Rect::new(0, 0, 1, 1));
        buffer.set_string(0, 0, "x", style);
        buffer
    }

    fn gray(level: u8) -> Color {
        Color::Rgb(level, level, level)
    }

    /// CHR-11 (pure supplement; chrome.md, "The backdrop"): each cell's
    /// foreground and background move 50% to black behind a dialog and 40%
    /// behind a confirmation, again for a dialog over a dialog; its text
    /// and style stay.
    #[test]
    fn chr_11_the_backdrop_moves_every_cell_50_or_40_percent_to_black() {
        let backdrop = Backdrop::of(host());
        let styled = Style::new().add_modifier(Modifier::REVERSED | Modifier::BOLD);
        let mut buffer = one(styled);
        backdrop.behind_dialog(&mut buffer);
        let cell = &buffer[(0, 0)];
        assert_eq!((cell.fg, cell.bg), (gray(100), gray(50)));
        assert_eq!(cell.modifier, Modifier::REVERSED | Modifier::BOLD);
        assert_eq!(cell.symbol(), "x");
        backdrop.behind_confirmation(&mut buffer);
        let cell = &buffer[(0, 0)];
        assert_eq!((cell.fg, cell.bg), (gray(60), gray(30)), "darkened again");
        let mut buffer = one(Style::new());
        backdrop.behind_confirmation(&mut buffer);
        assert_eq!(buffer[(0, 0)].fg, gray(120));
        assert_eq!(buffer[(0, 0)].bg, gray(60));
    }

    /// CHR-11 (pure supplement): ANSI colours darken from what the host
    /// said they are, RGB ones from themselves, the 256-colour cube and
    /// grays from xterm's values, and one the host said nothing of stays;
    /// an underline darkens only in a colour of its own.
    #[test]
    fn chr_11_each_colour_darkens_from_what_the_host_draws() {
        let darkened = |colour: Color| {
            let mut buffer = one(Style::new().fg(colour).bg(colour));
            buffer[(0, 0)].underline_color = colour;
            Backdrop::of(host()).behind_dialog(&mut buffer);
            let cell = &buffer[(0, 0)];
            if colour != Color::Reset {
                assert_eq!((cell.bg, cell.underline_color), (cell.fg, cell.fg));
            }
            (cell.fg, cell.underline_color)
        };
        assert_eq!(darkened(Color::Reset), (gray(100), Color::Reset));
        for (colour, wanted) in [
            (Color::Red, Color::Rgb(125, 5, 0)),
            (Color::Indexed(1), Color::Rgb(125, 5, 0)),
            (Color::Rgb(20, 40, 60), Color::Rgb(10, 20, 30)),
            (Color::Green, Color::Green),
            (Color::Indexed(15), Color::Indexed(15)),
            (Color::Indexed(16), Color::Rgb(0, 0, 0)),
            // 95, 135 and 175, then 215, 0 and 255.
            (Color::Indexed(67), Color::Rgb(48, 68, 88)),
            (Color::Indexed(165), Color::Rgb(108, 0, 128)),
            (Color::Indexed(231), Color::Rgb(128, 128, 128)),
            (Color::Indexed(232), Color::Rgb(4, 4, 4)),
            (Color::Indexed(255), Color::Rgb(119, 119, 119)),
        ] {
            assert_eq!(darkened(colour).0, wanted, "{colour:?}");
        }
    }

    /// CHR-11 (pure supplement): nothing darkens while either default
    /// colour is unknown.
    #[test]
    fn chr_11_nothing_darkens_until_the_host_reports_its_colours() {
        let mut half = Palette::default();
        half.keep(Reply {
            slot: Slot::Foreground,
            rgb: [200; 3],
        });
        for backdrop in [Backdrop::NONE, Backdrop::of(half)] {
            let mut buffer = one(Style::new().fg(Color::Rgb(9, 9, 9)));
            let before = buffer.clone();
            backdrop.behind_dialog(&mut buffer);
            backdrop.behind_confirmation(&mut buffer);
            assert_eq!(buffer, before);
        }
    }
}
