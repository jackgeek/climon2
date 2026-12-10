//! What the screen shows of the relay's links: what is linked, and the
//! timestamped event lines (U13, U15).
use super::{Authority, Consent};
use crate::{
    counted::Hub,
    logs,
    moments::{Offset, stamp},
};
use climon2_core::SessionId;
use climon2_link::{MonitorInstance, Revisions};
use std::net::SocketAddr;

/// How many event lines are kept, newest last (R4).
const EVENTS: usize = 200;

/// The hub monitor linked now, as the screen shows it (U13).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Linked {
    pub(crate) name: String,
    pub(crate) fingerprint: String,
    /// Where its connection comes from, which nothing authenticates.
    pub(crate) address: SocketAddr,
    /// When it linked, in seconds since the Unix epoch.
    pub(crate) since: u64,
    /// The release its Hello names, without control characters (RT6,
    /// REV-05).
    pub(crate) release: String,
}

/// The hub monitor whose link was lost (RT7).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Lost {
    pub(crate) name: String,
    pub(crate) fingerprint: String,
    /// When the link dropped, in seconds since the Unix epoch.
    pub(crate) since: u64,
}

/// The cut that put the relay on hold (RT8): whose link it was, and when.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Cut {
    pub(crate) name: String,
    /// In seconds since the Unix epoch.
    pub(crate) at: u64,
}

/// A hub monitor that could not link, sharing no link revision with this
/// relay: where it dialled from, which nothing authenticates, and the
/// link revisions it supports.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Incompatible {
    pub(crate) from: SocketAddr,
    pub(crate) theirs: Revisions,
}

impl Incompatible {
    /// The machine to upgrade, as this relay, supporting `ours`, names it
    /// (V15).
    pub(crate) fn upgrade(&self, ours: &Revisions) -> &'static str {
        ["the hub monitor's machine", "this machine"][usize::from(ours.is_behind(&self.theirs))]
    }
}

/// A session a linked monitor has a session stream open to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Open {
    pub(crate) id: SessionId,
    /// Whether the hub monitor's client controls it.
    pub(crate) controls: bool,
}

/// A session the relay serves its linked hub monitor: its ID and the
/// program it runs, never its arguments or its content.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Served {
    pub(crate) id: SessionId,
    pub(crate) command: String,
}

/// The sessions the relay serves a linked monitor, and those it has open
/// (RT2); or those of the hub home's every linked monitor (`counted.rs`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Sessions {
    pub(crate) served: Vec<Served>,
    pub(crate) open: Vec<Open>,
    /// How many live sessions are not served for want of room (#412,
    /// item 3).
    pub(crate) unserved: usize,
}

/// The state the relay's links are in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum State {
    /// No hub monitor is linked.
    Listening,
    /// A hub home is linked, with its monitors' sessions served and open.
    Linked(Hub, Sessions),
    /// The link with this hub monitor was lost, and the relay waits for
    /// it, listening; it never dials (U19).
    Lost(Lost),
    /// The relay refuses every hub monitor, since this cut, or since
    /// before the upgrade restart that kept the hold.
    OnHold(Option<Cut>),
    /// A hub monitor could not link, sharing no link revision (RT9).
    Incompatible(Incompatible),
}

/// What the screen shows of the relay's links.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Shown {
    pub(crate) state: State,
    /// Timestamped event lines, oldest first.
    pub(crate) events: Vec<String>,
    /// Where the latest failed pairing attempt since the last mint came
    /// from, unauthenticated.
    pub(crate) failed: Option<SocketAddr>,
}

impl Authority {
    /// What the screen shows at `now`, in seconds since the Unix epoch,
    /// each event line stamped in the local time `offset` gives (R5).
    pub(crate) fn shown_at(&self, now: u64, offset: Offset) -> Shown {
        let stamped = self
            .events
            .iter()
            .map(|(wall, line)| format!("{} {line}", stamp(*wall, now, offset)));
        Shown {
            state: self.state(),
            events: stamped.collect(),
            failed: self.failed,
        }
    }

    /// How the links stand, in a few words, for the "still running"
    /// record (R12).
    pub(crate) fn described(&self) -> String {
        match self.state() {
            State::Linked(linked, _) => {
                let monitors = logs::monitors(linked.monitors());
                format!("linked to {}, {monitors}", linked.name)
            }
            State::Lost(lost) => format!("waiting for {}", lost.name),
            nobody => unnamed(&nobody).to_owned(),
        }
    }

    fn state(&self) -> State {
        match &self.consent {
            Consent::OnHold(cut) => State::OnHold(cut.clone()),
            Consent::Accepting {
                linked: Some(home), ..
            } if let Some((hub, sessions)) = home.shown() => State::Linked(hub, sessions),
            Consent::Accepting { .. } => self.idle(),
        }
    }

    /// What a relay accepting links shows with nobody linked: a hub monitor
    /// that could not link, then the one whose link was lost, otherwise
    /// listening.
    fn idle(&self) -> State {
        if let Some(refused) = &self.incompatible {
            return State::Incompatible(refused.clone());
        }
        self.lost.clone().map_or(State::Listening, State::Lost)
    }

    /// Records `line` at `wall`, keeping the newest [`EVENTS`], and writes
    /// it to the relay's log as well, as an INFO record (story 109, R4).
    pub(crate) fn event(&mut self, wall: u64, line: &str) {
        logs::event(line, None);
        self.keep(wall, line);
    }

    /// Records `line` at `wall` as [`Authority::event`] does. It is about
    /// the connection of `monitor`, which its record in the log names and
    /// the screen never shows (G2, V8).
    pub(super) fn told(&mut self, wall: u64, line: &str, monitor: &MonitorInstance) {
        logs::event(line, Some(monitor));
        self.keep(wall, line);
    }

    fn keep(&mut self, wall: u64, line: &str) {
        if self.events.len() == EVENTS {
            self.events.pop_front();
        }
        self.events.push_back((wall, line.to_owned()));
    }
}

/// How links that name no hub monitor stand, in a word or two.
fn unnamed(state: &State) -> &'static str {
    match state {
        State::Listening => "listening",
        State::OnHold(_) => "on hold",
        _ => "incompatible",
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{NOON, ONE, at, cut, ended, hub, linked, lost, session, shown};
    use super::*;
    use climon2_link::{Ended, HubClose, Link, RelayClose};
    use std::net::Ipv4Addr;

    /// U13, AUTH-06, RT2: the sessions served to the linked hub monitor and
    /// those it has open are shown, marking those it controls; another
    /// connection's say is ignored.
    #[test]
    fn auth_06_the_linked_hub_monitors_sessions_are_shown() {
        let mut authority = linked();
        let sessions = Sessions {
            served: vec![Served {
                id: session(1),
                command: "/bin/bash".into(),
            }],
            open: vec![
                Open {
                    id: session(1),
                    controls: true,
                },
                Open {
                    id: session(2),
                    controls: false,
                },
            ],
            unserved: 0,
        };
        authority.sessions(1, sessions.clone());
        authority.sessions(2, Sessions::default());
        authority.linked(2, shown("stranger"), NOON);
        assert_eq!(
            authority.shown().state,
            State::Linked(shown("laptop").into(), sessions)
        );
    }

    /// RT7-8: a lost link is shown with its hub monitor's fingerprint and
    /// when it dropped, and a cut with whose link it was and when.
    #[test]
    fn a_loss_and_a_cut_say_whose_link_and_when() {
        let mut authority = linked();
        authority.ended(1, &Link::Ended(Ended::Lost), NOON + 5);
        let lost = Lost {
            since: NOON + 5,
            ..lost()
        };
        assert_eq!(authority.shown().state, State::Lost(lost));
        let mut held = linked();
        held.cut(NOON + 7);
        let cut = Cut {
            at: NOON + 7,
            ..cut()
        };
        assert_eq!(held.shown().state, State::OnHold(Some(cut)));
    }

    /// U15, AUTH-06, AUTH-05: a timestamped event line records each link,
    /// each end with its reason, a cut and accepting links. A refusal and a
    /// connection that never held the link record nothing.
    #[test]
    fn events_record_each_link_and_how_it_ended() {
        let mut authority = linked();
        authority.admit(2, hub(0x22), ONE, at(1));
        authority.ended(2, &ended(RelayClose::Busy), NOON + 1);
        let lost = Link::Ended(Ended::Closed(HubClose::Disconnected));
        authority.ended(1, &lost, NOON + 61);
        authority.admit(3, hub(0x11), ONE, at(2));
        authority.ended(3, &Link::Ended(Ended::Lost), NOON + 62);
        authority.admit(4, hub(0x11), ONE, at(3));
        authority.linked(4, shown("laptop"), NOON + 3599);
        authority.cut(NOON + 3600);
        authority.accept(NOON + 3601);
        authority.paired(hub(0x33), "tablet", at(4), NOON + 3602);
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
                &format!("13:00:02 paired with tablet {}", hub(0x33).fingerprint()),
            ]
        );
    }

    /// LOG-03, LOG-04 (R6, R9): a refusal is an event line with its
    /// reason, once until the reason changes; the repeats are told with the
    /// next line about that hub monitor, which may be its link.
    #[test]
    fn log_04_a_repeated_refusal_is_recorded_once_and_its_repeats_told() {
        let mut authority = Authority::starting(false);
        let print = hub(0x11).fingerprint();
        let from = (Ipv4Addr::new(10, 0, 0, 9), 40_388).into();
        for _ in 0..3 {
            authority.refused(&hub(0x11), "laptop", from, RelayClose::Busy, NOON);
        }
        authority.refused(&hub(0x11), "laptop", from, RelayClose::OnHold, NOON + 1);
        authority.refused(&hub(0x11), "laptop", from, RelayClose::OnHold, NOON + 2);
        authority.admit(1, hub(0x11), ONE, at(0));
        authority.linked(1, shown("laptop"), NOON + 3);
        assert_eq!(
            authority.shown().events,
            [
                format!("12:00:00 refused laptop {print}: busy with another hub monitor"),
                format!(
                    "12:00:01 refused laptop {print}: on hold \
                     (busy with another hub monitor 2 more times before)"
                ),
                "12:00:03 linked to laptop laptop-print from 10.0.0.7:50123 \
                 (on hold 1 more time before)"
                    .to_owned(),
            ]
        );
    }

    /// LOG-03 (R6, R9): a violation by the linked hub monitor is an event
    /// line with its kind, once while it repeats; another connection's
    /// is not recorded.
    #[test]
    fn log_03_a_violation_is_recorded_with_its_kind_once_while_it_repeats() {
        let mut authority = linked();
        authority.violated(2, "stream violation", NOON + 1);
        authority.violated(1, "stream violation", NOON + 1);
        authority.violated(1, "stream violation", NOON + 2);
        assert_eq!(
            authority.shown().events[1..],
            ["12:00:01 laptop broke the protocol: stream violation"]
        );
    }

    /// LOG-05 (R12): how the links stand reads in a few words.
    #[test]
    fn the_links_state_is_described_for_the_daily_record() {
        let mut authority = Authority::starting(false);
        assert_eq!(authority.described(), "listening");
        authority.admit(1, hub(0x11), ONE, at(0));
        authority.linked(1, shown("laptop"), NOON);
        assert_eq!(authority.described(), "linked to laptop, 1 monitor");
        authority.ended(1, &Link::Ended(Ended::Lost), NOON);
        assert_eq!(authority.described(), "waiting for laptop");
        let theirs = Revisions::new(&[2]).unwrap();
        let from = SocketAddr::from((Ipv4Addr::LOCALHOST, 1));
        authority.incompatible(Incompatible { from, theirs }, NOON);
        assert_eq!(authority.described(), "incompatible");
        assert_eq!(Authority::starting(true).described(), "on hold");
    }

    /// LOG-02 (R4): the pane keeps the newest 200 lines.
    #[test]
    fn only_the_newest_200_event_lines_are_kept() {
        let mut authority = Authority::starting(false);
        for second in 0..210 {
            authority.admit(second, hub(0x11), ONE, at(second));
            authority.linked(second, shown("laptop"), NOON + second);
        }
        let events = authority.shown().events;
        assert_eq!(events.len(), 200);
        assert!(events[0].starts_with("12:00:10 "), "{}", events[0]);
        assert!(events[199].starts_with("12:03:29 "), "{}", events[199]);
    }

    /// LOG-02 (R5): each line is stamped in local time as the screen is
    /// drawn, with its date once it is from an earlier day.
    #[test]
    fn event_lines_are_stamped_in_local_time_when_shown() {
        let mut authority = Authority::starting(false);
        authority.accept(NOON);
        authority.cut(NOON);
        authority.event(NOON, "noted");
        let tokyo = authority.shown_at(NOON, |_| 9 * 3600).events;
        assert_eq!(tokyo, ["21:00:00 noted"]);
        let tomorrow = authority.shown_at(NOON + 86_400, |_| 0).events;
        assert_eq!(tomorrow, ["2024-10-04 12:00:00 noted"]);
    }
}
