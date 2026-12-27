//! A browser pairs again with a passkey (web view protocol, Pairing with
//! a passkey; resolution #236, item 10; #1143, item 9): `POST
//! /passkey/challenge` gives a challenge, and `POST /passkey` pairs the
//! browser whose passkey was used for it, with no code and nobody's
//! approval.
//!
//! - Nothing is kept between the two requests. The challenge is
//!   recognised when it returns ([`Mint`]): for two minutes, for the key
//!   that asked, at the address it asked at, by the web monitor that gave
//!   it and until that ends.
//! - A browser is paired only by a passkey that is listed now, for the
//!   address the request came to, and whose device verified its user
//!   ([`asserted`]). The file of passkeys is read at each request, so a
//!   passkey that was removed pairs nobody, whenever its challenge was
//!   given.
//! - Every refusal is the same answer, whatever was wrong, and is
//!   counted with the failed credential checks.
//! - The pairing is a new paired browser, saved and told as one that a
//!   code made, and held to the same limit. `full` is said only to a
//!   passkey that checked.
//! - A challenge is not spent, because nothing remembers it. Returned
//!   again within its two minutes by the browser it paired, it changes
//!   nothing: that browser is paired already.
use super::{PAIRED, REFUSED, Site, UNNAMED, members};
use crate::{
    answers::{self, Answer},
    browsers::{self, Pairs},
    clock::Now,
    key::PublicKey,
    pairing::{Browser, Ending, Starter},
    passkeys::{
        Passkey, Passkeys,
        asserted::{self, Sent, asserted},
        attested::{self, Asked},
        challenge::{Asker, Mint},
    },
    records,
    refused::Reason,
    supplied::Supplied,
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::json;
use std::io;

/// The answer to a passkey that checked while as many browsers were
/// paired as may be.
const FULL: &str = "{\"result\":\"full\"}";

/// The fields of the body of `POST /passkey`.
const FIELDS: [&str; 6] = [
    "key",
    "name",
    "credential",
    "client_data",
    "authenticator_data",
    "signature",
];

impl Site {
    /// What makes and recognises this run's challenges. Its secret is
    /// drawn the first time one is asked for.
    fn mint(&mut self) -> io::Result<&Mint> {
        match &mut self.mint {
            Some(mint) => Ok(mint),
            none => Ok(none.insert(Mint::draw(self.random)?)),
        }
    }

    /// `POST /passkey/challenge`: a browser asks for a challenge, for
    /// its key at `address`, at `now`. None when the body is not the
    /// object with `key`, a public key. Whoever asks is given one:
    /// nothing is kept for it, and it says nothing about this web
    /// monitor.
    pub(super) fn challenges(&mut self, address: &str, body: &[u8], now: Now) -> Option<Answer> {
        let [key] = members(body, ["key"])?;
        let key = PublicKey::read(&key)?;
        let asker = Asker { key: &key, address };
        let given = self.mint().map(|mint| mint.gives(asker, now.monotonic));
        Some(match given {
            Ok(challenge) => {
                let challenge = URL_SAFE_NO_PAD.encode(challenge);
                let given = json!({ "result": "challenge", "challenge": challenge });
                answers::made(&given.to_string())
            }
            Err(error) => {
                records::no_challenge(&error);
                answers::object(REFUSED)
            }
        })
    }

    /// `POST /passkey`: a browser returns a challenge with the passkey
    /// that was used for it, at `now`. None when the body is not the
    /// object with [`FIELDS`], or `key` is no public key: nothing of it
    /// is looked at then.
    pub(super) fn pairs_again(&mut self, address: &str, body: &[u8], now: Now) -> Option<Answer> {
        let [
            key,
            name,
            credential,
            client_data,
            authenticator_data,
            signature,
        ] = members(body, FIELDS)?;
        let key = PublicKey::read(&key)?;
        let sent = Sent {
            client_data: &client_data,
            authenticator_data: &authenticator_data,
            signature: &signature,
        };
        let asker = Asker { key: &key, address };
        let Some(passkey) = self.used(&credential, sent, asker, now) else {
            self.refuse(Reason::NotPaired);
            return Some(answers::object(REFUSED));
        };
        let browser = Browser {
            key,
            name: Supplied::name(&name).unwrap_or_else(|| Supplied::new(UNNAMED)),
            address: address.to_owned(),
        };
        Some(self.paired_with(passkey, browser, now))
    }

    /// The listed passkey with the credential ID `credential`, base64url
    /// text, when `sent` is a use of it for a challenge that this web
    /// monitor gave `asker` and that is good at `now`. None for anything
    /// else, whatever it is.
    fn used(
        &self,
        credential: &str,
        sent: Sent<'_>,
        asker: Asker<'_>,
        now: Now,
    ) -> Option<Passkey> {
        let challenge = asserted::challenge(sent.client_data)?;
        let given = self.mint.as_ref()?;
        let fresh = given.recognises(&challenge, asker, now.monotonic);
        let passkey = self.listed(credential, asker.address)?;
        let asked = Asked {
            challenge: &challenge,
            address: asker.address,
        };
        (fresh && asserted(sent, asked, &passkey.key)).then_some(passkey)
    }

    /// The passkey that is listed now with the credential ID
    /// `credential`, base64url text, and was added at `address`. None
    /// while the file of passkeys cannot be read.
    fn listed(&self, credential: &str, address: &str) -> Option<Passkey> {
        let credential = attested::credential(credential)?;
        let listed = Passkeys::of(&self.folder, self.random).all().ok()?;
        let named = |passkey: &Passkey| passkey.credential == credential;
        listed
            .into_iter()
            .find(|passkey| named(passkey) && passkey.address == address)
    }

    /// Pairs `browser`, for which `passkey` was used, at `now`: it is
    /// saved to the file of paired browsers, when that has room for it,
    /// and what became of it is left to be told as a pairing's ending.
    /// A browser that is paired at that address already is left as it
    /// is, and nothing is told of it again.
    fn paired_with(&mut self, passkey: Passkey, browser: Browser, now: Now) -> Answer {
        let pairs = browsers::pair(&self.folder, &browser, false, self.life, now.wall);
        let (ending, said) = match pairs {
            Ok(Pairs::Already) => return answers::object(PAIRED),
            Ok(Pairs::Full) => {
                records::pairing_full(&browser.address);
                return answers::object(FULL);
            }
            Ok(Pairs::Anew) => (Ending::Paired(browser), PAIRED),
            Err(error) => (Ending::Failed(error.to_string()), REFUSED),
        };
        let with = Starter::Passkey {
            id: passkey.id(),
            name: passkey.name,
        };
        self.pairing.by_passkey(with, ending);
        answers::object(said)
    }
}

#[cfg(test)]
mod tests {
    // WSIGN-11 and the passkey side of WLIM-03 of the web monitor
    // acceptance documents, at Contract: a browser pairs again with a
    // passkey. Each expectation is written from those rows, from
    // resolutions #236 (items 10 and 13), #1143 (item 9) and #1134 (items
    // 13 and 30), and from the web view protocol's Pairing with a
    // passkey. Each passkey is made and used by the browser stand-in's
    // own device.
    use super::*;
    use crate::{
        browsers::{
            Paired,
            tests::{fill, numbered},
        },
        clock::Now,
        key::tests::{BASE_POINT, DOUBLED, ID_OF_BASE, key, text as key_text},
        pairing::{Event, Happened},
        passkeys::{
            asserted::tests::{VERIFYING, key as key_of},
            challenge::{GOOD_FOR, tests::nines},
            tests::counted,
        },
        request::{Addresses, Post, Posting},
        site::tests::{AT, COMMAND, HERE, LIFE, bad, ok, pair},
    };
    use climon2_test_term::browser_passkey::{Created, Device, Used};
    use serde_json::{Value, json};
    use std::{fs, time::Duration};

    const MILLI: Duration = Duration::from_millis(1);
    const REFUSED_BODY: &str = "{\"result\":\"refused\"}";
    const PAIRED_BODY: &str = "{\"result\":\"paired\"}";

    /// A web monitor's site over a folder of the test's own, with its
    /// passkeys.
    struct Home {
        _folder: tempfile::TempDir,
        /// The home's `web` folder, which only the user reaches.
        web: std::path::PathBuf,
        site: Site,
        passkeys: Passkeys,
    }

    fn home() -> Home {
        let folder = crate::key_files::private_tempdir();
        let web = folder.path().join("web");
        climon2_platform::private::private_directory(&web).unwrap();
        Home {
            site: Site::new(&web, Addresses::new(7280, &[]), counted, LIFE),
            passkeys: Passkeys::of(&web, counted),
            web,
            _folder: folder,
        }
    }

    fn after(time: Duration) -> Now {
        Now {
            monotonic: AT.monotonic + time,
            wall: AT.wall + time,
        }
    }

    impl Home {
        /// A passkey that a device made at `address` and that is listed
        /// as `name`.
        fn listed_at(&self, address: &str, name: &str) -> Created {
            let begun = self.passkeys.begin().ok().unwrap();
            let made = VERIFYING.create(&begun.challenge, address);
            let passkey = Passkey {
                credential: made.credential.clone(),
                key: key_of(&made),
                name: Supplied::name(name).unwrap(),
                address: address.to_owned(),
                added: AT.wall.as_secs(),
            };
            self.passkeys.add(passkey).ok().unwrap();
            made
        }

        fn listed(&self) -> Created {
            self.listed_at(HERE, "Keys")
        }

        /// The challenge that the browser with the key `hex` is given at
        /// `address` and `now`.
        fn challenge_at(&mut self, hex: &str, address: &str, now: Now) -> Vec<u8> {
            let body = json!({ "key": key_text(hex) }).to_string();
            let (status, answer) = self.posts(Post::Challenge, address, &body, now);
            assert_eq!(status, "HTTP/1.1 200 OK");
            let answer: Value = serde_json::from_str(&answer).unwrap();
            assert_eq!(answer["result"], "challenge");
            assert_eq!(answer.as_object().unwrap().len(), 2, "{answer}");
            let challenge = answer["challenge"].as_str().unwrap();
            URL_SAFE_NO_PAD.decode(challenge).unwrap()
        }

        /// The challenge that the browser with the key of the private
        /// key 1 is given at [`HERE`] and [`AT`].
        fn challenge(&mut self) -> Vec<u8> {
            self.challenge_at(BASE_POINT, HERE, AT)
        }

        /// The status and the body of the answer to `post` with `body`,
        /// which came to `address` at `now`.
        fn posts(&mut self, post: Post, address: &str, body: &str, now: Now) -> (String, String) {
            let (status, sent) = self.answered(post, address, body, now);
            let (_, body) = sent.split_once("\r\n\r\n").unwrap();
            (status, body.to_owned())
        }

        /// The status line of that answer, and every byte of it.
        fn answered(
            &mut self,
            post: Post,
            address: &str,
            body: &str,
            now: Now,
        ) -> (String, String) {
            let posting = Posting {
                post,
                address: address.to_owned(),
                length: body.len(),
            };
            let answer = self.site.post(&posting, body.as_bytes(), now);
            let sent = [&answer.head[..], answer.body].concat();
            let sent = String::from_utf8(sent).unwrap();
            let (status, _) = sent.split_once("\r\n").unwrap();
            (status.to_owned(), sent)
        }

        /// What the browser with the key `hex`, as `Phone`, is answered
        /// when it returns `used` at `address` and `now`.
        fn returns_at(&mut self, used: &Used, hex: &str, address: &str, now: Now) -> String {
            let body = used.request(&key_text(hex), "Phone").to_string();
            let (status, body) = self.posts(Post::Passkey, address, &body, now);
            assert_eq!(status, "HTTP/1.1 200 OK");
            body
        }

        /// What the browser with the key of the private key 1 is
        /// answered when it returns `used` at [`HERE`] and [`AT`].
        fn returns(&mut self, used: &Used) -> String {
            self.returns_at(used, BASE_POINT, HERE, AT)
        }

        fn paired(&self) -> Vec<Paired> {
            browsers::read(&self.web).unwrap()
        }

        fn file(&self) -> String {
            fs::read_to_string(self.web.join("browsers.json")).unwrap_or_default()
        }

        /// How many failed credential checks were counted since this was
        /// last asked.
        fn refusals(&mut self) -> u64 {
            let counted = self.site.refused().take();
            counted.map_or(0, |counted| counted.of(Reason::NotPaired))
        }
    }

    /// A use of `made` at [`HERE`] for `challenge`, by a device that
    /// verified its user.
    fn used(made: &Created, challenge: &[u8]) -> Used {
        VERIFYING.uses(made, challenge, HERE)
    }

    /// The ending that tells of the phone paired with the passkey `made`,
    /// listed as `Keys`.
    fn told(made: &Created, browser: Browser) -> Event {
        Event {
            starter: Starter::Passkey {
                id: made.passkey_id(),
                name: Supplied::new("Keys"),
            },
            happened: Happened::Ended(Ending::Paired(browser)),
        }
    }

    fn phone() -> Browser {
        Browser {
            key: key(BASE_POINT),
            name: Supplied::new("Phone"),
            address: HERE.to_owned(),
        }
    }

    /// `POST /passkey/challenge` gives whoever asks 40 bytes, good for 2
    /// minutes from then, and keeps nothing for them: no file is made
    /// and nothing is told. A body that is not the object with `key`, a
    /// public key, gets the 400.
    #[test]
    fn a_challenge_is_given_to_whoever_asks_and_nothing_is_kept_for_it() {
        let mut home = home();
        let challenge = home.challenge();
        assert_eq!(challenge.len(), 40);
        assert_eq!(challenge[..8], 170_000_u64.to_be_bytes());
        assert_eq!(home.challenge(), challenge, "nothing is drawn for one");
        assert_ne!(home.challenge_at(DOUBLED, HERE, AT), challenge);
        assert_eq!(home.site.events(), []);
        assert_eq!(fs::read_dir(&home.web).unwrap().count(), 0);
        assert_eq!(home.refusals(), 0);

        let key = key_text(BASE_POINT);
        for body in [
            String::new(),
            "{}".to_owned(),
            "[]".to_owned(),
            "{\"key\":7}".to_owned(),
            "{\"key\":\"AAAA\"}".to_owned(),
            format!("{{\"key\":\"{key}\",\"name\":\"Phone\"}}"),
            format!("{{\"key\":\"{key}\",\"key\":\"{key}\"}}"),
        ] {
            let answer = home.posts(Post::Challenge, HERE, &body, AT);
            assert_eq!(answer, bad(), "{body}");
        }
    }

    /// A web monitor that is given no random bytes gives no challenge,
    /// and recognises none.
    #[test]
    fn without_random_bytes_no_challenge_is_given() {
        let dry = |_: &mut [u8]| Err(io::Error::other("dry"));
        let mut home = home();
        home.site = Site::new(&home.web, Addresses::new(7280, &[]), dry, LIFE);
        let body = json!({ "key": key_text(BASE_POINT) }).to_string();
        let answer = home.posts(Post::Challenge, HERE, &body, AT);
        assert_eq!(answer, ok(REFUSED_BODY));
    }

    /// WSIGN-11 (P10, W9), WSIGN-10's "the new pairing is a new paired
    /// browser": a browser returns its challenge with a listed passkey
    /// that was used for it, and is paired with no code and nobody's
    /// approval. It is saved as a browser that a code paired is, with
    /// its key, the name it gave, the address and the date as its
    /// pairing and its last use, and told once as a pairing's ending
    /// that names the passkey. Only the key that asked is admitted.
    #[test]
    fn wsign_11_a_listed_passkey_pairs_the_browser_that_asked() {
        let mut home = home();
        let made = home.listed();
        let challenge = home.challenge();
        assert_eq!(home.paired(), []);
        assert_eq!(home.returns(&used(&made, &challenge)), PAIRED_BODY);
        let paired = home.paired();
        assert_eq!(paired, [Paired::at(phone(), AT.wall.as_secs())]);
        assert_eq!(paired[0].last_used(), AT.wall.as_secs());
        assert_eq!(paired[0].id(), ID_OF_BASE);
        assert_eq!(home.site.events(), [told(&made, phone())]);
        assert_eq!(home.refusals(), 0);
        // It signs in from then on, as any paired browser.
        use crate::{signin::Challenge, signin::tests::NONCE, visitors::Desk as _};
        let nonce = Challenge::new(NONCE, HERE);
        let unsigned = home.site.at(AT).admits(&nonce, "{}");
        assert_eq!(unsigned, None, "a pairing is no sign-in");
    }

    /// A browser that gives itself no name is paired as `Browser`, and
    /// what it calls itself is cleaned and cut as any name from outside.
    #[test]
    fn the_browser_is_paired_under_the_name_it_gave() {
        for (given, kept) in [("", "Browser"), ("\u{1b}[2JMy phone", "[2JMy phone")] {
            let mut home = home();
            let made = home.listed();
            let challenge = home.challenge();
            let body = used(&made, &challenge).request(&key_text(BASE_POINT), given);
            let answer = home.posts(Post::Passkey, HERE, &body.to_string(), AT);
            assert_eq!(answer, ok(PAIRED_BODY));
            assert_eq!(home.paired()[0].browser.name.text(), kept);
        }
    }

    /// WSIGN-11, the first bound, as a pair on the moved clock: a
    /// challenge that returns 120,000 ms after it was given pairs, and
    /// one that returns at 120,001 ms does not.
    #[test]
    fn wsign_11_a_challenge_pairs_at_2_minutes_and_not_a_millisecond_later() {
        let mut home = home();
        let made = home.listed();
        let challenge = home.challenge();
        let late = after(GOOD_FOR + MILLI);
        let answer = home.returns_at(&used(&made, &challenge), BASE_POINT, HERE, late);
        assert_eq!(answer, REFUSED_BODY);
        assert_eq!(home.paired(), []);
        let on_time = after(GOOD_FOR);
        let answer = home.returns_at(&used(&made, &challenge), BASE_POINT, HERE, on_time);
        assert_eq!(answer, PAIRED_BODY);
        assert_eq!(home.paired().len(), 1);
    }

    /// WSIGN-11, the second bound: a challenge admits the key that asked
    /// and no other. Returned for another browser's key it pairs nobody,
    /// though the passkey is listed and was used for it.
    #[test]
    fn wsign_11_a_challenge_admits_only_the_key_that_asked() {
        let mut home = home();
        let made = home.listed();
        let challenge = home.challenge();
        let answer = home.returns_at(&used(&made, &challenge), DOUBLED, HERE, AT);
        assert_eq!(answer, REFUSED_BODY);
        assert_eq!(home.paired(), []);
        assert_eq!(home.site.events(), []);
        assert_eq!(home.returns(&used(&made, &challenge)), PAIRED_BODY);
        assert_eq!(home.paired()[0].browser.key, key(BASE_POINT));
    }

    /// WSIGN-11, the third bound: a challenge is good at the address it
    /// was asked at. Returned at another address it pairs nobody, with a
    /// passkey of either address, used at either.
    #[test]
    fn wsign_11_a_challenge_is_good_at_the_address_it_was_asked_at() {
        let there = "http://localhost:9000";
        let mut home = home();
        let made = home.listed();
        let made_there = home.listed_at(there, "Keys there");
        let challenge = home.challenge();
        for passkey in [&made, &made_there] {
            for origin in [HERE, there] {
                let used = VERIFYING.uses(passkey, &challenge, origin);
                let answer = home.returns_at(&used, BASE_POINT, there, AT);
                assert_eq!(answer, REFUSED_BODY, "{origin}");
            }
        }
        assert_eq!(home.paired(), []);
        // A passkey pairs at the address it was added at alone.
        let asked_there = home.challenge_at(BASE_POINT, there, AT);
        let elsewhere = VERIFYING.uses(&made, &asked_there, there);
        assert_eq!(
            home.returns_at(&elsewhere, BASE_POINT, there, AT),
            REFUSED_BODY
        );
        let own = VERIFYING.uses(&made_there, &asked_there, there);
        assert_eq!(home.returns_at(&own, BASE_POINT, there, AT), PAIRED_BODY);
        assert_eq!(home.paired()[0].browser.address, there);
    }

    /// WSIGN-11, the fourth bound: a challenge is good until the web
    /// monitor that gave it ends. One that starts again over the same
    /// folder recognises neither a challenge of the earlier run nor,
    /// before it gave one itself, any at all.
    #[test]
    fn wsign_11_a_challenge_is_good_until_a_restart() {
        let mut home = home();
        let made = home.listed();
        let challenge = home.challenge();
        // The stand-in for a restart with the secret it had: what
        // tells the two runs apart is the secret alone.
        type Random = fn(&mut [u8]) -> io::Result<()>;
        let runs: [(Random, &str); 2] = [(nines, REFUSED_BODY), (counted, PAIRED_BODY)];
        for (random, answer) in runs {
            home.site = Site::new(&home.web, Addresses::new(7280, &[]), random, LIFE);
            assert_eq!(home.returns(&used(&made, &challenge)), REFUSED_BODY);
            let own = home.challenge_at(DOUBLED, HERE, AT);
            assert_eq!(own.len(), 40);
            assert_eq!(home.returns(&used(&made, &challenge)), answer);
        }
    }

    /// WSIGN-11: every refusal is the same answer, in every byte of its
    /// status line, headers and body, whatever was wrong, and each is
    /// counted as a failed credential check and leaves nothing else: no
    /// browser, no file of paired browsers and nothing told.
    #[test]
    fn wsign_11_every_refusal_is_the_same_answer() {
        let mut home = home();
        let made = home.listed();
        let other = VERIFYING.create(&[1; 32], HERE);
        let challenge = home.challenge();
        let good = used(&made, &challenge);
        let unverified = Device {
            verifies_user: false,
        };
        let changed = |change: fn(&mut Value)| {
            let mut body = good.request(&key_text(BASE_POINT), "Phone");
            change(&mut body);
            body.to_string()
        };
        let whole = |used: &Used| used.request(&key_text(BASE_POINT), "Phone").to_string();
        let late = after(GOOD_FOR + MILLI);
        let cases = [
            ("late", whole(&good), HERE, late),
            (
                "another key",
                good.request(&key_text(DOUBLED), "Phone").to_string(),
                HERE,
                AT,
            ),
            ("another address", whole(&good), "http://localhost:9000", AT),
            (
                "no user verification",
                whole(&unverified.uses(&made, &challenge, HERE)),
                HERE,
                AT,
            ),
            (
                "a passkey that is not listed",
                whole(&used(&other, &challenge)),
                HERE,
                AT,
            ),
            (
                "a challenge of its own making",
                whole(&used(&made, &[7; 40])),
                HERE,
                AT,
            ),
            ("no challenge", whole(&used(&made, &[])), HERE, AT),
            (
                "a credential that is none",
                changed(|body| body["credential"] = json!("")),
                HERE,
                AT,
            ),
            (
                "a credential that is no text of bytes",
                changed(|body| body["credential"] = json!("!")),
                HERE,
                AT,
            ),
            (
                "client data that is none",
                changed(|body| body["client_data"] = json!("")),
                HERE,
                AT,
            ),
            (
                "no authenticator data",
                changed(|body| body["authenticator_data"] = json!("")),
                HERE,
                AT,
            ),
            (
                "no signature",
                changed(|body| body["signature"] = json!("")),
                HERE,
                AT,
            ),
        ];
        let mut answers = Vec::new();
        for (case, body, address, now) in cases {
            let (status, sent) = home.answered(Post::Passkey, address, &body, now);
            assert_eq!(status, "HTTP/1.1 200 OK", "{case}");
            assert!(
                sent.ends_with(&format!("\r\n\r\n{REFUSED_BODY}")),
                "{case}: {sent}"
            );
            assert_eq!(home.refusals(), 1, "{case}");
            answers.push((case, sent));
        }
        // After a restart, and with the passkey removed.
        home.site = Site::new(&home.web, Addresses::new(7280, &[]), nines, LIFE);
        answers.push((
            "a restart",
            home.answered(Post::Passkey, HERE, &whole(&good), AT).1,
        ));
        let fresh = home.challenge();
        assert_eq!(
            home.passkeys
                .remove(&made.passkey_id(), &mut || false)
                .unwrap()
                .len(),
            1
        );
        let removed = whole(&used(&made, &fresh));
        answers.push((
            "removed",
            home.answered(Post::Passkey, HERE, &removed, AT).1,
        ));
        for (case, sent) in &answers {
            assert_eq!(sent, &answers[0].1, "{case}");
        }
        assert_eq!(home.refusals(), 2);
        assert_eq!(home.site.events(), []);
        assert_eq!(home.paired(), []);
        assert!(!home.web.join("browsers.json").exists());
    }

    /// WSIGN-11: a passkey that was removed while its challenge was out
    /// pairs nobody, and neither does one whose file cannot be read. The
    /// same challenge pairs once the passkey that was used is listed.
    #[test]
    fn wsign_11_a_passkey_removed_while_a_challenge_is_out_pairs_nothing() {
        let mut home = home();
        let made = home.listed();
        let kept = home.listed_at(HERE, "Other keys");
        let challenge = home.challenge();
        let returned = used(&made, &challenge);
        assert_eq!(
            home.passkeys
                .remove(&made.passkey_id(), &mut || false)
                .unwrap()
                .len(),
            1
        );
        assert_eq!(home.returns(&returned), REFUSED_BODY);
        assert_eq!(home.paired(), []);
        assert_eq!(home.site.events(), []);

        let file = home.web.join(crate::passkeys::FILE);
        let held = fs::read(&file).unwrap();
        fs::write(&file, "damaged").unwrap();
        assert_eq!(home.returns(&used(&kept, &challenge)), REFUSED_BODY);
        fs::write(&file, held).unwrap();
        assert_eq!(home.returns(&used(&kept, &challenge)), PAIRED_BODY);
    }

    /// WSIGN-11: sending it twice changes nothing. The browser that a
    /// challenge paired is answered `paired` again when it returns the
    /// same within its two minutes, and the file of paired browsers is
    /// the same to its last byte: no second browser, no new date, and
    /// nothing told again. A code's pairing under way is none of it.
    #[test]
    fn wsign_11_a_challenge_returned_twice_changes_nothing() {
        let mut home = home();
        let made = home.listed();
        home.site
            .start(COMMAND, None, HERE, AT)
            .ok()
            .unwrap()
            .unwrap();
        home.site.events();
        let challenge = home.challenge();
        let returned = used(&made, &challenge);
        assert_eq!(home.returns(&returned), PAIRED_BODY);
        assert_eq!(home.site.events().len(), 1);
        let held = home.file();

        let later = after(Duration::from_secs(60));
        for _ in 0..2 {
            let again = home.returns_at(&returned, BASE_POINT, HERE, later);
            assert_eq!(again, PAIRED_BODY);
        }
        assert_eq!(home.file(), held);
        assert_eq!(home.site.events(), []);
        assert_eq!(home.refusals(), 0);
        // The pairing that a command started still waits for its code.
        assert!(
            pair(&mut home.site, "22222222", DOUBLED, "Tablet")
                .1
                .contains("refused")
        );
    }

    /// WLIM-03 (P13, M13): with 32 browsers paired, a passkey that
    /// checked pairs no 33rd: its browser is answered `full`, nothing is
    /// told, and the file holds the same 32 to its last byte. `full` is
    /// said only to a passkey that checked; any other is refused as
    /// ever. One of the 32 is answered `paired`, and with one fewer the
    /// 32nd is paired.
    #[test]
    fn wlim_03_a_33rd_browser_is_refused_as_full_only_when_its_passkey_checked() {
        let mut home = home();
        let made = home.listed();
        let stranger = VERIFYING.create(&[1; 32], HERE);
        fill(&home.web, 32, AT.wall);
        let held = home.file();
        let challenge = home.challenge();
        assert_eq!(
            home.returns(&used(&made, &challenge)),
            "{\"result\":\"full\"}"
        );
        assert_eq!(home.returns(&used(&stranger, &challenge)), REFUSED_BODY);
        assert_eq!(home.file(), held);
        assert_eq!(home.site.events(), []);
        assert_eq!(home.refusals(), 1, "full is no failed credential check");

        // One of the 32, at its own address.
        let own = numbered(5).address;
        let listed_there = home.listed_at(&own, "Keys there");
        let asked = home.challenge_at(BASE_POINT, &own, AT);
        let its = VERIFYING.uses(&listed_there, &asked, &own);
        assert_eq!(home.returns_at(&its, BASE_POINT, &own, AT), PAIRED_BODY);
        assert_eq!(home.file(), held);

        let gone = |paired: &Paired| paired.browser == numbered(32);
        assert_eq!(
            browsers::end(&home.web, &mut || false, gone).unwrap().len(),
            1
        );
        assert_eq!(home.returns(&used(&made, &challenge)), PAIRED_BODY);
        assert_eq!(home.paired().len(), 32);
        assert_eq!(home.site.events(), [told(&made, phone())]);
    }

    /// A browser whose passkey checked and that could not be saved is
    /// not paired: it is refused, and the failure is told with its
    /// reason, for the log.
    #[test]
    fn a_browser_that_cannot_be_saved_is_refused_and_the_failure_told() {
        let mut home = home();
        let made = home.listed();
        let challenge = home.challenge();
        crate::key_files::owner_only_file_anew(home.web.join("browsers.json"), "damaged");
        assert_eq!(home.returns(&used(&made, &challenge)), REFUSED_BODY);
        let reason = "browsers.json is damaged: no browser was added or removed";
        let events = home.site.events();
        assert_eq!(events.len(), 1);
        assert_eq!(
            events[0].happened,
            Happened::Ended(Ending::Failed(reason.to_owned()))
        );
        assert_eq!(home.file(), "damaged");
    }

    /// A body that is not the object with exactly the six fields, each
    /// text, or whose `key` is no public key, gets the 400 and is looked
    /// at no further.
    #[test]
    fn a_body_that_is_not_the_object_gets_the_400() {
        let mut home = home();
        let made = home.listed();
        let challenge = home.challenge();
        let good = used(&made, &challenge).request(&key_text(BASE_POINT), "Phone");
        let mut bodies = vec![String::new(), "[]".to_owned(), "{}".to_owned()];
        for field in FIELDS {
            let mut without = good.clone();
            without.as_object_mut().unwrap().remove(field);
            bodies.push(without.to_string());
            let mut number = good.clone();
            number[field] = json!(7);
            bodies.push(number.to_string());
        }
        let mut more = good.clone();
        more["code"] = json!("22222222");
        bodies.push(more.to_string());
        let mut keyless = good.clone();
        keyless["key"] = json!("AAAA");
        bodies.push(keyless.to_string());
        for body in bodies {
            assert_eq!(home.posts(Post::Passkey, HERE, &body, AT), bad(), "{body}");
        }
        assert_eq!(home.paired(), []);
        assert_eq!(home.refusals(), 0, "it is counted as a malformed request");
        assert_eq!(home.site.refused().of(Reason::Request), 0);
    }
}
