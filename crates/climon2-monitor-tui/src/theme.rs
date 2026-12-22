//! How the TUI colours what it draws itself (#848; docs/tui/colours.md):
//! each session state's label in its colour and style, never dim; bright
//! black labels in the default foreground once the host's colours show
//! bright black unreadable against the background; and no colour at all in
//! monochrome, when `NO_COLOR` is set and not empty, where bold and
//! inverted still apply. Pure.
use crate::palette::{Ground, Palette, Reply};
use climon2_core::config::tui::{Background, Color as Setting};
use climon2_monitor::SessionState;
use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::Span,
};
use std::ffi::OsStr;

/// Bright black, palette index 8 (SGR 90).
const BRIGHT_BLACK: Color = Color::DarkGray;

/// How the TUI colours its own cells.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Theme {
    /// Whether anything has a colour: false in monochrome.
    colour: bool,
    /// The host's colours show bright black unreadable against its
    /// background, so the labels left bright black take the default
    /// foreground.
    muted: bool,
}

impl Theme {
    /// The theme before any host colour is known, in monochrome when
    /// `no_color`, the `NO_COLOR` environment variable, is set and not
    /// empty.
    pub(crate) fn new(no_color: Option<&OsStr>) -> Self {
        Self {
            colour: no_color.is_none_or(OsStr::is_empty),
            muted: false,
        }
    }

    /// Checks bright black's contrast against the background now that the
    /// host reported `palette`. The first frame never waits for it: a
    /// change shows in the next frame, which then differs, so the screen
    /// repaints once.
    fn check(&mut self, palette: &Palette) {
        self.muted = palette.bright_black_unreadable();
    }

    /// `colour` as drawn: none in monochrome.
    pub(crate) fn colour(self, colour: Color) -> Color {
        [Color::Reset, colour][usize::from(self.colour)]
    }

    /// The colour of text in `colour`: bright black is the default
    /// foreground once the host shows it unreadable (chrome.md, "The
    /// contrast check").
    fn readable(self, colour: Color) -> Color {
        let unreadable = self.muted && colour == BRIGHT_BLACK;
        self.colour([colour, Color::Reset][usize::from(unreadable)])
    }

    /// Text in the colour of a session coloured `colour`: a black session's
    /// is bright black, to be read (#1210). Its lines and marks take
    /// [`Theme::colour`] instead. In monochrome it has no style, so that a
    /// reversed status bar stays reversed under it.
    pub(crate) fn text(self, colour: Color) -> Style {
        let shown = [colour, BRIGHT_BLACK][usize::from(colour == Color::Black)];
        let text = Style::new().fg(self.readable(shown));
        [Style::new(), text][usize::from(self.colour)]
    }

    /// The style of `state`'s label: its colour, bold and inverted as the
    /// state table gives them.
    pub(crate) fn status(self, state: SessionState) -> Style {
        let (colour, modifier) = drawn(state);
        Style::new()
            .fg(self.readable(colour))
            .add_modifier(modifier)
    }

    /// A separator line, `drawer.separator`: bright black, or the default
    /// foreground once the host shows bright black unreadable
    /// (chrome.md, "The contrast check").
    pub(crate) fn separator(self) -> Style {
        let colour = [BRIGHT_BLACK, Color::Reset][usize::from(self.muted)];
        Style::new().fg(self.colour(colour))
    }

    /// The command palette's matched letters, `palette.match`: yellow and
    /// bold (docs/tui/colours.md, "Theme settings").
    pub(crate) fn palette_match(self) -> Style {
        Style::new()
            .fg(self.colour(Color::Yellow))
            .add_modifier(Modifier::BOLD)
    }

    /// `text`, the label of `state`, in its style: an inverted label with
    /// one space on each side in the same style.
    pub(crate) fn label(self, state: SessionState, text: &str) -> Span<'static> {
        let style = self.status(state);
        let inverted = style.add_modifier.contains(Modifier::REVERSED);
        let pad = ["", " "][usize::from(inverted)];
        Span::styled(format!("{pad}{text}{pad}"), style)
    }
}

/// Draws the cells of `area` in `style` alone, whatever style they had: a
/// status label's cells take only its state's style, even on a reversed
/// row. A tint behind them stays.
pub(crate) fn restyle(buffer: &mut Buffer, area: Rect, style: Style) {
    let plain = Style {
        bg: None,
        ..Style::reset()
    };
    buffer.set_style(area, plain);
    buffer.set_style(area, style);
}

/// The host's colours as its replies report them, and the theme they make.
#[derive(Clone, Debug)]
pub(crate) struct Colours {
    palette: Palette,
    theme: Theme,
    /// Whether the host takes 24-bit colour.
    direct: bool,
}

/// How far a dialog's line is from the foreground toward the background.
const LINE: f64 = 0.35;

/// Whether `colorterm`, the `COLORTERM` environment variable, says the
/// host takes 24-bit colour: `truecolor` or `24bit`.
fn direct(colorterm: Option<&OsStr>) -> bool {
    colorterm.is_some_and(|value| value == "truecolor" || value == "24bit")
}

impl Colours {
    /// No host colour known yet, in monochrome as `no_color` says.
    pub(crate) fn new(no_color: Option<&OsStr>) -> Self {
        Self {
            palette: Palette::default(),
            theme: Theme::new(no_color),
            direct: false,
        }
    }

    /// These colours on a host that takes 24-bit colour as `colorterm`,
    /// the `COLORTERM` environment variable, says.
    pub(crate) fn on(self, colorterm: Option<&OsStr>) -> Self {
        Self {
            direct: direct(colorterm),
            ..self
        }
    }

    /// The gray of every dialog's line (chrome.md, "Dialogs"): the default
    /// foreground moved 35% toward the background where the host reported
    /// both and takes 24-bit colour, bright black otherwise, and no colour
    /// in monochrome. Never a session's colour.
    pub(crate) fn dialog_line(&self) -> Color {
        let gray = self.faded(Color::Reset, LINE).filter(|_| self.direct);
        gray.unwrap_or_else(|| self.theme.colour(BRIGHT_BLACK))
    }

    /// Keeps the colour a host reply reported, whenever it arrives.
    pub(crate) fn reply(&mut self, reply: Reply) {
        self.palette.keep(reply);
        self.theme.check(&self.palette);
    }

    pub(crate) fn theme(&self) -> Theme {
        self.theme
    }

    /// `colour` `share` (0 to 1) of the way to the background, while the
    /// RGB values of both are known and colours are drawn; otherwise none,
    /// and a fade is one step (docs/tui/colours.md, "Animation without RGB
    /// values").
    pub(crate) fn faded(&self, colour: Color, share: f64) -> Option<Color> {
        let faded = self
            .palette
            .faded(colour, share)
            .filter(|_| self.theme.colour);
        faded.map(|[r, g, b]| Color::Rgb(r, g, b))
    }

    /// Whether cells can fade: colours are drawn and the host reported
    /// both default colours (docs/tui/drawers.md, "Animation"). Without
    /// them nothing fades (#911).
    pub(crate) fn fades(&self) -> bool {
        self.theme.colour && self.palette.defaults()
    }

    /// Fades `cell`'s foreground and background `share` (0 to 1) of the
    /// way to the background, while [`Colours::fades`]: a colour with no
    /// RGB value known, and the default background, stay as they are.
    pub(crate) fn fade(&self, cell: &mut ratatui::buffer::Cell, share: f64) {
        if !self.fades() {
            return;
        }
        let fg = self.blended(cell.fg, Ground::Fore, share);
        let bg = self.blended(cell.bg, Ground::Back, share);
        cell.set_fg(fg).set_bg(bg);
    }

    /// `colour` as `ground`, `share` of the way to the background, or as
    /// it is without its RGB value or as the default background.
    fn blended(&self, colour: Color, ground: Ground, share: f64) -> Color {
        let background = colour == Color::Reset && ground == Ground::Back;
        let rgb = self.palette.rgb(colour, ground).filter(|_| !background);
        let blend = |[r, g, b]: crate::palette::Rgb| self.palette.faded(Color::Rgb(r, g, b), share);
        rgb.and_then(blend)
            .map_or(colour, |[r, g, b]| Color::Rgb(r, g, b))
    }

    /// The drawers' background with chrome off, as `background`, the
    /// `tui.theme.drawer.background` setting, makes it: `"auto"` blends the
    /// host's background toward its foreground once both are known, and a
    /// colour is used as given. None in monochrome, or while `"auto"`
    /// cannot be made: the status bar is then reversed.
    pub(crate) fn tint(&self, background: Background) -> Option<Color> {
        let tint = match background {
            Background::Auto => self.palette.tint().map(|[r, g, b]| Color::Rgb(r, g, b)),
            Background::Color(colour) => Some(converted(colour)),
        };
        tint.filter(|_| self.theme.colour)
    }
}

/// A colour the settings name, as drawn: `default` is the terminal's own.
pub(crate) fn converted(colour: Setting) -> Color {
    match colour {
        Setting::Default => Color::Reset,
        Setting::Ansi(index) => crate::paint::ANSI[usize::from(index % 16)],
        Setting::Indexed(index) => Color::Indexed(index),
        Setting::Rgb(r, g, b) => Color::Rgb(r, g, b),
    }
}

/// Each state's colour and style by default (docs/tui/colours.md,
/// "Session state colours"): the live daemon statuses inverted, the rest
/// plain text in their colour.
fn drawn(state: SessionState) -> (Color, Modifier) {
    DRAWN[state as usize]
}

const INVERTED: Modifier = Modifier::REVERSED;
const PLAIN: Modifier = Modifier::empty();

/// Each state's colour and style, in the order of their IDs.
const DRAWN: [(Color, Modifier); 20] = [
    (Color::Yellow, Modifier::BOLD.union(INVERTED)),
    (Color::Cyan, INVERTED),
    (Color::Blue, INVERTED),
    (Color::Reset, INVERTED),
    (Color::Red, PLAIN),
    (Color::Red, PLAIN),
    (Color::Green, PLAIN),
    (BRIGHT_BLACK, PLAIN),
    (BRIGHT_BLACK, PLAIN),
    (Color::Red, PLAIN),
    (BRIGHT_BLACK, PLAIN),
    (Color::Red, PLAIN),
    (BRIGHT_BLACK, PLAIN),
    (Color::Magenta, PLAIN),
    (BRIGHT_BLACK, PLAIN),
    (Color::Cyan, PLAIN),
    (Color::Red, PLAIN),
    (BRIGHT_BLACK, PLAIN),
    (BRIGHT_BLACK, PLAIN),
    (BRIGHT_BLACK, PLAIN),
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::palette::Slot;

    fn style(colour: Color, modifier: Modifier) -> Style {
        Style::new().fg(colour).add_modifier(modifier)
    }

    /// A palette whose bright black and background have the contrast ratio
    /// of `bright_black` on black.
    fn palette(bright_black: u8) -> Palette {
        let mut palette = Palette::default();
        palette.keep(Reply {
            slot: Slot::Index(8),
            rgb: [bright_black; 3],
        });
        palette.keep(Reply {
            slot: Slot::Background,
            rgb: [0; 3],
        });
        palette
    }

    /// CHR-11 (pure supplement; chrome.md, "Dialogs"): a dialog's line is
    /// the default foreground moved 35% into the background on a host that
    /// reported both and takes 24-bit colour, bright black on any other,
    /// and the default foreground in monochrome.
    #[test]
    fn chr_11_a_dialogs_line_is_the_foreground_35_percent_into_the_background() {
        let line = |no_color: Option<&str>, colorterm: Option<&str>, slots: &[Slot]| {
            let colours = Colours::new(no_color.map(OsStr::new));
            let mut colours = colours.on(colorterm.map(OsStr::new));
            for slot in slots {
                let rgb = match slot {
                    Slot::Foreground => [200, 220, 240],
                    _ => [0, 20, 100],
                };
                colours.reply(Reply { slot: *slot, rgb });
            }
            colours.dialog_line()
        };
        let both = [Slot::Foreground, Slot::Background];
        for direct in ["truecolor", "24bit"] {
            let wanted = Color::Rgb(130, 150, 191);
            assert_eq!(line(None, Some(direct), &both), wanted, "{direct}");
        }
        for (colorterm, slots) in [
            (None, &both[..]),
            (Some(""), &both),
            (Some("yes"), &both),
            (Some("truecolor"), &both[..1]),
            (Some("truecolor"), &both[1..]),
            (Some("truecolor"), &[]),
        ] {
            let shown = line(None, colorterm, slots);
            assert_eq!(shown, Color::DarkGray, "{colorterm:?} {slots:?}");
        }
        assert_eq!(line(Some("1"), Some("truecolor"), &both), Color::Reset);
    }

    /// STA-09 (pure supplement): restyling a label leaves the tint behind
    /// it and takes only the new style's colour and modifiers.
    #[test]
    fn sta_09_a_restyled_label_keeps_the_tint_behind_it() {
        let area = Rect::new(0, 0, 2, 1);
        let mut buffer = Buffer::empty(area);
        let tint = Color::Rgb(1, 2, 3);
        buffer.set_style(area, Style::new().fg(Color::Blue).bg(tint).reversed());
        restyle(&mut buffer, area, style(Color::Red, Modifier::BOLD));
        let cell = &buffer[(1, 0)];
        assert_eq!((cell.fg, cell.bg), (Color::Red, tint));
        assert_eq!(cell.modifier, Modifier::BOLD);
    }

    /// STA-09 (pure supplement): each state's label takes the colour and
    /// style of the state table, an inverted one padded with one space on
    /// each side, and nothing is dim.
    #[test]
    fn sta_09_each_state_has_its_colour_and_style() {
        let theme = Theme::new(None);
        let bold = Modifier::BOLD | Modifier::REVERSED;
        let inverted = Modifier::REVERSED;
        let plain = Modifier::empty();
        let wanted = [
            (Color::Yellow, bold),
            (Color::Cyan, inverted),
            (Color::Blue, inverted),
            (Color::Reset, inverted),
            (Color::Red, plain),
            (Color::Red, plain),
            (Color::Green, plain),
            (Color::DarkGray, plain),
            (Color::DarkGray, plain),
            (Color::Red, plain),
            (Color::DarkGray, plain),
            (Color::Red, plain),
            (Color::DarkGray, plain),
            (Color::Magenta, plain),
            (Color::DarkGray, plain),
            (Color::Cyan, plain),
            (Color::Red, plain),
            (Color::DarkGray, plain),
            (Color::DarkGray, plain),
            (Color::DarkGray, plain),
        ];
        for (state, (colour, modifier)) in SessionState::ALL.into_iter().zip(wanted) {
            assert_eq!(theme.status(state), style(colour, modifier), "{state:?}");
        }
        let running = theme.label(SessionState::Running, "Running");
        assert_eq!(
            running,
            Span::styled(" Running ", style(Color::Blue, inverted))
        );
        let failed = theme.label(SessionState::FailedExit, "Failed (exit 2)");
        assert_eq!(
            failed,
            Span::styled("Failed (exit 2)", style(Color::Red, plain))
        );
    }

    /// CHR-09 (pure supplement): once the host reported both bright
    /// black and the background, a contrast below 4.5:1 draws the bright
    /// black labels in the default foreground, and a readable one in bright
    /// black again; other colours never change.
    #[test]
    fn chr_09_unreadable_bright_black_labels_take_the_default_foreground() {
        let starting = |colours: &Colours| colours.theme().status(SessionState::Starting).fg;
        let mut colours = Colours::new(None);
        let index = |rgb| Reply {
            slot: Slot::Index(8),
            rgb,
        };
        colours.reply(index([0x30; 3]));
        assert_eq!(starting(&colours), Some(Color::DarkGray), "no background");
        colours.reply(Reply {
            slot: Slot::Background,
            rgb: [0; 3],
        });
        for state in [SessionState::Starting, SessionState::PairAgain] {
            let fg = colours.theme().status(state).fg;
            assert_eq!(fg, Some(Color::Reset), "{state:?}");
        }
        let theme = colours.theme();
        assert_eq!(theme.status(SessionState::LinkLost).fg, Some(Color::Red));
        assert_eq!(theme.status(SessionState::Idle).fg, Some(Color::Reset));
        colours.reply(index([0x80; 3]));
        assert_eq!(starting(&colours), Some(Color::DarkGray), "readable");
    }

    /// CHR-08 (pure supplement): `"auto"` is the host's blend once its
    /// colours are known, and none before; a set colour is used as given;
    /// in monochrome there is no tint.
    #[test]
    fn chr_08_the_tint_follows_the_setting_and_the_hosts_colours() {
        let mut colours = Colours::new(None);
        assert_eq!(colours.tint(Background::Auto), None);
        let set = Background::Color(Setting::Rgb(1, 2, 3));
        assert_eq!(colours.tint(set), Some(Color::Rgb(1, 2, 3)));
        for slot in [Slot::Foreground, Slot::Background] {
            let rgb = [[100; 3], [0; 3]][usize::from(slot == Slot::Background)];
            colours.reply(Reply { slot, rgb });
        }
        assert_eq!(colours.tint(Background::Auto), Some(Color::Rgb(8, 8, 8)));
        let mut mono = Colours::new(Some(OsStr::new("1")));
        mono.reply(Reply {
            slot: Slot::Foreground,
            rgb: [100; 3],
        });
        assert_eq!(mono.tint(set), None);
        let named = [
            (Setting::Default, Color::Reset),
            (Setting::Ansi(9), Color::LightRed),
            (Setting::Indexed(200), Color::Indexed(200)),
        ];
        for (setting, colour) in named {
            assert_eq!(converted(setting), colour);
        }
    }

    /// CHR-12 and DRW-11 (pure supplement, #911): a cell fades toward the
    /// background, its foreground and its background, once the host has
    /// reported both default colours: the default foreground as the host's
    /// foreground, the default background left as it is, and a colour with
    /// no RGB value known left too. Before the replies, and in monochrome,
    /// nothing fades.
    #[test]
    fn a_cell_fades_toward_the_background_only_with_rgb_values() {
        let cell = |fg, bg| {
            let mut cell = ratatui::buffer::Cell::new("x");
            cell.set_fg(fg).set_bg(bg);
            cell
        };
        let replies = [
            (Slot::Foreground, [200; 3]),
            (Slot::Background, [0; 3]),
            (Slot::Index(1), [200, 0, 0]),
        ];
        let mut colours = Colours::new(None);
        let mut mono = Colours::new(Some(OsStr::new("1")));
        let mut unknown = cell(Color::Reset, Color::Red);
        colours.fade(&mut unknown, 0.5);
        assert_eq!(unknown, cell(Color::Reset, Color::Red), "no replies yet");
        assert!(!colours.fades());
        for (slot, rgb) in replies {
            colours.reply(Reply { slot, rgb });
            mono.reply(Reply { slot, rgb });
        }
        assert!(colours.fades());
        assert!(!mono.fades());
        let mut faded = cell(Color::Reset, Color::Red);
        colours.fade(&mut faded, 0.5);
        assert_eq!(
            faded,
            cell(Color::Rgb(100, 100, 100), Color::Rgb(100, 0, 0))
        );
        let mut red = cell(Color::Indexed(1), Color::Reset);
        colours.fade(&mut red, 1.0);
        assert_eq!(red, cell(Color::Rgb(0, 0, 0), Color::Reset));
        let mut kept = cell(Color::Indexed(200), Color::Green);
        colours.fade(&mut kept, 0.5);
        assert_eq!(kept, cell(Color::Indexed(200), Color::Green));
        let mut mono_cell = cell(Color::Reset, Color::Red);
        mono.fade(&mut mono_cell, 0.5);
        assert_eq!(mono_cell, cell(Color::Reset, Color::Red));
    }

    /// CHR-10 (pure supplement): with `NO_COLOR` set and not empty no label
    /// or other colour has one, while bold and inverted still apply, and
    /// the contrast check changes nothing; set and empty, it is ignored.
    #[test]
    fn chr_10_no_color_draws_no_colour() {
        let mut mono = Theme::new(Some(OsStr::new("1")));
        assert_eq!(mono.colour(Color::Yellow), Color::Reset);
        let attention = mono.status(SessionState::NeedsAttention);
        assert_eq!(
            attention,
            style(Color::Reset, Modifier::BOLD | Modifier::REVERSED)
        );
        mono.check(&palette(0x30));
        assert_eq!(mono.status(SessionState::Starting).fg, Some(Color::Reset));
        let empty = Theme::new(Some(OsStr::new("")));
        assert_eq!(empty.colour(Color::Yellow), Color::Yellow);
        assert_eq!(empty, Theme::new(None));
    }
}
