//! How the TUI colours what it draws itself (#848; docs/tui/colours.md):
//! each session state's label in the colour and style its
//! `tui.theme.status` setting gives it, padded one space each side, never
//! dim; a filled label on its colour mixed into the host's background where
//! the host reported its colours and takes 24-bit colour (#1473), and so
//! the highlight on the brightened background (#1477); bright
//! black labels left at their default in the default foreground once the
//! host's colours show bright black unreadable against the background; and
//! no colour at all in monochrome, `tui.color = "never"` or `NO_COLOR` set
//! and not empty, where bold and inverted still apply. Pure.
use crate::{
    backdrop::Backdrop,
    highlight::Highlight,
    mix::ink,
    palette::{Ground, Palette, Reply, Rgb},
};
use climon2_core::config::tui::{
    Background, Color as Setting, StatusStyles, Style as Styled, TuiSettings,
};
use climon2_monitor::SessionState;
use elements::Elements;
use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::Span,
};
use std::ffi::{OsStr, OsString};

mod elements;

pub(crate) use elements::lay;

/// Bright black, palette index 8 (SGR 90).
const BRIGHT_BLACK: Color = Color::DarkGray;

/// What the theme is made of besides the host's colours: whether colour is
/// drawn, whether the host takes 24-bit colour, and the state labels'
/// settings.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Settings {
    /// Whether anything has a colour: false in monochrome.
    colour: bool,
    /// Whether the host takes 24-bit colour, so a fill or a blended line
    /// can be drawn.
    direct: bool,
    status: StatusStyles,
    /// `drawer.selected`: the frame of a session without a colour, and the
    /// selected row's title.
    selected: Styled,
    highlights: Highlights<Styled>,
    /// `tui.theme.machine`, the machine chip's setting (#1474).
    machine: Styled,
    elements: Elements<Styled>,
}

/// How each list draws its highlighted row.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Highlights<T> {
    /// `drawer.highlight`: the sessions drawer's and the links dialog's.
    drawer: T,
    /// `palette.highlight`: the command palette's.
    palette: T,
}

impl Highlights<Styled> {
    /// The highlights `tui` sets.
    fn of(tui: &TuiSettings) -> Self {
        Self {
            drawer: tui.theme.drawer.styles.highlight,
            palette: tui.theme.palette.highlight,
        }
    }
}

impl Settings {
    /// The default labels, in monochrome when `no_color`, the `NO_COLOR`
    /// environment variable, is set and not empty, on a host not known to
    /// take 24-bit colour.
    #[cfg(test)]
    pub(crate) fn new(no_color: Option<&OsStr>) -> Self {
        Self {
            colour: no_color.is_none_or(OsStr::is_empty),
            direct: false,
            status: StatusStyles::default(),
            selected: TuiSettings::default().theme.drawer.styles.selected,
            highlights: Highlights::of(&TuiSettings::default()),
            machine: TuiSettings::default().theme.machine,
            elements: Elements::of(&TuiSettings::default()),
        }
    }

    /// The labels `tui` sets, in monochrome as its `color` and `no_color`
    /// say, on a host that takes 24-bit colour as `colorterm`, the
    /// `COLORTERM` environment variable, says.
    pub(crate) fn of(
        tui: &TuiSettings,
        (no_color, colorterm): (Option<&OsStr>, Option<&OsStr>),
    ) -> Self {
        Self {
            colour: tui.color.colours(no_color),
            direct: direct(colorterm),
            status: tui.theme.status,
            selected: tui.theme.drawer.styles.selected,
            highlights: Highlights::of(tui),
            machine: tui.theme.machine,
            elements: Elements::of(tui),
        }
    }
}

/// What the host says of its colours, as `COLORTERM` would, by the
/// environment `variable`s. Windows Terminal draws 24-bit colour and does not
/// set `COLORTERM`, so it is known by its own `WT_SESSION`; a `COLORTERM`
/// that is set decides, also an empty one.
pub(crate) fn colorterm(variable: impl Fn(&str) -> Option<OsString>) -> Option<OsString> {
    let windows_terminal = || variable("WT_SESSION").filter(|session| !session.is_empty());
    variable("COLORTERM").or_else(|| windows_terminal().map(|_| "truecolor".into()))
}

/// Whether `colorterm`, as [`colorterm`] gives it, says the host takes 24-bit
/// colour: `truecolor` or `24bit`.
fn direct(colorterm: Option<&OsStr>) -> bool {
    colorterm.is_some_and(|value| value == "truecolor" || value == "24bit")
}

/// How many states a label can have.
const STATES: usize = SessionState::ALL.len();

/// How the TUI colours its own cells.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Theme {
    /// Whether anything has a colour: false in monochrome.
    colour: bool,
    /// The host's colours show bright black unreadable against its
    /// background, so the labels left bright black take the default
    /// foreground.
    muted: bool,
    /// Each state's label style as drawn, in the order of their IDs.
    labels: [Style; STATES],
    /// The line of a session without a colour, and the selected row's title
    /// (`drawer.selected`).
    line: Color,
    title: Style,
    highlights: Highlights<Highlight>,
    /// The machine chip's style as drawn.
    machine: Style,
    elements: Elements<Style>,
    /// The host's colours, by which a block's letter is black or white.
    palette: Palette,
    /// That black and white: in 24-bit colour where the host takes it, as a
    /// theme may give the ANSI ones any colour.
    inks: [Color; 2],
}

/// The ANSI colours that white reads better on than black does on the usual
/// palettes, for a host that has not said what they are.
const DARK: [Color; 6] = [
    Color::Black,
    Color::Red,
    Color::Blue,
    Color::Magenta,
    BRIGHT_BLACK,
    Color::LightBlue,
];

impl Theme {
    /// The theme of the default labels before any host colour is known,
    /// in monochrome when `no_color`, the `NO_COLOR` environment variable,
    /// is set and not empty.
    #[cfg(test)]
    pub(crate) fn new(no_color: Option<&OsStr>) -> Self {
        Self::made(Settings::new(no_color), &Palette::default())
    }

    /// The theme `settings` make on a host that reported `palette`. The
    /// first frame never waits for the host: a change shows in the next
    /// frame, which then differs, so the screen repaints once.
    fn made(settings: Settings, palette: &Palette) -> Self {
        let mut theme = Self {
            colour: settings.colour,
            muted: palette.bright_black_unreadable(),
            labels: [Style::new(); STATES],
            line: Color::Reset,
            title: Style::new(),
            highlights: Highlights {
                drawer: Highlight::new(Style::new(), None),
                palette: Highlight::new(Style::new(), None),
            },
            machine: Style::new(),
            elements: Elements::default(),
            palette: *palette,
            inks: inks(settings.direct),
        };
        theme.line = theme.colour(converted(settings.selected.color));
        // A fill needs colour and a host that takes 24-bit colour.
        let fills = Some(palette).filter(|_| settings.colour && settings.direct);
        let set = ordered(settings.status);
        let defaults = ordered(StatusStyles::default());
        theme.labels = std::array::from_fn(|at| theme.drawn((set[at], defaults[at]), fills));
        theme.title = plain(settings.selected);
        let default = Highlights::of(&TuiSettings::default());
        let set = settings.highlights;
        theme.highlights = Highlights {
            drawer: theme.highlight((set.drawer, default.drawer), fills),
            palette: theme.highlight((set.palette, default.palette), fills),
        };
        let chip = TuiSettings::default().theme.machine;
        theme.machine = theme.drawn((settings.machine, chip), fills);
        theme.elements = settings.elements.drawn(theme, fills);
        theme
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

    /// A label drawn as `set` says, its setting, whose default is
    /// `default`: the contrast check covers its colour only when left at
    /// the default (chrome.md, "The contrast check"); a fill shows only
    /// where `fills`, the host's colours, may be drawn, and only when not
    /// inverted; the brightened fill, drawn there too, is never inverted.
    fn drawn(self, (set, default): (Styled, Styled), fills: Option<&Palette>) -> Style {
        let colour = converted(set.color);
        let checked = set.color == default.color;
        let fg = [self.colour(colour), self.readable(colour)][usize::from(checked)];
        let bright = fills.filter(|_| set.brighten);
        let bright = bright.and_then(|palette| palette.brightened(Color::Reset, Ground::Back));
        let inverted = set.inverted && bright.is_none();
        let style = modified(Styled { inverted, ..set }).fg(fg);
        let fill = fills
            .filter(|_| set.fills())
            .and_then(|palette| palette.fill(fg));
        bright
            .or(fill)
            .map_or(style, |[r, g, b]| style.bg(Color::Rgb(r, g, b)))
    }

    /// The highlight drawn as `set` says, its setting, whose default is
    /// `default`: brightened where `fills` allows, over the row's own text.
    fn highlight(self, (set, default): (Styled, Styled), fills: Option<&Palette>) -> Highlight {
        let style = self.drawn((set, default), fills);
        let host = fills.filter(|host| set.brighten && host.defaults());
        let under = host.map_or(style, |_| Style { bg: None, ..style });
        Highlight::new(under, host.copied())
    }

    /// The highlighted row of the sessions drawer, small or large, and of
    /// the links dialog's table.
    pub(crate) fn drawer_highlight(self) -> Highlight {
        self.highlights.drawer
    }

    /// The command palette's highlighted entry.
    pub(crate) fn palette_highlight(self) -> Highlight {
        self.highlights.palette
    }

    /// The style of `state`'s label: its colour and style as its setting
    /// gives them.
    pub(crate) fn status(self, state: SessionState) -> Style {
        self.labels[state as usize]
    }

    /// The line of the session frame and of the selected row's: the
    /// session's `colour`, or that of `drawer.selected` without one. Black
    /// stays black, as no text is drawn in it.
    pub(crate) fn frame(self, colour: Option<Color>) -> Style {
        Style::new().fg(colour.map_or(self.line, |colour| self.colour(colour)))
    }

    /// The selected row's title: bold and italic as `drawer.selected` says,
    /// whose colour is the frame's alone.
    pub(crate) fn selected_title(self) -> Style {
        self.title
    }

    /// The block of a session whose status is `state`, filled with `fill`:
    /// its letter black or white, whichever has the better contrast on it.
    /// Monochrome has no block, so the letter takes the style of its status
    /// label: only `Needs attention` stands out.
    pub(crate) fn block(self, state: SessionState, fill: Color) -> Style {
        if !self.colour {
            return self.status(state);
        }
        let known = self.palette.rgb(fill, Ground::Back);
        let white = known.map_or(DARK.contains(&fill), |rgb| ink(rgb) != Rgb::default());
        Style::new().fg(self.inks[usize::from(white)]).bg(fill)
    }

    /// A remote session's machine where it is plain text, in the small
    /// drawer's rows: bright black, or the default foreground once the host
    /// shows bright black unreadable, and no colour in monochrome.
    pub(crate) fn machine_text(self) -> Style {
        Style::new().fg(self.readable(BRIGHT_BLACK))
    }

    /// The small drawer's cue for sessions out of sight: bright black as
    /// [`Theme::machine_text`] is, or red and bold while one of them needs
    /// attention.
    pub(crate) fn cue(self, attention: bool) -> Style {
        let red = Style::new().fg(self.colour(Color::Red));
        let red = red.add_modifier(Modifier::BOLD);
        [self.machine_text(), red][usize::from(attention)]
    }

    /// The machine chip's style, `tui.theme.machine`: reversed in the
    /// default colours unless set otherwise, in monochrome too. On a row
    /// drawn `reversed`, the highlighted one, it is the other way about, so
    /// the chip stands apart from its row as it does on any other.
    pub(crate) fn machine(self, reversed: bool) -> Style {
        let flip = [Modifier::empty(), Modifier::REVERSED][usize::from(reversed)];
        let modifier = self.machine.add_modifier ^ flip;
        Style {
            add_modifier: modifier,
            ..self.machine
        }
    }

    /// `text`, the label of `state`, in its style, padded one space each
    /// side in the same style.
    pub(crate) fn label(self, state: SessionState, text: &str) -> Span<'static> {
        Span::styled(padded(text), self.status(state))
    }
}

/// Black and white: `direct`, in 24-bit colour, or the ANSI ones.
fn inks(direct: bool) -> [Color; 2] {
    let ansi = [Color::Black, Color::White];
    let rgb = [Color::Rgb(0, 0, 0), Color::Rgb(0xff, 0xff, 0xff)];
    [ansi, rgb][usize::from(direct)]
}

/// The widest a machine chip is drawn, its padding included
/// (sessions-drawer.md, "Large layout").
pub(crate) const CHIP_CELLS: usize = 16;

/// A remote session's machine, the relay `name`, as a chip (chrome.md, "The
/// machine chip"; #1474): padded one space each side, at most `room` cells
/// and never over [`CHIP_CELLS`], the name cut with `…`. None without room
/// for one cell of the name.
///
/// Only this draws text from a session or a relay as a styled run of its
/// own in the chrome: a title, a name or a note is drawn plain, or in its
/// session's colour, so none of them can look like a chip.
pub(crate) fn chip(name: &str, room: usize) -> Option<String> {
    let cells = room.min(CHIP_CELLS).checked_sub(2)?;
    let shown = climon2_monitor::truncate(name, cells);
    (!shown.is_empty()).then(|| padded(&shown))
}

/// The selected row's title in the style `set`, `drawer.selected`: bold and
/// italic alone. The title is the session's own text, and drawn reversed or
/// on a fill it would be a run apart from its row, as only the machine chip
/// may be (chrome.md, "The machine chip").
fn plain(set: Styled) -> Style {
    modified(Styled {
        inverted: false,
        ..set
    })
}

/// What `set` makes text besides its colour and what is behind it.
fn modified(set: Styled) -> Style {
    let styles = [
        (set.bold, Modifier::BOLD),
        (set.inverted, Modifier::REVERSED),
        (set.italic, Modifier::ITALIC),
    ];
    let on = styles.into_iter().filter(|(on, _)| *on);
    Style::new().add_modifier(on.fold(Modifier::empty(), |all, (_, one)| all | one))
}

/// A status label's text as drawn: one space each side.
pub(crate) fn padded(text: &str) -> String {
    format!(" {text} ")
}

/// Each state's setting, in the order of their IDs: `failed` serves
/// both ST-05 and ST-06.
fn ordered(status: StatusStyles) -> [Styled; STATES] {
    let StatusStyles {
        needs_attention,
        acknowledged,
        running,
        idle,
        failed,
        succeeded,
        starting,
        awaiting_resources,
        unavailable,
        disconnected,
        link_lost,
        on_hold,
        upgrade,
        link_disconnected,
        dialling,
        terminating,
        removing,
        relay_full,
        pair_again,
        no_transport,
    } = status;
    [
        needs_attention,
        acknowledged,
        running,
        idle,
        failed,
        failed,
        succeeded,
        starting,
        awaiting_resources,
        unavailable,
        disconnected,
        link_lost,
        on_hold,
        upgrade,
        link_disconnected,
        dialling,
        terminating,
        removing,
        relay_full,
        pair_again,
        no_transport,
    ]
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
    settings: Settings,
    theme: Theme,
}

/// How far a dialog's line is from the foreground toward the background.
const LINE: f64 = 0.35;

impl Colours {
    /// No host colour known yet, with the default labels, in monochrome as
    /// `no_color` says.
    #[cfg(test)]
    pub(crate) fn new(no_color: Option<&OsStr>) -> Self {
        Self::with(Settings::new(no_color))
    }

    /// No host colour known yet, with the labels `settings` give.
    pub(crate) fn with(settings: Settings) -> Self {
        Self {
            palette: Palette::default(),
            settings,
            theme: Theme::made(settings, &Palette::default()),
        }
    }

    /// The gray of every dialog's line (chrome.md, "Dialogs"): the default
    /// foreground moved 35% toward the background where the host reported
    /// both and takes 24-bit colour, bright black otherwise, and no colour
    /// in monochrome. Never a session's colour.
    pub(crate) fn dialog_line(&self) -> Color {
        let gray = self
            .faded(Color::Reset, LINE)
            .filter(|_| self.settings.direct);
        gray.unwrap_or_else(|| self.theme.colour(BRIGHT_BLACK))
    }

    /// A scroll bar's quiet track (chrome.md, "Scroll bars"): the
    /// background moved 30% toward the default foreground where the host
    /// reported both and takes 24-bit colour, bright black otherwise, and
    /// no colour in monochrome.
    pub(crate) fn track(&self) -> Color {
        let mixed = self.palette.fill(Color::Reset);
        let mixed = mixed.filter(|_| self.theme.colour && self.settings.direct);
        mixed.map_or_else(
            || self.theme.colour(BRIGHT_BLACK),
            |[r, g, b]| Color::Rgb(r, g, b),
        )
    }

    /// What darkens the cells behind a dialog (chrome.md, "The backdrop"):
    /// nothing in monochrome, or on a host that has not reported its
    /// colours or takes no 24-bit colour.
    pub(crate) fn backdrop(&self) -> Backdrop {
        if self.settings.colour && self.settings.direct {
            Backdrop::of(self.palette)
        } else {
            Backdrop::NONE
        }
    }

    /// A heading in a dialog's list (keys.md, "Key bindings screen"): bold
    /// bright white on a band between `tint`, the dialog's, and the
    /// highlight, or bold and underlined in monochrome, or on a host that
    /// has not reported its colours or takes no 24-bit colour.
    pub(crate) fn heading(&self, tint: Option<Color>) -> Style {
        let fills = self.settings.colour && self.settings.direct;
        let band = tint.filter(|_| fills);
        let band = band.and_then(|tint| self.palette.band(tint));
        let style = Style::new().bold();
        band.map_or(style.underlined(), |[r, g, b]| {
            style.fg(Color::White).bg(Color::Rgb(r, g, b))
        })
    }

    /// Keeps the colour a host reply reported, whenever it arrives.
    pub(crate) fn reply(&mut self, reply: Reply) {
        self.palette.keep(reply);
        self.theme = Theme::made(self.settings, &self.palette);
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

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::palette::Slot;

    fn style(colour: Color, modifier: Modifier) -> Style {
        Style::new().fg(colour).add_modifier(modifier)
    }

    /// A host that takes 24-bit colour and reported a foreground of 200 on
    /// black, green as `#00c864` and yellow as `#c86400`, with the default
    /// settings: its highlight is [`BRIGHT`].
    pub(crate) fn bright() -> Theme {
        Theme::made(direct(StatusStyles::default()), &answered())
    }

    /// Black moved 22% toward 200, and so [`bright`]'s fill behind
    /// `Running`, `#003c1e`.
    pub(crate) const BRIGHT: Color = Color::Rgb(44, 44, 44);
    pub(crate) const BRIGHT_RUNNING: Color = Color::Rgb(44, 91, 67);

    /// A host to draw a theme on.
    #[derive(Clone, Copy, Debug)]
    pub(crate) enum Host {
        /// It has said nothing of its colours, nor that it takes 24-bit
        /// colour.
        Silent,
        /// [`bright`]'s.
        Bright,
        /// [`Host::Bright`] with a bright black unreadable on its
        /// background.
        Unreadable,
        /// [`Host::Bright`] with `NO_COLOR` set.
        Monochrome,
    }

    /// The theme `config`, the text of a `config.toml`, makes on `host`.
    pub(crate) fn themed(config: &str, host: Host) -> Theme {
        let config = climon2_core::config::MonitorConfig::parse(config.as_bytes()).unwrap();
        let mono = matches!(host, Host::Monochrome).then_some(OsStr::new("1"));
        let direct = !matches!(host, Host::Silent);
        let direct = direct.then_some(OsStr::new("truecolor"));
        let mut palette = [Palette::default(), answered()][usize::from(direct.is_some())];
        if matches!(host, Host::Unreadable) {
            let slot = Slot::Index(8);
            palette.keep(Reply {
                slot,
                rgb: [0x30; 3],
            });
        }
        Theme::made(Settings::of(config.tui(), (mono, direct)), &palette)
    }

    fn answered() -> Palette {
        let mut palette = Palette::default();
        for (slot, rgb) in [
            (Slot::Foreground, [200; 3]),
            (Slot::Background, [0; 3]),
            (Slot::Index(2), [0, 200, 100]),
            (Slot::Index(3), [200, 100, 0]),
        ] {
            palette.keep(Reply { slot, rgb });
        }
        palette
    }

    /// DRW-12 (pure supplement, #1478): a block's letter is black or white,
    /// whichever contrasts better with its fill as the host reported it,
    /// and, where it did not, as the usual palettes have it; in 24-bit
    /// colour where the host takes it, so that a theme's own black does not
    /// replace it.
    #[test]
    fn drw_12_a_blocks_letter_is_black_or_white_by_contrast() {
        let running = SessionState::Running;
        let (black, white) = (Color::Black, Color::White);
        let unknown = Theme::new(None);
        for fill in crate::paint::ANSI {
            let dark = [0, 1, 4, 5, 8, 12].map(|at: usize| crate::paint::ANSI[at]);
            let ink = [black, white][usize::from(dark.contains(&fill))];
            let wanted = Style::new().fg(ink).bg(fill);
            assert_eq!(unknown.block(running, fill), wanted, "{fill:?}");
        }
        assert_eq!(unknown.block(running, Color::Rgb(0, 0, 90)).fg, Some(white));
        // A host whose red is pale and whose cyan is dark.
        let mut palette = Palette::default();
        for (slot, rgb) in [(1, [255, 200, 200]), (6, [0, 60, 60])] {
            let slot = Slot::Index(slot);
            palette.keep(Reply { slot, rgb });
        }
        let inks = |settings| {
            let theme = Theme::made(settings, &palette);
            [Color::Red, Color::Cyan].map(|fill| theme.block(running, fill).fg)
        };
        assert_eq!(inks(Settings::new(None)), [Some(black), Some(white)]);
        let exact = [Color::Rgb(0, 0, 0), Color::Rgb(255, 255, 255)];
        assert_eq!(inks(direct(StatusStyles::default())), exact.map(Some));
    }

    /// KEY-08 (pure supplement, #1501): a heading is bold bright white on
    /// a band halfway from the dialog's tint to the highlight, whatever
    /// made the tint, and bold and underlined where the host has not
    /// reported its colours or takes no 24-bit colour, and in monochrome.
    #[test]
    fn key_08_a_heading_is_on_a_band_or_underlined() {
        let colours = |settings, palette| Colours {
            palette,
            settings,
            theme: Theme::made(settings, &palette),
        };
        let taking = direct(StatusStyles::default());
        let host = colours(taking, answered());
        let band = |level: [u8; 3]| {
            let [r, g, b] = level;
            Style::new().fg(Color::White).bg(Color::Rgb(r, g, b)).bold()
        };
        // Black moved 8% toward 200 is 16, and 22% is 44.
        let auto = host.tint(Background::Auto);
        assert_eq!(host.heading(auto), band([30; 3]));
        let blue = Some(Color::Rgb(0, 0, 100));
        assert_eq!(host.heading(blue), band([22, 22, 72]));
        let underlined = Style::new().bold().underlined();
        let monochrome = Settings {
            colour: false,
            ..taking
        };
        for (plain, tint) in [
            (host.clone(), None),
            (host, Some(Color::Red)),
            (colours(taking, Palette::default()), blue),
            (colours(Settings::new(None), answered()), auto),
            (colours(monochrome, answered()), auto),
        ] {
            assert_eq!(plain.heading(tint), underlined);
        }
    }

    /// SET-01 (pure supplement, #1477): each highlight follows its own
    /// setting: brightened, `inverted` and `fill` ignored, where the host
    /// reported both default colours and takes 24-bit colour, and otherwise
    /// inverted, as it is with `brighten` off, over `fill` too; its other
    /// styles apply in both.
    #[test]
    fn set_01_the_highlights_brighten_where_the_host_allows_and_else_invert() {
        let mut tui = TuiSettings::default();
        let truecolor = Some(OsStr::new("truecolor"));
        let of = |tui: &TuiSettings, no_color, colorterm, palette: &Palette| {
            let settings = Settings::of(tui, (no_color, colorterm));
            let theme = Theme::made(settings, palette);
            (theme.drawer_highlight(), theme.palette_highlight())
        };
        let bright = Highlight::new(style(Color::Reset, Modifier::empty()), Some(answered()));
        let inverted = Highlight::new(style(Color::Reset, Modifier::REVERSED), None);
        let all = (bright, bright);
        assert_eq!(of(&tui, None, truecolor, &answered()), all);
        let mut half = Palette::default();
        half.keep(Reply {
            slot: Slot::Background,
            rgb: [0; 3],
        });
        let mono = Some(OsStr::new("1"));
        for (no_color, colorterm, palette) in [
            (None, None, answered()),
            (mono, truecolor, answered()),
            (None, truecolor, half),
            (None, truecolor, Palette::default()),
        ] {
            let shown = of(&tui, no_color, colorterm, &palette);
            assert_eq!(shown, (inverted, inverted), "{no_color:?} {colorterm:?}");
        }
        tui.theme.drawer.styles.highlight.brighten = false;
        tui.theme.drawer.styles.highlight.fill = true;
        tui.theme.palette.highlight = Styled {
            color: Setting::Ansi(8),
            bold: true,
            fill: true,
            ..tui.theme.palette.highlight
        };
        let gray = style(Color::DarkGray, Modifier::BOLD);
        let set = Highlight::new(gray, Some(answered()));
        let shown = of(&tui, None, truecolor, &answered());
        assert_eq!(shown, (inverted, set));
        // Bright black the host shows unreadable stays, as it is set.
        let mut unreadable = answered();
        unreadable.keep(Reply {
            slot: Slot::Index(8),
            rgb: [0x30; 3],
        });
        let set = Highlight::new(gray, Some(unreadable));
        let shown = of(&tui, None, truecolor, &unreadable);
        assert_eq!(shown, (inverted, set));
    }

    /// SET-01 (pure supplement, #1477): `brighten` on any style, here a
    /// label's, draws it on the brightened background in its colour, over
    /// `fill` and `inverted`; where that cannot be drawn `inverted` is used.
    #[test]
    fn set_01_a_label_set_to_brighten_is_not_inverted_while_it_is_drawn() {
        let mut status = StatusStyles::default();
        status.running.brighten = true;
        status.running.inverted = true;
        let running = |settings, palette: &Palette| {
            Theme::made(settings, palette).status(SessionState::Running)
        };
        let green = Style::new().fg(Color::Green);
        assert_eq!(running(direct(status), &answered()), green.bg(BRIGHT));
        let inverted = green.add_modifier(Modifier::REVERSED);
        assert_eq!(running(direct(status), &Palette::default()), inverted);
        status.running.inverted = false;
        assert_eq!(running(direct(status), &answered()), green.bg(BRIGHT));
        assert_eq!(running(direct(status), &Palette::default()), green);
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

    /// SET-01 and DRW-02 (pure supplement, #1476): `drawer.selected` gives a
    /// session without a colour its frame, bright black and bold by
    /// default, and the selected row's title its style but never a colour;
    /// monochrome drops the colour alone.
    #[test]
    fn set_01_the_selected_setting_colours_the_frame_and_styles_the_title() {
        let drawn = |settings| {
            let theme = Colours::with(settings).theme();
            let own = theme.frame(Some(Color::Cyan)).fg;
            (theme.frame(None).fg, own, theme.selected_title())
        };
        let bold = Style::new().add_modifier(Modifier::BOLD);
        let settings = Settings::new(None);
        let (gray, cyan) = (Some(Color::DarkGray), Some(Color::Cyan));
        assert_eq!(drawn(settings), (gray, cyan, bold));
        let mut tui = TuiSettings::default();
        let selected = &mut tui.theme.drawer.styles.selected;
        *selected = Styled {
            color: Setting::Ansi(1),
            bold: false,
            italic: true,
            ..*selected
        };
        let italic = Style::new().add_modifier(Modifier::ITALIC);
        let set = Settings::of(&tui, (None, None));
        assert_eq!(drawn(set), (Some(Color::Red), cyan, italic));
        let none = Some(Color::Reset);
        let set = Settings::of(&tui, (Some(OsStr::new("1")), None));
        assert_eq!(drawn(set), (none, none, italic));
    }

    /// STA-10 and SET-01 (pure supplement, #1474, #1476): however
    /// `drawer.selected` is set, the selected row's title, which the
    /// session writes, is never reversed nor on a fill, so it cannot pass
    /// for a machine's chip.
    #[test]
    fn sta_10_no_setting_draws_the_selected_title_as_a_run_apart() {
        for (inverted, fill, brighten) in [
            (true, false, false),
            (false, true, false),
            (false, false, true),
            (true, true, true),
        ] {
            let selected = Styled {
                color: Setting::Ansi(2),
                bold: true,
                inverted,
                italic: true,
                fill,
                brighten,
            };
            let settings = Settings {
                selected,
                ..direct(StatusStyles::default())
            };
            let bold = Style::new().add_modifier(Modifier::BOLD | Modifier::ITALIC);
            for palette in [answered(), Palette::default()] {
                let title = Theme::made(settings, &palette).selected_title();
                assert_eq!(title, bold, "{inverted} {fill} {brighten}");
            }
        }
    }

    /// CHR-11 and CHR-10 (pure supplement; chrome.md, "The backdrop"):
    /// cells darken only on a host that reported its colours and takes
    /// 24-bit colour, and never in monochrome.
    #[test]
    fn chr_11_the_backdrop_needs_the_hosts_colours_and_24_bit_colour() {
        let backdrop = |no_color: Option<&str>, colorterm: Option<&str>, replied: bool| {
            let host = (no_color.map(OsStr::new), colorterm.map(OsStr::new));
            let mut colours = Colours::with(Settings::of(&TuiSettings::default(), host));
            for slot in [Slot::Foreground, Slot::Background] {
                let rgb = [100; 3];
                if replied {
                    colours.reply(Reply { slot, rgb });
                }
            }
            colours.backdrop()
        };
        assert_ne!(backdrop(None, Some("truecolor"), true), Backdrop::NONE);
        for (no_color, colorterm, replied) in [
            (None, Some("truecolor"), false),
            (None, None, true),
            (Some("1"), Some("truecolor"), true),
        ] {
            let made = backdrop(no_color, colorterm, replied);
            assert_eq!(made, Backdrop::NONE, "{no_color:?} {colorterm:?}");
        }
    }

    /// CHR-11 (pure supplement; chrome.md, "Dialogs"): a dialog's line is
    /// the default foreground moved 35% into the background on a host that
    /// reported both and takes 24-bit colour, bright black on any other,
    /// and the default foreground in monochrome.
    #[test]
    fn chr_11_a_dialogs_line_is_the_foreground_35_percent_into_the_background() {
        let line = |no_color: Option<&str>, colorterm: Option<&str>, slots: &[Slot]| {
            let host = (no_color.map(OsStr::new), colorterm.map(OsStr::new));
            let mut colours = Colours::with(Settings::of(&TuiSettings::default(), host));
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

    /// #1497 (pure supplement; chrome.md, "Scroll bars"): a scroll bar's
    /// track is the background moved 30% toward the default foreground on a
    /// host that reported both and takes 24-bit colour, bright black on any
    /// other, and no colour in monochrome.
    #[test]
    fn a_scroll_bars_track_is_the_background_30_percent_into_the_foreground() {
        let track = |no_color: Option<&str>, colorterm: Option<&str>, slots: &[Slot]| {
            let host = (no_color.map(OsStr::new), colorterm.map(OsStr::new));
            let mut colours = Colours::with(Settings::of(&TuiSettings::default(), host));
            for slot in slots {
                let rgb = match slot {
                    Slot::Foreground => [200, 220, 240],
                    _ => [0, 20, 100],
                };
                colours.reply(Reply { slot: *slot, rgb });
            }
            colours.track()
        };
        let both = [Slot::Foreground, Slot::Background];
        let wanted = Color::Rgb(60, 80, 142);
        assert_eq!(track(None, Some("truecolor"), &both), wanted);
        for (colorterm, slots) in [
            (None, &both[..]),
            (Some("truecolor"), &both[..1]),
            (Some("truecolor"), &both[1..]),
            (Some("truecolor"), &[]),
        ] {
            let shown = track(None, colorterm, slots);
            assert_eq!(shown, Color::DarkGray, "{colorterm:?} {slots:?}");
        }
        assert_eq!(track(Some("1"), Some("truecolor"), &both), Color::Reset);
        assert_eq!(track(Some("1"), None, &[]), Color::Reset);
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

    /// STA-09 (pure supplement, #1473): each state's label takes the colour
    /// and style of the state table: only `Needs attention` is solid,
    /// `Running` green (its fill needs the host), `Idle`, both
    /// `Disconnected` labels, `Dialling`, `Pair again` and `No transport`
    /// white; every label is padded with one space on each side; nothing is
    /// dim.
    #[test]
    fn sta_09_each_state_has_its_colour_and_style() {
        let theme = Theme::new(None);
        let bold = Modifier::BOLD | Modifier::REVERSED;
        let plain = Modifier::empty();
        let white = Color::Gray;
        let wanted = [
            (Color::Yellow, bold),
            (Color::Cyan, plain),
            (Color::Green, plain),
            (white, plain),
            (Color::Red, plain),
            (Color::Red, plain),
            (Color::Green, plain),
            (Color::DarkGray, plain),
            (Color::DarkGray, plain),
            (Color::Red, plain),
            (white, plain),
            (Color::Red, plain),
            (Color::DarkGray, plain),
            (Color::Magenta, plain),
            (white, plain),
            (white, plain),
            (Color::Red, plain),
            (Color::DarkGray, plain),
            (Color::DarkGray, plain),
            (white, plain),
            (white, plain),
        ];
        for (state, (colour, modifier)) in SessionState::ALL.into_iter().zip(wanted) {
            assert_eq!(theme.status(state), style(colour, modifier), "{state:?}");
        }
        let running = theme.label(SessionState::Running, "Running");
        assert_eq!(
            running,
            Span::styled(" Running ", style(Color::Green, plain))
        );
        let failed = theme.label(SessionState::FailedExit, "Failed (exit 2)");
        assert_eq!(
            failed,
            Span::styled(" Failed (exit 2) ", style(Color::Red, plain))
        );
    }

    /// STA-10 (pure supplement, #1474): a chip is the machine's name padded
    /// one space each side, at most 16 cells and the room it has, its name
    /// cut with `…` and never through a wide or combining character; with
    /// no room for a cell of the name there is none.
    #[test]
    fn sta_10_a_chip_is_the_padded_name_cut_cell_safe() {
        use unicode_width::UnicodeWidthStr;
        assert_eq!(chip("laptop", 40).as_deref(), Some(" laptop "));
        assert_eq!(chip("laptop", 8).as_deref(), Some(" laptop "));
        assert_eq!(chip("laptop", 7).as_deref(), Some(" lapt… "));
        assert_eq!(chip("laptop", 3).as_deref(), Some(" … "));
        assert_eq!(chip("laptop", 2), None);
        assert_eq!(chip("", 40), None);
        let long = chip("a-machine-with-a-long-name", 40).unwrap();
        assert_eq!(long, " a-machine-wit… ");
        assert_eq!(long.width(), CHIP_CELLS);
        assert_eq!(chip("東京タワー", 9).as_deref(), Some(" 東京タ… "));
        assert_eq!(chip("東京タワー", 8).as_deref(), Some(" 東京… "));
        assert_eq!(
            chip("e\u{301}a\u{300}", 40).as_deref(),
            Some(" e\u{301}a\u{300} ")
        );
        assert_eq!(chip("e\u{301}a\u{300}b", 4).as_deref(), Some(" e\u{301}… "));
    }

    /// STA-10 and CHR-10 (pure supplement, #1474): the chip is reversed in
    /// the default colours, in monochrome too, and as `tui.theme.machine`
    /// sets it; on a reversed row it is the other way about, so it stands
    /// apart from its row either way.
    #[test]
    fn sta_10_the_chip_is_reversed_unless_set_and_stands_apart_on_a_reversed_row() {
        let reversed = Modifier::REVERSED;
        for no_color in [None, Some(OsStr::new("1"))] {
            let theme = Theme::new(no_color);
            assert_eq!(theme.machine(false), style(Color::Reset, reversed));
            assert_eq!(theme.machine(true), style(Color::Reset, Modifier::empty()));
        }
        let config = b"[tui.theme.machine]\ncolor = \"cyan\"\nbold = true\ninverted = false\n";
        let config = climon2_core::config::MonitorConfig::parse(config).unwrap();
        let tui = config.tui();
        let set = |no_color: Option<&str>| {
            let host = (no_color.map(OsStr::new), None);
            Theme::made(Settings::of(tui, host), &Palette::default())
        };
        assert_eq!(set(None).machine(false), style(Color::Cyan, Modifier::BOLD));
        assert_eq!(
            set(None).machine(true),
            style(Color::Cyan, Modifier::BOLD | reversed)
        );
        assert_eq!(
            set(Some("1")).machine(false),
            style(Color::Reset, Modifier::BOLD)
        );
        // In the small drawer the machine is plain text: bright black, the
        // default foreground where that is unreadable, no colour in
        // monochrome.
        let plain = |theme: Theme| theme.machine_text();
        assert_eq!(plain(Theme::new(None)), Style::new().fg(Color::DarkGray));
        let muted = Theme::made(Settings::new(None), &palette(0x30));
        assert_eq!(plain(muted), Style::new().fg(Color::Reset));
        assert_eq!(muted.cue(false), Style::new().fg(Color::Reset));
        let mono = Theme::new(Some(OsStr::new("1")));
        assert_eq!(plain(mono), Style::new().fg(Color::Reset));
    }

    /// A host that takes 24-bit colour, with `status` as the labels'
    /// settings.
    fn direct(status: StatusStyles) -> Settings {
        Settings {
            direct: true,
            status,
            ..Settings::new(None)
        }
    }

    /// A host that reported a black background, green as `#00c864` and
    /// bright black as `#303030`, unreadable on it.
    fn reported() -> Palette {
        let mut palette = palette(0x30);
        palette.keep(Reply {
            slot: Slot::Index(2),
            rgb: [0, 200, 100],
        });
        palette
    }

    /// STA-09 (pure supplement, #1473): `Running` is green on its colour
    /// mixed 30% into the background where the host reported both and takes
    /// 24-bit colour; without the replies, without 24-bit colour, or in
    /// monochrome it has no fill; an inverted label never has one.
    #[test]
    fn sta_09_running_is_filled_only_where_the_host_allows() {
        let running = |settings, palette: &Palette| {
            Theme::made(settings, palette).status(SessionState::Running)
        };
        let green = Style::new().fg(Color::Green);
        let filled = green.bg(Color::Rgb(0, 60, 30));
        let defaults = StatusStyles::default();
        assert_eq!(running(direct(defaults), &reported()), filled);
        assert_eq!(running(direct(defaults), &Palette::default()), green);
        assert_eq!(running(Settings::new(None), &reported()), green);
        let mono = Settings {
            colour: false,
            ..direct(defaults)
        };
        assert_eq!(running(mono, &reported()), Style::new().fg(Color::Reset));
        let mut inverted = defaults;
        inverted.running.inverted = true;
        assert_eq!(
            running(direct(inverted), &reported()),
            green.add_modifier(Modifier::REVERSED)
        );
    }

    /// STA-09 (pure supplement, #1473): each label takes its setting's
    /// colour, bold, inverted, italic and fill, a missing field its
    /// default; a fill on a colour whose RGB value the host gave none is
    /// left out.
    #[test]
    fn sta_09_the_settings_change_each_label() {
        let mut status = StatusStyles {
            failed: Styled {
                color: Setting::Rgb(200, 0, 0),
                bold: true,
                inverted: false,
                italic: true,
                fill: true,
                brighten: false,
            },
            ..StatusStyles::default()
        };
        status.idle.fill = true;
        status.needs_attention.inverted = false;
        let theme = Theme::made(direct(status), &reported());
        let failed = Style::new()
            .fg(Color::Rgb(200, 0, 0))
            .bg(Color::Rgb(60, 0, 0))
            .add_modifier(Modifier::BOLD | Modifier::ITALIC);
        assert_eq!(theme.status(SessionState::FailedExit), failed);
        assert_eq!(theme.status(SessionState::FailedSignal), failed);
        assert_eq!(
            theme.status(SessionState::Idle),
            style(Color::Gray, Modifier::empty()),
            "white is unknown"
        );
        assert_eq!(
            theme.status(SessionState::NeedsAttention),
            style(Color::Yellow, Modifier::BOLD)
        );
        let label = theme.label(SessionState::FailedExit, "Failed (exit 2)");
        assert_eq!(label, Span::styled(" Failed (exit 2) ", failed));
    }

    /// STA-09, CHR-11 (pure supplement, #1509): Windows Terminal, which sets
    /// `WT_SESSION` and no `COLORTERM`, takes 24-bit colour; whatever
    /// `COLORTERM` says stands, and no other variable counts.
    #[test]
    fn sta_09_windows_terminal_takes_24_bit_colour() {
        for (set, wanted) in [
            (&[("WT_SESSION", "8f1c")][..], true),
            (&[("WT_SESSION", "8f1c"), ("COLORTERM", "")], false),
            (&[("WT_SESSION", "8f1c"), ("COLORTERM", "256")], false),
            (&[("COLORTERM", "24bit")], true),
            (&[("WT_SESSION", "")], false),
            (&[("WT_PROFILE_ID", "8f1c")], false),
            (&[], false),
        ] {
            let said = super::colorterm(|name| {
                let found = set.iter().find(|(each, _)| *each == name);
                found.map(|(_, value)| value.into())
            });
            let settings = Settings::of(&TuiSettings::default(), (None, said.as_deref()));
            assert_eq!(settings.direct, wanted, "{set:?}");
        }
    }

    /// COLORTERM says the host takes 24-bit colour only as `truecolor` or
    /// `24bit`; `tui.color = "never"` is monochrome as `NO_COLOR` is.
    #[test]
    fn the_settings_read_colorterm_and_the_color_setting() {
        let tui = TuiSettings::default();
        for (colorterm, wanted) in [
            (Some("truecolor"), true),
            (Some("24bit"), true),
            (Some("TRUECOLOR"), false),
            (Some("256"), false),
            (Some(""), false),
            (None, false),
        ] {
            let settings = Settings::of(&tui, (None, colorterm.map(OsStr::new)));
            assert_eq!(settings.direct, wanted, "{colorterm:?}");
            assert!(settings.colour);
        }
        let never = TuiSettings {
            color: climon2_core::config::tui::ColorSetting::Never,
            ..TuiSettings::default()
        };
        assert!(!Settings::of(&never, (None, None)).colour);
        let no_color = Settings::of(&tui, (Some(OsStr::new("1")), None));
        assert!(!no_color.colour);
        let mut status = StatusStyles::default();
        status.running.bold = true;
        let mut bold = TuiSettings::default();
        bold.theme.status = status;
        assert_eq!(Settings::of(&bold, (None, None)).status, status);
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
        for state in [SessionState::Starting, SessionState::RelayFull] {
            let fg = colours.theme().status(state).fg;
            assert_eq!(fg, Some(Color::Reset), "{state:?}");
        }
        let theme = colours.theme();
        assert_eq!(theme.status(SessionState::LinkLost).fg, Some(Color::Red));
        for white in [
            SessionState::Idle,
            SessionState::Disconnected,
            SessionState::LinkDisconnected,
            SessionState::PairAgain,
            SessionState::NoTransport,
        ] {
            assert_eq!(theme.status(white).fg, Some(Color::Gray), "{white:?}");
        }
        colours.reply(index([0x80; 3]));
        assert_eq!(starting(&colours), Some(Color::DarkGray), "readable");
    }

    /// CHR-09 (pure supplement, #1473): the contrast check covers a label
    /// only while its colour is its default: `disconnected` set to bright
    /// black stays bright black on a host where bright black is unreadable,
    /// while `starting`, bright black by default, takes the default
    /// foreground.
    #[test]
    fn chr_09_a_label_set_to_bright_black_is_not_checked() {
        let mut status = StatusStyles::default();
        status.disconnected.color = Setting::Ansi(8);
        status.starting.bold = true;
        let theme = Theme::made(direct(status), &reported());
        let fg = |state| theme.status(state).fg;
        assert_eq!(fg(SessionState::Disconnected), Some(Color::DarkGray));
        assert_eq!(fg(SessionState::Starting), Some(Color::Reset));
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
        mono = Theme::made(Settings::new(Some(OsStr::new("1"))), &palette(0x30));
        assert_eq!(mono.status(SessionState::Starting).fg, Some(Color::Reset));
        let empty = Theme::new(Some(OsStr::new("")));
        assert_eq!(empty.colour(Color::Yellow), Color::Yellow);
        assert_eq!(empty, Theme::new(None));
    }
}
