//! The place that started a pairing: a connection of the command socket,
//! or a paired browser (resolution #1015, items 31 to 34). A pairing with
//! a passkey has no such place: the passkey stands where the place would.
use super::Browser;
use crate::{key::PublicKey, supplied::Supplied};

/// The place that started a pairing, and alone can approve or cancel it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Starter {
    /// A connection of the command socket, by its number.
    Command(u64),
    /// A paired browser, which is one key at one address: every web view
    /// of it, and no other browser's.
    Browser { key: PublicKey, address: String },
    /// A passkey, by its passkey ID and its name: it paired a browser
    /// with no code and nobody's approval, and starts nothing else.
    Passkey { id: String, name: Supplied },
}

impl Starter {
    /// The paired browser `browser`, whatever it is called.
    pub(crate) fn browser(browser: &Browser) -> Self {
        Self::Browser {
            key: browser.key,
            address: browser.address.clone(),
        }
    }

    pub(super) fn is_browser(&self) -> bool {
        matches!(self, Self::Browser { .. })
    }
}

#[cfg(test)]
mod tests {
    // A pairing that a paired browser started in a web view (resolution
    // #1015, items 31 to 34): who is shown it, who approves and cancels it,
    // and what becomes of it when that browser is away. Each expectation is
    // written from those items and the web view protocol's Pairing another
    // browser.
    use super::*;
    use crate::{
        code::tests::code,
        key::tests::{DOUBLED, key},
        pairing::{tests::*, *},
        supplied::Supplied,
    };
    use std::time::Duration;

    /// The paired browser that starts the pairings below: the laptop.
    fn laptop() -> Starter {
        Starter::browser(&browser(DOUBLED, "Laptop"))
    }

    /// A pairing that the laptop started at [`START`], its start told.
    fn started_in_a_web_view() -> Pairing {
        let mut pairing = Pairing::new();
        let by = Supplied::name("Laptop");
        pairing.start(laptop(), by, code(CODE), here(), START);
        let told = pairing.events();
        assert_eq!(told, [event(laptop(), started_here(Some("Laptop")))]);
        pairing
    }

    /// The same key at another address, another key at the same address,
    /// and a command: each is another place than the laptop.
    fn others() -> [Starter; 3] {
        let elsewhere = Browser {
            address: "https://buildbox.example.net".to_owned(),
            ..browser(DOUBLED, "Laptop")
        };
        [
            Starter::browser(&elsewhere),
            Starter::browser(&phone()),
            COMMAND,
        ]
    }

    /// L31: a paired browser is one key at one address, whatever it is
    /// called.
    #[test]
    fn a_paired_browser_is_one_key_at_one_address() {
        assert_eq!(laptop(), Starter::browser(&browser(DOUBLED, "Renamed")));
        let key = key(DOUBLED);
        let address = HERE.to_owned();
        assert_eq!(laptop(), Starter::Browser { key, address });
        for other in others() {
            assert_ne!(other, laptop());
        }
    }

    /// L31, W7: the paired browser that started a pairing is shown the
    /// code, the address it is for and the time the code has left, and
    /// once a browser entered the code, that browser. No other place is
    /// shown anything of it, and a paired browser nothing of a command's.
    #[test]
    fn only_the_place_that_started_a_pairing_is_shown_it() {
        let mut pairing = started_in_a_web_view();
        let later = START + Duration::from_secs(20);
        let (first, shown) = pairing.shown(&laptop(), later).unwrap();
        let expected = Shown::Code {
            address: HERE,
            code: code(CODE),
            left: Duration::from_secs(100),
        };
        assert_eq!(shown, expected);
        let (_, at_start) = pairing.shown(&laptop(), START).unwrap();
        assert!(matches!(at_start, Shown::Code { left, .. } if left == CODE_LASTS));
        let (_, late) = pairing.shown(&laptop(), START + 2 * CODE_LASTS).unwrap();
        assert!(matches!(late, Shown::Code { left, .. } if left == Duration::ZERO));
        for other in others() {
            assert_eq!(pairing.shown(&other, later), None, "{other:?}");
        }

        assert_eq!(pairing.enter(CODE, phone(), later), Entry::Waiting);
        let entered = phone();
        let (second, shown) = pairing.shown(&laptop(), later).unwrap();
        assert_eq!(shown, Shown::Check(&entered));
        assert_ne!(first, second, "another state");
        assert_eq!(pairing.shown(&laptop(), later).unwrap().0, second);
        for other in others() {
            assert_eq!(pairing.shown(&other, later), None, "{other:?}");
        }

        // The next pairing is another, though all of it is the same.
        let by = Supplied::name("Laptop");
        pairing.start(laptop(), by, code(CODE), here(), START);
        let (third, _) = pairing.shown(&laptop(), START).unwrap();
        assert!(third != first && third != second);

        let mut pairing = started();
        assert_eq!(pairing.shown(&laptop(), START), None);
        assert!(pairing.shown(&COMMAND, START).is_some());
        assert!(pairing.cancel(&COMMAND));
        assert_eq!(pairing.shown(&COMMAND, START), None);
        assert_eq!(Pairing::new().shown(&laptop(), START), None);
    }

    /// L32: the new browser is told the name of the paired browser that
    /// started its pairing, and no name for one that a command started.
    #[test]
    fn a_pairing_names_the_paired_browser_that_started_it() {
        assert_eq!(Pairing::new().started_by(), None);
        assert_eq!(started().started_by(), None);
        let mut pairing = started_in_a_web_view();
        assert_eq!(pairing.started_by(), Supplied::name("Laptop").as_ref());
        pairing.enter(CODE, phone(), START);
        assert_eq!(pairing.started_by(), Supplied::name("Laptop").as_ref());
        assert!(pairing.cancel(&laptop()));
        assert_eq!(pairing.started_by(), None);
    }

    /// L31: any web view of the paired browser that started a pairing
    /// approves or cancels it, and no other place does.
    #[test]
    fn only_the_paired_browser_that_started_a_pairing_approves_or_cancels_it() {
        let mut pairing = started_in_a_web_view();
        pairing.enter(CODE, phone(), START);
        pairing.events();
        for other in others() {
            assert_eq!(pairing.approve(&other, None), None, "{other:?}");
            assert!(!pairing.cancel(&other), "{other:?}");
        }
        assert_eq!(pairing.events(), []);
        assert_eq!(pairing.status(&phone().key), Status::Waiting);
        assert_eq!(pairing.approve(&laptop(), None), Some(phone()));
        assert!(pairing.cancel(&laptop()));
        assert_eq!(
            pairing.events(),
            [ended(laptop(), Ending::Unpaired(Why::CANCELLED))]
        );
    }

    /// L34: a pairing that a paired browser started is cancelled when
    /// that browser has not been there for five minutes, and not a
    /// millisecond before, at either stage. The five minutes run from
    /// when it was last there, and only its own being there counts.
    #[test]
    fn a_pairing_is_cancelled_when_its_browser_was_away_five_minutes() {
        assert_eq!(AWAY_MOST, Duration::from_secs(300));
        let cancelled = || [ended(laptop(), Ending::Unpaired(Why::CANCELLED))];
        // Never there after the start.
        let mut pairing = started_in_a_web_view();
        pairing.away(START + AWAY_MOST - MILLI);
        assert_eq!(pairing.events(), []);
        pairing.away(START + AWAY_MOST);
        assert_eq!(pairing.events(), cancelled());
        assert_eq!(pairing.shown(&laptop(), START), None);
        assert_eq!(pairing.enter(CODE, phone(), START), Entry::Refused);
        pairing.away(START + 2 * AWAY_MOST);
        assert_eq!(pairing.events(), [], "once");

        // There for a while, and with a browser waiting.
        let mut pairing = started_in_a_web_view();
        let last = START + Duration::from_secs(60);
        assert_eq!(pairing.enter(CODE, phone(), last), Entry::Waiting);
        pairing.events();
        pairing.seen(&laptop(), last);
        for other in others() {
            pairing.seen(&other, last + AWAY_MOST);
        }
        pairing.away(last + AWAY_MOST - MILLI);
        assert_eq!(pairing.events(), []);
        assert_eq!(pairing.status(&phone().key), Status::Waiting);
        pairing.away(last + AWAY_MOST);
        assert_eq!(pairing.events(), cancelled());
        assert_eq!(pairing.status(&phone().key), Status::Ended);
        assert_eq!(pairing.approve(&laptop(), None), None);

        // One that keeps coming back is never away.
        let mut pairing = started_in_a_web_view();
        for minutes in 1..=4 {
            let now = START + minutes * (AWAY_MOST - MILLI);
            pairing.away(now);
            pairing.seen(&laptop(), now);
        }
        assert_eq!(pairing.events(), []);
    }

    /// L34: a pairing that a command started is unaffected: no web view
    /// is there for it, and it is not cancelled for that.
    #[test]
    fn a_pairing_a_command_started_is_not_cancelled_for_being_away() {
        for mut pairing in [started(), entered()] {
            pairing.away(START + 100 * AWAY_MOST);
            assert_eq!(pairing.events(), []);
            assert!(pairing.shown(&COMMAND, START).is_some());
        }
        let mut none = Pairing::new();
        none.away(START + AWAY_MOST);
        none.seen(&laptop(), START);
        assert_eq!(none.events(), []);
    }

    /// A paired browser's web views are shown how its pairing ended,
    /// each way it can end, until another paired browser's pairing ends.
    /// The ending of a command's pairing is not kept.
    #[test]
    fn how_a_paired_browsers_pairing_ended_is_kept_for_it() {
        let by = || Supplied::name("Laptop");
        assert_eq!(Pairing::new().ended(&laptop()), None);
        let mut pairing = started_in_a_web_view();
        assert_eq!(pairing.ended(&laptop()), None, "it is under way");
        pairing.turn(START + CODE_LASTS);
        let expired = Ending::Unpaired(Why::EXPIRED);
        assert_eq!(pairing.ended(&laptop()), Some(&expired));
        for other in others() {
            assert_eq!(pairing.ended(&other), None, "{other:?}");
        }

        // A command's pairing took its place, and ended too.
        pairing.start(laptop(), by(), code(CODE), here(), START);
        pairing.start(COMMAND, None, code(CODE), here(), START);
        let replaced = Ending::Unpaired(Why::REPLACED);
        assert_eq!(pairing.ended(&laptop()), Some(&replaced));
        assert!(pairing.cancel(&COMMAND));
        assert_eq!(pairing.ended(&laptop()), Some(&replaced));
        assert_eq!(pairing.ended(&COMMAND), None);

        // Approved, and then not saved.
        pairing.start(laptop(), by(), code(CODE), here(), START);
        pairing.enter(CODE, phone(), START);
        let approved = pairing.approve(&laptop(), None).unwrap();
        pairing.saved(approved.clone(), Ok(()));
        assert_eq!(pairing.ended(&laptop()), Some(&Ending::Paired(approved)));
        pairing.start(laptop(), by(), code(CODE), here(), START);
        pairing.enter(CODE, phone(), START);
        let approved = pairing.approve(&laptop(), None).unwrap();
        pairing.saved(approved, Err("disk full".to_owned()));
        let failed = Ending::Failed("disk full".to_owned());
        assert_eq!(pairing.ended(&laptop()), Some(&failed));

        // Another paired browser's pairing ended since.
        let other = Starter::browser(&phone());
        pairing.start(
            other.clone(),
            Supplied::name("Phone"),
            code(CODE),
            here(),
            START,
        );
        assert!(pairing.cancel(&other));
        assert_eq!(pairing.ended(&laptop()), None);
        let cancelled = Ending::Unpaired(Why::CANCELLED);
        assert_eq!(pairing.ended(&other), Some(&cancelled));
    }

    /// The code's two minutes and the new browser's five are judged
    /// before the paired browser's being away: a pairing that reached
    /// both at once ended for the first.
    #[test]
    fn a_pairing_that_ran_out_is_not_cancelled_for_being_away() {
        let mut pairing = started_in_a_web_view();
        pairing.enter(CODE, phone(), START);
        pairing.events();
        pairing.turn(START + APPROVAL_WITHIN);
        pairing.away(START + AWAY_MOST);
        assert_eq!(
            pairing.events(),
            [ended(laptop(), Ending::Unpaired(Why::UNANSWERED))]
        );
        assert_eq!(pairing.status(&phone().key), Status::Unanswered);
    }
}
