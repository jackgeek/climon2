//! #2416 (FP-02): climon2's own transport plugins, as a release installs
//! them: `c2 plugin list` finds each in the version folder and can use it,
//! and `c2 plugin options` prints what its metadata file says. Neither
//! starts a plugin. `c2 plugin check` does, and each passes it (#2435). What
//! else a started one does is tested where the host's code is, in
//! `climon2-plugin-host/tests/plugin/first_party.rs`, and `devtunnel.rs` and
//! `ngrok.rs` beside it.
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

/// The plugins a release installs so far, each with the ends of the link role
/// it has. Each has the web role too.
const INSTALLED: [(&str, &[&str]); 3] = [
    ("tailscale", &["hub", "relay"]),
    ("devtunnel", &["hub", "relay"]),
    ("ngrok", &["relay"]),
];

#[test]
fn an_installed_climon2_lists_its_own_plugins_as_usable() {
    let package = Package::new();
    let listed = printed(&package, &["plugin", "list", "--json"]);
    let rows: serde_json::Value = serde_json::from_str(&listed).unwrap();
    let rows = rows.as_array().unwrap();
    let home = package.executable_home().canonicalize().unwrap();
    for (name, link) in INSTALLED {
        let row = rows.iter().find(|row| row["name"] == name).unwrap();
        let program = home.join(VERSION).join(format!("climon2-transport-{name}"));
        assert_eq!(row["from"], "climon2");
        assert_eq!(row["check"], "ok", "{row}");
        assert_eq!(
            row["supports"],
            serde_json::json!({ "web": true, "link": link })
        );
        assert_eq!(row["path"], program.to_str().unwrap());
    }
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

#[test]
fn fp_02_the_options_command_prints_every_option_of_devtunnel() {
    let package = Package::new();
    let printed = printed(&package, &["plugin", "options", "transport", "devtunnel"]);
    let options: Vec<_> = printed
        .lines()
        .filter(|line| line.contains(" = "))
        .collect();
    assert_eq!(
        options,
        [
            "# account = \"microsoft\"",
            "# allow_anonymous = false",
            "# label = \"work-laptop\"",
            "# program = \"/usr/local/bin/devtunnel\"",
        ]
    );
    package.assert_clean();
}

#[test]
fn fp_02_the_options_command_prints_every_option_of_ngrok() {
    let package = Package::new();
    let printed = printed(&package, &["plugin", "options", "transport", "ngrok"]);
    let options: Vec<_> = printed
        .lines()
        .filter(|line| line.contains(" = "))
        .collect();
    assert_eq!(
        options,
        [
            "# allow_emails = [\"you@example.com\"]",
            "# domain = \"example.ngrok.app\"",
            "# program = \"/usr/local/bin/ngrok\"",
            "# public = false",
            "# tcp_address = \"1.tcp.ngrok.io:12345\"",
        ]
    );
    package.assert_clean();
}

/// #2435: climon2's own plugins keep the rules `c2 plugin check` holds every
/// plugin to. It never starts a transport, so no provider's program runs.
/// Nothing here judges how fast they answer.
#[test]
fn each_installed_plugin_passes_climon2s_own_check() {
    let package = Package::new();
    for (name, _) in INSTALLED {
        let check = ["plugin", "check", "transport", name, "--no-deadlines"];
        let report = printed(&package, &check);
        assert!(
            report.contains("ok       run by hand (rule 23)"),
            "{report}"
        );
        assert!(!report.contains("FAILED"), "{report}");
        let mut skipped = report.lines().filter(|line| line.starts_with("skipped"));
        let untimed = |line: &str| line.ends_with("the time is not checked with --no-deadlines");
        assert!(skipped.all(untimed), "{report}");
    }
    package.assert_clean();
}
