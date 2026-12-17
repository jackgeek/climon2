//! STO-02 (#787, #789; resolution #778, item 1): the link commands of
//! the monitor executable against a pairing store it cannot read, which
//! the CLI hands it for `c2 monitor`. They run unchanged on every
//! platform: only the way the test makes the store unreadable differs,
//! and the test support says it. The executable runs from a version
//! folder of its own, with stdin a pipe; nothing here needs a relay or a
//! terminal.

#[path = "../../climon2-platform/tests/support/key_files.rs"]
mod key_files;

use std::{
    io::Write,
    net::TcpListener,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};

/// A `relays.json` that remembers one relay, `buildbox`.
const REMEMBERED: &str = concat!(
    r#"{"version":1,"relays":[{"name":"buildbox","address":"127.0.0.1:9","#,
    r#""relay_public_key":"0101010101010101010101010101010101010101010101010101010101010101","#,
    r#""public_key":"0202020202020202020202020202020202020202020202020202020202020202","#,
    r#""private_key":"0303030303030303030303030303030303030303030303030303030303030303","#,
    r#""paired_at":1,"last_linked_at":null,"disconnected":false,"forgotten_by_relay":false}]}"#,
    "\n"
);

/// This monitor, copied into a version folder of an executable home under
/// `root`. On Unix it is copied by `cp`, so this process never holds it
/// open for writing while another test's child is forked.
fn installed(root: &Path) -> PathBuf {
    let folder = root.join("executable home").join("1.2.3");
    std::fs::create_dir_all(&folder).unwrap();
    let built = Path::new(env!("CARGO_BIN_EXE_climon2-monitor"));
    let monitor = folder.join(built.file_name().unwrap());
    if cfg!(unix) {
        let copied = Command::new("cp")
            .arg(built)
            .arg(&monitor)
            .status()
            .unwrap();
        assert!(copied.success());
    } else {
        std::fs::copy(built, &monitor).unwrap();
    }
    monitor
}

/// The monitor installed at `monitor`, its home `root/home`, run with
/// `args` and `stdin`, and told that the test refuses it `unreadable`.
fn run_in(
    monitor: &Path,
    root: &Path,
    args: &[&str],
    stdin: &str,
    unreadable: Option<&key_files::Unreadable>,
) -> Output {
    let mut command = Command::new(monitor);
    command.args(args).env_clear();
    command.envs(unreadable.and_then(key_files::Unreadable::told));
    // Windows needs its own folder named to start a process at all.
    for kept in ["SystemRoot", "LLVM_PROFILE_FILE"] {
        command.envs(std::env::var_os(kept).map(|value| (kept, value)));
    }
    let mut running = command
        .env("CLIMON2_HOME", root.join("home"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // A monitor that fails at once exits without reading its stdin, so
    // the write may find the pipe closed: its exit and output are what
    // count (#815). Windows reports its closed pipe as a broken one too.
    let written = running.stdin.take().unwrap().write_all(stdin.as_bytes());
    if let Err(error) = written {
        assert_eq!(error.kind(), std::io::ErrorKind::BrokenPipe, "{error}");
    }
    running.wait_with_output().unwrap()
}

/// STO-02 (#787; resolution #778, item 1): every link command against an
/// unreadable store fails with 125, naming the file and the operating
/// system's error. It does not say the store is damaged, shows no empty
/// list, changes nothing, and `pair` dials nobody. The store reads again
/// once the file can be read.
#[test]
fn sto_02_an_unreadable_store_fails_every_link_command_naming_the_file_and_the_error() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path().canonicalize().unwrap();
    let monitor = installed(&root);
    let links = root.join("home/links");
    std::fs::create_dir_all(root.join("home")).unwrap();
    key_files::owner_only_folder(&links);
    let file = links.join("relays.json");
    key_files::owner_only_file(&file, REMEMBERED.as_bytes());
    let Some(unreadable) = key_files::make_unreadable(&file) else {
        // Root reads any file, so nothing makes this one unreadable.
        return;
    };
    let refused = std::fs::read(&file).unwrap_err();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let expected = format!(
        "climon2: error: cannot read key file {}: {refused}",
        file.display()
    );
    for args in [
        &["l"][..],
        &["l", "--json"],
        &["e", "buildbox", "--name", "x"],
        &["d", "buildbox"],
        &["r", "buildbox"],
        &["f", "buildbox"],
        &["pair", &address],
    ] {
        let output = run_in(&monitor, &root, args, "1234-5678\n", Some(&unreadable));
        assert_eq!(output.status.code(), Some(125), "{args:?}: {output:?}");
        let said = String::from_utf8_lossy(&output.stderr);
        assert!(said.starts_with(&expected), "{args:?}: {output:?}");
        assert!(!said.contains("damaged"), "{args:?}: {output:?}");
        assert!(output.stdout.is_empty(), "{args:?}: {output:?}");
    }
    assert!(listener.accept().is_err(), "nothing was dialled");
    drop(unreadable);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), REMEMBERED);
    let output = run_in(&monitor, &root, &["l"], "", None);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
}
