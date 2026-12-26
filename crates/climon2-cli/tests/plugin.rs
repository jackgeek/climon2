//! `c2 plugin list` (#2388) as its user runs it, from a version folder of
//! its own: PLG-07 (Contract), and PLG-01's misplaced plugins on `PATH` and
//! in the working directory.
use serde_json::{Value, json};
use std::{
    env::consts::EXE_SUFFIX,
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

/// An installed CLI and a climon2 home. Every plugin put in it records that
/// it ran, should anything run it.
struct Setup {
    root: tempfile::TempDir,
}

impl Setup {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let setup = Self { root };
        for folder in [setup.version(), setup.home(), setup.elsewhere()] {
            fs::create_dir_all(folder).unwrap();
        }
        let cli = Path::new(env!("CARGO_BIN_EXE_climon2-cli"));
        copy_executable(cli, &setup.cli());
        setup
    }

    /// Canonical, as the CLI names its own version folder.
    fn root(&self) -> PathBuf {
        climon2_platform::runtime::canonical_home(self.root.path()).unwrap()
    }

    fn version(&self) -> PathBuf {
        self.root().join("install").join("1.2.3")
    }

    fn cli(&self) -> PathBuf {
        self.version().join(format!("climon2-cli{EXE_SUFFIX}"))
    }

    fn home(&self) -> PathBuf {
        self.root().join("home")
    }

    fn plugins(&self) -> PathBuf {
        self.home().join("plugins")
    }

    /// The working directory, which is also on `PATH`.
    fn elsewhere(&self) -> PathBuf {
        self.root().join("elsewhere")
    }

    fn ran(&self) -> PathBuf {
        self.root().join("a plugin ran")
    }

    /// A plugin's executable, called `file`, in `folder`.
    fn executable(&self, folder: &Path, file: &str) -> String {
        let script = self.root().join("script");
        let text = format!("#!/bin/sh\necho ran >> '{}'\n", self.ran().display());
        fs::write(&script, text).unwrap();
        let path = folder.join(file);
        copy_executable(&script, &path);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        }
        path.to_str().unwrap().to_owned()
    }

    /// Both files of the plugin `name`; gives its executable's path.
    fn install(&self, folder: &Path, name: &str, metadata: &str) -> String {
        let file = format!("climon2-transport-{name}.toml");
        fs::write(folder.join(file), metadata).unwrap();
        self.executable(folder, &format!("climon2-transport-{name}{EXE_SUFFIX}"))
    }

    fn run(&self, arguments: &[&str]) -> Output {
        let elsewhere = self.elsewhere();
        let path = std::env::var_os("PATH").unwrap_or_default();
        let folders = [elsewhere.clone()].into_iter();
        let path = std::env::join_paths(folders.chain(std::env::split_paths(&path))).unwrap();
        let output = Command::new(self.cli())
            .args(arguments)
            .current_dir(elsewhere)
            .env("PATH", path)
            .env("CLIMON2_HOME", self.home())
            .env_remove("CLIMON2_LOG")
            .output()
            .unwrap();
        assert!(!self.ran().exists(), "a plugin was started");
        output
    }

    fn printed(&self, arguments: &[&str]) -> String {
        let output = self.run(arguments);
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        assert!(output.stderr.is_empty(), "{output:?}");
        String::from_utf8(output.stdout).unwrap()
    }

    fn objects(&self) -> Value {
        serde_json::from_str(&self.printed(&["plugin", "list", "--json"])).unwrap()
    }
}

#[cfg(unix)]
use climon2_test_term::copy_executable;
/// Nothing on Windows keeps a file another thread's child inherited from
/// being started.
#[cfg(windows)]
fn copy_executable(from: &Path, to: &Path) {
    fs::copy(from, to).unwrap();
}

/// The PLG-07 installation: the four first-party plugins, a good third-party
/// one with an options file, one with no metadata file, a file with a
/// reserved name and one whose name fails the grammar. Gives the paths in
/// the order they are listed.
fn plg_07(setup: &Setup) -> Vec<String> {
    let (version, plugins) = (setup.version(), setup.plugins());
    fs::create_dir(&plugins).unwrap();
    let both = "web = true\nlink = [\"hub\", \"relay\"]";
    let paths = vec![
        setup.install(&version, "tailscale", both),
        setup.install(&version, "devtunnel", both),
        setup.install(&version, "ngrok", "web = true\nlink = [\"relay\"]"),
        setup.install(&version, "ssh", "link = [\"hub\"]"),
        setup.executable(&plugins, &format!("climon2-transport-bare{EXE_SUFFIX}")),
        setup.install(&plugins, "mytunnel", "web = true"),
        setup.executable(&plugins, &format!("climon2-transport-ssh{EXE_SUFFIX}")),
        setup.executable(&plugins, "climon2-transport-My.Tunnel.sh"),
    ];
    fs::write(setup.home().join("transport-mytunnel.toml"), "port = 1").unwrap();
    let config = "[web]\ntransport = \"mytunnel\"\n[relay]\ntransport = \"ssh\"\n";
    fs::write(setup.home().join("config.toml"), config).unwrap();
    paths
}

/// PLG-07: one row per reserved name and per file, the two files that never
/// run last, and no plugin started.
#[test]
fn plg_07_the_table_has_a_row_for_every_name_and_file() {
    let setup = Setup::new();
    let paths = plg_07(&setup);
    let shown = setup.printed(&["plugin", "list"]);
    let rows = [
        "NAME       KIND       FROM     SUPPORTS                   CHECK                         USED BY  OPTIONS  PATH",
        "tailscale  transport  climon2  web, link hub, link relay  ok                            -        -        ",
        "devtunnel  transport  climon2  web, link hub, link relay  ok                            -        -        ",
        "ngrok      transport  climon2  web, link relay            ok                            -        -        ",
        "ssh        transport  climon2  link hub                   ok                            relay    -        ",
        "bare       transport  plugins  -                          its metadata file is missing  -        -        ",
        "mytunnel   transport  plugins  web                        ok                            web      yes      ",
        "ssh        transport  plugins  -                          reserved name, never run      -        -        ",
        "-          transport  plugins  -                          not a plugin name             -        -        ",
    ];
    let ends = [String::new()].into_iter().chain(paths);
    let expected: String = rows
        .iter()
        .zip(ends)
        .map(|(row, path)| format!("{row}{path}\n"))
        .collect();
    assert_eq!(shown, expected);
    assert_eq!(setup.printed(&["p", "l"]), shown);
}

/// PLG-07: the JSON form has the same rows.
#[test]
fn plg_07_the_json_form_has_the_same_rows() {
    let setup = Setup::new();
    let paths = plg_07(&setup);
    let supports = |web: bool, link: &[&str]| json!({"web": web, "link": link});
    let both = supports(true, &["hub", "relay"]);
    let rows = [
        (json!("tailscale"), "climon2", both.clone(), "ok"),
        (json!("devtunnel"), "climon2", both, "ok"),
        (json!("ngrok"), "climon2", supports(true, &["relay"]), "ok"),
        (json!("ssh"), "climon2", supports(false, &["hub"]), "ok"),
        (
            json!("bare"),
            "plugins",
            Value::Null,
            "its metadata file is missing",
        ),
        (json!("mytunnel"), "plugins", supports(true, &[]), "ok"),
        (
            json!("ssh"),
            "plugins",
            Value::Null,
            "reserved name, never run",
        ),
        (Value::Null, "plugins", Value::Null, "not a plugin name"),
    ];
    let used = [&[][..], &[], &[], &["relay"], &[], &["web"], &[], &[]];
    let mut expected = Vec::new();
    for (index, (name, from, supports, check)) in rows.into_iter().enumerate() {
        expected.push(json!({
            "name": name,
            "kind": "transport",
            "from": from,
            "supports": supports,
            "check": check,
            "used_by": used[index],
            "options_file": index == 5,
            "path": paths[index],
        }));
    }
    assert_eq!(setup.objects(), Value::Array(expected));
    let short = setup.printed(&["p", "l", "-j"]);
    assert_eq!(short, setup.printed(&["plugin", "list", "--json"]));
}

/// PLG-01: a plugin on `PATH`, in the working directory or, with a name of
/// its own, in the version folder is not found, and neither the `plugins`
/// folder nor anything else is created.
#[test]
fn plg_01_a_plugin_anywhere_else_is_not_found_and_nothing_is_created() {
    let setup = Setup::new();
    setup.install(&setup.elsewhere(), "ssh", "link = [\"hub\"]");
    setup.install(&setup.elsewhere(), "x", "web = true");
    setup.install(&setup.version(), "x", "web = true");
    let objects = setup.objects();
    let seen: Vec<_> = objects
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            (
                row["name"].as_str().unwrap(),
                row["check"].as_str().unwrap(),
            )
        })
        .collect();
    let expected = ["tailscale", "devtunnel", "ngrok", "ssh"].map(|name| (name, "not installed"));
    assert_eq!(seen, expected);
    assert_eq!(fs::read_dir(setup.home()).unwrap().count(), 0);
    fs::remove_dir(setup.home()).unwrap();
    assert_eq!(setup.objects(), objects);
    assert!(!setup.home().exists());
}

/// A plugin's metadata file is a third party's: nothing it wrote reaches
/// the terminal, and a file's own name is shown with its control characters
/// escaped.
#[test]
fn a_third_partys_text_never_controls_the_terminal() {
    let setup = Setup::new();
    let plugins = setup.plugins();
    fs::create_dir(&plugins).unwrap();
    let metadata = "web = true\nlink = [\"\\u001B[31mhub\"]\n\"\\u001B]0;x\" = \"\\u0007\"";
    setup.install(&plugins, "sly", metadata);
    // Windows allows no control character in a file name.
    if cfg!(unix) {
        fs::write(plugins.join("a\u{1b}[31mb"), "").unwrap();
    }
    let shown = setup.printed(&["plugin", "list"]);
    let controls = |c: char| c.is_control() && c != '\n';
    assert!(!shown.contains(controls), "{shown:?}");
    assert!(shown.contains("\nsly        transport  plugins  web       ok "));
    assert_eq!(shown.contains("a\\u{1b}[31mb\n"), cfg!(unix), "{shown}");
}

/// A `config.toml` that is not TOML leaves the uses unknown, so the command
/// fails and says so rather than show a plugin as unused.
#[test]
fn a_malformed_config_file_is_an_error() {
    let setup = Setup::new();
    fs::write(setup.home().join("config.toml"), "web = ").unwrap();
    let output = setup.run(&["plugin", "list"]);
    assert_eq!(output.status.code(), Some(125), "{output:?}");
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8(output.stderr).unwrap();
    let expected = "climon2: error: config.toml is malformed: ";
    assert!(stderr.starts_with(expected), "{stderr}");
}
