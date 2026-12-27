//! Every change to who can get in (spec #1300, stories 40, 45 and 58;
//! resolution #236, item 9; #1132, items 14 and 18): a completed pairing, a
//! revocation, a pairing that ended without use, everybody revoked at once,
//! and a passkey added or removed. Each one is a [`Change`], and what is
//! said of it is made here and nowhere else ([`Change::said`]): the line on
//! the serving machine's terminal, and the announcement in every web view
//! ([`Change::announced`]), which are the same words.
//!
//! - What the web monitor does itself it notes as it does it: a browser it
//!   pairs, one that a web view revokes, a pairing that it ends, and a
//!   passkey that a web view adds or removes.
//! - What a command on the serving machine did to the files the web
//!   monitor finds when it is asked to read them again
//!   ([`Access::read_again`]): whoever it knew and the files hold no
//!   longer was revoked there. When several went and nobody is left at
//!   all, that is said once, with how many went, and not once for each.
//!   One browser that was paired at several addresses is not several.
//! - Nothing here is kept for later. A change is said in the turn it is
//!   found in, to the web views that are connected then: who was not
//!   connected reads it on the serving machine (#1132, item 20).
//! - A name is text that a browser supplied. It is said in quotes, with
//!   whatever would end them or would not be seen written as an escape
//!   ([`crate::supplied`]), so it stays apart from the words around it.
//!
//! Which pairings were made and which ended is also given by itself
//! ([`Access::followed`]), each named by its key and its address and not by
//! what is said of it: what follows a pairing, its notifications, goes by
//! that ([`crate::push`]).
//!
//! A change that is made to the files by other means than the web monitor
//! and its commands is not promised to be found: a pairing that appears
//! in the file is taken as known and said nowhere.
use crate::{
    browsers::Paired,
    pairing::{Browser, Ending, Event, Happened, Starter, Whose},
    passkeys::Passkey,
    supplied::Supplied,
};
use std::{collections::BTreeSet, fmt, io};

/// A paired browser or a passkey, as it is said: by its name and its
/// browser ID or passkey ID.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Named {
    pub(crate) name: Supplied,
    pub(crate) id: String,
}

impl Named {
    fn browser(browser: &Browser) -> Self {
        Self {
            name: browser.name.clone(),
            id: browser.key.browser_id(),
        }
    }

    fn passkey(passkey: &Passkey) -> Self {
        Self {
            name: passkey.name.clone(),
            id: passkey.id(),
        }
    }
}

impl fmt::Display for Named {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{} ({})", self.name, self.id)
    }
}

/// Where a change was made.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum By {
    /// In a web view of this paired browser.
    Browser(Named),
    /// By a command on the serving machine.
    ServingMachine,
}

impl fmt::Display for By {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Browser(browser) => write!(formatter, "in {browser}"),
            Self::ServingMachine => formatter.write_str("on this machine"),
        }
    }
}

/// How a browser was paired.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Method {
    Code,
    /// With this passkey.
    Passkey(Named),
}

impl Method {
    fn of(with: &Starter) -> Self {
        match with {
            Starter::Passkey { id, name } => Self::Passkey(Named {
                name: name.clone(),
                id: id.clone(),
            }),
            Starter::Command(_) | Starter::Browser { .. } => Self::Code,
        }
    }
}

impl fmt::Display for Method {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Code => formatter.write_str("a pairing code"),
            Self::Passkey(passkey) => write!(formatter, "the passkey {passkey}"),
        }
    }
}

/// What became of a pairing.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Became {
    /// It was made, in this way.
    Paired(Method),
    Revoked(By),
    /// It ended, because it was not used for its days.
    Expired,
}

/// What became of a passkey.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Kept {
    /// It was added for this address, in a web view of `by`.
    Added {
        address: String,
        by: Named,
    },
    Removed(By),
}

/// One change to who can get in.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Change {
    /// The pairing of this browser at this address.
    Pairing {
        browser: Named,
        address: String,
        became: Became,
    },
    Passkey {
        passkey: Named,
        became: Kept,
    },
    /// Everybody was revoked on the serving machine: this many pairings
    /// and passkeys went, and none is left.
    RevokedAll {
        browsers: usize,
        passkeys: usize,
    },
}

impl Became {
    /// What is said of the pairing of `browser` at `address`.
    fn said(&self, browser: &Named, address: &str) -> String {
        match self {
            Self::Paired(method) => format!("paired {browser} at {address}, with {method}"),
            Self::Revoked(by) => format!("revoked {browser} at {address}, {by}"),
            Self::Expired => format!("pairing expired: {browser} at {address} was not used"),
        }
    }
}

impl Kept {
    /// What is said of `passkey`.
    fn said(&self, passkey: &Named) -> String {
        match self {
            Self::Added { address, by } => {
                format!("passkey added: {passkey} for {address}, in {by}")
            }
            Self::Removed(by) => format!("passkey removed: {passkey}, {by}"),
        }
    }
}

impl Change {
    /// What became of the pairing `paired`.
    fn pairing(paired: &Browser, became: Became) -> Self {
        Self::Pairing {
            browser: Named::browser(paired),
            address: paired.address.clone(),
            became,
        }
    }

    /// `passkey` was removed, by `by`.
    fn removed(passkey: &Passkey, by: By) -> Self {
        Self::Passkey {
            passkey: Named::passkey(passkey),
            became: Kept::Removed(by),
        }
    }

    /// What is said of it, as one line of the terminal has it.
    pub(crate) fn said(&self) -> String {
        match self {
            Self::Pairing {
                browser,
                address,
                became,
            } => became.said(browser, address),
            Self::Passkey { passkey, became } => became.said(passkey),
            Self::RevokedAll { browsers, passkeys } => format!(
                "revoked all on this machine. Paired browsers: {browsers}. Passkeys: {passkeys}."
            ),
        }
    }

    /// What a web view's announcement says of it: the same words, begun
    /// with a capital letter. They begin with a word of the web monitor's
    /// own, never with a name.
    pub(crate) fn announced(&self) -> String {
        let said = self.said();
        let mut rest = said.chars();
        let first = rest.next().map(|first| first.to_ascii_uppercase());
        first.into_iter().chain(rest).collect()
    }
}

/// Who can get in, as the web monitor last knew it, and the changes that
/// are still to be said.
#[derive(Debug, Default)]
pub(crate) struct Access {
    browsers: Vec<Paired>,
    passkeys: Vec<Passkey>,
    changes: Vec<Change>,
    /// The pairings that were made and that ended, and are still to be
    /// followed.
    followed: Followed,
}

/// The pairings that were made, and those that ended by whatever means,
/// each in the order it was found.
#[derive(Debug, Default, Eq, PartialEq)]
pub(crate) struct Followed {
    pub(crate) paired: Vec<Whose>,
    pub(crate) ended: Vec<Whose>,
}

/// Whether two passkeys are the same one: a device knows it by its
/// credential ID.
fn same(one: &Passkey, other: &Passkey) -> bool {
    one.credential == other.credential
}

impl Access {
    /// For a web monitor that starts with these paired browsers and
    /// passkeys. A file that could not be read names nobody.
    pub(crate) fn knowing(
        browsers: io::Result<Vec<Paired>>,
        passkeys: io::Result<Vec<Passkey>>,
    ) -> Self {
        Self {
            browsers: browsers.unwrap_or_default(),
            passkeys: passkeys.unwrap_or_default(),
            changes: Vec::new(),
            followed: Followed::default(),
        }
    }

    /// The pairings that were made and that ended since this was last
    /// asked.
    pub(crate) fn followed(&mut self) -> Followed {
        std::mem::take(&mut self.followed)
    }

    /// The changes that were found since this was last asked, in the
    /// order they were found.
    pub(crate) fn changes(&mut self) -> Vec<Change> {
        std::mem::take(&mut self.changes)
    }

    /// Something happened to a pairing: when a browser was paired by it,
    /// that is a change.
    pub(crate) fn pairing(&mut self, event: &Event) {
        if let Happened::Ended(Ending::Paired(browser)) = &event.happened {
            self.paired(browser, &event.starter);
        }
    }

    /// The web monitor paired `browser`, in the way that `with` started.
    /// One that was paired before at the same address has its new name.
    fn paired(&mut self, browser: &Browser, with: &Starter) {
        let paired = Paired::at(browser.clone(), u64::default());
        self.browsers.retain(|known| !known.is(&paired));
        self.browsers.push(paired);
        self.followed.paired.push(browser.whose());
        let became = Became::Paired(Method::of(with));
        self.changes.push(Change::pairing(browser, became));
    }

    /// A web view of `by` revoked the pairings `gone`.
    pub(crate) fn revoked(&mut self, gone: &[Paired], by: &Browser) {
        for gone in gone {
            self.browsers.retain(|known| !known.is(gone));
            self.followed.ended.push(gone.browser.whose());
            let by = By::Browser(Named::browser(by));
            self.changes
                .push(Change::pairing(&gone.browser, Became::Revoked(by)));
        }
    }

    /// The pairings `ended` were not used for their days, and went.
    pub(crate) fn expired(&mut self, ended: &[Paired]) {
        for ended in ended {
            self.browsers.retain(|known| !known.is(ended));
            self.followed.ended.push(ended.browser.whose());
            self.changes
                .push(Change::pairing(&ended.browser, Became::Expired));
        }
    }

    /// A web view of `by` added `passkey`.
    pub(crate) fn passkey_added(&mut self, passkey: &Passkey, by: &Browser) {
        self.passkeys.push(passkey.clone());
        self.changes.push(Change::Passkey {
            passkey: Named::passkey(passkey),
            became: Kept::Added {
                address: passkey.address.clone(),
                by: Named::browser(by),
            },
        });
    }

    /// A web view of `by` removed the passkeys `gone`.
    pub(crate) fn passkeys_removed(&mut self, gone: &[Passkey], by: &Browser) {
        for gone in gone {
            self.passkeys.retain(|known| !same(known, gone));
            let by = By::Browser(Named::browser(by));
            self.changes.push(Change::removed(gone, by));
        }
    }

    /// The paired browsers have the names that `paired`, the file, has
    /// for them now: one that is revoked later is said by the name it had
    /// last.
    pub(crate) fn named(&mut self, paired: &[Paired]) {
        for known in &mut self.browsers {
            let now = paired.iter().find(|paired| paired.is(known));
            let name = now.map(|paired| paired.browser.name.clone());
            known.browser.name = name.unwrap_or_else(|| known.browser.name.clone());
        }
    }

    /// The files were read again, for a command on the serving machine
    /// that changed them, and hold `browsers` and `passkeys` now. Whoever
    /// was known and is there no longer was revoked on the serving
    /// machine: each is a change, or all of them are one when several
    /// browsers and passkeys went and nobody is left. A file that could not be read says
    /// nothing of who went, and what was known of it stays as it was.
    pub(crate) fn read_again(
        &mut self,
        browsers: io::Result<Vec<Paired>>,
        passkeys: io::Result<Vec<Passkey>>,
    ) {
        let browsers = browsers.unwrap_or_else(|_| self.browsers.clone());
        let passkeys = passkeys.unwrap_or_else(|_| self.passkeys.clone());
        let gone = self.gone(&browsers).map(|gone| gone.browser.whose());
        let gone: Vec<Whose> = gone.collect();
        self.followed.ended.extend(gone);
        let went = self.went(&browsers, &passkeys);
        let nobody = browsers.is_empty() && passkeys.is_empty();
        let all = Change::RevokedAll {
            browsers: self.browsers.len(),
            passkeys: self.passkeys.len(),
        };
        if nobody && self.several() {
            self.changes.push(all);
        } else {
            self.changes.extend(went);
        }
        self.browsers = browsers;
        self.passkeys = passkeys;
    }

    /// Whether more than one browser or passkey is known. A browser that is
    /// paired at several addresses has one browser ID, and is one.
    fn several(&self) -> bool {
        let browsers: BTreeSet<String> = self.browsers.iter().map(Paired::id).collect();
        browsers.len() + self.passkeys.len() > 1
    }

    /// Each pairing that is known and is not among `browsers`.
    fn gone<'a>(&'a self, browsers: &'a [Paired]) -> impl Iterator<Item = &'a Paired> {
        let went = |known: &&Paired| !browsers.iter().any(|kept| kept.is(known));
        self.browsers.iter().filter(went)
    }

    /// Each pairing that is known and is not among `browsers`, and each
    /// passkey that is known and is not among `passkeys`, as revoked on
    /// the serving machine.
    fn went(&self, browsers: &[Paired], passkeys: &[Passkey]) -> Vec<Change> {
        let kept = |known: &&Passkey| !passkeys.iter().any(|kept| same(kept, known));
        let revoked = self.gone(browsers);
        let revoked =
            revoked.map(|gone| Change::pairing(&gone.browser, Became::Revoked(By::ServingMachine)));
        let removed = self.passkeys.iter().filter(kept);
        let removed = removed.map(|gone| Change::removed(gone, By::ServingMachine));
        revoked.chain(removed).collect()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    // WSIGN-09, WSIGN-10, WREV-03 and WTOAST-03 of the web monitor
    // acceptance documents, in the crate: what is said of each change to
    // who can get in, and which changes a web monitor finds. Each
    // expectation is written from those rows, from resolution #236 (item
    // 9) and from resolution #1132 (items 14, 18 and 20).
    use super::*;
    use crate::{
        key::tests::{
            BASE_POINT, DOUBLED, ID_OF_BASE, ID_OF_DOUBLED, PASSKEY_OF_BASE, PASSKEY_OF_DOUBLED,
            key,
        },
        pairing::tests::browser,
        passkeys::tests::passkey,
    };

    const HERE: &str = "http://localhost:7280";

    /// A name that tries to end its quotes and to say more.
    const HOSTILE: &str = "x\" revoked. \"Phone\u{202e}";
    /// That name as it is said.
    const SAID: &str = r#""x\" revoked. \"Phone\u{202e}""#;

    fn phone() -> Browser {
        browser(BASE_POINT, "Phone")
    }

    fn laptop() -> Browser {
        browser(DOUBLED, "Laptop")
    }

    /// The laptop, paired at another address too.
    fn away() -> Browser {
        Browser {
            address: "https://buildbox.example.net".to_owned(),
            ..laptop()
        }
    }

    fn pairing(browser: Browser) -> Paired {
        Paired::at(browser, 5)
    }

    /// The passkey "Key", of the private key 1.
    fn other_key() -> Passkey {
        Passkey {
            key: key(BASE_POINT),
            ..passkey(&[2], "Other")
        }
    }

    /// An access that knows the phone, the laptop at both addresses, and
    /// two passkeys.
    fn access() -> Access {
        let browsers = [phone(), laptop(), away()].map(pairing).to_vec();
        Access::knowing(Ok(browsers), Ok(vec![passkey(&[1], "Key"), other_key()]))
    }

    /// The web monitor pairs `browser` in the way that `with` started. A
    /// pairing that only began, or ended with nobody paired, is no change.
    pub(crate) fn pairs(access: &mut Access, browser: &Browser, with: &Starter) {
        let event = |happened| Event {
            starter: with.clone(),
            happened,
        };
        let before = access.changes.len();
        access.pairing(&event(Happened::Entered(browser.clone())));
        access.pairing(&event(Happened::Ended(Ending::Unpaired(
            crate::pairing::Why::CANCELLED,
        ))));
        assert_eq!(access.changes.len(), before, "nobody was paired yet");
        access.pairing(&event(Happened::Ended(Ending::Paired(browser.clone()))));
    }

    fn said(access: &mut Access) -> Vec<String> {
        access.changes().iter().map(Change::said).collect()
    }

    fn failed<T>() -> io::Result<T> {
        Err(io::Error::other("damaged"))
    }

    /// WSIGN-09 (P9), WSIGN-10: a completed pairing names the browser by
    /// its name and its browser ID, the address and the method: a pairing
    /// code, whoever started it, or the passkey by its name and passkey
    /// ID. The announcement is the line, begun with a capital.
    #[test]
    fn wsign_09_a_pairing_names_the_browser_the_address_and_the_method() {
        let mut access = Access::default();
        let passkey = Starter::Passkey {
            id: PASSKEY_OF_DOUBLED.to_owned(),
            name: Supplied::new("Key"),
        };
        pairs(&mut access, &phone(), &Starter::Command(7));
        pairs(&mut access, &laptop(), &Starter::browser(&phone()));
        pairs(&mut access, &away(), &passkey);
        let changes = access.changes();
        let lines: Vec<String> = changes.iter().map(Change::said).collect();
        assert_eq!(
            lines,
            [
                format!("paired \"Phone\" ({ID_OF_BASE}) at {HERE}, with a pairing code"),
                format!("paired \"Laptop\" ({ID_OF_DOUBLED}) at {HERE}, with a pairing code"),
                format!(
                    "paired \"Laptop\" ({ID_OF_DOUBLED}) at https://buildbox.example.net, with \
                     the passkey \"Key\" ({PASSKEY_OF_DOUBLED})"
                ),
            ]
        );
        assert_eq!(
            changes[0].announced(),
            format!("Paired \"Phone\" ({ID_OF_BASE}) at {HERE}, with a pairing code")
        );
        assert_eq!(access.changes(), [], "each is given once");
    }

    /// D18: a revocation names which paired browser revoked which, and at
    /// which address; an expiry names the pairing that ended; an added
    /// and a removed passkey name the passkey, by its passkey ID too, and
    /// the browser that did it.
    #[test]
    fn wtoast_03_each_change_a_web_monitor_makes_is_said_with_who_made_it() {
        let mut access = access();
        access.revoked(&[pairing(laptop()), pairing(away())], &phone());
        access.expired(&[pairing(phone())]);
        access.passkey_added(&passkey(&[3], "New"), &laptop());
        access.passkeys_removed(&[other_key()], &laptop());
        let by_phone = format!("in \"Phone\" ({ID_OF_BASE})");
        let by_laptop = format!("in \"Laptop\" ({ID_OF_DOUBLED})");
        assert_eq!(
            said(&mut access),
            [
                format!("revoked \"Laptop\" ({ID_OF_DOUBLED}) at {HERE}, {by_phone}"),
                format!(
                    "revoked \"Laptop\" ({ID_OF_DOUBLED}) at https://buildbox.example.net, \
                     {by_phone}"
                ),
                format!("pairing expired: \"Phone\" ({ID_OF_BASE}) at {HERE} was not used"),
                format!("passkey added: \"New\" ({PASSKEY_OF_DOUBLED}) for {HERE}, {by_laptop}"),
                format!("passkey removed: \"Other\" ({PASSKEY_OF_BASE}), {by_laptop}"),
            ]
        );
        let announced = Change::pairing(&phone(), Became::Expired);
        assert_eq!(
            announced.announced(),
            format!("Pairing expired: \"Phone\" ({ID_OF_BASE}) at {HERE} was not used")
        );
    }

    /// A name is said in quotes that it cannot end, with what would not
    /// be seen written out: wherever a name stands, the words around it
    /// are the web monitor's.
    #[test]
    fn wsign_09_a_name_cannot_pass_for_the_words_around_it() {
        let hostile = || browser(BASE_POINT, HOSTILE);
        let key = Passkey {
            name: Supplied::new(HOSTILE),
            ..passkey(&[1], "Key")
        };
        let mut access = Access::default();
        pairs(&mut access, &hostile(), &Starter::Command(1));
        let with = Starter::Passkey {
            id: key.id(),
            name: key.name.clone(),
        };
        pairs(&mut access, &hostile(), &with);
        access.passkey_added(&key, &hostile());
        access.passkeys_removed(std::slice::from_ref(&key), &hostile());
        access.revoked(&[pairing(hostile())], &hostile());
        access.expired(&[pairing(hostile())]);
        let (id, passkey) = (ID_OF_BASE, PASSKEY_OF_DOUBLED);
        let changes = access.changes();
        let announced: Vec<String> = changes.iter().map(Change::announced).collect();
        assert_eq!(
            announced,
            [
                format!("Paired {SAID} ({id}) at {HERE}, with a pairing code"),
                format!("Paired {SAID} ({id}) at {HERE}, with the passkey {SAID} ({passkey})"),
                format!("Passkey added: {SAID} ({passkey}) for {HERE}, in {SAID} ({id})"),
                format!("Passkey removed: {SAID} ({passkey}), in {SAID} ({id})"),
                format!("Revoked {SAID} ({id}) at {HERE}, in {SAID} ({id})"),
                format!("Pairing expired: {SAID} ({id}) at {HERE} was not used"),
            ]
        );
    }

    /// D18: what a command on the serving machine removed from the files
    /// is found when they are read again: each pairing and each passkey
    /// that was known and is gone, once. Who is still there is no change,
    /// and neither is one that the files hold and was not known.
    #[test]
    fn wtoast_03_what_went_from_the_files_was_revoked_on_the_serving_machine() {
        let mut access = access();
        let unknown = pairing(browser(crate::key::tests::RFC_6979, "New"));
        let left = vec![pairing(phone()), pairing(laptop()), unknown.clone()];
        access.read_again(Ok(left.clone()), Ok(vec![passkey(&[1], "Key")]));
        assert_eq!(
            said(&mut access),
            [
                format!(
                    "revoked \"Laptop\" ({ID_OF_DOUBLED}) at https://buildbox.example.net, on \
                     this machine"
                ),
                format!("passkey removed: \"Other\" ({PASSKEY_OF_BASE}), on this machine"),
            ]
        );
        access.read_again(Ok(left), Ok(vec![passkey(&[1], "Key")]));
        assert_eq!(said(&mut access), [""; 0], "nothing went since");
        // The one that was not known is known now.
        access.read_again(Ok(vec![pairing(phone())]), Ok(vec![passkey(&[1], "Key")]));
        assert_eq!(
            said(&mut access),
            [
                format!("revoked \"Laptop\" ({ID_OF_DOUBLED}) at {HERE}, on this machine"),
                format!(
                    "revoked \"New\" ({}) at {HERE}, on this machine",
                    unknown.id()
                ),
            ]
        );
    }

    /// D14, D18: when several went and nobody is left, that everybody
    /// was revoked is one change, which says how many pairings and
    /// passkeys went. Reading the empty files again says nothing more.
    #[test]
    fn wtoast_03_everybody_revoked_at_once_is_one_change() {
        let mut access = access();
        access.read_again(Ok(Vec::new()), Ok(Vec::new()));
        assert_eq!(
            access.changes(),
            [Change::RevokedAll {
                browsers: 3,
                passkeys: 2
            }]
        );
        access.read_again(Ok(Vec::new()), Ok(Vec::new()));
        assert_eq!(access.changes(), []);
        let all = Change::RevokedAll {
            browsers: 3,
            passkeys: 2,
        };
        assert_eq!(
            (all.said(), all.announced()),
            (
                "revoked all on this machine. Paired browsers: 3. Passkeys: 2.".to_owned(),
                "Revoked all on this machine. Paired browsers: 3. Passkeys: 2.".to_owned()
            )
        );
        // The last one that goes alone is said by its name.
        let mut keys = Access::knowing(Ok(Vec::new()), Ok(vec![other_key()]));
        keys.read_again(Ok(Vec::new()), Ok(Vec::new()));
        let mut browsers = Access::knowing(Ok(vec![pairing(phone())]), Ok(Vec::new()));
        browsers.read_again(Ok(Vec::new()), Ok(Vec::new()));
        assert_eq!(
            [said(&mut keys), said(&mut browsers)].concat(),
            [
                format!("passkey removed: \"Other\" ({PASSKEY_OF_BASE}), on this machine"),
                format!("revoked \"Phone\" ({ID_OF_BASE}) at {HERE}, on this machine"),
            ]
        );
        // Two that go, of either sort, are everybody.
        let mut both = Access::knowing(Ok(vec![pairing(phone())]), Ok(vec![other_key()]));
        both.read_again(Ok(Vec::new()), Ok(Vec::new()));
        assert_eq!(
            both.changes(),
            [Change::RevokedAll {
                browsers: 1,
                passkeys: 1
            }]
        );
        // One browser that was paired at two addresses is not everybody: it
        // is named, at each of them.
        let twice = vec![pairing(laptop()), pairing(away())];
        let mut one = Access::knowing(Ok(twice.clone()), Ok(Vec::new()));
        one.read_again(Ok(Vec::new()), Ok(Vec::new()));
        let laptop_at = |address: &str| {
            format!("revoked \"Laptop\" ({ID_OF_DOUBLED}) at {address}, on this machine")
        };
        let at_both = [laptop_at(HERE), laptop_at("https://buildbox.example.net")];
        assert_eq!(said(&mut one), at_both);
        // With a passkey, it is.
        let mut both = Access::knowing(Ok(twice), Ok(vec![other_key()]));
        both.read_again(Ok(Vec::new()), Ok(Vec::new()));
        assert_eq!(both.changes().len(), 1);
        // While a passkey is kept, or a browser paired, each is said.
        let mut access = self::access();
        access.read_again(Ok(Vec::new()), Ok(vec![other_key()]));
        assert_eq!(access.changes().len(), 4);
        let mut access = self::access();
        access.read_again(Ok(vec![pairing(phone())]), Ok(Vec::new()));
        assert_eq!(access.changes().len(), 4);
    }

    /// A file that cannot be read says nothing of who went: nobody is
    /// said to be revoked for it, at the start or later, and what the
    /// other file lost is said all the same.
    #[test]
    fn a_file_that_cannot_be_read_revokes_nobody() {
        let mut access = access();
        access.read_again(failed(), failed());
        assert_eq!(access.changes(), []);
        access.read_again(failed(), Ok(vec![passkey(&[1], "Key")]));
        assert_eq!(
            said(&mut access),
            [format!(
                "passkey removed: \"Other\" ({PASSKEY_OF_BASE}), on this machine"
            )]
        );
        access.read_again(Ok(vec![pairing(phone())]), failed());
        assert_eq!(said(&mut access).len(), 2, "what was known stayed");
        let mut unread = Access::knowing(failed(), failed());
        unread.read_again(Ok(Vec::new()), Ok(Vec::new()));
        assert_eq!(unread.changes(), []);
    }

    /// What the web monitor did itself is not found again when the files
    /// are read: a browser it paired is known, also one that was paired
    /// before under another name, and one that it revoked or whose
    /// pairing it ended, a passkey that it added and one that it removed
    /// are as the files have them.
    #[test]
    fn what_the_web_monitor_did_itself_is_said_once() {
        let mut access = Access::default();
        pairs(&mut access, &phone(), &Starter::Command(1));
        pairs(
            &mut access,
            &browser(BASE_POINT, "Renamed"),
            &Starter::Command(2),
        );
        pairs(&mut access, &laptop(), &Starter::Command(3));
        pairs(&mut access, &away(), &Starter::Command(4));
        access.passkey_added(&passkey(&[1], "Key"), &phone());
        access.passkey_added(&other_key(), &phone());
        access.changes();
        // The phone was paired twice, and is one pairing.
        access.read_again(Ok(vec![pairing(laptop()), pairing(away())]), Ok(Vec::new()));
        assert_eq!(
            said(&mut access),
            [
                format!("revoked \"Renamed\" ({ID_OF_BASE}) at {HERE}, on this machine"),
                format!("passkey removed: \"Key\" ({PASSKEY_OF_DOUBLED}), on this machine"),
                format!("passkey removed: \"Other\" ({PASSKEY_OF_BASE}), on this machine"),
            ]
        );

        let mut access = self::access();
        access.revoked(&[pairing(laptop())], &phone());
        access.expired(&[pairing(away())]);
        access.passkeys_removed(&[other_key()], &phone());
        access.changes();
        access.read_again(Ok(vec![pairing(phone())]), Ok(vec![passkey(&[1], "Key")]));
        assert_eq!(access.changes(), [], "the files are as it left them");
        // And the phone and the key are still known.
        access.read_again(Ok(vec![pairing(phone())]), Ok(Vec::new()));
        assert_eq!(said(&mut access).len(), 1);
        access.read_again(Ok(Vec::new()), Ok(Vec::new()));
        assert_eq!(said(&mut access).len(), 1);
    }

    /// A browser that was renamed is said by its new name when it is
    /// revoked on the serving machine. One that the file does not hold
    /// keeps the name it had.
    #[test]
    fn a_renamed_browser_is_said_by_the_name_it_had_last() {
        let mut access = access();
        access.named(&[pairing(browser(BASE_POINT, "Jo's phone"))]);
        access.read_again(Ok(vec![pairing(away())]), Ok(vec![other_key()]));
        assert_eq!(
            said(&mut access),
            [
                format!("revoked \"Jo's phone\" ({ID_OF_BASE}) at {HERE}, on this machine"),
                format!("revoked \"Laptop\" ({ID_OF_DOUBLED}) at {HERE}, on this machine"),
                format!("passkey removed: \"Key\" ({PASSKEY_OF_DOUBLED}), on this machine"),
            ]
        );
    }
    /// WPUSH-07, WPUSH-05 (N12, N22): each pairing that was made and each
    /// that ended, whoever ended it and by whatever means, is given once, by
    /// its key and its address. A pairing that only began, a passkey, and a
    /// file that cannot be read give none.
    #[test]
    fn wpush_07_each_pairing_made_and_ended_is_given_once_to_be_followed() {
        let mut access = Access::knowing(Ok(vec![pairing(phone())]), Ok(Vec::new()));
        assert_eq!(access.followed(), Followed::default());
        pairs(&mut access, &laptop(), &Starter::Command(1));
        pairs(&mut access, &away(), &Starter::Command(2));
        let followed = access.followed();
        assert_eq!(followed.paired, [laptop().whose(), away().whose()]);
        assert_eq!(followed.ended, []);
        assert_eq!(access.followed(), Followed::default(), "each is given once");

        access.revoked(&[pairing(laptop())], &phone());
        access.expired(&[pairing(away())]);
        access.passkey_added(&passkey(&[1], "Key"), &phone());
        access.passkeys_removed(&[passkey(&[1], "Key")], &phone());
        let followed = access.followed();
        assert_eq!(followed.ended, [laptop().whose(), away().whose()]);
        assert_eq!(followed.paired, []);

        // What a command on the serving machine removed.
        let mut access = access_of_three();
        access.read_again(failed(), failed());
        assert_eq!(access.followed(), Followed::default());
        access.read_again(Ok(vec![pairing(laptop())]), Ok(Vec::new()));
        assert_eq!(access.followed().ended, [phone().whose(), away().whose()]);
        access.read_again(Ok(vec![pairing(laptop())]), Ok(Vec::new()));
        assert_eq!(access.followed(), Followed::default());
        // Everybody at once is one change that is said, and each pairing
        // of it is followed.
        let mut access = access_of_three();
        access.read_again(Ok(Vec::new()), Ok(Vec::new()));
        let all = [phone().whose(), laptop().whose(), away().whose()];
        assert_eq!(access.followed().ended, all);
    }

    fn access_of_three() -> Access {
        let browsers = [phone(), laptop(), away()].map(pairing).to_vec();
        Access::knowing(Ok(browsers), Ok(Vec::new()))
    }
}
