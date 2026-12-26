//! Which settings name a plugin (#2388).
use climon2_core::plugin::PluginName;
use climon2_plugin_host::Uses;

fn uses(config: &str, plugin: &str) -> Vec<String> {
    let uses = Uses::of_config(&config.parse().unwrap());
    let named = uses.of(&PluginName::parse(plugin).unwrap());
    named.into_iter().map(str::to_owned).collect()
}

#[test]
fn the_web_monitors_and_the_relays_settings_name_a_plugin() {
    let both = "relay.transport = \"foo\"\nweb.transport = \"foo\"";
    assert_eq!(uses(both, "foo"), ["web", "relay"]);
    assert!(uses(both, "bar").is_empty());
    let apart = "relay.transport = \"foo\"\nweb.transport = \"bar\"";
    assert_eq!(uses(apart, "foo"), ["relay"]);
    assert_eq!(uses(apart, "bar"), ["web"]);
}

/// Only those two settings do: an options table left in `config.toml`, no
/// setting, and a value that is no plugin's name use nothing.
#[test]
fn nothing_else_in_the_file_names_a_plugin() {
    for config in [
        "",
        "transport.foo.public = true",
        "tui.transport = \"foo\"",
        "web = \"foo\"",
        "web.transport = 1",
        "web.transport = \"none\"",
        "web.transport = \"Foo\"",
    ] {
        assert!(uses(config, "foo").is_empty(), "{config}");
    }
}
