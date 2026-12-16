//! Retired settings (#1053; resolution #973): settings climon2 no longer
//! uses. A file may still set one to any value of any type, and the loader
//! ignores it, as it ignores a setting it does not know. Nothing carries its
//! value to what replaced it. Retirement is permanent: its path never
//! becomes live again and is never given to another setting.
use super::Kind;

/// A setting climon2 no longer uses, as it was when it was live.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Retired {
    pub path: &'static str,
    /// Its type and range when it was live.
    pub kind: Kind,
    /// The first final release without it: the workspace version without
    /// its `-rc.N`, such as `0.1.0`.
    pub retired_in: &'static str,
    pub replaced_by: Option<Replacement>,
}

/// What replaced a retired setting.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Replacement {
    /// A live setting's path.
    Setting(&'static str),
    /// One line, when the replacement is not a setting.
    Text(&'static str),
}

/// The five removed before the rule existed (#973), each with the type and
/// range it had in the commit that removed it.
const RETIRED: [Retired; 5] = [
    Retired {
        path: "monitor.bell",
        kind: Kind::Boolean,
        retired_in: "0.1.0",
        replaced_by: Some(Replacement::Text("the monitor's \"Toggle bell\" command")),
    },
    Retired {
        path: "monitor.show_key_hints",
        kind: Kind::Boolean,
        retired_in: "0.1.0",
        replaced_by: Some(Replacement::Setting("tui.show_key_hints")),
    },
    Retired {
        path: "client.clipboard",
        kind: Kind::Choice(&["offer", "passthrough"]),
        retired_in: "0.1.0",
        replaced_by: None,
    },
    Retired {
        path: "monitor.limits.ui.toast_records",
        kind: Kind::Integer {
            min: 1,
            max: u32::MAX as u64,
        },
        retired_in: "0.1.0",
        replaced_by: None,
    },
    Retired {
        path: "monitor.limits.ui.toast_bytes",
        kind: Kind::Integer {
            min: 1,
            max: u64::MAX,
        },
        retired_in: "0.1.0",
        replaced_by: None,
    },
];

/// Every retired setting.
pub fn retired() -> &'static [Retired] {
    &RETIRED
}
