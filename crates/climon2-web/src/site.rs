//! What a web monitor's visitors and commands act on: the pairing under
//! way and the file of paired browsers. A browser that answers its
//! challenge is judged against that file as it is at that moment
//! ([`crate::signin`]), so a pairing is good from the moment it is saved,
//! across a restart, and until the file no longer holds it. A pairing
//! request arrives here as the body of a `POST` that passed every check
//! ([`crate::request`]), and a command as a message of the command socket
//! ([`crate::control`]). What its visitors were refused is counted here
//! ([`crate::refused`]), by reason and never one by one.
//!
//! Every answer to a pairing request is one of a few fixed JSON objects
//! with status 200, and every refusal of a code is the same one, whatever
//! was wrong (resolution #1143, item 8). A body that is not the object
//! its path expects gets the 400.
use crate::{
    answers::{self, Answer, Refusal},
    browsers::{self, Life, Paired},
    clock::Now,
    json,
    key::PublicKey,
    pairing::{Browser, Entry, Event, Pairing, Starter, Status},
    passkeys::challenge::Mint,
    records,
    refused::{Counts, Reason},
    request::{Addresses, Post, Posting},
    signin::{Challenge, NONCE_BYTES},
    standing::{self, Standing},
    supplied::Supplied,
    visitors::Desk,
};
use climon2_core::config::web::Origin;
use serde_json::json;
use std::{
    io,
    path::{Path, PathBuf},
};

mod limit;
mod passkey;

pub(crate) use limit::{Approved, Unstarted};

/// The answer to every other code, and to every passkey that pairs
/// nobody.
const REFUSED: &str = "{\"result\":\"refused\"}";
const WAITING: &str = "{\"result\":\"waiting\"}";
const PAIRED: &str = "{\"result\":\"paired\"}";
const ENDED: &str = "{\"result\":\"ended\"}";
/// The answer to the browser whose time to be approved ran out.
const UNANSWERED: &str = "{\"result\":\"unanswered\"}";

/// What a browser that gives itself no name is called until the user
/// names it.
const UNNAMED: &str = "Browser";

/// Random bytes, as the operating system gives them.
type Random = fn(&mut [u8]) -> io::Result<()>;

/// The pairing and the paired browsers of one web monitor.
#[derive(Debug)]
pub(crate) struct Site {
    pairing: Pairing,
    /// The home's `web` folder, which holds the file of paired browsers.
    folder: PathBuf,
    /// The addresses this web monitor is served at.
    addresses: Addresses,
    random: Random,
    /// How long a pairing lasts without use.
    life: Life,
    /// What visitors were refused since the last summary.
    refused: Counts,
    /// What makes and recognises the challenges of pairings with a
    /// passkey: none until the first is asked for.
    mint: Option<Mint>,
}

/// The text of each member of the JSON object `body` holds, when it has
/// exactly the members `names`, each once, and each is text. None for
/// anything else.
fn members<const N: usize>(body: &[u8], names: [&str; N]) -> Option<[String; N]> {
    let value = json::object(body)?;
    Some(json::exactly(&value, names)?.map(str::to_owned))
}

/// The answer to a code that was the outstanding one, whose pairing was
/// started on the serving machine.
const WAITING_FOR_APPROVAL: &str = "{\"result\":\"waiting\",\"started_by\":null}";

/// The answer to a code that was the outstanding one. `started_by` names
/// the paired browser that started the pairing, and is null for one that
/// was started on the serving machine.
fn waiting_for_approval(started_by: Option<&Supplied>) -> Answer {
    started_by.map_or_else(
        || answers::object(WAITING_FOR_APPROVAL),
        |name| {
            let waiting = json!({ "result": "waiting", "started_by": name.text() });
            answers::made(&waiting.to_string())
        },
    )
}

/// The answer that tells a browser its pairing's `status`.
fn said(status: Status) -> &'static str {
    match status {
        Status::Waiting => WAITING,
        Status::Paired => PAIRED,
        Status::Unanswered => UNANSWERED,
        Status::Ended => ENDED,
    }
}

/// A site at one turn of the loop: what the visitors of that turn are
/// attended with.
pub(crate) struct Attending<'a> {
    site: &'a mut Site,
    now: Now,
}

impl Desk for Attending<'_> {
    fn post(&mut self, posting: &Posting, body: &[u8]) -> Answer {
        self.site.post(posting, body, self.now)
    }

    fn refused(&mut self, reason: Reason) {
        self.site.refuse(reason);
    }

    /// The challenge's nonce is 32 bytes of the web monitor's randomness,
    /// new each time.
    fn challenge(&mut self, address: &str) -> io::Result<Challenge> {
        let mut nonce = [u8::default(); NONCE_BYTES];
        (self.site.random)(&mut nonce)?;
        Ok(Challenge::new(nonce, address))
    }

    /// Judged against the file of paired browsers as it is now, less
    /// every pairing that was not used for its life (THR-02): one that
    /// has ended signs in no more, whether or not it has gone from the
    /// file yet. While the file cannot be read, nobody is signed in.
    fn admits(&mut self, challenge: &Challenge, answer: &str) -> Option<Paired> {
        let mut paired = browsers::read(&self.site.folder).unwrap_or_default();
        paired.retain(|paired| !paired.ended(self.site.life, self.now.wall));
        challenge.admits(answer, &paired)
    }
}

impl Site {
    /// The site at `now`, for the visitors of one turn.
    pub(crate) fn at(&mut self, now: Now) -> Attending<'_> {
        Attending { site: self, now }
    }

    /// The site of the web monitor whose files are in the `web` folder
    /// `folder` and that is served at `addresses`, drawing codes from
    /// `random`. A pairing that was not used for `life` signs in no more.
    pub(crate) fn new(folder: &Path, addresses: Addresses, random: Random, life: Life) -> Self {
        Self {
            pairing: Pairing::new(),
            folder: folder.to_owned(),
            addresses,
            random,
            life,
            refused: Counts::default(),
            mint: None,
        }
    }

    /// The public address `address` is not served any more: no pairing is
    /// started for it from now on.
    pub(crate) fn withdraws(&mut self, address: &Origin) {
        self.addresses.withdraws(address);
    }

    /// The addresses this web monitor is served at now.
    pub(crate) fn addresses(&self) -> &Addresses {
        &self.addresses
    }

    /// A turn of the loop begins at `now`.
    pub(crate) fn turn(&mut self, now: Now) {
        self.pairing.turn(now.monotonic);
    }

    /// A visitor was refused for `reason`: it is counted, and recorded by
    /// itself only at the most detailed level.
    fn refuse(&mut self, reason: Reason) {
        self.refused.count(reason);
        records::visitor_refused(reason);
    }

    /// What visitors were refused since this was last taken.
    pub(crate) fn refused(&mut self) -> &mut Counts {
        &mut self.refused
    }

    /// The answer to the pairing request `posting` with `body`, at `now`.
    /// A body that is not what its path expects is counted as a refusal,
    /// and so is a code that came while none was outstanding.
    pub(crate) fn post(&mut self, posting: &Posting, body: &[u8], now: Now) -> Answer {
        let answered = match posting.post {
            Post::Pair => self.enter(&posting.address, body, now),
            Post::Status => self.status(body),
            Post::Challenge => self.challenges(&posting.address, body, now),
            Post::Passkey => self.pairs_again(&posting.address, body, now),
        };
        let Some(answered) = answered else {
            self.refuse(Reason::Request);
            return Refusal::OBJECT.answer(true);
        };
        answered
    }

    /// `POST /pair`: a browser enters a code. None when the body is not
    /// the object with `code`, `key` and `name`, or `key` is no public
    /// key: the code is not looked at then.
    fn enter(&mut self, address: &str, body: &[u8], now: Now) -> Option<Answer> {
        let [code, key, name] = members(body, ["code", "key", "name"])?;
        let browser = Browser {
            key: PublicKey::read(&key)?,
            name: Supplied::name(&name).unwrap_or_else(|| Supplied::new(UNNAMED)),
            address: address.to_owned(),
        };
        self.pairing.turn(now.monotonic);
        let awaited = self.pairing.awaits_code();
        let entry = self.pairing.enter(&code, browser, now.monotonic);
        Some(self.entered(entry, awaited))
    }

    /// The answer to a code whose `entry` this is. One that was refused
    /// while no code was `awaited` is counted; a wrong code is not, because
    /// it has a record of its own (D6).
    fn entered(&mut self, entry: Entry, awaited: bool) -> Answer {
        if entry == Entry::Waiting {
            return waiting_for_approval(self.pairing.started_by());
        }
        if !awaited {
            self.refuse(Reason::NoPairing);
        }
        answers::object(REFUSED)
    }

    /// `POST /pair/status`: a browser asks after its pairing. None when
    /// the body is not the object with `key`, a public key.
    fn status(&self, body: &[u8]) -> Option<Answer> {
        let [key] = members(body, ["key"])?;
        let key = PublicKey::read(&key)?;
        Some(answers::object(said(self.pairing.status(&key))))
    }

    /// `starter` cancels its pairing, or went away. False when it has
    /// none under way.
    pub(crate) fn cancel(&mut self, starter: &Starter) -> bool {
        self.pairing.cancel(starter)
    }

    /// Cancels the pairing under way, whoever started it.
    pub(crate) fn shut(&mut self) {
        self.pairing.shut();
    }

    /// The paired browsers `there` each have a web view connected at
    /// `now`. A pairing whose paired browser has had none for five
    /// minutes on end is cancelled.
    pub(crate) fn attended<'a>(&mut self, there: impl Iterator<Item = &'a Starter>, now: Now) {
        for starter in there {
            self.pairing.seen(starter, now.monotonic);
        }
        self.pairing.away(now.monotonic);
    }

    /// What a web view of the paired browser `starter` is shown at `now`
    /// of the pairing that browser started.
    pub(crate) fn standing(&self, starter: &Starter, now: Now) -> Standing {
        let shown = self.pairing.shown(starter, now.monotonic);
        Standing {
            under: shown.map(|(mark, shown)| (mark, standing::message(Some(&shown)))),
            ended: self.pairing.ended(starter).and_then(standing::notice),
        }
    }

    /// What happened to pairings since this was last asked.
    pub(crate) fn events(&mut self) -> Vec<Event> {
        self.pairing.events()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{
        answers::tests::parts,
        key::tests::{BASE_POINT, DOUBLED, text as key_text},
        pairing::{Begun, CODE_LASTS, Ending, Happened, Why},
    };
    use std::{fs, time::Duration};

    pub(crate) const AT: Now = Now {
        monotonic: Duration::from_secs(50),
        wall: Duration::from_secs(1_797_498_720),
    };
    pub(super) const HERE: &str = "http://localhost:7280";
    pub(super) const COMMAND: Starter = Starter::Command(1);
    const PAIRS: Approved = Approved::Paired;
    /// The life of a pairing where the configuration is the default.
    pub(crate) const LIFE: Life = Life::days(30);

    /// Random bytes that are all zero: the code is `22222222`.
    pub(crate) fn zeros(bytes: &mut [u8]) -> io::Result<()> {
        bytes.fill(0);
        Ok(())
    }

    pub(super) fn site(folder: &tempfile::TempDir) -> Site {
        Site::new(folder.path(), Addresses::new(7280, &[]), zeros, LIFE)
    }

    /// The status and the body of the answer to `post` with `body`, as if
    /// it came to `address`.
    pub(super) fn posted(
        site: &mut Site,
        post: Post,
        address: &str,
        body: &str,
    ) -> (String, String) {
        let posting = Posting {
            post,
            address: address.to_owned(),
            length: body.len(),
        };
        let answer = site.post(&posting, body.as_bytes(), AT);
        let (status, headers, sent) = parts(&answer);
        if status == "HTTP/1.1 200 OK" {
            let has =
                |name: &str, value: &str| headers.contains(&(name.to_owned(), value.to_owned()));
            assert!(has("Content-Type", "application/json"), "{headers:?}");
            assert!(has("Cache-Control", "no-store"), "{headers:?}");
        }
        (status, String::from_utf8(sent.to_vec()).unwrap())
    }

    pub(super) fn pair(site: &mut Site, code: &str, key: &str, name: &str) -> (String, String) {
        let body = serde_json::json!({ "code": code, "key": key_text(key), "name": name });
        posted(site, Post::Pair, HERE, &body.to_string())
    }

    pub(super) fn status(site: &mut Site, key: &str) -> String {
        let body = serde_json::json!({ "key": key_text(key) });
        let (status, body) = posted(site, Post::Status, HERE, &body.to_string());
        assert_eq!(status, "HTTP/1.1 200 OK");
        body
    }

    pub(super) fn ok(body: &str) -> (String, String) {
        ("HTTP/1.1 200 OK".to_owned(), body.to_owned())
    }

    pub(super) fn bad() -> (String, String) {
        (
            "HTTP/1.1 400 Bad Request".to_owned(),
            "Bad request\n".to_owned(),
        )
    }

    /// A browser that entered the code is told that it waits until five
    /// minutes have passed, and then that its time ran out. Nobody is
    /// paired, nothing is left to approve, and the place that started the
    /// pairing is told why it ended.
    #[test]
    fn an_unanswered_pairing_ends_at_five_minutes_with_nobody_paired() {
        let folder = crate::key_files::private_tempdir();
        let mut site = site(&folder);
        site.start(COMMAND, None, HERE, AT).unwrap().unwrap();
        pair(&mut site, "22222222", BASE_POINT, "Phone");
        site.events();
        let at = |monotonic: Duration| Now { monotonic, ..AT };
        let end = AT.monotonic + Duration::from_secs(300);
        site.turn(at(end - Duration::from_millis(1)));
        assert_eq!(status(&mut site, BASE_POINT), "{\"result\":\"waiting\"}");
        assert_eq!(site.events(), []);
        site.turn(at(end));
        assert_eq!(status(&mut site, BASE_POINT), "{\"result\":\"unanswered\"}");
        assert_eq!(status(&mut site, DOUBLED), "{\"result\":\"ended\"}");
        let ended = Happened::Ended(Ending::Unpaired(Why::UNANSWERED));
        assert_eq!(site.events().pop().map(|event| event.happened), Some(ended));
        assert_eq!(site.approve(&COMMAND, "Phone", at(end)), None);
        assert_eq!(browsers::read(folder.path()).unwrap(), []);
        assert_eq!(
            pair(&mut site, "22222222", BASE_POINT, "Phone"),
            ok("{\"result\":\"refused\"}")
        );
    }

    /// WSIGN-04, in the web monitor's own code: a pairing is started for
    /// the address the web monitor is served at, with a code from its
    /// randomness, good for two minutes. The browser that enters the code
    /// waits; approval saves it under the approved name and only then is
    /// it told that it is paired.
    #[test]
    fn a_started_pairing_admits_the_browser_once_it_is_approved_and_saved() {
        let folder = crate::key_files::private_tempdir();
        let mut site = site(&folder);
        let (code, begun) = site.start(COMMAND, None, HERE, AT).unwrap().unwrap();
        let fresh = Begun {
            lasts: CODE_LASTS,
            replaced: false,
        };
        assert_eq!((code.text().as_str(), begun), ("22222222", fresh));
        assert_eq!(
            pair(&mut site, "2222 2222", BASE_POINT, "Safari, iPhone"),
            ok("{\"result\":\"waiting\",\"started_by\":null}")
        );
        assert_eq!(status(&mut site, BASE_POINT), "{\"result\":\"waiting\"}");
        assert_eq!(browsers::read(folder.path()).unwrap(), []);
        assert_eq!(
            site.approve(&Starter::Command(2), "Theirs", AT),
            None,
            "another place"
        );
        assert_eq!(status(&mut site, BASE_POINT), "{\"result\":\"waiting\"}");

        assert_eq!(site.approve(&COMMAND, " My phone ", AT), Some(PAIRS));
        assert_eq!(status(&mut site, BASE_POINT), "{\"result\":\"paired\"}");
        assert_eq!(status(&mut site, DOUBLED), "{\"result\":\"ended\"}");
        let paired = browsers::read(folder.path()).unwrap();
        assert_eq!(paired.len(), 1);
        assert_eq!(paired[0].browser.key.text(), key_text(BASE_POINT));
        assert_eq!(paired[0].browser.name.text(), "My phone");
        assert_eq!(paired[0].browser.address, HERE);
        assert_eq!(paired[0].paired, 1_797_498_720);
        let events = site.events();
        let [started, entered, ended] = events.as_slice() else {
            panic!("{events:?}");
        };
        let by_command = Happened::Started {
            address: HERE.to_owned(),
            by: None,
        };
        assert_eq!(started.happened, by_command);
        let Happened::Entered(entered) = &entered.happened else {
            panic!("{entered:?}");
        };
        assert_eq!(entered.name.text(), "Safari, iPhone");
        assert_eq!(
            ended.happened,
            Happened::Ended(Ending::Paired(paired[0].browser.clone()))
        );
        assert_eq!(site.events(), []);
        assert_eq!(site.approve(&COMMAND, "Again", AT), None);
    }

    /// The browser's address is the one its request came to: `localhost`
    /// with the port it used, which need not be the web monitor's own.
    #[test]
    fn the_browser_is_paired_at_the_address_its_request_came_to() {
        let folder = crate::key_files::private_tempdir();
        let mut site = site(&folder);
        site.start(COMMAND, None, HERE, AT).unwrap().unwrap();
        let body =
            serde_json::json!({ "code": "22222222", "key": key_text(BASE_POINT), "name": "" });
        let forwarded = "http://localhost:9000";
        let answered = posted(&mut site, Post::Pair, forwarded, &body.to_string());
        assert_eq!(answered.0, "HTTP/1.1 200 OK");
        assert_eq!(site.approve(&COMMAND, "", AT), Some(PAIRS));
        let paired = browsers::read(folder.path()).unwrap();
        assert_eq!(paired[0].browser.address, forwarded);
        assert_eq!(paired[0].browser.name.text(), "Browser", "it gave no name");
    }

    /// A pairing is started only for an address the web monitor is served
    /// at, which `localhost` is on any port, and randomness that fails starts none.
    #[test]
    fn a_pairing_is_started_only_for_the_served_address() {
        let folder = crate::key_files::private_tempdir();
        let mut site = site(&folder);
        for other in [
            "https://localhost:7280",
            "http://localhost:7280/",
            "http://127.0.0.1:7280",
            "https://buildbox.example.net",
            "",
        ] {
            assert!(
                site.start(COMMAND, None, other, AT).unwrap().is_none(),
                "{other}"
            );
        }
        assert_eq!(site.events(), []);
        let dry = |_: &mut [u8]| Err(io::Error::other("dry"));
        let mut dry = Site::new(folder.path(), Addresses::new(7280, &[]), dry, LIFE);
        let unstarted = dry.start(COMMAND, None, HERE, AT).unwrap_err();
        assert!(
            matches!(&unstarted, Unstarted::Failed(error) if error.to_string() == "dry"),
            "{unstarted:?}"
        );
        assert_eq!(dry.events(), []);
    }

    /// A web monitor that lists public addresses starts a pairing for
    /// each of them, written as a browser names it, and for no other.
    #[test]
    fn a_pairing_is_started_for_a_listed_public_address() {
        let folder = crate::key_files::private_tempdir();
        let listed = ["https://web.example.com", "https://tunnel.example.net:8443"];
        let origins = listed.map(|origin| Origin::parse(origin).unwrap());
        let mut site = Site::new(folder.path(), Addresses::new(7280, &origins), zeros, LIFE);
        for other in [
            "http://web.example.com",
            "https://web.example.com/",
            "https://web.example.com:443",
            "https://tunnel.example.net",
            "https://unlisted.example.org",
        ] {
            assert!(
                site.start(COMMAND, None, other, AT).unwrap().is_none(),
                "{other}"
            );
        }
        assert_eq!(site.events(), []);
        for address in [listed[0], listed[1], HERE] {
            let started = site.start(COMMAND, None, address, AT).unwrap();
            assert!(started.is_some(), "{address}");
        }
        site.withdraws(&origins[0]);
        let mut starts = |address| site.start(COMMAND, None, address, AT).unwrap().is_some();
        assert!(!starts(listed[0]), "withdrawn");
        assert!(starts(listed[1]));
    }

    /// W8, WCON-01: every refusal of a code is the same answer: a wrong
    /// code, a code with none outstanding, a used one, an expired one and
    /// the right one at an address its pairing was not started for.
    #[test]
    fn every_refusal_of_a_code_is_the_same_answer() {
        let folder = crate::key_files::private_tempdir();
        let mut site = site(&folder);
        let refused = ok("{\"result\":\"refused\"}");
        assert_eq!(pair(&mut site, "22222222", BASE_POINT, "Phone"), refused);
        site.start(COMMAND, None, HERE, AT).unwrap().unwrap();
        assert_eq!(pair(&mut site, "22222223", BASE_POINT, "Phone"), refused);
        assert_eq!(pair(&mut site, "", BASE_POINT, "Phone"), refused);
        let right =
            serde_json::json!({ "code": "22222222", "key": key_text(BASE_POINT), "name": "Phone" });
        let elsewhere = "https://web.example.com";
        let answered = posted(&mut site, Post::Pair, elsewhere, &right.to_string());
        assert_eq!(answered, refused);
        assert_ne!(pair(&mut site, "22222222", BASE_POINT, "Phone"), refused);
        assert_eq!(pair(&mut site, "22222222", DOUBLED, "Other"), refused);
        assert!(site.cancel(&COMMAND));
        assert_eq!(pair(&mut site, "22222222", BASE_POINT, "Phone"), refused);
        site.start(COMMAND, None, HERE, AT).unwrap().unwrap();
        site.turn(Now {
            monotonic: AT.monotonic + CODE_LASTS,
            ..AT
        });
        assert_eq!(pair(&mut site, "22222222", BASE_POINT, "Phone"), refused);
        assert!(!site.cancel(&COMMAND), "it expired");
    }

    /// A body that is not the object its path expects gets the 400, and
    /// so does a key that is no public key, before the code is looked at:
    /// such a request spends no guess and cannot take the code.
    #[test]
    fn a_body_that_is_not_the_expected_object_gets_the_400() {
        let folder = crate::key_files::private_tempdir();
        let mut site = site(&folder);
        site.start(COMMAND, None, HERE, AT).unwrap().unwrap();
        site.events();
        let key = key_text(BASE_POINT);
        let off_curve = format!("{}A", &key[..key.len() - 1]);
        let pairs = [
            String::new(),
            "null".to_owned(),
            "[]".to_owned(),
            "{}".to_owned(),
            "{".to_owned(),
            "\"22222222\"".to_owned(),
            format!("{{\"code\":\"22222222\",\"key\":\"{key}\"}}"),
            "{\"code\":\"22222222\",\"name\":\"n\"}".to_owned(),
            format!("{{\"key\":\"{key}\",\"name\":\"n\"}}"),
            format!("{{\"code\":\"22222222\",\"key\":\"{key}\",\"name\":\"n\",\"more\":1}}"),
            format!("{{\"code\":22222222,\"key\":\"{key}\",\"name\":\"n\"}}"),
            format!("{{\"code\":\"22222222\",\"key\":\"{key}\",\"name\":null}}"),
            format!("{{\"code\":\"22222222\",\"key\":[\"{key}\"],\"name\":\"n\"}}"),
            format!("{{\"code\":\"22222222\",\"key\":\"{off_curve}\",\"name\":\"n\"}}"),
            "{\"code\":\"22222222\",\"key\":\"\",\"name\":\"n\"}".to_owned(),
            format!("{{\"code\":\"22222222\",\"key\":\"{key}\",\"name\":\"n\"}} x"),
            format!("{{\"code\":\"wrong\",\"key\":\"{off_curve}\",\"name\":\"n\"}}"),
            // A member twice, whether it says the same both times or not.
            format!("{{\"code\":\"22222222\",\"key\":\"{key}\",\"name\":\"n\",\"name\":\"n\"}}"),
            format!(
                "{{\"key\":\"{off_curve}\",\"code\":\"22222222\",\"key\":\"{key}\",\"name\":\"n\"}}"
            ),
        ];
        for body in &pairs {
            assert_eq!(posted(&mut site, Post::Pair, HERE, body), bad(), "{body}");
        }
        for body in [
            "",
            "{}",
            "[]",
            "{\"key\":7}",
            "{\"key\":\"AAAA\"}",
            &format!("{{\"key\":\"{off_curve}\"}}"),
            &format!("{{\"key\":\"{key}\",\"code\":\"22222222\"}}"),
            &format!("{{\"code\":\"22222222\",\"key\":\"{key}\",\"name\":\"n\"}}"),
            &format!("{{\"key\":\"{key}\",\"key\":\"{key}\"}}"),
        ] {
            assert_eq!(posted(&mut site, Post::Status, HERE, body), bad(), "{body}");
        }
        assert_eq!(site.events(), [], "no guess was spent");
        assert_eq!(
            pair(&mut site, "22222222", BASE_POINT, "Phone"),
            ok("{\"result\":\"waiting\",\"started_by\":null}"),
            "the code is still good"
        );
    }

    /// A name the browser supplies is cleaned and cut before anything
    /// shows it, and members of the object may come in any order.
    #[test]
    fn a_supplied_name_is_cleaned_before_anything_shows_it() {
        let folder = crate::key_files::private_tempdir();
        let mut site = site(&folder);
        site.start(COMMAND, None, HERE, AT).unwrap().unwrap();
        let body = format!(
            "{{\"name\":\"\\u001b[2J  Evil\\r\\nphone{}\",\"key\":\"{}\",\"code\":\"2222-2222\"}}",
            "x".repeat(100),
            key_text(BASE_POINT)
        );
        assert_eq!(
            posted(&mut site, Post::Pair, HERE, &body).0,
            "HTTP/1.1 200 OK"
        );
        let events = site.events();
        let Happened::Entered(browser) = &events[1].happened else {
            panic!("{events:?}");
        };
        assert_eq!(
            browser.name.text(),
            format!("[2J  Evilphone{}", "x".repeat(50))
        );
        assert_eq!(browser.name.text().len(), 64);
    }

    /// A browser that was approved and cannot be saved is not admitted:
    /// the pairing ends as failed, with the reason for the log.
    #[test]
    fn a_browser_that_cannot_be_saved_is_not_admitted() {
        let folder = crate::key_files::private_tempdir();
        let mut site = site(&folder);
        site.start(COMMAND, None, HERE, AT).unwrap().unwrap();
        pair(&mut site, "22222222", BASE_POINT, "Phone");
        crate::key_files::owner_only_file_anew(folder.path().join("browsers.json"), "damaged");
        site.events();
        assert_eq!(
            site.approve(&COMMAND, "Phone", AT),
            Some(Approved::NotSaved)
        );
        assert_eq!(status(&mut site, BASE_POINT), "{\"result\":\"ended\"}");
        let reason = "browsers.json is damaged: no browser was added or removed";
        let events = site.events();
        assert_eq!(events.len(), 1);
        assert_eq!(
            events[0].happened,
            Happened::Ended(Ending::Failed(reason.to_owned()))
        );
        assert_eq!(
            fs::read_to_string(folder.path().join("browsers.json")).unwrap(),
            "damaged"
        );
    }

    /// Random bytes that count up from 1 with each draw.
    fn counted(bytes: &mut [u8]) -> io::Result<()> {
        static DRAWN: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
        let drawn = DRAWN.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
        bytes.fill(drawn);
        Ok(())
    }

    fn dry(_: &mut [u8]) -> io::Result<()> {
        Err(io::Error::other("no randomness"))
    }

    /// A challenge is for the address its connection came to, and its
    /// nonce is 32 bytes drawn for it alone. Without randomness there is
    /// no challenge.
    #[test]
    fn each_challenge_draws_its_own_32_bytes() {
        let folder = crate::key_files::private_tempdir();
        let mut site = Site::new(folder.path(), Addresses::new(7280, &[]), counted, LIFE);
        let mut desk = site.at(AT);
        let first = desk.challenge(HERE).unwrap();
        let second = desk.challenge(HERE).unwrap();
        assert_ne!(first.message(), second.message());
        let nonce = |challenge: &Challenge| {
            let message: serde_json::Value = serde_json::from_str(&challenge.message()).unwrap();
            let nonce = message["nonce"].as_str().unwrap().to_owned();
            assert_eq!(nonce.len(), 43, "32 bytes in base64url");
            nonce
        };
        assert_ne!(nonce(&first), nonce(&second));
        assert_eq!(
            format!("{first:?}"),
            format!("{:?}", Challenge::new([9; 32], HERE))
        );
        let mut site = Site::new(folder.path(), Addresses::new(7280, &[]), dry, LIFE);
        assert!(site.at(AT).challenge(HERE).is_err());
    }

    /// An answer is judged against the file of paired browsers as it is
    /// at that moment: a browser signs in once it is in the file, a site
    /// that was made anew reads the same file, and a browser that is no
    /// longer in it signs in no more. A file that cannot be read as the
    /// list signs nobody in, and is left as it is.
    #[test]
    fn an_answer_is_judged_against_the_file_as_it_is_now() {
        use crate::signin::tests::{NONCE, answer, paired_at};
        let folder = crate::key_files::private_tempdir();
        let mut site = site(&folder);
        let challenge = Challenge::new(NONCE, HERE);
        let good = answer(&NONCE, HERE);
        assert_eq!(site.at(AT).admits(&challenge, &good), None);

        let paired = paired_at(HERE, "Phone");
        browsers::add(folder.path(), &paired.browser, AT.wall).unwrap();
        let admitted = site.at(AT).admits(&challenge, &good);
        assert_eq!(
            admitted.map(|paired| paired.browser),
            Some(paired.browser.clone())
        );
        // Another site over the same folder: a web monitor that started
        // again.
        let mut again = Site::new(folder.path(), Addresses::new(7280, &[]), zeros, LIFE);
        assert!(again.at(AT).admits(&challenge, &good).is_some());
        assert_eq!(
            again.at(AT).admits(&challenge, &answer(&[8; 32], HERE)),
            None
        );

        let file = folder.path().join("browsers.json");
        fs::write(&file, "damaged").unwrap();
        assert_eq!(site.at(AT).admits(&challenge, &good), None);
        assert_eq!(fs::read_to_string(&file).unwrap(), "damaged");
        fs::remove_file(&file).unwrap();
        assert_eq!(site.at(AT).admits(&challenge, &good), None);
    }

    /// WREV-03 (P13), evidence for THR-02: a pairing that was not used
    /// for its days signs in no more, from the bound on and not a second
    /// before, whether or not it is still in the file. Its answer is the
    /// one of a browser that was never paired.
    #[test]
    fn wrev_03_an_ended_pairing_signs_in_no_more_though_the_file_holds_it() {
        use crate::signin::tests::{NONCE, answer, paired_at};
        let folder = crate::key_files::private_tempdir();
        let (challenge, good) = (Challenge::new(NONCE, HERE), answer(&NONCE, HERE));
        let paired = paired_at(HERE, "Phone");
        browsers::add(folder.path(), &paired.browser, AT.wall).unwrap();
        let after = |seconds: u64| Now {
            monotonic: AT.monotonic,
            wall: AT.wall + Duration::from_secs(seconds),
        };
        for days in [30, 2] {
            let addresses = Addresses::new(7280, &[]);
            let mut site = Site::new(folder.path(), addresses, zeros, Life::days(days));
            let bound = u64::from(days) * 86_400;
            assert!(
                site.at(after(bound - 1))
                    .admits(&challenge, &good)
                    .is_some()
            );
            assert_eq!(site.at(after(bound)).admits(&challenge, &good), None);
            assert_eq!(site.at(after(bound * 9)).admits(&challenge, &good), None);
        }
        assert_eq!(browsers::read(folder.path()).unwrap().len(), 1);
    }

    /// A pairing request that comes through the desk of a turn is
    /// answered as at that turn's time.
    #[test]
    fn the_desk_of_a_turn_answers_a_pairing_request_at_its_time() {
        let folder = crate::key_files::private_tempdir();
        let mut site = site(&folder);
        site.start(COMMAND, None, HERE, AT).unwrap().unwrap();
        let body = serde_json::json!({
            "code": "22222222", "key": key_text(BASE_POINT), "name": "Phone",
        })
        .to_string();
        let posting = Posting {
            post: Post::Pair,
            address: HERE.to_owned(),
            length: body.len(),
        };
        let late = Now {
            monotonic: AT.monotonic + CODE_LASTS,
            ..AT
        };
        let (_, _, waiting) = parts(&site.at(AT).post(&posting, body.as_bytes()));
        assert_eq!(waiting, b"{\"result\":\"waiting\",\"started_by\":null}");
        let other = crate::key_files::private_tempdir();
        let mut site = self::site(&other);
        site.start(COMMAND, None, HERE, AT).unwrap().unwrap();
        let (_, _, refused) = parts(&site.at(late).post(&posting, body.as_bytes()));
        assert_eq!(refused, b"{\"result\":\"refused\"}");
    }

    /// D5, D6: of what a pairing request is refused, a code that comes
    /// while none is outstanding is counted, and so is a body that is not
    /// its path's object. A wrong code is not: it has a record of its own.
    /// Nothing else is counted: a code that is taken, a browser that asks
    /// after its pairing, and what the desk is told by the visitors.
    #[test]
    fn a_code_with_none_outstanding_and_a_wrong_body_are_counted() {
        let folder = crate::key_files::private_tempdir();
        let mut site = site(&folder);
        let counted = |site: &mut Site| {
            let counts = *site.refused();
            let by = [Reason::NoPairing, Reason::Request].map(|reason| counts.of(reason));
            (by, counts.total())
        };
        assert_eq!(counted(&mut site), ([0, 0], 0));
        pair(&mut site, "22222222", BASE_POINT, "Phone");
        assert_eq!(counted(&mut site), ([1, 0], 1), "no code outstanding");
        site.start(COMMAND, None, HERE, AT).unwrap().unwrap();
        pair(&mut site, "22222223", BASE_POINT, "Phone");
        assert_eq!(counted(&mut site), ([1, 0], 1), "a wrong code");
        pair(&mut site, "22222222", BASE_POINT, "Phone");
        status(&mut site, BASE_POINT);
        assert_eq!(counted(&mut site), ([1, 0], 1), "the code, and a status");
        pair(&mut site, "22222222", DOUBLED, "Other");
        assert_eq!(counted(&mut site), ([2, 0], 2), "the code is spent");
        assert_eq!(posted(&mut site, Post::Pair, HERE, "{}"), bad());
        assert_eq!(counted(&mut site), ([2, 1], 3));
        assert_eq!(posted(&mut site, Post::Status, HERE, "[]"), bad());
        assert_eq!(counted(&mut site), ([2, 2], 4));
        site.at(AT).refused(Reason::Deadline);
        assert_eq!(site.refused().of(Reason::Deadline), 1);
        assert_eq!(site.refused().take().map(|taken| taken.total()), Some(5));
        assert_eq!(counted(&mut site), ([0, 0], 0), "taken");

        // A code whose two minutes are over when the request is answered
        // is outstanding no longer, whether or not a turn said so.
        site.start(COMMAND, None, HERE, AT).unwrap().unwrap();
        let body = serde_json::json!({
            "code": "22222223", "key": key_text(BASE_POINT), "name": "Phone",
        })
        .to_string();
        let posting = Posting {
            post: Post::Pair,
            address: HERE.to_owned(),
            length: body.len(),
        };
        let late = Now {
            monotonic: AT.monotonic + CODE_LASTS,
            ..AT
        };
        site.post(&posting, body.as_bytes(), late);
        assert_eq!(counted(&mut site), ([1, 0], 1));
    }

    /// Cancelling ends the pairing of the place that cancels, and no
    /// other's.
    #[test]
    fn a_pairing_is_cancelled_by_its_own_place() {
        let folder = crate::key_files::private_tempdir();
        let mut site = site(&folder);
        assert!(!site.cancel(&COMMAND));
        site.start(COMMAND, None, HERE, AT).unwrap().unwrap();
        assert!(!site.cancel(&Starter::Command(2)));
        assert!(site.cancel(&COMMAND));
        assert_eq!(
            site.events().last().unwrap().happened,
            Happened::Ended(Ending::Unpaired(Why::CANCELLED))
        );
    }

    /// The paired browser that starts the pairings below, and its name.
    fn laptop() -> (Starter, Option<Supplied>) {
        let laptop = crate::pairing::tests::browser(DOUBLED, "Büro \"Laptop\"");
        (Starter::browser(&laptop), Some(laptop.name))
    }

    /// Everything the web monitor sends for `code` entered at [`HERE`]
    /// with the key [`BASE_POINT`].
    fn sent_for(site: &mut Site, code: &str) -> Vec<u8> {
        let body = serde_json::json!({ "code": code, "key": key_text(BASE_POINT), "name": "" });
        let body = body.to_string();
        let posting = Posting {
            post: Post::Pair,
            address: HERE.to_owned(),
            length: body.len(),
        };
        let answer = site.post(&posting, body.as_bytes(), AT);
        [&answer.head[..], answer.body].concat()
    }

    /// L32: the browser that entered the code of a pairing that a paired
    /// browser started is told that browser's name, as JSON holds it, in
    /// an answer that is otherwise the one for a command's pairing. The
    /// same request again gets the same answer in every byte.
    #[test]
    fn the_new_browser_is_told_the_name_of_the_paired_browser_that_waits_to_approve() {
        let folder = crate::key_files::private_tempdir();
        let mut site = site(&folder);
        site.start(COMMAND, None, HERE, AT).unwrap().unwrap();
        let by_command = String::from_utf8(sent_for(&mut site, "22222222")).unwrap();
        let null = "{\"result\":\"waiting\",\"started_by\":null}";
        assert!(
            by_command.ends_with(&format!("\r\n\r\n{null}")),
            "{by_command}"
        );

        let (starter, name) = laptop();
        site.start(starter, name, HERE, AT).unwrap().unwrap();
        let named = "{\"result\":\"waiting\",\"started_by\":\"Büro \\\"Laptop\\\"\"}";
        let expected = by_command
            .replace(null, named)
            .replace("Content-Length: 38", "Content-Length: 52");
        assert_eq!((null.len(), named.len()), (38, 52));
        let answered = sent_for(&mut site, "22222222");
        assert_eq!(String::from_utf8(answered.clone()).unwrap(), expected);
        assert_eq!(sent_for(&mut site, "2222 2222"), answered);
    }

    /// D5, D8 with L32: a pairing that a paired browser started is counted
    /// as a command's is. A code with none outstanding and a wrong body are
    /// counted once each; a wrong code and the answer that names the paired
    /// browser are counted as nothing. The single records hold their
    /// reasons alone: the paired browser's name is in none of them.
    #[test]
    fn a_paired_browsers_pairing_is_counted_as_a_commands_is() {
        use crate::log::tests::{Held, logged};
        let folder = crate::key_files::private_tempdir();
        let mut site = site(&folder);
        let held = Held::with_room(usize::MAX);
        logged(&held, |_| {
            sent_for(&mut site, "22222222");
            assert_eq!(site.refused().of(Reason::NoPairing), 1);
            let (starter, name) = laptop();
            site.start(starter, name, HERE, AT).unwrap().unwrap();
            sent_for(&mut site, "22222223");
            let named = sent_for(&mut site, "22222222");
            assert!(String::from_utf8(named.clone()).unwrap().contains("Laptop"));
            assert_eq!(sent_for(&mut site, "22222222"), named);
            assert_eq!(site.refused().total(), 1, "a wrong code and the code");
            pair(&mut site, "22222222", DOUBLED, "Other");
            assert_eq!(site.refused().of(Reason::NoPairing), 2, "the code is spent");
            assert_eq!(posted(&mut site, Post::Pair, HERE, "{}"), bad());
            assert_eq!(site.refused().of(Reason::Request), 1);
            assert_eq!(site.refused().total(), 3);
        });
        let log = held.text();
        let records: Vec<&str> = log.lines().collect();
        assert_eq!(records.len(), 3, "{log}");
        let reasons = ["no_pairing", "no_pairing", "request"];
        for (record, reason) in records.iter().zip(reasons) {
            let expected = format!("visitor refused reason=\"{reason}\"");
            assert!(record.ends_with(&expected), "{log}");
        }
        assert!(!log.contains("Laptop"), "{log}");
    }

    /// A web view is shown the pairing its own paired browser started,
    /// as that stands at the moment, and how its last one ended when
    /// nobody was paired. Another place is shown neither.
    #[test]
    fn a_paired_browser_is_shown_how_its_own_pairing_stands() {
        let folder = crate::key_files::private_tempdir();
        let mut site = site(&folder);
        let (starter, name) = laptop();
        let message = |standing: &Standing| -> serde_json::Value {
            let (_, message) = standing.under.as_ref().expect("a pairing under way");
            serde_json::from_str(message).unwrap()
        };
        let nothing = site.standing(&starter, AT);
        assert!(nothing.under.is_none() && nothing.ended.is_none());

        site.start(starter.clone(), name, HERE, AT)
            .unwrap()
            .unwrap();
        let later = Now {
            monotonic: AT.monotonic + Duration::from_millis(1500),
            ..AT
        };
        let code = site.standing(&starter, later);
        let expected = serde_json::json!({ "type": "pairing", "pairing": {
            "state": "code", "address": HERE, "code": "22222222", "expires_ms": 118_500,
        }});
        assert_eq!(message(&code), expected);
        assert_eq!(code.ended, None);
        assert!(site.standing(&COMMAND, later).under.is_none());

        sent_for(&mut site, "22222222");
        let check = site.standing(&starter, later);
        let expected = serde_json::json!({ "type": "pairing", "pairing": {
            "state": "check", "address": HERE, "check_number": "249807",
            "suggested_name": "Browser",
        }});
        assert_eq!(message(&check), expected);
        assert_ne!(check.under.unwrap().0, code.under.unwrap().0);

        assert!(site.cancel(&starter));
        let ended = site.standing(&starter, later);
        assert!(ended.under.is_none());
        let cancelled = "No browser was paired: it was cancelled.";
        assert_eq!(ended.ended.as_deref(), Some(cancelled));
        assert_eq!(site.standing(&COMMAND, later).ended, None);
    }

    /// L34: a paired browser that has a web view connected in a turn is
    /// there, and its pairing is cancelled five minutes after the last
    /// such turn. Who else is there does not count.
    #[test]
    fn a_pairing_is_cancelled_five_minutes_after_its_browser_was_last_there() {
        let folder = crate::key_files::private_tempdir();
        let mut site = site(&folder);
        let (starter, name) = laptop();
        let after = |seconds: u64, millis: u64| Now {
            monotonic: AT.monotonic + Duration::from_secs(seconds) + Duration::from_millis(millis),
            ..AT
        };
        site.start(starter.clone(), name, HERE, AT)
            .unwrap()
            .unwrap();
        let there = [COMMAND, starter.clone()];
        site.attended(there.iter(), after(100, 0));
        site.turn(after(100, 0));
        sent_for(&mut site, "22222222");
        site.events();
        let others = [COMMAND];
        site.attended(others.iter(), after(399, 999));
        assert_eq!(site.events(), []);
        assert!(site.standing(&starter, AT).under.is_some());
        site.attended(others.iter(), after(400, 0));
        let cancelled = Happened::Ended(Ending::Unpaired(Why::CANCELLED));
        assert_eq!(
            site.events().pop().map(|event| event.happened),
            Some(cancelled)
        );
        assert_eq!(site.approve(&starter, "", after(400, 0)), None);
        assert_eq!(status(&mut site, BASE_POINT), "{\"result\":\"ended\"}");
    }
}
