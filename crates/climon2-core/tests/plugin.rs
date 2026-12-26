//! A plugin's name (#2388, PLG-01): only the agreed grammar makes one.
use climon2_core::plugin::PluginName;

/// PLG-01: 1 to 32 characters of `a-z`, `0-9` and `-`, starting with a
/// letter; `none` is never a name.
#[test]
fn plg_01_only_the_grammar_makes_a_plugin_name() {
    let longest = "a".repeat(32);
    for good in ["a", "z9", "my-tunnel", "a-", "nonesuch", "ssh", &longest] {
        let name = PluginName::parse(good).unwrap_or_else(|| panic!("{good}"));
        assert_eq!(name.as_str(), good);
        assert_eq!(name.to_string(), good);
    }
    let too_long = "a".repeat(33);
    for bad in [
        "", "none", "9lives", "-a", "Foo", "fOo", "a.b", "a_b", "a/b", "a\\b", "a b", "a\n", "é",
        "aé", &too_long,
    ] {
        assert_eq!(PluginName::parse(bad), None, "{bad:?}");
    }
}
