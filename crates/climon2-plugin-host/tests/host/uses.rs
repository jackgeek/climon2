//! Which settings name a plugin (#2388).
use climon2_core::{
    pairing::{PrivateKey, PublicKey, Relay},
    plugin::PluginName,
};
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

/// A hub monitor's record of the relay its user calls `name`, reached
/// through `transport`.
fn record(name: &str, transport: Option<&str>) -> Relay {
    Relay {
        name: name.to_owned(),
        address: "10.0.0.7:7222".to_owned(),
        relay_public_key: PublicKey::new([1; 32]),
        public_key: PublicKey::new([2; 32]),
        private_key: PrivateKey::new([3; 32]),
        paired_at: 1,
        last_linked_at: None,
        disconnected: false,
        forgotten_by_relay: false,
        reconnects: 0,
        transport: transport.map(|name| PluginName::parse(name).unwrap()),
    }
}

/// PLG-07 (#2399): a relay's record that names a plugin is a use of it,
/// shown by the relay's name after the settings' uses, in the order of the
/// records. A record that names none uses nothing.
#[test]
fn plg_07_a_relays_record_names_a_plugin() {
    let config = "web.transport = \"foo\"".parse().unwrap();
    let relays = [
        record("build box", Some("foo")),
        record("desk", None),
        record("lab", Some("bar")),
        record("attic", Some("foo")),
    ];
    let uses = Uses::of_config(&config).and_relays(&relays);
    let of = |plugin: &str| uses.of(&PluginName::parse(plugin).unwrap()).join("|");
    assert_eq!(of("foo"), "web|link build box|link attic");
    assert_eq!(of("bar"), "link lab");
    assert_eq!(of("desk"), "");
}
