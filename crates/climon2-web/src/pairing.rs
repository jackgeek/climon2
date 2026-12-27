//! The one pairing a web monitor has under way (resolution #236, items 4
//! to 8; resolution #1015, items 31 to 34; web view protocol, Pairing
//! with a code). Pure state: it reads no clock, opens nothing and records
//! nothing. What happened to a pairing is left as [`Event`]s, which the
//! loop records and tells the command that started it. A paired browser
//! that started it is told nothing: each of its web views is shown the
//! pairing as it stands ([`Pairing::shown`], [`Pairing::ended`]).
//!
//! - Only the place that started a pairing can approve it, and only an
//!   approval admits the browser: entering the code admits nobody.
//! - A place is one connection of the command socket, or one paired
//!   browser with every web view it has. No other paired browser is
//!   shown anything of the pairing, and none can approve or cancel it.
//! - One code is outstanding at a time. It is good for one browser, for
//!   two minutes, and five wrong codes cancel it.
//! - A browser that entered the code waits five minutes for its approval
//!   at most. Then the pairing ends by itself, with nobody paired.
//! - A pairing that a paired browser started is cancelled once that
//!   browser has been away for five minutes on end.
//! - A code is good only at the address its pairing was started for
//!   ([`PairingAddress`]). At any other, the right code is a wrong one.
//! - Every refusal of a code is the one same answer.
use crate::{code::Code, key::PublicKey, supplied::Supplied};
use std::time::Duration;

mod address;
mod starter;

pub(crate) use address::PairingAddress;
pub(crate) use starter::Starter;

/// How long a code is good for.
pub(crate) const CODE_LASTS: Duration = Duration::from_secs(120);
/// How long a browser that entered the code waits for its approval.
pub(crate) const APPROVAL_WITHIN: Duration = Duration::from_secs(300);
/// The wrong codes that cancel a pairing.
pub(crate) const WRONG_MOST: u8 = 5;
/// How long the paired browser that started a pairing may be away
/// before its pairing is cancelled (resolution #1015, item 34).
pub(crate) const AWAY_MOST: Duration = Duration::from_secs(300);

/// How a pairing ended.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Ending {
    /// Approved and saved: the browser is paired.
    Paired(Browser),
    /// Nobody was paired, and why.
    Unpaired(Why),
    /// It was approved and could not be saved, so nobody was admitted.
    /// It holds why, for the log.
    Failed(String),
}

/// Why a pairing ended with nobody paired: one of the six reasons below,
/// each with its two wordings.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Why {
    word: &'static str,
    said: &'static str,
}

impl Why {
    /// The code reached two minutes unused.
    pub(crate) const EXPIRED: Self = Self {
        word: "expired",
        said: "the code expired",
    };
    /// The place that started it cancelled it, or went away.
    pub(crate) const CANCELLED: Self = Self {
        word: "cancelled",
        said: "it was cancelled",
    };
    /// A newer pairing took its place.
    pub(crate) const REPLACED: Self = Self {
        word: "replaced",
        said: "a newer pairing took its place",
    };
    /// Five wrong codes were entered.
    pub(crate) const WRONG_CODES: Self = Self {
        word: "wrong_codes",
        said: "five wrong codes were entered",
    };
    /// A browser entered the code, and nobody approved it or cancelled
    /// within five minutes.
    pub(crate) const UNANSWERED: Self = Self {
        word: "unanswered",
        said: "nobody approved the browser within five minutes",
    };
    /// The browser was approved while as many browsers were paired as
    /// may be.
    pub(crate) const FULL: Self = Self {
        word: "full",
        said: "32 browsers are paired already; revoke one first",
    };

    /// The word for it in an `ended` message and in a record.
    pub(crate) fn word(self) -> &'static str {
        self.word
    }

    /// What a terminal line says of it.
    pub(crate) fn said(self) -> &'static str {
        self.said
    }
}

/// The browser a pairing is for, once it has entered the code.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Browser {
    pub(crate) key: PublicKey,
    /// The name it suggested for itself, then the name it was approved
    /// under.
    pub(crate) name: Supplied,
    /// The address its request came to, such as `http://localhost:7280`.
    pub(crate) address: String,
}

impl Browser {
    /// Which paired browser it is, whatever it is called.
    pub(crate) fn whose(&self) -> Whose {
        Whose::of(self.key, &self.address)
    }
}

/// Which paired browser something belongs to. One key that is paired at two
/// addresses is two paired browsers.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Whose {
    key: PublicKey,
    address: String,
}

impl Whose {
    /// The browser with the key `key` that was paired at `address`.
    pub(crate) fn of(key: PublicKey, address: &str) -> Self {
        Self {
            key,
            address: address.to_owned(),
        }
    }

    /// Its key and its address, as a file holds them.
    pub(crate) fn texts(&self) -> (String, &str) {
        (self.key.text(), &self.address)
    }
}

/// Something that happened to a pairing.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Happened {
    /// It was started, for the address named, by the paired browser of
    /// that name or, with none, on the serving machine.
    Started {
        address: String,
        by: Option<Supplied>,
    },
    /// A wrong code was entered, at the address named.
    WrongCode(String),
    /// A browser entered the code and waits for approval.
    Entered(Browser),
    Ended(Ending),
}

/// What happened to the pairing that `starter` started.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Event {
    pub(crate) starter: Starter,
    pub(crate) happened: Happened,
}

/// What the place that started a pairing is told of its start.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Begun {
    /// How long the code is good for.
    pub(crate) lasts: Duration,
    /// Whether it took the place of a pairing that was under way, whose
    /// code is good no longer.
    pub(crate) replaced: bool,
}

/// What a browser that entered a code is answered.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Entry {
    /// The code was the one outstanding: the browser waits for approval.
    Waiting,
    /// Anything else, whatever it was.
    Refused,
}

/// What a browser that asks after its pairing is answered.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Status {
    Waiting,
    Paired,
    /// Its time to be approved ran out.
    Unanswered,
    Ended,
}

/// Which state of which pairing a place is shown: no two that differ in
/// anything it is shown have the same mark.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Mark {
    /// The pairing's number among those of this run.
    pub(crate) number: u64,
    /// Whether a browser has entered its code.
    pub(crate) entered: bool,
}

/// What the place that started the pairing under way is shown of it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Shown<'a> {
    /// The code is outstanding.
    Code {
        /// The address the pairing is for.
        address: &'a str,
        code: Code,
        /// How long the code is still good for.
        left: Duration,
    },
    /// This browser entered the code and waits for approval.
    Check(&'a Browser),
}

/// How far the pairing under way has come.
#[derive(Debug)]
enum Stage {
    /// The code is outstanding.
    Code {
        /// The monotonic reading at which the code is no longer good.
        expires: Duration,
        /// The wrong codes entered so far.
        wrong: u8,
    },
    /// A browser entered the code and waits for approval. The code is
    /// spent: it admits no other browser.
    Check {
        browser: Browser,
        /// The monotonic reading at which it waits no longer.
        expires: Duration,
    },
}

/// The pairing under way.
#[derive(Debug)]
struct Under {
    starter: Starter,
    /// The name of the paired browser that started it. None for one
    /// that a command started.
    by: Option<Supplied>,
    /// The address it is for: its code is good nowhere else.
    address: PairingAddress,
    /// Its number among the pairings of this run.
    number: u64,
    code: Code,
    /// The latest monotonic reading at which the place that started it
    /// was there.
    seen: Duration,
    stage: Stage,
}

impl Under {
    /// Whether `typed` is the code, entered at the address the pairing is
    /// for, when it came to the address `came`. The one judgement of both,
    /// and it says no more than whether both are right. Both are always
    /// compared, so that a right code takes no longer to refuse than a
    /// wrong one.
    fn is_entered_with(&self, typed: &str, came: &str) -> bool {
        self.code.is(typed) & self.address.is(came)
    }

    /// A browser entered the outstanding code, `right` or wrong, at the
    /// monotonic reading `now`. With the right code `browser` is the one
    /// that waits for approval from then on. A wrong code is counted.
    /// Gives what the browser is answered, and what happened.
    fn entered(&mut self, right: bool, browser: Browser, now: Duration) -> (Entry, Happened) {
        if right {
            self.stage = Stage::Check {
                browser: browser.clone(),
                expires: now.saturating_add(APPROVAL_WITHIN),
            };
            return (Entry::Waiting, Happened::Entered(browser));
        }
        if let Stage::Code { wrong, .. } = &mut self.stage {
            *wrong += 1;
        }
        (Entry::Refused, Happened::WrongCode(browser.address))
    }

    /// Whether the outstanding code has had all the wrong codes it may.
    fn spent(&self) -> bool {
        match self.stage {
            Stage::Code { wrong, .. } => wrong >= WRONG_MOST,
            Stage::Check { .. } => false,
        }
    }
}

/// What `browser` is answered that enters a code, `right` or wrong, while
/// the browser `waits` for approval: the same answer again when it is
/// that browser with the right code, and a refusal otherwise.
fn again(right: bool, waits: &Browser, browser: &Browser) -> Entry {
    if right && waits.key == browser.key {
        Entry::Waiting
    } else {
        Entry::Refused
    }
}

/// The pairing under way, if any, and what is told of those before it.
#[derive(Debug, Default)]
pub(crate) struct Pairing {
    under: Option<Under>,
    /// How many pairings this run started.
    started: u64,
    /// The key the latest completed pairing of this run admitted: the one
    /// browser that is told `paired` when it asks.
    admitted: Option<PublicKey>,
    /// The key of the browser whose time to be approved ran out, until
    /// another pairing starts: the one browser that is told so when it
    /// asks.
    unanswered: Option<PublicKey>,
    /// The paired browser whose pairing ended last, among those that a
    /// paired browser started, and how it ended.
    ended: Option<(Starter, Ending)>,
    events: Vec<Event>,
}

impl Pairing {
    /// No pairing is under way.
    pub(crate) fn new() -> Self {
        Self::default()
    }

    fn happened(&mut self, starter: Starter, happened: Happened) {
        self.events.push(Event { starter, happened });
    }

    /// Ends the pairing under way, if any, as `ending`.
    fn end(&mut self, ending: Ending) {
        if let Some(under) = self.under.take() {
            if under.starter.is_browser() {
                self.ended = Some((under.starter.clone(), ending.clone()));
            }
            self.happened(under.starter, Happened::Ended(ending));
        }
    }

    /// `starter` starts a pairing for `address` with `code`, at the
    /// monotonic reading `now`. `by` is its name when it is a paired
    /// browser. A pairing already under way is replaced, and both places
    /// are told: the old one by its ending, the new one by what this
    /// returns.
    pub(crate) fn start(
        &mut self,
        starter: Starter,
        by: Option<Supplied>,
        code: Code,
        address: PairingAddress,
        now: Duration,
    ) -> Begun {
        let replaced = self.under.is_some();
        self.end(Ending::Unpaired(Why::REPLACED));
        self.unanswered = None;
        self.started += 1;
        let named = address.text().to_owned();
        self.under = Some(Under {
            starter: starter.clone(),
            by: by.clone(),
            address,
            number: self.started,
            code,
            seen: now,
            stage: Stage::Code {
                expires: now.saturating_add(CODE_LASTS),
                wrong: 0,
            },
        });
        let started = Happened::Started { address: named, by };
        self.happened(starter, started);
        Begun {
            lasts: CODE_LASTS,
            replaced,
        }
    }

    /// The monotonic reading is `now`: a code that has reached its two
    /// minutes is no longer good, and a browser that has waited five
    /// minutes for its approval waits no longer.
    pub(crate) fn turn(&mut self, now: Duration) {
        match self.under.as_ref().map(|under| &under.stage) {
            Some(Stage::Code { expires, .. }) if now >= *expires => {
                self.end(Ending::Unpaired(Why::EXPIRED));
            }
            Some(Stage::Check { expires, browser }) if now >= *expires => {
                self.unanswered = Some(browser.key);
                self.end(Ending::Unpaired(Why::UNANSWERED));
            }
            _ => {}
        }
    }

    /// The place `starter` is there at the monotonic reading `now`.
    pub(crate) fn seen(&mut self, starter: &Starter, now: Duration) {
        let under = self.under.as_mut();
        if let Some(under) = under.filter(|under| under.starter == *starter) {
            under.seen = now;
        }
    }

    /// The monotonic reading is `now`: a pairing whose paired browser has
    /// not been there for five minutes is cancelled. One that a command
    /// started is none of this: its connection's end cancels it.
    pub(crate) fn away(&mut self, now: Duration) {
        let left = |under: &Under| {
            under.starter.is_browser() && now >= under.seen.saturating_add(AWAY_MOST)
        };
        if self.under.as_ref().is_some_and(left) {
            self.end(Ending::Unpaired(Why::CANCELLED));
        }
    }

    /// A browser with the key `browser.key` enters `typed` as the code,
    /// at the monotonic reading `now`.
    ///
    /// The outstanding code, entered at the address its pairing is for,
    /// makes it the browser that waits for approval. The same code from the same key while it waits gives the same
    /// answer again, so a lost answer costs nothing. Anything else is
    /// refused: a wrong code counts against the outstanding one, and the
    /// fifth cancels the pairing.
    pub(crate) fn enter(&mut self, typed: &str, browser: Browser, now: Duration) -> Entry {
        self.turn(now);
        let Some(under) = &mut self.under else {
            return Entry::Refused;
        };
        let right = under.is_entered_with(typed, &browser.address);
        if let Stage::Check { browser: waits, .. } = &under.stage {
            return again(right, waits, &browser);
        }
        let starter = under.starter.clone();
        let (entry, happened) = under.entered(right, browser, now);
        let spent = under.spent();
        self.happened(starter, happened);
        if spent {
            self.end(Ending::Unpaired(Why::WRONG_CODES));
        }
        entry
    }

    /// Whether a code is outstanding: one that a browser may still enter.
    pub(crate) fn awaits_code(&self) -> bool {
        let stage = self.under.as_ref().map(|under| &under.stage);
        matches!(stage, Some(Stage::Code { .. }))
    }

    /// The name of the paired browser that started the pairing under
    /// way. None when a command started it, and with none under way.
    pub(crate) fn started_by(&self) -> Option<&Supplied> {
        self.under.as_ref().and_then(|under| under.by.as_ref())
    }

    /// What `starter` is shown of the pairing under way at the monotonic
    /// reading `now`, and the mark of that. None when it started none
    /// that is under way: a place is shown nothing of another's pairing.
    pub(crate) fn shown(&self, starter: &Starter, now: Duration) -> Option<(Mark, Shown<'_>)> {
        let under = self.under.as_ref();
        let under = under.filter(|under| under.starter == *starter)?;
        let (entered, shown) = match &under.stage {
            Stage::Code { expires, .. } => {
                let shown = Shown::Code {
                    address: under.address.text(),
                    code: under.code,
                    left: expires.saturating_sub(now),
                };
                (false, shown)
            }
            Stage::Check { browser, .. } => (true, Shown::Check(browser)),
        };
        let number = under.number;
        Some((Mark { number, entered }, shown))
    }

    /// How the pairing of the paired browser `starter` ended, when no
    /// other paired browser's pairing ended since.
    pub(crate) fn ended(&self, starter: &Starter) -> Option<&Ending> {
        let ended = self.ended.as_ref();
        ended
            .filter(|(place, _)| place == starter)
            .map(|(_, ending)| ending)
    }

    /// What the browser with `key` is told of its pairing: that it waits
    /// while it is the one waiting for approval, that it is paired when
    /// the latest approval admitted it, that its time ran out when it
    /// waited five minutes unanswered and no pairing was started since,
    /// and otherwise only that the pairing ended.
    pub(crate) fn status(&self, key: &PublicKey) -> Status {
        match self.under.as_ref().map(|under| &under.stage) {
            Some(Stage::Check { browser, .. }) if browser.key == *key => Status::Waiting,
            _ if self.admitted.as_ref() == Some(key) => Status::Paired,
            _ if self.unanswered.as_ref() == Some(key) => Status::Unanswered,
            _ => Status::Ended,
        }
    }

    /// `starter` approves the browser that waits, under `name` when it
    /// gives one and under the browser's own suggestion otherwise. Gives
    /// the browser to save, which [`Self::saved`] must follow. None when
    /// no browser waits for this place's approval: nothing changes then.
    pub(crate) fn approve(&mut self, starter: &Starter, name: Option<Supplied>) -> Option<Browser> {
        let under = self.under.as_ref();
        let under = under.filter(|under| under.starter == *starter)?;
        let Stage::Check { browser, .. } = &under.stage else {
            return None;
        };
        let name = name.unwrap_or_else(|| browser.name.clone());
        Some(Browser {
            name,
            ..browser.clone()
        })
    }

    /// The approved `browser` was saved, or could not be for the reason
    /// given: the pairing ends, and only a saved browser is admitted.
    pub(crate) fn saved(&mut self, browser: Browser, saved: Result<(), String>) {
        match saved {
            Ok(()) => {
                self.admitted = Some(browser.key);
                self.end(Ending::Paired(browser));
            }
            Err(reason) => self.end(Ending::Failed(reason)),
        }
    }

    /// The approved browser was not saved, because as many browsers are
    /// paired as may be: the pairing ends with nobody paired.
    pub(crate) fn full(&mut self) {
        self.end(Ending::Unpaired(Why::FULL));
    }

    /// A pairing that `passkey` made, with no code, ended as `ending`.
    /// The pairing under way, if any, is none of it and goes on.
    pub(crate) fn by_passkey(&mut self, passkey: Starter, ending: Ending) {
        self.happened(passkey, Happened::Ended(ending));
    }

    /// `starter` cancels its pairing, or went away. False when it has
    /// none under way: nothing changes then.
    pub(crate) fn cancel(&mut self, starter: &Starter) -> bool {
        let own = self.under.as_ref();
        let own = own.is_some_and(|under| under.starter == *starter);
        if own {
            self.end(Ending::Unpaired(Why::CANCELLED));
        }
        own
    }

    /// Cancels the pairing under way, whoever started it: its code is
    /// worth nothing from then on, a browser that waits for approval is
    /// told that its pairing ended, and so is the place that started it.
    /// With none under way nothing changes.
    pub(crate) fn shut(&mut self) {
        self.end(Ending::Unpaired(Why::CANCELLED));
    }

    /// What happened since this was last asked, in order.
    pub(crate) fn events(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.events)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::{address::tests::at, *};
    use crate::{
        code::tests::code,
        key::tests::{BASE_POINT, DOUBLED, key},
    };

    pub(super) const CODE: &str = "7KQ2MZ4T";
    pub(super) const HERE: &str = "http://localhost:7280";
    pub(super) const MILLI: Duration = Duration::from_millis(1);
    pub(super) const START: Duration = Duration::from_secs(1000);
    pub(super) const COMMAND: Starter = Starter::Command(1);
    pub(super) const OTHER: Starter = Starter::Command(2);

    pub(crate) fn browser(hex: &str, name: &str) -> Browser {
        Browser {
            key: key(hex),
            name: Supplied::name(name).unwrap(),
            address: HERE.to_owned(),
        }
    }

    pub(super) fn phone() -> Browser {
        browser(BASE_POINT, "Safari, iPhone")
    }

    pub(super) fn stranger() -> Browser {
        browser(DOUBLED, "Someone else")
    }

    /// [`HERE`], as the address of a pairing.
    pub(super) fn here() -> PairingAddress {
        at(HERE)
    }

    /// A pairing was started for [`HERE`], by the paired browser `by` or
    /// on the serving machine.
    pub(super) fn started_here(by: Option<&str>) -> Happened {
        Happened::Started {
            address: HERE.to_owned(),
            by: by.map(|name| Supplied::name(name).unwrap()),
        }
    }

    pub(super) fn event(starter: Starter, happened: Happened) -> Event {
        Event { starter, happened }
    }

    pub(super) fn ended(starter: Starter, ending: Ending) -> Event {
        event(starter, Happened::Ended(ending))
    }

    /// A pairing with the code outstanding, its start already told.
    pub(super) fn started() -> Pairing {
        let mut pairing = Pairing::new();
        let begun = pairing.start(COMMAND, None, code(CODE), here(), START);
        let fresh = Begun {
            lasts: Duration::from_secs(120),
            replaced: false,
        };
        assert_eq!(begun, fresh, "it took no other's place");
        let told = pairing.events();
        assert_eq!(told, [event(COMMAND, started_here(None))]);
        pairing
    }

    /// A pairing whose browser waits for approval, all of it told.
    pub(super) fn entered() -> Pairing {
        let mut pairing = started();
        assert_eq!(pairing.enter(CODE, phone(), START), Entry::Waiting);
        assert_eq!(
            pairing.events(),
            [event(COMMAND, Happened::Entered(phone()))]
        );
        pairing
    }

    /// P4, P7: entering the code admits nobody. The browser waits, the
    /// place that started the pairing is told of it, and only that
    /// place's approval, once saved, pairs it under the approved name.
    #[test]
    fn only_approval_where_it_was_started_admits_the_browser() {
        let mut pairing = entered();
        assert_eq!(pairing.status(&phone().key), Status::Waiting);
        assert_eq!(pairing.status(&stranger().key), Status::Ended);

        assert_eq!(pairing.approve(&OTHER, None), None, "another place");
        assert_eq!(pairing.status(&phone().key), Status::Waiting);

        let named = Supplied::name("My phone");
        let approved = pairing.approve(&COMMAND, named).unwrap();
        assert_eq!(approved, browser(BASE_POINT, "My phone"));
        assert_eq!(pairing.status(&phone().key), Status::Waiting, "not saved");
        pairing.saved(approved.clone(), Ok(()));
        assert_eq!(pairing.status(&phone().key), Status::Paired);
        assert_eq!(pairing.status(&stranger().key), Status::Ended);
        assert_eq!(pairing.events(), [ended(COMMAND, Ending::Paired(approved))]);
        assert_eq!(pairing.approve(&COMMAND, None), None, "once");
    }

    /// P8: approved with no name of the user's, the browser keeps the name
    /// it suggested.
    #[test]
    fn a_browser_approved_with_no_name_keeps_its_suggestion() {
        let mut pairing = entered();
        assert_eq!(pairing.approve(&COMMAND, None), Some(phone()));
    }

    /// A browser that was approved and could not be saved is not admitted,
    /// and the pairing ends as failed.
    #[test]
    fn a_browser_that_could_not_be_saved_is_not_admitted() {
        let mut pairing = entered();
        let approved = pairing.approve(&COMMAND, None).unwrap();
        pairing.saved(approved, Err("disk full".to_owned()));
        assert_eq!(pairing.status(&phone().key), Status::Ended);
        let failed = Ending::Failed("disk full".to_owned());
        assert_eq!(pairing.events(), [ended(COMMAND, failed)]);
        assert_eq!(pairing.enter(CODE, phone(), START), Entry::Refused);
    }

    /// Nothing can be approved before a browser entered the code, or with
    /// no pairing at all.
    #[test]
    fn nothing_is_approved_before_a_browser_entered_the_code() {
        assert_eq!(Pairing::new().approve(&COMMAND, None), None);
        let mut pairing = started();
        assert_eq!(pairing.approve(&COMMAND, None), None);
        assert_eq!(pairing.enter(CODE, phone(), START), Entry::Waiting, "kept");
    }

    /// W8: with no pairing under way, any code is refused and nothing
    /// happens.
    #[test]
    fn with_no_pairing_under_way_every_code_is_refused() {
        let mut pairing = Pairing::new();
        assert_eq!(pairing.enter(CODE, phone(), START), Entry::Refused);
        assert_eq!(pairing.status(&phone().key), Status::Ended);
        assert_eq!(pairing.events(), []);
    }

    /// P5: a code admits one browser. The same code from the same key
    /// while it waits is answered as before and changes nothing; from
    /// another key it is refused, and so is a wrong code, and neither
    /// disturbs the browser that waits.
    #[test]
    fn a_code_is_good_for_one_browser() {
        let mut pairing = entered();
        assert_eq!(pairing.enter("7kq2-mz4t", phone(), START), Entry::Waiting);
        assert_eq!(pairing.enter(CODE, stranger(), START), Entry::Refused);
        assert_eq!(pairing.enter("22222222", phone(), START), Entry::Refused);
        for _ in 0..2 * WRONG_MOST {
            assert_eq!(pairing.enter("22222222", stranger(), START), Entry::Refused);
        }
        assert_eq!(pairing.events(), []);
        assert_eq!(pairing.status(&phone().key), Status::Waiting);
        assert_eq!(pairing.status(&stranger().key), Status::Ended);
        assert_eq!(pairing.approve(&COMMAND, None), Some(phone()));
    }

    /// P5: four wrong codes leave the code good, each told to the place
    /// that started the pairing; the fifth cancels it, and the right code
    /// is then refused like any other.
    #[test]
    fn the_fifth_wrong_code_cancels_the_pairing() {
        assert_eq!(WRONG_MOST, 5);
        let wrong = || event(COMMAND, Happened::WrongCode(HERE.to_owned()));
        let mut pairing = started();
        for _ in 0..4 {
            assert_eq!(pairing.enter("7KQ2MZ4X", stranger(), START), Entry::Refused);
            assert_eq!(pairing.events(), [wrong()]);
        }
        let mut spent = started();
        for _ in 0..4 {
            spent.enter("", stranger(), START);
        }
        spent.events();
        assert_eq!(spent.enter(CODE, phone(), START), Entry::Waiting, "four");

        assert_eq!(pairing.enter("7KQ2MZ4X", stranger(), START), Entry::Refused);
        assert_eq!(
            pairing.events(),
            [wrong(), ended(COMMAND, Ending::Unpaired(Why::WRONG_CODES))]
        );
        assert_eq!(pairing.enter(CODE, phone(), START), Entry::Refused);
        assert_eq!(pairing.events(), []);
    }

    /// WCON-01 (stories 104 to 106): the right code at an address its
    /// pairing was not started for is a wrong code: it is refused, it is
    /// told with the address it came to, the browser learns nothing of the
    /// pairing afterwards, and it spends a guess. Four such leave the code
    /// good at its own address, and the fifth cancels the pairing.
    #[test]
    fn wcon_01_a_right_code_at_another_address_is_a_wrong_code() {
        const PUBLIC: &str = "https://web.example.com";
        const SECOND: &str = "https://web.example.com:8443";
        let from = |address: &str| Browser {
            address: address.to_owned(),
            ..phone()
        };
        for (own, other) in [(HERE, PUBLIC), (PUBLIC, HERE), (PUBLIC, SECOND)] {
            let wrong = || event(COMMAND, Happened::WrongCode(other.to_owned()));
            let mut pairing = Pairing::new();
            pairing.start(COMMAND, None, code(CODE), at(own), START);
            pairing.events();
            for _ in 0..4 {
                assert_eq!(pairing.enter(CODE, from(other), START), Entry::Refused);
                assert_eq!(pairing.events(), [wrong()], "{own} {other}");
                assert_eq!(pairing.status(&phone().key), Status::Ended);
                assert!(pairing.awaits_code());
            }
            assert_eq!(pairing.enter(CODE, from(own), START), Entry::Waiting);
            // Nor is it the answer again for the browser that waits.
            pairing.events();
            assert_eq!(pairing.enter(CODE, from(other), START), Entry::Refused);
            assert_eq!(pairing.events(), []);

            pairing.start(COMMAND, None, code(CODE), at(own), START);
            for _ in 0..4 {
                pairing.enter(CODE, from(other), START);
            }
            pairing.events();
            assert_eq!(pairing.enter(CODE, from(other), START), Entry::Refused);
            let spent = ended(COMMAND, Ending::Unpaired(Why::WRONG_CODES));
            assert_eq!(pairing.events(), [wrong(), spent]);
            assert_eq!(pairing.enter(CODE, from(own), START), Entry::Refused);
        }
    }

    /// WCON-01: the code of a pairing at `localhost` is good at `localhost`
    /// on any port, and the browser is known by the address it used.
    #[test]
    fn wcon_01_a_localhost_code_is_good_through_another_local_port() {
        let forwarded = Browser {
            address: "http://localhost:9000".to_owned(),
            ..phone()
        };
        let mut pairing = started();
        assert_eq!(
            pairing.enter(CODE, forwarded.clone(), START),
            Entry::Waiting
        );
        assert_eq!(pairing.approve(&COMMAND, None), Some(forwarded));
    }

    /// P5: a code is good until two minutes after it was made and not a
    /// millisecond longer, whether the turn or a browser's request finds
    /// it out.
    #[test]
    fn a_code_dies_at_two_minutes_and_not_a_millisecond_before() {
        let last = START + CODE_LASTS - MILLI;
        let mut pairing = started();
        pairing.turn(last);
        assert_eq!(pairing.events(), []);
        assert_eq!(pairing.enter(CODE, phone(), last), Entry::Waiting);

        let mut pairing = started();
        pairing.turn(START + CODE_LASTS);
        assert_eq!(
            pairing.events(),
            [ended(COMMAND, Ending::Unpaired(Why::EXPIRED))]
        );
        assert_eq!(pairing.enter(CODE, phone(), START), Entry::Refused);

        let mut pairing = started();
        let late = pairing.enter(CODE, phone(), START + CODE_LASTS);
        assert_eq!(late, Entry::Refused);
        assert_eq!(
            pairing.events(),
            [ended(COMMAND, Ending::Unpaired(Why::EXPIRED))]
        );
        pairing.turn(START + 2 * CODE_LASTS);
        assert_eq!(pairing.events(), [], "once");
    }

    /// The code's two minutes do not end a browser's wait: it waits five
    /// minutes from the moment it entered the code, and not a millisecond
    /// less. Sending its code again meanwhile gives it no more time.
    #[test]
    fn a_browser_waits_five_minutes_for_approval_and_not_a_millisecond_less() {
        let entered_at = START + CODE_LASTS - MILLI;
        let last = entered_at + APPROVAL_WITHIN - MILLI;
        let mut pairing = started();
        assert_eq!(pairing.enter(CODE, phone(), entered_at), Entry::Waiting);
        pairing.events();
        pairing.turn(START + 2 * CODE_LASTS);
        assert_eq!(pairing.enter(CODE, phone(), last), Entry::Waiting);
        pairing.turn(last);
        assert_eq!(pairing.events(), []);
        assert_eq!(pairing.status(&phone().key), Status::Waiting);
        assert!(
            pairing.approve(&COMMAND, None).is_some(),
            "still approvable"
        );
    }

    /// At five minutes the pairing ends by itself: nobody is paired, the
    /// place that started it is told why, the browser that waited is told
    /// that its time ran out, and no other browser is. The code is worth
    /// nothing, and nothing is left to approve.
    #[test]
    fn at_five_minutes_an_unanswered_pairing_ends_with_nobody_paired() {
        let mut pairing = entered();
        let end = START + APPROVAL_WITHIN;
        pairing.turn(end);
        assert_eq!(
            pairing.events(),
            [ended(COMMAND, Ending::Unpaired(Why::UNANSWERED))]
        );
        assert_eq!(pairing.status(&phone().key), Status::Unanswered);
        assert_eq!(pairing.status(&stranger().key), Status::Ended);
        assert_eq!(pairing.approve(&COMMAND, None), None);
        assert!(!pairing.cancel(&COMMAND));
        assert_eq!(pairing.enter(CODE, phone(), end), Entry::Refused);
        assert_eq!(pairing.enter(CODE, stranger(), end), Entry::Refused);
        pairing.turn(end + APPROVAL_WITHIN);
        assert_eq!(pairing.events(), [], "it ended once");
        // Entering the code is what ends the wait, too.
        let mut late = entered();
        assert_eq!(late.enter(CODE, phone(), end), Entry::Refused);
        assert_eq!(late.status(&phone().key), Status::Unanswered);
        // The next pairing leaves nothing of it.
        pairing.start(COMMAND, None, code(CODE), here(), end);
        assert_eq!(pairing.status(&phone().key), Status::Ended);
        // A browser that was approved in time is never told its time ran
        // out.
        let mut approved = entered();
        let browser = approved.approve(&COMMAND, None).unwrap();
        approved.saved(browser, Ok(()));
        approved.turn(end);
        assert_eq!(approved.status(&phone().key), Status::Paired);
    }

    /// M15: a newer pairing replaces the one under way, at either stage,
    /// and both places are told: the old one that its pairing ended, the
    /// new one that its pairing took another's place. The old code is
    /// then refused, and the old place can approve or cancel nothing. A
    /// pairing that follows one that ended takes nobody's place.
    #[test]
    fn a_newer_pairing_replaces_the_one_under_way() {
        for mut pairing in [started(), entered()] {
            let begun = pairing.start(OTHER, None, code("22223333"), here(), START);
            assert!(begun.replaced);
            assert_eq!(begun.lasts, CODE_LASTS);
            assert_eq!(
                pairing.events(),
                [
                    ended(COMMAND, Ending::Unpaired(Why::REPLACED)),
                    event(OTHER, started_here(None)),
                ]
            );
            assert_eq!(pairing.status(&phone().key), Status::Ended);
            assert_eq!(pairing.approve(&COMMAND, None), None);
            assert!(!pairing.cancel(&COMMAND));
            assert_eq!(pairing.enter(CODE, phone(), START), Entry::Refused);
            pairing.events();
            assert_eq!(pairing.enter("22223333", phone(), START), Entry::Waiting);
        }
        let mut pairing = started();
        assert!(pairing.cancel(&COMMAND));
        let begun = pairing.start(OTHER, None, code("22223333"), here(), START);
        assert!(!begun.replaced, "the one before had ended");
    }

    /// Each ending with nobody paired has its word for a message and a
    /// record, and its words for a line.
    #[test]
    fn each_ending_has_its_word() {
        let endings = [
            Why::EXPIRED,
            Why::CANCELLED,
            Why::REPLACED,
            Why::WRONG_CODES,
            Why::UNANSWERED,
        ];
        assert_eq!(
            endings.map(Why::word),
            [
                "expired",
                "cancelled",
                "replaced",
                "wrong_codes",
                "unanswered"
            ]
        );
        assert_eq!(
            endings.map(Why::said),
            [
                "the code expired",
                "it was cancelled",
                "a newer pairing took its place",
                "five wrong codes were entered",
                "nobody approved the browser within five minutes",
            ]
        );
    }

    /// A new code has its own five wrong codes and its own two minutes.
    #[test]
    fn a_new_code_starts_afresh() {
        let mut pairing = started();
        for _ in 0..4 {
            pairing.enter("", stranger(), START);
        }
        let later = START + CODE_LASTS - MILLI;
        pairing.start(COMMAND, None, code("22223333"), here(), later);
        for _ in 0..4 {
            pairing.enter("", stranger(), later);
        }
        pairing.turn(later + CODE_LASTS - MILLI);
        pairing.events();
        let last = later + CODE_LASTS - MILLI;
        assert_eq!(pairing.enter("22223333", phone(), last), Entry::Waiting);
    }

    /// The place that started a pairing cancels it at either stage; no
    /// other place can, and a cancelled pairing admits nobody.
    #[test]
    fn only_the_place_that_started_a_pairing_cancels_it() {
        for mut pairing in [started(), entered()] {
            assert!(!pairing.cancel(&OTHER));
            assert_eq!(pairing.events(), []);
            assert!(pairing.cancel(&COMMAND));
            assert_eq!(
                pairing.events(),
                [ended(COMMAND, Ending::Unpaired(Why::CANCELLED))]
            );
            assert!(!pairing.cancel(&COMMAND), "once");
            assert_eq!(pairing.status(&phone().key), Status::Ended);
            assert_eq!(pairing.enter(CODE, phone(), START), Entry::Refused);
            assert_eq!(pairing.approve(&COMMAND, None), None);
        }
        assert!(!Pairing::new().cancel(&COMMAND));
    }

    /// WREV-02 (C14): a pairing is shut whoever started it, with its code
    /// out or with a browser waiting: the place that started it is told
    /// that it was cancelled, once, the browser is told that it ended,
    /// the code admits nobody and nothing is left to approve. With none
    /// under way nothing happens.
    #[test]
    fn wrev_02_a_pairing_is_shut_whoever_started_it() {
        for mut pairing in [started(), entered()] {
            pairing.shut();
            assert_eq!(
                pairing.events(),
                [ended(COMMAND, Ending::Unpaired(Why::CANCELLED))]
            );
            pairing.shut();
            assert_eq!(pairing.events(), [], "once");
            assert_eq!(pairing.status(&phone().key), Status::Ended);
            assert_eq!(pairing.enter(CODE, phone(), START), Entry::Refused);
            assert_eq!(pairing.approve(&COMMAND, None), None);
        }
        let mut none = Pairing::new();
        none.shut();
        assert_eq!(none.events(), []);
    }

    /// A browser is told `paired` only while it is the one the latest
    /// approval admitted: the next approval's browser takes its place.
    #[test]
    fn only_the_latest_admitted_browser_is_told_it_is_paired() {
        let mut pairing = entered();
        let approved = pairing.approve(&COMMAND, None).unwrap();
        pairing.saved(approved, Ok(()));
        // A new pairing under way does not change what the first is told.
        pairing.start(COMMAND, None, code("22223333"), here(), START);
        assert_eq!(pairing.status(&phone().key), Status::Paired);
        assert_eq!(pairing.enter("22223333", stranger(), START), Entry::Waiting);
        assert_eq!(pairing.status(&phone().key), Status::Paired);
        assert_eq!(pairing.status(&stranger().key), Status::Waiting);
        let approved = pairing.approve(&COMMAND, None).unwrap();
        pairing.saved(approved, Ok(()));
        assert_eq!(pairing.status(&stranger().key), Status::Paired);
        assert_eq!(pairing.status(&phone().key), Status::Ended);
    }

    /// The same browser pairing again while it is told `paired` waits like
    /// any other.
    #[test]
    fn a_browser_that_pairs_again_waits_again() {
        let mut pairing = entered();
        let approved = pairing.approve(&COMMAND, None).unwrap();
        pairing.saved(approved, Ok(()));
        pairing.start(COMMAND, None, code("22223333"), here(), START);
        assert_eq!(pairing.enter("22223333", phone(), START), Entry::Waiting);
        assert_eq!(pairing.status(&phone().key), Status::Waiting);
    }

    /// WLIM-03 (M13): a browser that was approved while 32 were paired is
    /// not admitted. Its pairing ends as full, which its place is told,
    /// and the browser is told only that the pairing ended.
    #[test]
    fn wlim_03_an_approval_with_32_paired_ends_the_pairing_as_full() {
        let mut pairing = entered();
        assert!(pairing.approve(&COMMAND, None).is_some());
        pairing.full();
        let full = Ending::Unpaired(Why::FULL);
        assert_eq!(pairing.events(), [ended(COMMAND, full)]);
        assert_eq!(pairing.status(&phone().key), Status::Ended);
        assert_eq!(pairing.approve(&COMMAND, None), None);
        assert_eq!(Why::FULL.word(), "full");
        assert_eq!(
            Why::FULL.said(),
            "32 browsers are paired already; revoke one first"
        );
    }

    /// WSIGN-11 (P10): a pairing that a passkey made is told as an
    /// ending of its own, in the passkey's name, and leaves the pairing
    /// under way as it was: its code, its browser and what it is told.
    #[test]
    fn a_pairing_by_passkey_leaves_the_pairing_under_way_alone() {
        let passkey = Starter::Passkey {
            id: "0badcafe".to_owned(),
            name: Supplied::name("Keys").unwrap(),
        };
        let paired = Ending::Paired(stranger());
        let mut pairing = entered();
        let before = pairing.shown(&COMMAND, START).map(|(mark, _)| mark);
        pairing.by_passkey(passkey.clone(), paired.clone());
        assert_eq!(pairing.events(), [ended(passkey.clone(), paired.clone())]);
        assert_eq!(pairing.shown(&COMMAND, START).map(|(mark, _)| mark), before);
        assert_eq!(pairing.status(&phone().key), Status::Waiting);
        assert_eq!(pairing.status(&stranger().key), Status::Ended);
        assert_eq!(pairing.ended(&passkey), None);
        assert_eq!(pairing.approve(&COMMAND, None), Some(phone()));

        let mut none = Pairing::new();
        none.by_passkey(passkey.clone(), paired.clone());
        assert_eq!(none.events(), [ended(passkey, paired)]);
        assert!(!none.awaits_code());
    }
}
