//! Content-free diagnostics; callers log lifecycle facts, never session data.

use std::{
    fmt,
    io::{self, Write},
    sync::{Arc, Mutex},
    time::Duration,
};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use tracing_subscriber::{
    EnvFilter,
    fmt::{
        MakeWriter,
        format::Writer,
        time::{FormatTime, UtcTime},
    },
};

pub const LOG_LIMIT: usize = 8 * 1024 * 1024;
const LIMIT_NOTICE: &[u8] = b"\nlog limit reached\n";

struct State<W> {
    sink: W,
    written: usize,
    capped: bool,
}

pub struct CappedWriter<W>(Arc<Mutex<State<W>>>);

impl<W> Clone for CappedWriter<W> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<W> CappedWriter<W> {
    pub fn new(sink: W) -> Self {
        Self(Arc::new(Mutex::new(State {
            sink,
            written: 0,
            capped: false,
        })))
    }

    /// Whether the log has reached its cap, after which nothing more is
    /// written to it.
    pub fn capped(&self) -> bool {
        self.0.lock().is_ok_and(|state| state.capped)
    }
}

impl<W: Write> State<W> {
    fn append(&mut self, bytes: &[u8]) -> io::Result<()> {
        let remaining = (LOG_LIMIT - LIMIT_NOTICE.len()).saturating_sub(self.written);
        let count = bytes.len().min(remaining);
        self.sink.write_all(&bytes[..count])?;
        self.written += count;
        if bytes.len() > remaining {
            self.sink.write_all(LIMIT_NOTICE)?;
            self.written += LIMIT_NOTICE.len();
            self.capped = true;
        }
        Ok(())
    }
}

impl<W: Write> Write for CappedWriter<W> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let mut state = self
            .0
            .lock()
            .map_err(|_| io::Error::other("log lock poisoned"))?;
        if !state.capped {
            state.append(bytes)?;
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0
            .lock()
            .map_err(|_| io::Error::other("log lock poisoned"))?
            .sink
            .flush()
    }
}

impl<'a, W: Write + 'a> MakeWriter<'a> for CappedWriter<W> {
    type Writer = Self;

    fn make_writer(&'a self) -> Self::Writer {
        self.clone()
    }
}

pub fn default_filter() -> &'static str {
    if cfg!(debug_assertions) {
        "trace"
    } else {
        "info"
    }
}

/// A `CLIMON2_LOG` filter, parsed once, so a dispatcher never meets invalid
/// grammar.
pub struct Filter(EnvFilter);

impl Filter {
    pub fn parse(text: &str) -> io::Result<Self> {
        EnvFilter::try_new(text)
            .map(Self)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "invalid CLIMON2_LOG filter"))
    }
}

/// [`dispatch`] with `filter`, or the build's default filter.
pub fn subscriber<W: Write + Send + 'static>(
    writer: CappedWriter<W>,
    filter: Option<&str>,
) -> io::Result<tracing::Dispatch> {
    Filter::parse(filter.unwrap_or(default_filter())).map(|filter| dispatch(writer, filter))
}

/// [`subscriber`], each record dated as `dated` says.
pub fn subscriber_dated<W: Write + Send + 'static>(
    writer: CappedWriter<W>,
    filter: Option<&str>,
    dated: Dated,
) -> io::Result<tracing::Dispatch> {
    Filter::parse(filter.unwrap_or(default_filter())).map(|filter| timed(writer, filter, dated))
}

/// Plain-text, UTC-timestamped records that pass `filter`, written to `writer`.
pub fn dispatch<W: Write + Send + 'static>(
    writer: CappedWriter<W>,
    filter: Filter,
) -> tracing::Dispatch {
    timed(writer, filter, UtcTime::rfc_3339())
}

fn timed<W: Write + Send + 'static>(
    writer: CappedWriter<W>,
    filter: Filter,
    timer: impl FormatTime + Send + Sync + 'static,
) -> tracing::Dispatch {
    let subscriber = tracing_subscriber::fmt()
        .with_env_filter(filter.0)
        .with_ansi(false)
        .with_timer(timer)
        .with_writer(writer)
        .finish();
    tracing::Dispatch::new(subscriber)
}

/// Dates each record in UTC, as RFC 3339, at the time its function gives
/// since the Unix epoch: a process's own wall clock, which a test build may
/// put where a test says.
#[derive(Clone, Copy)]
pub struct Dated(pub fn() -> Duration);

impl FormatTime for Dated {
    fn format_time(&self, writer: &mut Writer<'_>) -> fmt::Result {
        let at = OffsetDateTime::UNIX_EPOCH + (self.0)();
        let text = at.format(&Rfc3339).map_err(|_| fmt::Error)?;
        writer.write_str(&text)
    }
}
