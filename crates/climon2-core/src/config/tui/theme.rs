//! `tui.theme`: a colour and the true-or-false styles `bold`, `inverted`,
//! `italic`, `fill` and `brighten` for each session status and each element, a border
//! colour for each toast kind, and the drawers' background with chrome off. A
//! missing field takes its default, field by field.
use super::{Section, built};
use serde_json::{Map, json};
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

impl Color {
    /// The colour's name as the file writes it.
    pub(super) fn name(self) -> String {
        match self {
            Self::Default => "default".to_owned(),
            Self::Ansi(index) => ansi_name(index),
            Self::Indexed(index) => format!("color({index})"),
            Self::Rgb(red, green, blue) => format!("#{red:02x}{green:02x}{blue:02x}"),
        }
    }
}

/// The name of ANSI colour `index`, `bright-` for 8 and above.
fn ansi_name(index: u8) -> String {
    let bright = if index >= 8 { "bright-" } else { "" };
    format!("{bright}{}", ANSI[usize::from(index % 8)])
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
    /// The text on its colour mixed into the terminal's background: a
    /// quiet fill. `inverted` wins over it (docs/tui/colours.md, "Fill and
    /// brighten").
    pub fill: bool,
    /// The cells on the terminal's background brightened toward its text
    /// colour, every character keeping its own. `inverted` is ignored while
    /// it is drawn, and drawn where it cannot be.
    pub brighten: bool,
}

impl Style {
    const fn plain(color: Color) -> Self {
        Self {
            color,
            bold: false,
            inverted: false,
            italic: false,
            fill: false,
            brighten: false,
        }
    }

    const fn inverted(color: Color) -> Self {
        Self {
            inverted: true,
            ..Self::plain(color)
        }
    }

    /// The highlight: brightened, or inverted where that cannot be drawn.
    const fn brightened(color: Color) -> Self {
        Self {
            brighten: true,
            ..Self::inverted(color)
        }
    }

    /// Whether the quiet fill is drawn where the host allows it: `fill`
    /// is on and `inverted`, which wins over it, is off.
    pub const fn fills(self) -> bool {
        self.fill && !self.inverted
    }

    const fn filled(color: Color) -> Self {
        Self {
            fill: true,
            ..Self::plain(color)
        }
    }

    fn report(self) -> serde_json::Value {
        let Self {
            color,
            bold,
            inverted,
            italic,
            fill,
            brighten,
        } = self;
        json!({
            "color": color.name(),
            "bold": bold,
            "inverted": inverted,
            "italic": italic,
            "fill": fill,
            "brighten": brighten,
        })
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
                    &|s| flag("fill", &mut s.fill),
                    &|s| flag("brighten", &mut s.brighten),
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
            /// Each style by its name in the file.
            fn report(self) -> Map<String, serde_json::Value> {
                let Self { $($field,)* } = self;
                let mut styles = Map::new();
                $(styles.insert(
                    stringify!($field).trim_start_matches("r#").to_owned(),
                    $field.report(),
                );)*
                styles
            }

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
const MAGENTA: Color = Color::Ansi(5);
const CYAN: Color = Color::Ansi(6);
const WHITE: Color = Color::Ansi(7);
const BRIGHT_BLACK: Color = Color::Ansi(8);

styles!(
    /// `theme.status`: each session status's style.
    StatusStyles {
        needs_attention: Style { bold: true, ..Style::inverted(YELLOW) },
        acknowledged: Style::plain(CYAN),
        running: Style::filled(GREEN),
        idle: Style::plain(WHITE),
        failed: Style::plain(RED),
        succeeded: Style::plain(GREEN),
        starting: Style::plain(BRIGHT_BLACK),
        awaiting_resources: Style::plain(BRIGHT_BLACK),
        unavailable: Style::plain(RED),
        disconnected: Style::plain(WHITE),
        link_lost: Style::plain(RED),
        on_hold: Style::plain(BRIGHT_BLACK),
        upgrade: Style::plain(MAGENTA),
        link_disconnected: Style::plain(WHITE),
        dialling: Style::plain(WHITE),
        terminating: Style::plain(RED),
        removing: Style::plain(BRIGHT_BLACK),
        relay_full: Style::plain(BRIGHT_BLACK),
        pair_again: Style::plain(WHITE),
        no_transport: Style::plain(WHITE),
    }
);

styles!(
    /// `theme.drawer`'s styles: the sessions list's highlighted row, the
    /// selected session, titles and separators.
    DrawerStyles {
        highlight: Style::brightened(Color::Default),
        selected: Style { bold: true, ..Style::plain(BRIGHT_BLACK) },
        title: Style { bold: true, ..Style::plain(Color::Default) },
        separator: Style::plain(BRIGHT_BLACK),
    }
);

styles!(
    /// `theme.palette`: the command palette.
    PaletteTheme {
        r#match: Style { bold: true, ..Style::plain(YELLOW) },
        highlight: Style::brightened(Color::Default),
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
    fn report(self) -> serde_json::Value {
        let Self {
            copy,
            overflow,
            notice,
            hint,
        } = self;
        let border = |color: Color| json!({ "color": color.name() });
        json!({
            "copy": border(copy),
            "overflow": border(overflow),
            "notice": border(notice),
            "hint": border(hint),
        })
    }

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
    fn name(self) -> String {
        match self {
            Self::Auto => "auto".to_owned(),
            Self::Color(color) => color.name(),
        }
    }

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
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Theme {
    pub status: StatusStyles,
    pub toast: ToastColors,
    pub drawer: DrawerTheme,
    pub palette: PaletteTheme,
    /// `theme.machine`: the chip that names a remote session's machine
    /// (#1474).
    pub machine: Style,
    pub bar: BarTheme,
}

impl Default for Theme {
    fn default() -> Self {
        Self {
            status: StatusStyles::default(),
            toast: ToastColors::default(),
            drawer: DrawerTheme::default(),
            palette: PaletteTheme::default(),
            machine: Style::inverted(Color::Default),
            bar: BarTheme::default(),
        }
    }
}

impl Theme {
    pub(super) fn report(&self) -> serde_json::Value {
        let Self {
            status,
            toast,
            drawer: DrawerTheme { styles, background },
            palette,
            machine,
            bar,
        } = *self;
        let mut drawer = styles.report();
        drawer.insert("background".to_owned(), json!(background.name()));
        json!({
            "status": status.report(),
            "toast": toast.report(),
            "drawer": drawer,
            "palette": palette.report(),
            "machine": machine.report(),
            "bar": bar.report(),
        })
    }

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
                &|s| Style::read(theme, "machine", s.machine).map(|v| s.machine = v),
                &|s| theme.within("bar", BarTheme::read).map(|v| s.bar = v),
            ],
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_colour_is_reported_by_the_name_that_reads_it() {
        for (colour, name) in [
            (Color::Default, "default"),
            (Color::Ansi(0), "black"),
            (Color::Ansi(7), "white"),
            (Color::Ansi(8), "bright-black"),
            (Color::Ansi(15), "bright-white"),
            (Color::Indexed(0), "color(0)"),
            (Color::Indexed(255), "color(255)"),
            (Color::Rgb(0, 255, 127), "#00ff7f"),
            (Color::Rgb(0xab, 0x0c, 0xef), "#ab0cef"),
        ] {
            assert_eq!(colour.name(), name);
            assert_eq!(Color::named(name), Some(colour), "{name}");
        }
    }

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
