//! What `c2 monitor list` shows of a relay for one running monitor, from
//! that monitor's status file (#793; spec #705 as amended on 2026-12-08;
//! resolution #779, item 6): the relay's record as `list` read it and the
//! link thread's last report as the file types it, put through the one
//! display function of `shown.rs`. So `list` cannot disagree with that
//! monitor's own dialog given the same inputs. Pure.
use super::{
    Known, Report, Standing,
    shown::{shown, waited},
};
use crate::{down, redial, relays, transport_line};
use climon2_core::{
    monitor_status::{Behind, Cause, Report as Typed, TransportReport},
    pairing::Relay,
    plugin::Condition,
};
use std::borrow::Cow;

/// A relay as one monitor shows it: none of the three when its report
/// cannot be read by this release.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Derived {
    /// As the links dialog names it.
    pub(crate) state: Option<&'static str>,
    /// The release its relay named, while it is linked.
    pub(crate) release: Option<String>,
    /// Why its link is down, while it is.
    pub(crate) why: Option<Cow<'static, str>>,
}

/// How a running monitor whose status file gives `report` for the relay
/// whose record is `relay`, if it gives anything, shows that relay, and
/// `transport` for the plugin that record names. A report this release
/// cannot read, a cause it does not know, shows nothing.
pub(crate) fn derived(
    relay: &Relay,
    report: Option<&Typed>,
    transport: Option<&TransportReport>,
) -> Derived {
    let Some(untyped) = readable(report) else {
        return Derived::default();
    };
    let standing = shown(&Known::of(relay), untyped);
    Derived {
        state: Some(relays::state(standing)),
        release: release(standing, report),
        why: why(relay, standing, transport),
    }
}

/// How the relay whose record is `relay` is shown whatever any monitor
/// reports, when its record alone decides: the display function's rows
/// for a record that is disconnected or forgotten by the relay. `list`
/// lists such a relay once, with no monitor (#779).
pub(crate) fn marked(relay: &Relay) -> Option<Derived> {
    waited(&Known::of(relay)).map(|_| derived(relay, None, None))
}

/// What the link thread last reported, as `report` types it if there is
/// one: none when this release cannot read it.
fn readable(report: Option<&Typed>) -> Option<Option<Report>> {
    match report {
        None => Some(None),
        Some(report) => untyped(report).map(Some),
    }
}

/// The release the relay named, while `standing` is linked as `report`
/// says.
fn release(standing: Standing, report: Option<&Typed>) -> Option<String> {
    match (standing, report) {
        (Standing::Linked, Some(Typed::Linked { release, .. })) => Some(release.clone()),
        _ => None,
    }
}

/// Why the link to `relay` is down, while `standing` says it is, its
/// plugin standing as `transport` says.
fn why(
    relay: &Relay,
    standing: Standing,
    transport: Option<&TransportReport>,
) -> Option<Cow<'static, str>> {
    let Standing::Down { ending, .. } = standing else {
        return None;
    };
    let unloaded = transport.filter(|stood| stood.state == Some(Condition::NotLoaded));
    let why = unloaded.and_then(|stood| stood.why.as_deref());
    Some(transport_line::down(ending, relay.transport.as_ref(), why))
}

/// What the link thread last reported, as its status file types it in
/// `report`: none for a down link whose cause this release does not know.
fn untyped(report: &Typed) -> Option<Report> {
    match report {
        Typed::Idle => Some(Report::NotDialling),
        Typed::Dialling => Some(Report::Dialling),
        Typed::Linked { .. } => Some(Report::Linked),
        Typed::Down { cause, behind, .. } => down(*cause, *behind),
    }
}

/// A link down for `cause`, `behind` naming the machine to upgrade for an
/// incompatible one: none for a cause this release does not know. When it
/// is dialled again is not shown, so none is given.
fn down(cause: Cause, behind: Option<Behind>) -> Option<Report> {
    let ending = redial::caused(cause, behind.map(machine))?;
    Some(Report::Down { ending, next: None })
}

/// The machine to upgrade, as the status file names it.
fn machine(behind: Behind) -> down::Behind {
    match behind {
        Behind::Relay => down::Behind::Relay,
        Behind::Monitor => down::Behind::Monitor,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use climon2_core::{
        monitor_status::Retry,
        pairing::{PrivateKey, PublicKey},
        plugin::PluginName,
    };

    fn relay(disconnected: bool, forgotten_by_relay: bool) -> Relay {
        Relay {
            name: "buildbox".to_owned(),
            address: "10.0.0.5:7222".to_owned(),
            relay_public_key: PublicKey::new([7; 32]),
            public_key: PublicKey::new([8; 32]),
            private_key: PrivateKey::new([8; 32]),
            paired_at: 1,
            last_linked_at: None,
            disconnected,
            forgotten_by_relay,
            reconnects: 0,
            transport: None,
        }
    }

    fn down(cause: Cause, behind: Option<Behind>) -> Typed {
        Typed::Down {
            cause,
            retry: Retry::Slow,
            behind,
        }
    }

    fn shows(state: &'static str, release: Option<&str>, why: Option<&'static str>) -> Derived {
        Derived {
            state: Some(state),
            release: release.map(str::to_owned),
            why: why.map(Cow::Borrowed),
        }
    }

    /// #779, item 6 (#775, item 2): each report a status file gives, put
    /// through the display function, with the release while linked and
    /// why while down.
    #[test]
    fn each_report_is_shown_as_the_monitors_own_dialog_shows_it() {
        let connected = relay(false, false);
        let linked = Typed::Linked {
            release: "1.2.3".to_owned(),
            through: None,
        };
        let cases = [
            (None, shows("Dialling", None, None)),
            (Some(Typed::Idle), shows("Dialling", None, None)),
            (Some(Typed::Dialling), shows("Dialling", None, None)),
            (Some(linked), shows("Linked", Some("1.2.3"), None)),
            (
                Some(down(Cause::RelayFull, None)),
                shows("Relay full", None, Some("relay full")),
            ),
            (
                Some(down(Cause::RelayStopping, None)),
                shows("Link lost", None, Some("relay stopping")),
            ),
            (
                Some(down(Cause::NotPaired, None)),
                shows(
                    "Pair again",
                    None,
                    Some("the relay no longer remembers this monitor"),
                ),
            ),
            (
                Some(down(Cause::Incompatible, Some(Behind::Monitor))),
                shows("Upgrade", None, Some("incompatible")),
            ),
            (
                Some(down(Cause::Incompatible, Some(Behind::Relay))),
                shows("Upgrade", None, Some("incompatible")),
            ),
        ];
        for (report, expected) in cases {
            assert_eq!(
                derived(&connected, report.as_ref(), None),
                expected,
                "{report:?}"
            );
        }
    }

    /// #2403 (#938, items 25 and 44): a relay that needs its transport shows
    /// so, with the reason that plugin is not loaded while its report says
    /// it is not, and no reason that belongs to another state of it.
    #[test]
    fn a_relay_that_needs_its_transport_names_it_and_why_it_is_not_loaded() {
        let foo = PluginName::parse("foo").unwrap();
        let relay = Relay {
            transport: Some(foo.clone()),
            ..relay(false, false)
        };
        let report = down(Cause::NoTransport, None);
        let stands = |state| TransportReport {
            name: foo.clone(),
            state,
            why: Some("not installed".to_owned()),
        };
        let shown = |stood: Option<TransportReport>| derived(&relay, Some(&report), stood.as_ref());
        let needs = |why| shows("No transport", None, Some(why));
        let said = needs("needs transport foo: not installed");
        assert_eq!(shown(Some(stands(Some(Condition::NotLoaded)))), said);
        for other in [Some(Condition::Failed), None] {
            let bare = needs("needs transport foo");
            assert_eq!(shown(Some(stands(other))), bare, "{other:?}");
        }
        assert_eq!(shown(None), needs("needs transport foo"));
    }

    /// A cause this release does not know, or an incompatible link that
    /// names no machine, shows nothing.
    #[test]
    fn a_report_this_release_cannot_read_shows_nothing() {
        let connected = relay(false, false);
        for report in [down(Cause::Unknown, None), down(Cause::Incompatible, None)] {
            assert_eq!(derived(&connected, Some(&report), None), Derived::default());
        }
    }

    /// #775, item 2: the record wins over a linked report, and no release
    /// is shown then.
    #[test]
    fn the_record_wins_over_the_report() {
        let linked = Typed::Linked {
            release: "1.2.3".to_owned(),
            through: None,
        };
        assert_eq!(
            derived(&relay(true, false), Some(&linked), None),
            shows("Disconnected", None, Some("disconnected"))
        );
        assert_eq!(
            derived(&relay(false, true), Some(&linked), None),
            shows(
                "Pair again",
                None,
                Some("the relay no longer remembers this monitor")
            )
        );
    }

    /// The machine to upgrade is the one the file names.
    #[test]
    fn the_machine_behind_is_the_one_the_file_names() {
        assert_eq!(machine(Behind::Relay), down::Behind::Relay);
        assert_eq!(machine(Behind::Monitor), down::Behind::Monitor);
    }
}
