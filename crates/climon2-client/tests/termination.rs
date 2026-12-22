#![cfg(any(target_os = "macos", target_os = "linux"))]
//! Kill mode (plan 1.12, #100): no terminal and no attachment. The client
//! executable loads its own version folder's client library and submits one
//! Kill through it, which the library sends on its own hello-validated
//! connection over daemon wire revision 1. Each test installs the client
//! executable and the workspace's client library in a private version
//! folder, and answers as a revision-1 peer whose frames are written here by
//! hand from the wire reference, never by the code under test.

use climon2_core::protocol::{HelloRequest, PROTOCOL_VERSION, read_frame};
use climon2_fixtures::stand_in;
use climon2_test_term::{
    client_library_path, copy_executable, give_up, hook_clock::StillClock, process_command,
};

/// The file in a test's home that the client's clock reads
/// (`CLIMON2_CLIENT_CLOCK`).
const CLOCK: &str = "client-clock";
use serde_json::{Value, json};
use std::{
    fs,
    io::{Read, Write},
    os::unix::net::{UnixListener, UnixStream},
    path::{Path, PathBuf},
    process::{Child, Output, Stdio},
};

const ID: &str = "01234567-89ab-4cde-8fab-0123456789ab";
const VERSION: &str = env!("CARGO_PKG_VERSION");
const KILL: &str = r#"{"schema":1,"operation":"kill"}"#;

struct Peer {
    home: tempfile::TempDir,
    metadata: PathBuf,
    listener: UnixListener,
}

impl Peer {
    /// A session of this release whose socket the test serves, and an
    /// executable home whose version folder holds the client executable and
    /// the workspace's client library.
    fn new() -> Self {
        let home = tempfile::Builder::new()
            .prefix("kill-")
            .tempdir_in(climon2_test_term::temp_root())
            .unwrap();
        let socket = home.path().join("peer.sock");
        let listener = UnixListener::bind(&socket).unwrap();
        let metadata = home.path().join(format!("{ID}.pty"));
        let value = json!({
            "format_version": 1, "session_id": ID, "socket_path": socket,
            "daemon_pid": std::process::id(), "daemon_start_time": 1,
            "command": "fixture", "args": [], "cwd": home.path(),
            "depth": 1, "created_at": "2026-10-28T00:00:00.000Z",
            "climon2_version": VERSION
        });
        fs::write(&metadata, serde_json::to_vec(&value).unwrap()).unwrap();
        let peer = Self {
            home,
            metadata,
            listener,
        };
        // The client's clock stands still, so that no deadline of its runs
        // out on a slow machine (#1260): a test of one moves it.
        fs::write(peer.home.path().join(CLOCK), "=0").unwrap();
        fs::create_dir_all(peer.folder()).unwrap();
        copy_executable(
            Path::new(env!("CARGO_BIN_EXE_climon2-client")),
            &peer.folder().join("climon2-client"),
        );
        copy_executable(&client_library_path(), &peer.library());
        peer
    }

    fn executables(&self) -> PathBuf {
        self.home.path().join("exe")
    }

    /// The installed client's version folder.
    fn folder(&self) -> PathBuf {
        self.executables().join(VERSION)
    }

    fn library(&self) -> PathBuf {
        self.folder()
            .join(climon2_core::layout::client_library_name())
    }

    /// The installed client in kill mode, as the CLI starts it, with a
    /// cleared environment; stdin is not a terminal: kill mode must never
    /// need one. Its clock stands still until the test moves it.
    /// Stands the client's clock still from its next reading: its
    /// deadlines then pass only when the test moves the clock.
    fn still_clock(&self) -> StillClock {
        StillClock::stopped(self.home.path().join(CLOCK))
    }

    /// Sets `clock` to `millis` and waits until a client's log says that it
    /// checked a deadline at that reading and kept it
    /// (`hook_clock::kept`).
    fn kept_at(&self, clock: &StillClock, millis: u64) {
        clock.set(millis);
        let line = format!("test hook: deadline kept at {millis} ms on a clock standing still");
        let logs = self.home.path().join(format!("logs/{ID}"));
        give_up::wait_for(&line, || {
            let entries = fs::read_dir(&logs).ok()?;
            entries
                .filter_map(|entry| fs::read_to_string(entry.ok()?.path()).ok())
                .any(|log| log.contains(&line))
                .then_some(())
        });
    }

    fn command(&self) -> std::process::Command {
        self.command_at(&self.folder().join("climon2-client"))
    }

    /// Kill mode, as [`Peer::command`], run from `executable`.
    fn command_at(&self, executable: &Path) -> std::process::Command {
        let mut command = process_command(executable);
        command
            .args(["attach", "--metadata"])
            .arg(&self.metadata)
            .env_clear()
            .env("HOME", self.home.path())
            .env("CLIMON2_HOME", self.home.path())
            .env("CLIMON2_CLIENT_STARTUP", KILL)
            .env("CLIMON2_CLIENT_CLOCK", self.home.path().join(CLOCK))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(profile) = std::env::var_os("LLVM_PROFILE_FILE") {
            command.env("LLVM_PROFILE_FILE", profile);
        }
        command
    }

    fn client(&self) -> Child {
        self.command().spawn().unwrap()
    }

    /// Accepts the library's connection and answers its frozen hello with
    /// `extensions` merged over a reply advertising revision 1 (a null
    /// removes a member).
    fn hello(&self, extensions: Value) -> UnixStream {
        let mut stream = self.accept();
        assert_eq!(
            read_frame(&mut stream)
                .ok()
                .map(|frame| HelloRequest::from_frame(&frame).unwrap()),
            Some(HelloRequest {
                protocol: PROTOCOL_VERSION
            })
        );
        let mut body = json!({
            "session_id": ID, "climon2_version": VERSION, "protocol": 1,
            "capabilities": ["attach", "kill", "state-v1", "client-startup-v1", "daemon-wire-v1"],
            "state": { "lifecycle": "detached", "attachments": 0, "controlled": false },
            "daemon_wire_v1": {
                "max_request_frame_bytes": 1_048_576, "max_server_frame_bytes": 1_048_576
            },
        });
        let reply = body.as_object_mut().unwrap();
        for (name, value) in extensions.as_object().unwrap() {
            match value {
                Value::Null => reply.remove(name),
                value => reply.insert(name.clone(), value.clone()),
            };
        }
        send(&mut stream, 1, &body);
        stream
    }

    fn accept(&self) -> UnixStream {
        self.listener.set_nonblocking(true).unwrap();
        let accepted = give_up::poll_ready_for(&self.listener, libc::POLLIN, || {
            match self.listener.accept() {
                Ok((stream, _)) => Some(stream),
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => None,
                Err(error) => panic!("{error}"),
            }
        });
        let stream = accepted.expect("client did not connect");
        stream.set_nonblocking(false).unwrap();
        give_up::limit_reads(&stream);
        stream
    }

    /// Nothing connected to the session's socket.
    fn assert_never_connected(&self) {
        self.listener.set_nonblocking(true).unwrap();
        assert_eq!(
            self.listener.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
    }

    /// The Kill, wire ID 1 and revision 1, requiring nothing beyond core
    /// support, as the first and only request on its connection.
    fn kill_request(&self) -> UnixStream {
        let mut stream = self.hello(json!({}));
        assert_eq!(
            receive(&mut stream),
            Some((
                0x38,
                json!({ "request_id": "1", "revision": 1, "required_capabilities": [] })
            ))
        );
        stream
    }
}

/// One revision-1 frame: a big-endian length counting the type byte, the
/// type and a JSON body.
fn send(stream: &mut UnixStream, code: u8, body: &Value) {
    let body = body.to_string().into_bytes();
    let length = u32::try_from(body.len() + 1).unwrap();
    let frame = [&length.to_be_bytes()[..], &[code], &body].concat();
    stream.write_all(&frame).unwrap();
}

/// The next revision-1 frame's type and JSON body, or `None` once the
/// client closed the connection.
fn receive(stream: &mut UnixStream) -> Option<(u8, Value)> {
    let mut length = [0; 4];
    stream.read_exact(&mut length).ok()?;
    let mut frame = vec![0; u32::from_be_bytes(length) as usize];
    stream.read_exact(&mut frame).unwrap();
    Some((frame[0], serde_json::from_slice(&frame[1..]).unwrap()))
}

/// The daemon's Response to the Kill.
fn answer(stream: &mut UnixStream, outcome: &str, result: Value, error: Value) {
    send(
        stream,
        0x40,
        &json!({ "request_id": "1", "outcome": outcome, "result": result, "error": error }),
    );
}

fn termination(command: Value, cleanup: &str) -> Value {
    json!({ "kind": "termination", "command_result": command, "cleanup": cleanup })
}

fn exit(code: u32) -> Value {
    json!({ "kind": "exit", "code": code })
}

/// The client's status and output once it exits; a client still running
/// at the give-up limit is killed.
fn finish(mut child: Child) -> (i32, String, String) {
    if give_up::poll_for(|| child.try_wait().unwrap()).is_none() {
        let _ = child.kill();
        panic!("client never exited: {:?}", child.wait_with_output());
    }
    let Output {
        status,
        stdout,
        stderr,
    } = child.wait_with_output().unwrap();
    (
        status.code().unwrap(),
        String::from_utf8(stdout).unwrap(),
        String::from_utf8(stderr).unwrap(),
    )
}

/// The client's one-line diagnostic of a failed kill, status 125, without
/// its logs suffix.
fn failed(child: Child) -> String {
    let (code, stdout, stderr) = finish(child);
    assert_eq!((code, stdout.as_str()), (125, ""), "{stderr}");
    stderr
        .strip_prefix("climon2: error: ")
        .and_then(|rest| rest.split_once(" (logs: "))
        .unwrap_or_else(|| panic!("{stderr}"))
        .0
        .to_owned()
}

/// LIB-01 executable case and COM-01 Fault (Kill parity): a confirmed
/// termination, answered with the command's exit 143 and complete cleanup,
/// is silent success, status 0 whatever the command's status, through the
/// library beside the executable; the Kill is sent once.
#[test]
fn confirmed_termination_is_silent_success_whatever_the_command_status() {
    let peer = Peer::new();
    let child = peer.client();
    let mut stream = peer.kill_request();
    answer(
        &mut stream,
        "ok",
        termination(exit(143), "complete"),
        Value::Null,
    );
    assert_eq!(finish(child), (0, String::new(), String::new()));
    assert_eq!(receive(&mut stream), None, "the Kill was sent again");
}

/// The client library's diagnostics go to a log file of its own in the
/// session-log directory, beside the client's own log and named like it,
/// `library-<UTC second>-<pid>.log`, under the client's `CLIMON2_LOG`
/// filter: its info record of the instance's creation is there by default
/// and filtered out under `warn`.
#[test]
fn the_library_logs_into_its_own_file_beside_the_clients_session_log() {
    let peer = Peer::new();
    for (filter, created) in [(None, true), (Some("warn"), false)] {
        let mut command = peer.command();
        if let Some(filter) = filter {
            command.env("CLIMON2_LOG", filter);
        }
        let child = command.spawn().unwrap();
        let pid = child.id();
        let mut stream = peer.kill_request();
        answer(
            &mut stream,
            "ok",
            termination(exit(0), "complete"),
            Value::Null,
        );
        assert_eq!(finish(child), (0, String::new(), String::new()));
        let logs = peer.home.path().join("logs").join(ID);
        let log = |role: &str| {
            let suffix = format!("-{pid}.log");
            let names: Vec<_> = fs::read_dir(&logs)
                .unwrap()
                .map(|entry| entry.unwrap().file_name().into_string().unwrap())
                .filter(|name| name.starts_with(role) && name.ends_with(&suffix))
                .collect();
            assert_eq!(names.len(), 1, "{role}: {names:?}");
            fs::read_to_string(logs.join(&names[0])).unwrap()
        };
        assert!(log("client-").contains("role=client"));
        let library = log("library-");
        assert_eq!(
            library.contains("client instance created"),
            created,
            "{filter:?}: {library}"
        );
    }
}

/// COM-01 Fault (Kill parity) and COM-03 Fault (lost and timed-out answers,
/// never replayed), executable case: a daemon's refusal (even one coded
/// `io_error`), a partial termination, a connection lost during the hello or
/// after the Kill, and an answer that never comes within the ten-second
/// `kill_ms` each fail the kill with status 125 and the diagnostic kill gave
/// before #100: the daemon's own message, `lost connection to session <id>`
/// and the CLI's unconfirmed termination. The Kill is never sent again.
#[test]
fn a_refused_partial_lost_or_unconfirmed_kill_is_a_failed_kill() {
    let peer = Peer::new();
    let refusal = json!({ "code": "invalid_state", "message": "session refused" });
    let failure = json!({ "code": "io_error", "message": "session write failed" });
    let partial = json!({ "code": "cleanup_failed", "message": "cleanup failed" });
    for (outcome, result, error, expected) in [
        ("rejected", Value::Null, refusal, "session refused"),
        ("rejected", Value::Null, failure, "session write failed"),
        (
            "failed",
            termination(exit(143), "incomplete"),
            partial,
            "cleanup failed",
        ),
    ] {
        let child = peer.client();
        let mut stream = peer.kill_request();
        answer(&mut stream, outcome, result, error);
        assert_eq!(failed(child), expected);
        assert_eq!(receive(&mut stream), None, "the Kill was sent again");
    }

    let lost = format!("lost connection to session {ID}");
    let child = peer.client();
    let mut stream = peer.accept();
    assert!(read_frame(&mut stream).is_ok());
    drop(stream);
    assert_eq!(failed(child), lost);

    let child = peer.client();
    drop(peer.kill_request());
    assert_eq!(failed(child), lost);

    // The product's `kill_ms`, which starts after the client does.
    let clock = peer.still_clock();
    let child = peer.client();
    let mut stream = peer.kill_request();
    // Still waiting for the answer at the ten seconds' last millisecond.
    peer.kept_at(&clock, 9_999);
    clock.set(10_000);
    assert_eq!(
        failed(child),
        format!("termination of session {ID} was not confirmed")
    );
    assert_eq!(receive(&mut stream), None, "the Kill was sent again");
}

/// COM-01 and COM-03 Fault, executable case: a daemon that accepts but never
/// answers the hello fails the kill at the frozen two-second hello deadline,
/// not `kill_ms`, which outlasts `BOUND` here, with kill's diagnostic from
/// before #100. The Kill was refused before it was sent, so this is never
/// reported as an unconfirmed termination.
#[test]
fn a_silent_hello_fails_at_the_hello_deadline_without_sending_the_kill() {
    let peer = Peer::new();
    let clock = peer.still_clock();
    let child = peer.client();
    let mut stream = peer.accept();
    peer.kept_at(&clock, 1_999);
    clock.set(2_000);
    assert_eq!(failed(child), format!("session {ID} did not respond"));
    assert_eq!(
        read_frame(&mut stream)
            .ok()
            .map(|frame| HelloRequest::from_frame(&frame).unwrap()),
        Some(HelloRequest {
            protocol: PROTOCOL_VERSION
        })
    );
    assert_eq!(receive(&mut stream), None, "the Kill was sent");
}

/// COM-01 Fault, executable case (required support, never inferred from
/// release identity): Kill needs daemon wire revision 1, so a session of
/// this release whose hello does not advertise it is refused with the library's diagnostic, and no request is
/// ever sent.
#[test]
fn kill_needs_daemon_wire_revision_1_and_never_sends_a_request_without_it() {
    let peer = Peer::new();
    let child = peer.client();
    let mut stream = peer.hello(json!({
        "capabilities": ["attach", "kill", "state-v1", "client-startup-v1"],
        "daemon_wire_v1": null,
    }));
    assert_eq!(receive(&mut stream), None);
    assert_eq!(
        failed(child),
        "the session daemon does not advertise daemon wire revision 1"
    );
}

/// COM-01 Fault (Kill parity), executable case: HUP, TERM or INT while
/// waiting for the Kill's answer returns 128+signal silently, without waiting for `kill_ms`,
/// which outlasts `BOUND` here.
#[test]
fn a_signal_while_waiting_for_confirmation_is_the_signal_status() {
    let peer = Peer::new();
    let child = peer.client();
    let _stream = peer.kill_request();
    unsafe {
        libc::kill(child.id() as i32, libc::SIGTERM);
    }
    assert_eq!(finish(child), (143, String::new(), String::new()));
}

/// LIB-01 executable case: the client loads the library in its own version
/// folder whatever `current`, the working directory and the ambient search
/// paths name. Each of those holds a client library stand-in describing
/// this release, whose calls abort, so the kill succeeds only through the
/// library beside the executable.
#[test]
fn the_library_beside_the_executable_is_used_whatever_current_cwd_and_search_paths() {
    let peer = Peer::new();
    let decoys = peer.home.path().join("decoys");
    let other = peer.executables().join("9.9.9");
    for folder in [&decoys, &other] {
        fs::create_dir_all(folder).unwrap();
        let decoy = folder.join(climon2_core::layout::client_library_name());
        stand_in::compile(&decoy, VERSION, &[]).unwrap();
    }
    fs::write(peer.executables().join("current"), "9.9.9\n").unwrap();
    let child = peer
        .command()
        .current_dir(&decoys)
        .env("LD_LIBRARY_PATH", &decoys)
        .env("DYLD_FALLBACK_LIBRARY_PATH", &decoys)
        .spawn()
        .unwrap();
    let mut stream = peer.kill_request();
    answer(
        &mut stream,
        "ok",
        termination(exit(0), "complete"),
        Value::Null,
    );
    assert_eq!(finish(child), (0, String::new(), String::new()));
}

/// LIB-02 executable case: a missing library, one describing another
/// release, and faulty ones (no bootstrap, an incomplete function table)
/// each fail the kill with status 125 and the loader's explicit diagnostic
/// naming the library beside the executable, before anything connects to
/// the session. An executable outside any version folder (Cargo's own
/// output) has no library of its release and fails the same way.
#[test]
fn a_missing_wrong_release_or_faulty_library_fails_before_any_connection() {
    let peer = Peer::new();
    let uninstalled = peer
        .command_at(Path::new(env!("CARGO_BIN_EXE_climon2-client")))
        .spawn()
        .unwrap();
    let message = failed(uninstalled);
    assert!(
        message.starts_with("cannot locate the client library: "),
        "{message}"
    );
    peer.assert_never_connected();

    // The client names the library under its own canonical path (ADR 0001),
    // which on macOS is under `/private/tmp`.
    let library = fs::canonicalize(peer.library()).unwrap();
    let named = format!("cannot load the client library {}: ", library.display());
    fs::remove_file(&library).unwrap();
    let message = failed(peer.client());
    assert!(message.starts_with(&named), "{message}");
    peer.assert_never_connected();

    for (release, options) in [
        ("0.0.1", &[][..]),
        (VERSION, &["-DNO_BOOTSTRAP"][..]),
        (VERSION, &["-DINCOMPLETE_TABLE"][..]),
    ] {
        stand_in::compile(&library, release, options).unwrap();
        let message = failed(peer.client());
        assert!(message.starts_with(&named), "{options:?}: {message}");
        peer.assert_never_connected();
        fs::remove_file(&library).unwrap();
    }
}
