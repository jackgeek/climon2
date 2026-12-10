//! The relay's link invitation as its user handles it (P6-8, X6, RT10): the
//! pair key mints one, and the pair box shows its PIN, the time it has left
//! and the attempts left while it is live. How it ended is told once, for
//! an event line. The PIN is shown here and nowhere else (P26).

use crate::links::System;
use climon2_link::{Invitation, Invitations, Pin, Time};
use std::time::Duration;

/// A live invitation, as the pair box shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Live {
    pub(crate) pin: String,
    /// How long until it expires.
    pub(crate) left: Duration,
    pub(crate) attempts_left: u8,
}

/// The relay's invitation and the one it minted last.
pub(crate) struct Desk {
    invitations: Invitations,
    minted: Option<Minted>,
}

/// The invitation the relay minted last.
struct Minted {
    pin: Pin,
    /// Whether how it ended was told.
    told: bool,
}

impl Desk {
    pub(crate) fn new(invitations: Invitations) -> Self {
        Self {
            invitations,
            minted: None,
        }
    }

    /// Mints an invitation at `now`, revoking any before it.
    pub(crate) fn mint(&mut self, now: Time) {
        let pin = self.invitations.mint(now, &mut System);
        self.minted = Some(Minted { pin, told: false });
    }

    /// The relay's user cancels the invitation (P7).
    pub(crate) fn cancel(&self) {
        self.invitations.cancel();
    }

    /// The invitation at `now`, while it is live.
    pub(crate) fn shown(&self, now: Time) -> Option<Live> {
        let Invitation::Live {
            expires,
            attempts_left,
        } = self.invitations.invitation(now)
        else {
            return None;
        };
        Some(Live {
            pin: self
                .minted
                .as_ref()
                .map(|minted| minted.pin.to_string())
                .unwrap_or_default(),
            left: expires.elapsed().saturating_sub(now.elapsed()),
            attempts_left,
        })
    }

    /// How the invitation ended unused, by `now`, the first time this is
    /// asked after it did: expired, used up or cancelled. A pairing is
    /// told where it happens, with the hub monitor that paired.
    pub(crate) fn ending(&mut self, now: Time) -> Option<&'static str> {
        let ending = ending(&self.invitations.invitation(now))?;
        let minted = self.minted.as_mut()?;
        (!std::mem::replace(&mut minted.told, true)).then_some(ending)
    }
}

/// How an invitation that ended unused ended.
fn ending(invitation: &Invitation) -> Option<&'static str> {
    match invitation {
        Invitation::Expired => Some("invitation expired"),
        Invitation::UsedUp => Some("invitation used up"),
        Invitation::Cancelled => Some("invitation cancelled"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use climon2_link::{End, HubEnd, Input, Introduction, RelayEnd, Revisions};

    /// A hub monitor named `name` runs pairing with `pin` against `desk`'s
    /// relay, in memory, at second 1.
    fn pair(desk: &Desk, pin: &str, name: &str) {
        let introduction = Introduction::new([9; 32], name).unwrap();
        let pin = Pin::parse(pin).unwrap();
        let mut hub = HubEnd::pair(Revisions::published(), pin, introduction);
        let mut relay = RelayEnd::new(Revisions::published(), desk.invitations.clone());
        let now = at(1);
        let mut from_hub = hub.step(now, Input::Tick, &mut System);
        loop {
            let from_relay = relay.step(now, Input::Bytes(&from_hub.bytes), &mut System);
            if from_hub.close {
                return;
            }
            from_hub = hub.step(now, Input::Bytes(&from_relay.bytes), &mut System);
            if from_relay.close {
                return;
            }
        }
    }

    fn other(pin: &str) -> String {
        let digits: String = pin.chars().filter(char::is_ascii_digit).collect();
        let last = digits.as_bytes()[7] - b'0';
        format!("{}{}", &digits[..7], (last + 1) % 10)
    }

    fn at(seconds: u64) -> Time {
        Time::since_start(Duration::from_secs(seconds))
    }

    fn desk() -> Desk {
        Desk::new(Invitations::new(
            Introduction::new([7; 32], "buildbox").unwrap(),
        ))
    }

    fn pin(desk: &Desk, now: Time) -> String {
        desk.shown(now).expect("a live invitation").pin
    }

    #[test]
    fn nothing_is_shown_or_told_until_an_invitation_is_minted() {
        let mut desk = desk();
        assert_eq!(desk.shown(at(0)), None);
        assert_eq!(desk.ending(at(0)), None);
    }

    /// P5, RT10: the PIN is shown as `1234-5678` while the invitation is
    /// live, with the time it has left and its attempts left.
    #[test]
    fn a_minted_invitation_shows_its_pin_time_left_and_attempts() {
        let mut desk = desk();
        desk.mint(at(10));
        let live = desk.shown(at(11)).unwrap();
        assert_eq!(live.pin.len(), 9, "{}", live.pin);
        assert_eq!(&live.pin[4..5], "-");
        assert!(Pin::parse(&live.pin).is_some(), "{}", live.pin);
        assert_eq!(live.left, Duration::from_secs(299));
        assert_eq!(live.attempts_left, 3);
        assert_eq!(desk.shown(at(10)).unwrap().left, Duration::from_secs(300));
        assert_eq!(desk.ending(at(11)), None, "a live one has not ended");
    }

    /// P7: minting again revokes the old invitation, and the new PIN shows.
    #[test]
    fn minting_again_shows_the_new_pin() {
        let mut desk = desk();
        let mut pins = Vec::new();
        for second in 0..8 {
            desk.mint(at(second));
            pins.push(pin(&desk, at(second)));
        }
        pins.sort();
        pins.dedup();
        assert!(pins.len() > 1, "eight mints gave one PIN: {pins:?}");
    }

    /// P9: an invitation expires 5 minutes after it was minted, and that
    /// is told once.
    #[test]
    fn an_expired_invitation_is_told_once() {
        let mut desk = desk();
        desk.mint(at(0));
        assert_eq!(desk.shown(at(300)), None);
        assert_eq!(desk.ending(at(300)), Some("invitation expired"));
        assert_eq!(desk.ending(at(301)), None);
    }

    /// P7, RT10: a cancelled invitation is told once, and a new one is
    /// told afresh.
    #[test]
    fn a_cancelled_invitation_is_told_once_per_invitation() {
        let mut desk = desk();
        desk.mint(at(0));
        desk.cancel();
        assert_eq!(desk.shown(at(1)), None);
        assert_eq!(desk.ending(at(1)), Some("invitation cancelled"));
        assert_eq!(desk.ending(at(1)), None);
        desk.mint(at(2));
        desk.cancel();
        assert_eq!(desk.ending(at(2)), Some("invitation cancelled"));
    }

    /// P23: a pairing is told where it happens, not here.
    #[test]
    fn a_paired_invitation_shows_nothing_and_is_not_told_here() {
        let mut desk = desk();
        desk.mint(at(0));
        let pin = pin(&desk, at(0));
        pair(&desk, &pin, "laptop");
        assert_eq!(desk.shown(at(2)), None);
        assert_eq!(desk.ending(at(2)), None);
    }

    /// P11: each failed run takes an attempt, and the third uses the
    /// invitation up.
    #[test]
    fn a_used_up_invitation_is_told() {
        let mut desk = desk();
        desk.mint(at(0));
        let wrong = other(&pin(&desk, at(0)));
        pair(&desk, &wrong, "laptop");
        assert_eq!(desk.shown(at(2)).unwrap().attempts_left, 2);
        pair(&desk, &wrong, "laptop");
        pair(&desk, &wrong, "laptop");
        assert_eq!(desk.ending(at(2)), Some("invitation used up"));
    }
}
