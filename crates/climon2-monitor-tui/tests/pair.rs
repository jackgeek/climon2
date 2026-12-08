//! #501 (CM6, CM10-11, CM24, PAIR-10): the monitor executable's arguments
//! and the failures of `pair`, which the CLI hands it for
//! `c2 monitor pair`. The executable runs from a version folder of its own,
//! with stdin a pipe; nothing here needs a relay or a terminal.
#![cfg(unix)]

use std::{
    io::Write,
    net::TcpListener,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};

/// This monitor, copied into a version folder of an executable home under
/// `root`. It is copied by `cp`, so this process never holds it open for
/// writing while another test's child is forked.
fn installed(root: &Path) -> PathBuf {
    let folder = root.join("executable home").join("1.2.3");
    std::fs::create_dir_all(&folder).unwrap();
    let monitor = folder.join("climon2-monitor");
    let copied = Command::new("cp")
        .arg(env!("CARGO_BIN_EXE_climon2-monitor"))
        .arg(&monitor)
        .status()
        .unwrap();
    assert!(copied.success());
    monitor
}

fn run(args: &[&str], stdin: &str) -> Output {
    let root = tempfile::tempdir().unwrap();
    let root_path = root.path().canonicalize().unwrap();
    let output = run_in(&root_path, args, stdin);
    assert!(
        !root_path.join("home/links/relays.json").exists(),
        "nothing is remembered"
    );
    output
}

/// The monitor installed under `root`, its home `root/home`, run with
/// `args` and `stdin`.
fn run_in(root_path: &Path, args: &[&str], stdin: &str) -> Output {
    let mut monitor = Command::new(installed(root_path))
        .args(args)
        .env_clear()
        .env("CLIMON2_HOME", root_path.join("home"))
        // Coverage runs keep counting in the child.
        .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|file| ("LLVM_PROFILE_FILE", file)))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    monitor
        .stdin
        .take()
        .unwrap()
        .write_all(stdin.as_bytes())
        .unwrap();
    monitor.wait_with_output().unwrap()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// CM6: anything but nothing or `pair <host:port>` is a usage error.
#[test]
fn other_arguments_are_a_usage_error() {
    for args in [
        &["bogus"][..],
        &["pair"],
        &["pair", "a:1", "--pin", "12345678"],
    ] {
        let output = run(args, "");
        assert_eq!(output.status.code(), Some(2), "{args:?}: {output:?}");
        assert!(
            stderr(&output).starts_with("climon2: error: usage: c2 "),
            "{output:?}"
        );
    }
}

/// With no arguments it is the monitor, which needs a terminal.
#[test]
fn no_arguments_start_the_monitor() {
    let output = run(&[], "");
    assert_eq!(output.status.code(), Some(125), "{output:?}");
    assert_eq!(
        stderr(&output),
        "climon2: error: c2 monitor needs a terminal\n"
    );
}

/// CM10-11, PAIR-10: the PIN is one line of stdin; one that is not 8 digits
/// fails with 125 before anything is dialled, and no variable carries one.
#[test]
fn a_pin_that_is_not_8_digits_fails_before_any_dial() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let address = listener.local_addr().unwrap().to_string();
    for stdin in ["", "1234567\n", "123456789\n", "1234-567x\n"] {
        let output = run(&["pair", &address], stdin);
        assert_eq!(output.status.code(), Some(125), "{stdin:?}: {output:?}");
        assert!(output.stdout.is_empty());
        assert_eq!(
            stderr(&output),
            "climon2: error: a PIN is 8 digits; hyphens and spaces are ignored\n",
            "{stdin:?}"
        );
    }
    assert!(listener.accept().is_err(), "nothing dialled the address");
}

/// CM24 (PAIR-04): an address nobody answers is a failure with 125, named.
#[test]
fn an_unreachable_relay_fails_with_125() {
    let address = {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.local_addr().unwrap().to_string()
    };
    let output = run(&["pair", &address], "1234-5678\n");
    assert_eq!(output.status.code(), Some(125), "{output:?}");
    assert!(output.stdout.is_empty());
    let text = stderr(&output);
    assert!(
        text.starts_with(&format!(
            "climon2: error: cannot reach the relay at {address}: "
        )),
        "{text}"
    );
}

/// A `relays.json` that remembers one relay, `buildbox`.
const REMEMBERED: &str = concat!(
    r#"{"version":1,"relays":[{"name":"buildbox","address":"127.0.0.1:9","#,
    r#""relay_public_key":"0101010101010101010101010101010101010101010101010101010101010101","#,
    r#""public_key":"0202020202020202020202020202020202020202020202020202020202020202","#,
    r#""private_key":"0303030303030303030303030303030303030303030303030303030303030303","#,
    r#""paired_at":1,"last_linked_at":null,"disconnected":false,"forgotten_by_relay":false}]}"#,
    "\n"
);

/// A home under `root` whose `relays.json` holds `relays`; the file.
fn remembering(root: &Path, relays: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let links = root.join("home/links");
    std::fs::create_dir_all(&links).unwrap();
    let file = links.join("relays.json");
    std::fs::write(&file, relays).unwrap();
    std::fs::set_permissions(&links, PermissionsExt::from_mode(0o700)).unwrap();
    std::fs::set_permissions(&file, PermissionsExt::from_mode(0o600)).unwrap();
    file
}

/// CM16-18 (STO-04): `forget <relay>` deletes the relay's record, asks
/// nothing, prints nothing and exits 0.
#[test]
fn forget_deletes_the_record_and_prints_nothing() {
    let root = tempfile::tempdir().unwrap();
    let root_path = root.path().canonicalize().unwrap();
    let file = remembering(&root_path, REMEMBERED);
    let output = run_in(&root_path, &["f", "buildbox"], "");
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(
        output.stdout.is_empty() && output.stderr.is_empty(),
        "{output:?}"
    );
    let left = std::fs::read_to_string(&file).unwrap();
    assert_eq!(left, "{\"version\":1,\"relays\":[]}\n");
}

/// CM8: `forget` naming no remembered relay fails with 125 and says so.
#[test]
fn forgetting_a_relay_nobody_names_fails_with_125() {
    let output = run(&["forget", "buildbox"], "");
    assert_eq!(output.status.code(), Some(125), "{output:?}");
    assert!(output.stdout.is_empty());
    assert_eq!(
        stderr(&output),
        "climon2: error: no remembered relay is named buildbox \
         or has a key fingerprint starting with it\n"
    );
}

/// CMD-01, CMD-03 (CM6, CM16-19): `edit`, `disconnect` and `reconnect`, by
/// full name or shortcut, each change the record, ask nothing, print
/// nothing and exit 0, also when nothing changes.
#[test]
fn cmd_03_edit_disconnect_and_reconnect_change_the_record_silently() {
    let root = tempfile::tempdir().unwrap();
    let root_path = root.path().canonicalize().unwrap();
    let file = remembering(&root_path, REMEMBERED);
    let record = || -> String { std::fs::read_to_string(&file).unwrap() };
    let steps: [(&[&str], &str, &str); 8] = [
        (
            &["d", "buildbox"],
            r#""disconnected":false"#,
            r#""disconnected":true"#,
        ),
        (&["disconnect", "buildbox"], "", ""),
        (
            &["r", "buildbox"],
            r#""disconnected":true"#,
            r#""disconnected":false"#,
        ),
        (&["reconnect", "buildbox"], "", ""),
        (
            &["e", "buildbox", "--name", "yak"],
            r#""name":"buildbox""#,
            r#""name":"yak""#,
        ),
        (
            &["edit", "yak", "--address", "buildbox.lan:7222"],
            r#""address":"127.0.0.1:9""#,
            r#""address":"buildbox.lan:7222""#,
        ),
        (&["e", "yak", "--name", "yak"], "", ""),
        (
            &[
                "e",
                "yak",
                "--name",
                "yak",
                "--address",
                "buildbox.lan:7222",
            ],
            "",
            "",
        ),
    ];
    for (args, before, after) in steps {
        let expected = record().replace(before, after);
        let output = run_in(&root_path, args, "");
        assert_eq!(output.status.code(), Some(0), "{args:?}: {output:?}");
        assert!(
            output.stdout.is_empty() && output.stderr.is_empty(),
            "{args:?}: {output:?}"
        );
        assert_eq!(record(), expected, "{args:?}");
    }
}

/// CM19 (CMD-03): `reconnect` on a relay showing `Pair again` fails with
/// 125 and says to pair; CM8: a relay nobody names fails with 125; CM7:
/// `edit` with neither flag is a usage error.
#[test]
fn cmd_03_the_link_commands_fail_with_their_reasons() {
    let root = tempfile::tempdir().unwrap();
    let root_path = root.path().canonicalize().unwrap();
    let forgotten = REMEMBERED.replace(
        r#""forgotten_by_relay":false"#,
        r#""forgotten_by_relay":true"#,
    );
    let file = remembering(&root_path, &forgotten);
    let output = run_in(&root_path, &["r", "buildbox"], "");
    assert_eq!(output.status.code(), Some(125), "{output:?}");
    assert_eq!(
        stderr(&output),
        "climon2: error: the relay buildbox no longer remembers this monitor: \
         run c2 monitor pair buildbox to pair with it again\n"
    );
    for args in [
        &["d", "laptop"][..],
        &["e", "laptop", "--name", "x"],
        &["r", "laptop"],
    ] {
        let output = run_in(&root_path, args, "");
        assert_eq!(output.status.code(), Some(125), "{args:?}: {output:?}");
        assert!(stderr(&output).starts_with("climon2: error: no remembered relay is named laptop"));
    }
    let output = run_in(&root_path, &["edit", "buildbox"], "");
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), forgotten);
}

/// CMD-04 (CM21, CM23): `list` prints the table and `list --json` one line
/// of JSON; with no monitor running, a connected relay's state and release
/// are `-`. A damaged store fails every link command with 125 (CM20).
#[test]
fn cmd_04_list_prints_the_remembered_relays() {
    let root = tempfile::tempdir().unwrap();
    let root_path = root.path().canonicalize().unwrap();
    let file = remembering(&root_path, REMEMBERED);
    let output = run_in(&root_path, &["l"], "");
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let table = String::from_utf8(output.stdout).unwrap();
    let print = "72cd:6e84:22c4:07fb:6d09:8690:f113:0b7d";
    assert_eq!(
        table,
        format!(
            "NAME      STATE  VERSION  ADDRESS      LAST LINKED  FINGERPRINT\n\
             buildbox  -      -        127.0.0.1:9  never        {print}\n"
        )
    );
    let output = run_in(&root_path, &["list", "--json"], "");
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let json = String::from_utf8(output.stdout).unwrap();
    assert!(
        json.contains(r#""paired_at":1"#) && json.contains(r#""why":null"#),
        "{json}"
    );

    std::fs::write(&file, "{broken").unwrap();
    for args in [
        &["l"][..],
        &["e", "buildbox", "--name", "x"],
        &["d", "buildbox"],
        &["r", "buildbox"],
        &["f", "buildbox"],
    ] {
        let output = run_in(&root_path, args, "");
        assert_eq!(output.status.code(), Some(125), "{args:?}: {output:?}");
        assert!(
            stderr(&output).starts_with("climon2: error: damaged pairing file relays.json"),
            "{args:?}: {output:?}"
        );
    }
}

/// STO-02 (#787; resolution #778, item 1): every link command against an
/// unreadable store fails with 125, naming the file and the operating
/// system's error. It does not say the store is damaged, shows no empty
/// list, changes nothing, and `pair` dials nobody. The store reads again
/// once the file can be read.
#[test]
fn sto_02_an_unreadable_store_fails_every_link_command_naming_the_file_and_the_error() {
    use std::os::unix::fs::PermissionsExt;
    let root = tempfile::tempdir().unwrap();
    let root_path = root.path().canonicalize().unwrap();
    let file = remembering(&root_path, REMEMBERED);
    std::fs::set_permissions(&file, PermissionsExt::from_mode(0o000)).unwrap();
    let Err(refused) = std::fs::read(&file) else {
        // Root reads any file, so no permission makes this one unreadable.
        return;
    };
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
        let output = run_in(&root_path, args, "1234-5678\n");
        assert_eq!(output.status.code(), Some(125), "{args:?}: {output:?}");
        let said = stderr(&output);
        assert!(said.starts_with(&expected), "{args:?}: {output:?}");
        assert!(!said.contains("damaged"), "{args:?}: {output:?}");
        assert!(output.stdout.is_empty(), "{args:?}: {output:?}");
    }
    assert!(listener.accept().is_err(), "nothing was dialled");
    std::fs::set_permissions(&file, PermissionsExt::from_mode(0o600)).unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), REMEMBERED);
    let output = run_in(&root_path, &["l"], "");
    assert_eq!(output.status.code(), Some(0), "{output:?}");
}
