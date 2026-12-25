//! What a web view asks of the relays (#1409; resolution #1135, "The
//! links dialog", "Pairing runs" and "Records"): the monitor library
//! pairs, edits, disconnects, reconnects and forgets as it does for a
//! terminal monitor's links dialog. What is decided here:
//!
//! - Nothing is dialled for a `relay_pair` without an address or with what
//!   is no PIN, in the words of a terminal monitor.
//! - One pairing runs at a time. A second is refused as `busy` before the
//!   library is asked, and changes nothing.
//! - A pairing that was begun belongs to the web monitor: it ends whether
//!   its web view stays or not, and what it came to is recorded either
//!   way. Only its web view is told, if it is still there.
//! - A change to a relay that is no longer remembered is `gone`, in the
//!   library's words.
//! - Everything asked is handed on for the record with the paired browser
//!   that asked, done or not. A PIN is in none of it.
use super::{
    library::{
        Action, Change as Does, HolderId, LinkNews, Linking as Asks, Paired, PublicKey,
        links::Unchanged,
    },
    links::{NAME_MOST, key},
    stepped::Stepped,
    viewers::{Sessions, Viewers},
};
use crate::{
    asked::{Answer, Code, Refusal},
    board::{REASON_MOST, within},
    linking::{Asked, Change, Done, Entered, Key, Linking, Outcome, UNDER_WAY, Who, With},
    showing::{Exchange, Viewing},
    supplied::Supplied,
};
use serde_json::json;

/// Why a PIN was not taken, and why a pairing with no address was not
/// started: a terminal monitor's words (links-dialog.md, "Forms").
const NOT_A_PIN: &str = "a PIN is 8 digits; hyphens and spaces are ignored";
const NO_ADDRESS: &str = "type the address that reaches the relay";

/// The `relay_pair` whose pairing runs: the web view that asked, the
/// number of its request and its paired browser.
#[derive(Debug)]
struct Running {
    view: Viewing,
    id: u64,
    by: Who,
}

/// What a `relay_pair` came to, for the web view that asked.
pub(super) type Came = (Viewing, u64, Outcome);

/// What the web views asked of the relays, as far as it is not over.
#[derive(Debug, Default)]
pub(super) struct Linkings {
    /// The pairing under way.
    running: Option<Running>,
    /// What the library said last of a change to a relay.
    changed: Option<Result<(), String>>,
    /// What the library said of a pairing: that it did not start, or what
    /// it came to.
    paired: Option<Result<Paired, String>>,
    /// What the pairings that ended came to, until their web views are
    /// told.
    came: Vec<Came>,
    /// What is to be recorded.
    done: Vec<Done>,
}

impl Linkings {
    /// The library said `news` of what was asked of a relay.
    pub(super) fn heard(&mut self, news: LinkNews) {
        match news {
            LinkNews::Changed => self.changed = Some(Ok(())),
            LinkNews::Refused(why) => self.changed = Some(Err(why)),
            LinkNews::Paired(paired) => self.paired = Some(Ok(paired)),
            LinkNews::Unpaired(why) => self.paired = Some(Err(why)),
        }
    }

    /// The pairing under way is over, if the library said what it came
    /// to.
    fn over(&mut self) {
        let Some(paired) = self.paired.take() else {
            return;
        };
        if let Some(running) = self.running.take() {
            let paired = paired.map_err(|why| refused(Code::Unavailable, &why));
            self.ends(running, paired);
        }
    }

    /// The pairing `running` is over, and came to `paired`.
    fn ends(&mut self, running: Running, paired: Result<Paired, Refusal>) {
        let Running { view, id, by } = running;
        let named = paired.as_ref().ok();
        self.done.push(Done {
            by,
            did: "paired",
            relay: named.map(|paired| Supplied::new(&paired.name)),
            fingerprint: named.map(|paired| paired.fingerprint.clone()),
            refused: paired
                .as_ref()
                .err()
                .map(|refusal| reason(refusal.text.as_deref())),
        });
        self.came
            .push((view, id, paired.map(|paired| fields(&paired))));
    }
}

/// What the `result` of a `relay_pair` holds of the relay it paired with:
/// its key, the name it is remembered by, the name it suggested, its key
/// fingerprint, and whether it was remembered already.
fn fields(paired: &Paired) -> Vec<crate::asked::Field> {
    vec![
        ("relay", json!(key(&paired.relay))),
        ("name", json!(within(&paired.name, NAME_MOST))),
        ("suggested", json!(within(&paired.suggested, NAME_MOST))),
        ("fingerprint", json!(paired.fingerprint)),
        ("known", json!(paired.known)),
    ]
}

/// Why something was not done, as a record holds it.
fn reason(why: Option<&str>) -> Supplied {
    Supplied::new(why.unwrap_or_default())
}

fn refused(code: Code, why: &str) -> Refusal {
    Refusal {
        code,
        text: Some(within(why, REASON_MOST)),
    }
}

/// Why the library did not make `change`, for `why`: the relay is gone
/// when it is no longer remembered, a name or an address is refused, and
/// anything else cannot be done now.
fn unchanged(change: &Change, why: &str) -> Refusal {
    let forgotten = why == Unchanged::Forgotten.to_string();
    let code = match (forgotten, change) {
        (true, _) => Code::Gone,
        (false, Change::Edit { .. }) => Code::Invalid,
        (false, _) => Code::Unavailable,
    };
    refused(code, why)
}

/// `change` as the library is asked for it.
fn does(change: Change) -> Does {
    match change {
        Change::Edit { name, address } => Does::Edit { name, address },
        Change::Disconnect => Does::Disconnect,
        Change::Reconnect => Does::Reconnect,
        Change::Forget => Does::Forget,
    }
}

impl Stepped {
    /// Does what the web view `view`, the library's `holder`, asks of the
    /// relays. A change has its answer at once. A pairing has none: what
    /// it came to is told later ([`Self::linked`]).
    pub(super) fn links_as(
        &mut self,
        (view, holder): (Viewing, HolderId),
        asked: Asked,
        views: &Viewers<HolderId>,
    ) -> Option<Answer> {
        let Asked { by, linking } = asked;
        match linking {
            Linking::Relay(relay, change) => Some(self.changes(holder, by, relay, change, views)),
            Linking::Pair { id, with, pin } => {
                let running = Running { view, id, by };
                match self.pairs(holder, with, pin, views) {
                    Ok(()) => self.linking.running = Some(running),
                    Err(refusal) => self.linking.ends(running, Err(refusal)),
                }
                None
            }
        }
    }

    /// Makes `change` to the relay with the key `relay` for the paired
    /// browser `by`, and hands it on for the record.
    fn changes(
        &mut self,
        holder: HolderId,
        by: Who,
        relay: Key,
        change: Change,
        views: &Viewers<HolderId>,
    ) -> Answer {
        let relay = PublicKey::from_bytes(relay.0);
        let name = self.remembered(&relay).map(|(name, _)| name);
        // A relay that is not remembered is asked nothing: a change to it
        // is refused in the same words whichever it is.
        let refused = match name {
            None => Some(Unchanged::Forgotten.to_string()),
            Some(_) => self.asked(holder, Asks::Relay(relay, does(change.clone())), views),
        };
        self.linking.done.push(Done {
            by,
            did: change.done(),
            relay: name.as_deref().map(Supplied::new),
            fingerprint: Some(relay.fingerprint()),
            refused: refused.as_deref().map(|why| reason(Some(why))),
        });
        refused.map_or(Ok(()), |why| Err(unchanged(&change, &why)))
    }

    /// Asks the library for `asks`, and gives why it was not done, if it
    /// was not.
    fn asked(&mut self, holder: HolderId, asks: Asks, views: &Viewers<HolderId>) -> Option<String> {
        let events = self.acts(holder, Action::Link(asks), views);
        self.hears(events);
        self.linking.changed.take().and_then(Result::err)
    }

    /// The name and the address of the relay with the key `relay`, if it
    /// is remembered.
    fn remembered(&self, relay: &PublicKey) -> Option<(String, String)> {
        let mut relays = self.monitor.relays().into_iter();
        let known = relays.find(|known| known.relay == *relay)?;
        Some((known.name, known.address))
    }

    /// The address to pair at `with`: the one typed, or the one that the
    /// relay to pair with again is remembered at.
    fn address(&self, with: Option<With>) -> Result<String, Refusal> {
        match with {
            None => Err(refused(Code::Invalid, NO_ADDRESS)),
            Some(With::New(address)) => typed(&address),
            Some(With::Again(relay)) => {
                let known = self.remembered(&PublicKey::from_bytes(relay.0));
                let gone = || refused(Code::Gone, &Unchanged::Forgotten.to_string());
                known.map(|(_, address)| address).ok_or_else(gone)
            }
        }
    }

    /// Begins the pairing `with` by `pin`, unless one runs, or there is
    /// nothing to dial or no PIN: then nothing is dialled.
    fn pairs(
        &mut self,
        holder: HolderId,
        with: Option<With>,
        pin: Entered,
        views: &Viewers<HolderId>,
    ) -> Result<(), Refusal> {
        if self.linking.running.is_some() {
            return Err(refused(Code::Busy, UNDER_WAY));
        }
        let address = self.address(with)?;
        let pin = pin.0.ok_or_else(|| refused(Code::Invalid, NOT_A_PIN))?;
        let events = self.acts(holder, Action::Link(Asks::Pair { address, pin }), views);
        self.hears(events);
        // The library says at once only that it did not start.
        let begun = self.linking.paired.take().and_then(Result::err);
        begun.map_or(Ok(()), |why| Err(refused(Code::Unavailable, &why)))
    }

    /// The pairing under way is over, if the library said what it came
    /// to.
    pub(super) fn paired(&mut self) {
        self.linking.over();
    }

    /// What the pairings that ended came to, and what is to be recorded,
    /// since the last call.
    pub(super) fn linked(&mut self) -> (Vec<Came>, Vec<Done>) {
        let Linkings { came, done, .. } = &mut self.linking;
        (std::mem::take(came), std::mem::take(done))
    }
}

/// The address `address` as it was typed, when there is one.
fn typed(address: &str) -> Result<String, Refusal> {
    match address.trim() {
        "" => Err(refused(Code::Invalid, NO_ADDRESS)),
        address => Ok(address.to_owned()),
    }
}

impl<H: Copy + Eq> Viewers<H> {
    /// Leaves on `exchange` what the pairings that ended came to, each for
    /// its web view, and what the loop is to record.
    pub(super) fn linked<S: Sessions<Holder = H>>(&self, sessions: &mut S, exchange: &Exchange) {
        let (came, done) = sessions.linked();
        for (view, id, outcome) in came {
            exchange.paired(view, id, outcome);
        }
        for done in done {
            exchange.linked(done);
        }
    }
}

#[cfg(test)]
mod tests {
    // WLINK-03 and WLINK-04 of the web monitor acceptance documents, in the
    // crate: against the monitor library itself, on a home of the test's
    // own that remembers one relay which no monitor dials, and against an
    // address where nothing listens. That a relay is paired with and
    // linked is proved at the Web layer
    // (`climon2-e2e/tests/web_links_dialog.rs`). Each expectation is
    // written from those rows, from resolution #1135 and from
    // links-dialog.md.
    use super::super::{
        library::SessionState,
        links::tests::{KEY, remembers, two},
        stepped::tests::Stood,
    };
    use super::*;
    use crate::{
        library::Pin,
        linking::tests::who,
        showing::{Ask, Line, Listed, Request},
    };
    use climon2_test_term::give_up;

    /// Where nothing listens.
    const NOWHERE: &str = "127.0.0.1:1";

    fn asks(linking: Linking) -> Ask {
        Ask::Request(Request::Listed(Listed::Relay(Asked { by: who(), linking })))
    }

    /// What `line` is answered when it asks for `change` of the relay with
    /// the key of bytes `byte`.
    fn changes(stood: &mut Stood, line: &Line, byte: u8, change: Change) -> Answer {
        line.ask(asks(Linking::Relay(Key([byte; 32]), change)));
        stood.turn();
        line.answer().expect("one answer")
    }

    fn pair(id: u64, with: Option<With>, pin: &str) -> Ask {
        let pin = Entered(Pin::parse(pin));
        asks(Linking::Pair { id, with, pin })
    }

    fn renamed(name: &str) -> Change {
        Change::Edit {
            name: Some(name.to_owned()),
            address: None,
        }
    }

    fn refusal(code: Code, text: &str) -> Refusal {
        Refusal {
            code,
            text: Some(text.to_owned()),
        }
    }

    /// What was handed on for the record since this was last read: what
    /// was done, to which relay, and why not.
    fn recorded(stood: &Stood) -> Vec<(&'static str, Option<String>, Option<String>)> {
        let done = stood.exchange.links().into_iter();
        done.map(|done| {
            assert_eq!(done.by, who());
            let text = |text: Supplied| text.text().to_owned();
            (done.did, done.relay.map(text), done.refused.map(text))
        })
        .collect()
    }

    fn named(stood: &Stood) -> Vec<String> {
        let relays = stood.stepped.monitor.relays().into_iter();
        relays.map(|relay| relay.name).collect()
    }

    const FORGOTTEN: &str = "this relay is no longer remembered";

    /// WLINK-04: an edit, a disconnect, a reconnect and a forget are made
    /// as a terminal monitor makes them, answered at once, and handed on
    /// for the record with the relay's name and fingerprint. A name that
    /// no relay can have is refused in the library's words and changes
    /// nothing.
    #[test]
    fn wlink_04_each_change_is_made_answered_and_recorded() {
        let (mut stood, [line, _other]) = two();
        assert_eq!(changes(&mut stood, &line, 7, renamed("desk")), Ok(()));
        give_up::wait_for("the new name", || {
            stood.turn();
            (named(&stood) == ["desk"]).then_some(())
        });
        let local = "a relay cannot be named local: that name is this machine's";
        assert_eq!(
            changes(&mut stood, &line, 7, renamed("Local")),
            Err(refusal(Code::Invalid, local))
        );
        assert_eq!(changes(&mut stood, &line, 7, Change::Reconnect), Ok(()));
        assert_eq!(changes(&mut stood, &line, 7, Change::Disconnect), Ok(()));
        let fingerprint = PublicKey::from_bytes(KEY).fingerprint();
        let done = stood.exchange.links();
        assert!(
            done.iter()
                .all(|done| done.fingerprint.as_ref() == Some(&fingerprint))
        );
        assert_eq!(done.len(), 4);
        stood.exchange.clone().linked(done[0].clone());
        assert_eq!(
            recorded(&stood),
            [("edited", Some("laptop".to_owned()), None)]
        );
        assert_eq!(changes(&mut stood, &line, 7, Change::Forget), Ok(()));
        assert_eq!(
            recorded(&stood),
            [("forgotten", Some("desk".to_owned()), None)]
        );
        give_up::wait_for("the relay to be gone", || {
            stood.turn();
            named(&stood).is_empty().then_some(())
        });
    }

    /// WLINK-04: an edit, a disconnect and a reconnect of a relay that is
    /// no longer remembered are refused as `gone`, in the library's words,
    /// and recorded as not done. Forgetting it again succeeds and says
    /// nothing.
    #[test]
    fn wlink_04_a_relay_forgotten_meanwhile_is_gone() {
        let (mut stood, [line, other]) = two();
        assert_eq!(changes(&mut stood, &other, 7, Change::Forget), Ok(()));
        let gone = || Err(refusal(Code::Gone, FORGOTTEN));
        // The store says so at once, whatever this monitor still lists.
        assert_eq!(changes(&mut stood, &line, 7, renamed("desk")), gone());
        give_up::wait_for("the relay to be gone", || {
            stood.turn();
            named(&stood).is_empty().then_some(())
        });
        recorded(&stood);
        for (change, did) in [
            (renamed("desk"), "edited"),
            (Change::Disconnect, "disconnected"),
            (Change::Reconnect, "reconnected"),
            (Change::Forget, "forgotten"),
        ] {
            assert_eq!(changes(&mut stood, &line, 7, change), gone(), "{did}");
            let why = Some(FORGOTTEN.to_owned());
            assert_eq!(recorded(&stood), [(did, None, why)]);
        }
        // One that was never remembered is gone too.
        assert_eq!(changes(&mut stood, &line, 9, Change::Disconnect), gone());
    }

    /// WLINK-04: a relay that forgot this home is not reconnected: that
    /// cannot be done now, in the library's words.
    #[test]
    fn wlink_04_a_relay_that_forgot_this_home_is_not_reconnected() {
        let (mut stood, [line, _other]) = two();
        remembers(stood.home(), true);
        give_up::wait_for("the relay to be marked", || {
            stood.turn();
            let relays = stood.stepped.monitor.relays();
            (relays[0].value == Some(SessionState::PairAgain)).then_some(())
        });
        let first = "the relay no longer remembers this monitor: pair with it again";
        assert_eq!(
            changes(&mut stood, &line, 7, Change::Reconnect),
            Err(refusal(Code::Unavailable, first))
        );
    }

    /// WLINK-03: nothing is dialled for a pairing with no address, with
    /// what is no PIN, or again with a relay that is not remembered. Its
    /// web view is told why under the number of its request, it is
    /// recorded as not done, and another pairing may follow at once.
    #[test]
    fn wlink_03_a_pairing_without_an_address_or_a_pin_dials_nothing() {
        let (mut stood, [line, _other]) = two();
        let new = |address: &str| Some(With::New(address.to_owned()));
        let not_a_pin = "a PIN is 8 digits; hyphens and spaces are ignored";
        let no_address = "type the address that reaches the relay";
        for (id, with, pin, code, why) in [
            (1, None, "12345678", Code::Invalid, no_address),
            (2, new(" \t"), "12345678", Code::Invalid, no_address),
            (3, new(NOWHERE), "1234", Code::Invalid, not_a_pin),
            (4, Some(With::Again(Key(KEY))), "", Code::Invalid, not_a_pin),
            (
                5,
                Some(With::Again(Key([9; 32]))),
                "12345678",
                Code::Gone,
                FORGOTTEN,
            ),
            // The address is judged before the PIN, as in a terminal monitor.
            (6, None, "", Code::Invalid, no_address),
        ] {
            line.ask(pair(id, with, pin));
            stood.turn();
            assert_eq!(line.answer(), None, "a pairing is not answered so");
            assert_eq!(line.paired(id), Some(Err(refusal(code, why))), "{id}");
            assert_eq!(recorded(&stood), [("paired", None, Some(why.to_owned()))]);
            assert!(stood.stepped.linking.running.is_none());
        }
    }

    /// WLINK-03: a pairing that was begun runs by itself. A second one
    /// meanwhile, of any web view, is refused as `busy` and changes
    /// nothing. When the first has ended, its web view is told what it
    /// came to, once, it is recorded, and another may begin. The address
    /// is dialled as it was typed, without the spaces around it.
    #[test]
    fn wlink_03_one_pairing_runs_at_a_time_and_ends_by_itself() {
        let (mut stood, [line, other]) = two();
        let nowhere = || Some(With::New(format!(" {NOWHERE} ")));
        line.ask(pair(3, nowhere(), "1234-5678"));
        other.ask(pair(1, nowhere(), "12345678"));
        stood.turn();
        let busy = refusal(Code::Busy, "a pairing is already under way");
        assert_eq!(other.paired(1), Some(Err(busy)));
        let unreached = give_up::wait_for("the pairing to end", || {
            stood.turn();
            line.paired(3)
        });
        let Err(Refusal { code, text }) = unreached else {
            panic!("paired with nothing");
        };
        assert_eq!(code, Code::Unavailable);
        let text = text.unwrap();
        let reached = format!("cannot reach the relay at {NOWHERE}: ");
        assert!(text.starts_with(&reached), "{text}");
        assert_eq!(line.paired(3), None, "once");
        let done = recorded(&stood);
        let busy = Some("a pairing is already under way".to_owned());
        assert_eq!(done[0], ("paired", None, busy));
        assert_eq!(done[1].0, "paired");
        assert!(done[1].2.as_ref().unwrap().starts_with("cannot reach"));
        assert_eq!(done.len(), 2);
        // Another may begin, and ends though its web view is gone.
        other.ask(pair(2, nowhere(), "12345678"));
        stood.turn();
        drop(other);
        let ended = give_up::wait_for("the second pairing to end", || {
            stood.turn();
            recorded(&stood).pop()
        });
        assert_eq!(ended.0, "paired");
        assert!(stood.stepped.linking.running.is_none());
    }

    /// WLINK-03: the `result` of a pairing that paired holds the relay's
    /// key, the name it is remembered by, the name it suggested, its key
    /// fingerprint and whether it was remembered already, and it is
    /// recorded with its name and fingerprint. A name is cut as in
    /// `relays`.
    #[test]
    fn wlink_03_a_pairing_that_paired_tells_its_relay() {
        let paired = Paired {
            name: "yak-2".to_owned(),
            fingerprint: "630d:cd29".to_owned(),
            relay: PublicKey::from_bytes([7; 32]),
            suggested: "s".repeat(NAME_MOST + 1),
            known: true,
        };
        let exchange = Exchange::default();
        let _line = exchange.line(crate::showing::tests::VIEWED);
        let view = exchange.asked()[0].view;
        let mut linkings = Linkings::default();
        // What the library says with no pairing under way is nobody's.
        linkings.heard(LinkNews::Unpaired("late".to_owned()));
        linkings.over();
        assert!(linkings.paired.is_none() && linkings.came.is_empty());
        let by = who();
        linkings.running = Some(Running { view, id: 4, by });
        linkings.over();
        assert!(linkings.running.is_some(), "it runs until the library says");
        linkings.heard(LinkNews::Paired(paired));
        linkings.over();
        assert!(linkings.running.is_none());
        let suggested = format!("{}…", "s".repeat(NAME_MOST - 3));
        let fields = vec![
            ("relay", json!("07".repeat(32))),
            ("name", json!("yak-2")),
            ("suggested", json!(suggested)),
            ("fingerprint", json!("630d:cd29")),
            ("known", json!(true)),
        ];
        assert_eq!(linkings.came, [(view, 4, Ok(fields))]);
        let done = &linkings.done[0];
        assert_eq!(done.did, "paired");
        assert_eq!(done.relay, Some(Supplied::new("yak-2")));
        assert_eq!(done.fingerprint.as_deref(), Some("630d:cd29"));
        assert_eq!(done.refused, None);
    }
}
