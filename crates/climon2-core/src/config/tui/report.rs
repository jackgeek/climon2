//! The `tui` section's effective values in the file's own shape (#968):
//! what the config registry is held to. Each report destructures its
//! structure in full, so a field added and not reported does not compile.
//! A setting with no default reports null while it is unset.
use super::{
    AnimationMs, ColorSetting, DrawerWidths, POSITIONS, StatusItem, ToastSettings, TuiSettings,
    Width,
};
use serde::{Serialize, Serializer};
use serde_json::{Value, json};

impl Serialize for TuiSettings {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.report().serialize(serializer)
    }
}

impl TuiSettings {
    fn report(&self) -> Value {
        let Self {
            show_key_hints,
            show_tips,
            animations,
            color,
            session_drawer,
            animation_ms,
            toast,
            status_bar,
            theme,
            keys,
        } = self;
        let items: Option<Vec<Value>> = status_bar
            .as_ref()
            .map(|items| items.iter().map(StatusItem::report).collect());
        json!({
            "show_key_hints": show_key_hints,
            "show_tips": show_tips,
            "animations": animations,
            "color": color.name(),
            "chrome_dimensions": { "session_drawer": session_drawer.report() },
            "animation_ms": animation_ms.report(),
            "toast": toast.report(),
            "status_bar": { "items": items },
            "theme": theme.report(),
            "keys": keys.report(),
        })
    }
}

/// The name `choices` gives `value`.
pub(super) fn named<T: Copy + PartialEq>(choices: &[(&'static str, T)], value: T) -> &'static str {
    choices
        .iter()
        .find_map(|(name, choice)| (*choice == value).then_some(*name))
        .unwrap_or_default()
}

impl ColorSetting {
    fn name(self) -> &'static str {
        named(&Self::CHOICES, self)
    }
}

impl Width {
    pub(super) fn report(self) -> Value {
        match self {
            Self::Cells(cells) => json!(cells),
            Self::Percent(percent) => json!(format!("{percent}%")),
        }
    }
}

impl DrawerWidths {
    fn report(self) -> Value {
        let Self {
            small,
            small_min,
            large,
        } = self;
        json!({
            "small": { "width": small.report(), "min_width": small_min },
            "large": { "width": large.report() },
        })
    }
}

impl AnimationMs {
    fn report(self) -> Value {
        let Self {
            drawer_slide,
            drawer_text_fade_out,
            drawer_text_fade_in,
            toast_border,
            toast_hold,
            toast_fade,
            key_dropped,
        } = self;
        json!({
            "drawer_slide": drawer_slide,
            "drawer_text_fade_out": drawer_text_fade_out,
            "drawer_text_fade_in": drawer_text_fade_in,
            "toast_border": toast_border,
            "toast_hold": toast_hold,
            "toast_fade": toast_fade,
            "key_dropped": key_dropped,
        })
    }
}

impl ToastSettings {
    fn report(self) -> Value {
        let Self {
            position,
            margin_rows,
            margin_columns,
        } = self;
        json!({
            "position": named(&POSITIONS, position),
            "margin": { "rows": margin_rows, "columns": margin_columns },
        })
    }
}
