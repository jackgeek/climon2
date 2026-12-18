//! `tui.keys`: the key mode the monitor starts in (docs/tui/keyboard.md).
//! No command's keys are a setting: the escape prefix and the take-control
//! key are `client`'s, and every other command's keys are the monitor's
//! saved key bindings file's.
use super::{Section, report};
use serde_json::json;

/// `tui.keys.mode`: the key mode the monitor starts in until the user
/// switches it.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum KeyMode {
    /// Commands on their own keys.
    #[default]
    Direct,
    /// Every command needs the prefix.
    Prefixed,
}

const MODES: [(&str, KeyMode); 2] = [("direct", KeyMode::Direct), ("prefixed", KeyMode::Prefixed)];

/// `tui.keys`.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct KeySettings {
    pub mode: KeyMode,
}

impl KeySettings {
    pub(super) fn report(&self) -> serde_json::Value {
        let Self { mode } = self;
        json!({ "mode": report::named(&MODES, *mode) })
    }

    pub(super) fn read(keys: &Section<'_>) -> Result<Self, String> {
        let refusal = "must be \"direct\" or \"prefixed\"";
        let mode = keys.choice("mode", &MODES, KeyMode::Direct, refusal)?;
        Ok(Self { mode })
    }
}
