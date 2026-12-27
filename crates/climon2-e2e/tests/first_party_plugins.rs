//! #2416 (FP-02): climon2's own transport plugins, as a release installs
//! them: `c2 plugin list` finds each in the version folder and can use it,
//! and `c2 plugin options` prints what its metadata file says. Neither
//! starts a plugin. What a started one does is tested where the host's code
//! is, in `climon2-plugin-host/tests/plugin/first_party.rs`.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use support::{Package, scripted};

const VERSION: &str = env!("CARGO_PKG_VERSION");

/// What `c2 <args>` prints.
fn printed(package: &Package, args: &[&str]) -> String {
    let output = scripted(package, "c2", args);
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn an_installed_climon2_lists_tailscale_as_usable() {
    let package = Package::new();
    let listed = printed(&package, &["plugin", "list", "--json"]);
    let rows: serde_json::Value = serde_json::from_str(&listed).unwrap();
    let rows = rows.as_array().unwrap();
    let row = rows.iter().find(|row| row["name"] == "tailscale").unwrap();
    let home = package.executable_home().canonicalize().unwrap();
    let program = home.join(VERSION).join("climon2-transport-tailscale");
    assert_eq!(row["from"], "climon2");
    assert_eq!(row["check"], "ok", "{row}");
    assert_eq!(
        row["supports"],
        serde_json::json!({ "web": true, "link": ["hub", "relay"] })
    );
    assert_eq!(row["path"], program.to_str().unwrap());
    package.assert_clean();
}

#[test]
fn fp_02_the_options_command_prints_every_option_of_tailscale() {
    let package = Package::new();
    let printed = printed(&package, &["plugin", "options", "transport", "tailscale"]);
    let options: Vec<_> = printed
        .lines()
        .filter(|line| line.contains(" = "))
        .collect();
    assert_eq!(
        options,
        [
            "# funnel = false",
            "# https_port = 443",
            "# program = \"/usr/bin/tailscale\"",
        ]
    );
    package.assert_clean();
}
