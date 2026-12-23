//! The actions of the monitor library, and the message of the web view
//! protocol by which a web view asks for each (WMSG-03 of the web monitor
//! acceptance documents). It is here because this module is the one that
//! names the library. Which of the messages the web monitor reads so far
//! is [`crate::views`]'s to test.
use climon2_monitor::{
    Action, Change, Choice, Drive, Linking, Look, Paste, Pin, PublicKey, SessionAt, Toasting,
    annotations, toast::Kind,
};
use std::collections::BTreeMap;

/// How a web view asks for an action of the monitor library.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum Asked {
    /// With a request of this type.
    Request(&'static str),
    /// With a report of this type.
    Report(&'static str),
    /// With the session's own bytes, in a binary message.
    Bytes,
    /// Not at all. Only the web monitor asks it, on its own account.
    Never,
}

/// How a web view asks for `action`. The match names every member of the
/// library's closed set and has no wildcard, so this test does not build
/// for an action that is given no message here. Whoever adds a member
/// adds it to [`actions`] too.
fn asked(action: &Action) -> Asked {
    match action {
        Action::Choose(Choice::Select(_)) => Asked::Request("session_select"),
        Action::Choose(Choice::Jump) => Asked::Request("attention_jump"),
        Action::Choose(Choice::Delete(_)) => Asked::Request("session_delete"),
        Action::Choose(Choice::Copy) => Asked::Request("clipboard_pull"),
        Action::Drive(Drive::TakeControl) => Asked::Request("session_take_control"),
        Action::Drive(Drive::Input(_)) => Asked::Bytes,
        Action::Drive(Drive::Paste(_)) => Asked::Request("paste"),
        // The protocol's two exceptions: a change of size and scrolling
        // are part of a report.
        Action::Drive(Drive::Resize) | Action::Look(Look::Scroll(_)) => Asked::Report("report"),
        Action::Look(Look::Toast(Toasting::Dismiss)) => Asked::Report("toast_dismissed"),
        Action::Look(Look::Toast(Toasting::Requeue)) => Asked::Report("toast_blocked"),
        Action::Look(Look::Toast(Toasting::Notice(..))) => Asked::Never,
        Action::Look(Look::Acknowledge) => Asked::Request("session_acknowledge"),
        Action::Link(Linking::Pair { .. }) => Asked::Request("relay_pair"),
        Action::Link(Linking::Relay(_, Change::Edit { .. })) => Asked::Request("relay_edit"),
        Action::Link(Linking::Relay(_, Change::Disconnect)) => Asked::Request("relay_disconnect"),
        Action::Link(Linking::Relay(_, Change::Reconnect)) => Asked::Request("relay_reconnect"),
        Action::Link(Linking::Relay(_, Change::Forget)) => Asked::Request("relay_forget"),
        Action::Annotate(..) => Asked::Request("annotations_set"),
    }
}

/// One action of each member of the library's closed set.
fn actions() -> Vec<Action> {
    let session = || SessionAt::local("0d5c0000-0000-4000-8000-000000000000".parse().unwrap());
    let relay = || PublicKey::from_bytes([7; 32]);
    let paste = Paste {
        starts: true,
        bytes: Vec::new(),
        ends: true,
    };
    let edit = Change::Edit {
        name: None,
        address: None,
    };
    let pair = Linking::Pair {
        address: "relay.example.net".to_owned(),
        pin: Pin::parse("1234-5678").unwrap(),
    };
    let toasts = [
        Toasting::Dismiss,
        Toasting::Notice(Kind::Notice, String::new()),
        Toasting::Requeue,
    ];
    let changes = [edit, Change::Disconnect, Change::Reconnect, Change::Forget];
    let chosen = [
        Choice::Select(session()),
        Choice::Jump,
        Choice::Delete(session()),
        Choice::Copy,
    ];
    let driven = [
        Drive::TakeControl,
        Drive::Input(Vec::new()),
        Drive::Paste(paste),
        Drive::Resize,
    ];
    let unset = annotations::Change::new(Some(None), None, None).unwrap();
    let mut actions: Vec<Action> = chosen.into_iter().map(Action::Choose).collect();
    actions.extend(driven.into_iter().map(Action::Drive));
    actions.push(Action::Look(Look::Scroll(1)));
    actions.extend(
        toasts
            .into_iter()
            .map(|toast| Action::Look(Look::Toast(toast))),
    );
    actions.push(Action::Look(Look::Acknowledge));
    actions.push(Action::Link(pair));
    let relayed = changes.into_iter();
    actions.extend(relayed.map(|change| Action::Link(Linking::Relay(relay(), change))));
    actions.push(Action::Annotate(session(), unset));
    actions
}

/// Each way a web view asks for an action, once, in order.
pub(crate) fn messages() -> Vec<Asked> {
    carried().into_keys().collect()
}

/// The actions, by how a web view asks for each.
fn carried() -> BTreeMap<Asked, Vec<Action>> {
    let mut carried = BTreeMap::<Asked, Vec<Action>>::new();
    for action in actions() {
        carried.entry(asked(&action)).or_default().push(action);
    }
    carried
}

/// WMSG-03 (B, LB, W10): every action of the monitor library has exactly
/// one message of the protocol, and no two share one, except scrolling
/// and a change of size, which are part of `report`. A notice is asked
/// for by no message: the web monitor makes its own.
#[test]
fn wmsg_03_every_action_of_the_monitor_library_has_exactly_one_message() {
    let carried = carried();
    assert_eq!(carried.values().map(Vec::len).sum::<usize>(), 19);
    let scrolling = vec![Action::Drive(Drive::Resize), Action::Look(Look::Scroll(1))];
    let notice = Toasting::Notice(Kind::Notice, String::new());
    let never = vec![Action::Look(Look::Toast(notice))];
    for (asked, actions) in &carried {
        match asked {
            Asked::Report("report") => assert_eq!(*actions, scrolling),
            Asked::Never => assert_eq!(*actions, never),
            _ => assert_eq!(actions.len(), 1, "{asked:?}: {actions:?}"),
        }
    }
    assert_eq!(messages().len(), 18);
}
