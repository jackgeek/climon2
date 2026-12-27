//! What the relay's keys do on its dashboard (#510; resolution #408,
//! RT10-13): pure, given the box open over the panes and what the relay
//! shows. Pair mints an invitation, and while one is live its box is in the
//! foreground: pair mints a new one, Escape cancels it and stop still
//! stops; nothing else acts. Forget opens a
//! box listing the remembered hub monitors; choosing one asks whether the
//! user is sure. Stop asks for confirmation, defaulting to Cancel, only
//! while a hub monitor is linked.

use crate::keys::Key;
use climon2_core::pairing::HubMonitor;
use climon2_link::PublicKey;

/// The box open over the panes, other than the pair box, which is open
/// while an invitation is live.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum Over {
    #[default]
    Nothing,
    /// The remembered hub monitors, the one at `chosen` marked.
    Forget { chosen: usize },
    /// Whether to forget `hub`, named `name`; `forget` when the Forget
    /// button is chosen rather than Cancel.
    Sure {
        hub: PublicKey,
        name: String,
        forget: bool,
    },
    /// Whether to stop the relay while a hub monitor is linked; `stop` when
    /// the Stop button is chosen rather than Cancel.
    Stop { stop: bool },
}

/// What a key asks the relay to do, beyond changing the box.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Act {
    Nothing,
    Invitation(Invite),
    Links(Change),
    /// Open the prompt the transport plugin has waiting, if it has one.
    SignIn,
    Stop,
}

/// What a key does to the invitation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Invite {
    Mint,
    /// Cancel the live invitation.
    Cancel,
}

/// What a key does to the relay's links.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Change {
    Cut,
    Accept,
    Forget(PublicKey),
}

/// What the relay shows that its keys depend on.
pub(crate) struct Context<'a> {
    /// Whether an invitation is live, so the pair box is open.
    pub(crate) pairing: bool,
    /// Whether a hub monitor is linked.
    pub(crate) linked: bool,
    pub(crate) remembered: &'a [HubMonitor],
}

/// The box `key` leaves open over the panes, from `over`, and what it asks
/// the relay to do.
pub(crate) fn press(over: &Over, key: Key, context: &Context) -> (Over, Act) {
    match over {
        Over::Nothing => nothing_open(key, context),
        Over::Forget { chosen } => (forget(*chosen, key, context.remembered), Act::Nothing),
        Over::Sure { hub, name, forget } => sure(*hub, name, *forget, key),
        Over::Stop { stop } => {
            let (stop, chosen) = choose(*stop, key);
            let act = [Act::Nothing, Act::Stop][usize::from(chosen)].clone();
            (left(key, Over::Stop { stop }), act)
        }
    }
}

/// With no box of the user's open: the pair box's keys while an
/// invitation is live, otherwise the panes'.
fn nothing_open(key: Key, context: &Context) -> (Over, Act) {
    if context.pairing {
        return pairing(key, context.linked);
    }
    panes(key, context.linked)
}

/// With the pair box open: pair mints a new invitation, Escape cancels it
/// and stop works as it does on the panes; nothing else acts.
fn pairing(key: Key, linked: bool) -> (Over, Act) {
    match key {
        Key::Pair => (Over::Nothing, Act::Invitation(Invite::Mint)),
        Key::Escape => (Over::Nothing, Act::Invitation(Invite::Cancel)),
        Key::Stop => panes(key, linked),
        _ => (Over::Nothing, Act::Nothing),
    }
}

/// With nothing over the panes: forget opens its box, stop asks first
/// while a hub monitor is `linked`, and each other letter acts.
fn panes(key: Key, linked: bool) -> (Over, Act) {
    match key {
        Key::Forget => (Over::Forget { chosen: 0 }, Act::Nothing),
        Key::Stop => [
            (Over::Nothing, Act::Stop),
            (Over::Stop { stop: false }, Act::Nothing),
        ][usize::from(linked)]
        .clone(),
        Key::SignIn => (Over::Nothing, Act::SignIn),
        key => (Over::Nothing, letter(key)),
    }
}

/// What the pair, cut and accept letters ask; nothing for any other key.
fn letter(key: Key) -> Act {
    match key {
        Key::Pair => Act::Invitation(Invite::Mint),
        Key::Cut => Act::Links(Change::Cut),
        Key::Accept => Act::Links(Change::Accept),
        _ => Act::Nothing,
    }
}

/// Asked whether they are sure they want to forget `hub`, named `name`,
/// with Forget chosen when `forget`: the side arrows choose, Enter answers
/// and Escape cancels.
fn sure(hub: PublicKey, name: &str, forget: bool, key: Key) -> (Over, Act) {
    let (forget, chosen) = choose(forget, key);
    let act = [Act::Nothing, Act::Links(Change::Forget(hub))][usize::from(chosen)].clone();
    let open = Over::Sure {
        hub,
        name: name.to_owned(),
        forget,
    };
    (left(key, open), act)
}

/// In the forget box: the arrows move the mark over `remembered`, Enter
/// asks whether the user is sure of the one marked, defaulting to Cancel,
/// and Escape closes the box.
fn forget(chosen: usize, key: Key, remembered: &[HubMonitor]) -> Over {
    match key {
        Key::Up | Key::Down => Over::Forget {
            chosen: moved(chosen, key, remembered.len()),
        },
        Key::Enter => sure_of(remembered.get(chosen)),
        Key::Escape => Over::Nothing,
        _ => Over::Forget { chosen },
    }
}

/// Where Up or Down, `key`, moves the mark at `chosen` in a list of
/// `count`: one step, staying within the list.
fn moved(chosen: usize, key: Key, count: usize) -> usize {
    let step = [chosen.saturating_sub(1), chosen + 1][usize::from(key == Key::Down)];
    step.min(count.saturating_sub(1))
}

/// Whether the user is sure they want to forget `hub`, with Cancel
/// chosen; no box when nobody is marked.
fn sure_of(hub: Option<&HubMonitor>) -> Over {
    hub.map_or(Over::Nothing, |hub| asking(hub, false))
}

/// The box that asks whether the user is sure they want to forget `hub`,
/// the Forget button chosen when `forget`.
fn asking(hub: &HubMonitor, forget: bool) -> Over {
    Over::Sure {
        hub: PublicKey::from_bytes(*hub.public_key.as_bytes()),
        name: hub.name.clone(),
        forget,
    }
}

/// In a box with Cancel and an action: the side arrows move between them,
/// from `action` chosen or not. The choice now, and whether the action was
/// taken: Enter on it.
fn choose(action: bool, key: Key) -> (bool, bool) {
    match key {
        Key::Left | Key::Right => (!action, false),
        Key::Enter => (action, action),
        _ => (action, false),
    }
}

/// The box `open` stays open, unless `key` closed it: Enter answers it
/// and Escape cancels it.
fn left(key: Key, open: Over) -> Over {
    match key {
        Key::Enter | Key::Escape => Over::Nothing,
        _ => open,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use climon2_core::pairing::PublicKey as StoredKey;

    fn hub(byte: u8, name: &str) -> HubMonitor {
        HubMonitor {
            public_key: StoredKey::new([byte; 32]),
            name: name.to_owned(),
            paired_at: 0,
            last_linked_at: None,
        }
    }

    fn key(byte: u8) -> PublicKey {
        PublicKey::from_bytes([byte; 32])
    }

    fn context(pairing: bool, linked: bool, remembered: &[HubMonitor]) -> Context<'_> {
        Context {
            pairing,
            linked,
            remembered,
        }
    }

    fn idle() -> Context<'static> {
        context(false, false, &[])
    }

    /// RT3, RT11: with nothing open each letter acts, and stop stops at
    /// once while nobody is linked (RT13).
    #[test]
    fn with_nothing_open_each_letter_acts() {
        for (key, act) in [
            (Key::Pair, Act::Invitation(Invite::Mint)),
            (Key::Cut, Act::Links(Change::Cut)),
            (Key::Accept, Act::Links(Change::Accept)),
            (Key::SignIn, Act::SignIn),
            (Key::Backspace, Act::Nothing),
            (Key::Stop, Act::Stop),
            (Key::Escape, Act::Nothing),
            (Key::Enter, Act::Nothing),
            (Key::Up, Act::Nothing),
        ] {
            assert_eq!(press(&Over::Nothing, key, &idle()), (Over::Nothing, act));
        }
        assert_eq!(
            press(&Over::Nothing, Key::Forget, &idle()),
            (Over::Forget { chosen: 0 }, Act::Nothing)
        );
    }

    /// RLY-05, PAIR-02 (RT10): the pair box stays in the foreground: pair
    /// mints anew, Escape cancels, stop stops as ever, and no other key
    /// acts.
    #[test]
    fn rly_05_the_pair_box_mints_again_or_cancels_and_nothing_else() {
        let pairing = context(true, true, &[]);
        for (key, act) in [
            (Key::Pair, Act::Invitation(Invite::Mint)),
            (Key::Escape, Act::Invitation(Invite::Cancel)),
            (Key::Cut, Act::Nothing),
            (Key::Accept, Act::Nothing),
            (Key::Forget, Act::Nothing),
            (Key::SignIn, Act::Nothing),
            (Key::Enter, Act::Nothing),
        ] {
            assert_eq!(press(&Over::Nothing, key, &pairing), (Over::Nothing, act));
        }
        assert_eq!(
            press(&Over::Nothing, Key::Stop, &pairing),
            (Over::Stop { stop: false }, Act::Nothing),
            "linked, stop asks"
        );
        let unlinked = context(true, false, &[]);
        assert_eq!(
            press(&Over::Nothing, Key::Stop, &unlinked),
            (Over::Nothing, Act::Stop)
        );
    }

    /// RLY-05 (RT13): while a hub monitor is linked stop asks first, with
    /// Cancel chosen; Enter on Cancel, or Escape, closes the box and the
    /// relay runs on, and Enter on Stop stops it.
    #[test]
    fn rly_05_stop_asks_while_linked_defaulting_to_cancel() {
        let linked = context(false, true, &[]);
        let asked = press(&Over::Nothing, Key::Stop, &linked);
        assert_eq!(asked, (Over::Stop { stop: false }, Act::Nothing));
        let cancel = Over::Stop { stop: false };
        let stop = Over::Stop { stop: true };
        assert_eq!(
            press(&cancel, Key::Enter, &linked),
            (Over::Nothing, Act::Nothing)
        );
        assert_eq!(
            press(&cancel, Key::Right, &linked),
            (stop.clone(), Act::Nothing)
        );
        assert_eq!(
            press(&stop, Key::Left, &linked),
            (cancel.clone(), Act::Nothing)
        );
        assert_eq!(
            press(&stop, Key::Enter, &linked),
            (Over::Nothing, Act::Stop)
        );
        assert_eq!(
            press(&stop, Key::Escape, &linked),
            (Over::Nothing, Act::Nothing)
        );
        assert_eq!(press(&stop, Key::Stop, &linked), (stop, Act::Nothing));
    }

    /// RLY-05 (RT12): the forget box marks one remembered hub monitor at a
    /// time, the arrows moving the mark within the list; Enter asks whether
    /// the user is sure, with Cancel chosen, and Escape closes the box.
    #[test]
    fn rly_05_the_forget_box_chooses_a_hub_monitor_and_asks_if_sure() {
        let remembered = [hub(1, "laptop"), hub(2, "desk"), hub(3, "tablet")];
        let open = context(false, true, &remembered);
        let at = |chosen| Over::Forget { chosen };
        let moved = |from, key| press(&at(from), key, &open);
        assert_eq!(moved(0, Key::Down), (at(1), Act::Nothing));
        assert_eq!(moved(1, Key::Down), (at(2), Act::Nothing));
        assert_eq!(moved(2, Key::Down), (at(2), Act::Nothing));
        assert_eq!(moved(2, Key::Up), (at(1), Act::Nothing));
        assert_eq!(moved(0, Key::Up), (at(0), Act::Nothing));
        assert_eq!(moved(1, Key::Stop), (at(1), Act::Nothing));
        assert_eq!(moved(1, Key::Escape), (Over::Nothing, Act::Nothing));
        let sure = Over::Sure {
            hub: key(2),
            name: "desk".into(),
            forget: false,
        };
        assert_eq!(moved(1, Key::Enter), (sure, Act::Nothing));
    }

    /// A forget box with nobody remembered keeps its mark at the top, and
    /// Enter closes it; a mark past the end chooses nobody.
    #[test]
    fn a_forget_box_with_nobody_remembered_chooses_nobody() {
        let empty = idle();
        let top = Over::Forget { chosen: 0 };
        assert_eq!(press(&top, Key::Down, &empty), (top.clone(), Act::Nothing));
        assert_eq!(press(&top, Key::Up, &empty), (top.clone(), Act::Nothing));
        assert_eq!(
            press(&top, Key::Enter, &empty),
            (Over::Nothing, Act::Nothing)
        );
        let shrunk = [hub(1, "laptop")];
        let past = Over::Forget { chosen: 3 };
        let context = context(false, false, &shrunk);
        assert_eq!(
            press(&past, Key::Up, &context),
            (Over::Forget { chosen: 0 }, Act::Nothing)
        );
    }

    /// RLY-05, STO-03 (RT12): asked whether they are sure, the user
    /// forgets only with Enter on Forget; Cancel is chosen first.
    #[test]
    fn rly_05_forgetting_needs_forget_chosen_then_enter() {
        let sure = |forget| Over::Sure {
            hub: key(2),
            name: "desk".into(),
            forget,
        };
        let open = idle();
        assert_eq!(
            press(&sure(false), Key::Enter, &open),
            (Over::Nothing, Act::Nothing)
        );
        assert_eq!(
            press(&sure(false), Key::Left, &open),
            (sure(true), Act::Nothing)
        );
        assert_eq!(
            press(&sure(true), Key::Right, &open),
            (sure(false), Act::Nothing)
        );
        assert_eq!(
            press(&sure(true), Key::Enter, &open),
            (Over::Nothing, Act::Links(Change::Forget(key(2))))
        );
        assert_eq!(
            press(&sure(true), Key::Escape, &open),
            (Over::Nothing, Act::Nothing)
        );
        assert_eq!(
            press(&sure(true), Key::Down, &open),
            (sure(true), Act::Nothing)
        );
    }
}
