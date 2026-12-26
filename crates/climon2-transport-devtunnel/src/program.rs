//! The `devtunnel` program: its oldest version, and how the user gets a
//! recent one. It is looked for on `PATH` alone, where every way Microsoft
//! gives of installing it puts it.
use climon2_plugin_base::Program;
use std::env::consts::OS;

pub static DEVTUNNEL: Program = Program {
    name: "devtunnel",
    // The only version the plugin's decisions were measured against.
    minimum: &[1, 0, 2214],
    version: &["--version"],
    environment: &[],
    places: Vec::new,
    fix: || fix(OS).to_owned(),
};

/// What the user of `system` does to get a recent `devtunnel`. None of it
/// pipes a script into a shell.
fn fix(system: &str) -> &'static str {
    match system {
        "windows" => {
            "install it with: winget install Microsoft.devtunnel \
             (to upgrade: winget upgrade Microsoft.devtunnel)"
        }
        "macos" => {
            "install it with: brew install --cask devtunnel \
             (to upgrade: brew upgrade --cask devtunnel)"
        }
        _ => {
            "install a recent one as \
             https://learn.microsoft.com/azure/developer/dev-tunnels/get-started says"
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_system_has_its_own_step() {
        let steps = ["windows", "macos", "linux", "freebsd"].map(fix);
        assert!(steps[0].starts_with("install it with: winget install Microsoft.devtunnel "));
        assert!(steps[0].ends_with("winget upgrade Microsoft.devtunnel)"));
        assert!(steps[1].starts_with("install it with: brew install --cask devtunnel "));
        assert!(steps[1].ends_with("brew upgrade --cask devtunnel)"));
        assert!(steps[2].ends_with("/dev-tunnels/get-started says"));
        assert_eq!(steps[2], steps[3]);
        for step in steps {
            assert!(!step.contains('|') && !step.contains("curl"), "{step}");
        }
    }

    /// What this system's finder is given is what its table says, and the
    /// program has no place but `PATH`.
    #[test]
    fn the_program_is_described_for_this_system() {
        assert_eq!((DEVTUNNEL.fix)(), fix(OS));
        assert!((DEVTUNNEL.places)().is_empty());
        assert_eq!(DEVTUNNEL.minimum, [1, 0, 2214]);
    }
}
