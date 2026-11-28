//! The relay's consent, decided for each connection (#506). Expectations
//! come from the authority resolution (#197, U4-15), the relay interface
//! resolution (#408, RT11) and the Close page.
use super::*;
use climon2_link::HubClose;
use std::net::Ipv4Addr;

fn hub(byte: u8) -> PublicKey {
    PublicKey::from_bytes([byte; 32])
}

fn at(seconds: u64) -> Time {
    Time::since_start(Duration::from_secs(seconds))
}

/// 12:00:00 UTC on some day.
const NOON: u64 = 20_000 * 86_400 + 12 * 3600;

fn shown(name: &str) -> Linked {
    Linked {
        name: name.to_owned(),
        fingerprint: format!("{name}-print"),
        address: (Ipv4Addr::new(10, 0, 0, 7), 50_123).into(),
        since: NOON,
    }
}

fn session(last: u8) -> SessionId {
    format!("0d5c0000-0000-4000-8000-0000000000{last:02x}")
        .parse()
        .unwrap()
}

/// An authority whose connection 1 holds the link for hub monitor 0x11,
/// named "laptop".
fn linked() -> Authority {
    let mut authority = Authority::new();
    assert_eq!(authority.admit(1, hub(0x11), at(0)), None);
    authority.linked(1, shown("laptop"), NOON);
    authority
}

fn ended(reason: RelayClose) -> Link<RelayClose, HubClose> {
    Link::Ended(Ended::Left(reason))
}

/// AUTH-01 (U4): a relay its user started admits a remembered hub monitor
/// with no prompt, and shows it linked once its Hello names it.
#[test]
fn auth_01_a_started_relay_admits_a_remembered_hub_monitor() {
    let mut authority = Authority::new();
    assert_eq!(authority.shown().state, State::Listening);
    assert_eq!(authority.admit(1, hub(0x11), at(0)), None);
    assert_eq!(authority.shown().state, State::Listening, "not named yet");
    authority.linked(1, shown("laptop"), NOON);
    assert_eq!(
        authority.shown().state,
        State::Linked(shown("laptop"), Vec::new())
    );
    assert_eq!(authority.order(1), None);
    assert_ne!(authority.shown().state, State::OnHold);
}

/// AUTH-02 (U6): while one hub monitor is linked another is refused as
/// busy, and the link stays; once the link ends, the other links.
#[test]
fn auth_02_a_second_hub_monitor_is_refused_as_busy() {
    let mut authority = linked();
    assert_eq!(authority.admit(2, hub(0x22), at(1)), Some(RelayClose::Busy));
    assert_eq!(authority.order(1), None);
    assert!(matches!(authority.shown().state, State::Linked(..)));
    authority.ended(2, &ended(RelayClose::Busy), NOON);
    assert!(matches!(authority.shown().state, State::Linked(..)));

    authority.ended(1, &Link::Ended(Ended::Lost), NOON);
    assert_eq!(authority.shown().state, State::Listening);
    assert_eq!(authority.admit(3, hub(0x22), at(2)), None);
}

/// U7 (LOSS-09): the linked hub monitor's new connection takes the link,
/// and its old one is told it is superseded; the old one's end changes
/// nothing.
#[test]
fn the_same_hub_monitors_new_connection_supersedes_its_old_one() {
    let mut authority = linked();
    assert_eq!(authority.admit(2, hub(0x11), at(1)), None);
    assert_eq!(authority.order(1), Some(RelayClose::Superseded));
    assert_eq!(authority.order(2), None);
    authority.linked(2, shown("laptop-2"), NOON);
    authority.ended(1, &ended(RelayClose::Superseded), NOON);
    assert_eq!(authority.order(1), None, "an ended connection's order goes");
    assert_eq!(
        authority.shown().state,
        State::Linked(shown("laptop-2"), Vec::new())
    );
    assert_eq!(authority.admit(3, hub(0x22), at(2)), Some(RelayClose::Busy));
}

/// AUTH-03 (U8-9, RT11): cutting closes the link as cut and puts the
/// relay on hold, refusing every remembered hub monitor, until its user
/// accepts links again. An idle relay cannot be put on hold, and accepting
/// links when not on hold does nothing.
#[test]
fn auth_03_a_cut_holds_the_relay_until_its_user_accepts_links() {
    let mut idle = Authority::new();
    assert!(!idle.cut(NOON));
    assert_eq!(idle.shown().state, State::Listening);
    assert!(!idle.accept(NOON));
    assert!(idle.shown().events.is_empty());

    let mut authority = linked();
    assert!(authority.cut(NOON));
    assert_eq!(authority.order(1), Some(RelayClose::Cut));
    assert_eq!(authority.shown().state, State::OnHold);
    assert_eq!(authority.shown().state, State::OnHold);
    for (connection, key) in [(2, 0x11), (3, 0x22)] {
        let refused = authority.admit(connection, hub(key), at(1));
        assert_eq!(refused, Some(RelayClose::OnHold));
    }
    authority.ended(1, &ended(RelayClose::Cut), NOON);
    assert_eq!(
        authority.shown().state,
        State::OnHold,
        "the end keeps the hold"
    );
    assert!(!authority.cut(NOON), "nothing to cut on hold");

    assert!(authority.accept(NOON));
    assert_ne!(authority.shown().state, State::OnHold);
    assert_eq!(authority.shown().state, State::Listening);
    assert_eq!(authority.admit(4, hub(0x22), at(2)), None);
}

/// U20: a lost link neither sets a hold nor lifts one.
#[test]
fn a_lost_link_changes_no_consent() {
    let mut authority = linked();
    authority.ended(1, &Link::Ended(Ended::Lost), NOON);
    assert_ne!(authority.shown().state, State::OnHold);
    assert_eq!(authority.admit(2, hub(0x22), at(1)), None);
}

/// PAIR-08, the Link-layer part (U10-12): a new pairing lifts a hold,
/// closes the current link as replaced, and admits only the newly paired
/// hub monitor, refusing the rest as replaced, until it links or 30
/// seconds pass. Once it links, the rest are busy.
#[test]
fn pair_08_a_new_pairing_replaces_the_link_and_reserves_the_relay() {
    let mut authority = linked();
    authority.paired(hub(0x33), at(10), NOON);
    assert_eq!(authority.order(1), Some(RelayClose::Replaced));
    assert_eq!(authority.shown().state, State::Listening);
    authority.ended(1, &ended(RelayClose::Replaced), NOON);
    let refused = authority.admit(2, hub(0x11), at(39));
    assert_eq!(refused, Some(RelayClose::Replaced), "until 30 seconds pass");
    assert_eq!(authority.admit(3, hub(0x33), at(39)), None);
    assert_eq!(
        authority.admit(4, hub(0x11), at(41)),
        Some(RelayClose::Busy)
    );
    authority.ended(3, &Link::Ended(Ended::Closed(HubClose::Disconnected)), NOON);
    assert_eq!(
        authority.admit(5, hub(0x11), at(41)),
        None,
        "its link ended"
    );

    let mut held = linked();
    assert!(held.cut(NOON));
    held.paired(hub(0x33), at(10), NOON);
    assert_eq!(
        held.shown().state,
        State::Listening,
        "a new pairing lifts the hold"
    );
    let refused = held.admit(2, hub(0x11), at(20));
    assert_eq!(refused, Some(RelayClose::Replaced));

    let mut lapsed = Authority::new();
    lapsed.paired(hub(0x33), at(10), NOON);
    assert_eq!(
        lapsed.admit(1, hub(0x11), at(40)),
        None,
        "30 seconds passed"
    );
    assert_eq!(lapsed.admit(2, hub(0x33), at(41)), Some(RelayClose::Busy));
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

/// U13, AUTH-06: the sessions the linked hub monitor has open are shown,
/// marking those it controls; another connection's say is ignored.
#[test]
fn auth_06_the_linked_hub_monitors_open_sessions_are_shown() {
    let mut authority = linked();
    let open = vec![
        Open {
            id: session(1),
            controls: true,
        },
        Open {
            id: session(2),
            controls: false,
        },
    ];
    authority.sessions(1, open.clone());
    authority.sessions(2, Vec::new());
    authority.linked(2, shown("stranger"), NOON);
    assert_eq!(
        authority.shown().state,
        State::Linked(shown("laptop"), open)
    );
}

/// U15, AUTH-06, AUTH-05: a timestamped event line records each link,
/// each end with its reason, a cut and accepting links. A refusal and a
/// connection that never held the link record nothing.
#[test]
fn events_record_each_link_and_how_it_ended() {
    let mut authority = linked();
    authority.admit(2, hub(0x22), at(1));
    authority.ended(2, &ended(RelayClose::Busy), NOON + 1);
    let lost = Link::Ended(Ended::Closed(HubClose::Disconnected));
    authority.ended(1, &lost, NOON + 61);
    authority.admit(3, hub(0x11), at(2));
    authority.ended(3, &Link::Ended(Ended::Lost), NOON + 62);
    authority.admit(4, hub(0x11), at(3));
    authority.linked(4, shown("laptop"), NOON + 3599);
    authority.cut(NOON + 3600);
    authority.accept(NOON + 3601);
    authority.paired(hub(0x33), at(4), NOON + 3602);
    assert_eq!(
        authority.shown().events,
        [
            "12:00:00 linked to laptop laptop-print from 10.0.0.7:50123",
            "12:01:01 link to laptop ended: hub monitor disconnected by its user",
            &format!(
                "12:01:02 link to {} ended: link lost",
                hub(0x11).fingerprint()
            ),
            "12:59:59 linked to laptop laptop-print from 10.0.0.7:50123",
            "13:00:00 link to laptop ended: cut by the relay's user",
            "13:00:00 on hold: refusing every hub monitor, keeping every pairing",
            "13:00:01 accepting links",
        ]
    );
}

#[test]
fn only_the_newest_event_lines_are_kept() {
    let mut authority = Authority::new();
    for second in 0..40 {
        authority.admit(second, hub(0x11), at(second));
        authority.linked(second, shown("laptop"), NOON + second);
    }
    let events = authority.shown().events;
    assert_eq!(events.len(), 32);
    assert!(events[0].starts_with("12:00:08 "), "{}", events[0]);
    assert!(events[31].starts_with("12:00:39 "), "{}", events[31]);
}

#[test]
fn a_moment_reads_as_its_time_of_day_in_utc() {
    assert_eq!(clock(0), "00:00:00");
    assert_eq!(clock(NOON + 3661), "13:01:01");
    assert_eq!(clock(86_399), "23:59:59");
    assert_eq!(clock(86_400 + 59), "00:00:59");
}
