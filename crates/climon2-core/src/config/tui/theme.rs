//! `tui.theme`: a colour and the true-or-false styles `bold`, `inverted`
//! and `italic` for each session status and each element, a border colour
//! for each toast kind, and the drawers' background with chrome off. A
//! missing field takes its default, field by field.
use super::{Section, built};
use toml::Value;

/// A colour the theme can name.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Color {
    /// The terminal's own text colour.
    Default,
    /// One of the 16 ANSI colours, 0 to 15, which follow the terminal's
    /// theme: `black` is 0 and `bright-white` 15.
    Ansi(u8),
    /// `"color(N)"`: a 256-colour index.
    Indexed(u8),
    /// `"#rrggbb"`.
    Rgb(u8, u8, u8),
}

const ANSI: [&str; 8] = [
    "black", "red", "green", "yellow", "blue", "magenta", "cyan", "white",
];

impl Color {
    /// The colour `text` names, if it names one.
    fn named(text: &str) -> Option<Self> {
        match text {
            "default" => Some(Self::Default),
            _ => text
                .strip_prefix("color(")
                .and_then(|rest| rest.strip_suffix(')'))
                .map(|index| decimal(index).map(Self::Indexed))
                .or_else(|| text.strip_prefix('#').map(rgb))
                .unwrap_or_else(|| ansi(text)),
        }
    }

    /// The colour at `name` in `section`, `default` when it is missing.
    fn read(section: &Section<'_>, name: &str, default: Self) -> Result<Self, String> {
        section.get(name).map_or(Ok(default), |value| {
            value
                .as_str()
                .and_then(Self::named)
                .ok_or_else(|| not_a_colour(section, name, value))
        })
    }
}

fn not_a_colour(section: &Section<'_>, name: &str, value: &Value) -> String {
    format!("{} is not a colour: {value}", section.path(name))
}

/// A whole number from 0 to 255 written without leading zeros.
fn decimal(text: &str) -> Option<u8> {
    let canonical =
        text.bytes().all(|digit| digit.is_ascii_digit()) && (text == "0" || !text.starts_with('0'));
    text.parse().ok().filter(|_| canonical)
}

/// One of the 16 ANSI colours by name, `bright-` adding 8.
fn ansi(text: &str) -> Option<Color> {
    let (bright, name) = text
        .strip_prefix("bright-")
        .map_or((0, text), |name| (8, name));
    ANSI.iter()
        .position(|ansi| *ansi == name)
        .and_then(|index| u8::try_from(index).ok())
        .map(|index| Color::Ansi(bright + index))
}

/// Six hex digits, in either case.
fn rgb(hex: &str) -> Option<Color> {
    let digits = hex.len() == 6 && hex.bytes().all(|digit| digit.is_ascii_hexdigit());
    let byte = |at: usize| {
        hex.get(at..at + 2)
            .and_then(|pair| u8::from_str_radix(pair, 16).ok())
    };
    match (digits, byte(0), byte(2), byte(4)) {
        (true, Some(red), Some(green), Some(blue)) => Some(Color::Rgb(red, green, blue)),
        _ => None,
    }
}

/// A colour and the true-or-false styles.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Style {
    pub color: Color,
    pub bold: bool,
    pub inverted: bool,
    pub italic: bool,
}

impl Style {
    const fn plain(color: Color) -> Self {
        Self {
            color,
            bold: false,
            inverted: false,
            italic: false,
        }
    }

    const fn inverted(color: Color) -> Self {
        Self {
            inverted: true,
            ..Self::plain(color)
        }
    }

    /// The style at `name` in `section`, each missing field from `default`.
    fn read(section: &Section<'_>, name: &str, default: Self) -> Result<Self, String> {
        section.within(name, |style| {
            let flag =
                |name, field: &mut bool| style.boolean(name, *field).map(|value| *field = value);
            built(
                default,
                &[
                    &|s| Color::read(style, "color", s.color).map(|color| s.color = color),
                    &|s| flag("bold", &mut s.bold),
                    &|s| flag("inverted", &mut s.inverted),
                    &|s| flag("italic", &mut s.italic),
                ],
            )
        })
    }
}

/// A group of styles under one table, each with its default; the first
/// field that is wrong is the error.
macro_rules! styles {
    ($(#[$doc:meta])* $group:ident { $($field:ident: $default:expr,)* }) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, Eq, PartialEq)]
        pub struct $group {
            $(pub $field: Style,)*
        }

        impl Default for $group {
            fn default() -> Self {
                Self { $($field: $default,)* }
            }
        }

        impl $group {
            fn read(section: &Section<'_>) -> Result<Self, String> {
                let defaults = Self::default();
                Ok(Self {
                    $($field: Style::read(
                        section,
                        stringify!($field).trim_start_matches("r#"),
                        defaults.$field,
                    )?,)*
                })
            }
        }
    };
}

const YELLOW: Color = Color::Ansi(3);
const RED: Color = Color::Ansi(1);
const GREEN: Color = Color::Ansi(2);
const BLUE: Color = Color::Ansi(4);
const MAGENTA: Color = Color::Ansi(5);
const CYAN: Color = Color::Ansi(6);
const BRIGHT_BLACK: Color = Color::Ansi(8);

styles!(
    /// `theme.status`: each session status's style.
    StatusStyles {
        needs_attention: Style { bold: true, ..Style::inverted(YELLOW) },
        acknowledged: Style::inverted(CYAN),
        running: Style::inverted(BLUE),
        idle: Style::inverted(Color::Default),
        failed: Style::plain(RED),
        succeeded: Style::plain(GREEN),
        starting: Style::plain(BRIGHT_BLACK),
        awaiting_resources: Style::plain(BRIGHT_BLACK),
        unavailable: Style::plain(RED),
        disconnected: Style::plain(BRIGHT_BLACK),
        link_lost: Style::plain(RED),
        on_hold: Style::plain(BRIGHT_BLACK),
        upgrade: Style::plain(MAGENTA),
        link_disconnected: Style::plain(BRIGHT_BLACK),
        dialling: Style::plain(CYAN),
        terminating: Style::plain(RED),
        removing: Style::plain(BRIGHT_BLACK),
        relay_full: Style::plain(BRIGHT_BLACK),
        pair_again: Style::plain(BRIGHT_BLACK),
    }
);

styles!(
    /// `theme.drawer`'s styles: the sessions list's highlighted row, the
    /// selected session, titles and separators.
    DrawerStyles {
        highlight: Style::inverted(Color::Default),
        selected: Style { bold: true, ..Style::plain(MAGENTA) },
        title: Style { bold: true, ..Style::plain(Color::Default) },
        separator: Style::plain(BRIGHT_BLACK),
    }
);

styles!(
    /// `theme.palette`: the command palette.
    PaletteTheme {
        r#match: Style { bold: true, ..Style::plain(YELLOW) },
        highlight: Style::inverted(Color::Default),
        keys: Style::plain(Color::Default),
        unavailable: Style { italic: true, ..Style::plain(Color::Default) },
    }
);

styles!(
    /// `theme.bar`: the status bar's slots.
    BarTheme {
        control: Style::plain(Color::Default),
        mode: Style::plain(CYAN),
        error: Style::plain(RED),
    }
);

/// `theme.toast`: the border colour of each toast kind the theme sets.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ToastColors {
    pub copy: Color,
    pub overflow: Color,
    pub notice: Color,
    pub hint: Color,
}

impl Default for ToastColors {
    fn default() -> Self {
        Self {
            copy: CYAN,
            overflow: BRIGHT_BLACK,
            notice: BRIGHT_BLACK,
            hint: MAGENTA,
        }
    }
}

impl ToastColors {
    fn read(toast: &Section<'_>) -> Result<Self, String> {
        let border = |name, field: &mut Color| {
            let color = toast.within(name, |kind| Color::read(kind, "color", *field));
            color.map(|color| *field = color)
        };
        built(
            Self::default(),
            &[
                &|s| border("copy", &mut s.copy),
                &|s| border("overflow", &mut s.overflow),
                &|s| border("notice", &mut s.notice),
                &|s| border("hint", &mut s.hint),
            ],
        )
    }
}

/// `theme.drawer.background`: the drawers' tint with chrome off.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Default)]
pub enum Background {
    /// The terminal's background blended slightly toward its text colour.
    #[default]
    Auto,
    /// A colour; `Color::Default` draws no tint.
    Color(Color),
}

impl Background {
    fn read(drawer: &Section<'_>) -> Result<Self, String> {
        match drawer.get("background") {
            None => Ok(Self::Auto),
            Some(Value::String(text)) if text == "auto" => Ok(Self::Auto),
            Some(_) => Color::read(drawer, "background", Color::Default).map(Self::Color),
        }
    }
}

/// `theme.drawer`.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct DrawerTheme {
    pub styles: DrawerStyles,
    pub background: Background,
}

/// `tui.theme`.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Theme {
    pub status: StatusStyles,
    pub toast: ToastColors,
    pub drawer: DrawerTheme,
    pub palette: PaletteTheme,
    pub bar: BarTheme,
}

impl Theme {
    pub(super) fn read(theme: &Section<'_>) -> Result<Self, String> {
        built(
            Self::default(),
            &[
                &|s| {
                    theme
                        .within("status", StatusStyles::read)
                        .map(|v| s.status = v)
                },
                &|s| {
                    theme
                        .within("toast", ToastColors::read)
                        .map(|v| s.toast = v)
                },
                &|s| {
                    theme
                        .within("drawer", DrawerStyles::read)
                        .map(|v| s.drawer.styles = v)
                },
                &|s| {
                    let background = theme.within("drawer", Background::read);
                    background.map(|background| s.drawer.background = background)
                },
                &|s| {
                    theme
                        .within("palette", PaletteTheme::read)
                        .map(|v| s.palette = v)
                },
                &|s| theme.within("bar", BarTheme::read).map(|v| s.bar = v),
            ],
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_are_named_exactly() {
        for (text, expected) in [
            ("default", Some(Color::Default)),
            ("black", Some(Color::Ansi(0))),
            ("white", Some(Color::Ansi(7))),
            ("bright-black", Some(Color::Ansi(8))),
            ("bright-white", Some(Color::Ansi(15))),
            ("bright-cyan", Some(Color::Ansi(14))),
            ("color(0)", Some(Color::Indexed(0))),
            ("color(255)", Some(Color::Indexed(255))),
            ("color(17)", Some(Color::Indexed(17))),
            ("#00ff7F", Some(Color::Rgb(0, 255, 127))),
            ("#ABCDEF", Some(Color::Rgb(0xab, 0xcd, 0xef))),
            ("Red", None),
            ("bright-", None),
            ("bright-default", None),
            ("brightblack", None),
            ("blu", None),
            ("color(256)", None),
            ("color(01)", None),
            ("color(-1)", None),
            ("color( 1)", None),
            ("color()", None),
            ("Color(1)", None),
            ("#fff", None),
            ("#ggggggg", None),
            ("#gggggg", None),
            ("#1234567", None),
            ("#+12345", None),
            ("#ééé", None),
            ("", None),
        ] {
            assert_eq!(Color::named(text), expected, "{text}");
        }
    }
}
