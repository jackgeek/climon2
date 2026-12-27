//! Signing in (ADR 0018; web view protocol, Signing in): on every socket
//! the web monitor sends a challenge that is new for that connection, and
//! a paired browser answers with its public key and its signature over
//! the agreed bytes, which name the challenge, the key and the address the
//! request came to. A signature is therefore worth nothing on another
//! connection or at another address.
//!
//! Every answer that does not sign a browser in is refused the same way,
//! and none says what was wrong with it: a key this web monitor does not
//! know, one that was paired at another address, a signature that does
//! not check, and a message that is no `sign_in` at all. Each is judged by
//! the same steps: one look through the paired browsers and one signature
//! check, over bytes of one length. Where no key or no signature could be
//! read, a fixed one stands in for it, and the answer is refused whatever
//! the check then says.
use crate::{
    browsers::Paired,
    json,
    key::{PublicKey, SIGNATURE_BYTES},
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::Value;
use std::fmt;

/// The bytes of a challenge's nonce.
pub(crate) const NONCE_BYTES: usize = 32;

/// What begins the signed bytes, so that a signature made to sign in can
/// be taken for nothing else.
const LABEL: &[u8] = b"climon2 web sign-in\0";

/// A signature that stands in where none could be read: `r` and `s` are
/// both 1. The answer it stands in for is refused whatever the check says.
const NO_SIGNATURE: [u8; SIGNATURE_BYTES] = {
    let mut bytes = [u8::MIN; SIGNATURE_BYTES];
    bytes[SIGNATURE_BYTES / 2 - 1] = 1;
    bytes[SIGNATURE_BYTES - 1] = 1;
    bytes
};

/// What checks a signature: the key, the signed bytes and the signature.
type Check<'a> = &'a mut dyn FnMut(&PublicKey, &[u8], &[u8; SIGNATURE_BYTES]) -> bool;

/// The challenge of one connection.
pub(crate) struct Challenge {
    nonce: [u8; NONCE_BYTES],
    /// The address the connection's request came to, as the browser names
    /// it.
    address: String,
}

/// A challenge is never recorded: only its address is shown.
impl fmt::Debug for Challenge {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "Challenge({})", self.address)
    }
}

/// What a browser answered a challenge with.
struct Claim {
    key: PublicKey,
    signature: [u8; SIGNATURE_BYTES],
    /// Whether the answer was a `sign_in` whose key and signature could
    /// both be read. When it was not, fixed ones stand in for them.
    whole: bool,
}

/// The signature `text` holds as base64url without padding: exactly 64
/// bytes.
fn signature(text: &str) -> Option<[u8; SIGNATURE_BYTES]> {
    URL_SAFE_NO_PAD.decode(text).ok()?.try_into().ok()
}

impl Claim {
    /// What the message `answer` claims. A `sign_in` is one JSON object
    /// with exactly `type`, `key` and `signature`, each text and each
    /// named once.
    fn read(answer: &str) -> Self {
        let message = json::object(answer.as_bytes()).unwrap_or(Value::Null);
        let members = json::exactly(&message, ["type", "key", "signature"]);
        let [kind, key, signed] = members.unwrap_or([""; 3]);
        let (key, signature) = (PublicKey::read(key), signature(signed));
        Self {
            whole: (kind == "sign_in") & key.is_some() & signature.is_some(),
            key: key.unwrap_or_else(PublicKey::nobody),
            signature: signature.unwrap_or(NO_SIGNATURE),
        }
    }
}

impl Challenge {
    /// The challenge with `nonce` of a connection whose request came to
    /// `address`.
    pub(crate) fn new(nonce: [u8; NONCE_BYTES], address: &str) -> Self {
        Self {
            nonce,
            address: address.to_owned(),
        }
    }

    /// The `challenge` message that asks the browser to sign.
    pub(crate) fn message(&self) -> String {
        let nonce = URL_SAFE_NO_PAD.encode(self.nonce);
        format!("{{\"type\":\"challenge\",\"nonce\":\"{nonce}\"}}")
    }

    /// The bytes a browser with `key` signs to answer this challenge: the
    /// label, the nonce, the key and the address.
    fn signed(&self, key: &PublicKey) -> Vec<u8> {
        let address = self.address.as_bytes();
        [LABEL, &self.nonce, key.bytes(), address].concat()
    }

    /// The paired browser that the message `answer` signs in, of those in
    /// `paired`: the one with the answer's key that was paired at this
    /// challenge's address, when the answer's signature is that key's over
    /// this challenge. None for every other answer.
    pub(crate) fn admits(&self, answer: &str, paired: &[Paired]) -> Option<Paired> {
        self.judged(answer, paired, &mut |key, bytes, signature| {
            key.signed(bytes, signature)
        })
    }

    /// As [`Self::admits`], with `check` checking the signature. Whatever
    /// `answer` is, every paired browser is looked at and `check` is asked
    /// once.
    fn judged(&self, answer: &str, paired: &[Paired], check: Check<'_>) -> Option<Paired> {
        let claim = Claim::read(answer);
        let here =
            |one: &Paired| (one.browser.key == claim.key) & (one.browser.address == self.address);
        // Every paired browser is looked at, wherever the one is found.
        let latest = |found, one| if here(one) { Some(one) } else { found };
        let known = paired.iter().fold(None, latest);
        let proved = check(&claim.key, &self.signed(&claim.key), &claim.signature);
        known.filter(|_| claim.whole & proved).cloned()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{
        key::tests::{BASE_POINT, DOUBLED, RFC_6979, key, text as key_text},
        pairing::tests::browser,
    };
    use p256::ecdsa::{Signature, SigningKey, signature::Signer as _};

    pub(crate) const HERE: &str = "http://localhost:7280";
    const ELSEWHERE: &str = "http://localhost:9000";
    pub(crate) const NONCE: [u8; NONCE_BYTES] = [7; NONCE_BYTES];

    /// The private key of RFC 6979's worked example, whose public key is
    /// [`RFC_6979`].
    const PRIVATE: &str = "c9afa9d845ba75166b5c215767b1d6934e50c3db36e89b127b8a622b120f6721";

    fn hex(text: &str) -> Vec<u8> {
        crate::key::tests::bytes(text)
    }

    /// The signature of the example's key over `bytes`, as a browser sends
    /// it.
    fn signature_over(bytes: &[u8]) -> String {
        let key = SigningKey::from_slice(&hex(PRIVATE)).unwrap();
        let signature: Signature = key.sign(bytes);
        URL_SAFE_NO_PAD.encode(signature.to_bytes())
    }

    /// The bytes the protocol says a browser signs, put together here from
    /// its sign-in page: the label and a zero byte, the nonce, the public
    /// key and the address.
    fn agreed(nonce: &[u8], key_hex: &str, address: &str) -> Vec<u8> {
        let mut bytes = b"climon2 web sign-in".to_vec();
        bytes.push(0);
        bytes.extend_from_slice(nonce);
        bytes.extend_from_slice(&hex(key_hex));
        bytes.extend_from_slice(address.as_bytes());
        bytes
    }

    fn sign_in(key: &str, signature: &str) -> String {
        serde_json::json!({ "type": "sign_in", "key": key, "signature": signature }).to_string()
    }

    /// A `sign_in` of the example's key with its signature over the agreed
    /// bytes for `nonce` and `address`.
    pub(crate) fn answer(nonce: &[u8], address: &str) -> String {
        let signature = signature_over(&agreed(nonce, RFC_6979, address));
        sign_in(&key_text(RFC_6979), &signature)
    }

    /// The example's key, paired at `address` under `name`.
    pub(crate) fn paired_at(address: &str, name: &str) -> Paired {
        let mut browser = browser(RFC_6979, name);
        browser.address = address.to_owned();
        Paired::at(browser, 1_797_498_720)
    }

    fn others() -> Vec<Paired> {
        [(BASE_POINT, "Phone"), (DOUBLED, "Laptop")]
            .map(|(key, name)| Paired::at(browser(key, name), 5))
            .to_vec()
    }

    fn here() -> Challenge {
        Challenge::new(NONCE, HERE)
    }

    /// The challenge message carries the nonce as base64url text and
    /// nothing else, and a challenge shows only its address.
    #[test]
    fn the_challenge_message_carries_the_nonce() {
        let mut nonce = [0; NONCE_BYTES];
        nonce[0] = 0xfb;
        nonce[31] = 0xff;
        let challenge = Challenge::new(nonce, HERE);
        assert_eq!(
            challenge.message(),
            "{\"type\":\"challenge\",\"nonce\":\"-wAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAP8\"}"
        );
        assert_eq!(format!("{challenge:?}"), format!("Challenge({HERE})"));
    }

    /// WSIGN-01: the paired browser's signature over the agreed bytes
    /// signs it in, as the browser that was paired at this address, among
    /// others and whatever the order.
    #[test]
    fn the_paired_browsers_signature_over_the_agreed_bytes_signs_it_in() {
        let own = paired_at(HERE, "Mine");
        let other = paired_at(ELSEWHERE, "Mine, forwarded");
        let answer = answer(&NONCE, HERE);
        assert_eq!(
            here().admits(&answer, std::slice::from_ref(&own)),
            Some(own.clone())
        );
        let mut all = others();
        all.extend([other.clone(), own.clone()]);
        assert_eq!(here().admits(&answer, &all), Some(own.clone()));
        all.reverse();
        assert_eq!(here().admits(&answer, &all), Some(own));
        let there = Challenge::new(NONCE, ELSEWHERE);
        let answer = self::answer(&NONCE, ELSEWHERE);
        assert_eq!(there.admits(&answer, &all), Some(other));
    }

    /// Every answer that must not sign a browser in, with what is wrong
    /// with it, for a challenge of [`NONCE`] at [`HERE`].
    fn refused() -> Vec<(&'static str, String, Vec<Paired>)> {
        let own = || vec![paired_at(HERE, "Mine")];
        let good = signature_over(&agreed(&NONCE, RFC_6979, HERE));
        let key = key_text(RFC_6979);
        let mut flipped = URL_SAFE_NO_PAD.decode(&good).unwrap();
        flipped[40] ^= 4;
        let unlabelled = &agreed(&NONCE, RFC_6979, HERE)[b"climon2 web sign-in\0".len()..];
        let whole = sign_in(&key, &good);
        vec![
            (
                "another connection's",
                answer(&[8; NONCE_BYTES], HERE),
                own(),
            ),
            ("another address's", answer(&NONCE, ELSEWHERE), own()),
            ("an unknown key", whole.clone(), others()),
            ("nobody is paired", whole.clone(), Vec::new()),
            (
                "paired at another address",
                whole.clone(),
                vec![paired_at(ELSEWHERE, "Mine")],
            ),
            (
                "paired at another address, and signed for it",
                answer(&NONCE, ELSEWHERE),
                vec![paired_at(ELSEWHERE, "Mine")],
            ),
            (
                "a damaged signature",
                sign_in(&key, &URL_SAFE_NO_PAD.encode(&flipped)),
                own(),
            ),
            (
                "a short signature",
                sign_in(&key, &good[..good.len() - 2]),
                own(),
            ),
            (
                "a padded signature",
                sign_in(&key, &format!("{good}=")),
                own(),
            ),
            ("no signature", sign_in(&key, ""), own()),
            (
                "another key's signature",
                sign_in(&key_text(BASE_POINT), &good),
                [own(), others()].concat(),
            ),
            (
                "signed without the label",
                sign_in(&key, &signature_over(unlabelled)),
                own(),
            ),
            ("no key", sign_in("", &good), own()),
            ("a key off the curve", sign_in(&key[..80], &good), own()),
            ("another type", whole.replace("sign_in", "hello"), own()),
            (
                "one member more",
                whole.replace('{', "{\"build\":\"1\","),
                own(),
            ),
            (
                "a member twice",
                whole.replacen('{', &format!("{{\"key\":\"{key}\","), 1),
                own(),
            ),
            (
                "no type",
                serde_json::json!({ "key": key, "signature": good }).to_string(),
                own(),
            ),
            (
                "a key that is no text",
                serde_json::json!({ "type": "sign_in", "key": 7, "signature": good }).to_string(),
                own(),
            ),
            ("a list", format!("[{whole}]"), own()),
            ("no JSON", "sign_in".to_owned(), own()),
            ("nothing", String::new(), own()),
        ]
    }

    /// WSIGN-01, P12: a signature made for another connection or another
    /// address, an unknown key, a damaged signature, the key of a browser
    /// paired at another address and a message that is no `sign_in` sign
    /// nobody in.
    #[test]
    fn every_other_answer_signs_nobody_in() {
        let good = answer(&NONCE, HERE);
        assert!(here().admits(&good, &[paired_at(HERE, "Mine")]).is_some());
        for (what, answer, paired) in refused() {
            assert_eq!(here().admits(&answer, &paired), None, "{what}");
        }
    }

    /// Whatever is wrong with an answer, it is judged by the same steps:
    /// the signature check is asked exactly once, over bytes of one
    /// length, and the good answer is judged the same way. An answer whose
    /// key or signature could not be read is refused even when the check
    /// passes what stood in for it.
    #[test]
    fn every_answer_is_judged_by_the_same_steps() {
        let length = agreed(&NONCE, RFC_6979, HERE).len();
        let good = (
            "the good one",
            answer(&NONCE, HERE),
            vec![paired_at(HERE, "Mine")],
        );
        for (what, answer, paired) in refused().into_iter().chain([good]) {
            let mut checks = Vec::new();
            let mut check = |_: &PublicKey, bytes: &[u8], _: &[u8; SIGNATURE_BYTES]| {
                checks.push(bytes.len());
                false
            };
            assert_eq!(here().judged(&answer, &paired, &mut check), None, "{what}");
            assert_eq!(checks, [length], "{what}");
        }
        // Even a check that passes everything admits only a whole answer
        // of a browser paired here.
        let mut any = |_: &PublicKey, _: &[u8], _: &[u8; SIGNATURE_BYTES]| true;
        let stand_in = Paired::at(browser(BASE_POINT, "The key that stands in"), 5);
        assert_eq!(PublicKey::nobody(), key(BASE_POINT));
        for unread in [
            "",
            "{}",
            &sign_in("", ""),
            &sign_in(&key_text(BASE_POINT), ""),
        ] {
            let judged = here().judged(unread, std::slice::from_ref(&stand_in), &mut any);
            assert_eq!(judged, None, "{unread}");
        }
        let whole = sign_in(&key_text(BASE_POINT), &URL_SAFE_NO_PAD.encode([9; 64]));
        assert!(here().judged(&whole, &[stand_in], &mut any).is_some());
        assert!(here().judged(&whole, &others()[1..], &mut any).is_none());
    }

    /// WREV-07 (P1, P14; THR-15): the file of paired browsers holds what
    /// checks a browser and nothing that signs in as one. The stand-in
    /// that holds the whole file, and no browser's private key, presents
    /// each value of it as a signature and signs with each as a key, for
    /// each browser the file names: none of its answers is admitted. The
    /// browser's own answer to the same challenge is.
    #[test]
    fn wrev_07_what_the_file_of_paired_browsers_holds_signs_nobody_in() {
        use crate::browsers;
        use climon2_test_term::sign_in::posed_from_file;
        let folder = crate::key_files::private_tempdir();
        let mine = paired_at(HERE, "Mine");
        let stored = [mine.clone(), paired_at(ELSEWHERE, "Away")]
            .into_iter()
            .chain(others());
        for one in stored {
            let at = std::time::Duration::from_secs(5);
            browsers::add(folder.path(), &one.browser, at).unwrap();
        }
        let file = std::fs::read(folder.path().join("browsers.json")).unwrap();
        let paired = browsers::read(folder.path()).unwrap();
        assert_eq!(paired.len(), 4);
        // Each browser holds its key, its name, its address, two dates and
        // the session it showed last, and nothing else.
        let read: Value = serde_json::from_slice(&file).unwrap();
        for entry in read["browsers"].as_array().unwrap() {
            let members: Vec<_> = entry.as_object().unwrap().keys().collect();
            assert_eq!(
                members,
                ["address", "key", "name", "paired", "shown", "used"]
            );
        }

        let posed = posed_from_file(&file, &NONCE, HERE);
        // Four keys, each with every value: the whole file, the version,
        // and of each browser its key as text and as bytes, its name, its
        // address, its two dates and its whole entry.
        assert!(posed.len() >= 4 * (2 + 4 * 7) * 2, "{}", posed.len());
        for posed in &posed {
            let admitted = here().admits(&posed.answer, &paired);
            assert_eq!(admitted, None, "{}", posed.how);
        }
        let admitted = here().admits(&answer(&NONCE, HERE), &paired);
        assert_eq!(admitted.map(|one| one.browser), Some(mine.browser));
    }

    /// The check is given the answer's key, the agreed bytes and the
    /// answer's signature.
    #[test]
    fn the_check_is_given_the_agreed_bytes() {
        let signature = URL_SAFE_NO_PAD.encode([9; SIGNATURE_BYTES]);
        let answer = sign_in(&key_text(DOUBLED), &signature);
        let mut seen = Vec::new();
        let mut check = |key: &PublicKey, bytes: &[u8], signature: &[u8; SIGNATURE_BYTES]| {
            seen.push((*key, bytes.to_vec(), *signature));
            true
        };
        here().judged(&answer, &[], &mut check);
        let expected = (key(DOUBLED), agreed(&NONCE, DOUBLED, HERE), [9; 64]);
        assert_eq!(seen, [expected]);
        // What stands in for a signature that could not be read.
        let mut stood_in = Vec::new();
        let mut check = |_: &PublicKey, _: &[u8], signature: &[u8; SIGNATURE_BYTES]| {
            stood_in.push(signature.to_vec());
            true
        };
        here().judged("", &[], &mut check);
        let one = [vec![0; 31], vec![1]].concat();
        assert_eq!(stood_in, [[one.clone(), one].concat()]);
    }
}
