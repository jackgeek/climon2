//! What this monitor publishes of its own links in its status file (#792;
//! spec #705 as amended on 2026-12-08; resolution #780): its process ID
//! and instance ID, and each relay's link thread's last report, typed, in
//! the store's order. A relay with no report yet is absent. The file says
//! nothing the store says, and nothing of the store's health. Beside the
//! relays it gives the state of each transport plugin the monitor needs, and
//! why (#2404).
//!
//! The monitor rewrites the file on every change of a relay's report, within
//! [`TRANSPORTS_APART`] of a change of a plugin's alone, and otherwise every
//! [`BEAT`] on the links' clock, through the same write: the file's
//! modification time tells `c2 monitor list` that the monitor still
//! answers. A file that can't be started or written costs nothing else:
//! the monitor logs one warning, tries again at every beat, and logs one
//! line once it writes again. A monitor whose home has no `links/` folder
//! writes nothing and makes no folder.
use super::{Known, Remote, Report};
use crate::{down::Label, redial::Pace, status::Own, transports::Stood};
use climon2_core::monitor_status::{
    self, Behind, Header, RelayReport, Report as Typed, Retry, Status, TransportReport,
};
use climon2_core::{pairing::PublicKey as StoredKey, plugin::PluginName};
use std::{io, path::Path, time::Duration, time::Instant};

/// How long the monitor goes, with nothing changed, before it writes its
/// status file again.
pub(crate) const BEAT: Duration = Duration::from_secs(5);

/// How long after a write a change of a transport plugin's state alone
/// waits to be written: a plugin may change it as often as it likes.
const TRANSPORTS_APART: Duration = Duration::from_secs(1);

/// This monitor's status file, as far as it has one, and what it last
/// tried to write there.
#[derive(Debug, Default)]
pub(super) struct Published {
    /// Started at the first write that finds the home's `links/` folder.
    own: Option<Own>,
    /// What was last tried, and when on the links' clock.
    tried: Option<(Status, Instant)>,
    /// Whether the last write failed.
    failing: bool,
}

impl Published {
    /// Whether `status` is to be written at `now`: a relay's report changed
    /// since the last try, or as long has passed since as [`apart`] says.
    fn due(&self, status: &Status, now: Instant) -> bool {
        self.tried.as_ref().is_none_or(|(tried, at)| {
            let since = now.saturating_duration_since(*at);
            tried.relays != status.relays || since >= apart(tried, status)
        })
    }

    /// Writes `contents` to the status file of the monitor `header` names,
    /// in the home whose links folder is `links`, starting the file first
    /// if it is not yet; nothing while there is no such folder.
    fn write(&mut self, links: &Path, header: &Header, contents: &[u8]) -> io::Result<()> {
        if !links.is_dir() {
            return Ok(());
        }
        let own = match self.own.take() {
            Some(own) => own,
            None => Own::start(links, header.instance.clone())?,
        };
        let written = own.write(contents);
        self.own = Some(own);
        written
    }

    /// Logs a write's `result`: one warning when writes start failing, one
    /// line when they recover.
    fn logged(&mut self, result: io::Result<()>) {
        match (result, self.failing) {
            (Err(error), false) => {
                tracing::warn!(%error, "status file not written; trying again at every beat");
                self.failing = true;
            }
            (Ok(()), true) => {
                tracing::info!("status file written again");
                self.failing = false;
            }
            _ => {}
        }
    }
}

/// How long after the write of `tried` the file is written as `status`,
/// whose relays' reports are the same.
fn apart(tried: &Status, status: &Status) -> Duration {
    if tried.transports == status.transports {
        BEAT
    } else {
        TRANSPORTS_APART
    }
}

impl Remote {
    /// Writes this monitor's status file when its reports changed since
    /// the last write, or a beat has passed.
    pub(crate) fn publish(&mut self) {
        let now = self.clock.now();
        let header = Header {
            process: std::process::id(),
            instance: self.shared.dialling.greeting.instance(),
        };
        let status = Status {
            header,
            relays: self.reported(),
            transports: self.transports(),
        };
        if !self.published.due(&status, now) {
            return;
        }
        let contents = monitor_status::encode(&status);
        let links = self.home.links();
        let published = &mut self.published;
        tracing::dispatcher::with_default(&self.shared.dispatch, || {
            let written = published.write(&links, &status.header, &contents);
            published.logged(written);
        });
        self.published.tried = Some((status, now));
    }

    /// How each transport plugin the monitor needs stands, by name.
    fn transports(&self) -> Vec<TransportReport> {
        let stands = self.standings.latest().into_iter();
        let report = |(name, stood): (PluginName, Stood)| TransportReport {
            name,
            state: Some(stood.condition),
            why: stood.why,
        };
        stands.map(report).collect()
    }

    /// Each remembered relay's link thread's last report, in the store's
    /// order; none for a relay with no report yet.
    fn reported(&self) -> Vec<RelayReport> {
        let reported = |known: &Known| {
            let report = self.reports.get(&known.key)?;
            Some(RelayReport {
                relay_public_key: StoredKey::new(*known.key.as_bytes()),
                report: typed(known, *report),
            })
        };
        self.relays.iter().filter_map(reported).collect()
    }
}

/// `report`, the last report of `known`'s link thread, as its status file
/// types it.
fn typed(known: &Known, report: Report) -> Typed {
    match report {
        Report::NotDialling => Typed::Idle,
        Report::Dialling => Typed::Dialling,
        Report::Linked => Typed::Linked {
            release: known.release.clone().unwrap_or_default(),
            through: known.linked_through().cloned(),
        },
        Report::Down { ending, next } => Typed::Down {
            cause: ending.cause,
            retry: retry(ending.pace, next),
            behind: behind(ending.label),
        },
    }
}

/// How a link that is down at `pace` is dialled again, at `next` if ever.
fn retry(pace: Pace, next: Option<Instant>) -> Retry {
    match (next, pace) {
        (None, _) => Retry::Never,
        (Some(_), Pace::Backoff) => Retry::Backoff,
        (Some(_), _) => Retry::Slow,
    }
}

/// The machine to upgrade, for a link down with `label`.
fn behind(label: Label) -> Option<Behind> {
    let Label::Upgrade(behind) = label else {
        return None;
    };
    Some(match behind {
        crate::down::Behind::Relay => Behind::Relay,
        crate::down::Behind::Monitor => Behind::Monitor,
    })
}

#[cfg(test)]
mod tests {
    use super::super::tests::{Still, holding};
    use super::*;
    use crate::{down, redial};
    use climon2_core::{
        monitor_status::{Cause, Read},
        plugin::Condition,
    };
    use climon2_link::PublicKey;
    use std::{fs, path::PathBuf, sync::Arc};

    fn known(key: u8, release: Option<&str>) -> Known {
        Known {
            key: PublicKey::from_bytes([key; 32]),
            name: format!("relay {key}"),
            address: "127.0.0.1:1".to_owned(),
            paired_at: 1,
            last_linked_at: None,
            disconnected: false,
            forgotten_by_relay: false,
            release: release.map(str::to_owned),
            transport: None,
            reached: None,
        }
    }

    /// A monitor's remote side in the home at `root`, with a links folder,
    /// on a clock the test moves.
    fn remote(root: &Path) -> (Remote, Arc<Still>) {
        let mut remote = holding(Vec::new(), Arc::default());
        remote.home = climon2_core::layout::HomeLayout::at(root).unwrap();
        let clock = Still::new();
        remote.clock = Arc::clone(&clock) as super::super::LinkClock;
        (remote, clock)
    }

    /// The path of `remote`'s status file.
    fn path(remote: &Remote) -> PathBuf {
        let name = remote.shared.dialling.greeting.instance();
        let folder = remote.home.links().join(monitor_status::FOLDER);
        folder.join(format!("{name}.json"))
    }

    /// What `remote`'s status file holds.
    fn read(remote: &Remote) -> Status {
        let read = monitor_status::decode(&fs::read(path(remote)).unwrap()).unwrap();
        let Read::Current(status) = read else {
            panic!("{read:?}");
        };
        status
    }

    fn entry(key: u8, report: Typed) -> RelayReport {
        RelayReport {
            relay_public_key: StoredKey::new([key; 32]),
            report,
        }
    }

    fn down(ending: redial::Ending, next: Option<Instant>) -> Report {
        Report::Down { ending, next }
    }

    /// #792: each relay's link thread's last report is written as typed,
    /// in the store's order, under a header with this monitor's process
    /// ID and instance ID; a relay with no report yet is absent.
    #[test]
    fn each_relays_last_report_is_written_typed_under_the_header() {
        let directory = tempfile::tempdir().unwrap();
        let (mut remote, clock) = remote(directory.path());
        fs::create_dir(remote.home.links()).unwrap();
        let soon = Some(crate::monitor::Clock::now(&*clock));
        let incompatible = redial::incompatible(down::Behind::Relay);
        let reports = [
            (1, None, Some(Report::NotDialling)),
            (2, None, Some(Report::Dialling)),
            (3, Some("1.2.3"), Some(Report::Linked)),
            (4, None, Some(down(redial::LOST, soon))),
            (5, None, Some(down(incompatible, soon))),
            (6, None, Some(down(redial::NOT_PAIRED, None))),
            (7, Some("0.9.0"), None),
        ];
        for (key, release, report) in reports {
            remote.relays.push(known(key, release));
            if let Some(report) = report {
                remote
                    .reports
                    .insert(PublicKey::from_bytes([key; 32]), report);
            }
        }
        remote.publish();
        let status = read(&remote);
        assert_eq!(status.header.process, std::process::id());
        let instance = &status.header.instance;
        assert_eq!(instance, &remote.shared.dialling.greeting.instance());
        assert_eq!(instance.len(), 32);
        let downed = |cause, retry, behind| Typed::Down {
            cause,
            retry,
            behind,
        };
        assert_eq!(
            status.relays,
            [
                entry(1, Typed::Idle),
                entry(2, Typed::Dialling),
                entry(
                    3,
                    Typed::Linked {
                        release: "1.2.3".to_owned(),
                        through: None,
                    }
                ),
                entry(4, downed(Cause::LinkLost, Retry::Backoff, None)),
                entry(
                    5,
                    downed(Cause::Incompatible, Retry::Slow, Some(Behind::Relay))
                ),
                entry(6, downed(Cause::NotPaired, Retry::Never, None)),
            ]
        );
    }

    /// #792: how a link that is down is dialled again, and the machine to
    /// upgrade.
    #[test]
    fn a_down_link_says_how_it_is_dialled_again_and_who_upgrades() {
        let at = Some(climon2_platform::clock::epoch());
        assert_eq!(retry(Pace::Backoff, at), Retry::Backoff);
        assert_eq!(retry(Pace::Slow, at), Retry::Slow);
        assert_eq!(retry(Pace::Never, at), Retry::Slow, "a mark not stored");
        assert_eq!(retry(Pace::Backoff, None), Retry::Never);
        let upgrade = |behind| behind_of(Label::Upgrade(behind));
        assert_eq!(upgrade(down::Behind::Monitor), Some(Behind::Monitor));
        assert_eq!(upgrade(down::Behind::Relay), Some(Behind::Relay));
        assert_eq!(behind_of(Label::OnHold), None);
    }

    fn behind_of(label: Label) -> Option<Behind> {
        behind(label)
    }

    /// #792: the file is rewritten at once on a change, and otherwise
    /// every 5 seconds on the links' clock, and not before.
    #[test]
    fn the_file_is_rewritten_on_every_change_and_every_5_seconds() {
        let directory = tempfile::tempdir().unwrap();
        let (mut remote, clock) = remote(directory.path());
        fs::create_dir(remote.home.links()).unwrap();
        remote.relays.push(known(1, None));
        remote.publish();
        let path = path(&remote);
        let rewritten = |remote: &mut Remote| {
            fs::remove_file(&path).unwrap();
            remote.publish();
            path.exists()
        };
        assert!(path.exists());
        clock.advance(BEAT - Duration::from_millis(1));
        assert!(!rewritten(&mut remote), "nothing changed, and no beat");
        clock.advance(Duration::from_millis(1));
        remote.publish();
        assert!(path.exists(), "a beat");
        assert!(!rewritten(&mut remote), "the beat starts again");

        let key = PublicKey::from_bytes([1; 32]);
        remote.reports.insert(key, Report::Dialling);
        remote.publish();
        assert!(path.exists(), "a change");
        assert_eq!(read(&remote).relays, [entry(1, Typed::Dialling)]);
    }

    /// #2404: a plugin's state is written with its name and why, and a
    /// change of it alone a second after the last write and not before,
    /// however often the plugin changes it; a relay's report is written
    /// at once, with the plugins as they stand then.
    #[test]
    fn a_plugins_state_alone_is_written_once_a_second() {
        let directory = tempfile::tempdir().unwrap();
        let (mut remote, clock) = remote(directory.path());
        fs::create_dir(remote.home.links()).unwrap();
        remote.relays.push(known(1, None));
        let foo = PluginName::parse("foo").unwrap();
        let stands = |remote: &mut Remote, condition, why: Option<&str>| {
            let why = why.map(str::to_owned);
            let prompt = None;
            let stood = Stood {
                condition,
                why,
                prompt,
            };
            remote.standings.turn(|| [(foo.clone(), stood)].into());
            remote.publish();
        };
        let written = |remote: &Remote| {
            let transports = read(remote).transports.into_iter();
            let shown = |each: TransportReport| (each.name.to_string(), each.state, each.why);
            transports.map(shown).collect::<Vec<_>>()
        };
        let foo_is = |condition, why: Option<&str>| {
            let why = why.map(str::to_owned);
            vec![("foo".to_owned(), Some(condition), why)]
        };
        stands(&mut remote, Condition::Starting, None);
        assert_eq!(written(&remote), foo_is(Condition::Starting, None));

        clock.advance(TRANSPORTS_APART - Duration::from_millis(1));
        stands(&mut remote, Condition::Up, None);
        assert_eq!(written(&remote), foo_is(Condition::Starting, None));
        clock.advance(Duration::from_millis(1));
        stands(&mut remote, Condition::Failed, Some("why"));
        assert_eq!(written(&remote), foo_is(Condition::Failed, Some("why")));

        let key = PublicKey::from_bytes([1; 32]);
        remote.reports.insert(key, Report::Dialling);
        stands(&mut remote, Condition::Up, None);
        assert_eq!(written(&remote), foo_is(Condition::Up, None));
    }

    /// #792: a monitor whose status folder can't be made runs on, logs
    /// one warning however many beats fail, and writes its file at the
    /// first beat after the folder can be made, logging one line.
    #[test]
    fn a_status_file_that_cannot_be_written_is_tried_again_at_every_beat() {
        let directory = tempfile::tempdir().unwrap();
        let (mut remote, clock) = remote(directory.path());
        fs::create_dir(remote.home.links()).unwrap();
        let folder = remote.home.links().join(monitor_status::FOLDER);
        fs::write(&folder, "not a folder").unwrap();
        let log = climon2_platform::logging::LogFile::general(directory.path()).unwrap();
        remote.shared.dispatch = log.dispatch(Some("info")).unwrap();
        remote.relays.push(known(1, None));
        remote.publish();
        for _ in 0..2 {
            clock.advance(BEAT);
            remote.publish();
        }
        fs::remove_file(&folder).unwrap();
        clock.advance(BEAT - Duration::from_millis(1));
        remote.publish();
        assert!(!folder.exists(), "only at a beat");
        clock.advance(Duration::from_millis(1));
        remote.publish();
        assert_eq!(read(&remote).relays, []);
        clock.advance(BEAT);
        remote.publish();
        assert!(!remote.published.failing);

        let logged = fs::read_to_string(log.path()).unwrap();
        let lines: Vec<_> = logged
            .lines()
            .filter(|line| line.contains("status file"))
            .collect();
        let [warned, recovered] = lines[..] else {
            panic!("{logged}");
        };
        assert!(warned.contains("WARN"), "{warned}");
        assert!(warned.contains("status file not written"), "{warned}");
        assert!(recovered.contains("INFO"), "{recovered}");
        assert!(
            recovered.contains("status file written again"),
            "{recovered}"
        );
    }

    /// A monitor whose home has no `links/` folder writes nothing and
    /// makes no folder, and says nothing of it.
    #[test]
    fn nothing_is_written_without_a_links_folder() {
        let directory = tempfile::tempdir().unwrap();
        let (mut remote, _clock) = remote(directory.path());
        remote.publish();
        assert!(!remote.home.links().exists());
        assert!(!remote.published.failing);
    }

    /// #792: a monitor that ends cleanly leaves no file and no lock.
    #[test]
    fn a_monitor_that_ends_cleanly_leaves_no_file_and_no_lock() {
        let directory = tempfile::tempdir().unwrap();
        let (mut remote, _clock) = remote(directory.path());
        fs::create_dir(remote.home.links()).unwrap();
        remote.publish();
        let folder = remote.home.links().join(monitor_status::FOLDER);
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 2);
        drop(remote);
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 0);
    }
}
