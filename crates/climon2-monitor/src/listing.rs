//! `c2 monitor list` (#513, #793; spec #705 as amended on 2026-12-08;
//! resolutions #779, #780 and #781): each remembered relay with its name,
//! address, when it last linked, key fingerprint and pairing date, and
//! what each running monitor of the home shows of it.
//!
//! - The store gives the relay's own fields, and whether its user
//!   disconnected it or it forgot this home. A relay so marked, and every
//!   relay while no monitor runs, has no monitors listed.
//! - Otherwise each running monitor is listed against the relay, by its
//!   process ID: `list` reads the monitor's status file and puts the link
//!   thread's last report through the monitors' own display function. A
//!   monitor with no report yet for the relay shows `Dialling`.
//! - A monitor whose file was last written more than [`ANSWERS_WITHIN`]
//!   ago shows [`NOT_RESPONDING`]. A file of another version shows no
//!   state; a damaged or unreadable one shows neither state nor process ID,
//!   and the log is told.
//!
//! The relay's record names its transport plugin, and each running monitor's
//! file says how that monitor's own process of the plugin stands and what the
//! link goes through (#2404). `list` starts no plugin: with no monitor
//! running it knows the name alone.
//!
//! `list` deletes nothing, never takes a monitor's lock and merges no
//! monitors' states. `links/links-status.json` and `links/monitor.lock`,
//! left by an earlier build, are not read.

use crate::remote;
use climon2_core::{
    layout::HomeLayout,
    monitor_status::{Read, RelayReport, Report, Status, TransportReport},
    pairing::{self, Relay},
};
use climon2_link::PublicKey;
use climon2_platform::key_storage::KeyStore;
use running::Running;
use std::{
    borrow::Cow,
    io,
    time::{Duration, SystemTime},
};

mod running;

/// How long a running monitor goes without writing its status file before
/// it is shown as not responding: three of its beats.
pub const ANSWERS_WITHIN: Duration = Duration::from_secs(15);

/// The state of a running monitor that has not written its status file
/// for longer than [`ANSWERS_WITHIN`].
pub const NOT_RESPONDING: &str = "Not responding";

/// One remembered relay, as `list` shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    pub name: String,
    /// Its state as the store says it, `Disconnected` or `Pair again`:
    /// none when the store says nothing of it.
    pub state: Option<String>,
    pub address: String,
    /// The transport plugin its record names.
    pub transport: Option<String>,
    /// When it last linked, in seconds since the Unix epoch.
    pub last_linked_at: Option<u64>,
    pub fingerprint: String,
    /// When it was paired, in seconds since the Unix epoch.
    pub paired_at: u64,
    /// Why the store marks it, while it does.
    pub why: Option<String>,
    /// What each running monitor shows of it, by process ID; none while
    /// the store marks it or no monitor runs.
    pub monitors: Vec<Monitored>,
}

/// A relay as one running monitor shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Monitored {
    /// The monitor's process ID: none when its file could not be used.
    pub process: Option<u32>,
    /// Its monitor instance ID: none when its file could not be used.
    pub instance: Option<String>,
    /// The relay's state, as the links dialog names it: none when the
    /// file could not be used, is of another version, or gives a cause
    /// this release does not know.
    pub state: Option<String>,
    /// The release the relay named, while it is linked.
    pub version: Option<String>,
    /// Why its link is down, while it is.
    pub why: Option<String>,
    /// The state word of its transport plugin at this monitor: none while
    /// the monitor does not need the plugin, or gives no state it knows.
    pub transport_state: Option<String>,
    /// The sentence for that state's reason, with the plugin's own words in
    /// quotes, if there is one.
    pub transport_why: Option<String>,
    /// What the link goes through, while it is linked through a plugin's
    /// candidate or, in its place, the stored address.
    pub linked_through: Option<String>,
}

/// Every relay `home` remembers, oldest pairing first, each with what
/// every monitor running now shows of it; none, and no `links/` folder
/// made, in a home that never paired.
pub fn list(home: &HomeLayout) -> io::Result<Vec<Listed>> {
    list_at(home, crate::Clock::wall(&crate::System))
}

/// [`list`], the time being `now`.
pub fn list_at(home: &HomeLayout, now: SystemTime) -> io::Result<Vec<Listed>> {
    if !home.links().exists() {
        return Ok(Vec::new());
    }
    let store = KeyStore::open(&home.links())?;
    let relays = pairing::load_relays(&store)?;
    let running = running::running(&home.links());
    let listed = |relay: &Relay| listed(relay, &running, now);
    Ok(relays.records().iter().map(listed).collect())
}

/// `relay` as listed with the monitors `running`, at `now`: a relay its
/// record marks, as the display function shows it, with no monitors.
fn listed(relay: &Relay, running: &[Running], now: SystemTime) -> Listed {
    let marked = remote::marked(relay);
    let mut monitors: Vec<_> = match marked {
        Some(_) => Vec::new(),
        None => running
            .iter()
            .map(|running| monitored(relay, running, now))
            .collect(),
    };
    monitors.sort_by_key(|monitored| (monitored.process.is_none(), monitored.process));
    let marked = marked.unwrap_or_default();
    Listed {
        name: relay.name.clone(),
        state: marked.state.map(str::to_owned),
        address: relay.address.clone(),
        transport: relay.transport.as_ref().map(ToString::to_string),
        last_linked_at: relay.last_linked_at,
        fingerprint: PublicKey::from_bytes(*relay.relay_public_key.as_bytes()).fingerprint(),
        paired_at: relay.paired_at,
        why: marked.why.map(Cow::into_owned),
        monitors,
    }
}

/// `relay` as the monitor `running` shows it, at `now`. A file of another
/// version shows no state, however old it is.
fn monitored(relay: &Relay, running: &Running, now: SystemTime) -> Monitored {
    let Running::Read(read, written) = running else {
        return Monitored::default();
    };
    let (header, shown) = match read {
        Read::Current(status) => (&status.header, current(relay, status, *written, now)),
        Read::Other(header) => (header, Monitored::default()),
    };
    Monitored {
        process: Some(header.process),
        instance: Some(header.instance.clone()),
        ..shown
    }
}

/// `relay` as a monitor whose current-version file `status` was last
/// written at `written` shows it at `now`: [`NOT_RESPONDING`] once the
/// file is too old.
fn current(relay: &Relay, status: &Status, written: SystemTime, now: SystemTime) -> Monitored {
    if !answers(written, now) {
        return Monitored {
            state: Some(NOT_RESPONDING.to_owned()),
            ..Monitored::default()
        };
    }
    let report = reported(status, relay);
    let transport = transport(status, relay);
    let shown = remote::derived(relay, report, transport);
    let state = transport.and_then(|transport| transport.state);
    Monitored {
        state: shown.state.map(str::to_owned),
        version: shown.release,
        why: shown.why.map(Cow::into_owned),
        transport_state: state.map(|state| state.to_string()),
        transport_why: transport.and_then(|transport| transport.why.clone()),
        linked_through: report.and_then(linked_through),
        ..Monitored::default()
    }
}

/// How `status` says the transport plugin that `relay`'s record names
/// stands, if it does.
fn transport<'a>(status: &'a Status, relay: &Relay) -> Option<&'a TransportReport> {
    let named = relay.transport.as_ref()?;
    status.transports.iter().find(|each| &each.name == named)
}

/// What `report` says a link goes through, if it is linked and says so.
fn linked_through(report: &Report) -> Option<String> {
    match report {
        Report::Linked { through, .. } => through.as_ref().map(ToString::to_string),
        _ => None,
    }
}

/// What `status` gives for `relay`, if anything.
fn reported<'a>(status: &'a Status, relay: &Relay) -> Option<&'a Report> {
    let mine = |each: &&RelayReport| each.relay_public_key == relay.relay_public_key;
    status.relays.iter().find(mine).map(|each| &each.report)
}

/// Whether a monitor whose file was last written at `written` still
/// answers at `now`: a file written later than `now`, by a clock that
/// stepped back, does.
fn answers(written: SystemTime, now: SystemTime) -> bool {
    now.duration_since(written)
        .map_or(true, |age| age <= ANSWERS_WITHIN)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOON: u64 = 20_785 * 86_400 + 12 * 3600;

    fn at(seconds: u64, millis: u64) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(seconds) + Duration::from_millis(millis)
    }

    /// #780, item 2: a file written 15 seconds ago or less answers; one
    /// written more than that ago does not; one written after now, by a
    /// clock that stepped back, does.
    #[test]
    fn a_monitor_answers_while_its_file_is_15_seconds_old_or_less() {
        let written = at(NOON, 0);
        assert!(answers(written, at(NOON, 0)));
        assert!(answers(written, at(NOON + 15, 0)));
        assert!(!answers(written, at(NOON + 15, 1)));
        assert!(answers(at(NOON + 1, 0), at(NOON, 0)));
    }
}
