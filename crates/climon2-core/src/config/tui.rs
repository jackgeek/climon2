//! The `tui` section of `config.toml` (#849; docs/for-humans/guide/configuration.md,
//! "Settings for the redesigned interface"): the terminal interface's own
//! settings, its theme included, as a typed value only that interface
//! reads, but for the two that the web monitor shares. A missing field takes
//! its default and a name climon2 does not know is ignored; anything else
//! wrong is refused with the listed message, naming the setting by its full
//! path, the first error only.
mod keys;
mod report;
mod status_bar;
mod theme;

pub use keys::{KeyMode, KeySettings};
pub(super) use status_bar::listed_items;
pub use status_bar::{Listed, StatusItem, StatusItemKind};
pub use theme::{
    Background, BarTheme, Color, DrawerStyles, DrawerTheme, PaletteTheme, StatusStyles, Style,
    Theme, ToastColors,
};

use super::ConfigError;
use std::ffi::OsStr;
use toml::Value;

/// Everything under `tui`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TuiSettings {
    /// Whether the palette hint and the first-run toast show.
    pub show_key_hints: bool,
    /// Whether each start may share a tip in a toast (#2082).
    pub show_tips: bool,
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
            show_tips: true,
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
    /// The section `value` holds, if any.
    pub fn parse(value: Option<&Value>) -> Result<Self, ConfigError> {
        Section::root("tui", value)
            .and_then(|tui| Self::read(&tui))
            .map_err(ConfigError::Invalid)
    }

    /// What the web monitor is given of the section: the key hints and the
    /// starting key mode (#1142, items 23 and 24). Every other setting is at
    /// its default, whatever the file holds.
    pub(super) fn shared(self) -> Self {
        Self {
            show_key_hints: self.show_key_hints,
            keys: self.keys,
            ..Self::default()
        }
    }

    fn read(tui: &Section<'_>) -> Result<Self, String> {
        built(
            Self::default(),
            &[
                &|s| {
                    let shown = tui.boolean("show_key_hints", s.show_key_hints);
                    shown.map(|shown| s.show_key_hints = shown)
                },
                &|s| {
                    tui.boolean("show_tips", s.show_tips)
                        .map(|shown| s.show_tips = shown)
                },
                &|s| {
                    tui.boolean("animations", s.animations)
                        .map(|on| s.animations = on)
                },
                &|s| ColorSetting::read(tui).map(|color| s.color = color),
                &|s| {
                    let drawer = tui.within("chrome_dimensions", |dimensions| {
                        dimensions.within("session_drawer", DrawerWidths::read)
                    });
                    drawer.map(|drawer| s.session_drawer = drawer)
                },
                &|s| {
                    tui.within("animation_ms", AnimationMs::read)
                        .map(|ms| s.animation_ms = ms)
                },
                &|s| {
                    tui.within("toast", ToastSettings::read)
                        .map(|toast| s.toast = toast)
                },
                &|s| {
                    tui.within("status_bar", status_bar::read)
                        .map(|items| s.status_bar = items)
                },
                &|s| {
                    tui.within("theme", Theme::read)
                        .map(|theme| s.theme = theme)
                },
                &|s| {
                    tui.within("keys", KeySettings::read)
                        .map(|keys| s.keys = keys)
                },
            ],
        )
    }
}

/// Reading one setting into the value being built: it sets its field, or
/// says what is wrong.
pub(super) type Step<'s, T> = &'s dyn Fn(&mut T) -> Result<(), String>;

/// `start` with each of `steps` applied in order; the first error stops it.
pub(super) fn built<T>(mut start: T, steps: &[Step<'_, T>]) -> Result<T, String> {
    steps
        .iter()
        .try_for_each(|step| step(&mut start))
        .map(|()| start)
}

/// `tui.color`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ColorSetting {
    Auto,
    Never,
}

impl ColorSetting {
    const CHOICES: [(&'static str, Self); 2] = [("auto", Self::Auto), ("never", Self::Never)];

    fn read(tui: &Section<'_>) -> Result<Self, String> {
        tui.choice(
            "color",
            &Self::CHOICES,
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
    pub(super) fn of(value: &Value, least: u16) -> Option<Self> {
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

/// `chrome_dimensions.session_drawer`: the sessions drawer's two widths,
/// and the least cells a percentage gives the small one.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DrawerWidths {
    pub small: Width,
    /// `small.min_width`: it never raises a width in cells.
    pub small_min: u16,
    pub large: Width,
}

impl Default for DrawerWidths {
    fn default() -> Self {
        Self {
            small: Width::Percent(15),
            small_min: 30,
            large: Width::Percent(80),
        }
    }
}

/// The least width of a sessions drawer, in cells.
pub(super) const DRAWER_CELLS: u16 = 8;

impl DrawerWidths {
    fn read(drawer: &Section<'_>) -> Result<Self, String> {
        let width = |name, default| {
            drawer.within(name, |size| {
                Width::read(size, "width", DRAWER_CELLS, default)
            })
        };
        built(
            Self::default(),
            &[
                &|s| width("small", s.small).map(|small| s.small = small),
                &|s| {
                    let least = drawer.within("small", |size| {
                        size.integer("min_width", s.small_min, (DRAWER_CELLS, u16::MAX))
                    });
                    least.map(|least| s.small_min = least)
                },
                &|s| width("large", s.large).map(|large| s.large = large),
            ],
        )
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
    /// How long a dropped key's flash lasts, with animations off too.
    pub key_dropped: u16,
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
            key_dropped: 350,
        }
    }
}

pub(super) const MOST_MS: u16 = 5000;

impl AnimationMs {
    fn read(section: &Section<'_>) -> Result<Self, String> {
        let ms = |name, field: &mut u16| {
            section
                .integer(name, *field, (0, MOST_MS))
                .map(|value| *field = value)
        };
        built(
            Self::default(),
            &[
                &|s| ms("drawer_slide", &mut s.drawer_slide),
                &|s| ms("drawer_text_fade_out", &mut s.drawer_text_fade_out),
                &|s| ms("drawer_text_fade_in", &mut s.drawer_text_fade_in),
                &|s| ms("toast_border", &mut s.toast_border),
                &|s| ms("toast_hold", &mut s.toast_hold),
                &|s| ms("toast_fade", &mut s.toast_fade),
                &|s| ms("key_dropped", &mut s.key_dropped),
            ],
        )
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
pub(super) const MOST_MARGIN: u16 = 10;

impl ToastSettings {
    fn read(toast: &Section<'_>) -> Result<Self, String> {
        let names: Vec<&str> = POSITIONS.iter().map(|(name, _)| *name).collect();
        let refusal = format!("must be one of {}", names.join(", "));
        let margin = |name, field: &mut u16| {
            toast.within("margin", |margin| {
                let value = margin.integer(name, *field, (0, MOST_MARGIN));
                value.map(|value| *field = value)
            })
        };
        built(
            Self::default(),
            &[
                &|s| {
                    let position = toast.choice("position", &POSITIONS, s.position, &refusal);
                    position.map(|position| s.position = position)
                },
                &|s| margin("rows", &mut s.margin_rows),
                &|s| margin("columns", &mut s.margin_columns),
            ],
        )
    }
}

/// A table of the `tui` or `web` section at its full path; a missing one
/// reads as empty.
pub(super) struct Section<'a> {
    path: String,
    table: Option<&'a toml::Table>,
}

impl<'a> Section<'a> {
    /// `value` as the table at `path`, if it is one.
    pub(super) fn root(path: &str, value: Option<&'a Value>) -> Result<Self, String> {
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

    pub(super) fn path(&self, name: &str) -> String {
        format!("{}.{name}", self.path)
    }

    pub(super) fn get(&self, name: &str) -> Option<&'a Value> {
        self.table?.get(name)
    }

    fn section(&self, name: &str) -> Result<Self, String> {
        Self::root(&self.path(name), self.get(name))
    }

    /// What `read` makes of the table at `name`.
    pub(super) fn within<T>(
        &self,
        name: &str,
        read: impl FnOnce(&Section<'a>) -> Result<T, String>,
    ) -> Result<T, String> {
        self.section(name).and_then(|section| read(&section))
    }

    pub(super) fn boolean(&self, name: &str, default: bool) -> Result<bool, String> {
        self.get(name).map_or(Ok(default), |value| {
            value
                .as_bool()
                .ok_or_else(|| format!("{} must be true or false", self.path(name)))
        })
    }

    /// A whole number from `least` to `most`.
    fn integer(&self, name: &str, default: u16, (least, most): (u16, u16)) -> Result<u16, String> {
        self.get(name).map_or(Ok(default), |value| {
            value
                .as_integer()
                .and_then(|number| u16::try_from(number).ok())
                .filter(|number| (least..=most).contains(number))
                .ok_or_else(|| {
                    let path = self.path(name);
                    format!("{path} must be an integer from {least} to {most}")
                })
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
