//! A hub home as the relay's screen counts it (spec #705; resolution #688,
//! V1-V8). The screen shows one hub, however many of its monitors are
//! linked: it says how many there are and never tells one from another.
//! With one linked monitor every text is the one a relay showed before it
//! took several. With more, the status bar, the remembered pane, the event
//! lines and the stop box give the count, the detail row says how many
//! hosts they connect from, and a session's mark says how many of them
//! have it open.
//!
//! What is counted is worked out here, from each linked monitor as its own
//! connection reported it, and so is every text that changes with the
//! count. No monitor's number, name of its own or instance ID is in any of
//! them (V8).

use crate::{
    authority::{Linked, Open, Sessions},
    home,
};
use climon2_core::SessionId;
use climon2_link::RelayClose;
use std::{
    net::{IpAddr, SocketAddr},
    ops::Deref,
};

/// The hub home linked now, as the screen shows it: its monitor that has
/// been linked longest, which it reads as, and the host each of its other
/// linked monitors connects from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Hub {
    longest: Linked,
    others: Vec<IpAddr>,
}

/// A hub home with one linked monitor.
impl From<Linked> for Hub {
    fn from(longest: Linked) -> Self {
        Self {
            longest,
            others: Vec::new(),
        }
    }
}

/// The hub home reads as its monitor that has been linked longest: its
/// name, its fingerprint, since when and its release (V2).
impl Deref for Hub {
    type Target = Linked;

    fn deref(&self) -> &Linked {
        &self.longest
    }
}

impl Hub {
    /// How many of the hub home's monitors are linked.
    pub(crate) fn monitors(&self) -> usize {
        self.others.len() + 1
    }

    /// What follows the hub home's name where it is said to be linked
    /// (V1, V4): how many monitors are, while more than one is.
    pub(crate) fn count(&self) -> String {
        match self.monitors() {
            1 => String::new(),
            monitors => format!(" · {monitors} monitors"),
        }
    }

    /// Where the hub home's links come from (V2): the one linked monitor's
    /// address; with more, their host when they all connect from one, and
    /// otherwise how many hosts they connect from.
    pub(crate) fn whence(&self) -> String {
        if self.others.is_empty() {
            return self.longest.address.to_string();
        }
        match self.hosts() {
            1 => self.longest.address.ip().to_string(),
            hosts => format!("{hosts} addresses"),
        }
    }

    /// How many hosts the hub home's linked monitors connect from.
    fn hosts(&self) -> usize {
        let mut hosts = vec![self.longest.address.ip()];
        for other in &self.others {
            if !hosts.contains(other) {
                hosts.push(*other);
            }
        }
        hosts.len()
    }
}

#[cfg(test)]
impl Hub {
    /// The hub home whose linked monitors named themselves as `monitors`.
    pub(crate) fn of(monitors: &[Linked]) -> Self {
        let nothing = Sessions::default();
        let (hub, _) = gather(monitors.iter().map(|each| (each, &nothing))).expect("a monitor");
        hub
    }
}

/// The hub home whose linked monitors are `monitors`, each as it named
/// itself and with the sessions it is served and has open, and the
/// sessions of them all: none while no monitor has named itself.
///
/// The home reads as the monitor linked longest, the earliest of those
/// that linked in the same second. Every session any of them is served is
/// served, once; a session is open once for each monitor that has it open;
/// and as many sessions are not served as the monitor with the most.
pub(crate) fn gather<'a>(
    monitors: impl Iterator<Item = (&'a Linked, &'a Sessions)>,
) -> Option<(Hub, Sessions)> {
    let monitors: Vec<_> = monitors.collect();
    let longest = (0..monitors.len()).min_by_key(|at| monitors[*at].0.since)?;
    let others = (0..monitors.len()).filter(|at| *at != longest);
    let hub = Hub {
        longest: monitors[longest].0.clone(),
        others: others.map(|at| monitors[at].0.address.ip()).collect(),
    };
    Some((hub, sessions(monitors.iter().map(|each| each.1))))
}

/// The sessions of every linked monitor, each having `each`.
fn sessions<'a>(each: impl Iterator<Item = &'a Sessions>) -> Sessions {
    let mut all = Sessions::default();
    for sessions in each {
        let known = |id: &SessionId| all.served.iter().any(|known| known.id == *id);
        let new: Vec<_> = sessions
            .served
            .iter()
            .filter(|served| !known(&served.id))
            .collect();
        all.served.extend(new.into_iter().cloned());
        all.open.extend(sessions.open.iter().cloned());
        all.unserved = all.unserved.max(sessions.unserved);
    }
    all
}

/// How many sessions of `open` are open and not controlled, and how many
/// are controlled (V3): a session several monitors have open is one
/// session, controlled when any of them controls it.
pub(crate) fn watched(open: &[Open]) -> (usize, usize) {
    let mut sessions: Vec<&SessionId> = Vec::new();
    for each in open {
        if !sessions.contains(&&each.id) {
            sessions.push(&each.id);
        }
    }
    let controls = |id: &&SessionId| open.iter().any(|each| each.id == **id && each.controls);
    let controlled = sessions.iter().filter(|id| controls(id)).count();
    (sessions.len() - controlled, controlled)
}

/// How the session `id` is marked in the sessions pane of a hub home with
/// `monitors` linked monitors, which have `open` open (V3): `◆` when any
/// controls it, otherwise `◇` when any has it open. With several linked
/// monitors a digit straight after the mark says how many have it open,
/// when more than one does, and a space keeps its place otherwise.
pub(crate) fn mark(open: &[Open], id: &SessionId, monitors: usize) -> String {
    let have: Vec<_> = open.iter().filter(|each| each.id == *id).collect();
    let controlled = have.iter().any(|each| each.controls);
    let mark = [" ", "◇", "◆"][usize::from(!have.is_empty()) + usize::from(controlled)];
    format!("{mark}{}", digit(have.len(), monitors))
}

/// What follows the mark of a session that `have` of a hub home's
/// `monitors` linked monitors have open.
fn digit(have: usize, monitors: usize) -> String {
    if monitors == 1 {
        return String::new();
    }
    if have > 1 {
        return have.to_string();
    }
    " ".to_owned()
}

/// A number of monitors, in words: `1 monitor`, `2 monitors`.
fn monitors(count: usize) -> String {
    let plural = ["s", ""][usize::from(count == 1)];
    format!("{count} monitor{plural}")
}

/// The event line of a monitor that linked as `linked`, its hub home now
/// having `count` linked monitors (V5).
pub(crate) fn joined(linked: &Linked, count: usize) -> String {
    let Linked {
        name,
        fingerprint,
        address,
        ..
    } = linked;
    if count == 1 {
        return format!("linked to {name} {fingerprint} from {address}");
    }
    format!(
        "{name} linked from {address} (unauthenticated) · {} linked",
        monitors(count)
    )
}

/// The event line of a link to the hub home called `name` that ended for
/// `why`, `still` of the home's monitors being linked after it (V5).
pub(crate) fn ended(name: &str, why: &str, still: usize) -> String {
    if still == 0 {
        return format!("link to {name} ended: {why}");
    }
    format!(
        "a link to {name} ended: {why} · {} still linked",
        monitors(still)
    )
}

/// The event line of a monitor of the remembered hub home called `name`,
/// whose key has `fingerprint`, that dialled from `from` and was refused
/// for `reason` (V5): one too many says where it dialled from, and how
/// many monitors a relay takes.
pub(crate) fn refused(
    name: &str,
    fingerprint: &str,
    from: SocketAddr,
    reason: RelayClose,
) -> String {
    if reason == RelayClose::Full {
        let most = home::MOST;
        return format!(
            "refused {name} from {from} (unauthenticated): {reason}, {most} monitors linked"
        );
    }
    format!("refused {name} {fingerprint}: {reason}")
}

/// What the stop box says of the linked hub home `hub` (V6): that it is
/// linked, and by how many monitors when by more than one; then what
/// stopping does to its links.
pub(crate) fn stopping(hub: &Hub) -> [String; 2] {
    let name = &hub.name;
    match hub.monitors() {
        1 => [format!("{name} is linked."), STOPPING.to_owned()],
        monitors => [
            format!("{name} is linked by {monitors} monitors."),
            "Sessions keep running, and every link closes.".to_owned(),
        ],
    }
}

/// What stopping does, as the stop box says it of one link or of none.
pub(crate) const STOPPING: &str = "Sessions keep running, and the link closes.";

#[cfg(test)]
mod tests {
    // HOME-07 (spec #705): what the relay's screen counts. Expectations
    // come from the dashboard resolution (#688, V1-V8) and its prototype,
    // variant A.
    use super::*;
    use crate::authority::Served;

    /// 12:00:00 UTC on some day.
    const NOON: u64 = 20_000 * 86_400 + 12 * 3600;

    fn id(last: u8) -> SessionId {
        format!("0d5c0000-0000-4000-8000-0000000000{last:02x}")
            .parse()
            .unwrap()
    }

    /// A monitor of the hub home "laptop" linked since `since`, from the
    /// host 10.0.0.`host` and the port 50000 + `host`.
    fn linked(host: u8, since: u64) -> Linked {
        Linked {
            name: "laptop".into(),
            fingerprint: "630d:cd29".into(),
            address: ([10, 0, 0, host], 50_000 + u16::from(host)).into(),
            since,
            release: format!("0.0.{host}"),
        }
    }

    fn hub(monitors: &[Linked]) -> Hub {
        Hub::of(monitors)
    }

    fn open(last: u8, controls: bool) -> Open {
        Open {
            id: id(last),
            controls,
        }
    }

    fn served(last: u8) -> Served {
        Served {
            id: id(last),
            command: format!("program-{last}"),
        }
    }

    /// HOME-07 (V1, V2, V4): a hub home with one linked monitor counts
    /// nothing and shows that monitor's address, as a relay always has.
    /// With more it says how many, and reads as the one linked longest.
    #[test]
    fn home_07_a_hub_home_reads_as_its_monitor_linked_longest_and_counts_them() {
        assert!(gather(std::iter::empty()).is_none());
        let one = hub(&[linked(7, NOON)]);
        assert_eq!(one, Hub::from(linked(7, NOON)));
        assert_eq!((one.monitors(), one.count()), (1, String::new()));
        assert_eq!(one.whence(), "10.0.0.7:50007");

        let three = hub(&[linked(7, NOON), linked(8, NOON - 60), linked(9, NOON - 60)]);
        assert_eq!(three.monitors(), 3);
        assert_eq!(three.count(), " · 3 monitors");
        assert_eq!(*three, linked(8, NOON - 60), "the first of the longest");
        assert_eq!(
            hub(&[linked(7, NOON), linked(8, NOON)]).count(),
            " · 2 monitors"
        );
    }

    /// HOME-07 (V2): several monitors that all connect from one host show
    /// that host, whatever their ports; from more than one, how many
    /// hosts, each counted once.
    #[test]
    fn home_07_several_monitors_show_their_host_or_how_many_hosts() {
        let same = hub(&[linked(7, NOON), linked(7, NOON + 1), linked(7, NOON + 2)]);
        assert_eq!(same.whence(), "10.0.0.7");
        let two = hub(&[linked(7, NOON), linked(9, NOON + 1), linked(7, NOON + 2)]);
        assert_eq!(two.whence(), "2 addresses");
        let apart = [linked(7, NOON + 2), linked(8, NOON + 1), linked(9, NOON)];
        assert_eq!(hub(&apart).whence(), "3 addresses");
        let first_apart = hub(&[linked(7, NOON), linked(9, NOON + 1), linked(9, NOON + 2)]);
        assert_eq!(first_apart.whence(), "2 addresses");
    }

    /// HOME-07 (V3): the sessions of a hub home are those any of its
    /// monitors is served, each once and in the order they were first
    /// served; each monitor's open sessions; and the most sessions any of
    /// them is not served.
    #[test]
    fn home_07_the_sessions_of_every_linked_monitor_are_gathered() {
        let first = Sessions {
            served: vec![served(1), served(2)],
            open: vec![open(1, true)],
            unserved: 2,
        };
        let second = Sessions {
            served: vec![served(2), served(3)],
            open: vec![open(1, false), open(2, false)],
            unserved: 3,
        };
        let third = Sessions {
            unserved: 1,
            ..Sessions::default()
        };
        let (one, two, three) = (linked(7, NOON), linked(7, NOON), linked(7, NOON));
        let monitors = [(&one, &first), (&two, &second), (&three, &third)];
        let (_, sessions) = gather(monitors.into_iter()).unwrap();
        let all = Sessions {
            served: vec![served(1), served(2), served(3)],
            open: vec![open(1, true), open(1, false), open(2, false)],
            unserved: 3,
        };
        assert_eq!(sessions, all);
        let (_, alone) = gather([(&one, &first)].into_iter()).unwrap();
        assert_eq!(alone, first, "one monitor's are its own");
    }

    /// HOME-07 (V3): the count line counts sessions, not monitors: one
    /// that several have open is one, and it is controlled, not open, when
    /// any of them controls it.
    #[test]
    fn home_07_a_session_several_monitors_have_open_is_counted_once() {
        assert_eq!(watched(&[]), (0, 0));
        assert_eq!(watched(&[open(1, true), open(2, false)]), (1, 1));
        let several = [
            open(1, false),
            open(1, true),
            open(2, false),
            open(2, false),
            open(3, true),
            open(4, false),
        ];
        assert_eq!(watched(&several), (2, 2));
    }

    /// HOME-07 (V3): a session is `◆` when any monitor controls it,
    /// otherwise `◇` when any has it open. With one linked monitor the
    /// mark is alone, as it always was; with several a digit straight
    /// after it says how many have the session open, when more than one.
    #[test]
    fn home_07_a_session_is_marked_with_how_many_monitors_have_it_open() {
        let open = [
            open(1, false),
            open(1, true),
            open(2, false),
            open(2, false),
            open(2, false),
            open(3, true),
            open(4, false),
            open(5, true),
            open(5, false),
        ];
        let marks = |monitors| {
            let mark = |last| mark(&open, &id(last), monitors);
            [mark(1), mark(2), mark(3), mark(4), mark(5), mark(6)]
        };
        assert_eq!(marks(3), ["◆2", "◇3", "◆ ", "◇ ", "◆2", "  "]);
        assert_eq!(marks(2), marks(8), "whatever the number of them");
        let alone = [open[5].clone(), open[6].clone()];
        let mark = |last| mark(&alone, &id(last), 1);
        assert_eq!([mark(3), mark(4), mark(6)], ["◆", "◇", " "]);
    }

    /// HOME-07 (V5): the first monitor's link is recorded as a link always
    /// was. A further one says how many are linked now and where it
    /// connects from, marked unauthenticated, and never which monitor.
    #[test]
    fn home_07_a_monitor_that_joins_is_counted_in_its_event_line() {
        let linked = linked(7, NOON);
        assert_eq!(
            joined(&linked, 1),
            "linked to laptop 630d:cd29 from 10.0.0.7:50007"
        );
        assert_eq!(
            joined(&linked, 2),
            "laptop linked from 10.0.0.7:50007 (unauthenticated) · 2 monitors linked"
        );
        assert_eq!(
            joined(&linked, 8),
            "laptop linked from 10.0.0.7:50007 (unauthenticated) · 8 monitors linked"
        );
    }

    /// HOME-07 (V5): a link that ends while others stay says how many are
    /// still linked; the last one's end reads as a link's end always did.
    #[test]
    fn home_07_a_link_that_ends_says_how_many_monitors_are_still_linked() {
        assert_eq!(
            ended("laptop", "link lost", 0),
            "link to laptop ended: link lost"
        );
        assert_eq!(
            ended("laptop", "link lost", 1),
            "a link to laptop ended: link lost · 1 monitor still linked"
        );
        assert_eq!(
            ended("laptop", "hub monitor stopped", 7),
            "a link to laptop ended: hub monitor stopped · 7 monitors still linked"
        );
    }

    /// HOME-07 (V5): a monitor refused as one too many is recorded with
    /// where it dialled from, marked unauthenticated, and the 8 monitors
    /// linked. Every other refusal reads as it always did.
    #[test]
    fn home_07_a_monitor_refused_as_one_too_many_is_recorded_with_its_address() {
        let from = SocketAddr::from(([10, 0, 0, 9], 40_388));
        assert_eq!(
            refused("laptop", "630d:cd29", from, RelayClose::Full),
            "refused laptop from 10.0.0.9:40388 (unauthenticated): relay full, 8 monitors linked"
        );
        assert_eq!(
            refused("laptop", "630d:cd29", from, RelayClose::Busy),
            format!("refused laptop 630d:cd29: {}", RelayClose::Busy)
        );
        assert_eq!(
            refused("laptop", "630d:cd29", from, RelayClose::OnHold),
            format!("refused laptop 630d:cd29: {}", RelayClose::OnHold)
        );
    }

    /// HOME-07, RLY-05 (V6): the stop box names the linked hub home and
    /// says the link closes; with several monitors linked it says how
    /// many, and that every link closes.
    #[test]
    fn home_07_the_stop_box_says_how_many_monitors_are_linked() {
        assert_eq!(
            stopping(&hub(&[linked(7, NOON)])),
            [
                "laptop is linked.",
                "Sessions keep running, and the link closes."
            ]
        );
        assert_eq!(
            stopping(&hub(&[linked(7, NOON), linked(7, NOON)])),
            [
                "laptop is linked by 2 monitors.",
                "Sessions keep running, and every link closes."
            ]
        );
        let eight: Vec<_> = (1..=8).map(|host| linked(host, NOON)).collect();
        assert_eq!(stopping(&hub(&eight))[0], "laptop is linked by 8 monitors.");
    }
}
