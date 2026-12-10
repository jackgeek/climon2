//! Who may link, and who is linked (#506; resolution #197, U4-15): the
//! relay's consent, decided in one place for every connection. A
//! remembered hub monitor links with no prompt while the relay accepts
//! links. One hub home is linked at a time, by up to 8 of its monitors
//! (spec #705, `home.rs`): another hub home is refused as busy, a monitor's
//! new connection supersedes its own old one, and a ninth monitor is
//! refused as relay full. The relay is linked while at least one of them
//! is. Cutting the link closes every one of them and puts the relay on
//! hold, refusing everyone until its user accepts links again. A new
//! pairing lifts a hold, replaces the current link and admits only the
//! newly paired hub home's monitors, refusing the rest as replaced, until
//! one of them has linked or the 30-second handshake deadline passes. The
//! pairing command's own first link, which it closes as "hub monitor
//! disconnected", does not end that reservation.
//!
//! Each connection is known by its number. A connection that must close
//! is given the reason by [`Authority::order`], which it asks between two
//! steps. The screen reads [`Authority::shown`]: what is linked and the
//! timestamped event lines (U13, U15). A hub monitor that dials sharing no
//! link revision with the relay is shown as incompatible until a hub
//! monitor links or pairs (#508, RT9). Forgetting a hub monitor closes its
//! link as "not paired", and each pairing and failed pairing attempt is an
//! event line (#510, RT10, RT12).

mod pairing;
mod shown;

pub(crate) use shown::{Cut, Incompatible, Linked, Lost, Open, Served, Sessions, Shown, State};

use crate::{
    counted,
    home::{self, Home},
    logs,
    repeats::Repeats,
};
use climon2_link::{
    Ended, HubClose, Link, MonitorInstance, PublicKey, RelayClose, Revisions, Time,
};
use std::{
    collections::{BTreeMap, VecDeque},
    net::SocketAddr,
    time::Duration,
};

/// How long a newly paired hub monitor has the relay to itself (U11): the
/// handshake deadline.
pub(crate) const RESERVED: Duration = Duration::from_secs(30);

/// The relay's consent and what it shows of its links.
pub(crate) struct Authority {
    consent: Consent,
    /// Connections that must close now, and why, each with the monitor
    /// instance it stated.
    orders: BTreeMap<u64, (RelayClose, MonitorInstance)>,
    /// Why every connection closes, once the relay stops or restarts.
    ending: Option<RelayClose>,
    /// The hub monitor whose link was lost, which the relay waits for
    /// until a link is established or its user acts (U19).
    lost: Option<Lost>,
    /// Where the latest failed pairing attempt since the last mint came
    /// from, unauthenticated (RT10).
    failed: Option<SocketAddr>,
    /// The latest hub monitor that could not link, sharing no link
    /// revision, until a hub monitor links or pairs.
    incompatible: Option<Incompatible>,
    /// Each event line, newest last, with when it happened in seconds
    /// since the Unix epoch.
    events: VecDeque<(u64, String)>,
    /// What each hub home was last refused for and what its monitors last
    /// broke, so that a repeat is counted rather than recorded (R9). They
    /// are counted apart: what a linked monitor breaks starts no count of
    /// refusals again (G4).
    refusals: Repeats,
    violations: Repeats,
}

/// Whether the relay accepts links, and from whom.
enum Consent {
    Accepting {
        /// The hub home linked now, with its linked monitors.
        linked: Option<Home>,
        /// A newly paired hub home, the only one admitted until then.
        reserved: Option<(PublicKey, Time)>,
    },
    /// Every remembered hub monitor is refused (U8), since its user cut
    /// this link, or since before an upgrade restart kept the hold (RT14).
    OnHold(Option<Cut>),
}

impl Consent {
    /// Accepting links, with none held and nobody reserved.
    const OPEN: Self = Self::Accepting {
        linked: None,
        reserved: None,
    };
}

impl Authority {
    /// A relay starting, on hold when `hold`: one its user starts accepts
    /// links (U9); only one restarted for an upgrade keeps a hold (RT14).
    pub(crate) fn starting(hold: bool) -> Self {
        Self {
            consent: if hold {
                Consent::OnHold(None)
            } else {
                Consent::OPEN
            },
            orders: BTreeMap::new(),
            ending: None,
            lost: None,
            failed: None,
            incompatible: None,
            events: VecDeque::new(),
            refusals: Repeats::default(),
            violations: Repeats::default(),
        }
    }

    /// The Hello of the monitor `instance` of the remembered hub home
    /// `hub` arrived at `now` on `connection`: the reason it is refused,
    /// or none, and it is a linked monitor. The checks run in the order
    /// link revision 1 gives (spec #705, R5): on hold, busy with another
    /// hub home, then the same monitor instance's older connection, which
    /// is told to close, and only then relay full.
    pub(crate) fn admit(
        &mut self,
        connection: u64,
        hub: PublicKey,
        instance: MonitorInstance,
        now: Time,
    ) -> Option<RelayClose> {
        let Consent::Accepting { linked, reserved } = &mut self.consent else {
            return Some(RelayClose::OnHold);
        };
        if let Some(reason) = refusal(linked.as_ref(), *reserved, &hub, now) {
            return Some(reason);
        }
        let Ok(superseded) = home::join(linked, hub, connection, instance) else {
            return Some(RelayClose::Full);
        };
        let closing = superseded.map(|older| (older, (RelayClose::Superseded, instance)));
        self.orders.extend(closing);
        self.lost = None;
        None
    }

    /// The linked monitor on `connection` named itself:
    /// it is shown as `linked`, and an event line at `wall` records it
    /// (U15), counting its home's linked monitors past the first (V5).
    /// Nothing rings and nothing is written into a session. The repeats
    /// of what was last recorded about its hub home are told (R9). How
    /// many of its home's monitors are linked now: none when it is not one.
    pub(crate) fn linked(&mut self, connection: u64, linked: Linked, wall: u64) -> usize {
        let named = |home: &mut Home| {
            let count = home.names(connection, &linked)?;
            Some((home.key(), home.instance_of(connection)?, count))
        };
        let Some((key, monitor, count)) = self.home().and_then(named) else {
            return 0;
        };
        self.incompatible = None;
        let told = [self.refusals.linked(&key), self.violations.linked(&key)].concat();
        let line = counted::joined(&linked, count);
        self.told(wall, &format!("{line}{told}"), &monitor);
        count
    }

    /// A monitor of the remembered hub home `hub`, named `name`, dialled
    /// from `from` and was refused at `wall` for `reason` (R6): an event
    /// line says so the first time, and again only once the reason changes
    /// or a monitor of that home has linked (R9).
    pub(crate) fn refused(
        &mut self,
        hub: &PublicKey,
        name: &str,
        from: SocketAddr,
        reason: RelayClose,
        wall: u64,
    ) {
        if let Some(told) = self.refusals.again(hub, &reason.to_string()) {
            let line = counted::refused(name, &hub.fingerprint(), from, reason);
            self.event(wall, &format!("{line}{told}"));
        }
    }

    /// The linked monitor on `connection` broke a rule of `kind` at `wall`
    /// (R6): an event line says so, recorded once while it repeats (R9).
    pub(crate) fn violated(&mut self, connection: u64, kind: &str, wall: u64) {
        let Some((key, monitor, name)) = self.named(connection) else {
            return;
        };
        if let Some(told) = self.violations.again(&key, kind) {
            let line = format!("{name} broke the protocol: {kind}{told}");
            self.told(wall, &line, &monitor);
        }
    }

    /// The hub monitor `refused` could not link at `wall`, sharing no link
    /// revision: the screen shows it, and an event line, with both lists
    /// and the machine to upgrade, records it when its list differs from
    /// the one shown, so one that redials every minute is recorded once.
    pub(crate) fn incompatible(&mut self, refused: Incompatible, wall: u64) {
        let shown = self.incompatible.as_ref().map(|shown| &shown.theirs);
        if shown != Some(&refused.theirs) {
            let ours = Revisions::published();
            let line = format!(
                "hub monitor at {} (unauthenticated) shares no link revision \
                 (relay {ours}; hub monitor {}): upgrade climon2 on {}",
                refused.from,
                refused.theirs,
                refused.upgrade(&ours)
            );
            self.event(wall, &line);
        }
        self.incompatible = Some(refused);
    }

    /// The sessions the relay serves the linked monitor on `connection`
    /// now, and those it has open.
    pub(crate) fn sessions(&mut self, connection: u64, sessions: Sessions) {
        if let Some((_, monitor)) = self.monitor(connection) {
            monitor.sessions = sessions;
        }
    }

    /// The hub home linked now, if one is.
    fn home(&mut self) -> Option<&mut Home> {
        match &mut self.consent {
            Consent::Accepting { linked, .. } => linked.as_mut(),
            Consent::OnHold(_) => None,
        }
    }

    /// The linked monitor on `connection`, with its hub home's key.
    fn monitor(&mut self, connection: u64) -> Option<(PublicKey, &mut home::Monitor)> {
        let home = self.home()?;
        Some((home.key(), home.monitor(connection)?))
    }

    /// The hub home's key, and the monitor instance and the name of its
    /// linked monitor on `connection`, if that is one.
    fn named(&mut self, connection: u64) -> Option<(PublicKey, MonitorInstance, String)> {
        let home = self.home()?;
        let monitor = home.instance_of(connection)?;
        Some((home.key(), monitor, home.name_of(connection)?))
    }

    /// Why `connection` must close now, if it must.
    pub(crate) fn order(&self, connection: u64) -> Option<RelayClose> {
        let ordered = self.orders.get(&connection).map(|(reason, _)| *reason);
        self.ending.or(ordered)
    }

    /// The link on `connection` ended as `link` says, at `wall`. If it was
    /// a linked monitor's, it is one no more and an event line says why,
    /// and how many are still linked (V5); one a newer link superseded
    /// says so. The relay waits for the hub home only once the last of its
    /// links is lost (spec #705, A9). A drop sets no hold, lifts none (U20).
    /// The name of the hub home the relay waits for from now on, if this
    /// was its last link, lost: its end is a record of its monitor's, and
    /// a link the relay had told to close left its record then (G2, G3).
    pub(crate) fn ended(
        &mut self,
        connection: u64,
        link: &Link<RelayClose, HubClose>,
        wall: u64,
    ) -> Option<String> {
        let order = self.orders.remove(&connection);
        let Some(left) = self.left(connection, link) else {
            self.superseded(order, wall);
            return None;
        };
        let why = why(link);
        logs::link_ended(&left.name, &left.instance, &why, left.still);
        let line = counted::ended(&left.name, &why, left.still);
        self.told(wall, &line, &left.instance);
        let lost = left.still == 0 && *link == Link::Ended(Ended::Lost);
        self.lost = lost.then(|| Lost {
            name: left.name,
            fingerprint: left.key.fingerprint(),
            since: wall,
        });
        self.lost.as_ref().map(|lost| lost.name.clone())
    }

    /// The linked monitor on `connection`, whose link ended as `link`
    /// says, leaves its hub home, if it is one; the relay stays reserved
    /// for a newly paired hub home as [`still_reserved`] says.
    fn left(&mut self, connection: u64, link: &Link<RelayClose, HubClose>) -> Option<home::Left> {
        let Consent::Accepting { linked, reserved } = &mut self.consent else {
            return None;
        };
        let left = home::leave(linked, connection)?;
        *reserved = reserved.filter(|(newly, _)| still_reserved(newly, &left.key, link));
        Some(left)
    }

    /// A connection that was no linked monitor's ended at `wall`, having
    /// been given `order`: one a newer link superseded is an event line,
    /// of the monitor that dialled again.
    fn superseded(&mut self, order: Option<(RelayClose, MonitorInstance)>, wall: u64) {
        if let Some((RelayClose::Superseded, monitor)) = order {
            let line = "hub monitor's link superseded by its own new connection";
            self.told(wall, line, &monitor);
        }
    }

    /// The relay's user cuts the link at `wall` (U8): it closes and the
    /// relay goes on hold. Whether there was a link to cut: an idle relay
    /// cannot be put on hold (RT11).
    pub(crate) fn cut(&mut self, wall: u64) -> bool {
        let Some(name) = self.release(RelayClose::Cut, wall) else {
            return false;
        };
        self.consent = Consent::OnHold(Some(Cut { name, at: wall }));
        self.event(
            wall,
            "on hold: refusing every hub monitor, keeping every pairing",
        );
        true
    }

    /// Every link of the hub home closes as `reason`, at `wall`: one
    /// event line says so (spec #705, A7), and then the log has one "link
    /// ended" record for each connection closed (G3). The name of the hub
    /// home that was linked, if one was.
    fn release(&mut self, reason: RelayClose, wall: u64) -> Option<String> {
        let Consent::Accepting { linked, .. } = &mut self.consent else {
            return None;
        };
        let home = linked.take()?;
        let name = home.name();
        self.orders.extend(home.orders(reason));
        self.consent = Consent::OPEN;
        self.event(wall, &format!("link to {name} ended: {reason}"));
        home.closing(&reason.to_string());
        Some(name)
    }

    /// The relay's user accepts links again at `wall` (U9). Whether the
    /// relay was on hold.
    pub(crate) fn accept(&mut self, wall: u64) -> bool {
        if !matches!(self.consent, Consent::OnHold(_)) {
            return false;
        }
        self.consent = Consent::OPEN;
        self.event(wall, "accepting links");
        true
    }

    /// The relay is stopping: every connection closes as "relay stopping".
    pub(crate) fn stop(&mut self) {
        self.ending = Some(RelayClose::Stopping);
    }

    /// The relay is restarting for an upgrade (#509): every connection
    /// closes as "restarting for an upgrade".
    pub(crate) fn restart(&mut self) {
        self.ending = Some(RelayClose::Restarting);
    }
}

/// Why a monitor of the remembered hub home `hub` is refused at `now`, if
/// it is: busy while another hub home is linked, and replaced while the
/// relay is reserved for a newly paired one.
fn refusal(
    linked: Option<&Home>,
    reserved: Option<(PublicKey, Time)>,
    hub: &PublicKey,
    now: Time,
) -> Option<RelayClose> {
    if linked.is_some_and(|home| home.key() != *hub) {
        return Some(RelayClose::Busy);
    }
    let (newly, until) = reserved?;
    (newly != *hub && now < until).then_some(RelayClose::Replaced)
}

/// Whether the relay stays reserved for the newly paired hub monitor
/// `newly` once a link of the hub monitor `key` ended as `link`: unless it
/// was `newly`'s own and ended other than as "hub monitor disconnected",
/// which is how `c2 monitor pair` closes its first link. So the pairing
/// command's link does not end the reservation; the new hub monitor's own
/// monitor linking, then ending its link, does (owner decision on #506).
fn still_reserved(newly: &PublicKey, key: &PublicKey, link: &Link<RelayClose, HubClose>) -> bool {
    newly != key || *link == Link::Ended(Ended::Closed(HubClose::Disconnected))
}

/// Why a link ended: the reason either end gave, or "link lost".
fn why(link: &Link<RelayClose, HubClose>) -> String {
    match link {
        Link::Ended(Ended::Left(reason)) => reason.to_string(),
        Link::Ended(Ended::Closed(reason)) => reason.to_string(),
        _ => "link lost".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    // The relay's consent, decided for each connection (#506). Expectations
    // come from the authority resolution (#197, U4-15), the relay interface
    // resolution (#408, RT11) and the Close page.
    use super::*;
    use climon2_core::SessionId;
    use climon2_link::HubClose;
    use std::net::Ipv4Addr;

    /// The monitor instance every hub home's one monitor states here;
    /// several monitors of one home are `home.rs`'s.
    pub(super) const ONE: MonitorInstance = MonitorInstance::from_bytes([1; 16]);

    pub(super) fn hub(byte: u8) -> PublicKey {
        PublicKey::from_bytes([byte; 32])
    }

    pub(super) fn at(seconds: u64) -> Time {
        Time::since_start(Duration::from_secs(seconds))
    }

    /// 12:00:00 UTC on some day.
    pub(super) const NOON: u64 = 20_000 * 86_400 + 12 * 3600;

    impl Authority {
        /// What the screen shows on the day of [`NOON`], in UTC.
        pub(super) fn shown(&self) -> Shown {
            self.shown_at(NOON, |_| 0)
        }
    }

    pub(super) fn shown(name: &str) -> Linked {
        Linked {
            name: name.to_owned(),
            fingerprint: format!("{name}-print"),
            address: (Ipv4Addr::new(10, 0, 0, 7), 50_123).into(),
            since: NOON,
            release: "0.0.97".into(),
        }
    }

    pub(super) fn cut() -> Cut {
        Cut {
            name: "laptop".into(),
            at: NOON,
        }
    }

    pub(super) fn lost() -> Lost {
        Lost {
            name: "laptop".into(),
            fingerprint: hub(0x11).fingerprint(),
            since: NOON,
        }
    }

    pub(super) fn session(last: u8) -> SessionId {
        format!("0d5c0000-0000-4000-8000-0000000000{last:02x}")
            .parse()
            .unwrap()
    }

    /// An authority whose connection 1 holds the link for hub monitor 0x11,
    /// named "laptop".
    pub(super) fn linked() -> Authority {
        let mut authority = Authority::starting(false);
        assert_eq!(authority.admit(1, hub(0x11), ONE, at(0)), None);
        authority.linked(1, shown("laptop"), NOON);
        authority
    }

    pub(super) fn ended(reason: RelayClose) -> Link<RelayClose, HubClose> {
        Link::Ended(Ended::Left(reason))
    }

    /// AUTH-01 (U4): a relay its user started admits a remembered hub monitor
    /// with no prompt, and shows it linked once its Hello names it.
    #[test]
    fn auth_01_a_started_relay_admits_a_remembered_hub_monitor() {
        let mut authority = Authority::starting(false);
        assert_eq!(authority.shown().state, State::Listening);
        assert_eq!(authority.admit(1, hub(0x11), ONE, at(0)), None);
        assert_eq!(authority.shown().state, State::Listening, "not named yet");
        authority.linked(1, shown("laptop"), NOON);
        assert_eq!(
            authority.shown().state,
            State::Linked(shown("laptop").into(), Sessions::default())
        );
        assert_eq!(authority.order(1), None);
        assert!(!matches!(authority.shown().state, State::OnHold(_)));
    }

    /// AUTH-02 (U6): while one hub monitor is linked another is refused as
    /// busy, and the link stays; once the link ends, the other links.
    #[test]
    fn auth_02_a_second_hub_monitor_is_refused_as_busy() {
        let mut authority = linked();
        assert_eq!(
            authority.admit(2, hub(0x22), ONE, at(1)),
            Some(RelayClose::Busy)
        );
        assert_eq!(authority.order(1), None);
        assert!(matches!(authority.shown().state, State::Linked(..)));
        authority.ended(2, &ended(RelayClose::Busy), NOON);
        assert!(matches!(authority.shown().state, State::Linked(..)));

        authority.ended(1, &Link::Ended(Ended::Lost), NOON);
        assert_eq!(authority.shown().state, State::Lost(lost()));
        assert_eq!(authority.admit(3, hub(0x22), ONE, at(2)), None);
    }

    /// U7 (LOSS-09): the linked hub monitor's new connection takes the link,
    /// and its old one is told it is superseded; the old one's end changes
    /// nothing.
    #[test]
    fn the_same_hub_monitors_new_connection_supersedes_its_old_one() {
        let mut authority = linked();
        assert_eq!(authority.admit(2, hub(0x11), ONE, at(1)), None);
        assert_eq!(authority.order(1), Some(RelayClose::Superseded));
        assert_eq!(authority.order(2), None);
        authority.linked(2, shown("laptop-2"), NOON);
        authority.ended(1, &ended(RelayClose::Superseded), NOON);
        let events = authority.shown().events;
        assert_eq!(
            events.last().unwrap(),
            "12:00:00 hub monitor's link superseded by its own new connection"
        );
        assert_eq!(authority.order(1), None, "an ended connection's order goes");
        assert_eq!(
            authority.shown().state,
            State::Linked(shown("laptop-2").into(), Sessions::default())
        );
        assert_eq!(
            authority.admit(3, hub(0x22), ONE, at(2)),
            Some(RelayClose::Busy)
        );
    }

    /// AUTH-03 (U8-9, RT11): cutting closes the link as cut and puts the
    /// relay on hold, refusing every remembered hub monitor, until its user
    /// accepts links again. An idle relay cannot be put on hold, and accepting
    /// links when not on hold does nothing.
    #[test]
    fn auth_03_a_cut_holds_the_relay_until_its_user_accepts_links() {
        let mut idle = Authority::starting(false);
        assert!(!idle.cut(NOON));
        assert_eq!(idle.shown().state, State::Listening);
        assert!(!idle.accept(NOON));
        assert!(idle.shown().events.is_empty());

        let mut authority = linked();
        assert!(authority.cut(NOON));
        assert_eq!(authority.order(1), Some(RelayClose::Cut));
        assert_eq!(authority.shown().state, State::OnHold(Some(cut())));
        assert_eq!(authority.shown().state, State::OnHold(Some(cut())));
        for (connection, key) in [(2, 0x11), (3, 0x22)] {
            let refused = authority.admit(connection, hub(key), ONE, at(1));
            assert_eq!(refused, Some(RelayClose::OnHold));
        }
        authority.ended(1, &ended(RelayClose::Cut), NOON);
        assert_eq!(
            authority.shown().state,
            State::OnHold(Some(cut())),
            "the end keeps the hold"
        );
        assert!(!authority.cut(NOON), "nothing to cut on hold");

        assert!(authority.accept(NOON));
        assert!(!matches!(authority.shown().state, State::OnHold(_)));
        assert_eq!(authority.shown().state, State::Listening);
        assert_eq!(authority.admit(4, hub(0x22), ONE, at(2)), None);
    }

    /// LOSS-09 (U19): once the linked hub monitor's link is lost the relay
    /// shows that it waits for it, until a link is established; a link
    /// that closes leaves nothing to wait for, and a new pairing ends the
    /// wait.
    #[test]
    fn loss_09_a_lost_link_is_waited_for_until_a_link_is_established() {
        let mut authority = linked();
        authority.ended(1, &Link::Ended(Ended::Lost), NOON);
        assert_eq!(authority.shown().state, State::Lost(lost()));
        authority.admit(2, hub(0x22), ONE, at(1));
        assert_eq!(authority.shown().state, State::Listening, "not named yet");
        authority.ended(2, &Link::Ended(Ended::Closed(HubClose::Stopped)), NOON);
        assert_eq!(authority.shown().state, State::Listening);

        let mut paired = linked();
        paired.ended(1, &Link::Ended(Ended::Lost), NOON);
        paired.paired(hub(0x33), "tablet", at(2), NOON);
        assert_eq!(paired.shown().state, State::Listening);
    }

    /// U20: a lost link neither sets a hold nor lifts one.
    #[test]
    fn a_lost_link_changes_no_consent() {
        let mut authority = linked();
        authority.ended(1, &Link::Ended(Ended::Lost), NOON);
        assert!(!matches!(authority.shown().state, State::OnHold(_)));
        assert_eq!(authority.admit(2, hub(0x22), ONE, at(1)), None);
    }

    /// X8, AUTH-04: a stopping relay closes every connection as "relay
    /// stopping".
    #[test]
    fn a_stopping_relay_closes_every_connection() {
        let mut authority = linked();
        authority.stop();
        assert_eq!(authority.order(1), Some(RelayClose::Stopping));
        assert_eq!(authority.order(9), Some(RelayClose::Stopping));
    }

    /// REV-08 (RT14, #509): a relay restarted for an upgrade while on hold
    /// is still on hold: it refuses every hub monitor until its user
    /// accepts links. One restarted with no hold accepts them.
    #[test]
    fn rev_08_a_relay_restarted_on_hold_stays_on_hold() {
        let mut held = Authority::starting(true);
        assert_eq!(held.shown().state, State::OnHold(None));
        assert_eq!(
            held.admit(1, hub(0x11), ONE, at(0)),
            Some(RelayClose::OnHold)
        );
        assert!(held.accept(NOON));
        assert_eq!(held.admit(2, hub(0x11), ONE, at(1)), None);

        let mut open = Authority::starting(false);
        assert_eq!(open.shown().state, State::Listening);
        assert_eq!(open.admit(1, hub(0x11), ONE, at(0)), None);
    }

    /// REV-08, AUTH-04 (#509): a relay restarting for an upgrade closes
    /// every connection as "restarting for an upgrade", over any order a
    /// connection had before.
    #[test]
    fn rev_08_a_restarting_relay_closes_every_connection() {
        let mut authority = linked();
        authority.cut(1);
        authority.restart();
        assert_eq!(authority.order(1), Some(RelayClose::Restarting));
        assert_eq!(authority.order(9), Some(RelayClose::Restarting));
    }
}
