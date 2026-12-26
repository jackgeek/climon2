//! Sessions whose daemon is the test, and a `c2` command that probes them on
//! the CLI's hook clock (`CLIMON2_CLI_CLOCK`), which the test moves. The same
//! on every platform.
use climon2_core::{metadata::SessionMetadata, protocol::read_frame};
use climon2_platform::{
    process,
    runtime::{self, SocketStream},
};
use climon2_test_term::{give_up, hook_clock::StillClock};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    process::{Child, Command, Output, Stdio},
    sync::mpsc::{Receiver, channel},
    thread::{JoinHandle, spawn},
};

/// A climon2 home in a folder short enough for a socket's path.
pub struct Home(tempfile::TempDir);

impl Home {
    pub fn new() -> Self {
        let home = Self(tempfile::tempdir_in(runtime::temp_root()).unwrap());
        fs::create_dir_all(home.path().join("sessions")).unwrap();
        home
    }

    fn path(&self) -> PathBuf {
        self.0.path().join("home")
    }

    /// Records session `suffix`, whose daemon is this process, and returns
    /// what is recorded. A higher `suffix` is a newer session.
    pub fn record(&self, suffix: u8) -> SessionMetadata {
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

    pub fn save(&self, metadata: &SessionMetadata) {
        fs::write(self.file(metadata), metadata.to_json().unwrap()).unwrap();
    }

    pub fn file(&self, metadata: &SessionMetadata) -> PathBuf {
        let name = format!("{}.pty", metadata.session_id);
        self.path().join("sessions").join(name)
    }

    /// Starts `c2` with `arguments` on a clock that stands still at 0.
    pub fn start(&self, arguments: &[&str]) -> Running {
        let logs = self.path().join("logs").join("general");
        // The logs say what an earlier command kept, so each has its own.
        let _ = fs::remove_dir_all(&logs);
        let clock = StillClock::stopped(self.0.path().join("clock"));
        let mut command = Command::new(env!("CARGO_BIN_EXE_climon2-cli"));
        command
            .args(arguments)
            .env("CLIMON2_HOME", self.path())
            .env("CLIMON2_CLI_CLOCK", clock.file())
            .env_remove("CLIMON2_LOG")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        let local = climon2_test_term::local_app_data();
        #[cfg(windows)]
        command.env("LOCALAPPDATA", local.path());
        Running {
            child: command.spawn().unwrap(),
            clock,
            logs,
            #[cfg(windows)]
            _local: local,
        }
    }
}

/// A running `c2`, ended with the test if the test fails.
pub struct Running {
    child: Child,
    clock: StillClock,
    logs: PathBuf,
    #[cfg(windows)]
    _local: climon2_test_term::LocalAppData,
}

impl Running {
    /// Moves the clock to `millis`.
    pub fn set(&self, millis: u64) {
        self.clock.set(millis);
    }

    /// Moves the clock to `millis`, and waits until a probe has found its
    /// deadline not passed there. A command that ends instead, as one whose
    /// probes run on another clock does, fails the test.
    pub fn reach(&mut self, millis: u64) {
        self.set(millis);
        let kept = format!("session probe kept at {millis} ms on a clock standing still");
        give_up::wait_for(&kept, || {
            let ended = self.child.try_wait().unwrap();
            assert!(ended.is_none(), "ended before {millis} ms: {ended:?}");
            logged(&self.logs).contains(&kept).then_some(())
        });
    }

    /// Its status and output, once it has ended by itself.
    pub fn end(mut self) -> Output {
        let status = give_up::wait_for("c2's end", || self.child.try_wait().unwrap());
        let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
        let pipes = (self.child.stdout.take(), self.child.stderr.take());
        pipes.0.unwrap().read_to_end(&mut stdout).unwrap();
        pipes.1.unwrap().read_to_end(&mut stderr).unwrap();
        Output {
            status,
            stdout,
            stderr,
        }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// A session's daemon, as one probe sees it.
pub struct Peer {
    /// Says when the probe's hello has come.
    heard: Receiver<()>,
    serving: JoinHandle<()>,
}

impl Peer {
    /// Waits for the probe's hello. A probe sets its deadline before it sends
    /// that, so only then can a test move the clock and leave the deadline at
    /// 2,000.
    pub fn hear(&self) {
        give_up::received("a probe's hello", &self.heard);
    }

    /// Waits until the probe has closed its connection.
    pub fn end(self) {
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
pub fn serve(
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
