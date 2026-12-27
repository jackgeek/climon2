//! PLG-09 (Host): what a metadata file's option tables say, made safe to
//! show and never a reason to refuse the plugin.
use crate::support::{Installed, install, metadata, name};
use climon2_plugin_host::{Declared, NotLoaded, Role};

fn option(key: &str, description: &str, setting: &str) -> Declared {
    Declared {
        key: key.to_owned(),
        description: Some(description.to_owned()),
        setting: Some(setting.to_owned()),
        retired: false,
    }
}

/// PLG-09: each option has its description and its default, or its example
/// where there is no default; retired ones come last.
#[test]
fn plg_09_each_option_has_its_description_and_default_or_example() {
    let read = metadata(
        "web = true\n\
         [options.account]\ndescription = \"Old\"\ndefault = \"\"\nretired = true\n\
         [options.port]\ndescription = \"A port\"\ndefault = 443\nexample = 1\n\
         [options.program]\ndescription = \"A path\"\nexample = '/bin/x'\nretired = false\n\
         [options.zone]\ndescription = \"A zone\"\ndefault = { a = [1, \"b\"], c = { d = 1.5 } }\n",
    );
    let retired = Declared {
        retired: true,
        ..option("account", "Old", "account = \"\"")
    };
    let expected = [
        option("port", "A port", "port = 443"),
        option("program", "A path", "program = \"/bin/x\""),
        option(
            "zone",
            "A zone",
            "zone = { a = [1, \"b\"], c = { d = 1.5 } }",
        ),
        retired,
    ];
    assert_eq!(read.options(), expected);
}

/// PLG-09: no text of the file keeps a control character, wherever it
/// stands, and a key that needs quotation marks gets them.
#[test]
fn plg_09_control_characters_are_stripped_everywhere() {
    let read = metadata(
        "[options.\"a\\u001Bb c\"]\ndescription = \"\\u001B[31mred\\r\\nnext\\u009B\"\n\
         default = [\"x\\ny\", { \"k\\u0007\" = \"\\u001Bz\" }]\n",
    );
    let expected = option("ab c", "[31mrednext", "\"ab c\" = [\"xy\", { k = \"z\" }]");
    assert_eq!(read.options(), [expected]);
}

/// PLG-09: the tables' text is made plain as every text of a plugin's
/// is: a character that draws nothing or turns the direction of text goes
/// from a key, a description and a value alike, and is not counted in the
/// 500 characters of a description.
#[test]
fn plg_09_unseen_characters_are_stripped_everywhere() {
    let unseen = "\u{202e}\u{200b}\u{200d}\u{2066}\u{feff}";
    let text = format!(
        "[options.\"a{unseen}b\"]\ndescription = \"{}{}\"\n\
         default = [\"x{unseen}y\", {{ \"k{unseen}\" = \"{unseen}z\" }}]\n",
        unseen.repeat(200),
        "é".repeat(501),
    );
    let read = metadata(&text);
    let expected = option("ab", &"é".repeat(500), "ab = [\"xy\", { k = \"z\" }]");
    assert_eq!(read.options(), [expected]);
}

/// A description is cut at 500 characters; a value is shown whole, since a
/// part of it would be another value.
#[test]
fn plg_09_a_long_description_is_cut_and_a_long_value_is_not() {
    let long = "é".repeat(600);
    let text = format!("[options.a]\ndescription = \"{long}\"\ndefault = \"{long}\"");
    let read = metadata(&text);
    let expected = option("a", &"é".repeat(500), &format!("a = \"{long}\""));
    assert_eq!(read.options(), [expected]);
}

/// The tables are for display only: one in another shape than the
/// contract's says what it can and never keeps the plugin from loading.
#[test]
fn plg_09_a_table_in_another_shape_never_refuses_the_plugin() {
    let bare = Declared {
        key: "a".to_owned(),
        description: None,
        setting: None,
        retired: false,
    };
    for said in [
        "[options.a]",
        "[options]\na = 1",
        "[options.a]\ndescription = 1\nretired = \"yes\"",
        "[options.a]\ndescription = \"\\u0007\"",
    ] {
        let read = metadata(&format!("web = true\n{said}"));
        assert_eq!(read.options(), std::slice::from_ref(&bare), "{said}");
        assert_eq!(read.serves(Role::Web), Ok(()), "{said}");
    }
    for said in ["", "options = 1", "options = []", "[options]"] {
        let read = metadata(&format!("web = true\n{said}"));
        assert_eq!(read.options(), [], "{said}");
        assert_eq!(read.serves(Role::Web), Ok(()), "{said}");
    }
}

/// PLG-09: one plugin's metadata is read whatever its roles, and only once
/// its files pass the checks before a start.
#[test]
fn plg_09_one_plugins_metadata_is_read_by_its_name() {
    let installed = Installed::new();
    let text = "[options.port]\ndescription = \"A port\"\ndefault = 1";
    install(&installed.plugins(), "foo", text.as_bytes());
    install(&installed.plugins(), "bad", b"web = ");
    let read = |plugin: &str| installed.places.metadata(&name(plugin));
    let expected = [option("port", "A port", "port = 1")];
    assert_eq!(read("foo").unwrap().options(), expected);
    assert_eq!(read("bad"), Err(NotLoaded::MetadataUnreadable));
    assert_eq!(read("none-such").unwrap_err().to_string(), "not installed");
}

/// #2435: a table is ill formed when it lacks its description, has neither
/// a default nor an example or has both, or says `retired` in another type,
/// and so is anything but a table. Its key is fit to stand in quotes.
#[test]
fn issue2435_an_ill_formed_option_table_is_named_by_its_key() {
    let ill = |text: &str| metadata(text).ill_formed_options().to_vec();
    let good = "[options.a]\ndescription = \"A\"\ndefault = 1\n\
        [options.b]\ndescription = \"B\"\nexample = 1\nretired = true\n";
    assert_eq!(ill(good), [""; 0]);
    assert_eq!(ill("web = true\n"), [""; 0]);
    let bad = "[options]\ng = 3\n\
        [options.a]\ndefault = 1\n\
        [options.b]\ndescription = \"\\u200B\"\ndefault = 1\n\
        [options.c]\ndescription = \"C\"\n\
        [options.d]\ndescription = \"D\"\ndefault = 1\nexample = 1\n\
        [options.e]\ndescription = \"E\"\ndefault = 1\nretired = \"yes\"\n\
        [options.f]\ndescription = 1\ndefault = 1\n";
    assert_eq!(ill(bad), ["a", "b", "c", "d", "e", "f", "g"]);
    assert_eq!(ill("options = []\n"), ["options"]);
    let long = format!("[options.\"\\u001B\\\"{}\"]\n", "x".repeat(600));
    assert_eq!(ill(&long), [format!("'{}", "x".repeat(499))]);
}
