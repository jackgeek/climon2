//! The Plugin layer of WPLG-01, up to the start, and of WPLG-02 (#2440):
//! the host's code checks real files on Windows before it starts anything.
//! The start itself is #2441's, so a plugin that passes is only looked up
//! here and never started.
#![cfg(windows)]

use climon2_core::{layout::HomeLayout, plugin::PluginName};
use climon2_plugin_host::{
    Files, Found, NotLoaded, Places, Plugin, Programs, Role, Serving, Snapshot, Standing,
};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

/// The Users group, by the identifier `icacls` takes.
const USERS: &str = "*S-1-5-32-545";

/// A home with an empty `plugins` folder and a version folder, made as
/// their user and the installer make them.
struct Setup {
    root: tempfile::TempDir,
}

impl Setup {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let setup = Self { root };
        fs::create_dir(setup.version()).unwrap();
        fs::create_dir_all(setup.plugins()).unwrap();
        setup
    }

    fn version(&self) -> PathBuf {
        self.root.path().join("version")
    }

    fn plugins(&self) -> PathBuf {
        self.home().plugins()
    }

    fn home(&self) -> HomeLayout {
        HomeLayout::at(&self.root.path().join("home")).unwrap()
    }

    fn places(&self) -> Places {
        Places::new(&self.version(), &self.home())
    }

    fn load(&self, name: &str) -> Result<Files, NotLoaded> {
        self.places().load(&plugin(name), Role::Web)
    }

    /// The sentence a host gives when it is asked to start `name`.
    fn refused(&self, name: &str) -> String {
        let home = self.home();
        let plugin = Plugin::start(
            Programs::new(&home),
            &self.places(),
            &Snapshot::take(&home),
            plugin(name),
            Serving::Web { port: 49_152 },
            Duration::from_secs(3600),
        );
        assert!(plugin.finished());
        match plugin.standing() {
            Standing::NotLoaded(refusal) => refusal.to_string(),
            other => panic!("the plugin is {other:?}"),
        }
    }
}

fn plugin(name: &str) -> PluginName {
    PluginName::parse(name).unwrap()
}

fn install(folder: &Path, name: &str) {
    fs::write(folder.join(format!("{name}.exe")), "never run").unwrap();
    fs::write(folder.join(format!("{name}.toml")), "web = true").unwrap();
}

/// WPLG-02: plugins in both places pass as they were put there.
#[test]
fn wplg_02_plugins_in_both_places_pass_untouched() {
    let setup = Setup::new();
    for (folder, name) in [(setup.version(), "tailscale"), (setup.plugins(), "foo")] {
        let file = format!("climon2-transport-{name}");
        install(&folder, &file);
        let expected = Files {
            executable: folder.join(format!("{file}.exe")),
            metadata: folder.join(format!("{file}.toml")),
        };
        assert_eq!(setup.load(name), Ok(expected));
    }
}

/// WPLG-02: a plugin others may change is not started, and the sentence
/// names the path and the account. Nothing is repaired.
#[test]
fn wplg_02_a_plugin_others_may_change_is_named_and_not_started() {
    let setup = Setup::new();
    let plugins = setup.plugins();
    install(&plugins, "climon2-transport-foo");
    let parts = [
        // The folder's fault is found before the metadata file's.
        plugins.join("climon2-transport-foo.toml"),
        plugins.clone(),
        plugins.join("climon2-transport-foo.exe"),
    ];
    let (mut before, mut after) = (String::new(), String::new());
    for path in parts {
        let granted = Command::new("icacls.exe")
            .arg(&path)
            .args(["/grant", &format!("{USERS}:(M)")])
            .output()
            .unwrap();
        assert!(granted.status.success(), "{granted:?}");
        before.push_str(&listed(&path));
        // The account's name is in the machine's own language.
        let sentence = setup.refused("foo");
        let begins = format!("{} can be changed by ", path.display());
        assert!(sentence.starts_with(&begins), "{sentence}");
        let account = sentence[begins.len()..].split(':').next().unwrap();
        assert!(before.contains(account), "{account} in {before}");
        let ends = ": only you and Administrators may change it";
        assert!(sentence.ends_with(ends), "{sentence}");
        after.push_str(&listed(&path));
    }
    assert_eq!(before, after);
}

fn listed(path: &Path) -> String {
    let output = Command::new("icacls.exe").arg(path).output().unwrap();
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// WPLG-01: only the `.exe` is the plugin, by the one path climon2 builds.
/// Files that `PATHEXT` would find in its place are never it.
#[test]
fn wplg_01_only_an_exe_is_a_plugin() {
    let setup = Setup::new();
    let plugins = setup.plugins();
    let name = "climon2-transport-foo";
    install(&plugins, name);
    let others = ["cmd", "bat", "com", "ps1", "py"];
    for extension in others {
        fs::write(plugins.join(format!("{name}.{extension}")), "never run").unwrap();
    }
    let executable = plugins.join(format!("{name}.exe"));
    assert_eq!(setup.load("foo").unwrap().executable, executable);
    let never = |setup: &Setup| {
        let listed = setup.places().list().unwrap();
        let never = |row: &&_| matches!(row, Found::NeverRun(_));
        let found: Vec<_> = listed.into_iter().map(|row| row.found).collect();
        found.iter().filter(never).count()
    };
    assert_eq!(never(&setup), others.len());

    fs::remove_file(&executable).unwrap();
    assert_eq!(setup.refused("foo"), "not installed");
    assert_eq!(never(&setup), others.len());
}

/// WPLG-01: a mixed-case file is found and listed under its name in lower
/// case, as the file system ignores case.
#[test]
fn wplg_01_a_mixed_case_file_is_found_by_its_lower_case_name() {
    let setup = Setup::new();
    install(&setup.plugins(), "Climon2-Transport-Foo");
    assert!(setup.load("foo").is_ok());
    let listed = setup.places().list().unwrap();
    let row = listed.last().unwrap();
    assert_eq!(listed.len(), 5);
    let Found::Plugin { name, loaded, .. } = &row.found else {
        panic!("{row:?}");
    };
    assert_eq!((name.as_str(), loaded.is_ok()), ("foo", true));
}
