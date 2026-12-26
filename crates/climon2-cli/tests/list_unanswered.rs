//! #2292: `c2 list` says when a session did not answer, on every platform. The
//! two seconds it waits pass only on the CLI's hook clock, which the test moves.
use climon2_core::{
    metadata::SessionMetadata,
    protocol::{Frame, read_frame, write_frame},
};
use climon2_platform::{
    process,
    runtime::{self, SocketStream},
};
use climon2_test_term::{give_up, hook_clock::StillClock};
use std::{
    fs,
    io::Read,
    net::Shutdown,
    path::{Path, PathBuf},
    process::{Child, Command, Output, Stdio},
    sync::mpsc::{Receiver, channel},
    thread::{JoinHandle, spawn},
};

/// A climon2 home in a folder short enough for a socket's path.
struct Home(tempfile::TempDir);

impl Home {
    fn new() -> Self {
        let home = Self(tempfile::tempdir_in(runtime::temp_root()).unwrap());
        fs::create_dir_all(home.path().join("sessions")).unwrap();
        home
    }

    fn path(&self) -> PathBuf {
        self.0.path().join("home")
    }

    /// Records session `suffix`, whose daemon is this process, and returns
    /// what is recorded. A higher `suffix` is a newer session.
    fn record(&self, suffix: u8) -> SessionMetadata {
        let pid = std::process::id();
        let metadata = serde_json::from_value(serde_json::json!({
            "format_version": 1,
            "session_id": format!("12345678-1234-4234-8234-12345678900{suffix}"),
            "socket_path": self.0.path().join(format!("{suffix}.sock")),
            "daemon_pid": pid,
            "daemon_start_time": process::start_time(pid).unwrap().unwrap(),
            "daemon_linux_identity": process::linux_identity(pid).unwrap(),
            "command": "bash", "args": [], "cwd": self.0.path(), "depth": 1,
            "created_at": format!("2026-07-02T05:04:0{suffix}.000Z"),
            "climon2_version": "0.1.0",
        }))
        .unwrap();
        self.save(&metadata);
        metadata
    }

    fn save(&self, metadata: &SessionMetadata) {
        fs::write(self.file(metadata), metadata.to_json().unwrap()).unwrap();
    }

    fn file(&self, metadata: &SessionMetadata) -> PathBuf {
        let name = format!("{}.pty", metadata.session_id);
        self.path().join("sessions").join(name)
    }

    /// What `c2 list` prints when `silent` has had its hello, `other`'s probe
    /// is over, and two seconds then pass. It still waits 1 ms before that.
    fn list_after_two_seconds(&self, arguments: &[&str], silent: &Peer, other: Peer) -> String {
        let logs = self.path().join("logs").join("general");
        // The logs say what an earlier list kept, so each has its own.
        let _ = fs::remove_dir_all(&logs);
        let clock = StillClock::stopped(self.0.path().join("clock"));
        let mut command = Command::new(env!("CARGO_BIN_EXE_climon2-cli"));
        command
            .arg("list")
            .args(arguments)
            .env("CLIMON2_HOME", self.path())
            .env("CLIMON2_CLI_CLOCK", clock.file())
            .env_remove("CLIMON2_LOG")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        let _local = {
            let local = climon2_test_term::local_app_data();
            command.env("LOCALAPPDATA", local.path());
            local
        };
        let mut listing = Listing(command.spawn().unwrap());
        // A probe sets its deadline before it sends its hello, so only now can
        // the clock move and leave the silent session's deadline at 2,000.
        give_up::received("the silent session's hello", &silent.heard);
        other.end();
        clock.set(1_999);
        let kept = "session probe kept at 1999 ms on a clock standing still";
        give_up::wait_for(kept, || logged(&logs).contains(kept).then_some(()));
        assert!(listing.0.try_wait().unwrap().is_none(), "ended early");
        clock.set(2_000);
        let output = listing.end();
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        assert!(output.stderr.is_empty(), "{output:?}");
        String::from_utf8(output.stdout).unwrap()
    }
}

/// A running `c2 list`, ended with the test if the test fails.
struct Listing(Child);

impl Listing {
    /// Its status and output, once it has ended by itself.
    fn end(mut self) -> Output {
        let status = give_up::wait_for("c2 list's end", || self.0.try_wait().unwrap());
        let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
        let pipes = (self.0.stdout.take(), self.0.stderr.take());
        pipes.0.unwrap().read_to_end(&mut stdout).unwrap();
        pipes.1.unwrap().read_to_end(&mut stderr).unwrap();
        Output {
            status,
            stdout,
            stderr,
        }
    }
}

impl Drop for Listing {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// A session's daemon, as one probe sees it.
struct Peer {
    /// Says when the probe's hello has come.
    heard: Receiver<()>,
    serving: JoinHandle<()>,
}

impl Peer {
    /// Waits until the probe has closed its connection.
    fn end(self) {
        give_up::wait_for("the probe's end", || {
            self.serving.is_finished().then_some(())
        });
        self.serving.join().unwrap();
    }
}

/// What the logs in `folder` say so far.
fn logged(folder: &Path) -> String {
    let files = fs::read_dir(folder).into_iter().flatten();
    files
        .filter_map(|file| fs::read_to_string(file.ok()?.path()).ok())
        .collect()
}

/// Listens as `session`'s daemon: reads the hello of the next probe, reacts to
/// it with `react`, and ends once the probe has closed its connection.
fn serve(
    session: &SessionMetadata,
    react: impl FnOnce(&mut SocketStream) + Send + 'static,
) -> Peer {
    let listener = runtime::bind(Path::new(session.socket_path.as_str())).unwrap();
    let (hello, heard) = channel();
    let serving = spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        read_frame(&mut stream).unwrap();
        // A test that has failed no longer listens.
        let _ = hello.send(());
        react(&mut stream);
        // Windows may reset a connection where Unix ends it.
        let _ = stream.read_to_end(&mut Vec::new());
    });
    Peer { heard, serving }
}

/// Serves `session` with a hello reply that carries a state and a name.
fn answering(session: &SessionMetadata) -> Peer {
    let reply = serde_json::json!({
        "session_id": session.session_id, "climon2_version": "0.1.0", "protocol": 1,
        "capabilities": ["state-v1"],
        "state": {"lifecycle": "detached", "attachments": 0, "controlled": false},
        "annotations": {"name": "api", "color": null, "note": null},
    });
    let reply = Frame::new(1, serde_json::to_vec(&reply).unwrap()).unwrap();
    serve(session, move |stream| write_frame(stream, &reply).unwrap())
}

/// A session whose daemon says nothing for two seconds is listed, in its place
/// by age, as one that did not answer; its record and socket are kept.
#[test]
fn a_session_that_does_not_answer_in_two_seconds_is_listed_as_unanswered() {
    let home = Home::new();
    let [live, silent] = [1, 2].map(|suffix| home.record(suffix));
    let ids = [&silent, &live].map(|session| session.session_id.as_str());

    let held = serve(&silent, |_| {});
    let table = home.list_after_two_seconds(&[], &held, answering(&live));
    held.end();
    fs::remove_file(silent.socket_path.as_str()).unwrap();
    fs::remove_file(live.socket_path.as_str()).unwrap();
    let rows: Vec<Vec<&str>> = table
        .lines()
        .map(|line| line.split_whitespace().collect())
        .collect();
    assert_eq!(rows.len(), 3, "{table}");
    assert_eq!([rows[1][0], rows[2][0]], ids, "{table}");
    // After the ID, the date and the time.
    assert_eq!(rows[1][3..], ["0.1.0", "unanswered", "-", "-", "bash"]);
    assert_eq!(rows[2][3..], ["0.1.0", "detached", "0", "api", "bash"]);

    let held = serve(&silent, |_| {});
    let json = home.list_after_two_seconds(&["--json"], &held, answering(&live));
    held.end();
    let json: serde_json::Value = serde_json::from_str(&json).unwrap();
    let mut expected = [&silent, &live].map(|session| serde_json::to_value(session).unwrap());
    for (session, answered) in expected.iter_mut().zip([false, true]) {
        session["answered"] = answered.into();
        for key in ["state", "name", "color", "note"] {
            session[key] = serde_json::Value::Null;
        }
    }
    expected[1]["state"] =
        serde_json::json!({"lifecycle": "detached", "attachments": 0, "controlled": false});
    expected[1]["name"] = "api".into();
    assert_eq!(json, serde_json::json!(expected));

    assert!(home.file(&silent).exists());
    assert!(Path::new(silent.socket_path.as_str()).exists());
}

/// A session that has ended is not one that did not answer: neither one whose
/// daemon closes the connection without an answer, as one that ends during the
/// probe does, nor one whose daemon is gone.
#[test]
fn a_session_that_has_ended_is_not_listed_as_unanswered() {
    let home = Home::new();
    let [mut gone, ending, silent] = [1, 2, 3].map(|suffix| home.record(suffix));
    // This process's PID, but not its start: an earlier process's.
    gone.daemon_start_time = 0;
    if let Some(identity) = &mut gone.daemon_linux_identity {
        identity.start_ticks = 0;
    }
    home.save(&gone);

    let held = serve(&silent, |_| {});
    let ended = serve(&ending, |stream| stream.shutdown(Shutdown::Write).unwrap());
    let table = home.list_after_two_seconds(&[], &held, ended);
    held.end();

    assert_eq!(table.lines().count(), 2, "{table}");
    assert!(table.contains(silent.session_id.as_str()), "{table}");
    assert!(!home.file(&gone).exists(), "an ended session's record");
}
