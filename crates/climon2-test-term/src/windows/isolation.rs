//! A test's private climon2 world on Windows, as `isolation.rs` is on Unix
//! (#548): its own home and local application data, an environment with
//! nothing of the test's climon2 settings, and an end to every process started
//! in it when the isolation goes: a job ends them, but for the sessions, which
//! are outside every job.

use super::{JobShape, LocalAppData, Terminal, end_process, held, local_app_data};
use crate::{HostSettings, Options};
use climon2_core::metadata::SessionMetadata;
use climon2_platform::process;
use portable_pty::CommandBuilder;
use std::{
    env, fs,
    os::windows::io::OwnedHandle,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    thread,
};
use tempfile::TempDir;

static NEXT_ID: AtomicU64 = AtomicU64::new(0);

/// The variables a Windows program needs to start and find system files,
/// kept from the test's environment when nothing else is.
const SYSTEM: [&str; 7] = [
    "SystemRoot",
    "SystemDrive",
    "windir",
    "ComSpec",
    "PATHEXT",
    "NUMBER_OF_PROCESSORS",
    "PROCESSOR_ARCHITECTURE",
];

/// Builds a test command; on Windows nothing more is needed, as every
/// handle a test makes is not inheritable.
pub fn process_command(executable: impl AsRef<std::ffi::OsStr>) -> std::process::Command {
    std::process::Command::new(executable)
}

pub struct Isolation {
    directory: TempDir,
    local: LocalAppData,
    id: String,
    /// Ends every process still in it once the isolation and every terminal
    /// started in it have gone. It lets a process start outside it, as the
    /// daemon must.
    job: Arc<OwnedHandle>,
}

impl Default for Isolation {
    fn default() -> Self {
        Self::new()
    }
}

impl Isolation {
    pub fn new() -> Self {
        let directory = tempfile::tempdir().expect("isolated home");
        fs::create_dir(directory.path().join("climon2")).expect("isolated climon2 home");
        let id = format!(
            "climon2-{}-{}",
            std::process::id(),
            NEXT_ID.fetch_add(1, Ordering::Relaxed)
        );
        let job = JobShape::AllowsBreakaway
            .create()
            .expect("the isolation's job")
            .expect("a job that allows breakaway");
        Self {
            directory,
            local: local_app_data(),
            id,
            job: Arc::new(job),
        }
    }

    pub fn home(&self) -> &Path {
        self.directory.path()
    }

    pub fn climon2_home(&self) -> PathBuf {
        self.home().join("climon2")
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    /// `executable` with this isolation's environment alone: its home and
    /// local application data, the system's variables, and `PATH` holding
    /// the workspace's binaries and the system folders.
    pub fn command(&self, executable: impl AsRef<std::ffi::OsStr>) -> CommandBuilder {
        let mut command = CommandBuilder::new(executable);
        command.env_clear();
        for name in SYSTEM {
            if let Some(value) = env::var_os(name) {
                command.env(name, value);
            }
        }
        let system = PathBuf::from(env::var_os("SystemRoot").expect("SystemRoot"));
        let binaries = env::current_exe()
            .expect("locate test executable")
            .parent()
            .and_then(Path::parent)
            .expect("binary directory")
            .to_owned();
        let path = env::join_paths([binaries, system.join("System32"), system]).expect("a PATH");
        command.cwd(self.home());
        command.env("PATH", path);
        command.env("USERPROFILE", self.home());
        command.env("HOME", self.home());
        command.env("TEMP", self.home());
        command.env("TMP", self.home());
        command.env("LOCALAPPDATA", self.local.path());
        command.env("CLIMON2_HOME", self.climon2_home());
        command.env("CLIMON2_TEST_ISOLATION", self.id());
        command.env("TERM", "xterm-256color");
        for (name, limit) in crate::give_up::session_limits() {
            command.env(name, limit);
        }
        if let Some(profile) = env::var_os("LLVM_PROFILE_FILE") {
            command.env("LLVM_PROFILE_FILE", profile);
        }
        command
    }

    /// Hosts `command` under the Windows Terminal model, in this isolation's
    /// job.
    pub fn terminal(&self, command: CommandBuilder, rows: u16, cols: u16) -> Terminal {
        Terminal::spawn_in(
            command,
            rows,
            cols,
            Options::default(),
            HostSettings::default(),
            Some(Arc::clone(&self.job)),
        )
        .expect("a hosted terminal")
    }

    /// No process started in this isolation is still running, and no
    /// session left its metadata.
    pub fn assert_clean(&self) {
        // A process that has exited leaves its job's count a moment later.
        crate::give_up::wait_for(&format!("no live test processes in {}", self.id), || {
            JobShape::emptied(&self.job)
                .expect("the job's processes")
                .then_some(())
        });
        // Nor has a session's daemon, which is outside the job. It takes its
        // record away as it ends, and `c2 list` leaves it out before that.
        crate::give_up::wait_for(&format!("no live session daemons in {}", self.id), || {
            self.daemons().is_empty().then_some(())
        });
        let sessions = self.climon2_home().join("sessions");
        if sessions.exists() {
            for entry in fs::read_dir(sessions).expect("scan session metadata") {
                let path = entry.expect("session entry").path();
                assert!(
                    path.extension().is_none_or(|ext| ext != "pty"),
                    "leaked metadata: {}",
                    path.display()
                );
            }
        }
    }
}

impl Isolation {
    /// The sessions this home still names whose daemon runs. A stand-in for
    /// a daemon is a part of the test, and is none.
    fn daemons(&self) -> Vec<SessionMetadata> {
        let entries = fs::read_dir(self.climon2_home().join("sessions"));
        let named = entries.into_iter().flatten().flatten().filter_map(|entry| {
            let path = entry.path();
            SessionMetadata::from_json(&path, &fs::read(&path).ok()?).ok()
        });
        named
            .filter(|session| session.daemon_pid != std::process::id())
            .filter(|session| process::is_same_daemon(session).unwrap_or(false))
            .collect()
    }

    /// Ends every session that the test left in this home: its daemon and
    /// what that started, among it the session's program, which may be the
    /// test binary itself. A session outlives the isolation's job, as it
    /// outlives a user's terminal, and a home whose files it has open is not
    /// removed, so its program would never hear that the test is over (#2586).
    fn end_sessions(&self) {
        for session in self.daemons() {
            let started = held::started_by(session.daemon_pid, session.daemon_start_time);
            end_process(session.daemon_pid);
            for program in &started {
                end_process(program.pid);
            }
        }
    }
}

impl Drop for Isolation {
    /// Ends the sessions the test left ([`Self::end_sessions`]). Then makes
    /// the blanket checks unless the test has already failed: those of a
    /// monitor-link scenario (SEC-10) on a home with `links/`, and the search
    /// for secrets and session text of a web monitor scenario (spec #1300) on
    /// a home a web monitor ran in. The job's last handle goes with the
    /// isolation, or with its last terminal, ending whatever is still in it.
    fn drop(&mut self) {
        self.end_sessions();
        let home = self.climon2_home();
        if thread::panicking() {
            return;
        }
        if home.join("links").exists() {
            crate::blanket::check(&home);
        }
        if crate::blanket::web::ran_in(&home) {
            crate::blanket::web::check(&home);
        }
    }
}
