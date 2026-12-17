//! What the relay's log says of one connection of its hub home (spec #705;
//! resolution #689, G1-G4 and G7). The relay's screen never tells one
//! linked monitor from another, and its log does: every record about one
//! connection carries `monitor`, the first 8 hexadecimal digits of the
//! monitor instance ID that connection's Hello stated. They are the digits
//! that monitor wrote in its own log when it started, and they stay the
//! same when it redials, so a superseded connection and its replacement
//! read as one monitor.
//!
//! Each connection leaves one "relay link up" record, with how many
//! monitors are linked now, and one "relay link ended" record, with why and
//! how many are still linked. What the relay's user saw as one event stays
//! one record for the hub home, without `monitor`: a pairing, a forget, a
//! cut, accepting links, a hold, and "relay link lost", which is written
//! only when the last connection is lost. A cut or a forget writes its one
//! record and then one "relay link ended" for each connection it closed.

use crate::authority::Linked;
use climon2_link::{Lapsed, MonitorInstance};

/// The connection of `monitor` linked as `linked`, in link revision
/// `revision`: `monitors` of its hub home are linked now (G2).
pub(crate) fn link_up(
    linked: &Linked,
    monitor: &MonitorInstance,
    monitors: usize,
    revision: Option<u16>,
) {
    tracing::info!(
        hub = linked.name,
        monitor = monitor.short(),
        monitors,
        fingerprint = linked.fingerprint,
        from = %linked.address,
        revision,
        release = linked.release,
        "relay link up"
    );
}

/// The connection of `monitor`, of the hub home called `hub`, ended for
/// `why`: `monitors` of that home are still linked (G2).
pub(crate) fn link_ended(hub: &str, monitor: &MonitorInstance, why: &str, monitors: usize) {
    tracing::info!(
        hub,
        monitor = monitor.short(),
        why,
        monitors,
        "relay link ended"
    );
}

/// The connection of `monitor`, of the hub home called `hub`, was silent
/// one way for longer than its keepalives allow, as `lapsed` says: DEBUG,
/// once for each silence (#740).
pub(crate) fn link_lapsed(hub: Option<&str>, monitor: &MonitorInstance, lapsed: Lapsed) {
    tracing::debug!(
        hub,
        monitor = monitor.short(),
        gap_ms = lapsed.gap_ms,
        doing = lapsed.doing,
        took_ms = lapsed.took_ms,
        "relay {}",
        lapsed.what
    );
}

/// A link ended, and the relay waits from now on for the hub home called
/// `hub`, if it does: its last link was lost, for `cause` (G3). A link that
/// ended while another monitor of its home is linked, or any other way,
/// leaves nothing here.
pub(crate) fn link_lost(hub: Option<&str>, cause: &str) {
    if let Some(hub) = hub {
        tracing::info!(hub, cause, "relay link lost");
    }
}

/// The store refused, with `error`, to record that the hub home called
/// `hub` linked: its last-linked time and its name. The link is kept
/// (#778, item 8), so this is a warning, and the events-pane line that
/// says so is returned.
pub(crate) fn link_unrecorded(hub: &str, error: &std::io::Error) -> String {
    tracing::warn!(hub, %error, "relay cannot record a link; the link is kept");
    format!("cannot record the link with {hub}: {error}")
}

/// The addresses the home's last relay listened on could not be read, for
/// `error`, and this relay leaves them as they are (#1279): a warning, and
/// the events-pane line that says so is returned. It says first what it
/// means for the addresses shown, which were `given` or are the default,
/// because a narrow pane cuts the end of a line.
pub(crate) fn addresses_unread(given: bool, error: &std::io::Error) -> String {
    tracing::warn!(%error, "relay cannot read its remembered addresses; they are left as they are");
    let means = [
        "using the default address",
        "these addresses are not remembered",
    ][usize::from(given)];
    format!("{means}: cannot read links/relay.listen: {error}")
}

/// The events-pane line `line` as an INFO record (R4), which names the
/// `monitor` whose connection it is about when it is about one (G2). The
/// line stays the record's last field, as it was before a record named a
/// monitor.
pub(crate) fn event(line: &str, monitor: Option<&MonitorInstance>) {
    let monitor = monitor.map(MonitorInstance::short);
    tracing::info!(monitor, event = line, "relay link event");
}

/// How many monitors link the hub home, for the "still running" record
/// (G7): `1 monitor`, `2 monitors`.
pub(crate) fn monitors(count: usize) -> String {
    let plural = ["s", ""][usize::from(count == 1)];
    format!("{count} monitor{plural}")
}

#[cfg(test)]
mod tests {
    // HOME-11 at the relay's consent: what the log says with several
    // monitors of one hub home linked. Expectations come from the logging
    // resolution (#689, G1-G4, G7).
    use super::*;
    use crate::{authority::Authority, tests::logged};
    use climon2_link::{Ended, HubClose, Link, PublicKey, RelayClose, Time};
    use std::{
        net::{Ipv4Addr, SocketAddr},
        time::Duration,
    };

    /// 12:00:00 UTC on some day.
    const NOON: u64 = 20_000 * 86_400 + 12 * 3600;
    const HOME: PublicKey = PublicKey::from_bytes([0x11; 32]);
    const LOST: Link<RelayClose, HubClose> = Link::Ended(Ended::Lost);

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

    /// The monitor instance `each` of the hub home links on connection
    /// `each`, named "laptop": how many of its monitors are linked now.
    fn link(authority: &mut Authority, each: u8) -> usize {
        let admitted = authority.admit(each.into(), HOME, instance(each), at(0));
        assert_eq!(admitted, None, "{each}");
        authority.linked(each.into(), shown("laptop"), NOON)
    }

    /// An authority with `count` monitors of the hub home linked, from 1.
    fn linked(count: u8) -> Authority {
        let mut authority = Authority::starting(false);
        for each in 1..=count {
            link(&mut authority, each);
        }
        authority
    }

    /// What follows the level and target in each record of `log`.
    fn records(log: &str) -> Vec<&str> {
        let said = |line| {
            ["relay link ", "session "].iter().find_map(|at| {
                let line: &str = line;
                line.find(at).map(|from| &line[from..])
            })
        };
        log.lines().filter_map(said).collect()
    }

    fn left(reason: RelayClose) -> Link<RelayClose, HubClose> {
        Link::Ended(Ended::Left(reason))
    }

    /// HOME-11 (G1, G2): the records of one connection name its monitor by
    /// the first 8 digits of its instance, and link up and link ended give
    /// the count linked. "Relay link lost" waits for the last (G3).
    #[test]
    fn home_11_link_up_and_ended_name_the_monitor_and_count_the_linked() {
        let mut authority = Authority::starting(false);
        let log = logged(|| {
            assert_eq!(link(&mut authority, 0xa1), 1);
            let second = link(&mut authority, 0xb2);
            link_up(&shown("laptop"), &instance(0xb2), second, Some(1));
            let stopped = Link::Ended(Ended::Closed(HubClose::Stopped));
            let waited = authority.ended(0xa1, &stopped, NOON);
            link_lost(waited.as_deref(), "not the last");
            let waited = authority.ended(0xb2, &LOST, NOON);
            link_lost(waited.as_deref(), "the other end closed it");
        });
        assert_eq!(
            records(&log),
            [
                "relay link event monitor=\"a1a1a1a1\" event=\"linked to laptop laptop-print from 10.0.0.7:50123\"",
                "relay link event monitor=\"b2b2b2b2\" event=\"laptop linked from 10.0.0.7:50123 (unauthenticated) \
                 · 2 monitors linked\"",
                "relay link up hub=\"laptop\" monitor=\"b2b2b2b2\" monitors=2 \
                 fingerprint=\"laptop-print\" from=10.0.0.7:50123 revision=1 release=\"0.0.97\"",
                "relay link ended hub=\"laptop\" monitor=\"a1a1a1a1\" why=\"hub monitor stopped\" \
                 monitors=1",
                "relay link event monitor=\"a1a1a1a1\" event=\"a link to laptop ended: hub monitor stopped · 1 monitor \
                 still linked\"",
                "relay link ended hub=\"laptop\" monitor=\"b2b2b2b2\" why=\"link lost\" monitors=0",
                "relay link event monitor=\"b2b2b2b2\" event=\"link to laptop ended: link lost\"",
                "relay link lost hub=\"laptop\" cause=\"the other end closed it\"",
            ],
            "{log}"
        );
    }

    /// HOME-11 (G3): only a lost link, and only the last one, leaves the
    /// relay waiting for its hub home; a connection that is no linked
    /// monitor's names nobody.
    #[test]
    fn home_11_the_relay_waits_only_once_its_last_link_is_lost() {
        let mut authority = linked(2);
        assert_eq!(authority.ended(1, &LOST, NOON), None, "one is still linked");
        let stopped = Link::Ended(Ended::Closed(HubClose::Stopped));
        assert_eq!(authority.ended(2, &stopped, NOON), None, "not lost");
        assert_eq!(authority.ended(2, &LOST, NOON), None, "linked no more");
        assert_eq!(authority.linked(9, shown("laptop"), NOON), 0, "not linked");
    }

    /// HOME-11 (G3): a cut is one record for the hub home, followed by one
    /// "link ended" for each connection it closed, and then the hold. The
    /// connections' own ends add nothing.
    #[test]
    fn home_11_a_cut_is_one_record_then_one_link_ended_for_each_connection() {
        let mut authority = linked(3);
        let log = logged(|| {
            assert!(authority.cut(NOON));
            for each in 1..=3 {
                assert_eq!(authority.ended(each, &left(RelayClose::Cut), NOON), None);
            }
        });
        let ended = |monitor: &str, still: usize| {
            format!(
                "relay link ended hub=\"laptop\" monitor=\"{monitor}\" \
                 why=\"cut by the relay's user\" monitors={still}"
            )
        };
        assert_eq!(
            records(&log),
            [
                "relay link event event=\"link to laptop ended: cut by the relay's user\"",
                &ended("01010101", 2),
                &ended("02020202", 1),
                &ended("03030303", 0),
                "relay link event event=\"on hold: refusing every hub monitor, keeping every \
                 pairing\"",
            ],
            "{log}"
        );
    }

    /// HOME-11 (G3): a forget and a new pairing are one record each for the
    /// hub home, followed by one "link ended" for each connection closed.
    #[test]
    fn home_11_a_forget_and_a_new_pairing_close_each_connection_with_a_record() {
        let mut authority = linked(2);
        let log = logged(|| authority.forget(&HOME, "laptop", NOON));
        let print = HOME.fingerprint();
        assert_eq!(
            records(&log),
            [
                &format!("relay link event event=\"forgot laptop {print}\""),
                "relay link event event=\"link to laptop ended: not paired\"",
                "relay link ended hub=\"laptop\" monitor=\"01010101\" why=\"not paired\" \
                 monitors=1",
                "relay link ended hub=\"laptop\" monitor=\"02020202\" why=\"not paired\" \
                 monitors=0",
            ],
            "{log}"
        );

        let mut authority = linked(2);
        let log = logged(|| authority.paired(HOME, "laptop", at(1), NOON));
        let why = "replaced by a newly paired hub monitor";
        assert_eq!(
            records(&log),
            [
                &format!("relay link event event=\"paired with laptop {print}\""),
                &format!("relay link event event=\"link to laptop ended: {why}\""),
                &format!(
                    "relay link ended hub=\"laptop\" monitor=\"01010101\" why=\"{why}\" monitors=1"
                ),
                &format!(
                    "relay link ended hub=\"laptop\" monitor=\"02020202\" why=\"{why}\" monitors=0"
                ),
            ],
            "{log}"
        );
    }

    /// HOME-11 (G1): a connection its own monitor's redial supersedes ends
    /// with a record of that monitor, which is still linked, and so does
    /// the event line of its end.
    #[test]
    fn home_11_a_superseded_connection_and_its_replacement_read_as_one_monitor() {
        let mut authority = linked(2);
        let log = logged(|| {
            assert_eq!(authority.admit(3, HOME, instance(2), at(1)), None);
            assert_eq!(authority.linked(3, shown("laptop"), NOON), 2);
            let superseded = left(RelayClose::Superseded);
            assert_eq!(authority.ended(2, &superseded, NOON), None);
        });
        assert_eq!(
            records(&log),
            [
                "relay link ended hub=\"laptop\" monitor=\"02020202\" \
                 why=\"superseded by its own new connection\" monitors=2",
                "relay link event monitor=\"02020202\" event=\"laptop linked from 10.0.0.7:50123 (unauthenticated) \
                 · 2 monitors linked\"",
                "relay link event monitor=\"02020202\" event=\"hub monitor's link superseded by its own new \
                 connection\"",
            ],
            "{log}"
        );
    }

    /// HOME-11 (G2): a violation is its connection's record.
    #[test]
    fn home_11_a_violation_names_the_monitor_that_broke_the_rule() {
        let mut authority = linked(2);
        let log = logged(|| authority.violated(2, "stream violation", NOON));
        assert_eq!(
            records(&log),
            [
                "relay link event monitor=\"02020202\" event=\"laptop broke the protocol: stream violation\""
            ],
            "{log}"
        );
    }

    /// HOME-11 and LOG-04 (G4): a refusal is recorded once and then counted
    /// for its hub home and reason, whichever of the home's monitors dials
    /// and wherever from, "relay full" too. The count starts again when the
    /// reason changes or a monitor of the home links. What the home's
    /// linked monitors do meanwhile, a violation here, changes no count.
    #[test]
    fn home_11_a_repeated_refusal_is_counted_for_its_hub_home_and_reason() {
        let mut authority = linked(8);
        let from = |port: u16| SocketAddr::from((Ipv4Addr::new(10, 0, 0, 9), port));
        let refuse = |authority: &mut Authority, port: u16, reason: RelayClose| {
            let dialled = authority.admit(100 + u64::from(port), HOME, instance(0x99), at(1));
            assert_eq!(dialled, Some(RelayClose::Full));
            authority.refused(&HOME, "laptop", from(port), reason, NOON);
        };
        let log = logged(|| {
            refuse(&mut authority, 1, RelayClose::Full);
            refuse(&mut authority, 2, RelayClose::Full);
            authority.violated(1, "stream violation", NOON);
            refuse(&mut authority, 3, RelayClose::Full);
            refuse(&mut authority, 4, RelayClose::Replaced);
            refuse(&mut authority, 5, RelayClose::Full);
            refuse(&mut authority, 6, RelayClose::Full);
            let stopped = Link::Ended(Ended::Closed(HubClose::Stopped));
            authority.ended(8, &stopped, NOON);
            assert_eq!(link(&mut authority, 9), 8);
            refuse(&mut authority, 7, RelayClose::Full);
        });
        let events: Vec<_> = records(&log)
            .into_iter()
            .filter(|record| record.contains("refused") || record.contains("before)"))
            .collect();
        let full = "(unauthenticated): relay full, 8 monitors linked";
        assert_eq!(
            events,
            [
                &format!("relay link event event=\"refused laptop from 10.0.0.9:1 {full}\""),
                &format!(
                    "relay link event event=\"refused laptop {}: replaced by a newly paired hub monitor \
                     (relay full 2 more times before)\"",
                    HOME.fingerprint()
                ),
                &format!("relay link event event=\"refused laptop from 10.0.0.9:5 {full}\""),
                "relay link event monitor=\"09090909\" event=\"laptop linked from 10.0.0.7:50123 (unauthenticated) \
                 · 8 monitors linked (relay full 1 more time before)\"",
                &format!("relay link event event=\"refused laptop from 10.0.0.9:7 {full}\""),
            ],
            "{log}"
        );
    }

    /// HOME-11 (G7): the "still running" record's `links` says how many
    /// monitors link the hub home.
    #[test]
    fn home_11_the_daily_record_counts_the_linked_monitors() {
        assert_eq!(linked(1).described(), "linked to laptop, 1 monitor");
        assert_eq!(linked(3).described(), "linked to laptop, 3 monitors");
    }
}
