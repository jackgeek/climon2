use climon2_core::{
    SessionId, hello::SessionState, layout::HomeLayout, metadata::SessionMetadata,
    selector::Selector, wire::Annotations,
};
use climon2_discovery::{Cleanup, MetadataLimits, Options, Outcome, StaleMetadata, Uncertainty};
use climon2_platform::presentation;
use std::{io, io::Write, path::Path};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

pub use climon2_discovery::{Clock, LiveSession};

/// A session `c2 list` shows.
pub enum Listed {
    Live(LiveSession),
    /// The probe connected, and had neither a whole answer nor the connection's
    /// end when the hello deadline passed: the daemon is busy or stuck, not known
    /// to have ended.
    Unanswered(SessionMetadata),
}

impl Listed {
    /// What `outcome` lists, if anything. A session that closed the
    /// connection without an answer may be ending, so it is not listed.
    fn of(outcome: Outcome) -> Option<Self> {
        match outcome {
            Outcome::Live(session) => Some(Self::Live(session)),
            Outcome::Uncertain(metadata, Uncertainty::Unanswered(error))
                if error.kind() == io::ErrorKind::TimedOut =>
            {
                Some(Self::Unanswered(metadata))
            }
            _ => None,
        }
    }

    fn metadata(&self) -> &SessionMetadata {
        match self {
            Self::Live(session) => &session.metadata,
            Self::Unanswered(metadata) => metadata,
        }
    }

    fn live(&self) -> Option<&LiveSession> {
        match self {
            Self::Live(session) => Some(session),
            Self::Unanswered(_) => None,
        }
    }

    /// The state its daemon reports.
    fn state(&self) -> Option<SessionState> {
        self.live()?.state()
    }

    /// The annotations its daemon reports, each unset when it reports none.
    fn annotations(&self) -> Annotations {
        self.live()
            .and_then(|session| session.extensions.annotations.valid())
            .cloned()
            .unwrap_or_default()
    }
}

/// Never reads the configuration and never needs a version's client.
pub fn run(home: &Path, as_json: bool) -> io::Result<()> {
    let sessions = discover_listed(home)?;
    let output = if as_json {
        json(&sessions)?
    } else {
        table(&sessions, presentation::columns())?
    };
    io::stdout().lock().write_all(output.as_bytes())
}

/// The metadata objects, unchanged, each with whether the session `answered`,
/// the advertised `state` or `null`, and the session's `name`, `color` and
/// `note`, each `null` when not set or not known.
pub fn json(sessions: &[Listed]) -> io::Result<String> {
    let entries = sessions
        .iter()
        .map(json_entry)
        .collect::<io::Result<Vec<_>>>()?;
    Ok(format!("{}\n", serde_json::to_string(&entries)?))
}

fn json_entry(session: &Listed) -> io::Result<serde_json::Value> {
    let mut entry = serde_json::to_value(session.metadata())?;
    entry["answered"] = session.live().is_some().into();
    entry["state"] = session.state().map_or(serde_json::Value::Null, |state| {
        serde_json::json!({
            "lifecycle": state.lifecycle().name(),
            "attachments": state.attachments(),
            "controlled": state.controlled(),
        })
    });
    let Annotations { name, color, note } = session.annotations();
    entry["name"] = serde_json::to_value(name)?;
    entry["color"] = serde_json::to_value(color)?;
    entry["note"] = serde_json::to_value(note)?;
    Ok(entry)
}

pub fn discover(home: &Path) -> io::Result<Vec<SessionMetadata>> {
    discover_on(home, &climon2_discovery::System)
}

/// [`discover`], with every hello deadline set and checked on `clock`.
pub fn discover_on(home: &Path, clock: &dyn Clock) -> io::Result<Vec<SessionMetadata>> {
    discover_live_on(home, clock).map(|sessions| {
        sessions
            .into_iter()
            .map(|session| session.metadata)
            .collect()
    })
}

/// The CLI reads metadata as it always has, whole and as deeply nested as the parser
/// accepts, and only CLI callers remove stale metadata.
const DISCOVERY: Options = Options {
    limits: MetadataLimits::UNBOUNDED,
    stale: StaleMetadata::Remove,
};

/// Every session of `home` that `c2 list` shows, newest first.
fn discover_listed(home: &Path) -> io::Result<Vec<Listed>> {
    let outcomes = probe(home, &crate::deadlines::probes(), |_| true)?;
    Ok(outcomes.into_iter().filter_map(Listed::of).collect())
}

/// Every session of `home` that answered.
pub fn discover_live(home: &Path) -> io::Result<Vec<LiveSession>> {
    discover_live_on(home, &crate::deadlines::probes())
}

/// [`discover_live`] on `clock`.
fn discover_live_on(home: &Path, clock: &dyn Clock) -> io::Result<Vec<LiveSession>> {
    probe(home, clock, |_| true).map(live)
}

fn live(outcomes: Vec<Outcome>) -> Vec<LiveSession> {
    outcomes.into_iter().filter_map(Outcome::live).collect()
}

/// What a pass found of the sessions it probed.
pub(crate) struct Found {
    pub(crate) live: Vec<LiveSession>,
    /// Those whose daemon may run but did not answer, each with why.
    pub(crate) unanswered: Vec<(SessionId, String)>,
}

/// The sessions `selector` matches. Only they are probed: when many `attach`es start at once,
/// each probing every session would leave the daemons too busy to answer in time (#2122).
pub(crate) fn matching(home: &Path, selector: &Selector) -> io::Result<Found> {
    let outcomes = probe(home, &crate::deadlines::probes(), |id| selector.matches(id))?;
    let unanswered = outcomes.iter().filter_map(unanswered).collect();
    Ok(Found {
        live: live(outcomes),
        unanswered,
    })
}

/// What one discovery pass proves of each session whose ID is `chosen`. Diagnostics are logged
/// here, on the caller's thread, so its subscriber records them.
fn probe(
    home: &Path,
    clock: &dyn Clock,
    chosen: impl Fn(&SessionId) -> bool,
) -> io::Result<Vec<Outcome>> {
    let layout = HomeLayout::at(home).map_err(io::Error::other)?;
    let pass = climon2_discovery::discover_chosen_on(&layout, DISCOVERY, clock, chosen)?;
    for _ in &pass.invalid {
        tracing::warn!("invalid session metadata");
    }
    pass.sessions.iter().for_each(log_probe);
    Ok(pass.sessions)
}

/// A session whose daemon may still run although its probe failed, and why.
fn unanswered(outcome: &Outcome) -> Option<(SessionId, String)> {
    let Outcome::Uncertain(metadata, uncertainty) = outcome else {
        return None;
    };
    silence(uncertainty).map(|why| (metadata.session_id.clone(), why))
}

/// Why a daemon that may still run gave no answer.
fn silence(uncertainty: &Uncertainty) -> Option<String> {
    match uncertainty {
        Uncertainty::Unanswered(error) | Uncertainty::Unreachable(error) => Some(error.to_string()),
        Uncertainty::DaemonAlive => Some("its daemon runs but takes no connection".to_owned()),
        _ => None,
    }
}

/// What each probe logged when discovery still lived in the CLI.
fn log_probe(outcome: &Outcome) {
    match outcome {
        Outcome::Uncertain(_, uncertainty) => log_uncertainty(uncertainty),
        Outcome::Stale(_, Cleanup::Failed(error)) => {
            tracing::warn!(errno = error.raw_os_error(), "stale session cleanup failed")
        }
        Outcome::Live(session) => warn_if_malformed(session),
        Outcome::Stale(..) => {}
    }
}

fn log_uncertainty(uncertainty: &Uncertainty) {
    match uncertainty {
        Uncertainty::DaemonAlive => tracing::debug!("refused connection belongs to a live daemon"),
        Uncertainty::CreatedElsewhere => {
            tracing::debug!("session created on another host is kept")
        }
        Uncertainty::IdentityUnknown(error) => {
            tracing::warn!(errno = error.raw_os_error(), "daemon identity is uncertain")
        }
        unproven => log_unproven(unproven),
    }
}

/// A probe that proved nothing about the daemon: something else answered, the
/// exchange failed, or the connection did.
fn log_unproven(uncertainty: &Uncertainty) {
    match uncertainty {
        Uncertainty::Unreachable(error) => {
            tracing::debug!(errno = error.raw_os_error(), "session connection failed")
        }
        _ => tracing::debug!(
            responded = matches!(uncertainty, Uncertainty::Mismatched),
            "session probe did not match"
        ),
    }
}

fn warn_if_malformed(session: &LiveSession) {
    let extensions = &session.extensions;
    let malformed = [
        extensions.capabilities.is_malformed(),
        extensions.state.is_malformed(),
        extensions.annotations.is_malformed(),
    ];
    if malformed.contains(&true) {
        tracing::warn!(session = %session.metadata.session_id, "malformed hello extensions");
    }
}

pub(crate) fn escaped(value: &str) -> String {
    value
        .chars()
        .flat_map(|character| {
            if character.is_control() {
                character.escape_default().collect::<Vec<_>>()
            } else {
                vec![character]
            }
        })
        .collect()
}

fn quoted(value: &str) -> String {
    let value = escaped(value);
    if !value.is_empty()
        && value
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || "_@%+=:,./-".contains(character))
    {
        value
    } else {
        format!("'{}'", value.replace('\'', "'\\''"))
    }
}

fn truncate(value: &str, width: usize) -> String {
    if value.width() <= width {
        return value.to_owned();
    }
    if width == 0 {
        return String::new();
    }
    let mut result = leading_cells(value, width - 1);
    result.push('…');
    result
}

fn leading_cells(value: &str, mut remaining: usize) -> String {
    let mut result = String::new();
    for character in value.chars() {
        let cells = character.width().unwrap_or_default();
        if cells > remaining {
            break;
        }
        result.push(character);
        remaining -= cells;
    }
    result
}

fn local_created(metadata: &SessionMetadata) -> io::Result<String> {
    presentation::local_datetime(&metadata.created_at)
}

const HEADERS: [&str; 7] = [
    "SESSION", "CREATED", "VERSION", "STATE", "CLIENTS", "NAME", "COMMAND",
];

/// The lifecycle its daemon reports, or why there is none.
fn state(session: &Listed) -> &'static str {
    match session {
        Listed::Live(session) => session
            .state()
            .map_or("unknown", |state| state.lifecycle().name()),
        Listed::Unanswered(_) => "unanswered",
    }
}

/// The padded columns before ARGS.
fn cells(session: &Listed) -> io::Result<[String; 7]> {
    let metadata = session.metadata();
    let attachments = session.state().map(|state| state.attachments().to_string());
    let name = session.annotations().name;
    Ok([
        metadata.session_id.to_string(),
        local_created(metadata)?,
        metadata.climon2_version.to_string(),
        state(session).to_owned(),
        attachments.unwrap_or("-".to_owned()),
        name.map_or("-".to_owned(), |name| escaped(name.as_str())),
        escaped(&metadata.command),
    ])
}

/// The width of each padded column of a table.
pub(crate) fn widths<const N: usize>(headers: [&str; N], rows: &[[String; N]]) -> [usize; N] {
    let mut widths = headers.map(str::len);
    for row in rows {
        for (width, cell) in widths.iter_mut().zip(row) {
            *width = (*width).max(cell.width());
        }
    }
    widths
}

/// Each cell padded to its column, then the separator before the last one.
pub(crate) fn prefix(cells: &[impl AsRef<str>], widths: &[usize]) -> String {
    let mut line = String::new();
    for (cell, width) in cells.iter().zip(widths) {
        let cell = cell.as_ref();
        line.push_str(cell);
        line.push_str(&" ".repeat(width - cell.width() + 2));
    }
    line
}

fn arguments(metadata: &SessionMetadata) -> String {
    metadata
        .args
        .iter()
        .map(|arg| quoted(arg))
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn table(sessions: &[Listed], width: usize) -> io::Result<String> {
    if sessions.is_empty() {
        return Ok("No climon2 sessions running.\n".to_owned());
    }
    let rows = sessions.iter().map(cells).collect::<io::Result<Vec<_>>>()?;
    let widths = widths(HEADERS, &rows);
    let mut output = prefix(&HEADERS, &widths);
    output.push_str("ARGS\n");
    for (session, row) in sessions.iter().zip(&rows) {
        let prefix = prefix(row, &widths);
        let arguments = arguments(session.metadata());
        output.push_str(&prefix);
        output.push_str(&truncate(&arguments, width.saturating_sub(prefix.width())));
        output.push('\n');
    }
    Ok(output)
}
