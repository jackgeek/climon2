//! The harness's host on Linux and macOS: daemons stopped and resumed with
//! SIGSTOP and SIGCONT, attention asked through a FIFO, the tarball unpacked
//! with `tar` and installed with its `install`, and users in `/tmp`, short
//! enough for every Unix socket path.

use crate::harness::within::Within;
use climon2_test_term::Terminal;
use std::{
    ffi::{OsStr, OsString},
    fs, io,
    io::Write,
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

/// The archive's platform suffix.
#[cfg(target_os = "linux")]
pub(crate) const SUFFIX: &str = "-linux-x86_64-gnu";
#[cfg(target_os = "macos")]
pub(crate) const SUFFIX: &str = "-macos-universal";
/// The installed launcher.
pub(crate) const LAUNCHER: &str = "c2";
/// Unix measures LIM-13's relay floods.
pub(crate) const RELAY_FLOOD: bool = true;
/// How a stalled daemon is stopped, as the report says it.
pub(crate) const STOP: &str = "SIGSTOP";

fn signal(daemons: &[i32], signal: libc::c_int) {
    for &daemon in daemons {
        // SAFETY: the pids are this run's session daemons.
        unsafe { libc::kill(daemon, signal) };
    }
}

/// Stops each daemon.
pub(crate) fn stop(daemons: &[i32]) {
    signal(daemons, libc::SIGSTOP);
}

/// Resumes each daemon [`stop`] stopped.
pub(crate) fn resume(daemons: &[i32]) {
    signal(daemons, libc::SIGCONT);
}

/// Ends a daemon that outlived `c2 kill`.
pub(crate) fn kill(daemon: i32) {
    signal(&[daemon], libc::SIGKILL);
}

/// Ends outright everything a terminal started: its child leads a process
/// group of its own.
pub(crate) fn end_all(terminal: &Terminal) {
    // SAFETY: the pid leads the terminal's own process group.
    unsafe { libc::killpg(terminal.pid(), libc::SIGKILL) };
}

/// A session's attention channel: a FIFO in the user's home, which the
/// workload reopens after each writer closes it.
#[derive(Clone, Debug)]
pub(crate) struct Attention(PathBuf);

impl Attention {
    pub(crate) fn create(home: &Path, title: &str) -> io::Result<Self> {
        let fifo = home.join(format!("{title}.fifo"));
        let path = std::ffi::CString::new(fifo.as_os_str().as_encoded_bytes())?;
        // SAFETY: `path` is a valid C string.
        if unsafe { libc::mkfifo(path.as_ptr(), 0o600) } != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self(fifo))
    }

    /// The workload's `--attention` argument.
    pub(crate) fn argument(&self) -> &OsStr {
        self.0.as_os_str()
    }

    /// Writes `line` to the workload's FIFO.
    pub(crate) fn ask(&self, line: &str) -> io::Result<()> {
        let mut writer = fs::OpenOptions::new().write(true).open(&self.0)?;
        writer.write_all(format!("{line}\n").as_bytes())
    }
}

/// Unpacks the tarball `archive` into `into`.
pub(crate) fn extract(archive: &Path, into: &Path) -> Command {
    let mut command = Command::new("tar");
    command.arg("-xzf").arg(archive).arg("-C").arg(into);
    command
}

/// The archive's own installer, installing into `home`.
pub(crate) fn installer(payload: &Path, home: &Path) -> Command {
    let mut command = Command::new(payload.join("install"));
    command
        .env_clear()
        .env("HOME", payload)
        .env("PATH", "/usr/bin:/bin")
        .arg("--dir")
        .arg(home);
    command
}

/// Where a user's folders go; nothing else is needed per user.
pub(crate) struct Local;

impl Local {
    pub(crate) fn new() -> io::Result<Self> {
        Ok(Self)
    }

    /// Short, so every Unix socket path fits.
    pub(crate) fn temp_root(&self) -> PathBuf {
        PathBuf::from("/tmp")
    }
}

/// A user's whole environment: none of the harness's is inherited.
pub(crate) fn environment(
    _local: &Local,
    home: &Path,
    climon2_home: &Path,
    executables: &Path,
) -> (bool, Vec<(&'static str, OsString)>) {
    let mut path = OsString::from(executables);
    path.push(":/usr/bin:/bin");
    (
        true,
        vec![
            ("HOME", home.into()),
            ("CLIMON2_HOME", climon2_home.into()),
            ("PATH", path),
            ("TERM", "xterm-256color".into()),
            ("LANG", "en_US.UTF-8".into()),
            ("USER", std::env::var_os("USER").unwrap_or_default()),
        ],
    )
}

fn limit() -> libc::rlimit {
    let mut limit = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    // SAFETY: `limit` is a valid, writable rlimit.
    unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &mut limit) };
    limit
}

/// Raises the soft descriptor limit to the hard one, for a hundred
/// clients and their terminals; disclosed in the environment.
pub(crate) fn raise_descriptor_limit() {
    let mut limit = limit();
    limit.rlim_cur = limit.rlim_max.min(65_536);
    // SAFETY: `limit` is a valid rlimit.
    unsafe { libc::setrlimit(libc::RLIMIT_NOFILE, &limit) };
}

/// The descriptor limit, as the report discloses it.
pub(crate) fn descriptor_limit() -> String {
    let limit = limit();
    format!(
        "descriptor limit {} (hard {})",
        limit.rlim_cur, limit.rlim_max
    )
}

fn output(program: &str, args: &[&str]) -> String {
    Command::new(program)
        .args(args)
        .output()
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
        .unwrap_or_default()
}

/// The kernel, as `uname -srv` prints it.
pub(crate) fn os() -> String {
    output("uname", &["-srv"])
}

/// The processor and the memory.
pub(crate) fn hardware() -> String {
    if cfg!(target_os = "macos") {
        return format!(
            "{}; {} bytes of memory",
            output("/usr/sbin/sysctl", &["-n", "machdep.cpu.brand_string"]),
            output("/usr/sbin/sysctl", &["-n", "hw.memsize"])
        );
    }
    let cpu = fs::read_to_string("/proc/cpuinfo").unwrap_or_default();
    let memory = fs::read_to_string("/proc/meminfo").unwrap_or_default();
    format!(
        "{}; {}",
        cpu.lines()
            .find(|line| line.starts_with("model name"))
            .unwrap_or(""),
        memory.lines().next().unwrap_or("")
    )
}

/// How the sampler reads processes, as the report says it.
pub(crate) const SAMPLING: &str = "procfs stat and fd (Linux) or proc_pidinfo (macOS)";

/// Unix has no job to leave: this run measures.
pub(crate) fn outside_every_job() -> io::Result<Option<bool>> {
    Ok(None)
}

/// Unix starts no relay.
pub(crate) fn relayed() -> bool {
    false
}

/// The process a terminal was spawned with.
pub(crate) fn pid(terminal: &Terminal) -> i32 {
    terminal.pid()
}

/// Waits until a standalone client attached to `_title` reads its input raw.
pub(crate) fn input_ready(
    terminal: &mut Terminal,
    _title: &str,
    bound: Duration,
) -> io::Result<()> {
    terminal.wait_for_input_ready_within(bound)
}

/// The process whose own descriptors and memory are the client's: the
/// launcher replaces itself with it.
pub(crate) fn client(terminal: &Terminal) -> i32 {
    terminal.pid()
}

/// Nothing to hide: a command started without a terminal opens no window.
pub(crate) fn quiet(command: &mut Command) -> &mut Command {
    command
}

/// Presses Escape: the key, then a focus report that ends its
/// classification at once.
pub(crate) fn escape(terminal: &mut Terminal) -> io::Result<()> {
    terminal.send("[I")
}

/// The machine's load average over the last minute.
pub(crate) fn load() -> f64 {
    let mut averages = [0.0];
    // SAFETY: `averages` is writable for the one average asked for.
    unsafe { libc::getloadavg(averages.as_mut_ptr(), 1) };
    averages[0]
}

/// Nothing to prepare on Unix.
pub(crate) fn prepare() {}
