//! PLG-01 (Host): each name has one possible place, and what a list of the
//! two places holds.
use crate::support::{Installed, executable, install, name};
use climon2_plugin_host::{Files, Found, Listed, NeverRun, NotLoaded, Origin, Role};
use std::fs;

const RESERVED: [&str; 4] = ["tailscale", "devtunnel", "ngrok", "ssh"];

/// PLG-01: a reserved name is looked up only in the version folder and any
/// other name only in the home's `plugins` folder, by one file name each.
#[test]
fn plg_01_each_name_has_one_possible_place() {
    let installed = Installed::new();
    let (version, plugins) = (installed.version(), installed.home().join("plugins"));
    for (folder, names) in [(version, &RESERVED[..]), (plugins, &["x", "ssh2"])] {
        for text in names {
            let expected = Files {
                executable: folder.join(executable(text)),
                metadata: folder.join(format!("climon2-transport-{text}.toml")),
            };
            assert_eq!(installed.places.files(&name(text)), expected);
        }
    }
}

/// PLG-01: a plugin in the other name's place is not found, one in its own
/// is, and looking never creates the `plugins` folder.
#[test]
fn plg_01_a_misplaced_plugin_is_not_installed() {
    let installed = Installed::new();
    let load = |text: &str| installed.places.load(&name(text), Role::Web);
    install(&installed.version(), "x", b"web = true");
    assert_eq!(load("x"), Err(NotLoaded::NOT_INSTALLED));
    assert_eq!(NotLoaded::NOT_INSTALLED.to_string(), "not installed");
    assert_eq!(installed.places.list().unwrap().len(), RESERVED.len());
    assert!(!installed.home().join("plugins").exists());

    install(&installed.plugins(), "ssh", b"web = true");
    assert_eq!(load("ssh"), Err(NotLoaded::NOT_INSTALLED));

    install(&installed.version(), "ssh", b"web = true");
    install(&installed.plugins(), "x", b"web = true");
    for text in ["ssh", "x"] {
        assert_eq!(load(text), Ok(installed.places.files(&name(text))));
    }
}

/// The rows a list holds, each as its place, its name or why it never runs,
/// and its file.
fn rows(installed: &Installed) -> Vec<(Origin, String, String)> {
    let row = |listed: Listed| {
        let what = match listed.found {
            Found::Plugin { name, .. } => name.to_string(),
            Found::NeverRun(NeverRun::Reserved(name)) => format!("reserved {name}"),
            Found::NeverRun(NeverRun::Misnamed) => "misnamed".to_owned(),
        };
        let file = listed.path.file_name().unwrap().to_str().unwrap();
        (listed.from, what, file.to_owned())
    };
    installed
        .places
        .list()
        .unwrap()
        .into_iter()
        .map(row)
        .collect()
}

/// PLG-07's order at the Host layer: the reserved names, the user's plugins
/// by name, one row for a plugin's two files, then what can never run.
#[test]
fn a_list_ends_with_the_files_that_never_run() {
    let installed = Installed::new();
    let plugins = installed.plugins();
    install(&plugins, "zed", b"");
    install(&plugins, "able", b"");
    fs::write(plugins.join("climon2-transport-lone.toml"), "").unwrap();
    for stray in [
        "README".to_owned(),
        executable("none"),
        executable("a.b"),
        executable("ssh"),
        "climon2-transport-ngrok.toml".to_owned(),
    ] {
        fs::write(plugins.join(stray), "").unwrap();
    }
    install(&installed.version(), "extra", b"web = true");
    let plugin = |from, text: &str| (from, text.to_owned(), executable(text));
    let never = |what: &str, file: String| (Origin::Plugins, what.to_owned(), file);
    let mut expected: Vec<_> = RESERVED.map(|text| plugin(Origin::Climon2, text)).into();
    expected.extend(["able", "lone", "zed"].map(|text| plugin(Origin::Plugins, text)));
    expected.extend([
        never("reserved ngrok", "climon2-transport-ngrok.toml".to_owned()),
        never("reserved ssh", executable("ssh")),
        never("misnamed", "README".to_owned()),
        never("misnamed", executable("a.b")),
        never("misnamed", executable("none")),
    ]);
    assert_eq!(rows(&installed), expected);
}

/// A list says what loading each plugin would, and whether its options
/// file, in the home itself, exists.
#[test]
fn a_listed_plugin_carries_its_check_and_its_options_file() {
    let installed = Installed::new();
    let plugins = installed.plugins();
    install(&plugins, "good", b"web = true\nlink = [\"relay\"]");
    fs::write(plugins.join("climon2-transport-lone.toml"), "web = true").unwrap();
    let options = installed.home().join("transport-good.toml");
    assert_eq!(installed.places.options_file(&name("good")), options);
    fs::write(options, "").unwrap();
    let listed = installed.places.list().unwrap();
    let found = |text: &str| {
        listed.iter().find_map(|row| match &row.found {
            Found::Plugin {
                name,
                loaded,
                options_file,
            } if name.as_str() == text => Some((loaded.clone(), *options_file)),
            _ => None,
        })
    };
    let (loaded, options_file) = found("good").unwrap();
    let roles: Vec<_> = loaded.unwrap().roles().collect();
    assert_eq!(roles, [Role::Web, Role::Relay]);
    assert!(options_file);
    for absent in ["lone", "ssh"] {
        let expected = Some((Err(NotLoaded::NOT_INSTALLED), false));
        assert_eq!(found(absent), expected, "{absent}");
    }
}

/// A `plugins` that cannot be listed is an error naming it, never an empty
/// list.
#[test]
fn a_plugins_folder_that_cannot_be_read_is_an_error() {
    let installed = Installed::new();
    let plugins = installed.home().join("plugins");
    fs::write(&plugins, "a file").unwrap();
    let error = installed.places.list().unwrap_err().to_string();
    let expected = format!("cannot read {}: ", plugins.display());
    assert!(error.starts_with(&expected), "{error}");
}
