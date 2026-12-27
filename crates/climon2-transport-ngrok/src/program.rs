//! The `ngrok` program: its oldest version, and how the user gets a recent
//! one. It is looked for on `PATH` alone.
use climon2_plugin_base::Program;
use std::env::consts::OS;

pub static NGROK: Program = Program {
    name: "ngrok",
    // The only version the plugin's decisions were measured against.
    minimum: &[3, 39, 14],
    version: &["version"],
    environment: &[],
    places: Vec::new,
    fix: || fix(OS).to_owned(),
};

/// What the user of `system` does to get a recent `ngrok`. None of it pipes
/// a script into a shell. On Windows no package is named: those of `winget`
/// and of the Store were older than the minimum when measured (#976).
fn fix(system: &str) -> &'static str {
    match system {
        "windows" => {
            "download it from https://ngrok.com/download/windows \
             (to upgrade: ngrok update)"
        }
        "macos" => "install it with: brew install ngrok (to upgrade: ngrok update)",
        _ => {
            "install it as https://ngrok.com/download/linux says \
             (to upgrade: ngrok update)"
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_system_has_its_own_step() {
        let steps = ["windows", "macos", "linux", "freebsd"].map(fix);
        assert!(steps[0].starts_with("download it from https://ngrok.com/download/windows "));
        assert!(steps[1].starts_with("install it with: brew install ngrok "));
        assert!(steps[2].starts_with("install it as https://ngrok.com/download/linux says "));
        assert_eq!(steps[2], steps[3]);
        for step in steps {
            assert!(step.ends_with("(to upgrade: ngrok update)"), "{step}");
            assert!(!step.contains('|') && !step.contains("curl"), "{step}");
        }
    }

    /// What this system's finder is given is what its table says, and the
    /// program has no place but `PATH`.
    #[test]
    fn the_program_is_described_for_this_system() {
        assert_eq!((NGROK.fix)(), fix(OS));
        assert!((NGROK.places)().is_empty());
        assert_eq!(NGROK.minimum, [3, 39, 14]);
    }
}
