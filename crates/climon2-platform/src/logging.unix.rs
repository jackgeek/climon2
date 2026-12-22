//! Capturing the daemon's stderr into its log, which needs Unix descriptors.
use climon2_core::diagnostics::CappedWriter;
use std::{
    fs::File,
    io::{self, Write},
    os::fd::{AsRawFd, FromRawFd, OwnedFd},
};

pub(super) fn capture_stderr(mut sink: CappedWriter<File>) -> io::Result<StderrCapture> {
    let (reader, writer) = crate::daemon::pipe()?;
    let saved = saved_stderr()?;
    replace_stderr(writer.as_raw_fd())?;
    drop(writer);
    let reader = std::thread::spawn(move || {
        let mut reader = reader;
        io::copy(&mut reader, &mut sink)?;
        sink.flush()
    });
    Ok(StderrCapture {
        saved,
        reader: Some(reader),
    })
}

pub(super) struct StderrCapture {
    saved: OwnedFd,
    reader: Option<std::thread::JoinHandle<io::Result<()>>>,
}

/// A duplicate of stderr, numbered above the standard streams, that is owned
/// here and never inherited across exec.
fn saved_stderr() -> io::Result<OwnedFd> {
    let fd = crate::syscall::checked(unsafe {
        libc::fcntl(libc::STDERR_FILENO, libc::F_DUPFD_CLOEXEC, 3)
    })?;
    Ok(unsafe { OwnedFd::from_raw_fd(fd) })
}

fn replace_stderr(fd: libc::c_int) -> io::Result<()> {
    crate::syscall::checked(unsafe { libc::dup2(fd, libc::STDERR_FILENO) }).map(drop)
}

impl Drop for StderrCapture {
    fn drop(&mut self) {
        if let Some(message) = self.restore() {
            eprintln!("climon2: error: {message}");
        }
    }
}

impl StderrCapture {
    fn restore(&mut self) -> Option<String> {
        if let Err(error) = replace_stderr(self.saved.as_raw_fd()) {
            return Some(format!("cannot restore daemon stderr: {error}"));
        }
        reader_failure(self.reader.take().expect("stderr reader").join())
    }
}

fn reader_failure(joined: std::thread::Result<io::Result<()>>) -> Option<String> {
    match joined {
        Ok(written) => write_failure(written),
        Err(_) => Some("daemon log reader panicked".to_owned()),
    }
}

fn write_failure(written: io::Result<()>) -> Option<String> {
    if let Err(error) = written {
        return Some(format!("daemon log write failed: {error}"));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logging::writer::{Writer, may_run};

    /// A copy that ends well has nothing to report.
    #[test]
    fn a_reader_that_copied_everything_reports_nothing() {
        assert_eq!(reader_failure(Ok(Ok(()))), None);
    }

    /// A copy that could not write says why.
    #[test]
    fn a_reader_that_could_not_write_reports_the_write_failure() {
        let failed = Err(io::Error::other("disk full"));
        assert_eq!(
            reader_failure(Ok(failed)).as_deref(),
            Some("daemon log write failed: disk full")
        );
    }

    /// A reader thread that panicked says so. Its join's error is built,
    /// not caused: a real panic on any thread hands back the raw terminal
    /// of a prompt test running beside this one, which then waits forever
    /// for bytes a cooked terminal never gives (#1818).
    #[test]
    fn a_reader_that_panicked_reports_it() {
        let joined: std::thread::Result<io::Result<()>> = Err(Box::new("reader"));
        assert_eq!(
            reader_failure(joined).as_deref(),
            Some("daemon log reader panicked")
        );
    }

    /// What cannot be looked up is no evidence that a process ended. No
    /// process has the pid 0 on Unix, and asking about it is an error; on
    /// Windows it is no error, so this holds on Unix alone.
    #[test]
    fn a_process_that_cannot_be_looked_up_may_run() {
        let folder = tempfile::tempdir().unwrap();
        let log = folder.path().join("one.log");
        std::fs::write(&log, format!("pid=0{}\n", Writer::this())).unwrap();
        assert!(may_run(&log));
    }
}
