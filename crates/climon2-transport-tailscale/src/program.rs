//! The `tailscale` program: its oldest version, where Tailscale's own
//! installers put it, and where the user gets it.
use climon2_plugin_base::Program;
use std::{
    env::{self, consts::OS},
    ffi::OsString,
    path::{Path, PathBuf},
};

pub static TAILSCALE: Program = Program {
    name: "tailscale",
    minimum: &[1, 104, 2],
    version: &["version"],
    // The macOS app's program is the app itself, which is the command-line
    // tool only when it is told so. Every other one ignores this.
    environment: &[("TAILSCALE_BE_CLI", "1")],
    places: || place(OS, env::var_os("ProgramFiles")).into_iter().collect(),
    fix: || format!("install a recent Tailscale from {}", source(OS)),
};

/// Where the installer for `system` puts the program without putting it on
/// `PATH`, with the folder Windows names for programs.
fn place(system: &str, programs: Option<OsString>) -> Option<PathBuf> {
    match system {
        "macos" => Some("/Applications/Tailscale.app/Contents/MacOS/Tailscale".into()),
        "windows" => Some(Path::new(&programs?).join(r"Tailscale\tailscale.exe")),
        _ => None,
    }
}

/// Tailscale's page of packages for `system`.
fn source(system: &str) -> &'static str {
    match system {
        "macos" => "https://tailscale.com/download/mac",
        "windows" => "https://tailscale.com/download/windows",
        _ => "https://pkgs.tailscale.com/stable/",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_system_has_its_place_and_its_page() {
        let app = "/Applications/Tailscale.app/Contents/MacOS/Tailscale";
        assert_eq!(place("macos", None), Some(app.into()));
        let programs = || Some(OsString::from("programs"));
        let windows = Path::new("programs").join(r"Tailscale\tailscale.exe");
        assert_eq!(place("windows", programs()), Some(windows));
        assert_eq!(place("windows", None), None);
        assert_eq!(place("linux", programs()), None);
        let pages = ["macos", "windows", "linux"].map(source);
        let ends = pages.map(|page| page.rsplit('/').next().unwrap());
        assert_eq!(ends, ["mac", "windows", ""]);
    }

    /// What this system's finder is given is what its table says.
    #[test]
    fn the_program_is_described_for_this_system() {
        let place = place(OS, env::var_os("ProgramFiles"));
        assert_eq!((TAILSCALE.places)(), Vec::from_iter(place));
        assert!((TAILSCALE.fix)().ends_with(source(OS)));
    }
}
