//! Which process writes a log, as the log's header names it, and whether
//! that process still runs (#482): pruning deletes no log of one that does.
//! A pid alone does not say, because pids are reused, so the header also
//! says when its process started. That stays the same when the process
//! becomes another program by exec, so the logs it wrote before are still
//! its own.
use crate::{origin, private, process};
use std::{
    fmt,
    io::{self, BufRead, BufReader, Read},
    path::Path,
};

/// More than any header's length: a log is read no further for one.
const HEADER_MOST: u64 = 1024;

/// When a process started, which tells it from every other that has its pid.
#[derive(PartialEq, Eq)]
struct Start {
    /// Clock ticks since the machine started on Linux; elsewhere
    /// microseconds since the Unix epoch.
    started: u64,
    /// The boot ID of the machine's run the ticks count in; Linux only.
    boot: Option<String>,
}

impl Start {
    /// When the process `pid` started; none when no such process runs.
    fn of(pid: u32) -> io::Result<Option<Self>> {
        if let Some(linux) = process::linux_identity(pid)? {
            return Ok(Some(Self {
                started: linux.start_ticks,
                boot: Some(linux.boot_id),
            }));
        }
        let started = process::start_time(pid)?;
        Ok(started.map(|started| Self {
            started,
            boot: None,
        }))
    }
}

pub(super) struct Writer {
    pid: u32,
    /// None when it could not be read.
    start: Option<Start>,
    /// The PID namespace `pid` counts in; Linux only.
    pid_namespace: Option<u64>,
}

impl Writer {
    /// This process. What cannot be read about it is left out, so that its
    /// log opens all the same.
    pub(super) fn this() -> Self {
        let pid = std::process::id();
        Self {
            pid,
            start: Start::of(pid).ok().flatten(),
            pid_namespace: origin::pid_namespace().ok().flatten(),
        }
    }

    /// The process a log's `header` names, if it names one.
    fn named(header: &str) -> Option<Self> {
        let boot = field(header, "boot").map(str::to_owned);
        Some(Self {
            pid: number(header, "pid")?,
            start: number(header, "started").map(|started| Start { started, boot }),
            pid_namespace: number(header, "pid_namespace"),
        })
    }

    /// Whether this process still runs. One of another PID namespace cannot
    /// be looked up from here: it may, unless the machine has restarted.
    fn runs(&self) -> io::Result<bool> {
        if self.pid_namespace != origin::pid_namespace()? {
            return Ok(self.boot() == Self::this().boot());
        }
        Ok(Start::of(self.pid)?.is_some_and(|found| self.started(&found)))
    }

    fn boot(&self) -> Option<&str> {
        self.start.as_ref()?.boot.as_deref()
    }

    /// Whether the process that has this pid now, which started as `found`
    /// says, is this one: taken to be when this one's start is not known.
    fn started(&self, found: &Start) -> bool {
        self.start.as_ref().is_none_or(|start| start == found)
    }
}

/// The fields that tell the process from another with its pid, each after a
/// space: the header's pid comes before them.
impl fmt::Display for Writer {
    fn fmt(&self, text: &mut fmt::Formatter<'_>) -> fmt::Result {
        let started = self.start.as_ref().map(|start| start.started.to_string());
        let namespace = self.pid_namespace.map(|namespace| namespace.to_string());
        [
            ("started", started.as_deref()),
            ("boot", self.boot()),
            ("pid_namespace", namespace.as_deref()),
        ]
        .into_iter()
        .filter_map(|(name, value)| value.map(|value| (name, value)))
        .try_for_each(|(name, value)| write!(text, " {name}={value}"))
    }
}

/// The value of `<name>=<value>` in `header`.
fn field<'a>(header: &'a str, name: &str) -> Option<&'a str> {
    header
        .split_whitespace()
        .find_map(|word| word.strip_prefix(name)?.strip_prefix('='))
}

fn number<T: std::str::FromStr>(header: &str, name: &str) -> Option<T> {
    field(header, name)?.parse().ok()
}

/// Whether the process that writes the log at `path` may still run. A log
/// that names no process has none to wait for; one that cannot be read, or
/// whose process cannot be looked up, may.
pub(super) fn may_run(path: &Path) -> bool {
    header(path)
        .and_then(|header| Writer::named(&header).map_or(Ok(false), |writer| writer.runs()))
        .unwrap_or(true)
}

/// The first line of the log at `path`.
fn header(path: &Path) -> io::Result<String> {
    let mut line = Vec::new();
    let log = private::open_plain_file(path)?.take(HEADER_MOST);
    BufReader::new(log).read_until(b'\n', &mut line)?;
    Ok(String::from_utf8_lossy(&line).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What cannot be read is no evidence that a process ended.
    #[test]
    fn a_log_that_cannot_be_read_may_have_a_running_writer() {
        let folder = tempfile::tempdir().unwrap();
        assert!(may_run(&folder.path().join("missing.log")));
    }

    /// Neither is a process that cannot be looked up. Unix only: no process
    /// has the pid 0 on Windows, and asking about it there is no error.
    #[cfg(unix)]
    #[test]
    fn a_process_that_cannot_be_looked_up_may_run() {
        let folder = tempfile::tempdir().unwrap();
        let log = folder.path().join("one.log");
        std::fs::write(&log, format!("pid=0{}\n", Writer::this())).unwrap();
        assert!(may_run(&log));
    }

    /// Only the first line names the writer, and only its start is read.
    #[test]
    fn a_writer_is_named_by_the_start_of_the_first_line_alone() {
        let folder = tempfile::tempdir().unwrap();
        let log = folder.path().join("one.log");
        let own = format!("pid={}{}\n", std::process::id(), Writer::this());
        std::fs::write(&log, format!("no header\n{own}")).unwrap();
        assert!(!may_run(&log));
        std::fs::write(&log, format!("{} {own}", "x".repeat(1024))).unwrap();
        assert!(!may_run(&log));
    }
}
