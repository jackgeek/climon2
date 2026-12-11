//! The `tui` section of `config.toml` (#849; docs/for-humans/guide/configuration.md,
//! "Settings for the redesigned interface"): the terminal interface's own
//! settings, its theme included, as a typed value only that interface
//! reads. A missing field takes its default and a name climon2 does not
//! know is ignored; anything else wrong is refused with the listed message,
//! naming the setting by its full path, the first error only.
mod bindings;
mod status_bar;
mod theme;

pub use bindings::{COMMAND_IDS, KeyMode, KeySettings};
pub use status_bar::{StatusItem, StatusItemKind};
pub use theme::{
    Background, BarTheme, Color, DrawerStyles, DrawerTheme, PaletteTheme, StatusStyles, Style,
    Theme, ToastColors,
};

use super::ConfigError;
use crate::keys::ControlKey;
use std::ffi::OsStr;
use toml::Value;

/// Everything under `tui`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TuiSettings {
    /// Whether the palette hint and the first-run toast show.
    pub show_key_hints: bool,
    /// Whether anything moves; false also means colours are not queried.
    pub animations: bool,
    pub color: ColorSetting,
    /// `chrome_dimensions.session_drawer`.
    pub session_drawer: DrawerWidths,
    pub animation_ms: AnimationMs,
    pub toast: ToastSettings,
    /// `status_bar.items`, or `None` for the default layout.
    pub status_bar: Option<Vec<StatusItem>>,
    pub theme: Theme,
    pub keys: KeySettings,
}

impl Default for TuiSettings {
    fn default() -> Self {
        Self {
            show_key_hints: true,
            animations: true,
            color: ColorSetting::Auto,
            session_drawer: DrawerWidths::default(),
            animation_ms: AnimationMs::default(),
            toast: ToastSettings::default(),
            status_bar: None,
            theme: Theme::default(),
            keys: KeySettings::default(),
        }
    }
}

impl TuiSettings {
    /// The section `value` holds, if any, with `prefix` the escape prefix
    /// no command may use.
    pub fn parse(value: Option<&Value>, prefix: ControlKey) -> Result<Self, ConfigError> {
        Self::read(
            &Section::root("tui", value).map_err(ConfigError::Invalid)?,
            prefix,
        )
        .map_err(ConfigError::Invalid)
    }

    fn read(tui: &Section<'_>, prefix: ControlKey) -> Result<Self, String> {
        let defaults = Self::default();
        let dimensions = tui.section("chrome_dimensions")?;
        Ok(Self {
            show_key_hints: tui.boolean("show_key_hints", defaults.show_key_hints)?,
            animations: tui.boolean("animations", defaults.animations)?,
            color: ColorSetting::read(tui)?,
            session_drawer: DrawerWidths::read(&dimensions.section("session_drawer")?)?,
            animation_ms: AnimationMs::read(&tui.section("animation_ms")?)?,
            toast: ToastSettings::read(&tui.section("toast")?)?,
            status_bar: status_bar::read(&tui.section("status_bar")?)?,
            theme: Theme::read(&tui.section("theme")?)?,
            keys: KeySettings::read(&tui.section("keys")?, prefix)?,
        })
    }
}

/// `tui.color`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ColorSetting {
    Auto,
    Never,
}

impl ColorSetting {
    fn read(tui: &Section<'_>) -> Result<Self, String> {
        let choices = [("auto", Self::Auto), ("never", Self::Never)];
        tui.choice(
            "color",
            &choices,
            Self::Auto,
            "must be \"auto\" or \"never\"",
        )
    }

    /// Whether the monitor draws colour, given `NO_COLOR`: set to anything
    /// nonempty, it is the same as `"never"`.
    pub fn colours(self, no_color: Option<&OsStr>) -> bool {
        self == Self::Auto && no_color.is_none_or(OsStr::is_empty)
    }
}

/// A width: whole cells, or a percentage of what it is part of.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Width {
    Cells(u16),
    Percent(u8),
}

impl Width {
    /// `value` as a width of at least `least` cells, if it is one.
    fn of(value: &Value, least: u16) -> Option<Self> {
        match value {
            Value::Integer(cells) => u16::try_from(*cells)
                .ok()
                .filter(|cells| *cells >= least)
                .map(Self::Cells),
            Value::String(text) => percent(text).map(Self::Percent),
            _ => None,
        }
    }

    /// The width at `name` in `section`, `default` when it is missing.
    fn read(section: &Section<'_>, name: &str, least: u16, default: Self) -> Result<Self, String> {
        section.get(name).map_or(Ok(default), |value| {
            Self::of(value, least).ok_or_else(|| {
                let path = section.path(name);
                format!("{path} must be {least} to 65535 cells or \"1%\" to \"100%\"")
            })
        })
    }
}

/// `N` of exactly `"N%"`, N a whole number from 1 to 100 with no sign,
/// spaces, decimals or leading zeros.
fn percent(text: &str) -> Option<u8> {
    let digits = text.strip_suffix('%')?;
    let canonical = digits.bytes().all(|digit| digit.is_ascii_digit()) && !digits.starts_with('0');
    let number = digits.parse::<u8>().ok().filter(|_| canonical)?;
    (1..=100).contains(&number).then_some(number)
}

/// `chrome_dimensions.session_drawer`: the sessions drawer's two widths.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DrawerWidths {
    pub small: Width,
    pub large: Width,
}

impl Default for DrawerWidths {
    fn default() -> Self {
        Self {
            small: Width::Percent(20),
            large: Width::Percent(80),
        }
    }
}

/// The least width of a sessions drawer, in cells.
const DRAWER_CELLS: u16 = 8;

impl DrawerWidths {
    fn read(drawer: &Section<'_>) -> Result<Self, String> {
        let defaults = Self::default();
        let small = drawer.section("small")?;
        let large = drawer.section("large")?;
        Ok(Self {
            small: Width::read(&small, "width", DRAWER_CELLS, defaults.small)?,
            large: Width::read(&large, "width", DRAWER_CELLS, defaults.large)?,
        })
    }
}

/// `animation_ms`: each step's duration, 0 to 5000 ms, 0 making it
/// immediate.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AnimationMs {
    pub drawer_slide: u16,
    pub drawer_text_fade_out: u16,
    pub drawer_text_fade_in: u16,
    pub toast_border: u16,
    pub toast_hold: u16,
    pub toast_fade: u16,
}

impl Default for AnimationMs {
    fn default() -> Self {
        Self {
            drawer_slide: 150,
            drawer_text_fade_out: 100,
            drawer_text_fade_in: 100,
            toast_border: 400,
            toast_hold: 2000,
            toast_fade: 300,
        }
    }
}

const MOST_MS: u16 = 5000;

impl AnimationMs {
    fn read(section: &Section<'_>) -> Result<Self, String> {
        let d = Self::default();
        let ms = |name, default| section.integer(name, default, MOST_MS);
        Ok(Self {
            drawer_slide: ms("drawer_slide", d.drawer_slide)?,
            drawer_text_fade_out: ms("drawer_text_fade_out", d.drawer_text_fade_out)?,
            drawer_text_fade_in: ms("drawer_text_fade_in", d.drawer_text_fade_in)?,
            toast_border: ms("toast_border", d.toast_border)?,
            toast_hold: ms("toast_hold", d.toast_hold)?,
            toast_fade: ms("toast_fade", d.toast_fade)?,
        })
    }
}

/// Where toasts sit, top to bottom.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Vertical {
    Top,
    Center,
    Bottom,
}

/// Where toasts sit, left to right.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Horizontal {
    Left,
    Middle,
    Right,
}

/// `toast`: one of nine places, and the margins kept from the edges.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ToastSettings {
    pub position: (Vertical, Horizontal),
    /// `margin.rows`, 0 to 10.
    pub margin_rows: u16,
    /// `margin.columns`, 0 to 10.
    pub margin_columns: u16,
}

impl Default for ToastSettings {
    fn default() -> Self {
        Self {
            position: (Vertical::Bottom, Horizontal::Right),
            margin_rows: 1,
            margin_columns: 2,
        }
    }
}

const POSITIONS: [(&str, (Vertical, Horizontal)); 9] = [
    ("top-left", (Vertical::Top, Horizontal::Left)),
    ("top-middle", (Vertical::Top, Horizontal::Middle)),
    ("top-right", (Vertical::Top, Horizontal::Right)),
    ("center-left", (Vertical::Center, Horizontal::Left)),
    ("center-middle", (Vertical::Center, Horizontal::Middle)),
    ("center-right", (Vertical::Center, Horizontal::Right)),
    ("bottom-left", (Vertical::Bottom, Horizontal::Left)),
    ("bottom-middle", (Vertical::Bottom, Horizontal::Middle)),
    ("bottom-right", (Vertical::Bottom, Horizontal::Right)),
];
const MOST_MARGIN: u16 = 10;

impl ToastSettings {
    fn read(toast: &Section<'_>) -> Result<Self, String> {
        let defaults = Self::default();
        let names: Vec<&str> = POSITIONS.iter().map(|(name, _)| *name).collect();
        let refusal = format!("must be one of {}", names.join(", "));
        let position = toast.choice("position", &POSITIONS, defaults.position, &refusal)?;
        let margin = toast.section("margin")?;
        Ok(Self {
            position,
            margin_rows: margin.integer("rows", defaults.margin_rows, MOST_MARGIN)?,
            margin_columns: margin.integer("columns", defaults.margin_columns, MOST_MARGIN)?,
        })
    }
}

/// A table of the `tui` section at its full path; a missing one reads as
/// empty.
struct Section<'a> {
    path: String,
    table: Option<&'a toml::Table>,
}

impl<'a> Section<'a> {
    /// `value` as the table at `path`, if it is one.
    fn root(path: &str, value: Option<&'a Value>) -> Result<Self, String> {
        match value {
            None => Ok(Self {
                path: path.to_owned(),
                table: None,
            }),
            Some(Value::Table(table)) => Ok(Self {
                path: path.to_owned(),
                table: Some(table),
            }),
            Some(_) => Err(format!("{path} must be a table")),
        }
    }

    fn path(&self, name: &str) -> String {
        format!("{}.{name}", self.path)
    }

    fn get(&self, name: &str) -> Option<&'a Value> {
        self.table?.get(name)
    }

    fn section(&self, name: &str) -> Result<Self, String> {
        Self::root(&self.path(name), self.get(name))
    }

    fn boolean(&self, name: &str, default: bool) -> Result<bool, String> {
        self.get(name).map_or(Ok(default), |value| {
            value
                .as_bool()
                .ok_or_else(|| format!("{} must be true or false", self.path(name)))
        })
    }

    /// A whole number from 0 to `most`.
    fn integer(&self, name: &str, default: u16, most: u16) -> Result<u16, String> {
        self.get(name).map_or(Ok(default), |value| {
            value
                .as_integer()
                .and_then(|number| u16::try_from(number).ok())
                .filter(|number| *number <= most)
                .ok_or_else(|| format!("{} must be an integer from 0 to {most}", self.path(name)))
        })
    }

    /// One of the strings `choices` names; `refusal` follows the path when
    /// it is anything else.
    fn choice<T: Copy>(
        &self,
        name: &str,
        choices: &[(&str, T)],
        default: T,
        refusal: &str,
    ) -> Result<T, String> {
        self.get(name).map_or(Ok(default), |value| {
            let text = value.as_str().unwrap_or_default();
            choices
                .iter()
                .find_map(|(choice, chosen)| (*choice == text).then_some(*chosen))
                .ok_or_else(|| format!("{} {refusal}", self.path(name)))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_percentage_is_exactly_n_percent() {
        for (text, expected) in [
            ("1%", Some(1)),
            ("100%", Some(100)),
            ("20%", Some(20)),
            ("0%", None),
            ("101%", None),
            ("05%", None),
            ("5.5%", None),
            (" 5%", None),
            ("5 %", None),
            ("+5%", None),
            ("-5%", None),
            ("5", None),
            ("%", None),
            ("256%", None),
        ] {
            assert_eq!(percent(text), expected, "{text}");
        }
    }

    #[test]
    fn colour_is_drawn_only_when_auto_and_no_color_is_unset_or_empty() {
        let set = OsStr::new("1");
        let empty = OsStr::new("");
        assert!(ColorSetting::Auto.colours(None));
        assert!(ColorSetting::Auto.colours(Some(empty)));
        assert!(!ColorSetting::Auto.colours(Some(set)));
        assert!(!ColorSetting::Never.colours(None));
        assert!(!ColorSetting::Never.colours(Some(empty)));
    }
}
