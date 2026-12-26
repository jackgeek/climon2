use serde::{Deserialize, Serialize};
use std::path::Path;

/// A provider program a first-party plugin drives.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Program {
    Tailscale,
    Devtunnel,
    Ngrok,
    Ssh,
}

impl Program {
    pub const ALL: [Self; 4] = [Self::Tailscale, Self::Devtunnel, Self::Ngrok, Self::Ssh];

    /// The name a plugin looks for.
    pub fn name(self) -> &'static str {
        match self {
            Self::Tailscale => "tailscale",
            Self::Devtunnel => "devtunnel",
            Self::Ngrok => "ngrok",
            Self::Ssh => "ssh",
        }
    }

    /// The program's file name on this platform.
    pub fn file_name(self) -> String {
        format!("{}{}", self.name(), std::env::consts::EXE_SUFFIX)
    }

    /// The program whose file `path` is.
    pub(crate) fn of(path: &Path) -> Option<Self> {
        let stem = path.file_stem()?;
        Self::ALL.into_iter().find(|program| stem == program.name())
    }

    /// The arguments that make the program say its version.
    pub(crate) fn version_arguments(self) -> &'static [&'static str] {
        match self {
            Self::Tailscale | Self::Ngrok => &["version"],
            Self::Devtunnel => &["--version"],
            Self::Ssh => &["-V"],
        }
    }
}
