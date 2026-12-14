//! `c2 config set` and `c2 config unset` (#1058) as their user runs them:
//! what is printed, the exit code, and the file's bytes afterwards. A
//! refusal leaves the bytes and the modification time alone; a change is
//! swapped in whole, through a symbolic link, with the file's permissions
//! kept. Neither verb runs the home owner check or leaves anything else
//! in the home.
use filetime::FileTime;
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

fn stderr(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).unwrap()
}

/// When the file's bytes were last written, set long ago so that any
/// write shows.
const LONG_AGO: i64 = 1_000_000_000;

fn modified(file: &Path) -> FileTime {
    FileTime::from_last_modification_time(&fs::metadata(file).unwrap())
}

/// A home with `text` as its `config.toml`, owned by another machine.
fn home(root: &Path, text: &str) -> PathBuf {
    let home = root.join("home");
    fs::create_dir(&home).unwrap();
    let owner = r#"{"machine_id":"another-machine","pid_namespace":1}"#;
    fs::write(home.join("owner"), owner).unwrap();
    let file = home.join("config.toml");
    fs::write(&file, text).unwrap();
    filetime::set_file_mtime(&file, FileTime::from_unix_time(LONG_AGO, 0)).unwrap();
    home
}

fn names(folder: &Path) -> Vec<String> {
    let entries = fs::read_dir(folder).unwrap();
    let mut names: Vec<String> = entries
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

const REMINDER: &str = "Programs already running keep the value they started with.\n";
const MINE: &str = "# mine\r\n[scrollback]\r\nmax_rows = 20_000 # rows I like\r\n\r\n[client]\r\nescape_prefix = \"Ctrl+A\"";

#[test]
fn set_changes_only_the_value_whoever_owns_the_home() {
    let root = tempfile::tempdir().unwrap();
    let home = home(root.path(), MINE);
    let file = home.join("config.toml");
    let output = cli(&home, &["config", "set", "scrollback.max_rows", "50000"]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    assert_eq!(
        stdout(&output),
        format!(
            "scrollback.max_rows = 50000 in {} (was 20000)\n{REMINDER}",
            file.display()
        )
    );
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        MINE.replace("20_000", "50000")
    );
    assert_ne!(modified(&file).unix_seconds(), LONG_AGO);
    // No log, no temporary file, and the owner record as it was.
    assert_eq!(names(&home), ["config.toml", "owner"]);
    assert!(
        fs::read_to_string(home.join("owner"))
            .unwrap()
            .contains("another-machine")
    );
    // The shortcut and a text value typed without quotes.
    let output = cli(&home, &["c", "set", "client.escape_prefix", "Ctrl+B"]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(
        fs::read_to_string(&file)
            .unwrap()
            .ends_with("escape_prefix = \"Ctrl+B\"")
    );
}

#[test]
fn unset_removes_the_line_and_reports_a_setting_the_file_does_not_set() {
    let root = tempfile::tempdir().unwrap();
    let home = home(root.path(), MINE);
    let file = home.join("config.toml");
    let output = cli(&home, &["config", "unset", "scrollback.max_rows"]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(
        stdout(&output),
        format!(
            "scrollback.max_rows removed from {}; the default, 10000, applies.\n{REMINDER}",
            file.display()
        )
    );
    let left = MINE.replace("max_rows = 20_000 # rows I like\r\n", "");
    assert_eq!(fs::read_to_string(&file).unwrap(), left);
    filetime::set_file_mtime(&file, FileTime::from_unix_time(LONG_AGO, 0)).unwrap();
    let again = cli(&home, &["config", "unset", "scrollback.max_rows"]);
    assert_eq!(again.status.code(), Some(0), "{again:?}");
    assert_eq!(
        stdout(&again),
        format!(
            "{} does not set scrollback.max_rows; the default, 10000, applies.\n",
            file.display()
        )
    );
    assert_eq!(modified(&file).unix_seconds(), LONG_AGO);
    assert_eq!(names(&home), ["config.toml", "owner"]);
}

#[test]
fn each_refusal_exits_125_and_leaves_the_bytes_and_the_time() {
    let root = tempfile::tempdir().unwrap();
    let text = format!("{MINE}\r\ntake_control_key = \"Ctrl+]\"\r\n");
    let home = home(root.path(), &text);
    let file = home.join("config.toml");
    let refusals: [(&[&str], &str); 7] = [
        (
            &["set", "scrollbak.max_rows", "5"],
            "scrollbak.max_rows is not a setting. Did you mean scrollback.max_rows?",
        ),
        (
            &["set", "monitor.bell", "true"],
            "monitor.bell is no longer used",
        ),
        (
            &["set", "scrollback.max_rows", "100001"],
            "scrollback.max_rows cannot be 100001: scrollback.max_rows must be an integer from 0 to 100000",
        ),
        (
            &["set", "tui.color", "never"],
            "does not set tui.color, and `c2 config set` can only change a setting the file already sets.",
        ),
        (
            &["unset", "tui.status_bar.items"],
            "tui.status_bar.items is more than one line",
        ),
        (
            &["unset", "client.escape_prefix"],
            "client.escape_prefix cannot be removed: client: escape_prefix and take_control_key are the same key",
        ),
        (
            &["set", "client.take_control_key", "Ctrl+A"],
            "client.take_control_key cannot be \"Ctrl+A\": client: escape_prefix and take_control_key are the same key",
        ),
    ];
    for (arguments, reason) in refusals {
        let output = cli(&home, &[&["config"], arguments].concat());
        assert_eq!(output.status.code(), Some(125), "{output:?}");
        assert!(output.stdout.is_empty(), "{output:?}");
        let error = stderr(&output);
        assert!(error.starts_with("climon2: error: "), "{error}");
        assert!(error.contains(reason), "{error}");
        assert_eq!(fs::read_to_string(&file).unwrap(), text);
        assert_eq!(modified(&file).unix_seconds(), LONG_AGO);
    }
    assert_eq!(names(&home), ["config.toml", "owner"]);
    fs::write(&file, "= not toml").unwrap();
    let output = cli(&home, &["config", "unset", "scrollback.max_rows"]);
    assert_eq!(output.status.code(), Some(125), "{output:?}");
    assert!(stderr(&output).starts_with("climon2: error: config.toml is malformed: "));
    assert_eq!(fs::read_to_string(&file).unwrap(), "= not toml");
}

/// The monitor's terminal model check is one of the reads: a memory
/// ceiling too low to hold one session is refused as the monitor would.
#[test]
fn a_ceiling_too_low_for_one_session_is_refused_as_the_monitor_refuses_it() {
    let root = tempfile::tempdir().unwrap();
    let text = "[monitor.limits.memory]\ntotal_bytes = 1073741824\n";
    let home = home(root.path(), text);
    let total = "monitor.limits.memory.total_bytes";
    let output = cli(&home, &["config", "set", total, "1048576"]);
    assert_eq!(output.status.code(), Some(125), "{output:?}");
    let error = stderr(&output);
    assert!(
        error.starts_with(&format!("climon2: error: {total} cannot be 1048576: ")),
        "{error}"
    );
    assert_eq!(fs::read_to_string(home.join("config.toml")).unwrap(), text);
}

#[test]
fn set_repairs_an_invalid_file_and_says_what_is_still_wrong() {
    let root = tempfile::tempdir().unwrap();
    let home = home(
        root.path(),
        "[scrollback]\nmax_rows = 999999\n[monitor.limits.ui]\nfps = 500\n",
    );
    let file = home.join("config.toml");
    let output = cli(&home, &["config", "set", "scrollback.max_rows", "5"]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let still = format!(
        "{REMINDER}Still wrong in {}: monitor.limits.ui.fps must be an integer from 1 to 120\n",
        file.display()
    );
    assert!(stdout(&output).ends_with(&still), "{output:?}");
    let output = cli(&home, &["config", "set", "monitor.limits.ui.fps", "30"]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(
        stdout(&output).ends_with(&format!("(was 500)\n{REMINDER}")),
        "{output:?}"
    );
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "[scrollback]\nmax_rows = 5\n[monitor.limits.ui]\nfps = 30\n"
    );
}

#[test]
fn a_value_that_fits_because_a_limit_gives_way_names_the_limit() {
    let root = tempfile::tempdir().unwrap();
    let home = home(
        root.path(),
        "[monitor.limits.memory]\nhistory_bytes_per_session = 8388608\n",
    );
    let path = "monitor.limits.memory.history_bytes_per_session";
    let output = cli(&home, &["config", "set", path, "1073741824"]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let moved = format!(
        "\nmonitor.limits.memory.history_bytes_total is in use at 1073741824, to fit {path}.\n"
    );
    assert!(stdout(&output).contains(&moved), "{output:?}");
}

fn link(target: &Path, link: &Path) {
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, link).unwrap();
    #[cfg(windows)]
    std::os::windows::fs::symlink_file(target, link).unwrap();
}

#[test]
fn a_symbolic_link_is_followed_and_kept() {
    let root = tempfile::tempdir().unwrap();
    let home = home(root.path(), "");
    let dotfiles = root.path().join("dotfiles");
    fs::create_dir(&dotfiles).unwrap();
    let real = dotfiles.join("climon2.toml");
    fs::write(&real, "scrollback.max_rows = 5 # mine\n").unwrap();
    let file = home.join("config.toml");
    fs::remove_file(&file).unwrap();
    link(&real, &file);
    let output = cli(&home, &["config", "set", "scrollback.max_rows", "6"]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    // The message names the file as the user knows it.
    let said = format!("scrollback.max_rows = 6 in {} (was 5)\n", file.display());
    assert!(stdout(&output).starts_with(&said), "{output:?}");
    assert!(
        fs::symlink_metadata(&file)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert_eq!(
        fs::read_to_string(&real).unwrap(),
        "scrollback.max_rows = 6 # mine\n"
    );
    assert_eq!(names(&dotfiles), ["climon2.toml"]);
    assert_eq!(names(&home), ["config.toml", "owner"]);
}

#[cfg(unix)]
#[test]
fn the_file_keeps_its_permissions() {
    use std::os::unix::fs::PermissionsExt;
    let root = tempfile::tempdir().unwrap();
    let home = home(root.path(), "scrollback.max_rows = 5\n");
    let file = home.join("config.toml");
    for mode in [0o640, 0o600, 0o666] {
        fs::set_permissions(&file, fs::Permissions::from_mode(mode)).unwrap();
        let output = cli(
            &home,
            &["config", "set", "scrollback.max_rows", &mode.to_string()],
        );
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        let kept = fs::metadata(&file).unwrap().permissions().mode() & 0o7777;
        assert_eq!(kept, mode, "{mode:o}");
    }
}

#[test]
fn a_file_the_user_may_not_write_is_refused_and_left() {
    let root = tempfile::tempdir().unwrap();
    let home = home(root.path(), "scrollback.max_rows = 5\n");
    let file = home.join("config.toml");
    let mut permissions = fs::metadata(&file).unwrap().permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&file, permissions.clone()).unwrap();
    let output = cli(&home, &["config", "set", "scrollback.max_rows", "6"]);
    assert_eq!(output.status.code(), Some(125), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    let error = format!("climon2: error: cannot write {}: ", file.display());
    assert!(stderr(&output).starts_with(&error), "{output:?}");
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "scrollback.max_rows = 5\n"
    );
    assert_eq!(modified(&file).unix_seconds(), LONG_AGO);
    assert_eq!(names(&home), ["config.toml", "owner"]);
    // So that the scratch folder can be removed on Windows.
    #[allow(clippy::permissions_set_readonly_false)]
    permissions.set_readonly(false);
    fs::set_permissions(&file, permissions).unwrap();
}

#[test]
fn a_config_toml_that_cannot_be_read_is_refused() {
    let root = tempfile::tempdir().unwrap();
    let home = home(root.path(), "");
    fs::remove_file(home.join("config.toml")).unwrap();
    fs::create_dir(home.join("config.toml")).unwrap();
    let output = cli(&home, &["config", "unset", "scrollback.max_rows"]);
    assert_eq!(output.status.code(), Some(125), "{output:?}");
    let error = stderr(&output);
    assert!(
        error.starts_with("climon2: error: cannot read config.toml: "),
        "{error}"
    );
    assert_eq!(names(&home), ["config.toml", "owner"]);
}

#[test]
fn with_no_file_set_is_refused_unset_reports_and_nothing_is_created() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path().join("home");
    let output = cli(&home, &["config", "set", "scrollback.max_rows", "5"]);
    assert_eq!(output.status.code(), Some(125), "{output:?}");
    assert!(
        stderr(&output).contains("does not set scrollback.max_rows"),
        "{output:?}"
    );
    let output = cli(&home, &["config", "unset", "scrollback.max_rows"]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(
        stdout(&output).contains("does not set scrollback.max_rows; the default, 10000, applies.")
    );
    assert_eq!(fs::read_dir(root.path()).unwrap().count(), 0);
}

#[test]
fn the_verbs_take_exactly_their_words() {
    let root = tempfile::tempdir().unwrap();
    let home = home(root.path(), "scrollback.max_rows = 5\n");
    for arguments in [
        &["config", "set"][..],
        &["config", "set", "scrollback.max_rows"],
        &["config", "set", "scrollback.max_rows", "5", "6"],
        &["config", "unset"],
        &["config", "unset", "scrollback.max_rows", "5"],
        &["config", "set", "--defaults", "scrollback.max_rows"],
    ] {
        let output = cli(&home, arguments);
        assert_eq!(output.status.code(), Some(2), "{arguments:?} {output:?}");
    }
    assert_eq!(
        fs::read_to_string(home.join("config.toml")).unwrap(),
        "scrollback.max_rows = 5\n"
    );
    let help = stdout(&cli(&home, &["config", "--help"]));
    assert!(
        help.contains(
            "\n  set    Change one setting that config.toml sets\n         <path> <value>\n"
        ),
        "{help}"
    );
    assert!(help.contains("\n  unset  Remove one setting from config.toml, so its default applies\n         <path>\n"), "{help}");
}
