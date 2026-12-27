//! climon2's own transport plugins, installed and upgraded with it in the
//! version folder, the one place their reserved names are looked up (#2416).
use std::path::{Path, PathBuf};

/// Each plugin's executable, without the platform's suffix. It is also the
/// name of the plugin's package.
pub const PLUGINS: [&str; 3] = [
    "climon2-transport-tailscale",
    "climon2-transport-devtunnel",
    "climon2-transport-ngrok",
];

/// The metadata file beside each plugin's executable, the same on every
/// platform: a version folder's one kind of file that is neither built nor
/// run.
pub fn metadata_files() -> impl Iterator<Item = String> {
    PLUGINS.iter().map(|plugin| format!("{plugin}.toml"))
}

/// Where the repository keeps the version-folder file `name`, if that is a
/// plugin's metadata file: in the plugin's package, under `packages`, the
/// workspace's `crates` folder.
pub fn metadata_source(packages: &Path, name: &str) -> Option<PathBuf> {
    let plugin = name.strip_suffix(".toml")?;
    Some(packages.join(plugin).join(name))
}
