//! Logs (#25): each process's general log, each session's role logs, the
//! client library's instance logs, their pruning, and the capture of the
//! daemon's standard error into its log.
//!
//! What a log is called, where it goes, what its header says and when it is
//! pruned is the same on every platform. Which process writes a log, and
//! whether it still runs, is in `logging.writer.rs`.
//!
//! [`LogFile::capture_stderr`] works the same way on each platform: the
//! process's standard error becomes the write end of a pipe, and a thread
//! copies what the pipe reads into the log. Ending the capture puts back the
//! standard error the process had, closes the pipe and waits for the thread
//! to copy the rest. On Unix (`logging.unix.rs`) descriptor 2 is the pipe
//! while captured, so a child started meanwhile inherits it, and a failure
//! to end the capture is written to the restored standard error. On Windows
//! (`logging.windows.rs`) the process's standard error handle is the pipe,
//! which Rust looks up on every write; the daemon starts there with no
//! standard handles, so a failure to end the capture has nowhere to be told
//! and is dropped.
use climon2_core::{
    SessionId, Timestamp,
    diagnostics::{CappedWriter, subscriber},
};
use std::{
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};
use time::{OffsetDateTime, macros::format_description};

use writer::Writer;

#[path = "logging.writer.rs"]
mod writer;

const RETENTION: Duration = Duration::from_secs(7 * 24 * 60 * 60);
/// The most general logs one process opens in one role within one second:
/// once per program it becomes by exec.
const APART: u32 = 100;

#[derive(Clone, Copy)]
pub enum Role {
    Cli,
    Daemon,
    Client,
    Monitor,
    Relay,
    Web,
}

impl Role {
    /// Each role's name, in declaration order.
    const NAMES: [&'static str; 6] = ["cli", "daemon", "client", "monitor", "relay", "web"];

    fn name(self) -> &'static str {
        Self::NAMES[self as usize]
    }

    /// The log of one process in this role: its role, UTC second and pid, so
    /// it never collides with another process's log in the same directory.
    fn process_log_name(self, at: SystemTime, pid: u32) -> io::Result<String> {
        process_log_name(self.name(), at, pid)
    }
}

/// The time a log is named or dated by, from the clock seam.
pub fn now() -> SystemTime {
    SystemTime::UNIX_EPOCH + crate::clock::wall()
}

fn process_log_name(name: &str, at: SystemTime, pid: u32) -> io::Result<String> {
    Ok(format!("{name}-{}-{pid}.log", file_stamp(at)?))
}

pub struct LogFile {
    path: PathBuf,
    writer: CappedWriter<File>,
}

pub fn timestamp() -> io::Result<Timestamp> {
    let text = OffsetDateTime::now_utc()
        .format(format_description!(
            "[year]-[month]-[day]T[hour]:[minute]:[second].[subsecond digits:3]Z"
        ))
        .map_err(io::Error::other)?;
    text.parse().map_err(io::Error::other)
}

/// Whether `opened` failed because its name is another log's.
fn taken(opened: &io::Result<LogFile>) -> bool {
    opened
        .as_ref()
        .is_err_and(|error| error.kind() == io::ErrorKind::AlreadyExists)
}

/// `name`, a log's file name, with `-<number>` before its `.log`.
fn numbered(name: &str, number: u32) -> String {
    let stem = name.strip_suffix(".log").unwrap_or(name);
    format!("{stem}-{number}.log")
}

fn file_stamp(at: SystemTime) -> io::Result<String> {
    OffsetDateTime::from(at)
        .format(format_description!(
            "[year][month][day]T[hour][minute][second]Z"
        ))
        .map_err(io::Error::other)
}

/// Every client invocation gets its own log; a name collision is an ordinary failure.
pub fn client_log_name(at: SystemTime, pid: u32) -> io::Result<String> {
    Role::Client.process_log_name(at, pid)
}

/// The client library's own log for one client invocation, beside the
/// client's in the session-log directory: named like it, by its UTC second
/// and pid, under `library`.
pub fn library_log_name(at: SystemTime, pid: u32) -> io::Result<String> {
    process_log_name("library", at, pid)
}

fn session_log_name(role: Role) -> io::Result<String> {
    match role {
        Role::Client | Role::Monitor | Role::Relay | Role::Web => {
            role.process_log_name(now(), std::process::id())
        }
        Role::Cli | Role::Daemon => Ok(format!("{}.log", role.name())),
    }
}

/// The CLI's general log is named by its UTC second and pid alone. Any other
/// role's is a process log: the monitor and the relay run under the pid of
/// the CLI that exec'd them, possibly within the same second, so their logs
/// are named apart.
fn general_log_name(role: Role, at: SystemTime, pid: u32) -> io::Result<String> {
    match role {
        Role::Cli => Ok(format!("{}-{pid}.log", file_stamp(at)?)),
        Role::Daemon | Role::Client | Role::Monitor | Role::Relay | Role::Web => {
            role.process_log_name(at, pid)
        }
    }
}

/// Where the monitor's library instance for session `id` in connection
/// `generation` logs: a new `library-<stamp>-<pid>-<generation>.log` in that
/// session's private log directory, which this creates, named apart from the
/// monitor's own general log and from the session's other generations, even
/// within one second (#116's retries). The library creates the file itself.
pub fn library_log(home: &Path, id: &SessionId, generation: u64) -> io::Result<PathBuf> {
    instance_log(home, id, &generation.to_string())
}

/// Where a relay's library instance for session `id` logs, for the linked
/// monitor whose monitor instance ID starts `monitor`, in that monitor's
/// connection `generation`: a new
/// `library-<stamp>-<pid>-<monitor>-<generation>.log`, as [`library_log`]
/// makes one. Two monitors of one hub home count their generations apart,
/// so they may open one session in the same second with the same
/// generation: the monitor in the name keeps their logs apart (#746).
pub fn relayed_library_log(
    home: &Path,
    id: &SessionId,
    monitor: &str,
    generation: u64,
) -> io::Result<PathBuf> {
    instance_log(home, id, &format!("{monitor}-{generation}"))
}

/// A library instance's log for session `id` in `home`, its name ending in
/// `instance`, in that session's private log directory, which this creates.
fn instance_log(home: &Path, id: &SessionId, instance: &str) -> io::Result<PathBuf> {
    let logs = home.join("logs");
    crate::private::private_directory(&logs)?;
    let directory = logs.join(id.as_str());
    crate::private::private_directory(&directory)?;
    let name = instance_log_name(now(), std::process::id(), instance)?;
    Ok(free(&directory, &name))
}

/// The path in `directory` of a new log called `name`, or the next of `-2`,
/// `-3` and so on before its `.log` that no file has. The web monitor keeps
/// its pid when it restarts for an upgrade, and counts its connection
/// generations anew, so within one second its earlier log may have the name
/// (#1417). The library refuses a log that is there already.
fn free(directory: &Path, name: &str) -> PathBuf {
    let mut path = directory.join(name);
    for number in 2..=APART {
        if !path.exists() {
            break;
        }
        path = directory.join(numbered(name, number));
    }
    path
}

/// The name of the log of the library instance `instance` that the process
/// `pid` creates at `at`.
fn instance_log_name(at: SystemTime, pid: u32, instance: &str) -> io::Result<String> {
    Ok(format!("library-{}-{pid}-{instance}.log", file_stamp(at)?))
}

impl LogFile {
    fn open(directory: &Path, name: &str, role: Role) -> io::Result<Self> {
        crate::private::private_directory(directory)?;
        let path = directory.join(name);
        let file = crate::private::create_new_file(&path)?;
        let mut writer = CappedWriter::new(file);
        writeln!(
            writer,
            "{} INFO climon2: role={} pid={} version={}{}",
            timestamp()?,
            role.name(),
            std::process::id(),
            env!("CARGO_PKG_VERSION"),
            Writer::this()
        )?;
        Ok(Self { path, writer })
    }

    pub fn general(home: &Path) -> io::Result<Self> {
        Self::general_as(home, Role::Cli)
    }

    /// The monitor's general log, named apart from the CLI's.
    pub fn monitor(home: &Path) -> io::Result<Self> {
        Self::general_as(home, Role::Monitor)
    }

    /// The relay's general log, named apart from the CLI's.
    pub fn relay(home: &Path) -> io::Result<Self> {
        Self::general_as(home, Role::Relay)
    }

    /// The web monitor's general log, one for each run (spec #1300, D1),
    /// named apart from the CLI's.
    pub fn web(home: &Path) -> io::Result<Self> {
        Self::general_as(home, Role::Web)
    }

    fn general_as(home: &Path, role: Role) -> io::Result<Self> {
        Self::general_named(home, role, now(), std::process::id())
    }

    /// The general log of process `pid` in `role`, opened at `at`. A
    /// process keeps its pid when it becomes another program by exec, as
    /// the relay does when it restarts for an upgrade (#509), so within one
    /// second the same name may be taken: the next of `-2`, `-3` and so on
    /// before `.log` that is free is used instead, and no log is reopened.
    fn general_named(home: &Path, role: Role, at: SystemTime, pid: u32) -> io::Result<Self> {
        crate::private::private_directory(&home.join("logs"))?;
        let name = general_log_name(role, at, pid)?;
        let directory = home.join("logs/general");
        let mut opened = Self::open(&directory, &name, role);
        for number in 2..=APART {
            if !taken(&opened) {
                break;
            }
            opened = Self::open(&directory, &numbered(&name, number), role);
        }
        opened
    }

    pub fn session(
        home: &Path,
        id: &SessionId,
        role: Role,
        cli_pid: Option<u32>,
        previous: Option<&Path>,
    ) -> io::Result<Self> {
        crate::private::private_directory(&home.join("logs"))?;
        let mut log = Self::session_file(&home.join("logs").join(id.as_str()), role)?;
        writeln!(log.writer, "session_id={id}")?;
        log.links(cli_pid, previous)?;
        Ok(log)
    }

    fn session_file(directory: &Path, role: Role) -> io::Result<Self> {
        Self::open(directory, &session_log_name(role)?, role)
    }

    fn links(&mut self, cli_pid: Option<u32>, previous: Option<&Path>) -> io::Result<()> {
        if let Some(pid) = cli_pid {
            writeln!(self.writer, "cli_pid={pid}")?;
        }
        if let Some(path) = previous {
            writeln!(self.writer, "general_log={:?}", path.as_os_str())?;
        }
        Ok(())
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn writer(&self) -> CappedWriter<File> {
        self.writer.clone()
    }

    pub fn dispatch(&self, filter: Option<&str>) -> io::Result<tracing::Dispatch> {
        subscriber(self.writer(), filter)
    }

    /// Sends this process's standard error, panic messages included, to
    /// this log until the capture is dropped: through a pipe whose reader
    /// thread copies into the log, as the module's documentation says.
    pub fn capture_stderr(&self) -> io::Result<StderrCapture> {
        os::capture_stderr(self.writer()).map(|held| StderrCapture { _held: held })
    }
}

/// While it lives, standard error goes to the log; dropping it restores the
/// standard error the process had and waits until everything written is
/// copied.
pub struct StderrCapture {
    /// Ends the capture when dropped.
    _held: os::StderrCapture,
}

fn old(path: &Path, now: SystemTime) -> io::Result<bool> {
    let modified = fs::symlink_metadata(path)?.modified()?;
    Ok(now
        .duration_since(modified)
        .is_ok_and(|age| age > RETENTION))
}

fn old_session(directory: &Path, now: SystemTime) -> io::Result<bool> {
    let entries = directory_entries(directory)?;
    if entries.is_empty() {
        return old(directory, now);
    }
    all_spent(&entries, now)
}

fn all_spent(entries: &[fs::DirEntry], now: SystemTime) -> io::Result<bool> {
    for entry in entries {
        if !spent(entry, now)? {
            return Ok(false);
        }
    }
    Ok(true)
}

fn directory_entries(directory: &Path) -> io::Result<Vec<fs::DirEntry>> {
    fs::read_dir(directory)?.collect()
}

/// Whether `entry` is an old log that no running process writes. Only an old
/// one is opened to find out.
fn spent(entry: &fs::DirEntry, now: SystemTime) -> io::Result<bool> {
    let path = entry.path();
    Ok(entry.file_type()?.is_file() && old(&path, now)? && !writer::may_run(&path))
}

fn prune_general(directory: &Path, now: SystemTime) -> io::Result<()> {
    for entry in directory_entries(directory)? {
        prune_general_file(&entry, now)?;
    }
    Ok(())
}

fn prune_general_file(entry: &fs::DirEntry, now: SystemTime) -> io::Result<()> {
    if spent(entry, now)? {
        fs::remove_file(entry.path())?;
    }
    Ok(())
}

fn prune_session(home: &Path, path: &Path, id: &SessionId, now: SystemTime) -> io::Result<()> {
    let metadata = home.join("sessions").join(format!("{id}.pty"));
    if metadata_present(&metadata)? {
        return Ok(());
    }
    if !old_session(path, now)? {
        return Ok(());
    }
    remove_session_logs(path)
}

fn metadata_present(path: &Path) -> io::Result<bool> {
    Ok(existing_metadata(path)?.is_some())
}

fn existing_metadata(path: &Path) -> io::Result<Option<fs::Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => Ok(Some(metadata)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn remove_session_logs(path: &Path) -> io::Result<()> {
    for entry in directory_entries(path)? {
        fs::remove_file(entry.path())?;
    }
    fs::remove_dir(path)
}

fn prune_directory(home: &Path, path: &Path, now: SystemTime) -> io::Result<()> {
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
        return Ok(());
    };
    if name == "general" {
        return prune_general(path, now);
    }
    if let Ok(id) = name.parse::<SessionId>() {
        prune_session(home, path, &id, now)?;
    }
    Ok(())
}

fn log_root(home: &Path) -> io::Result<Option<PathBuf>> {
    let root = home.join("logs");
    let Some(metadata) = existing_metadata(&root)? else {
        return Ok(None);
    };
    if !metadata.file_type().is_dir() {
        return Err(io::Error::other("logs is not a real directory"));
    }
    Ok(Some(root))
}

fn prune_entry(home: &Path, entry: &fs::DirEntry, now: SystemTime) -> io::Result<()> {
    if entry.file_type()?.is_dir() {
        prune_directory(home, &entry.path(), now)?;
    }
    Ok(())
}

fn prune_logs(home: &Path, now: SystemTime) -> io::Result<()> {
    let Some(root) = log_root(home)? else {
        return Ok(());
    };
    prune_root(home, &root, now)
}

fn prune_root(home: &Path, root: &Path, now: SystemTime) -> io::Result<()> {
    for entry in directory_entries(root)? {
        prune_entry(home, &entry, now)?;
    }
    Ok(())
}

/// Deletes the logs in `home` last written more than seven days before `now`:
/// each general log whose process has ended, and each folder of a session
/// that has no metadata and none of whose logs a running process writes. The
/// climon2 home is this host's: a process of another cannot be looked up
/// here. A failure is logged and ends the pruning, never the command.
pub fn prune(home: &Path, now: SystemTime) {
    if let Err(error) = prune_logs(home, now) {
        tracing::warn!(errno = error.raw_os_error(), "log pruning failed");
    }
}

#[cfg(unix)]
#[path = "logging.unix.rs"]
mod unix;
#[cfg(unix)]
use unix as os;
#[cfg(windows)]
#[path = "logging.windows.rs"]
mod windows;
#[cfg(windows)]
use windows as os;

#[cfg(test)]
mod tests {
    use super::*;

    /// #509: a process that becomes another climon2 program by exec keeps
    /// its pid, as the relay's upgrade restart does through the launcher
    /// and the CLI. Within one second each general log the same pid opens
    /// in a role is named apart, never reopened, and keeps its own header.
    #[test]
    fn a_pid_that_opens_its_general_log_again_within_a_second_gets_a_new_one() {
        let home = tempfile::tempdir().unwrap();
        let at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        for (role, prefix) in [(Role::Cli, ""), (Role::Relay, "relay-")] {
            let opened: Vec<_> = (0..3)
                .map(|_| LogFile::general_named(home.path(), role, at, 41).unwrap())
                .collect();
            let names: Vec<_> = opened
                .iter()
                .map(|log| log.path().file_name().unwrap().to_str().unwrap().to_owned())
                .collect();
            let stamp = format!("{prefix}20270115T080000Z-41");
            assert_eq!(
                names,
                [
                    format!("{stamp}.log"),
                    format!("{stamp}-2.log"),
                    format!("{stamp}-3.log")
                ]
            );
            for log in &opened {
                let header = fs::read_to_string(log.path()).unwrap();
                assert_eq!(header.lines().count(), 1, "{header}");
                assert!(
                    header.contains(&format!("role={} pid=", role.name())),
                    "{header}"
                );
            }
        }
    }

    /// A library log whose name an earlier one of this process has, from
    /// before it became another program by exec, is numbered, and never the
    /// earlier one (#1417).
    #[test]
    fn a_library_log_is_named_apart_from_every_log_that_is_there() {
        let home = tempfile::tempdir().unwrap();
        for expected in ["library-7.log", "library-7-2.log", "library-7-3.log"] {
            let path = free(home.path(), "library-7.log");
            assert_eq!(path, home.path().join(expected));
            File::create_new(path).unwrap();
        }
        assert_eq!(
            free(home.path(), "library-8.log"),
            home.path().join("library-8.log")
        );
    }

    /// A monitor's library log is named by its second, its pid and its
    /// connection generation; a relay's by the linked monitor too, so two
    /// monitors of one hub home that open one session in the same second
    /// with the same generation get logs of their own (#746). Each is in
    /// the session's log directory, which is created.
    #[test]
    fn a_library_log_is_named_for_its_instance_and_a_relays_for_its_monitor_too() {
        let at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        assert_eq!(
            instance_log_name(at, 41, "aabbccdd-7").unwrap(),
            "library-20270115T080000Z-41-aabbccdd-7.log"
        );
        let home = tempfile::tempdir().unwrap();
        let id: SessionId = "00000000-0000-4000-8000-000000000001".parse().unwrap();
        let directory = home.path().join("logs").join(id.as_str());
        let pid = std::process::id();
        let own = library_log(home.path(), &id, 7).unwrap();
        assert!(directory.is_dir());
        let name = |log: &Path| log.file_name().unwrap().to_str().unwrap().to_owned();
        assert_eq!(own.parent(), Some(&*directory));
        assert!(name(&own).starts_with("library-2"), "{own:?}");
        assert!(name(&own).ends_with(&format!("Z-{pid}-7.log")), "{own:?}");
        let relayed = |monitor| relayed_library_log(home.path(), &id, monitor, 7).unwrap();
        let (one, other) = (relayed("aabbccdd"), relayed("11223344"));
        assert_eq!(one.parent(), Some(&*directory));
        assert!(name(&one).starts_with("library-2"), "{one:?}");
        assert!(
            name(&one).ends_with(&format!("Z-{pid}-aabbccdd-7.log")),
            "{one:?}"
        );
        assert!(
            name(&other).ends_with(&format!("Z-{pid}-11223344-7.log")),
            "{other:?}"
        );
    }

    /// One second's names run out after the hundredth: then the open
    /// fails as taken, and no log is reopened.
    #[test]
    fn a_hundred_general_logs_in_one_second_are_the_most_one_pid_opens() {
        let home = tempfile::tempdir().unwrap();
        let at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        for _ in 0..100 {
            LogFile::general_named(home.path(), Role::Relay, at, 41).unwrap();
        }
        let last = home
            .path()
            .join("logs/general/relay-20270115T080000Z-41-100.log");
        let before = fs::read(&last).unwrap();
        let error = LogFile::general_named(home.path(), Role::Relay, at, 41)
            .err()
            .expect("no name is left");
        assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read(&last).unwrap(), before);
    }
}
