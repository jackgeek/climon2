use crate::{TempHome, give_up, ownership, runtime_directory};
use portable_pty::CommandBuilder;
use std::{
    env, fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    thread,
};

static NEXT_ID: AtomicU64 = AtomicU64::new(0);

/// Builds a test command without inheriting unrelated PTY descriptors.
pub fn process_command(executable: impl AsRef<std::ffi::OsStr>) -> std::process::Command {
    let command = std::process::Command::new(executable);
    #[cfg(target_os = "linux")]
    let mut command = command;
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::process::CommandExt;
        // openpty sets CLOEXEC after allocation; another thread can fork in between.
        // Mark only the child's copies, preserving stdio and spawn's error pipe.
        unsafe {
            command.pre_exec(|| {
                if nix::libc::close_range(3, u32::MAX, nix::libc::CLOSE_RANGE_CLOEXEC as i32) == -1
                {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        // The hook makes the caller's `spawn` fork (#1802).
        climon2_platform::process::unix::before_fork();
    }
    command
}

pub fn bin_path(name: &str) -> PathBuf {
    let executable = env::current_exe().expect("locate test executable");
    let path = executable
        .parent()
        .expect("deps directory")
        .parent()
        .expect("binary directory")
        .join(name);
    assert!(
        path.is_file(),
        "missing workspace binary {}; run cargo test --workspace (no nested builds)",
        path.display()
    );
    path
}

/// The workspace's client library, which Cargo leaves beside the test
/// executables in `deps/` (it uplifts only binaries).
pub fn client_library_path() -> PathBuf {
    let executable = env::current_exe().expect("locate test executable");
    let path = executable
        .parent()
        .expect("deps directory")
        .join(climon2_core::layout::client_library_name());
    assert!(
        path.is_file(),
        "missing workspace client library {}; run cargo test --workspace (no nested builds)",
        path.display()
    );
    path
}

/// Copies an executable a test will run. `cp` writes the copy, so this process never holds
/// it open: Linux refuses to execute a file any process holds open for writing (ETXTBSY),
/// and a child forked by another test thread holds every descriptor it inherited until it
/// execs.
pub fn copy_executable(from: &Path, to: &Path) {
    let status = std::process::Command::new("cp")
        .arg(from)
        .arg(to)
        .status()
        .expect("run cp");
    assert!(
        status.success(),
        "cp {} {}: {status}",
        from.display(),
        to.display()
    );
}

pub struct Isolation {
    directory: TempHome,
    id: String,
}

impl Default for Isolation {
    fn default() -> Self {
        Self::new()
    }
}

impl Isolation {
    pub fn new() -> Self {
        let directory = tempfile::tempdir().expect("isolated HOME");
        fs::create_dir(directory.path().join("climon2")).expect("isolated climon2 home");
        let id = format!(
            "climon2-{}-{}",
            std::process::id(),
            NEXT_ID.fetch_add(1, Ordering::Relaxed)
        );
        ownership::register(&id, directory.path());
        let climon2_home = directory.path().join("climon2");
        let directory = TempHome::new(directory, climon2_home);
        Self { directory, id }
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

    pub fn command(&self, executable: impl AsRef<std::ffi::OsStr>) -> CommandBuilder {
        let mut command = CommandBuilder::new(executable);
        command.env_clear();
        command.cwd(self.home());
        command.env("HOME", self.home());
        command.env("CLIMON2_HOME", self.climon2_home());
        command.env(ownership::MARKER, self.id());
        command.env(
            "PATH",
            format!(
                "{}:/usr/bin:/bin",
                bin_path("climon2-fixture").parent().unwrap().display()
            ),
        );
        command.env("TERM", "xterm-256color");
        command.env("LANG", "en_US.UTF-8");
        command.env("SHELL", crate::terminal::harness_shell());
        for (name, limit) in give_up::session_limits() {
            command.env(name, limit);
        }
        // The test run's directory, so the product's runtime directories and
        // temporary files go with it when the run ends (#978).
        for name in [
            "LLVM_PROFILE_FILE",
            climon2_platform::runtime::TEST_TMP,
            "TMPDIR",
        ] {
            if let Some(value) = env::var_os(name) {
                command.env(name, value);
            }
        }
        command
    }

    /// Hosts `command` in a terminal of `rows` by `cols`. Its processes are
    /// this isolation's by the marker [`Self::command`] sets.
    pub fn terminal(&self, command: CommandBuilder, rows: u16, cols: u16) -> crate::Terminal {
        crate::Terminal::spawn(command, rows, cols).expect("a terminal")
    }

    /// Pids of the live processes this test owns, whatever their environment.
    pub fn owned_pids(&self) -> Vec<i32> {
        ownership::live(&self.id)
            .into_iter()
            .map(|(pid, _)| pid)
            .collect()
    }

    pub fn assert_clean(&self) {
        let leaks = ownership::live(&self.id);
        assert!(leaks.is_empty(), "live test processes: {leaks:?}");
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
        let runtime = runtime_directory(&self.climon2_home());
        if runtime.exists() {
            use std::os::unix::fs::FileTypeExt;
            for entry in fs::read_dir(runtime).expect("scan runtime directory") {
                let entry = entry.expect("runtime entry");
                assert!(
                    !entry.file_type().expect("runtime type").is_socket(),
                    "leaked socket: {}",
                    entry.path().display()
                );
            }
        }
    }
}

impl Drop for Isolation {
    /// Forgets the test's processes, and makes the blanket checks unless
    /// the test has already failed: those of a monitor-link scenario
    /// (SEC-07, SEC-10) on a home with `links/`, and the search for secrets
    /// and session text of a web monitor scenario (spec #1300) on a home a
    /// web monitor ran in.
    fn drop(&mut self) {
        ownership::forget(&self.id);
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
