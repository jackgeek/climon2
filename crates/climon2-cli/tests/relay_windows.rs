//! #499 (spec #488, RLY-01) on Windows: `c2 relay` and `c2 r` hand off to
//! the relay executable of the CLI's own version, and a version without one
//! fails naming it, as `tests/relay.rs` checks on Unix.
#![cfg(windows)]

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

const VERSION: &str = "1.2.3";

/// An executable home holding this CLI in a version folder, and nothing else.
fn executable_home(root: &Path) -> PathBuf {
    let folder = root.join("executable home").join(VERSION);
    fs::create_dir_all(&folder).unwrap();
    let cli = folder.join("climon2-cli.exe");
    fs::copy(env!("CARGO_BIN_EXE_climon2-cli"), &cli).unwrap();
    cli
}

fn run(cli: &Path, home: &Path, args: &[&str]) -> Output {
    Command::new(cli)
        .args(args)
        .env("CLIMON2_HOME", home)
        .output()
        .unwrap()
}

#[test]
fn a_version_without_a_relay_fails_naming_the_version() {
    let root = tempfile::tempdir().unwrap();
    let cli = executable_home(root.path());
    for args in [&["relay"][..], &["r", "--listen", "127.0.0.1:0"]] {
        let output = run(&cli, &root.path().join("home"), args);

        assert_eq!(output.status.code(), Some(125), "{args:?}: {output:?}");
        assert!(output.stdout.is_empty(), "{args:?}");
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(
            stderr.starts_with("climon2: error: cannot start the climon2 1.2.3 relay: "),
            "{args:?}: {stderr}"
        );
        assert!(stderr.contains("(logs: "), "{args:?}: {stderr}");
    }
}
