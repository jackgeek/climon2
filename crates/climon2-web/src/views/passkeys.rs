//! The requests of a web view about passkeys (web view protocol, Adding
//! a passkey): `passkey_begin` gives its connection a challenge,
//! `passkey_add` keeps the passkey a device made for it, and
//! `passkey_revoke` removes one.
//!
//! A challenge is good for one `passkey_add`, on the connection that was
//! given it, for [`GOOD_FOR`] on the web monitor's own clock. Whatever
//! the `passkey_add` comes to, the challenge is spent. A passkey is kept
//! only when its device verified its user and made it for the address
//! this connection's browser was paired at ([`attested`]); every other
//! one is refused with the same `invalid`, which says no reason.
//!
//! Any paired browser removes any passkey, by its passkey ID. The file is
//! changed before the `result` is sent, and nothing remembers what the
//! file held ([`crate::passkeys`]), so a `result` without an error says
//! that the passkey is known to nobody from then on.
use super::{Member, News};
use crate::{
    asked::{Answer, Code, Refusal, Requests},
    hello::Message,
    passkeys::{
        Passkey, Refused,
        attested::{Asked, CHALLENGE_BYTES, Sent, attested},
    },
    supplied::Supplied,
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::Value;
use std::{fmt, time::Duration};

/// How long a challenge is good for (resolution #1143, item 9).
const GOOD_FOR: Duration = Duration::from_secs(120);

/// The fields that the `result` of a `passkey_begin` holds.
pub(super) const GIVEN: [&str; 3] = ["challenge", "user", "exclude"];

/// A challenge, and until when it is good.
type Challenge = ([u8; CHALLENGE_BYTES], Duration);

/// The passkey that a connection began: its challenge, kept apart from
/// the web view, which is no larger for it while none is begun.
#[derive(Default)]
pub(super) struct Begun(Option<Box<Challenge>>);

/// A challenge is never recorded.
impl fmt::Debug for Begun {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Begun")
    }
}

/// `bytes` as a field of JSON holds them.
fn text(bytes: &[u8]) -> Value {
    Value::String(URL_SAFE_NO_PAD.encode(bytes))
}

/// `refused` as the refusal of a `result`. A failure of the serving
/// machine says its reason.
fn refusal(refused: Refused) -> Refusal {
    let (code, text) = match refused {
        Refused::Full => (Code::Full, None),
        Refused::Known => (Code::Invalid, None),
        Refused::Failed(error) => (Code::Unavailable, Some(error.to_string())),
    };
    Refusal { code, text }
}

/// Removes every passkey with the passkey ID `id`, for a web view of
/// `browser` in the turn of `news`. Refused with `gone` when no passkey
/// has that ID, and with `unavailable` and the reason when the file could
/// not be changed: none is removed then.
fn revokes(id: &str, browser: &Member, news: &News<'_>) -> Answer {
    let refused = |code, text| Err(Refusal { code, text });
    let by = &browser.paired.browser;
    match news.passkeys.remove(id) {
        Ok(gone) if gone.is_empty() => refused(Code::Gone, None),
        Ok(gone) => {
            for gone in &gone {
                tracing::info!(
                    passkey = %gone.name,
                    id,
                    by = %by.name,
                    browser = by.key.browser_id(),
                    "passkey removed"
                );
            }
            Ok(())
        }
        Err(error) => refused(Code::Unavailable, Some(error.to_string())),
    }
}

impl Begun {
    /// Takes `message` when it is a request about passkeys, of a web view
    /// of `browser` in the turn of `news`, and answers it through
    /// `requests`. Gives whether it was taken, as an error, and otherwise
    /// the message back.
    pub(super) fn keeps(
        &mut self,
        message: Message,
        requests: &mut Requests,
        browser: &Member,
        news: &News<'_>,
    ) -> Result<Message, bool> {
        match message {
            Message::PasskeyBegin { id } => {
                Err(requests.gives(id, GIVEN, || Some(self.begins(news))))
            }
            Message::PasskeyAdd {
                id,
                name,
                credential,
                client_data,
                attestation,
            } => {
                let sent = Sent {
                    credential: &credential,
                    client_data: &client_data,
                    attestation: &attestation,
                };
                let adds = || Some(self.adds(&name, sent, browser, news));
                Err(requests.answers(id, adds))
            }
            Message::PasskeyRevoke { id, passkey } => {
                let revokes = || Some(revokes(&passkey, browser, news));
                Err(requests.answers(id, revokes))
            }
            other => Ok(other),
        }
    }

    /// A passkey that was begun with `challenge`, which is good until
    /// `until`.
    #[cfg(test)]
    pub(super) fn given(challenge: [u8; CHALLENGE_BYTES], until: Duration) -> Self {
        Self(Some(Box::new((challenge, until))))
    }

    /// Begins a passkey in the turn of `news`: the values of [`GIVEN`].
    /// The challenge takes the place of any this connection was given
    /// before, and when none is given that one is spent all the same.
    fn begins(&mut self, news: &News<'_>) -> Result<[Value; 3], Refusal> {
        let begun = news.passkeys.begin();
        let until = news.now.monotonic + GOOD_FOR;
        let given = begun.as_ref().ok();
        self.0 = given.map(|begun| Box::new((begun.challenge, until)));
        let begun = begun.map_err(refusal)?;
        let exclude = begun.exclude.iter().map(|credential| text(credential));
        Ok([text(&begun.challenge), text(&begun.user), exclude.collect()])
    }

    /// Adds, under `name`, the passkey that `sent` holds, for a web view
    /// of `browser` in the turn of `news`. It spends the challenge.
    fn adds(&mut self, name: &str, sent: Sent<'_>, browser: &Member, news: &News<'_>) -> Answer {
        let challenge = self.0.take();
        let challenge = challenge.filter(|given| news.now.monotonic <= given.1);
        let by = &browser.paired.browser;
        let made = challenge.and_then(|given| {
            let asked = Asked {
                challenge: &given.0,
                address: &by.address,
            };
            attested(sent, asked)
        });
        let (Some(name), Some((credential, key))) = (Supplied::name(name), made) else {
            return Err(Refusal {
                code: Code::Invalid,
                text: None,
            });
        };
        let passkey = Passkey {
            credential,
            key,
            name: name.clone(),
            address: by.address.clone(),
            added: news.now.wall.as_secs(),
        };
        news.passkeys.add(passkey).map_err(refusal)?;
        tracing::info!(
            passkey = %name,
            id = key.passkey_id(),
            by = %by.name,
            browser = by.key.browser_id(),
            address = by.address,
            "passkey added"
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    // WSIGN-10 and the passkey half of WLIM-03 of the web monitor
    // acceptance documents, at Contract: a passkey that a paired browser
    // adds in a web view. Each expectation is written from those rows,
    // from resolutions #236 (item 10), #1134 (item 14) and #1143 (item 9),
    // and from the web view protocol's Adding a passkey. Each passkey is
    // made by the browser stand-in's own device.
    use crate::views::tests::{AT, FIRST, Frame, Hall, MILLI, SECOND, quiet, said, told};
    use crate::{
        browsers::Paired,
        hello::tests::HELLO,
        key::PublicKey,
        key_files,
        log::tests::{Held, logged},
        passkeys::{FILE, Passkeys, tests::USER},
        revoke::tests::revoked_by_the_command,
        signin::tests::{HERE, paired_at},
        socket::tests::{browser, framed},
    };
    use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
    use climon2_platform::randomness;
    use climon2_test_term::{
        browser_passkey::{Created, Device},
        give_up,
    };
    use serde_json::{Value, json};
    use std::{io::Write, net::TcpStream, time::Duration};
    use tungstenite::WebSocket;

    type Browser = WebSocket<TcpStream>;

    const VERIFYING: Device = Device {
        verifies_user: true,
    };
    const ELSEWHERE: &str = "http://localhost:9000";

    fn done(id: u64) -> Value {
        json!({ "type": "result", "id": id, "error": null })
    }

    fn refused(id: u64, code: &str) -> Value {
        json!({ "type": "result", "id": id, "error": { "code": code, "text": null } })
    }

    fn begin(id: u64) -> Value {
        json!({ "type": "passkey_begin", "id": id })
    }

    /// A hall with a web view of each of `paired` that has said `hello`
    /// and read what follows it.
    fn hall_of<const N: usize>(paired: [Paired; N]) -> (Hall, [Browser; N]) {
        let mut hall = Hall::new();
        let views = paired.map(|paired| {
            let index = hall.views.len();
            let mut view = browser(hall.signs_in_as(paired, AT));
            asks(
                &mut hall,
                index,
                &mut view,
                &serde_json::from_str(HELLO).unwrap(),
                AT,
            );
            assert_eq!(FIRST.map(|_| said(&mut view)), FIRST);
            view
        });
        (hall, views)
    }

    /// A hall with one web view, of the phone that was paired here.
    fn one() -> (Hall, Browser) {
        let (hall, [view]) = hall_of([paired_at(HERE, "Phone")]);
        (hall, view)
    }

    /// The web view at `index` sends `message`, and a turn at `now` reads
    /// it.
    fn asks(hall: &mut Hall, index: usize, view: &mut Browser, message: &Value, now: Duration) {
        let sent = framed(vec![Frame::text(message.to_string())]);
        view.get_mut().write_all(&sent).unwrap();
        give_up::wait_for("the message to arrive", || {
            hall.arrived(index).then_some(())
        });
        let ready: Vec<bool> = (0..hall.views.len()).map(|at| at == index).collect();
        hall.turn(&ready, now);
    }

    /// The `result` of `request`, which the web view at `index` sent at
    /// `now`, after any `ping` that was due then.
    fn answer_at(
        hall: &mut Hall,
        index: usize,
        view: &mut Browser,
        request: &Value,
        now: Duration,
    ) -> Value {
        asks(hall, index, view, request, now);
        let first = told(view);
        if first["type"] != "ping" {
            return first;
        }
        hall.turn(&vec![false; hall.views.len()], now);
        told(view)
    }

    /// The `result` of `request`, which the one web view sent at [`AT`].
    fn answer(hall: &mut Hall, view: &mut Browser, request: &Value) -> Value {
        answer_at(hall, 0, view, request, AT)
    }

    /// The challenge of the `result` of a `passkey_begin`.
    fn challenge(result: &Value) -> Vec<u8> {
        let challenge = result["challenge"].as_str().expect("a challenge");
        URL_SAFE_NO_PAD.decode(challenge).unwrap()
    }

    /// The one web view begins a passkey with the request `id`, and its
    /// device makes one for the challenge, at the address `origin`.
    fn made_at(hall: &mut Hall, view: &mut Browser, id: u64, origin: &str) -> Created {
        let begun = answer(hall, view, &begin(id));
        assert_eq!(begun["error"], Value::Null, "{begun}");
        VERIFYING.create(&challenge(&begun), origin)
    }

    /// The passkeys the home's file holds: none without a file.
    fn kept(hall: &Hall) -> Vec<Value> {
        let Ok(text) = std::fs::read(hall.home.path().join(FILE)) else {
            return Vec::new();
        };
        let file: Value = serde_json::from_slice(&text).unwrap();
        file["passkeys"].as_array().unwrap().clone()
    }

    /// The passkey `made`, as the file holds it once it was added at
    /// `address` under `name`.
    fn entry(made: &Created, name: &str, address: &str) -> Value {
        json!({
            "credential": URL_SAFE_NO_PAD.encode(&made.credential),
            "key": URL_SAFE_NO_PAD.encode(&made.public),
            "name": name,
            "address": address,
            "added": 1_797_498_720,
        })
    }

    /// WSIGN-10 (P3, P10, W9): a paired browser begins a passkey and is
    /// given a challenge of 32 bytes, the bytes a device knows the user by
    /// and no credential ID yet. The passkey its device makes for that,
    /// having verified its user, is added: the file holds its public part
    /// alone, owner-only, and the next one that is begun is told of it.
    /// No other web view is told anything.
    #[test]
    fn wsign_10_a_passkey_whose_device_verified_its_user_is_added() {
        let (mut hall, [mut phone, mut laptop]) =
            hall_of([paired_at(HERE, "Phone"), paired_at(HERE, "Laptop")]);
        let begun = answer_at(&mut hall, 0, &mut phone, &begin(1), AT);
        let counted: Vec<u8> = (1..=32).collect();
        let expected = json!({ "type": "result", "id": 1, "error": null,
            "challenge": URL_SAFE_NO_PAD.encode(&counted), "user": USER, "exclude": [] });
        assert_eq!(begun, expected);
        assert_eq!(kept(&hall), Vec::<Value>::new());

        let made = VERIFYING.create(&counted, HERE);
        let added = answer_at(&mut hall, 0, &mut phone, &made.request(2, " My key\n"), AT);
        assert_eq!(added, done(2));
        assert_eq!(kept(&hall), [entry(&made, "My key", HERE)]);
        key_files::assert_owner_only_file(&hall.home.path().join(FILE));

        let begun = answer_at(&mut hall, 1, &mut laptop, &begin(1), AT);
        assert_eq!(
            begun["exclude"],
            json!([URL_SAFE_NO_PAD.encode(&made.credential)])
        );
        assert_eq!(begun["user"], USER);
        assert!(quiet(phone.get_ref()));
        assert!(quiet(laptop.get_ref()));
    }

    /// WSIGN-10 (P10, W9): a passkey whose device did not verify its user
    /// is refused, with no reason, and nothing is kept.
    #[test]
    fn wsign_10_a_passkey_whose_device_did_not_verify_its_user_is_not_added() {
        let (mut hall, mut view) = one();
        let begun = answer(&mut hall, &mut view, &begin(1));
        let device = Device {
            verifies_user: false,
        };
        let made = device.create(&challenge(&begun), HERE);
        let added = answer(&mut hall, &mut view, &made.request(2, "Phone"));
        assert_eq!(added, refused(2, "invalid"));
        assert_eq!(kept(&hall), Vec::<Value>::new());
        assert_eq!(hall.views.len(), 1, "it is no protocol violation");
    }

    /// W9: a challenge is good for one `passkey_add`, whatever that comes
    /// to, and there is none before a passkey was begun.
    #[test]
    fn a_challenge_is_good_for_one_passkey_add() {
        let (mut hall, mut view) = one();
        let counted: Vec<u8> = (1..=32).collect();
        let unasked = VERIFYING.create(&counted, HERE);
        let added = answer(&mut hall, &mut view, &unasked.request(1, "Phone"));
        assert_eq!(added, refused(1, "invalid"), "none was begun");

        let made = made_at(&mut hall, &mut view, 2, HERE);
        let nameless = answer(&mut hall, &mut view, &made.request(3, " "));
        assert_eq!(nameless, refused(3, "invalid"));
        let again = answer(&mut hall, &mut view, &made.request(4, "Phone"));
        assert_eq!(again, refused(4, "invalid"), "the refusal spent it");
        assert_eq!(kept(&hall), Vec::<Value>::new());

        let made = made_at(&mut hall, &mut view, 5, HERE);
        assert_eq!(
            answer(&mut hall, &mut view, &made.request(6, "Phone")),
            done(6)
        );
        let other = VERIFYING.create(&counted, HERE);
        let again = answer(&mut hall, &mut view, &other.request(7, "Phone"));
        assert_eq!(again, refused(7, "invalid"), "the passkey spent it");
        assert_eq!(kept(&hall), [entry(&made, "Phone", HERE)]);
    }

    /// W9: a challenge is good for 2 minutes on the web monitor's own
    /// clock: to the millisecond, and not one more.
    #[test]
    fn a_challenge_is_good_for_2_minutes() {
        let began = AT + SECOND;
        for (after, expected, kept_then) in [
            (120 * SECOND, done(2), 1),
            (120 * SECOND + MILLI, refused(2, "invalid"), 0),
        ] {
            let (mut hall, mut view) = one();
            let begun = answer_at(&mut hall, 0, &mut view, &begin(1), began);
            let made = VERIFYING.create(&challenge(&begun), HERE);
            let request = made.request(2, "Phone");
            let added = answer_at(&mut hall, 0, &mut view, &request, began + after);
            assert_eq!(added, expected, "{after:?}");
            assert_eq!(kept(&hall).len(), kept_then);
        }
    }

    /// W9: a challenge belongs to the connection that was given it. One
    /// that another connection was given adds nothing, a new one takes
    /// the place of the one before, and one that could not be given
    /// spends the one before.
    #[test]
    fn a_challenge_belongs_to_its_connection_and_the_newest_counts() {
        let (mut hall, [mut phone, mut laptop]) =
            hall_of([paired_at(HERE, "Phone"), paired_at(HERE, "Laptop")]);
        hall.passkeys = Passkeys::of(hall.home.path(), randomness::fill);
        let to_phone = answer_at(&mut hall, 0, &mut phone, &begin(1), AT);
        let made = VERIFYING.create(&challenge(&to_phone), HERE);
        let added = answer_at(&mut hall, 1, &mut laptop, &made.request(1, "Key"), AT);
        assert_eq!(added, refused(1, "invalid"), "none was begun there");
        let to_laptop = answer_at(&mut hall, 1, &mut laptop, &begin(2), AT);
        assert_ne!(challenge(&to_laptop), challenge(&to_phone));
        let added = answer_at(&mut hall, 1, &mut laptop, &made.request(3, "Key"), AT);
        assert_eq!(added, refused(3, "invalid"), "another connection's");

        // The phone begins again: the first challenge is no good now.
        let second = answer_at(&mut hall, 0, &mut phone, &begin(2), AT);
        let added = answer_at(&mut hall, 0, &mut phone, &made.request(3, "Key"), AT);
        assert_eq!(added, refused(3, "invalid"), "an earlier challenge");
        // Nor is the second after one that could not be given.
        let second = VERIFYING.create(&challenge(&second), HERE);
        let third = answer_at(&mut hall, 0, &mut phone, &begin(4), AT);
        let third = VERIFYING.create(&challenge(&third), HERE);
        let file = hall.home.path().join(FILE);
        let whole = std::fs::read(&file).unwrap();
        std::fs::write(&file, "{").unwrap();
        let failed = answer_at(&mut hall, 0, &mut phone, &begin(5), AT);
        assert_eq!(failed["error"]["code"], "unavailable");
        std::fs::write(&file, whole).unwrap();
        let added = answer_at(&mut hall, 0, &mut phone, &third.request(6, "Key"), AT);
        assert_eq!(added, refused(6, "invalid"));
        assert_eq!(kept(&hall), Vec::<Value>::new());
        // The one before the last is no good either.
        let fourth = answer_at(&mut hall, 0, &mut phone, &begin(7), AT);
        let added = answer_at(&mut hall, 0, &mut phone, &second.request(8, "Key"), AT);
        assert_eq!(added, refused(8, "invalid"));
        assert_ne!(challenge(&fourth), challenge(&to_phone));
    }

    /// P10: a passkey is added for the address its paired browser was
    /// paired at and no other: one made at another address is refused,
    /// and one that is kept says its address.
    #[test]
    fn a_passkey_is_added_for_the_address_its_browser_was_paired_at() {
        let (mut hall, mut view) = one();
        let made = made_at(&mut hall, &mut view, 1, ELSEWHERE);
        let added = answer(&mut hall, &mut view, &made.request(2, "Key"));
        assert_eq!(added, refused(2, "invalid"));

        let (mut hall, [mut view]) = hall_of([paired_at(ELSEWHERE, "Phone")]);
        let made = made_at(&mut hall, &mut view, 1, HERE);
        let added = answer(&mut hall, &mut view, &made.request(2, "Key"));
        assert_eq!(added, refused(2, "invalid"));
        assert_eq!(kept(&hall), Vec::<Value>::new());
        let made = made_at(&mut hall, &mut view, 3, ELSEWHERE);
        assert_eq!(
            answer(&mut hall, &mut view, &made.request(4, "Key")),
            done(4)
        );
        assert_eq!(kept(&hall), [entry(&made, "Key", ELSEWHERE)]);
    }

    /// P10: a browser that was paired at a public address adds a passkey
    /// made for that address, as it is listed, with its port when it has
    /// one. One made for `localhost`, or for that host name with another
    /// scheme or port, is refused.
    #[test]
    fn a_passkey_is_added_at_a_public_address_for_that_address_alone() {
        for public in [
            "https://buildbox.example.net",
            "https://buildbox.example.net:8443",
        ] {
            let (mut hall, [mut view]) = hall_of([paired_at(public, "Away")]);
            let mut id = 0;
            for elsewhere in [
                HERE,
                "http://buildbox.example.net",
                "https://buildbox.example.net:9443",
                "https://example.net",
            ] {
                let made = made_at(&mut hall, &mut view, id, elsewhere);
                let added = answer(&mut hall, &mut view, &made.request(id + 1, "Key"));
                assert_eq!(added, refused(id + 1, "invalid"), "{elsewhere} at {public}");
                id += 2;
            }
            assert_eq!(kept(&hall), Vec::<Value>::new());
            let made = made_at(&mut hall, &mut view, id, public);
            let added = answer(&mut hall, &mut view, &made.request(id + 1, "Key"));
            assert_eq!(added, done(id + 1), "{public}");
            assert_eq!(kept(&hall), [entry(&made, "Key", public)]);
        }
    }

    /// WLIM-03 (M14): 32 passkeys are added. A 33rd is refused when it is
    /// begun, with `full` and no reason, and so is one that was begun
    /// before the 32nd was added. Nothing is removed to make room.
    #[test]
    fn wlim_03_a_33rd_passkey_is_refused_with_full_and_the_32_are_kept() {
        let (mut hall, [mut phone, mut laptop]) =
            hall_of([paired_at(HERE, "Phone"), paired_at(HERE, "Laptop")]);
        let mut all = Vec::new();
        for count in 0..31 {
            let begun = answer_at(&mut hall, 0, &mut phone, &begin(2 * count), AT);
            assert_eq!(begun["exclude"].as_array().unwrap().len() as u64, count);
            let made = VERIFYING.create(&challenge(&begun), HERE);
            let request = made.request(2 * count + 1, "Key");
            assert_eq!(
                answer_at(&mut hall, 0, &mut phone, &request, AT),
                done(2 * count + 1)
            );
            all.push(entry(&made, "Key", HERE));
        }
        // Two begin the 32nd, and the first of them adds it.
        let to_laptop = answer_at(&mut hall, 1, &mut laptop, &begin(1), AT);
        let late = VERIFYING.create(&challenge(&to_laptop), HERE);
        let to_phone = answer_at(&mut hall, 0, &mut phone, &begin(100), AT);
        let made = VERIFYING.create(&challenge(&to_phone), HERE);
        let added = answer_at(&mut hall, 0, &mut phone, &made.request(101, "Key"), AT);
        assert_eq!(added, done(101));
        all.push(entry(&made, "Key", HERE));
        assert_eq!(kept(&hall), all);

        let begun = answer_at(&mut hall, 0, &mut phone, &begin(102), AT);
        assert_eq!(begun, refused(102, "full"));
        let added = answer_at(&mut hall, 1, &mut laptop, &late.request(2, "Key"), AT);
        assert_eq!(added, refused(2, "full"));
        assert_eq!(kept(&hall), all);
    }

    /// A passkey whose credential ID is kept already is refused, and what
    /// the serving machine cannot read or write is refused with its
    /// reason.
    #[test]
    fn a_passkey_that_is_kept_already_or_cannot_be_kept_is_refused() {
        let (mut hall, mut view) = one();
        let made = made_at(&mut hall, &mut view, 1, HERE);
        assert_eq!(
            answer(&mut hall, &mut view, &made.request(2, "Key")),
            done(2)
        );
        let begun = answer(&mut hall, &mut view, &begin(3));
        let again = Created {
            client_data: VERIFYING.create(&challenge(&begun), HERE).client_data,
            ..made.clone()
        };
        let added = answer(&mut hall, &mut view, &again.request(4, "Again"));
        assert_eq!(added, refused(4, "invalid"));
        assert_eq!(kept(&hall), [entry(&made, "Key", HERE)]);

        let other = made_at(&mut hall, &mut view, 5, HERE);
        let file = hall.home.path().join(FILE);
        std::fs::write(&file, "{").unwrap();
        let reason = "passkeys.json is damaged: no passkey was added or removed";
        let error = json!({ "code": "unavailable", "text": reason });
        let added = answer(&mut hall, &mut view, &other.request(6, "Other"));
        assert_eq!(added, json!({ "type": "result", "id": 6, "error": error }));
        let begun = answer(&mut hall, &mut view, &begin(7));
        assert_eq!(begun, json!({ "type": "result", "id": 7, "error": error }));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{");
    }

    fn revoke(id: u64, passkey: &str) -> Value {
        json!({ "type": "passkey_revoke", "id": id, "passkey": passkey })
    }

    /// The passkey ID of the passkey `made`.
    fn id_of(made: &Created) -> String {
        let key = PublicKey::read(&URL_SAFE_NO_PAD.encode(&made.public)).unwrap();
        key.passkey_id()
    }

    /// The one web view adds two passkeys, with the requests 1 to 4.
    fn two_added(hall: &mut Hall, view: &mut Browser) -> [Created; 2] {
        [(1, "One"), (3, "Two")].map(|(id, name)| {
            let made = made_at(hall, view, id, HERE);
            let added = answer(hall, view, &made.request(id + 1, name));
            assert_eq!(added, done(id + 1));
            made
        })
    }

    /// C2, W9: any paired browser removes a passkey by its passkey ID.
    /// That passkey alone goes from the file before the `result`, the
    /// next passkey that is begun is not told of it, and no web view is
    /// closed or told anything. An ID that no passkey has, any other text
    /// among it, is refused with `gone` and removes nothing.
    #[test]
    fn a_passkey_is_removed_by_its_id_and_no_other_with_it() {
        let (mut hall, [mut phone, mut laptop]) =
            hall_of([paired_at(HERE, "Phone"), paired_at(HERE, "Laptop")]);
        let [one, two] = two_added(&mut hall, &mut phone);
        let both = [entry(&one, "One", HERE), entry(&two, "Two", HERE)];
        for (id, text) in [(1, "One"), (2, ""), (3, "00000000")] {
            let unknown = answer_at(&mut hall, 1, &mut laptop, &revoke(id, text), AT);
            assert_eq!(unknown, refused(id, "gone"), "{text}");
        }
        assert_eq!(kept(&hall), both);

        let removed = answer_at(&mut hall, 1, &mut laptop, &revoke(4, &id_of(&one)), AT);
        assert_eq!(removed, done(4));
        assert_eq!(kept(&hall), both[1..]);
        key_files::assert_owner_only_file(&hall.home.path().join(FILE));
        let begun = answer_at(&mut hall, 0, &mut phone, &begin(5), AT);
        assert_eq!(
            begun["exclude"],
            json!([URL_SAFE_NO_PAD.encode(&two.credential)])
        );
        assert_eq!(begun["user"], USER);
        let again = answer_at(&mut hall, 1, &mut laptop, &revoke(5, &id_of(&one)), AT);
        assert_eq!(again, refused(5, "gone"));
        assert!(quiet(phone.get_ref()) && quiet(laptop.get_ref()));
        assert_eq!(hall.views.len(), 2, "nobody is closed");
    }

    /// A passkey that the file cannot give up is not removed: the request
    /// is refused with the reason, and the file stays as it is.
    #[test]
    fn a_passkey_that_cannot_be_removed_is_refused_with_the_reason() {
        let (mut hall, mut view) = one();
        let [made, _] = two_added(&mut hall, &mut view);
        let file = hall.home.path().join(FILE);
        std::fs::write(&file, "{").unwrap();
        let reason = "passkeys.json is damaged: no passkey was added or removed";
        let error = json!({ "code": "unavailable", "text": reason });
        let removed = answer(&mut hall, &mut view, &revoke(5, &id_of(&made)));
        assert_eq!(
            removed,
            json!({ "type": "result", "id": 5, "error": error })
        );
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{");
    }

    /// C5: a passkey that `c2 web revoke` removed is none to a web monitor
    /// that runs from the moment the file is replaced: the next passkey
    /// that is begun is not told of it, and a web view that asks to
    /// remove it finds it gone. Nothing waits for the web monitor to be
    /// told.
    ///
    /// Nothing signs in with a passkey yet
    /// ([#1362](https://github.com/jackgeek/climon2/issues/1362)): its
    /// refusal of a removed passkey is to be added here.
    #[test]
    fn a_passkey_the_command_removed_is_gone_at_once() {
        let (mut hall, mut view) = one();
        let [one, two] = two_added(&mut hall, &mut view);
        revoked_by_the_command(hall.home.path(), &id_of(&one));
        assert_eq!(kept(&hall), [entry(&two, "Two", HERE)]);
        let begun = answer(&mut hall, &mut view, &begin(5));
        assert_eq!(
            begun["exclude"],
            json!([URL_SAFE_NO_PAD.encode(&two.credential)])
        );
        let removed = answer(&mut hall, &mut view, &revoke(6, &id_of(&one)));
        assert_eq!(removed, refused(6, "gone"));
        assert_eq!(hall.views.len(), 1, "it stays connected");
    }

    /// D: a removed passkey is one record, with its name, its ID, and the
    /// name and the browser ID of the browser that removed it. A request
    /// that removed none is no record.
    #[test]
    fn a_removed_passkey_is_one_record() {
        let (mut hall, mut view) = one();
        let [made, _] = two_added(&mut hall, &mut view);
        let held = Held::with_room(usize::MAX);
        logged(&held, |_| {
            let unknown = answer(&mut hall, &mut view, &revoke(5, "00000000"));
            assert_eq!(unknown, refused(5, "gone"));
            let removed = answer(&mut hall, &mut view, &revoke(6, &id_of(&made)));
            assert_eq!(removed, done(6));
        });
        let log = held.text();
        let records: Vec<&str> = log.lines().collect();
        assert_eq!(records.len(), 1, "{log}");
        let by = paired_at(HERE, "Phone").browser.key.browser_id();
        let record = format!(
            "passkey removed passkey=\"One\" id=\"{}\" by=\"Phone\" browser=\"{by}\"",
            id_of(&made)
        );
        assert!(
            records[0].contains(" INFO ") && records[0].ends_with(&record),
            "{log}"
        );
    }

    /// D: an added passkey is one record, with its name, its ID, and the
    /// name, the browser ID and the address of the browser that added it.
    /// A passkey that is begun or refused is none, and no record holds a
    /// challenge, a credential ID or a key.
    #[test]
    fn an_added_passkey_is_one_record_that_holds_nothing_of_it() {
        let (mut hall, mut view) = one();
        let held = Held::with_room(usize::MAX);
        let (made, challenges) = logged(&held, |_| {
            let begun = answer(&mut hall, &mut view, &begin(1));
            let first = challenge(&begun);
            let unverified = Device {
                verifies_user: false,
            };
            let refused = unverified.create(&first, HERE);
            answer(&mut hall, &mut view, &refused.request(2, "Phone"));
            let begun = answer(&mut hall, &mut view, &begin(3));
            let second = challenge(&begun);
            let made = VERIFYING.create(&second, HERE);
            assert_eq!(
                answer(&mut hall, &mut view, &made.request(4, "My \"key\"")),
                done(4)
            );
            (made, [first, second])
        });
        let log = held.text();
        let records: Vec<&str> = log.lines().collect();
        assert_eq!(records.len(), 1, "{log}");
        let key = PublicKey::read(&URL_SAFE_NO_PAD.encode(&made.public)).unwrap();
        let by = paired_at(HERE, "Phone").browser.key.browser_id();
        let record = format!(
            "passkey added passkey=\"My \\\"key\\\"\" id=\"{}\" by=\"Phone\" browser=\"{by}\" \
             address=\"{HERE}\"",
            key.passkey_id()
        );
        assert!(
            records[0].contains(" INFO ") && records[0].ends_with(&record),
            "{log}"
        );
        let hex =
            |bytes: &[u8]| -> String { bytes.iter().map(|byte| format!("{byte:02x}")).collect() };
        for secret in [
            &challenges[0],
            &challenges[1],
            &made.credential,
            &made.public,
        ] {
            assert!(!log.contains(&URL_SAFE_NO_PAD.encode(secret)), "{log}");
            assert!(!log.contains(&hex(secret)), "{log}");
        }
        assert_eq!(format!("{:?}", super::Begun::given([7; 32], AT)), "Begun");
    }
}
