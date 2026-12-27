//! #1325 (spec #1300; resolution #1142, item 1): `c2 web` and `c2 w` hand
//! off to the web monitor's executable of the CLI's own version. The web
//! monitor here is a script that records how it was started.
#![cfg(unix)]

use climon2_test_term::copy_executable;
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Command, Output},
};

const VERSION: &str = "1.2.3";

/// An executable home holding this CLI in a version folder, and nothing else.
fn executable_home(root: &Path) -> PathBuf {
    let folder = root.join("executable home").join(VERSION);
    fs::create_dir_all(&folder).unwrap();
    let cli = folder.join("climon2-cli");
    copy_executable(Path::new(env!("CARGO_BIN_EXE_climon2-cli")), &cli);
    cli
}

/// A web monitor that writes its arguments, one per line, and exits 7.
fn recording_web_monitor(cli: &Path, record: &Path) {
    let web = cli.with_file_name("climon2-web");
    let script = format!(
        "#!/bin/sh\nprintf '%s\\n' \"$0\" \"$@\" > '{}'\nexit 7\n",
        record.display()
    );
    // Written beside it and copied by `cp`, so this process never holds the
    // script open for writing while another test's child is forked.
    let source = web.with_extension("source");
    fs::write(&source, script).unwrap();
    copy_executable(&source, &web);
    fs::set_permissions(&web, fs::Permissions::from_mode(0o755)).unwrap();
}

/// Runs `cli` with `args` in a cleared environment but `home`. A coverage
/// run's profile path is kept, so what the CLI ran before handing off, or
/// failing to, is counted.
fn run(cli: &Path, home: &Path, args: &[&str]) -> Output {
    let mut command = Command::new(cli);
    command.args(args).env_clear().env("CLIMON2_HOME", home);
    if let Some(profile) = std::env::var_os("LLVM_PROFILE_FILE") {
        command.env("LLVM_PROFILE_FILE", profile);
    }
    command.output().unwrap()
}

/// C1: both names run `climon2-web` of the CLI's own version, with no
/// argument: `--force` is the CLI's, for the home owner check.
#[test]
fn web_and_w_run_the_web_monitor_of_the_clis_own_version() {
    let root = tempfile::tempdir().unwrap();
    let root_path = root.path().canonicalize().unwrap();
    let cli = executable_home(&root_path);
    let record = root_path.join("started");
    recording_web_monitor(&cli, &record);
    let web = cli.with_file_name("climon2-web");
    for args in [&["web"][..], &["w"], &["web", "--force"], &["w", "-f"]] {
        let _ = fs::remove_file(&record);
        let output = run(&cli, &root_path.join("home"), args);
        // The web monitor's own status is the command's: the CLI was replaced.
        assert_eq!(output.status.code(), Some(7), "{args:?}: {output:?}");
        let started = fs::read_to_string(&record).unwrap();
        assert_eq!(
            started.lines().collect::<Vec<_>>(),
            [web.to_str().unwrap()],
            "{args:?}"
        );
    }
}

/// C6: the flags that replace a setting for one run are handed to the web
/// monitor in their long forms, whichever form was written, after
/// `--force`, which is the CLI's own.
#[test]
fn the_flags_of_web_are_handed_to_the_web_monitor_in_their_long_forms() {
    let root = tempfile::tempdir().unwrap();
    let root_path = root.path().canonicalize().unwrap();
    let cli = executable_home(&root_path);
    let record = root_path.join("started");
    recording_web_monitor(&cli, &record);
    let web = cli.with_file_name("climon2-web");
    let long = [
        "--port",
        "7399",
        "--address",
        "https://web.example.com",
        "--address",
        "https://tunnel.example.net:8443",
        "--transport",
        "none",
        "--no-console",
    ];
    let short = [
        "-C",
        "-a",
        "https://web.example.com",
        "-t",
        "none",
        "-a",
        "https://tunnel.example.net:8443",
        "-p",
        "7399",
    ];
    for args in [
        [&["web"][..], &long].concat(),
        [&["w"][..], &short].concat(),
        [&["web", "-f"][..], &short].concat(),
    ] {
        let _ = fs::remove_file(&record);
        let output = run(&cli, &root_path.join("home"), &args);
        assert_eq!(output.status.code(), Some(7), "{args:?}: {output:?}");
        let started = fs::read_to_string(&record).unwrap();
        let handed = [&[web.to_str().unwrap()][..], &long].concat();
        assert_eq!(started.lines().collect::<Vec<_>>(), handed, "{args:?}");
    }
    assert!(!root_path.join("home/config.toml").exists());
}

#[test]
fn a_version_without_a_web_monitor_fails_naming_the_version() {
    let root = tempfile::tempdir().unwrap();
    let root_path = root.path().canonicalize().unwrap();
    let cli = executable_home(&root_path);
    let output = run(&cli, &root_path.join("home"), &["web"]);
    assert_eq!(output.status.code(), Some(125), "{output:?}");
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(
        stderr.starts_with("climon2: error: cannot start the climon2 1.2.3 web monitor: "),
        "{stderr}"
    );
    assert!(stderr.contains("(logs: "), "{stderr}");
}

/// C7: a usage error is answered with status 2 before the home is touched
/// and before any web monitor starts.
#[test]
fn a_web_usage_error_starts_nothing_and_touches_no_home() {
    let root = tempfile::tempdir().unwrap();
    let root_path = root.path().canonicalize().unwrap();
    let cli = executable_home(&root_path);
    let record = root_path.join("started");
    recording_web_monitor(&cli, &record);
    let home = root_path.join("home");
    for args in [
        &["web", "extra"][..],
        &["w", "-z"],
        &["web", "-f", "-f"],
        &["web", "-p", "0"],
        &["web", "-a", "http://web.example.com"],
        &["web", "-t", "None"],
        &["web", "-p"],
    ] {
        let output = run(&cli, &home, args);
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(stderr.starts_with("climon2: error: "), "{stderr}");
        assert!(
            stderr.ends_with(
                "\nusage: c2 web [-f] [-p <port>] [-a <https origin>]... [-t <name>|none] \
                 [-C] [<verb>]\nRun 'c2 web --help' for more.\n"
            ),
            "{stderr}"
        );
    }
    assert!(!record.exists());
    assert!(!home.exists());
}
