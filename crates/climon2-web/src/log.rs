//! The log of the web monitor's run (spec #1300, Records; D1, D13): one
//! file for each run, under the `web` role, with the cap, the owner-only
//! permission and the seven days that every climon2 log has. A web monitor
//! whose log is full, cannot be written or could not be opened keeps
//! serving; [`Log::trouble`] says so once.
use climon2_core::diagnostics::{CappedWriter, subscriber};
use climon2_platform::logging::LogFile;
use std::{
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
};
use tracing::Dispatch;

/// Where the run's log is, whether it still takes records, and whether the
/// user has been told that it does not.
pub(crate) struct Log {
    trouble: Box<dyn Fn() -> Option<String>>,
    told: bool,
    /// Where it is. None when this run has no log.
    file: Option<PathBuf>,
}

/// Opens the log of this run in the climon2 home `home`, for the records
/// that pass `filter`, and gives what writes them. Without a log nothing is
/// recorded.
pub(crate) fn open(home: &Path, filter: Option<&str>) -> (Dispatch, Log) {
    LogFile::web(home)
        .and_then(|log| kept(log.writer(), log.path(), filter))
        .unwrap_or_else(|error| (Dispatch::none(), Log::missing(&error)))
}

/// A log kept in `file`, which is at `path`.
fn kept<W: Write + Send + 'static>(
    file: CappedWriter<W>,
    path: &Path,
    filter: Option<&str>,
) -> io::Result<(Dispatch, Log)> {
    let failure = Arc::new(OnceLock::new());
    let noted = Noted {
        file: file.clone(),
        failure: failure.clone(),
    };
    let dispatch = subscriber(CappedWriter::new(noted), filter)?;
    let trouble = move || {
        let unwritable = failure.get().map(|error: &io::Error| {
            format!("the log cannot be written ({error}), so records may be missing")
        });
        let full = "the log is full, and nothing more is written to it";
        unwritable.or_else(|| file.capped().then(|| full.to_owned()))
    };
    Ok((dispatch, Log::watched(trouble, Some(path.to_owned()))))
}

impl Log {
    fn watched(trouble: impl Fn() -> Option<String> + 'static, file: Option<PathBuf>) -> Self {
        Self {
            trouble: Box::new(trouble),
            told: false,
            file,
        }
    }

    /// No log, for `error`.
    fn missing(error: &io::Error) -> Self {
        let trouble = format!("this run has no log ({error})");
        Self::watched(move || Some(trouble.clone()), None)
    }

    /// Where the log is, as the web monitor's last line says it. One that
    /// is full or cannot be written is named too: it holds what came before.
    pub(crate) fn named(&self) -> String {
        match &self.file {
            Some(file) => format!("the log is {}", file.display()),
            None => "this run has no log".to_owned(),
        }
    }

    /// What is wrong with the log, the first time that something is. A log
    /// that fails in one way and then in another is told of once.
    pub(crate) fn trouble(&mut self) -> Option<String> {
        if self.told {
            return None;
        }
        let trouble = (self.trouble)()?;
        self.told = true;
        Some(trouble)
    }
}

/// The log's file, keeping the first failure to write it. A failure goes no
/// further: the subscriber would print each one on stderr.
struct Noted<W> {
    file: W,
    failure: Arc<OnceLock<io::Error>>,
}

impl<W: Write> Write for Noted<W> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if let Err(error) = self.file.write_all(bytes) {
            // Only the first is kept.
            let _ = self.failure.set(error);
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use climon2_core::diagnostics::LOG_LIMIT;
    use std::{
        fs,
        sync::{Mutex, PoisonError},
    };

    /// A log held in memory, which takes `room` more writes and then fails.
    #[derive(Clone)]
    pub(crate) struct Held {
        text: Arc<Mutex<Vec<u8>>>,
        room: Arc<Mutex<usize>>,
    }

    impl Held {
        pub(crate) fn with_room(room: usize) -> Self {
            Self {
                text: Arc::default(),
                room: Arc::new(Mutex::new(room)),
            }
        }

        pub(crate) fn text(&self) -> String {
            let text = self.text.lock().unwrap_or_else(PoisonError::into_inner);
            String::from_utf8(text.clone()).expect("the log is text")
        }
    }

    impl Write for Held {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            let mut room = self.room.lock().unwrap_or_else(PoisonError::into_inner);
            *room = room
                .checked_sub(1)
                .ok_or_else(|| io::Error::other(format!("no room for {} bytes", bytes.len())))?;
            let mut text = self.text.lock().unwrap_or_else(PoisonError::into_inner);
            text.extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Err(io::Error::other("not flushed"))
        }
    }

    /// Where a log in memory says that it is.
    pub(crate) const FILE: &str = "/home/me/web.log";

    /// Keeps tracing from deciding a callsite's interest by one thread's
    /// dispatcher alone: with two registered, every one is asked.
    fn apart() {
        static SECOND: OnceLock<Dispatch> = OnceLock::new();
        SECOND.get_or_init(|| Dispatch::new(tracing::subscriber::NoSubscriber::default()));
        tracing::callsite::rebuild_interest_cache();
    }

    /// Runs `work` with a log in `held`, at the most detailed level.
    pub(crate) fn logged<T>(held: &Held, work: impl FnOnce(Log) -> T) -> T {
        logged_at("trace", held, work)
    }

    /// Runs `work` with a log in `held` that takes the records passing
    /// `filter`.
    pub(crate) fn logged_at<T>(filter: &str, held: &Held, work: impl FnOnce(Log) -> T) -> T {
        let writer = CappedWriter::new(held.clone());
        let (dispatch, log) = kept(writer, Path::new(FILE), Some(filter)).unwrap();
        tracing::dispatcher::with_default(&dispatch, || {
            apart();
            work(log)
        })
    }

    /// D13: a log that takes its records is no trouble; one that cannot be
    /// written is told of once, by its first failure, however many records
    /// are lost.
    #[test]
    fn an_unwritable_log_is_told_of_once_by_its_first_failure() {
        let held = Held::with_room(1);
        logged(&held, |mut log| {
            tracing::info!("kept");
            assert_eq!(log.trouble(), None);
            tracing::info!("lost");
            tracing::info!("lost as well, and longer");
            let told = log.trouble().unwrap();
            assert!(
                told.starts_with("the log cannot be written (no room for ")
                    && told.ends_with(" bytes), so records may be missing"),
                "{told}"
            );
            tracing::info!("lost");
            assert_eq!(log.trouble(), None);
        });
        assert_eq!(held.text().lines().count(), 1, "{}", held.text());
    }

    /// The failure that is told is the first one's, and the writer hides
    /// each from the subscriber.
    #[test]
    fn a_failed_write_is_kept_and_goes_no_further() {
        let failure = Arc::new(OnceLock::new());
        let mut noted = Noted {
            file: Held::with_room(0),
            failure: failure.clone(),
        };
        assert_eq!(noted.write(b"one").unwrap(), 3);
        assert_eq!(noted.write(b"three").unwrap(), 5);
        let kept = failure.get().unwrap().to_string();
        assert_eq!(kept, "no room for 3 bytes");
        assert!(noted.flush().is_err());
    }

    /// D13: a log at its cap is told of once, when a record is first
    /// dropped, and what follows is dropped in silence.
    #[test]
    fn a_full_log_is_told_of_once() {
        let held = Held::with_room(usize::MAX);
        logged(&held, |mut log| {
            tracing::info!("kept");
            assert_eq!(log.trouble(), None);
            let long = "a".repeat(LOG_LIMIT);
            tracing::info!("{long}");
            let told = "the log is full, and nothing more is written to it";
            assert_eq!(log.trouble().as_deref(), Some(told));
            tracing::info!("dropped");
            assert_eq!(log.trouble(), None);
        });
        let text = held.text();
        assert!(text.len() <= LOG_LIMIT);
        assert!(text.ends_with("\nlog limit reached\n"));
        assert_eq!(text.matches("log limit reached").count(), 1);
    }

    /// D1: the log is one file of the home's general logs, under the `web`
    /// role.
    #[test]
    fn a_run_logs_to_one_file_under_the_web_role() {
        let home = tempfile::tempdir().unwrap();
        let (dispatch, mut log) = open(home.path(), None);
        tracing::dispatcher::with_default(&dispatch, || {
            apart();
            tracing::info!("a record");
        });
        assert_eq!(log.trouble(), None);
        let files: Vec<_> = fs::read_dir(home.path().join("logs/general"))
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect();
        let [file] = files.as_slice() else {
            panic!("{files:?}");
        };
        let name = file.file_name().unwrap().to_str().unwrap();
        assert!(name.starts_with("web-"), "{name}");
        assert_eq!(log.named(), format!("the log is {}", file.display()));
        let text = fs::read_to_string(file).unwrap();
        assert!(
            text.contains(" role=web ") && text.contains("a record"),
            "{text}"
        );
    }

    /// D13: a log that cannot be opened, or whose filter is wrong, is told
    /// of once, and records go nowhere.
    #[test]
    fn a_log_that_was_not_opened_is_told_of_once() {
        let home = tempfile::tempdir().unwrap();
        let (_, mut log) = open(home.path(), Some("web=loud=no"));
        let told = "this run has no log (invalid CLIMON2_LOG filter)";
        assert_eq!(log.trouble().as_deref(), Some(told));
        assert_eq!(log.trouble(), None);
        assert_eq!(log.named(), "this run has no log");

        let home = tempfile::tempdir().unwrap();
        fs::write(home.path().join("logs"), "not a folder").unwrap();
        let (dispatch, mut log) = open(home.path(), None);
        tracing::dispatcher::with_default(&dispatch, || tracing::info!("nowhere"));
        let told = log.trouble().unwrap();
        assert!(told.starts_with("this run has no log ("), "{told}");
        assert_eq!(log.trouble(), None);
        assert_eq!(log.named(), "this run has no log");
    }
}
