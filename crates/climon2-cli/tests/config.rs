//! `c2 config` (#1055) as its user runs it: it prints the commented view of
//! the home's `config.toml` and exits 0, refuses a path that is no setting
//! with 125, and reads without the home owner check, creating nothing.
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

fn cli(home: &Path, arguments: &[&str]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_climon2-cli"));
    command
        .args(arguments)
        .env("CLIMON2_HOME", home)
        .env_remove("CLIMON2_LOG");
    command.output().unwrap()
}

fn stdout(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).unwrap()
}

/// A home with `text` as its `config.toml`, owned by another machine.
fn home(root: &Path, text: &str) -> PathBuf {
    let home = root.join("home");
    fs::create_dir(&home).unwrap();
    fs::write(home.join("config.toml"), text).unwrap();
    fs::write(
        home.join("owner"),
        r#"{"machine_id":"another-machine","pid_namespace":1}"#,
    )
    .unwrap();
    home
}

const THREE: &str = "\
[client]
escape_prefix = \"Ctrl+A\"
[scrollback]
max_rows = 50000
[monitor]
bell = true
[tui]
show_key_hint = false
";

#[test]
fn config_and_c_show_the_file_whoever_owns_the_home() {
    let root = tempfile::tempdir().unwrap();
    let home = home(root.path(), THREE);
    let output = cli(&home, &["config"]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    let shown = stdout(&output);
    let file = home.join("config.toml");
    let version = env!("CARGO_PKG_VERSION");
    let first = format!(
        "# {} sets 2 of climon2 {version}'s settings.\n",
        file.display()
    );
    assert!(shown.starts_with(&first), "{shown}");
    assert!(
        shown.contains("\n# Default: 10000\nmax_rows = 50000\n"),
        "{shown}"
    );
    assert!(
        shown.contains("\n#   monitor.bell    (since climon2 0.1.0;"),
        "{shown}"
    );
    assert!(
        shown.ends_with("\n#   tui.show_key_hint    (did you mean tui.show_key_hints?)\n"),
        "{shown}"
    );
    assert_eq!(cli(&home, &["c"]).stdout, output.stdout);
    let names: Vec<_> = fs::read_dir(&home)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(names.len(), 2, "nothing created: {names:?}");
}

#[test]
fn the_options_and_a_path_narrow_the_view() {
    let root = tempfile::tempdir().unwrap();
    let home = home(root.path(), THREE);
    let changed = stdout(&cli(&home, &["config", "-c"]));
    assert!(!changed.contains("take_control_key"), "{changed}");
    assert!(
        changed.contains("\nescape_prefix = \"Ctrl+A\"\n"),
        "{changed}"
    );
    let one = stdout(&cli(&home, &["config", "scrollback.max_rows", "--changed"]));
    assert!(one.ends_with("\n\n[scrollback]\n# Rows of history a session keeps for redrawing; 0 keeps none. 0 to 100000.\n# Default: 10000\nmax_rows = 50000\n"), "{one}");
    fs::write(home.join("config.toml"), "= not toml").unwrap();
    let defaults = cli(&home, &["config", "--defaults"]);
    assert_eq!(defaults.status.code(), Some(0), "{defaults:?}");
    assert!(
        stdout(&defaults).starts_with("# Every climon2 "),
        "{defaults:?}"
    );
    assert_eq!(cli(&home, &["config", "-d"]).stdout, defaults.stdout);
}

#[test]
fn a_path_that_is_no_setting_exits_125_with_a_suggestion() {
    let root = tempfile::tempdir().unwrap();
    let home = home(root.path(), "");
    let output = cli(&home, &["config", "scrollbak.max_rows"]);
    assert_eq!(output.status.code(), Some(125));
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert_eq!(
        stderr,
        "climon2: error: scrollbak.max_rows is not a setting. Did you mean scrollback.max_rows?\n"
    );
    assert!(output.stdout.is_empty());
    let retired = cli(&home, &["config", "monitor.bell"]);
    assert_eq!(retired.status.code(), Some(0));
    assert!(
        stdout(&retired).starts_with("# monitor.bell is no longer used"),
        "{retired:?}"
    );
}

#[test]
fn defaults_with_changed_is_a_usage_error() {
    let root = tempfile::tempdir().unwrap();
    let output = cli(&root.path().join("home"), &["config", "-d", "-c"]);
    assert_eq!(output.status.code(), Some(2));
    let two = cli(&root.path().join("home"), &["config", "tui", "client"]);
    assert_eq!(two.status.code(), Some(2));
}

#[test]
fn with_no_climon2_home_it_works_and_creates_nothing() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path().join("home");
    let output = cli(&home, &["config"]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let first = format!(
        "# No {}: every setting is at its default.\n",
        home.join("config.toml").display()
    );
    assert!(stdout(&output).starts_with(&first), "{output:?}");
    assert!(!home.exists());
    assert_eq!(fs::read_dir(root.path()).unwrap().count(), 0);
}

#[test]
fn a_file_with_a_mistake_is_shown_marked_and_exits_125() {
    let root = tempfile::tempdir().unwrap();
    let home = home(root.path(), "[monitor.limits.ui]\nfps = 500\n");
    let output = cli(&home, &["config"]);
    assert_eq!(output.status.code(), Some(125), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    let shown = stdout(&output);
    assert!(
        shown
            .contains("\n# INVALID: must be an integer from 1 to 120.\n# Default: 30\nfps = 500\n"),
        "{shown}"
    );
    assert!(
        shown.ends_with("\n# exec, monitor and web refuse this file.\n"),
        "{shown}"
    );
}

#[test]
fn a_file_only_the_terminal_model_check_refuses_names_the_two_monitors() {
    let root = tempfile::tempdir().unwrap();
    let home = home(
        root.path(),
        "monitor.limits.memory.client_bytes = 16777216\n",
    );
    let output = cli(&home, &["config", "--changed"]);
    assert_eq!(output.status.code(), Some(125), "{output:?}");
    let shown = stdout(&output);
    assert!(
        shown.contains("may not exceed monitor.limits.memory.client_bytes (16777216)\n# monitor and web refuse this file.\n"),
        "{shown}"
    );
}

#[test]
fn a_file_that_is_not_toml_prints_two_lines_and_exits_125() {
    let root = tempfile::tempdir().unwrap();
    let home = home(root.path(), "= not toml");
    for arguments in [&["config"][..], &["config", "--json", "tui"]] {
        let output = cli(&home, arguments);
        assert_eq!(output.status.code(), Some(125), "{output:?}");
        assert!(output.stdout.is_empty(), "{output:?}");
        let stderr = String::from_utf8(output.stderr).unwrap();
        let lines: Vec<&str> = stderr.lines().collect();
        assert_eq!(lines.len(), 2, "{stderr}");
        assert!(
            lines[0].starts_with("climon2: error: config.toml is malformed: "),
            "{stderr}"
        );
        assert_eq!(
            lines[1],
            "Its settings cannot be shown. 'c2 config --defaults' still prints every default."
        );
    }
}

#[test]
fn json_is_one_object_for_programs() {
    let root = tempfile::tempdir().unwrap();
    let home = home(root.path(), THREE);
    let output = cli(&home, &["config", "-j", "scrollback"]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let object: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let file = home.join("config.toml").display().to_string();
    assert_eq!(object["config"], serde_json::json!(file));
    assert_eq!(object["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(
        object["settings"],
        serde_json::json!([{
            "path": "scrollback.max_rows",
            "value": 50000,
            "from": "config.toml",
            "default": 10000,
            "allowed": "0 to 100000.",
            "description": "Rows of history a session keeps for redrawing; 0 keeps none.",
        }])
    );
    assert_eq!(object["unknown"], serde_json::json!([]));
}

#[test]
fn help_lists_config() {
    let root = tempfile::tempdir().unwrap();
    let help = stdout(&cli(root.path(), &["--help"]));
    assert!(help.contains("\n  config, c "), "{help}");
}
