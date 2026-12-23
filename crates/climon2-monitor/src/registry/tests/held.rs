//! ST-17 and ST-18 (pure supplements, #2078): a row under a confirmed Delete
//! keeps the group and place it had, whatever becomes of its session, until
//! it goes or the Delete fails.
use super::*;

/// A row that needs attention since 300, one Running since 200 and one Idle
/// since 100, in that order.
fn three() -> (Registry, [SessionAt; 3]) {
    let mut registry = Registry::new(None);
    let ids = [
        (3, "asks", status(State::NeedsAttention, 300)),
        (2, "works", status(State::Running, 200)),
        (1, "rests", status(State::Idle, 100)),
    ]
    .map(|(suffix, command, report)| {
        let id = opened(&mut registry, (suffix, command), true, 1);
        registry.client(&id, report, at(2));
        id
    });
    (registry, ids)
}

fn unconfirmed() -> ClientEvent {
    ClientEvent::Termination(Termination::Unconfirmed("lost".into()))
}

fn refused() -> ClientEvent {
    ClientEvent::Termination(Termination::Refused("busy".into()))
}

/// Its command ending, either way, its status changing, its connection lost
/// or its Kill unconfirmed never moves a Terminating row, up or down; it goes
/// from its place.
#[test]
fn st_17_a_terminating_row_keeps_its_place_whatever_its_session_does() {
    for event in [
        ended(Outcome::Exit(1), Some(900)),
        ended(Outcome::Exit(0), None),
        ended(Outcome::Signal(9), Some(1)),
        status(State::NeedsAttention, 900),
        status(State::Running, 900),
        status(State::Idle, 1),
        ClientEvent::Ended,
        unconfirmed(),
    ] {
        let (mut registry, [_, works, _]) = three();
        registry.confirm(&works);
        registry.client(&works, event.clone(), at(950));
        assert_eq!(
            shown(&registry),
            ["Needs attention|asks", "Terminating|works", "Idle|rests"],
            "{event:?}"
        );
        registry.dismiss(&works);
        assert_eq!(shown(&registry), ["Needs attention|asks", "Idle|rests"]);
    }
}

/// A relay's link going down, its label changing or it linking again never
/// moves a Terminating row, nor one confirmed while the link was down.
#[test]
fn st_17_a_terminating_row_keeps_its_place_whatever_its_link_does() {
    let mut registry = Registry::new(None);
    registry.relay(FIRST, "buildbox".to_owned());
    for (suffix, command, state) in [
        (1, &b"vim"[..], State::Running),
        (2, b"top", State::Idle),
        (3, b"make", State::Idle),
    ] {
        let id = remote(FIRST, suffix);
        registry.advertised(FIRST, advertisement(suffix, command, &[]), at(1));
        registry.client(&id, ClientEvent::Opened { status: true }, at(1));
        registry.client(&id, status(state, 10 - u64::from(suffix)), at(2));
    }
    registry.confirm(&remote(FIRST, 1));
    let retrying = Recovery::Retrying("lost".to_owned());
    registry.down(FIRST, &retrying, Label::LinkLost, at(20));
    let lost = ["Terminating|vim", "Link lost|top", "Link lost|make"];
    assert_eq!(shown(&registry), lost);
    registry.confirm(&remote(FIRST, 2));
    registry.down(FIRST, &retrying, Label::OnHold, at(30));
    let held = ["Terminating|vim", "On hold|make", "Terminating|top"];
    assert_eq!(shown(&registry), held);
    registry.relinked(FIRST, at(40));
    let relinked = ["Terminating|vim", "Disconnected|make", "Terminating|top"];
    assert_eq!(shown(&registry), relinked);
}

/// A Delete that fails gives the row the group and place of its status at
/// that moment, not the ones it had; an unconfirmed Kill is no failure yet.
/// Deleting it again holds the place it has then.
#[test]
fn st_17_a_failed_delete_gives_the_row_its_status_place() {
    let (mut registry, [asks, _, _]) = three();
    registry.confirm(&asks);
    registry.client(&asks, status(State::Idle, 50), at(4));
    registry.client(&asks, unconfirmed(), at(5));
    let held = ["Terminating|asks", "Running|works", "Idle|rests"];
    assert_eq!(shown(&registry), held);
    registry.client(&asks, refused(), at(6));
    assert_eq!(
        shown(&registry),
        ["Running|works", "Idle|rests", "Idle|asks"]
    );
    registry.confirm(&asks);
    registry.client(&asks, status(State::NeedsAttention, 900), at(7));
    let again = ["Running|works", "Idle|rests", "Terminating|asks"];
    assert_eq!(shown(&registry), again);
}

/// A Removing row whose relay advertises its session again keeps its place
/// too.
#[test]
fn st_18_a_removing_row_keeps_its_place() {
    let mut registry = Registry::new(None);
    for suffix in [1, 2] {
        let id = remote(FIRST, suffix);
        registry.advertised(FIRST, advertisement(suffix, b"vim", &[]), at(1));
        registry.client(&id, ClientEvent::Opened { status: true }, at(1));
        registry.client(&id, ClientEvent::Ended, at(10 - u64::from(suffix)));
        registry.withdrawn(FIRST, id.id.bytes());
    }
    let (_, offer) = registry.confirm(&remote(FIRST, 2)).unwrap();
    assert_eq!(offer, Offer::Remove);
    let held = ["Disconnected|vim", "Removing|vim"];
    assert_eq!(shown(&registry), held);
    registry.advertised(FIRST, advertisement(2, b"vim", &[]), at(50));
    assert_eq!(shown(&registry), held);
}

/// The attention jump and the host attention count go by what a session's
/// daemon says now, never by the place its Delete holds: the row counts
/// while it is connected and needs attention, by the time that began, and
/// no longer once it is acknowledged, final, disconnected or behind a link
/// that is down.
#[test]
fn a_held_row_counts_for_the_jump_only_while_it_needs_attention_now() {
    for (event, needing) in [
        (unconfirmed(), 1),
        (status(State::NeedsAttention, 900), 1),
        (status(State::Acknowledged, 900), 0),
        (ended(Outcome::Exit(0), Some(900)), 0),
        (ClientEvent::Ended, 0),
    ] {
        let (mut registry, [asks, _, _]) = three();
        registry.confirm(&asks);
        assert_eq!(registry.attention().as_ref(), Some(&asks));
        registry.client(&asks, event.clone(), at(950));
        assert_eq!(shown(&registry)[0], "Terminating|asks", "{event:?}");
        assert_eq!(registry.needing_attention(), needing, "{event:?}");
        let target = (needing == 1).then_some(&asks);
        assert_eq!(registry.attention().as_ref(), target, "{event:?}");
    }
    let (mut registry, [asks, works, _]) = three();
    registry.confirm(&works);
    registry.client(&works, status(State::NeedsAttention, 900), at(950));
    assert_eq!(shown(&registry)[1], "Terminating|works");
    assert_eq!(registry.needing_attention(), 2);
    assert_eq!(
        registry.attention(),
        Some(works),
        "the newest: not {asks:?}"
    );

    let mut registry = Registry::new(None);
    let id = remote(FIRST, 1);
    registry.advertised(FIRST, advertisement(1, b"vim", &[]), at(1));
    registry.client(&id, ClientEvent::Opened { status: true }, at(1));
    registry.client(&id, status(State::NeedsAttention, 2), at(2));
    registry.confirm(&id);
    assert_eq!(registry.needing_attention(), 1);
    let retrying = Recovery::Retrying("lost".to_owned());
    registry.down(FIRST, &retrying, Label::LinkLost, at(3));
    assert_eq!(registry.needing_attention(), 0);
    assert_eq!(registry.attention(), None);
}

/// Initial selection never takes a session that ended, or waits for one
/// that has reported, because of the place its Delete holds.
#[test]
fn initial_selection_goes_by_a_held_rows_status_now() {
    let (mut registry, [asks, works, _]) = three();
    registry.confirm(&asks);
    assert_eq!(registry.eligible().as_ref(), Some(&asks));
    registry.client(&asks, ended(Outcome::Exit(0), None), at(5));
    assert_eq!(shown(&registry)[0], "Terminating|asks");
    assert_eq!(registry.eligible(), Some(works));

    let new = opened(&mut registry, (4, "new"), true, 5);
    registry.confirm(&new);
    assert!(registry.starting(&new));
    registry.client(&new, status(State::Idle, 6), at(6));
    assert!(!registry.starting(&new));
}
