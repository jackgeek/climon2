//! Kept sessions (spec #73, tickets #78 and #423) through the installed
//! product on macOS and GNU/Linux: the confirmed creation scenarios of
//! `c2 exec --detached` and `c2 exec --keep`, and the Monitor-layer cases of
//! HDL-01. Each test owns the kept session it starts, ends it by command
//! completion or CLI kill, and finishes with `assert_clean()`; a failing
//! test's `Package` kills what it owns. No session command ends itself on a
//! real-time budget, which a slow machine could outlast mid-test (#1166).
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_core::session::PROMPT;
use climon2_test_term::{Terminal, give_up, inside_session};
use nix::{
    sys::signal::{Signal, kill},
    unistd::Pid,
};
use portable_pty::CommandBuilder;
use serde_json::{Value, json};
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::Path,
    process::{Output, Stdio},
};
use support::{
    Package, TIMEOUT, detach, kill_session, scripted, scripted_to, scripted_with, type_until,
    wait_file,
};

const VERSION: &str = env!("CARGO_PKG_VERSION");

/// A bash loop that waits for `$HOME/<name>`, however long that takes.
fn until_file(name: &str) -> String {
    format!(r#"until [ -e "$HOME/{name}" ]; do sleep 0.05; done"#)
}

/// Reports the command's initial terminal size, then runs until `finish`
/// exists and exits 3.
fn size_then_hold() -> String {
    format!(
        "stty size > \"$HOME/size.tmp\" && mv \"$HOME/size.tmp\" \"$HOME/size\"\n{}\nexit 3",
        until_file("finish")
    )
}

/// Waits for `go`, announces that the session is still running, then answers
/// each line it reads with `READ-<line>` until it is killed. A
/// session that ended before `go` hung up its terminal, which killed this
/// script before it could write `survived`.
fn alive_after_go() -> String {
    format!(
        "{}\necho KEPT-ALIVE\n: > \"$HOME/survived\"\n\
         while IFS= read -r line; do echo \"READ-$line\"; done\n\
         exit 3",
        until_file("go")
    )
}

fn detached_args(script: &str) -> [&str; 5] {
    ["exec", "--detached", "/bin/bash", "-c", script]
}

/// The session the CLI created: exactly the full lowercase GUID and a newline
/// on stdout, status 0 and nothing on stderr.
fn created(package: &Package, output: &Output) -> String {
    let id = package.metadata().session_id.to_string();
    assert_eq!(
        (output.status.code(), output.stderr.as_slice()),
        (Some(0), &b""[..]),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), format!("{id}\n"));
    let hyphens: Vec<_> = id.match_indices('-').map(|(index, _)| index).collect();
    assert_eq!(hyphens, [8, 13, 18, 23], "{id}");
    assert!(
        id.len() == 36
            && id
                .bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f' | b'-')),
        "{id}"
    );
    id
}

/// The listed session's `state` object, after checking it is `id`.
fn listed_state(package: &Package, id: &str) -> Value {
    let sessions = package.list();
    assert_eq!(sessions.len(), 1, "{sessions:?}");
    assert_eq!(sessions[0]["session_id"], id);
    sessions[0]["state"].clone()
}

fn detached() -> Value {
    json!({"lifecycle": "detached", "attachments": 0, "controlled": false})
}

/// Returns only after the five-second initial attach window of every session
/// already listed has closed, by order rather than by sleeping. Kill confirms a
/// reference session only once its command has ended, and a command that
/// ignores hang-up ends only when the five-second hang-up grace runs out.
fn outlast_the_initial_attach_window(package: &Package) {
    let script = format!("trap '' HUP\n{}", until_file("never"));
    let output = scripted(package, "c2", &detached_args(&script));
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    kill_session(
        package,
        String::from_utf8(output.stdout).unwrap().trim_end(),
    );
}

fn touch(package: &Package, name: &str) {
    fs::write(package.isolation.home().join(name), "").unwrap();
}

fn attach(package: &Package, id: &str) -> Terminal {
    let mut command = package.command("c2");
    command.args(["attach", id]);
    Terminal::spawn(command, 30, 120).unwrap()
}

/// Confirmed scenario (detached GUID output, no-TTY 80x24 start) and HDL-01
/// (Monitor layer), creation and completion cases. From a script with no
/// terminal, `c2 exec --detached` prints exactly the session's full lowercase
/// GUID and a newline and exits 0 only once the daemon confirmed creation: the
/// session is already listed, `detached` with no client, when the CLI
/// returns. Its command starts at 80x24, its later status 3 is not the CLI's,
/// and its completion ends the session with zero clients.
#[test]
fn installed_detached_exec_from_a_script_prints_only_the_guid_and_starts_at_80x24() {
    let package = Package::new();
    let output = scripted(&package, "c2", &detached_args(&size_then_hold()));
    let id = created(&package, &output);
    assert_eq!(listed_state(&package, &id), detached());
    assert_eq!(wait_file(&package.isolation.home().join("size")), "24 80\n");

    touch(&package, "finish");
    package.assert_clean();
    assert!(package.list().is_empty());
}

/// Confirmed scenario (detached TTY size) and HDL-01 (Monitor layer), Kill case:
/// as in the README's `id=$(c2 exec --detached …)`, stdin is a terminal and stdout is not. The
/// session starts at the stdin terminal's size, the GUID and its newline are
/// the only output, and existing CLI kill ends the kept session.
#[test]
fn installed_detached_exec_from_a_terminal_starts_at_its_size_and_kill_ends_it() {
    let package = Package::new();
    let mut command = package.command("/bin/bash");
    command.args([
        "-c",
        r#"c2 exec --detached /bin/bash -c "$1" > "$HOME/id""#,
        "kept",
        &size_then_hold(),
    ]);
    let mut terminal = Terminal::spawn(command, 31, 97).unwrap();
    assert_eq!(
        terminal.wait_exit(TIMEOUT).unwrap(),
        0,
        "{}",
        terminal.screen()
    );
    assert_eq!(terminal.screen().trim(), "");
    let id = package.metadata().session_id.to_string();
    assert_eq!(
        fs::read_to_string(package.isolation.home().join("id")).unwrap(),
        format!("{id}\n")
    );
    drop(terminal);
    assert_eq!(wait_file(&package.isolation.home().join("size")), "31 97\n");

    kill_session(&package, &id);
    assert!(package.list().is_empty());
    package.assert_clean();
}

/// HDL-01 (Monitor layer), failed creation: detached creation failures keep
/// exec's exit statuses and diagnostics, print nothing on stdout and leave no
/// session behind: 127 for a missing command, 126 for one that cannot be
/// executed, and the climon2 error code 125 for invalid configuration.
#[test]
fn installed_detached_creation_failures_keep_exec_statuses_and_diagnostics() {
    let package = Package::new();
    let unexecutable = package.isolation.home().join("not-executable");
    fs::write(&unexecutable, "not executable").unwrap();
    let invalid = "scrollback.max_rows = 100001";
    for (command, config, status, diagnostic) in [
        (
            "certainly-no-such-climon2-command",
            None,
            127,
            "command not found",
        ),
        (
            unexecutable.to_str().unwrap(),
            None,
            126,
            "command cannot be executed",
        ),
        ("/bin/bash", Some(invalid), 125, "scrollback.max_rows"),
    ] {
        if let Some(config) = config {
            fs::write(package.isolation.climon2_home().join("config.toml"), config).unwrap();
        }
        let output = scripted(&package, "c2", &["exec", "--detached", command]);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(status), "{stderr}");
        assert!(output.stdout.is_empty(), "{command}");
        assert!(stderr.starts_with("climon2: error: "), "{stderr}");
        assert!(stderr.contains(diagnostic), "{stderr}");
        assert!(stderr.contains(" (logs: "), "{stderr}");
        assert_eq!(stderr.lines().count(), 1, "{stderr}");
        package.assert_clean();
    }
}

/// HDL-01 (Monitor layer), failed creation, and CFG-01 (exec case): detached
/// exec validates the `monitor` section too, a wrong type and an
/// out-of-range limit alike, and refuses it with the climon2 error code 125
/// before any session side effect: nothing is printed on stdout, the logs
/// directory holds only the general log, and no session log, metadata, socket
/// or process is left.
#[test]
fn installed_detached_exec_rejects_an_invalid_monitor_section_before_any_session_side_effect() {
    let package = Package::new();
    let logs = package.isolation.climon2_home().join("logs");
    for (config, diagnostic) in [
        (
            r#"monitor.limits.ui.fps = "x""#,
            r#"monitor.limits.ui.fps: invalid type: string "x", expected u32"#,
        ),
        (
            "monitor.limits.retry = { initial_ms = 30001, cap_ms = 30000 }",
            "monitor.limits.retry.initial_ms (30001) may not exceed",
        ),
    ] {
        fs::write(package.isolation.climon2_home().join("config.toml"), config).unwrap();
        let output = scripted(&package, "c2", &detached_args("exit 0"));
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(125), "{config}: {stderr}");
        assert!(output.stdout.is_empty(), "{config}");
        assert!(stderr.starts_with("climon2: error: "), "{stderr}");
        assert!(stderr.contains(diagnostic), "{stderr}");
        assert!(stderr.contains(" (logs: "), "{stderr}");
        assert_eq!(stderr.lines().count(), 1, "{stderr}");
        let written: Vec<_> = fs::read_dir(&logs)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(written, ["general"], "{config}");
        package.assert_clean();
    }
}

/// HDL-01 (Monitor layer), creation when the session ID cannot be printed
/// (owner decision of 2026-11-13 on #78): success means the session was
/// created, so with stdout unwritable detached exec still exits 0 with
/// nothing on stderr, and the session keeps running, listed `detached`, until
/// its command completes.
#[test]
fn installed_detached_exec_that_cannot_print_the_guid_leaves_the_session_running() {
    let package = Package::new();
    let (reader, writer) = std::io::pipe().unwrap();
    drop(reader);
    let output = scripted_to(
        &package,
        "c2",
        &detached_args(&until_file("finish")),
        writer.into(),
    );
    assert_eq!(
        (output.status.code(), output.stderr.as_slice()),
        (Some(0), &b""[..]),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let id = package.metadata().session_id.to_string();
    assert_eq!(listed_state(&package, &id), detached());

    touch(&package, "finish");
    package.assert_clean();
    assert!(package.list().is_empty());
}

/// HDL-01 (Monitor layer), zero-client lifetime while attachments come and
/// go: a kept session survives with zero clients past the five-second
/// initial attach window, after its only attached client is killed and after
/// a client deliberately detaches, staying `detached` each time; then CLI kill
/// ends it. The daemon answers the first listing only once serving, so that
/// window, had the session one, would close within five seconds of it: the
/// session's environment holds the product's window, which other tests
/// lengthen (`give_up::first_attach`).
#[test]
fn installed_kept_session_survives_zero_clients_a_killed_client_and_a_detach() {
    let package = Package::new();
    // No number, so the hook leaves the five seconds as they are.
    let five_seconds = (give_up::first_attach().0, Path::new(""));
    let output = scripted_with(
        &package,
        "c2",
        &detached_args(&alive_after_go()),
        Stdio::piped(),
        &[five_seconds],
    );
    let id = created(&package, &output);
    assert_eq!(listed_state(&package, &id), detached());
    outlast_the_initial_attach_window(&package);
    touch(&package, "go");
    wait_file(&package.isolation.home().join("survived"));
    assert_eq!(listed_state(&package, &id), detached());

    let mut client = attach(&package, &id);
    client.wait_for_text("KEPT-ALIVE", TIMEOUT).unwrap();
    kill(Pid::from_raw(package.client_pid()), Signal::SIGKILL).unwrap();
    assert_eq!(client.wait_exit(TIMEOUT).unwrap(), 137);
    drop(client);
    // The killed client's connection closed before this listing connected.
    assert_eq!(listed_state(&package, &id), detached());

    let mut client = attach(&package, &id);
    client.wait_for_text("KEPT-ALIVE", TIMEOUT).unwrap();
    type_until(&mut client, "ping\n", "READ-ping");
    detach(&mut client, &id);
    drop(client);
    assert_eq!(listed_state(&package, &id), detached());

    kill_session(&package, &id);
    assert!(package.list().is_empty());
    package.assert_clean();
}

/// Answers each line it reads with `READ-<line>` until it is killed.
fn answering() -> String {
    "while IFS= read -r line; do echo \"READ-$line\"; done\nexit 3".to_owned()
}

/// `c2 exec --keep` of a bash `script`.
fn kept_command(package: &Package, script: &str) -> CommandBuilder {
    let mut command = package.command("c2");
    command.args(["exec", "--keep", "/bin/bash", "-c", script]);
    command
}

/// [`kept_command`] in a terminal wide enough that no diagnostic wraps.
fn kept_in_a_terminal(package: &Package, script: &str) -> Terminal {
    Terminal::spawn(kept_command(package, script), 30, 400).unwrap()
}

/// #423, `--keep`: exec attaches to the kept session at once, printing no ID,
/// as an ordinary exec does. Once that client is lost (killed, not detached)
/// the session keeps running, `detached`, where an ordinary session would
/// end; a later client attaches to it, and CLI kill ends it.
#[test]
fn installed_keep_exec_attaches_at_once_and_the_session_outlives_its_lost_client() {
    let package = Package::new();
    let mut client = kept_in_a_terminal(&package, &answering());
    type_until(&mut client, "ping\n", "READ-ping");
    let id = package.metadata().session_id.to_string();
    assert!(!client.screen().contains(&id), "{}", client.screen());
    assert_eq!(
        listed_state(&package, &id),
        json!({"lifecycle": "attached", "attachments": 1, "controlled": true})
    );
    kill(Pid::from_raw(package.client_pid()), Signal::SIGKILL).unwrap();
    assert_eq!(client.wait_exit(TIMEOUT).unwrap(), 137);
    drop(client);
    // The killed client's connection closed before this listing connected.
    assert_eq!(listed_state(&package, &id), detached());

    let mut client = attach(&package, &id);
    type_until(&mut client, "pong\n", "READ-pong");
    detach(&mut client, &id);
    drop(client);
    kill_session(&package, &id);
    assert!(package.list().is_empty());
    package.assert_clean();
}

/// #423, `--keep`: it attaches, so like an ordinary exec it needs a terminal
/// and fails with 125 before creating anything, where `--detached` needs
/// none. Given with `--detached`, in either order, it is `--detached` alone.
#[test]
fn installed_keep_exec_needs_a_terminal_unless_detached_too() {
    let package = Package::new();
    let output = scripted(
        &package,
        "c2",
        &["exec", "--keep", "/bin/bash", "-c", "exit 0"],
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(125), "{stderr}");
    assert!(output.stdout.is_empty(), "{stderr}");
    assert!(stderr.contains("c2 exec needs a terminal"), "{stderr}");
    package.assert_clean();
    assert!(package.list().is_empty());

    let script = until_file("finish");
    for options in [["--keep", "--detached"], ["--detached", "--keep"]] {
        let args = [&["exec"][..], &options, &["/bin/bash", "-c", &script]].concat();
        let output = scripted(&package, "c2", &args);
        let id = created(&package, &output);
        assert_eq!(listed_state(&package, &id), detached(), "{options:?}");
        touch(&package, "finish");
        package.assert_clean();
        fs::remove_file(package.isolation.home().join("finish")).unwrap();
    }
}

/// #423, `--keep` nested in another session: it attaches, and its client
/// clears the screen, so it warns and waits as an ordinary exec does. Ctrl+C
/// cancels it, leaving no session.
#[test]
fn installed_nested_keep_exec_asks_before_it_starts() {
    let package = Package::new();
    let mut command = kept_command(&package, &answering());
    inside_session(&mut command, "0d5c0000-0000-4000-8000-000000000001", "1");
    let mut terminal = Terminal::spawn(command, 30, 400).unwrap();
    terminal.wait_for_text(PROMPT, TIMEOUT).unwrap();
    assert!(
        terminal
            .screen()
            .contains("Starting climon2 session nested for the 1st time"),
        "{}",
        terminal.screen()
    );
    terminal.send([0x03]).unwrap();
    assert_eq!(terminal.wait_exit(TIMEOUT).unwrap(), 130);
    package.assert_clean();
    assert!(package.list().is_empty());
}

/// #423, failed attach: when `--keep` creates the session but cannot attach
/// to it (here its version's client cannot be executed), exec fails with the
/// attach's error, says the session is still running and names it. The
/// session runs on, `detached`, and attaches once the client can run.
#[test]
fn installed_keep_exec_whose_attach_fails_reports_the_session_still_running() {
    let package = Package::private();
    let client = package
        .executable_home()
        .join(VERSION)
        .join("climon2-client");
    let mode = |mode| fs::set_permissions(&client, fs::Permissions::from_mode(mode)).unwrap();
    mode(0o600);
    let mut terminal = kept_in_a_terminal(&package, &answering());
    assert_eq!(
        terminal.wait_exit(TIMEOUT).unwrap(),
        125,
        "{}",
        terminal.screen()
    );
    let id = package.metadata().session_id.to_string();
    let screen = terminal.screen();
    let report = screen.trim();
    assert!(report.starts_with("climon2: error: "), "{screen}");
    assert!(report.contains("Permission denied"), "{screen}");
    assert!(
        report.contains(&format!(
            "; session {id} is still running; attach with: c2 attach {id} (logs: "
        )),
        "{screen}"
    );
    assert_eq!(report.lines().count(), 1, "{screen}");
    drop(terminal);
    assert_eq!(listed_state(&package, &id), detached());

    mode(0o755);
    let mut client = attach(&package, &id);
    type_until(&mut client, "ping\n", "READ-ping");
    detach(&mut client, &id);
    drop(client);
    kill_session(&package, &id);
    assert!(package.list().is_empty());
    package.assert_clean();
}
