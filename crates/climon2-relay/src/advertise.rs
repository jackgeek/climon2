//! What the relay advertises to its linked hub monitor (#502; #195, "Advertisement"):
//! pure, fed what each discovery pass finds. Every live session is
//! advertised once, then again only when what crosses the link changes,
//! except the session the relay itself runs in (U3, X14). A session is
//! withdrawn only once discovery proves it stale: a probe proves it, or a
//! complete pass no longer lists it, because its metadata was removed when
//! it ended. An uncertain one stays. Snapshot complete follows the first
//! pass.

use crate::authority::Served;
use climon2_core::{SessionId, metadata::SessionMetadata};
use climon2_link::{Advertisement, Session, display_name};
use std::collections::{BTreeMap, BTreeSet};

/// The client interface's native path encoding for native Unix bytes: the
/// relay runs on macOS and Linux only.
const UNIX_BYTES: u32 = 1;

/// The most sessions a link holds at once (#412, LM3). An honest relay
/// advertises the first 128 it finds; the rest wait for a free place.
pub(crate) const SESSIONS_MOST: usize = 128;

/// The most sessions a link's advertisement holds: [`SESSIONS_MOST`], or,
/// in a test build only, fewer when `CLIMON2_RELAY_SESSIONS_MOST` says so,
/// so that a packaged scenario shows sessions not served with a handful of
/// them (ADV-06; the owner's decision of 2026-11-29).
#[cfg(feature = "test-hooks")]
pub(crate) fn most() -> usize {
    lowered(std::env::var("CLIMON2_RELAY_SESSIONS_MOST").ok().as_deref())
}

/// The most sessions a link's advertisement holds: [`SESSIONS_MOST`].
#[cfg(not(feature = "test-hooks"))]
pub(crate) fn most() -> usize {
    SESSIONS_MOST
}

/// [`SESSIONS_MOST`], or the fewer `hook` names; never more.
#[cfg(feature = "test-hooks")]
fn lowered(hook: Option<&str>) -> usize {
    let asked = hook.and_then(|hook| hook.parse().ok());
    asked.map_or(SESSIONS_MOST, |most: usize| most.min(SESSIONS_MOST))
}

/// What one discovery probe found, as the advertisement needs it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Found {
    Live(Box<Live>),
    /// Neither proven live nor proven stale: still listed.
    Uncertain(SessionId),
    /// Proven stale: the session has ended.
    Stale(SessionId),
}

/// A session a probe found live: its metadata, and whether its daemon's
/// hello reply said it has a controller, or said nothing of it (#505).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Live {
    pub(crate) metadata: SessionMetadata,
    pub(crate) controlled: bool,
}

/// The sessions one link connection has advertised and not withdrawn.
pub(crate) struct Advertiser {
    /// The session the relay runs in, never advertised.
    own: Option<SessionId>,
    /// Each session as it was last advertised, with what the latest pass
    /// found of it: what a session stream for it starts from (#503).
    advertised: BTreeMap<SessionId, (Session, Live)>,
    /// The sessions the pass under way has listed so far.
    listed: BTreeSet<SessionId>,
    /// The live sessions among them, but the relay's own.
    live: BTreeSet<SessionId>,
    /// Sessions the link would not take as longer than the hub monitor
    /// accepts, as they were then: not advertised until they change.
    unsent: BTreeMap<SessionId, Session>,
    /// Live sessions the last pass found that are not served for want of
    /// room (#412, item 3).
    unserved: usize,
    complete: bool,
    /// The most sessions it holds at once.
    most: usize,
}

impl Advertiser {
    /// A link connection's advertisement, which starts with nothing held
    /// and holds at most 128 sessions.
    #[cfg(test)]
    pub(crate) fn new(own: Option<SessionId>) -> Self {
        Self::holding(own, SESSIONS_MOST)
    }

    /// A link connection's advertisement, which starts with nothing held
    /// and holds at most `most` sessions at once.
    pub(crate) fn holding(own: Option<SessionId>, most: usize) -> Self {
        Self {
            most,
            own,
            advertised: BTreeMap::new(),
            listed: BTreeSet::new(),
            live: BTreeSet::new(),
            unsent: BTreeMap::new(),
            unserved: 0,
            complete: false,
        }
    }

    /// What `found` changes in the advertisement, if anything.
    pub(crate) fn found(&mut self, found: Found) -> Option<Advertisement> {
        match found {
            Found::Live(live) => {
                self.listed.insert(live.metadata.session_id.clone());
                self.live(*live)
            }
            Found::Uncertain(id) => {
                // Only proof withdraws a session: a daemon that does not
                // answer keeps its advertisement, which the log says.
                tracing::debug!(session = %id, "session uncertain, kept advertised");
                self.listed.insert(id);
                None
            }
            Found::Stale(id) => self.stale(&id),
        }
    }

    /// A live session is advertised when it is new and there is room, or
    /// when what crosses the link changed, unless the link would not take
    /// it as it is. An advertised one keeps what the latest pass found of
    /// it either way.
    fn live(&mut self, live: Live) -> Option<Advertisement> {
        let id = live.metadata.session_id.clone();
        if self.own.as_ref() == Some(&id) {
            return None;
        }
        self.live.insert(id.clone());
        let session = session(&live.metadata);
        let held = self.advertised.get(&id).map(|(held, _)| held);
        let room = held.is_some() || self.advertised.len() < self.most;
        let fresh = held != Some(&session);
        if !room || self.unsent.get(&id) == Some(&session) {
            return None;
        }
        self.unsent.remove(&id);
        self.advertised.insert(id, (session.clone(), live));
        fresh.then_some(Advertisement::Session(session))
    }

    /// The link would not take the session `id` as longer than the hub
    /// monitor accepts: it is not advertised, and not again until it
    /// changes (ADV-06).
    pub(crate) fn unsendable(&mut self, id: [u8; 16]) {
        let id = SessionId::from_bytes(id);
        if let Some((session, _)) = self.advertised.remove(&id) {
            self.unsent.insert(id, session);
        }
    }

    /// The sessions advertised now, by their IDs on the link.
    pub(crate) fn held(&self) -> BTreeSet<[u8; 16]> {
        self.advertised.keys().map(SessionId::bytes).collect()
    }

    /// How many live sessions the last pass found that are not served for
    /// want of room: the relay says so on its screen (#412, item 3).
    pub(crate) fn unserved(&self) -> usize {
        self.unserved
    }

    /// The sessions advertised now, by ID, each with the program it runs
    /// without control characters (RT2).
    pub(crate) fn served(&self) -> Vec<Served> {
        let served = |metadata: &SessionMetadata| Served {
            id: metadata.session_id.clone(),
            command: display_name(&metadata.command),
        };
        self.advertised
            .values()
            .map(|(_, live)| served(&live.metadata))
            .collect()
    }

    /// What the latest pass found of the advertised session `id`, if it is
    /// advertised.
    pub(crate) fn advertised(&self, id: &SessionId) -> Option<&Live> {
        self.advertised.get(id).map(|(_, live)| live)
    }

    fn stale(&mut self, id: &SessionId) -> Option<Advertisement> {
        self.unsent.remove(id);
        self.advertised
            .remove(id)
            .map(|_| Advertisement::Withdrawn(id.bytes()))
    }

    /// A pass ended, `complete` when it reached every entry: each session
    /// advertised that a complete pass no longer listed is withdrawn, and
    /// the first pass completes the snapshot.
    pub(crate) fn passed(&mut self, complete: bool) -> Vec<Advertisement> {
        let listed = std::mem::take(&mut self.listed);
        let live = std::mem::take(&mut self.live);
        let served =
            |id: &&SessionId| self.advertised.contains_key(id) || self.unsent.contains_key(id);
        self.unserved = live.iter().filter(|id| !served(id)).count();
        let mut advertisements = Vec::new();
        if complete {
            self.unsent.retain(|id, _| listed.contains(id));
            let gone: Vec<_> = self
                .advertised
                .keys()
                .filter(|id| !listed.contains(*id))
                .cloned()
                .collect();
            advertisements.extend(gone.iter().filter_map(|id| self.stale(id)));
        }
        if !std::mem::replace(&mut self.complete, true) {
            advertisements.push(Advertisement::SnapshotComplete);
        }
        advertisements
    }
}

/// What crosses the link of one session (ADV-02): its ID, command,
/// arguments, working directory, depth, creation time and release, and
/// nothing of the machine beyond them.
/// The advertisements of one batch, at most one change per session
/// (#480, item 17): each session's last, in session order, then Snapshot
/// complete if the batch completed it. A session withdrawn that `held`
/// says the hub monitor never held is not mentioned at all.
pub(crate) fn coalesced(
    advertisements: Vec<Advertisement>,
    held: impl Fn([u8; 16]) -> bool,
) -> Vec<Advertisement> {
    let mut last = BTreeMap::new();
    let mut complete = Vec::new();
    for advertisement in advertisements {
        match concerned(&advertisement) {
            Some(id) => last.insert(id, advertisement),
            None => {
                complete.push(advertisement);
                None
            }
        };
    }
    let told = |(id, advertisement): &([u8; 16], Advertisement)| {
        held(*id) || matches!(advertisement, Advertisement::Session(_))
    };
    let changes = last
        .into_iter()
        .filter(told)
        .map(|(_, advertisement)| advertisement);
    changes.chain(complete).collect()
}

/// The session `advertisement` concerns, if it concerns one.
pub(crate) fn concerned(advertisement: &Advertisement) -> Option<[u8; 16]> {
    match advertisement {
        Advertisement::Session(session) => Some(session.id),
        Advertisement::Withdrawn(id) => Some(*id),
        Advertisement::SnapshotComplete => None,
    }
}

fn session(metadata: &SessionMetadata) -> Session {
    let bytes = |text: &str| text.as_bytes().to_vec();
    let created_at = metadata.created_at.as_str().as_bytes();
    Session {
        id: metadata.session_id.bytes(),
        encoding: UNIX_BYTES,
        command: bytes(&metadata.command),
        arguments: metadata.args.iter().map(|arg| bytes(arg)).collect(),
        working_directory: bytes(metadata.cwd.as_str()),
        depth: metadata.depth.get(),
        created_at: created_at.try_into().expect("a timestamp is 24 bytes"),
        release: metadata.climon2_version.to_string(),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use climon2_core::metadata::LinuxProcessIdentity;
    use std::num::NonZeroU32;

    pub(crate) fn id(last: u8) -> SessionId {
        format!("0d5c0000-0000-4000-8000-0000000000{last:02x}")
            .parse()
            .unwrap()
    }

    /// A live session's metadata, with every field the link withholds set.
    pub(crate) fn metadata(last: u8, command: &str) -> SessionMetadata {
        SessionMetadata {
            format_version: NonZeroU32::MIN,
            session_id: id(last),
            socket_path: "/run/user/1000/climon2/s.sock".parse().unwrap(),
            daemon_pid: 4242,
            daemon_start_time: 17,
            daemon_linux_identity: Some(LinuxProcessIdentity {
                boot_id: "0d5c0000-0000-4000-8000-0000000000ee".parse().unwrap(),
                start_ticks: 7,
            }),
            command: command.to_owned(),
            args: vec!["notes.txt".to_owned(), "-n".to_owned()],
            cwd: "/home/sam".parse().unwrap(),
            depth: NonZeroU32::new(2).unwrap(),
            created_at: "2026-11-27T09:30:00.000Z".parse().unwrap(),
            climon2_version: "2.4.0".parse().unwrap(),
            daemon_origin: Some(climon2_core::metadata::SessionOrigin {
                machine_id: None,
                pid_namespace: Some(4026531836),
            }),
        }
    }

    pub(crate) fn live(last: u8, command: &str) -> Found {
        found(last, command, false)
    }

    /// A live session the probe found `controlled` or not.
    pub(crate) fn found(last: u8, command: &str, controlled: bool) -> Found {
        Found::Live(Box::new(Live {
            metadata: metadata(last, command),
            controlled,
        }))
    }

    fn advertised(advertisement: Option<Advertisement>) -> Session {
        match advertisement {
            Some(Advertisement::Session(session)) => session,
            other => panic!("a session was advertised: {other:?}"),
        }
    }

    /// ADV-02: the session's ID, command, arguments, working directory,
    /// depth, creation time and release cross, as native Unix bytes, and
    /// nothing else: no socket path, daemon process or Linux identity.
    #[test]
    fn adv_02_a_session_carries_its_listing_and_nothing_of_the_machine() {
        let mut advertiser = Advertiser::new(None);
        let session = advertised(advertiser.found(live(1, "vim")));
        assert_eq!(
            session,
            Session {
                id: [
                    0x0d, 0x5c, 0, 0, 0, 0, 0x40, 0, 0x80, 0, 0, 0, 0, 0, 0, 0x01
                ],
                encoding: 1,
                command: b"vim".to_vec(),
                arguments: vec![b"notes.txt".to_vec(), b"-n".to_vec()],
                working_directory: b"/home/sam".to_vec(),
                depth: 2,
                created_at: *b"2026-11-27T09:30:00.000Z",
                release: "2.4.0".to_owned(),
            }
        );
    }

    /// ADV-01: a session is advertised when it appears and again only when
    /// it changes; the first pass then completes the snapshot, once.
    #[test]
    fn adv_01_appearances_and_changes_are_advertised_once_each() {
        let mut advertiser = Advertiser::new(None);
        assert_eq!(advertised(advertiser.found(live(1, "vim"))).command, b"vim");
        assert_eq!(advertiser.found(live(1, "vim")), None, "unchanged");
        assert_eq!(advertiser.passed(true), [Advertisement::SnapshotComplete]);
        advertiser.found(live(1, "vim"));
        assert_eq!(advertiser.passed(true), [], "the snapshot completes once");
        assert_eq!(
            advertised(advertiser.found(live(1, "nvim"))).command,
            b"nvim"
        );
        assert_eq!(advertised(advertiser.found(live(2, "top"))).command, b"top");
    }

    /// STR-04 (#503): a session stream starts from the metadata of an
    /// advertised session, its latest; a session never advertised, the
    /// relay's own, one left unadvertised for want of room, and one
    /// withdrawn have none.
    #[test]
    fn only_an_advertised_session_has_metadata_to_open() {
        let mut advertiser = Advertiser::new(Some(id(9)));
        assert_eq!(advertiser.advertised(&id(1)), None);
        advertiser.found(live(1, "vim"));
        advertiser.found(live(1, "nvim"));
        let held = advertiser.advertised(&id(1)).unwrap();
        assert_eq!(held.metadata, metadata(1, "nvim"));
        advertiser.found(live(9, "c2 relay"));
        assert_eq!(advertiser.advertised(&id(9)), None);
        advertiser.found(Found::Stale(id(1)));
        assert_eq!(advertiser.advertised(&id(1)), None);
    }

    /// LOSS-06 (#505): a session stream starts from the latest pass's
    /// word on whether the session has a controller, though nothing that
    /// crosses the link changed, so nothing is advertised again.
    #[test]
    fn a_stream_starts_from_the_latest_passs_controller() {
        let mut advertiser = Advertiser::new(None);
        advertiser.found(found(1, "vim", true));
        assert!(advertiser.advertised(&id(1)).unwrap().controlled);
        assert_eq!(advertiser.found(found(1, "vim", false)), None);
        assert!(!advertiser.advertised(&id(1)).unwrap().controlled);
        assert_eq!(advertiser.found(found(1, "vim", true)), None);
        assert!(advertiser.advertised(&id(1)).unwrap().controlled);
    }

    /// ADV-04: only proof of staleness withdraws a session, and only one
    /// that was advertised.
    #[test]
    fn adv_04_only_a_session_proven_stale_is_withdrawn() {
        let mut advertiser = Advertiser::new(None);
        advertiser.found(live(1, "vim"));
        assert_eq!(advertiser.found(Found::Uncertain(id(1))), None);
        assert_eq!(
            advertiser.found(Found::Stale(id(2))),
            None,
            "never advertised"
        );
        assert_eq!(
            advertiser.found(Found::Stale(id(1))),
            Some(Advertisement::Withdrawn(id(1).bytes()))
        );
        assert_eq!(
            advertiser.found(Found::Stale(id(1))),
            None,
            "withdrawn once"
        );
        assert_eq!(advertised(advertiser.found(live(1, "vim"))).command, b"vim");
    }

    /// ADV-04: a session a complete pass no longer lists has ended and its
    /// metadata is gone, so it is withdrawn; an incomplete pass proves
    /// nothing, and an uncertain session is still listed.
    #[test]
    fn adv_04_a_session_a_complete_pass_no_longer_lists_is_withdrawn() {
        let mut advertiser = Advertiser::new(None);
        for last in 1..=3 {
            advertiser.found(live(last, "vim"));
        }
        assert_eq!(advertiser.passed(false), [Advertisement::SnapshotComplete]);
        advertiser.found(Found::Uncertain(id(1)));
        assert_eq!(advertiser.passed(false), [], "an incomplete pass");
        advertiser.found(Found::Uncertain(id(1)));
        advertiser.found(live(3, "vim"));
        assert_eq!(
            advertiser.passed(true),
            [Advertisement::Withdrawn(id(2).bytes())]
        );
        assert_eq!(
            advertiser.passed(true),
            [
                Advertisement::Withdrawn(id(1).bytes()),
                Advertisement::Withdrawn(id(3).bytes())
            ]
        );
    }

    /// ADV-03 (U3, X14): the session the relay runs in is never advertised.
    #[test]
    fn adv_03_the_relays_own_session_is_never_advertised() {
        let mut advertiser = Advertiser::new(Some(id(1)));
        assert_eq!(advertiser.found(live(1, "c2 relay")), None);
        assert_eq!(advertised(advertiser.found(live(2, "vim"))).command, b"vim");
    }

    /// ADV-06 (LM3, RT2): a pass that finds more live sessions than the
    /// relay may advertise counts those not served, not the relay's own;
    /// once room frees and a pass serves them, none are counted.
    #[test]
    fn adv_06_a_pass_counts_the_live_sessions_not_served() {
        let mut advertiser = Advertiser::new(Some(id(255)));
        assert_eq!(advertiser.unserved(), 0);
        for last in 0..130 {
            advertiser.found(live(last, "vim"));
        }
        advertiser.found(live(255, "c2 relay"));
        advertiser.found(Found::Uncertain(id(250)));
        advertiser.passed(true);
        assert_eq!(advertiser.unserved(), 2);
        advertiser.found(Found::Stale(id(0)));
        advertiser.found(Found::Stale(id(1)));
        for last in 2..130 {
            advertiser.found(live(last, "vim"));
        }
        advertiser.passed(true);
        assert_eq!(advertiser.unserved(), 0);
    }

    /// ADV-06: a session the link would not take as longer than the hub
    /// monitor accepts is not advertised again until it changes, is not
    /// counted as unserved, and holds no place; a held one is no longer
    /// held.
    #[test]
    fn adv_06_a_session_too_long_to_send_waits_until_it_changes() {
        let mut advertiser = Advertiser::new(None);
        advertiser.found(live(1, "vim"));
        assert!(advertiser.held().contains(&id(1).bytes()));
        advertiser.unsendable(id(1).bytes());
        assert!(advertiser.held().is_empty());
        assert_eq!(advertiser.advertised(&id(1)), None);
        assert_eq!(advertiser.found(live(1, "vim")), None, "unchanged");
        advertiser.passed(true);
        assert_eq!(advertiser.unserved(), 0);
        assert_eq!(
            advertised(advertiser.found(live(1, "nvim"))).command,
            b"nvim"
        );
        advertiser.unsendable(id(9).bytes());
        assert_eq!(advertiser.held(), BTreeSet::from([id(1).bytes()]));

        advertiser.unsendable(id(1).bytes());
        advertiser.found(Found::Stale(id(1)));
        assert_eq!(
            advertised(advertiser.found(live(1, "nvim"))).command,
            b"nvim"
        );
        advertiser.unsendable(id(1).bytes());
        advertiser.passed(true);
        assert_eq!(advertiser.found(live(1, "nvim")), None, "still listed");
        advertiser.passed(true);
        advertiser.passed(true);
        assert_eq!(
            advertised(advertiser.found(live(1, "nvim"))).command,
            b"nvim",
            "a complete pass that no longer lists it forgets it"
        );
    }

    fn session_of(last: u8, command: &str) -> Advertisement {
        Advertisement::Session(session(&metadata(last, command)))
    }

    /// ADV-06 (W17): a batch holds at most one change per session, its
    /// last, then Snapshot complete; a session that appeared and was
    /// withdrawn within the batch is never mentioned, and one the hub
    /// monitor held is withdrawn.
    #[test]
    fn adv_06_a_batch_keeps_each_sessions_last_change_only() {
        let batch = vec![
            session_of(2, "vim"),
            session_of(1, "a"),
            session_of(1, "b"),
            Advertisement::SnapshotComplete,
            session_of(1, "c"),
            session_of(3, "new"),
            Advertisement::Withdrawn(id(3).bytes()),
            Advertisement::Withdrawn(id(4).bytes()),
            Advertisement::Withdrawn(id(5).bytes()),
            session_of(5, "back"),
        ];
        let held = |id: [u8; 16]| id[15] == 4 || id[15] == 5;
        assert_eq!(
            coalesced(batch, held),
            [
                session_of(1, "c"),
                session_of(2, "vim"),
                Advertisement::Withdrawn(id(4).bytes()),
                session_of(5, "back"),
                Advertisement::SnapshotComplete,
            ]
        );
    }

    /// ADV-06 (test builds only): the hook lowers the most sessions held,
    /// and never raises it past 128; without it, or with no number, 128.
    #[cfg(feature = "test-hooks")]
    #[test]
    fn the_test_hook_only_lowers_the_most_sessions_held() {
        assert_eq!(lowered(None), 128);
        assert_eq!(lowered(Some("8")), 8);
        assert_eq!(lowered(Some("500")), 128);
        assert_eq!(lowered(Some("many")), 128);
    }

    /// ADV-06: an advertisement holding at most two sessions advertises
    /// the first two and counts the third as not served.
    #[test]
    fn an_advertisement_holds_at_most_its_most() {
        let mut advertiser = Advertiser::holding(None, 2);
        assert!(advertiser.found(live(1, "vim")).is_some());
        assert!(advertiser.found(live(2, "vim")).is_some());
        assert_eq!(advertiser.found(live(3, "vim")), None);
        advertiser.passed(true);
        assert_eq!(advertiser.unserved(), 1);
    }

    /// LM3: the first 128 sessions found are advertised; a 129th waits
    /// until one is withdrawn, and a held one still changes.
    #[test]
    fn at_most_128_sessions_are_held_at_once() {
        let mut advertiser = Advertiser::new(None);
        for last in 0..128 {
            advertised(advertiser.found(live(last, "vim")));
        }
        assert_eq!(advertiser.found(live(200, "vim")), None);
        assert_eq!(
            advertised(advertiser.found(live(127, "top"))).command,
            b"top"
        );
        advertiser.found(Found::Stale(id(0)));
        assert_eq!(
            advertised(advertiser.found(live(200, "vim"))).id,
            id(200).bytes()
        );
    }
}
