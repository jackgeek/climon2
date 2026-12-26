//! PLG-04 (Host): a plugin's metadata file decides, before any start,
//! whether it can be used and for what.
use crate::support::{Installed, install, name};
use climon2_plugin_host::{NotLoaded, Role};
use std::fs;

/// What loading a plugin with the metadata file `text` says, role by role.
fn loaded(text: &[u8]) -> [Result<(), String>; 3] {
    let installed = Installed::new();
    install(&installed.plugins(), "foo", text);
    [Role::Web, Role::Hub, Role::Relay].map(|role| {
        let loaded = installed.places.load(&name("foo"), role);
        loaded.map(|_| ()).map_err(|why| why.to_string())
    })
}

fn refused(sentence: &str) -> [Result<(), String>; 3] {
    [(); 3].map(|()| Err(sentence.to_owned()))
}

const NO_WEB: &str = "it has no web role";
const NO_HUB: &str = "it has no link role for a hub";
const NO_RELAY: &str = "it has no link role for a relay";
const UNREADABLE: &str = "its metadata file cannot be read";

/// PLG-04: a plugin named for a role or end its file lacks is not loaded,
/// with the sentence for that role or end.
#[test]
fn plg_04_a_role_or_end_the_file_lacks_is_refused_with_its_sentence() {
    let no = |sentence: &str| Err(sentence.to_owned());
    for (text, expected) in [
        (
            "web = true\nlink = [\"hub\", \"relay\"]",
            [Ok(()), Ok(()), Ok(())],
        ),
        ("web = true", [Ok(()), no(NO_HUB), no(NO_RELAY)]),
        ("link = [\"hub\"]", [no(NO_WEB), Ok(()), no(NO_RELAY)]),
        (
            "web = false\nlink = [\"relay\"]",
            [no(NO_WEB), no(NO_HUB), Ok(())],
        ),
        ("", [no(NO_WEB), no(NO_HUB), no(NO_RELAY)]),
    ] {
        assert_eq!(loaded(text.as_bytes()), expected, "{text}");
    }
}

/// PLG-04: keys climon2 does not know are ignored, and so is an end it does
/// not know.
#[test]
fn plg_04_what_climon2_does_not_know_is_ignored() {
    let text = "web = true\nlink = [\"hub\", \"moon\"]\ncolour = \"red\"\n\
                [options.port]\ndescription = \"A port\"\ndefault = 1\n[later]\nx = 1";
    let expected = [Ok(()), Ok(()), Err(NO_RELAY.to_owned())];
    assert_eq!(loaded(text.as_bytes()), expected);
}

/// PLG-04: a file of 16,384 bytes is read; one byte more is refused, and so
/// is one that is not TOML, not UTF-8, or says a role in another shape.
#[test]
fn plg_04_an_oversized_or_unparsable_file_cannot_be_read() {
    let sized = |bytes: usize| {
        let mut text = b"web = true\nlink = [\"hub\", \"relay\"]\n#".to_vec();
        text.resize(bytes, b'x');
        text
    };
    assert_eq!(loaded(&sized(16_384)), [Ok(()), Ok(()), Ok(())]);
    assert_eq!(loaded(&sized(16_385)), refused(UNREADABLE));
    for bad in [
        &b"web = "[..],
        b"web = true\n# \xff",
        b"web = \"yes\"",
        b"link = \"hub\"",
        b"link = [1]",
    ] {
        assert_eq!(loaded(bad), refused(UNREADABLE), "{bad:?}");
    }
}

/// PLG-04: a missing metadata file has its own sentence; something else at
/// its name is unreadable.
#[test]
fn plg_04_a_missing_metadata_file_is_told_from_one_that_is_no_file() {
    let installed = Installed::new();
    let plugins = installed.plugins();
    install(&plugins, "foo", b"web = true");
    let metadata = plugins.join("climon2-transport-foo.toml");
    fs::remove_file(&metadata).unwrap();
    let load = || installed.places.load(&name("foo"), Role::Web);
    let missing = load().unwrap_err();
    assert_eq!(missing, NotLoaded::METADATA_MISSING);
    assert_eq!(missing.to_string(), "its metadata file is missing");
    fs::create_dir(&metadata).unwrap();
    assert_eq!(load().unwrap_err().to_string(), UNREADABLE);
}
