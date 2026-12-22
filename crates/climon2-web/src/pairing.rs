//! The one pairing a web monitor has under way (resolution #236, items 4
//! to 8; web view protocol, Pairing with a code). Pure state: it reads no
//! clock, opens nothing and records nothing. What happened to a pairing is
//! left as [`Event`]s, which the loop records and tells the place that
//! started it.
//!
//! - Only the place that started a pairing can approve it, and only an
//!   approval admits the browser: entering the code admits nobody.
//! - One code is outstanding at a time. It is good for one browser, for
//!   two minutes, and five wrong codes cancel it.
//! - Every refusal of a code is the one same answer.
use crate::{code::Code, key::PublicKey, supplied::Supplied};
use std::time::Duration;

/// How long a code is good for.
pub(crate) const CODE_LASTS: Duration = Duration::from_secs(120);
/// The wrong codes that cancel a pairing.
pub(crate) const WRONG_MOST: u8 = 5;

/// The place that started a pairing, and alone can approve or cancel it:
/// a connection of the command socket, by its number.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Starter(pub(crate) u64);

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

/// Why a pairing ended with nobody paired.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Why {
    /// The code reached two minutes unused.
    Expired,
    /// The place that started it cancelled it, or went away.
    Cancelled,
    /// A newer pairing took its place.
    Replaced,
    /// Five wrong codes were entered.
    WrongCodes,
}

impl Why {
    /// The word for it in an `ended` message and in a record.
    pub(crate) fn word(self) -> &'static str {
        ["expired", "cancelled", "replaced", "wrong_codes"][self as usize]
    }

    /// What a terminal line says of it.
    pub(crate) fn said(self) -> &'static str {
        [
            "the code expired",
            "it was cancelled",
            "a newer pairing took its place",
            "five wrong codes were entered",
        ][self as usize]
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

/// Something that happened to a pairing.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Happened {
    /// It was started, for the address named.
    Started(String),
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
    Ended,
}

/// How far the pairing under way has come.
#[derive(Debug)]
enum Stage {
    /// No pairing is under way.
    Idle,
    /// A code is outstanding.
    Code {
        starter: Starter,
        code: Code,
        /// The monotonic reading at which the code is no longer good.
        expires: Duration,
        /// The wrong codes entered so far.
        wrong: u8,
    },
    /// A browser entered the code and waits for approval. The code is
    /// spent: it admits no other browser.
    Check {
        starter: Starter,
        code: Code,
        browser: Browser,
    },
}

/// The pairing under way, if any, and the browser the last approval
/// admitted.
#[derive(Debug)]
pub(crate) struct Pairing {
    stage: Stage,
    /// The key the latest completed pairing of this run admitted: the one
    /// browser that is told `paired` when it asks.
    admitted: Option<PublicKey>,
    events: Vec<Event>,
}

impl Pairing {
    /// No pairing is under way.
    pub(crate) fn new() -> Self {
        Self {
            stage: Stage::Idle,
            admitted: None,
            events: Vec::new(),
        }
    }

    /// The place that started the pairing under way.
    fn starter(&self) -> Option<Starter> {
        match &self.stage {
            Stage::Idle => None,
            Stage::Code { starter, .. } | Stage::Check { starter, .. } => Some(*starter),
        }
    }

    fn happened(&mut self, starter: Starter, happened: Happened) {
        self.events.push(Event { starter, happened });
    }

    /// Ends the pairing under way, if any, as `ending`.
    fn end(&mut self, ending: Ending) {
        if let Some(starter) = self.starter() {
            self.stage = Stage::Idle;
            self.happened(starter, Happened::Ended(ending));
        }
    }

    /// `starter` starts a pairing for `address` with `code`, at the
    /// monotonic reading `now`. A pairing already under way is replaced,
    /// and its place is told. Returns how long the code is good for.
    pub(crate) fn start(
        &mut self,
        starter: Starter,
        code: Code,
        address: &str,
        now: Duration,
    ) -> Duration {
        self.end(Ending::Unpaired(Why::Replaced));
        self.stage = Stage::Code {
            starter,
            code,
            expires: now.saturating_add(CODE_LASTS),
            wrong: 0,
        };
        self.happened(starter, Happened::Started(address.to_owned()));
        CODE_LASTS
    }

    /// The monotonic reading is `now`: a code that has reached its two
    /// minutes is no longer good.
    pub(crate) fn turn(&mut self, now: Duration) {
        if matches!(&self.stage, Stage::Code { expires, .. } if now >= *expires) {
            self.end(Ending::Unpaired(Why::Expired));
        }
    }

    /// A browser with the key `browser.key` enters `typed` as the code,
    /// at the monotonic reading `now`.
    ///
    /// The outstanding code makes it the browser that waits for approval.
    /// The same code from the same key while it waits gives the same
    /// answer again, so a lost answer costs nothing. Anything else is
    /// refused: a wrong code counts against the outstanding one, and the
    /// fifth cancels the pairing.
    pub(crate) fn enter(&mut self, typed: &str, browser: Browser, now: Duration) -> Entry {
        self.turn(now);
        if self.waits_with(typed, &browser.key) {
            return Entry::Waiting;
        }
        let Some((starter, code)) = self.outstanding() else {
            return Entry::Refused;
        };
        if code.is(typed) {
            self.entered(starter, code, browser)
        } else {
            self.wrong(starter, browser.address)
        }
    }

    /// Whether the browser with `key` waits for approval, having entered
    /// the code that `typed` is.
    fn waits_with(&self, typed: &str, key: &PublicKey) -> bool {
        let entered = |code: &Code, waiting: &Browser| code.is(typed) && waiting.key == *key;
        matches!(&self.stage, Stage::Check { code, browser, .. } if entered(code, browser))
    }

    /// The code that is outstanding, and who started its pairing.
    fn outstanding(&self) -> Option<(Starter, Code)> {
        match &self.stage {
            Stage::Code { starter, code, .. } => Some((*starter, *code)),
            _ => None,
        }
    }

    /// `browser` entered the outstanding `code`: it waits for approval
    /// from now on, and the code is spent.
    fn entered(&mut self, starter: Starter, code: Code, browser: Browser) -> Entry {
        self.stage = Stage::Check {
            starter,
            code,
            browser: browser.clone(),
        };
        self.happened(starter, Happened::Entered(browser));
        Entry::Waiting
    }

    /// A wrong code came to `address`. The fifth cancels the pairing.
    fn wrong(&mut self, starter: Starter, address: String) -> Entry {
        self.happened(starter, Happened::WrongCode(address));
        let spent = match &mut self.stage {
            Stage::Code { wrong, .. } => {
                *wrong += 1;
                *wrong >= WRONG_MOST
            }
            _ => false,
        };
        if spent {
            self.end(Ending::Unpaired(Why::WrongCodes));
        }
        Entry::Refused
    }

    /// What the browser with `key` is told of its pairing: that it waits
    /// while it is the one waiting for approval, that it is paired when
    /// the latest approval admitted it, and otherwise only that the
    /// pairing ended.
    pub(crate) fn status(&self, key: &PublicKey) -> Status {
        match &self.stage {
            Stage::Check { browser, .. } if browser.key == *key => Status::Waiting,
            _ if self.admitted.as_ref() == Some(key) => Status::Paired,
            _ => Status::Ended,
        }
    }

    /// `starter` approves the browser that waits, under `name` when it
    /// gives one and under the browser's own suggestion otherwise. Gives
    /// the browser to save, which [`Self::saved`] must follow. None when
    /// no browser waits for this place's approval: nothing changes then.
    pub(crate) fn approve(&mut self, starter: Starter, name: Option<Supplied>) -> Option<Browser> {
        match &self.stage {
            Stage::Check {
                starter: place,
                browser,
                ..
            } if *place == starter => {
                let name = name.unwrap_or_else(|| browser.name.clone());
                Some(Browser {
                    name,
                    ..browser.clone()
                })
            }
            _ => None,
        }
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

    /// `starter` cancels its pairing, or went away. False when it has
    /// none under way: nothing changes then.
    pub(crate) fn cancel(&mut self, starter: Starter) -> bool {
        let own = self.starter() == Some(starter);
        if own {
            self.end(Ending::Unpaired(Why::Cancelled));
        }
        own
    }

    /// What happened since this was last asked, in order.
    pub(crate) fn events(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.events)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{
        code::tests::code,
        key::tests::{BASE_POINT, DOUBLED, key},
    };

    const CODE: &str = "7KQ2MZ4T";
    const HERE: &str = "http://localhost:7280";
    const MILLI: Duration = Duration::from_millis(1);
    const START: Duration = Duration::from_secs(1000);
    const COMMAND: Starter = Starter(1);
    const OTHER: Starter = Starter(2);

    pub(crate) fn browser(hex: &str, name: &str) -> Browser {
        Browser {
            key: key(hex),
            name: Supplied::name(name).unwrap(),
            address: HERE.to_owned(),
        }
    }

    fn phone() -> Browser {
        browser(BASE_POINT, "Safari, iPhone")
    }

    fn stranger() -> Browser {
        browser(DOUBLED, "Someone else")
    }

    fn event(starter: Starter, happened: Happened) -> Event {
        Event { starter, happened }
    }

    fn ended(starter: Starter, ending: Ending) -> Event {
        event(starter, Happened::Ended(ending))
    }

    /// A pairing with the code outstanding, its start already told.
    fn started() -> Pairing {
        let mut pairing = Pairing::new();
        let lasts = pairing.start(COMMAND, code(CODE), HERE, START);
        assert_eq!(lasts, Duration::from_secs(120));
        let told = pairing.events();
        assert_eq!(told, [event(COMMAND, Happened::Started(HERE.to_owned()))]);
        pairing
    }

    /// A pairing whose browser waits for approval, all of it told.
    fn entered() -> Pairing {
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

        assert_eq!(pairing.approve(OTHER, None), None, "another place");
        assert_eq!(pairing.status(&phone().key), Status::Waiting);

        let named = Supplied::name("My phone");
        let approved = pairing.approve(COMMAND, named).unwrap();
        assert_eq!(approved, browser(BASE_POINT, "My phone"));
        assert_eq!(pairing.status(&phone().key), Status::Waiting, "not saved");
        pairing.saved(approved.clone(), Ok(()));
        assert_eq!(pairing.status(&phone().key), Status::Paired);
        assert_eq!(pairing.status(&stranger().key), Status::Ended);
        assert_eq!(pairing.events(), [ended(COMMAND, Ending::Paired(approved))]);
        assert_eq!(pairing.approve(COMMAND, None), None, "once");
    }

    /// P8: approved with no name of the user's, the browser keeps the name
    /// it suggested.
    #[test]
    fn a_browser_approved_with_no_name_keeps_its_suggestion() {
        let mut pairing = entered();
        assert_eq!(pairing.approve(COMMAND, None), Some(phone()));
    }

    /// A browser that was approved and could not be saved is not admitted,
    /// and the pairing ends as failed.
    #[test]
    fn a_browser_that_could_not_be_saved_is_not_admitted() {
        let mut pairing = entered();
        let approved = pairing.approve(COMMAND, None).unwrap();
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
        assert_eq!(Pairing::new().approve(COMMAND, None), None);
        let mut pairing = started();
        assert_eq!(pairing.approve(COMMAND, None), None);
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
        assert_eq!(pairing.approve(COMMAND, None), Some(phone()));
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
            [wrong(), ended(COMMAND, Ending::Unpaired(Why::WrongCodes))]
        );
        assert_eq!(pairing.enter(CODE, phone(), START), Entry::Refused);
        assert_eq!(pairing.events(), []);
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
            [ended(COMMAND, Ending::Unpaired(Why::Expired))]
        );
        assert_eq!(pairing.enter(CODE, phone(), START), Entry::Refused);

        let mut pairing = started();
        let late = pairing.enter(CODE, phone(), START + CODE_LASTS);
        assert_eq!(late, Entry::Refused);
        assert_eq!(
            pairing.events(),
            [ended(COMMAND, Ending::Unpaired(Why::Expired))]
        );
        pairing.turn(START + 2 * CODE_LASTS);
        assert_eq!(pairing.events(), [], "once");
    }

    /// A browser that entered the code in time does not lose its place
    /// when the code's two minutes pass: the code is spent, and the user
    /// is comparing the check number.
    #[test]
    fn a_browser_that_waits_for_approval_does_not_expire() {
        let mut pairing = entered();
        pairing.turn(START + 10 * CODE_LASTS);
        assert_eq!(pairing.events(), []);
        assert_eq!(pairing.status(&phone().key), Status::Waiting);
        let again = pairing.enter(CODE, phone(), START + 10 * CODE_LASTS);
        assert_eq!(again, Entry::Waiting);
    }

    /// M15: a newer pairing replaces the one under way, at either stage,
    /// and its place is told. The old code is then refused, and the old
    /// place can approve or cancel nothing.
    #[test]
    fn a_newer_pairing_replaces_the_one_under_way() {
        for mut pairing in [started(), entered()] {
            pairing.start(OTHER, code("22223333"), HERE, START);
            assert_eq!(
                pairing.events(),
                [
                    ended(COMMAND, Ending::Unpaired(Why::Replaced)),
                    event(OTHER, Happened::Started(HERE.to_owned())),
                ]
            );
            assert_eq!(pairing.status(&phone().key), Status::Ended);
            assert_eq!(pairing.approve(COMMAND, None), None);
            assert!(!pairing.cancel(COMMAND));
            assert_eq!(pairing.enter(CODE, phone(), START), Entry::Refused);
            pairing.events();
            assert_eq!(pairing.enter("22223333", phone(), START), Entry::Waiting);
        }
    }

    /// Each ending with nobody paired has its word for a message and a
    /// record, and its words for a line.
    #[test]
    fn each_ending_has_its_word() {
        let endings = [Why::Expired, Why::Cancelled, Why::Replaced, Why::WrongCodes];
        assert_eq!(
            endings.map(Why::word),
            ["expired", "cancelled", "replaced", "wrong_codes"]
        );
        assert_eq!(
            endings.map(Why::said),
            [
                "the code expired",
                "it was cancelled",
                "a newer pairing took its place",
                "five wrong codes were entered",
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
        pairing.start(COMMAND, code("22223333"), HERE, later);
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
            assert!(!pairing.cancel(OTHER));
            assert_eq!(pairing.events(), []);
            assert!(pairing.cancel(COMMAND));
            assert_eq!(
                pairing.events(),
                [ended(COMMAND, Ending::Unpaired(Why::Cancelled))]
            );
            assert!(!pairing.cancel(COMMAND), "once");
            assert_eq!(pairing.status(&phone().key), Status::Ended);
            assert_eq!(pairing.enter(CODE, phone(), START), Entry::Refused);
            assert_eq!(pairing.approve(COMMAND, None), None);
        }
        assert!(!Pairing::new().cancel(COMMAND));
    }

    /// A browser is told `paired` only while it is the one the latest
    /// approval admitted: the next approval's browser takes its place.
    #[test]
    fn only_the_latest_admitted_browser_is_told_it_is_paired() {
        let mut pairing = entered();
        let approved = pairing.approve(COMMAND, None).unwrap();
        pairing.saved(approved, Ok(()));
        // A new pairing under way does not change what the first is told.
        pairing.start(COMMAND, code("22223333"), HERE, START);
        assert_eq!(pairing.status(&phone().key), Status::Paired);
        assert_eq!(pairing.enter("22223333", stranger(), START), Entry::Waiting);
        assert_eq!(pairing.status(&phone().key), Status::Paired);
        assert_eq!(pairing.status(&stranger().key), Status::Waiting);
        let approved = pairing.approve(COMMAND, None).unwrap();
        pairing.saved(approved, Ok(()));
        assert_eq!(pairing.status(&stranger().key), Status::Paired);
        assert_eq!(pairing.status(&phone().key), Status::Ended);
    }

    /// The same browser pairing again while it is told `paired` waits like
    /// any other.
    #[test]
    fn a_browser_that_pairs_again_waits_again() {
        let mut pairing = entered();
        let approved = pairing.approve(COMMAND, None).unwrap();
        pairing.saved(approved, Ok(()));
        pairing.start(COMMAND, code("22223333"), HERE, START);
        assert_eq!(pairing.enter("22223333", phone(), START), Entry::Waiting);
        assert_eq!(pairing.status(&phone().key), Status::Waiting);
    }
}
