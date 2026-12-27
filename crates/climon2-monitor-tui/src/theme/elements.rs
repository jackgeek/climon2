//! The elements `tui.theme` styles one by one (#2054; docs/tui/colours.md,
//! "Other elements"): the drawer's title and separators, the command
//! palette's matched letters, keys and unavailable commands, and the
//! header's control, key-mode and error slots. Each follows the rules a status label does: the
//! contrast check only for a colour left at its default, a fill only where
//! the host allows it, no colour in monochrome. Pure.
use super::{Palette, Styled, Theme, TuiSettings};
use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Color, Modifier, Style},
};

/// One `T` for each element.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) struct Elements<T> {
    /// `drawer.title`.
    title: T,
    /// `drawer.separator`.
    separator: T,
    /// `palette.match`.
    matched: T,
    /// `palette.keys`.
    keys: T,
    /// `palette.unavailable`.
    unavailable: T,
    /// `bar.control`.
    control: T,
    /// `bar.mode`.
    mode: T,
    /// `bar.error`.
    error: T,
}

impl Elements<Styled> {
    /// The styles `tui` sets.
    pub(super) fn of(tui: &TuiSettings) -> Self {
        let (drawer, palette) = (tui.theme.drawer.styles, tui.theme.palette);
        let bar = tui.theme.bar;
        Self {
            title: drawer.title,
            separator: drawer.separator,
            matched: palette.r#match,
            keys: palette.keys,
            unavailable: palette.unavailable,
            control: bar.control,
            mode: bar.mode,
            error: bar.error,
        }
    }

    /// The styles as `theme` draws them, with a fill only where `fills`,
    /// the host's colours, may be drawn.
    pub(super) fn drawn(self, theme: Theme, fills: Option<&Palette>) -> Elements<Style> {
        let default = Elements::of(&TuiSettings::default());
        let alone = |set, default| theme.drawn((set, default), fills);
        let over = |set, default| uncoloured(alone(set, default));
        Elements {
            title: alone(self.title, default.title),
            separator: alone(self.separator, default.separator),
            matched: over(self.matched, default.matched),
            keys: over(self.keys, default.keys),
            unavailable: over(self.unavailable, default.unavailable),
            control: over(self.control, default.control),
            mode: over(self.mode, default.mode),
            error: over(self.error, default.error),
        }
    }
}

/// `style` for text on a row that has a style of its own: the default
/// colour, which monochrome draws everything in, is the row's.
fn uncoloured(style: Style) -> Style {
    let fg = style.fg.filter(|colour| *colour != Color::Reset);
    Style { fg, ..style }
}

impl Theme {
    /// The title of the sessions list, the large drawer.
    pub(crate) fn drawer_title(self) -> Style {
        self.elements.title
    }

    /// A separator line of the small drawer: bright black, or the default
    /// foreground once the host shows bright black unreadable, unless set
    /// (chrome.md, "The contrast check").
    pub(crate) fn separator(self) -> Style {
        self.elements.separator
    }

    /// The letters a search of commands matched, over their row's style.
    pub(crate) fn palette_match(self) -> Style {
        self.elements.matched
    }

    /// A command's keys in the command palette, over their row's style.
    pub(crate) fn palette_keys(self) -> Style {
        self.elements.keys
    }

    /// A command that cannot run now and its reason, over their row's style.
    pub(crate) fn palette_unavailable(self) -> Style {
        self.elements.unavailable
    }

    /// The header's control slot, over its row's style.
    pub(crate) fn control(self) -> Style {
        self.elements.control
    }

    /// The header's key mode, over its row's style: cyan unless set.
    pub(crate) fn mode(self) -> Style {
        self.elements.mode
    }

    /// The session's own error in the header, over its row's style: red
    /// unless set.
    pub(crate) fn error(self) -> Style {
        self.elements.error
    }
}

/// Draws the cells of `area` in `style` over the style they have. An
/// inverted style turns a cell the other way about, so that on a reversed
/// row it still stands apart, as the machine chip does.
pub(crate) fn lay(buffer: &mut Buffer, area: Rect, style: Style) {
    for position in area.intersection(buffer.area).positions() {
        let cell = &mut buffer[position];
        let turned = cell.modifier & style.add_modifier & Modifier::REVERSED;
        cell.set_style(style).modifier.remove(turned);
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{BRIGHT, Host, themed};
    use super::*;

    /// Every element set to `style`.
    fn all(style: &str) -> String {
        format!(
            "[tui.theme.drawer]\ntitle = {style}\nseparator = {style}\n\
             [tui.theme.palette]\nmatch = {style}\nkeys = {style}\nunavailable = {style}\n\
             [tui.theme.bar]\ncontrol = {style}\nmode = {style}\nerror = {style}\n"
        )
    }

    fn drawn(config: &str, host: Host) -> [Style; 8] {
        let theme = themed(config, host);
        [
            theme.drawer_title(),
            theme.separator(),
            theme.palette_match(),
            theme.palette_keys(),
            theme.palette_unavailable(),
            theme.control(),
            theme.mode(),
            theme.error(),
        ]
    }

    /// CHR-09, CHR-10 and SET-01 (pure supplement, #2054): with nothing set
    /// each element is drawn as it was before its setting was read: the
    /// title bold, the separator bright black or, where that is unreadable,
    /// in the default foreground, the matched letters bold yellow, an
    /// unavailable command italic, the keys and the control slot in their
    /// row's own style, the key mode cyan and an error red. Monochrome drops
    /// the colours alone.
    #[test]
    fn set_01_the_elements_keep_their_look_with_nothing_set() {
        let (new, reset) = (Style::new(), Style::new().fg(Color::Reset));
        let wanted = |line, [letters, mode, error]: [Style; 3]| {
            let (title, rule) = (reset.bold(), reset.fg(line));
            let (letters, unavailable) = (letters.bold(), new.italic());
            [title, rule, letters, new, unavailable, new, mode, error]
        };
        let colours = [Color::Yellow, Color::Cyan, Color::Red].map(|colour| new.fg(colour));
        let gray = Color::DarkGray;
        assert_eq!(drawn("", Host::Silent), wanted(gray, colours));
        assert_eq!(drawn("", Host::Bright), wanted(gray, colours));
        assert_eq!(drawn("", Host::Unreadable), wanted(Color::Reset, colours));
        assert_eq!(drawn("", Host::Monochrome), wanted(Color::Reset, [new; 3]));
    }

    /// SET-01, CHR-09 and CHR-10 (pure supplement, #2054): set, each element
    /// takes its colour and styles. A fill and `brighten` are drawn only
    /// where the host allows, `inverted` where `brighten` is not; monochrome
    /// keeps all but the colours; and bright black set for any element but
    /// the separator, whose default it is, is never checked.
    #[test]
    fn set_01_each_element_takes_its_setting() {
        let green = Style::new().fg(Color::Green);
        let filled = all("{ color = \"green\", bold = true, italic = true, fill = true }");
        let styled = green.bold().italic();
        let shown = drawn(&filled, Host::Bright);
        // The matched letters and the title were bold, and an unavailable
        // command italic, already.
        assert_eq!(shown, [styled.bg(Color::Rgb(0, 60, 30)); 8]);
        assert_eq!(drawn(&filled, Host::Silent), [styled; 8]);
        for (at, style) in drawn(&filled, Host::Monochrome).into_iter().enumerate() {
            let fg = [Some(Color::Reset), None][usize::from(at > 1)];
            assert_eq!(style, Style { fg, ..styled }, "{at}");
        }
        let brightened = all(
            "{ color = \"green\", bold = false, italic = false, brighten = true, inverted = true }",
        );
        assert_eq!(drawn(&brightened, Host::Bright), [green.bg(BRIGHT); 8]);
        assert_eq!(drawn(&brightened, Host::Silent), [green.reversed(); 8]);
        let gray = all("{ color = \"bright-black\" }");
        let colours = drawn(&gray, Host::Unreadable).map(|style| style.fg.unwrap());
        let mut wanted = [Color::DarkGray; 8];
        wanted[1] = Color::Reset;
        assert_eq!(colours, wanted);
    }

    /// SET-01 (pure supplement, #2054): a style laid over a row keeps what
    /// the row has and it does not set; an inverted one is the other way
    /// about from the row, reversed or not; nothing outside changes.
    #[test]
    fn set_01_an_inverted_style_stands_apart_from_its_row() {
        let row = Rect::new(0, 0, 3, 1);
        for (reversed, turned) in [(false, true), (true, false)] {
            let base = Style::new().fg(Color::Blue).italic();
            let base = [base, base.reversed()][usize::from(reversed)];
            let mut buffer = Buffer::empty(row);
            buffer.set_style(row, base);
            let resting = buffer[(0, 0)].clone();
            lay(&mut buffer, Rect::new(1, 0, 1, 1), Style::new().bold());
            lay(&mut buffer, Rect::new(2, 0, 9, 1), Style::new().reversed());
            assert_eq!(buffer[(0, 0)], resting);
            let bold = resting.modifier | Modifier::BOLD;
            assert_eq!(
                (buffer[(1, 0)].fg, buffer[(1, 0)].modifier),
                (Color::Blue, bold)
            );
            let last = &buffer[(2, 0)];
            assert_eq!(last.modifier.contains(Modifier::REVERSED), turned);
            assert!(last.modifier.contains(Modifier::ITALIC));
        }
    }
}
