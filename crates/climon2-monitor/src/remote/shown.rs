//! What the monitor shows of a relay's link (#789; spec #705 as amended
//! on 2026-12-08; resolution #775, items 1, 2 and 6). A relay's link thread
//! is the only writer of its live link state: the roster keeps the last
//! thing each thread reported and never sets a state itself. Everything
//! that shows a relay's state, the status strip, the links dialog, its
//! rows and whether it pairs again, is one pure function of the relay's
//! record as last read and that last report, with nothing stored.
use super::{Known, Remote, Standing};
use crate::redial::{self, Ending};
use climon2_link::PublicKey;
use std::time::Instant;

impl Remote {
    /// Each remembered relay whose rows are to move, as they are to show
    /// it now, once that changed since the last call. They show it as the
    /// display function does, but while its link thread last reported
    /// Linked they stay live: its sessions are listed and usable over the
    /// link that is up, whatever the record says meanwhile (#782).
    pub(crate) fn moved(&mut self) -> Vec<(PublicKey, Standing)> {
        let rows: Vec<_> = self
            .relays
            .iter()
            .map(|known| {
                (
                    known.key,
                    rows(known, self.reports.get(&known.key).copied()),
                )
            })
            .collect();
        let shown = &mut self.rows;
        let moved = |(relay, standing): &(PublicKey, Standing)| {
            shown.insert(*relay, *standing) != Some(*standing)
        };
        rows.into_iter().filter(moved).collect()
    }
}

/// How the rows of a relay show it, its record `known` and its link
/// thread's last report `report`: live while that report is Linked, and
/// otherwise as shown.
fn rows(known: &Known, report: Option<Report>) -> Standing {
    if report == Some(Report::Linked) {
        return Standing::Linked;
    }
    shown(known, report)
}

/// What a relay's link thread last reported.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Report {
    /// Its record is disconnected or marked as forgotten by the relay: it
    /// does not dial.
    NotDialling,
    /// It dials: it left a wait for its record to change, or its user
    /// asked for a dial at once.
    Dialling,
    /// A link connection is established.
    Linked,
    /// A dial or a link ended as `ending`, a refusal or a loss the thread
    /// witnessed itself; it dials again at `next` on the links' clock, if
    /// ever.
    Down {
        ending: Ending,
        next: Option<Instant>,
    },
}

/// How a relay is shown, its record `known` as last read and its link
/// thread's last report `report`, if any:
///
/// | Record says | Thread last reported | Shown |
/// |---|---|---|
/// | Disconnected | anything | Disconnected |
/// | Forgotten by relay | anything | Pair again |
/// | Neither | "Not paired" refusal | Pair again |
/// | Neither | Nothing yet, or not dialling | Dialling |
/// | Neither | Dialling, Linked or Down | As reported |
pub(crate) fn shown(known: &Known, report: Option<Report>) -> Standing {
    if let Some(ending) = waited(known) {
        return Standing::Down { ending, next: None };
    }
    match report {
        Some(Report::Linked) => Standing::Linked,
        Some(Report::Down { ending, next }) => Standing::Down { ending, next },
        _ => Standing::Dialling,
    }
}

/// Why a relay whose record is `known` is never dialled, if it is not:
/// its user disconnected it, or else its relay forgot the home.
pub(super) fn waited(known: &Known) -> Option<Ending> {
    let waits = [
        (known.disconnected, redial::DISCONNECTED),
        (known.forgotten_by_relay, redial::NOT_PAIRED),
    ];
    waits
        .into_iter()
        .find(|(waits, _)| *waits)
        .map(|(_, ending)| ending)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::relays::state;

    fn known(disconnected: bool, forgotten_by_relay: bool) -> Known {
        Known {
            key: PublicKey::from_bytes([7; 32]),
            name: "buildbox".to_owned(),
            address: "10.0.0.5:7222".to_owned(),
            paired_at: 1,
            last_linked_at: None,
            disconnected,
            forgotten_by_relay,
            release: None,
            transport: None,
            reached: None,
        }
    }

    /// #775, item 2: every row of the table, by the state each shows.
    #[test]
    fn a_relay_is_shown_by_its_record_and_its_threads_last_report() {
        let soon = Some(climon2_platform::clock::epoch());
        let lost = Report::Down {
            ending: redial::LOST,
            next: soon,
        };
        let refused = Report::Down {
            ending: redial::NOT_PAIRED,
            next: None,
        };
        let every = [
            None,
            Some(Report::NotDialling),
            Some(Report::Dialling),
            Some(Report::Linked),
            Some(lost),
            Some(refused),
        ];
        let shows = |record: &Known| every.map(|report| state(shown(record, report)));
        assert_eq!(shows(&known(true, false)), ["Disconnected"; 6]);
        assert_eq!(shows(&known(true, true)), ["Disconnected"; 6]);
        assert_eq!(shows(&known(false, true)), ["Pair again"; 6]);
        assert_eq!(
            shows(&known(false, false)),
            [
                "Dialling",
                "Dialling",
                "Dialling",
                "Linked",
                "Link lost",
                "Pair again"
            ]
        );
        let neither = known(false, false);
        let down = Standing::Down {
            ending: redial::LOST,
            next: soon,
        };
        assert_eq!(shown(&neither, Some(lost)), down, "as reported");
        let disconnected = Standing::Down {
            ending: redial::DISCONNECTED,
            next: None,
        };
        assert_eq!(shown(&known(true, false), Some(lost)), disconnected);
    }

    /// HOME-12, first half (#775, item 7; supersedes #773): a disconnect
    /// and a reconnect stored between two looks of the link thread, which
    /// the roster sees and the thread does not, leave a linked relay shown
    /// as Linked, in the dialog and the rows, and the dialog's Reconnect
    /// shows nothing of its own. The roster's looks are published by hand:
    /// no clock bounds them.
    #[test]
    fn home_12_a_disconnect_and_a_reconnect_the_thread_never_saw_leave_the_relay_linked() {
        use super::super::{Heard, LinkState, tests::holding};
        use climon2_core::pairing::{PrivateKey, PublicKey as Stored, Relay};
        let idle = std::thread::spawn(|| {});
        let (report, heard) = std::sync::mpsc::channel();
        let mut remote = holding(vec![idle], std::sync::Arc::default());
        remote.heard = heard;
        let key = PublicKey::from_bytes([0; 32]);
        let record = Relay {
            name: "buildbox".to_owned(),
            address: "127.0.0.1:9".to_owned(),
            relay_public_key: Stored::new([0; 32]),
            public_key: Stored::new([4; 32]),
            private_key: PrivateKey::new([4; 32]),
            paired_at: 1,
            last_linked_at: None,
            disconnected: false,
            forgotten_by_relay: false,
            reconnects: 0,
            transport: None,
        };
        remote.know(&record);
        let linked = Heard::Linked {
            relay: key,
            release: "0.1.0".to_owned(),
            reached: None,
        };
        report.send((0, linked)).unwrap();
        remote.heard();
        assert_eq!(remote.moved(), [(key, Standing::Linked)]);

        let disconnected = Relay {
            disconnected: true,
            ..record.clone()
        };
        remote.snapshots.publish(vec![disconnected]);
        remote.stored();
        assert_eq!(remote.state(&key), Some(LinkState::Over("disconnected")));
        assert!(remote.moved().is_empty(), "rows stay live over the link");
        remote.snapshots.publish(vec![record]);
        remote.stored();
        assert_eq!(remote.state(&key), Some(LinkState::Linked));
        assert_eq!(remote.listed()[0].state, "Linked");
        assert!(remote.moved().is_empty(), "the rows never moved");
    }
}
