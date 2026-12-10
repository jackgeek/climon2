//! The hub home a relay is linked with, and its linked monitors (spec #705;
//! resolution #684, A1-A4 and A9). A pairing belongs to a hub's climon2
//! home, so every monitor of that home links with it: each is a linked
//! monitor, told from the others by the monitor instance ID its Hello
//! states. A relay takes at most [`MOST`] of them. A connection that states
//! the instance of one already linked takes its place, and any other joins
//! beside the rest. The relay is linked while at least one is.
//!
//! The rules live here, on the relay's one optional hub home: a home that
//! is linked has at least one linked monitor, at most [`MOST`], and one
//! for each monitor instance.

use crate::{
    authority::{Linked, Sessions},
    counted::{self, Hub},
    logs,
};
use climon2_link::{MonitorInstance, PublicKey, RelayClose};

/// The most linked monitors of one hub home (A4): a release constant.
pub(crate) const MOST: usize = 8;

/// The hub home linked now: its key, and its linked monitors, the one that
/// joined first being first.
pub(crate) struct Home {
    key: PublicKey,
    monitors: Vec<Monitor>,
}

/// One linked monitor: the connection of one monitor of the hub home.
pub(crate) struct Monitor {
    instance: MonitorInstance,
    connection: u64,
    /// How it is shown, once its Hello has named it.
    pub(crate) shown: Option<Linked>,
    /// The sessions the relay serves it, and those it has open.
    pub(crate) sessions: Sessions,
}

impl Monitor {
    /// How it named itself and its sessions, once it has named itself.
    fn named(&self) -> Option<(&Linked, &Sessions)> {
        Some((self.shown.as_ref()?, &self.sessions))
    }
}

/// The hub home has as many linked monitors as a relay takes.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Full;

/// A linked monitor that has left its hub home.
pub(crate) struct Left {
    /// Its hub home's key.
    pub(crate) key: PublicKey,
    /// The monitor instance its Hello stated.
    pub(crate) instance: MonitorInstance,
    /// The name its Hello gave, or its home's fingerprint before that.
    pub(crate) name: String,
    /// How many of its home's monitors are still linked: none when it was
    /// the last, so that the relay is linked no more.
    pub(crate) still: usize,
}

/// The monitor `instance` of the hub home `hub` links on `connection`, and
/// `linked` is that home from then on. The connection it supersedes, when
/// that monitor instance was linked already; otherwise it joins beside the
/// home's other linked monitors, unless the home is full. Superseding comes
/// first, so a monitor that redials its own connection is never refused as
/// one too many (R5). The superseded connection's end is logged as that
/// monitor's, which is still linked (`logs.rs`).
pub(crate) fn join(
    linked: &mut Option<Home>,
    hub: PublicKey,
    connection: u64,
    instance: MonitorInstance,
) -> Result<Option<u64>, Full> {
    let home = linked.get_or_insert_with(|| Home {
        key: hub,
        monitors: Vec::new(),
    });
    let older = home
        .monitors
        .iter()
        .position(|each| each.instance == instance);
    if older.is_none() && home.monitors.len() >= MOST {
        return Err(Full);
    }
    let name = older.map(|at| home.named(at));
    let superseded = older.map(|at| home.monitors.remove(at).connection);
    home.monitors.push(Monitor {
        instance,
        connection,
        shown: None,
        sessions: Sessions::default(),
    });
    if let Some(name) = name {
        let why = RelayClose::Superseded.to_string();
        logs::link_ended(&name, &instance, &why, home.monitors.len());
    }
    Ok(superseded)
}

/// The linked monitor on `connection` leaves the hub home in `linked`, if
/// it is one of its monitors. No home is linked once its last one left.
pub(crate) fn leave(linked: &mut Option<Home>, connection: u64) -> Option<Left> {
    let home = linked.as_mut()?;
    let at = home.at(connection)?;
    let left = Left {
        key: home.key,
        instance: home.monitors[at].instance,
        name: home.named(at),
        still: home.monitors.len() - 1,
    };
    home.monitors.remove(at);
    if left.still == 0 {
        *linked = None;
    }
    Some(left)
}

impl Home {
    /// The hub home's key.
    pub(crate) fn key(&self) -> PublicKey {
        self.key
    }

    fn at(&self, connection: u64) -> Option<usize> {
        let on = |each: &Monitor| each.connection == connection;
        self.monitors.iter().position(on)
    }

    /// The linked monitor on `connection`, if it is one of this home's.
    pub(crate) fn monitor(&mut self, connection: u64) -> Option<&mut Monitor> {
        let at = self.at(connection)?;
        self.monitors.get_mut(at)
    }

    /// The linked monitor on `connection` named itself as `linked`, if it
    /// is one of this home's: how many of the home's monitors have named
    /// themselves now, which is how many the screen counts.
    pub(crate) fn names(&mut self, connection: u64, linked: &Linked) -> Option<usize> {
        self.monitor(connection)?.shown = Some(linked.clone());
        let named = self.monitors.iter().filter_map(Monitor::named);
        Some(named.count())
    }

    /// The name the Hello of the linked monitor on `connection` gave, or
    /// the home's fingerprint before that, if it is one of this home's.
    pub(crate) fn name_of(&self, connection: u64) -> Option<String> {
        self.at(connection).map(|at| self.named(at))
    }

    fn named(&self, at: usize) -> String {
        let shown = self.monitors[at].shown.as_ref();
        shown.map_or_else(|| self.key.fingerprint(), |shown| shown.name.clone())
    }

    /// The monitor instance the linked monitor on `connection` stated, if
    /// it is one of this home's.
    pub(crate) fn instance_of(&self, connection: u64) -> Option<MonitorInstance> {
        self.at(connection).map(|at| self.monitors[at].instance)
    }

    /// Every linked monitor's connection, told to close for `reason`, with
    /// the monitor instance it stated.
    pub(crate) fn orders(
        &self,
        reason: RelayClose,
    ) -> impl Iterator<Item = (u64, (RelayClose, MonitorInstance))> + '_ {
        let order = move |each: &Monitor| (each.connection, (reason, each.instance));
        self.monitors.iter().map(order)
    }

    /// Every link of the home closes for `why`: one "link ended" record
    /// for each, the first to join first, each counting those after it as
    /// still linked (G3).
    pub(crate) fn closing(&self, why: &str) {
        let name = self.name();
        for (at, each) in self.monitors.iter().enumerate() {
            let still = self.monitors.len() - 1 - at;
            logs::link_ended(&name, &each.instance, why, still);
        }
    }

    /// What the screen shows of the home, which it counts and never tells
    /// one monitor of from another (`counted.rs`): its linked monitors
    /// that have named themselves, as one hub, and the sessions of them
    /// all. Nothing before any of them has named itself.
    pub(crate) fn shown(&self) -> Option<(Hub, Sessions)> {
        let named = self.monitors.iter().filter_map(Monitor::named);
        counted::gather(named)
    }

    /// The name the home is called by: the one it is shown by, or its
    /// fingerprint before any of its monitors has named itself.
    pub(crate) fn name(&self) -> String {
        self.shown()
            .map_or_else(|| self.key.fingerprint(), |(hub, _)| hub.name.clone())
    }
}

#[cfg(test)]
mod tests {
    // Several monitors of one hub home, through the relay's consent (#708).
    // Expectations come from the relay admission resolution (#684, A1-A11)
    // and the link revision 1 resolution (#687, R5-R7).
    use super::*;
    use crate::authority::{Authority, Cut, Lost, Open, State};
    use climon2_link::{Ended, HubClose, Link, RelayClose, Time};
    use std::{net::Ipv4Addr, time::Duration};

    /// 12:00:00 UTC on some day.
    const NOON: u64 = 20_000 * 86_400 + 12 * 3600;

    fn hub(byte: u8) -> PublicKey {
        PublicKey::from_bytes([byte; 32])
    }

    fn instance(byte: u8) -> MonitorInstance {
        MonitorInstance::from_bytes([byte; 16])
    }

    fn at(seconds: u64) -> Time {
        Time::since_start(Duration::from_secs(seconds))
    }

    fn shown(name: &str) -> Linked {
        Linked {
            name: name.to_owned(),
            fingerprint: format!("{name}-print"),
            address: (Ipv4Addr::new(10, 0, 0, 7), 50_123).into(),
            since: NOON,
            release: "0.0.97".into(),
        }
    }

    fn state(authority: &Authority) -> State {
        authority.shown_at(NOON, |_| 0).state
    }

    /// The name the linked hub home is shown by, and how many of its
    /// monitors the screen counts.
    fn counted(authority: &Authority) -> (String, usize) {
        let State::Linked(hub, _) = state(authority) else {
            panic!("no hub home is linked");
        };
        (hub.name.clone(), hub.monitors())
    }

    fn events(authority: &Authority) -> Vec<String> {
        authority.shown_at(NOON, |_| 0).events
    }

    /// An authority with `count` monitors of the hub home 0x11 linked: the
    /// monitor instance `n` on connection `n`, named "laptop", from 1.
    fn linked(count: u8) -> Authority {
        let mut authority = Authority::starting(false);
        for each in 1..=count {
            let admitted = authority.admit(each.into(), hub(0x11), instance(each), at(0));
            assert_eq!(admitted, None, "{each}");
            authority.linked(each.into(), shown("laptop"), NOON);
        }
        authority
    }

    const LOST: Link<RelayClose, HubClose> = Link::Ended(Ended::Lost);

    fn closed(reason: HubClose) -> Link<RelayClose, HubClose> {
        Link::Ended(Ended::Closed(reason))
    }

    /// HOME-04 (A2): a connection that states another monitor instance of
    /// the linked hub home joins it, and the first one's link stays; one
    /// that states an instance already linked supersedes that instance's
    /// connection and no other.
    #[test]
    fn home_04_another_instance_joins_and_the_same_one_supersedes() {
        let mut authority = linked(2);
        assert_eq!((authority.order(1), authority.order(2)), (None, None));

        assert_eq!(authority.admit(3, hub(0x11), instance(2), at(1)), None);
        assert_eq!(authority.order(2), Some(RelayClose::Superseded));
        assert_eq!((authority.order(1), authority.order(3)), (None, None));
        authority.ended(2, &Link::Ended(Ended::Left(RelayClose::Superseded)), NOON);
        assert_eq!(
            events(&authority).last().unwrap(),
            "12:00:00 hub monitor's link superseded by its own new connection"
        );
        assert!(matches!(state(&authority), State::Linked(..)));
    }

    /// HOME-04 (A4, R5, R6): a hub home has at most 8 linked monitors. A
    /// ninth is refused as relay full and changes nothing; with 8 linked, a
    /// monitor that redials supersedes its own connection and is not
    /// refused; once one leaves, the ninth links.
    #[test]
    fn home_04_a_ninth_monitor_is_refused_as_full_until_one_leaves() {
        assert_eq!(MOST, 8);
        let mut authority = linked(8);
        let ninth = |authority: &mut Authority, connection| {
            authority.admit(connection, hub(0x11), instance(9), at(1))
        };
        assert_eq!(ninth(&mut authority, 9), Some(RelayClose::Full));
        for each in 1..=8 {
            assert_eq!(authority.order(each), None, "{each}");
        }
        authority.ended(9, &Link::Ended(Ended::Left(RelayClose::Full)), NOON);
        assert_eq!(events(&authority).len(), 8, "a refusal ends no link");

        assert_eq!(authority.admit(10, hub(0x11), instance(3), at(2)), None);
        assert_eq!(authority.order(3), Some(RelayClose::Superseded));
        assert_eq!(ninth(&mut authority, 11), Some(RelayClose::Full), "still 8");

        authority.ended(5, &closed(HubClose::Stopped), NOON);
        assert_eq!(ninth(&mut authority, 12), None);
        let tenth = authority.admit(13, hub(0x11), instance(10), at(3));
        assert_eq!(tenth, Some(RelayClose::Full));
    }

    /// HOME-04 (R5): the checks run in order. On hold comes before busy,
    /// busy and a new pairing's reservation before superseding, and
    /// superseding before relay full.
    #[test]
    fn home_04_the_checks_run_on_hold_busy_supersede_then_full() {
        let mut busy = linked(8);
        let other = busy.admit(9, hub(0x22), instance(1), at(1));
        assert_eq!(other, Some(RelayClose::Busy), "busy, though full");
        assert_eq!(busy.order(1), None, "another home's instance 1");

        let mut held = linked(8);
        assert!(held.cut(NOON));
        for (home, monitor) in [(0x11, 1), (0x11, 9), (0x22, 1)] {
            let refused = held.admit(20, hub(home), instance(monitor), at(1));
            assert_eq!(refused, Some(RelayClose::OnHold), "{home:x} {monitor}");
        }

        let mut replaced = linked(1);
        replaced.paired(hub(0x33), "tablet", at(10), NOON);
        let displaced = replaced.admit(2, hub(0x11), instance(1), at(11));
        assert_eq!(displaced, Some(RelayClose::Replaced));
    }

    /// A9: the relay is linked while at least one monitor of the hub home
    /// is. A linked monitor that ends while others remain leaves an event
    /// line and nothing else; the relay waits for the hub home only once
    /// the last link is lost.
    #[test]
    fn a_relay_is_linked_until_its_last_linked_monitor_ends() {
        let mut authority = Authority::starting(false);
        authority.admit(1, hub(0x11), instance(1), at(0));
        authority.admit(2, hub(0x11), instance(2), at(0));
        assert_eq!(state(&authority), State::Listening, "none named yet");
        authority.linked(2, shown("second"), NOON);
        let linked_as = |name| State::Linked(shown(name).into(), Sessions::default());
        assert_eq!(state(&authority), linked_as("second"));
        authority.linked(1, shown("first"), NOON);
        assert_eq!(counted(&authority), ("first".into(), 2), "it joined first");

        authority.ended(1, &LOST, NOON + 1);
        assert_eq!(state(&authority), linked_as("second"), "one is left");
        assert_eq!(
            events(&authority).last().unwrap(),
            "12:00:01 a link to first ended: link lost · 1 monitor still linked"
        );
        authority.ended(2, &LOST, NOON + 2);
        let lost = Lost {
            name: "second".into(),
            fingerprint: hub(0x11).fingerprint(),
            since: NOON + 2,
        };
        assert_eq!(state(&authority), State::Lost(lost));

        let mut closing = linked(2);
        closing.ended(1, &LOST, NOON);
        closing.ended(2, &closed(HubClose::Stopped), NOON);
        assert_eq!(state(&closing), State::Listening, "the last one closed");
        let other = closing.admit(3, hub(0x22), instance(1), at(1));
        assert_eq!(other, None, "nobody is linked");
    }

    /// HOME-06 (A7): a cut, a forget and a replacing new pairing each close
    /// every connection of the hub home with the reason they carry, as one
    /// act: one event line, and the connections' own ends add none.
    #[test]
    fn home_06_an_act_on_the_hub_home_closes_every_connection() {
        type Act = fn(&mut Authority);
        let acts: [(Act, RelayClose, &str); 3] = [
            (
                |authority| assert!(authority.cut(NOON)),
                RelayClose::Cut,
                "12:00:00 link to laptop ended: cut by the relay's user",
            ),
            (
                |authority| authority.forget(&hub(0x11), "laptop", NOON),
                RelayClose::NotPaired,
                "12:00:00 link to laptop ended: not paired",
            ),
            (
                |authority| authority.paired(hub(0x33), "tablet", at(5), NOON),
                RelayClose::Replaced,
                "12:00:00 link to laptop ended: replaced by a newly paired hub monitor",
            ),
        ];
        for (act, reason, line) in acts {
            let mut authority = linked(3);
            act(&mut authority);
            for each in 1..=3 {
                assert_eq!(authority.order(each), Some(reason), "{reason:?} {each}");
            }
            assert_eq!(authority.order(4), None, "{reason:?}");
            assert!(
                !matches!(state(&authority), State::Linked(..)),
                "{reason:?}"
            );
            let before = events(&authority);
            let ended = before.iter().filter(|event| event.contains(" ended: "));
            assert_eq!(ended.collect::<Vec<_>>(), [line], "{reason:?}");
            for each in 1..=3 {
                authority.ended(each, &Link::Ended(Ended::Left(reason)), NOON);
            }
            assert_eq!(events(&authority), before, "{reason:?}");
        }

        let mut held = linked(3);
        held.cut(NOON);
        let cut = Cut {
            name: "laptop".into(),
            at: NOON,
        };
        assert_eq!(state(&held), State::OnHold(Some(cut)));
        let mut another = linked(3);
        another.forget(&hub(0x22), "desk", NOON);
        assert_eq!(another.order(1), None, "another hub home's forgetting");
    }

    /// HOME-06 (A8): another hub home is refused as busy while at least
    /// one connection is up. A new pairing's reservation admits every
    /// monitor of the newly paired home and nobody else, and the pairing
    /// command's own first link does not end it.
    #[test]
    fn home_06_another_hub_home_is_busy_and_a_reservation_admits_one_home() {
        let mut authority = linked(2);
        let other = |authority: &mut Authority, connection, now| {
            authority.admit(connection, hub(0x22), instance(1), at(now))
        };
        assert_eq!(other(&mut authority, 3, 1), Some(RelayClose::Busy));
        authority.ended(1, &closed(HubClose::Stopped), NOON);
        assert_eq!(
            other(&mut authority, 4, 1),
            Some(RelayClose::Busy),
            "one up"
        );
        authority.ended(2, &closed(HubClose::Stopped), NOON);
        assert_eq!(other(&mut authority, 5, 1), None, "none up");

        let mut reserved = linked(2);
        reserved.paired(hub(0x33), "tablet", at(10), NOON);
        let displaced = reserved.admit(3, hub(0x11), instance(1), at(11));
        assert_eq!(displaced, Some(RelayClose::Replaced), "nobody else");
        for each in 1..=3 {
            let newly = reserved.admit(10 + u64::from(each), hub(0x33), instance(each), at(12));
            assert_eq!(newly, None, "every monitor of the newly paired home");
        }
        let displaced = reserved.admit(4, hub(0x11), instance(1), at(13));
        assert_eq!(displaced, Some(RelayClose::Busy), "its monitors are linked");
        for each in 11..=13 {
            reserved.ended(each, &closed(HubClose::Disconnected), NOON);
        }
        let displaced = reserved.admit(5, hub(0x11), instance(1), at(14));
        assert_eq!(displaced, Some(RelayClose::Replaced), "still reserved");
        let displaced = reserved.admit(6, hub(0x11), instance(1), at(40));
        assert_eq!(displaced, None, "30 seconds passed");
    }

    /// A10: what one linked monitor does is its own. Its sessions and its
    /// violation are recorded against its connection, another connection's
    /// are not its, and a connection that is no linked monitor's records
    /// nothing.
    #[test]
    fn each_linked_monitor_is_told_from_the_others_by_its_connection() {
        let mut authority = Authority::starting(false);
        authority.admit(1, hub(0x11), instance(1), at(0));
        authority.admit(2, hub(0x11), instance(2), at(0));
        authority.linked(1, shown("first"), NOON);
        let open = Sessions {
            open: vec![Open {
                id: "0d5c0000-0000-4000-8000-000000000001".parse().unwrap(),
                controls: true,
            }],
            ..Sessions::default()
        };
        authority.sessions(2, open.clone());
        let first = State::Linked(shown("first").into(), Sessions::default());
        assert_eq!(state(&authority), first, "the second one's sessions");
        authority.sessions(1, open.clone());
        assert_eq!(
            state(&authority),
            State::Linked(shown("first").into(), open)
        );

        authority.violated(3, "stream violation", NOON + 1);
        authority.violated(2, "stream violation", NOON + 1);
        let print = hub(0x11).fingerprint();
        assert_eq!(
            events(&authority)[1..],
            [format!(
                "12:00:01 {print} broke the protocol: stream violation"
            )],
            "the second has not named itself"
        );
        assert_eq!(authority.order(1), None, "a violation closes its own link");
        authority.ended(2, &closed(HubClose::ProtocolViolation), NOON + 2);
        assert_eq!(
            events(&authority).last().unwrap(),
            &format!(
                "12:00:02 a link to {print} ended: protocol violation · 1 monitor still linked"
            )
        );
        assert!(matches!(state(&authority), State::Linked(..)));
    }

    /// A9 at the screen: the relay shows the sessions of every linked
    /// monitor. When the monitor that joined first leaves while another
    /// stays, the relay is still linked, names its hub as a monitor that is
    /// still linked named it, and shows that monitor's sessions, never
    /// those of the one that left.
    #[test]
    fn the_screen_shows_a_monitor_still_linked_once_the_first_one_leaves() {
        let mut authority = Authority::starting(false);
        authority.admit(1, hub(0x11), instance(1), at(0));
        authority.admit(2, hub(0x11), instance(2), at(0));
        authority.linked(1, shown("first"), NOON);
        authority.linked(2, shown("second"), NOON);
        let open = |last: u8, controls| Sessions {
            open: vec![Open {
                id: format!("0d5c0000-0000-4000-8000-00000000000{last}")
                    .parse()
                    .unwrap(),
                controls,
            }],
            ..Sessions::default()
        };
        authority.sessions(1, open(1, true));
        authority.sessions(2, open(2, false));
        assert_eq!(counted(&authority), ("first".into(), 2));
        let State::Linked(_, both) = state(&authority) else {
            unreachable!()
        };
        let mut all = open(1, true);
        all.open.extend(open(2, false).open);
        assert_eq!(both, all, "of both");

        authority.ended(1, &closed(HubClose::Stopped), NOON + 1);
        let second = State::Linked(shown("second").into(), open(2, false));
        assert_eq!(state(&authority), second, "the one still linked");
        authority.ended(2, &LOST, NOON + 2);
        assert!(matches!(state(&authority), State::Lost(_)));
    }

    /// A hub home is called by the name its first named monitor gave, and
    /// by its fingerprint before any has; no hub home is linked once its
    /// last monitor left, and a connection that is none of its monitors
    /// leaves nothing.
    #[test]
    fn a_hub_home_is_named_by_its_monitors_and_gone_with_the_last() {
        let mut linked = None;
        assert_eq!(join(&mut linked, hub(0x11), 1, instance(1)), Ok(None));
        assert_eq!(join(&mut linked, hub(0x11), 2, instance(2)), Ok(None));
        let home = linked.as_mut().unwrap();
        assert_eq!(home.key(), hub(0x11));
        assert_eq!(home.name(), hub(0x11).fingerprint());
        assert_eq!(home.name_of(2), Some(hub(0x11).fingerprint()));
        assert_eq!(home.name_of(3), None);
        assert!(home.monitor(3).is_none());
        home.monitor(2).unwrap().shown = Some(shown("second"));
        assert_eq!(home.name(), "second");
        assert_eq!(home.name_of(2).as_deref(), Some("second"));
        let orders: Vec<_> = home.orders(RelayClose::Cut).collect();
        let cut = |monitor| (RelayClose::Cut, instance(monitor));
        assert_eq!(orders, [(1, cut(1)), (2, cut(2))]);
        assert_eq!(home.instance_of(2), Some(instance(2)));
        assert_eq!(home.instance_of(3), None);

        assert!(leave(&mut linked, 3).is_none());
        let left = leave(&mut linked, 2).unwrap();
        let (key, name, still) = (left.key, left.name.as_str(), left.still);
        assert_eq!((key, name, still), (hub(0x11), "second", 1));
        assert_eq!(left.instance, instance(2));
        assert_eq!(join(&mut linked, hub(0x11), 4, instance(1)), Ok(Some(1)));
        let left = leave(&mut linked, 4).unwrap();
        assert_eq!((left.name, left.still), (hub(0x11).fingerprint(), 0));
        assert!(linked.is_none());
        assert!(leave(&mut linked, 4).is_none());
    }

    /// HOME-07 (V5, V8): the first monitor's link is an event line as a
    /// link always was. Each further one says how many monitors are linked
    /// now, and each link that ends how many still are, never which. The
    /// last one's end reads as a link's end always did, and only then does
    /// the relay wait for its hub (V1, A9).
    #[test]
    fn home_07_event_lines_count_the_linked_monitors_and_name_none() {
        let mut authority = linked(3);
        let joined = "laptop linked from 10.0.0.7:50123 (unauthenticated)";
        assert_eq!(
            events(&authority),
            [
                "12:00:00 linked to laptop laptop-print from 10.0.0.7:50123".to_owned(),
                format!("12:00:00 {joined} · 2 monitors linked"),
                format!("12:00:00 {joined} · 3 monitors linked"),
            ]
        );
        assert_eq!(counted(&authority), ("laptop".into(), 3));

        authority.ended(2, &closed(HubClose::Stopped), NOON + 1);
        authority.ended(1, &LOST, NOON + 2);
        assert_eq!(counted(&authority), ("laptop".into(), 1), "still linked");
        authority.ended(3, &LOST, NOON + 3);
        assert_eq!(
            events(&authority)[3..],
            [
                "12:00:01 a link to laptop ended: hub monitor stopped · 2 monitors still linked",
                "12:00:02 a link to laptop ended: link lost · 1 monitor still linked",
                "12:00:03 link to laptop ended: link lost",
            ]
        );
        assert!(matches!(state(&authority), State::Lost(_)));
    }

    /// HOME-07 (V5): a monitor that supersedes its own connection is one
    /// monitor still, so its line counts as many as before. A ninth
    /// monitor's refusal says where it dialled from and that 8 are linked,
    /// once while it repeats, and its repeats are told when a monitor of
    /// the hub home next links.
    #[test]
    fn home_07_a_redial_counts_one_monitor_and_a_ninth_is_refused_with_its_address() {
        let mut authority = linked(8);
        let from = (Ipv4Addr::new(10, 0, 0, 9), 40_388).into();
        for second in 1..=3 {
            assert_eq!(
                authority.admit(9, hub(0x11), instance(9), at(second)),
                Some(RelayClose::Full)
            );
            authority.refused(&hub(0x11), "laptop", from, RelayClose::Full, NOON + second);
        }
        assert_eq!(authority.admit(10, hub(0x11), instance(3), at(4)), None);
        authority.linked(10, shown("laptop"), NOON + 4);
        assert_eq!(
            events(&authority)[8..],
            [
                "12:00:01 refused laptop from 10.0.0.9:40388 (unauthenticated): \
                 relay full, 8 monitors linked",
                "12:00:04 laptop linked from 10.0.0.7:50123 (unauthenticated) · \
                 8 monitors linked (relay full 2 more times before)",
            ]
        );
        assert_eq!(counted(&authority), ("laptop".into(), 8));
    }
}
