//! A browser stand-in that pairs with a web monitor (spec #1300, WSIGN-04):
//! it makes a key of its own, enters a pairing code as the page does and
//! asks after its pairing.
//!
//! It works out the check number and the browser ID from its key with the
//! code in this file, written from the sign-in page of the web view
//! protocol and from nothing in the web monitor. So a test that compares
//! what the stand-in shows with what the web monitor shows compares two
//! separate reckonings, as a user compares a phone with a terminal.
use crate::{
    Terminal,
    browser::{Answer, Request, Visitor},
    browser_passkey::Used,
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use p256::{ecdsa::SigningKey, elliptic_curve::Generate as _};
use sha2::{Digest as _, Sha256};
use std::net::SocketAddr;

/// What a browser shows as the check number of the public key `public`,
/// its 65 bytes: six digits.
#[must_use]
pub fn check_number(public: &[u8]) -> String {
    let hash = labelled("climon2 web check number", public);
    let first: [u8; 8] = hash[..8].try_into().expect("eight bytes");
    format!("{:06}", u64::from_be_bytes(first) % 1_000_000)
}

/// The browser ID of the public key `public`, its 65 bytes: eight
/// hexadecimal digits.
#[must_use]
pub fn browser_id(public: &[u8]) -> String {
    let hash = labelled("climon2 web browser ID", public);
    hash[..4].iter().map(|byte| format!("{byte:02x}")).collect()
}

/// SHA-256 of `label`, a zero byte and `public`.
fn labelled(label: &str, public: &[u8]) -> Vec<u8> {
    let mut hash = Sha256::new();
    hash.update(label.as_bytes());
    hash.update([0]);
    hash.update(public);
    hash.finalize().to_vec()
}

/// The build that the page's document `document` states: what a page
/// sends with each request it makes.
#[must_use]
pub fn stated_build(document: &str) -> Option<&str> {
    let (_, rest) = document.split_once("<html lang=\"en\" data-build=\"")?;
    let (build, _) = rest.split_once('"')?;
    Some(build)
}

/// The last line of the approval dialog of `c2 web pair`, and of what it
/// shows in a terminal too small for it.
const DIALOG_ENDS: &str = "Escape or Ctrl+C cancels.";

/// Waits until the approval dialog in `terminal` reads its keys: what is
/// sent after this is taken.
///
/// The dialog drops what was typed before it was drawn, and does so once it
/// is on the screen, so a key sent as soon as it shows there can be dropped
/// too. No key is sent to find that out. The terminal becomes a column
/// wider instead, then as wide as it was: the command draws the dialog
/// again for a new size only from the loop that reads its keys. A terminal
/// that changed its size has Cancel chosen, as it is at the start.
///
/// # Panics
///
/// When the command ends or never draws the dialog.
pub fn dialog_reads_keys(terminal: &mut Terminal) {
    terminal.wait_for_text(DIALOG_ENDS).expect("the dialog");
    let (rows, columns) = terminal.size();
    for columns in [columns + 1, columns] {
        let mark = terminal.received_total();
        terminal.resize(rows, columns).expect("a new size");
        terminal
            .wait_for_bytes_since(mark, DIALOG_ENDS.as_bytes())
            .expect("the dialog drawn again");
    }
}

/// Registers `code`, which a browser is about to send, for the blanket
/// check of secrets, when it has the eight characters of a pairing code:
/// the right code, or one mistyped. Anything else is no code.
fn typed(code: &str) {
    if code.chars().filter(char::is_ascii_alphanumeric).count() == 8 {
        crate::blanket::web::pairing_code(code);
    }
}

/// A browser with a key of its own, at the page of one web monitor.
pub struct Browser {
    visitor: Visitor,
    /// The address of its page as `Host` names it: `localhost` at the
    /// web monitor's port, or a public address.
    local: String,
    /// What its page was loaded over: `http://` at `localhost`, and
    /// `https://` at a public address.
    scheme: &'static str,
    /// The build its page states.
    build: String,
    key: SigningKey,
}

impl Browser {
    /// Opens the page of the web monitor that listens at `address`, as
    /// `localhost` on that port, and makes a new key.
    ///
    /// # Panics
    ///
    /// When the page is not served, or states no build.
    #[must_use]
    pub fn open(address: SocketAddr) -> Self {
        let local = format!("localhost:{}", address.port());
        Self::open_at(address, "http://", &local)
    }

    /// Opens the page of a web monitor at the public address
    /// `https://<host>`, through `door`: the port of a client that
    /// reaches that address, such as the transport stand-in's door. It
    /// makes a new key, as a browser has one for each address.
    ///
    /// # Panics
    ///
    /// When the page is not served, or states no build.
    #[must_use]
    pub fn open_public(door: SocketAddr, host: &str) -> Self {
        Self::open_at(door, "https://", host)
    }

    fn open_at(address: SocketAddr, scheme: &'static str, host: &str) -> Self {
        let visitor = Visitor::at(address);
        let page = visitor.ask(&Request::new("GET", "/").host(host));
        assert_eq!(page.status, "200 OK", "the page of {scheme}{host}");
        let build = stated_build(page.text()).expect("the page states its build");
        let key = SigningKey::try_generate().expect("a new key");
        // The blanket check looks for it wherever the run wrote.
        crate::blanket::key(&key.to_bytes());
        Self {
            visitor,
            build: build.to_owned(),
            local: host.to_owned(),
            scheme,
            key,
        }
    }

    /// The same browser at another of the web monitor's addresses,
    /// `https://<host>` through `door`, holding this one's key: what a
    /// key that was carried from one address to another would be. A real
    /// browser keeps a key of its own for each address.
    #[must_use]
    pub fn carried_to_public(&self, door: SocketAddr, host: &str) -> Self {
        Self {
            key: self.key.clone(),
            ..Self::open_public(door, host)
        }
    }

    /// The same browser at `localhost` on the web monitor that listens at
    /// `address`, holding this one's key.
    #[must_use]
    pub fn carried_to_local(&self, address: SocketAddr) -> Self {
        Self {
            key: self.key.clone(),
            ..Self::open(address)
        }
    }

    /// The address of its page, as a browser names it: its origin.
    #[must_use]
    pub fn origin(&self) -> String {
        format!("{}{}", self.scheme, self.local)
    }

    /// The build its page states.
    #[must_use]
    pub fn build(&self) -> &str {
        &self.build
    }

    /// The address of its page as `Host` names it: `localhost` at the
    /// web monitor's port, or a public address.
    #[must_use]
    pub fn local(&self) -> &str {
        &self.local
    }

    /// The listener of the web monitor it is at.
    #[must_use]
    pub fn address(&self) -> SocketAddr {
        self.visitor.address()
    }

    /// Its key, the private half included: it never leaves a real
    /// browser, and here it signs the stand-in's answers.
    pub(crate) fn signing_key(&self) -> &SigningKey {
        &self.key
    }

    /// Its public key: the 65 bytes of the uncompressed point.
    #[must_use]
    pub fn public_key(&self) -> Vec<u8> {
        let point = self.key.verifying_key().to_sec1_point(false);
        point.as_bytes().to_vec()
    }

    /// Its public key as it sends it.
    #[must_use]
    pub fn key_text(&self) -> String {
        URL_SAFE_NO_PAD.encode(self.public_key())
    }

    /// The check number it shows, by its own reckoning.
    #[must_use]
    pub fn check_number(&self) -> String {
        check_number(&self.public_key())
    }

    /// Its browser ID, by its own reckoning.
    #[must_use]
    pub fn browser_id(&self) -> String {
        browser_id(&self.public_key())
    }

    /// `POST`s `body` to `path` as its page does, stating the page's
    /// build, and returns the checked answer.
    ///
    /// # Panics
    ///
    /// As [`Visitor::ask`].
    #[must_use]
    pub fn post(&self, path: &str, body: &str) -> Answer {
        self.visitor.ask(&self.request(path, body))
    }

    /// The `POST` of `body` to `path` as its page sends it, stating the
    /// page's build.
    fn request(&self, path: &str, body: &str) -> Request {
        let target = format!("{path}?build={}", self.build);
        Request::new("POST", &target)
            .host(&self.local)
            .origin(&self.origin())
            .header("Content-Type: application/json")
            .header(&format!("Content-Length: {}", body.len()))
            .body(body.as_bytes())
    }

    /// Enters the pairing code `code` as [`Self::enter`] does, and
    /// returns every byte the web monitor sent back until it ended the
    /// connection, status line and headers included, unchecked: what two
    /// answers are compared by when they must be the same answer.
    #[must_use]
    pub fn enter_bytes(&self, code: &str, name: &str) -> Vec<u8> {
        typed(code);
        let body = serde_json::json!({ "code": code, "key": self.key_text(), "name": name });
        let request = self.request("/pair", &body.to_string());
        self.visitor.send(&request.bytes())
    }

    /// Enters the pairing code `code` as the user typed it, under the
    /// name `name`, and returns what the web monitor answered.
    ///
    /// # Panics
    ///
    /// When the answer is not 200 with a JSON object.
    #[must_use]
    pub fn enter(&self, code: &str, name: &str) -> serde_json::Value {
        typed(code);
        let body = serde_json::json!({ "code": code, "key": self.key_text(), "name": name });
        self.answered("/pair", &body)
    }

    /// Asks after its pairing, and returns the result: `waiting`, `paired`,
    /// `unanswered` or `ended`.
    ///
    /// # Panics
    ///
    /// When the answer is not 200 with a JSON object that has only a
    /// `result`.
    #[must_use]
    pub fn status(&self) -> String {
        let answer = self.answered(
            "/pair/status",
            &serde_json::json!({ "key": self.key_text() }),
        );
        let object = answer.as_object().expect("an object");
        assert_eq!(object.len(), 1, "{answer}");
        answer["result"].as_str().expect("a result").to_owned()
    }

    /// Asks for the challenge of a pairing with a passkey, as the page
    /// does for its key, and returns its bytes.
    ///
    /// # Panics
    ///
    /// When the answer is not 200 with a JSON object that holds
    /// `result`, which is `challenge`, and `challenge`, base64url text,
    /// and nothing else.
    #[must_use]
    pub fn passkey_challenge(&self) -> Vec<u8> {
        let asked = serde_json::json!({ "key": self.key_text() });
        let answer = self.answered("/passkey/challenge", &asked);
        let object = answer.as_object().expect("an object");
        assert_eq!(object.len(), 2, "{answer}");
        assert_eq!(answer["result"], "challenge", "{answer}");
        let challenge = answer["challenge"].as_str().expect("a challenge");
        let challenge = URL_SAFE_NO_PAD.decode(challenge).expect("base64url");
        // The blanket check looks for it wherever the run wrote.
        crate::blanket::key(&challenge);
        challenge
    }

    /// Returns `used`, a passkey that a device used for a challenge, to
    /// pair under the name `name`, and gives the result: `paired`,
    /// `refused` or `full`.
    ///
    /// # Panics
    ///
    /// When the answer is not 200 with a JSON object that has only a
    /// `result`.
    #[must_use]
    pub fn passkey(&self, used: &Used, name: &str) -> String {
        let answer = self.answered("/passkey", &used.request(&self.key_text(), name));
        let object = answer.as_object().expect("an object");
        assert_eq!(object.len(), 1, "{answer}");
        answer["result"].as_str().expect("a result").to_owned()
    }

    /// Returns `used` as [`Self::passkey`] does, and gives every byte
    /// the web monitor sent back until it ended the connection, status
    /// line and headers included, unchecked: what two answers are
    /// compared by when they must be the same answer.
    #[must_use]
    pub fn passkey_bytes(&self, used: &Used, name: &str) -> Vec<u8> {
        let body = used.request(&self.key_text(), name);
        let request = self.request("/passkey", &body.to_string());
        self.visitor.send(&request.bytes())
    }

    fn answered(&self, path: &str, body: &serde_json::Value) -> serde_json::Value {
        let answer = self.post(path, &body.to_string());
        assert_eq!(answer.status, "200 OK", "{path}: {}", answer.text());
        assert_eq!(answer.header("Content-Type"), Some("application/json"));
        assert_eq!(answer.header("Cache-Control"), Some("no-store"));
        let value: serde_json::Value = serde_json::from_str(answer.text()).expect("JSON");
        assert!(value.is_object(), "{value}");
        value
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The P-256 base point, uncompressed.
    const BASE_POINT: &str = "04\
        6b17d1f2e12c4247f8bce6e563a440f277037d812deb33a0f4a13945d898c296\
        4fe342e2fe1a7f9b8ee7eb4a7c0f9e162bce33576b315ececbb6406837bf51f5";
    /// Twice the base point.
    const DOUBLED: &str = "04\
        7cf27b188d034f7e8a52380304b51ac3c08969e277f21b35a60b48fc47669978\
        07775510db8ed040293d9ac69f7430dbba7dade63ce982299e04b79d227873d1";

    fn bytes(hex: &str) -> Vec<u8> {
        let digits: Vec<u8> = hex.bytes().collect();
        let byte = |pair: &[u8]| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16);
        digits.chunks(2).map(|pair| byte(pair).unwrap()).collect()
    }

    /// The check number and the browser ID of two known keys, worked out
    /// apart from this code and from the web monitor's.
    #[test]
    fn the_check_number_and_the_browser_id_are_those_of_the_key() {
        assert_eq!(check_number(&bytes(BASE_POINT)), "249807");
        assert_eq!(check_number(&bytes(DOUBLED)), "274578");
        assert_eq!(browser_id(&bytes(BASE_POINT)), "9ce2277e");
        assert_eq!(browser_id(&bytes(DOUBLED)), "93f48a3c");
    }

    /// A check number below 100,000 keeps its leading zeros.
    #[test]
    fn a_check_number_is_always_six_digits() {
        let short = (0..=u16::MAX).map(|seed| check_number(&seed.to_be_bytes()));
        let short: Vec<_> = short.filter(|number| number.starts_with('0')).collect();
        assert!(!short.is_empty());
        assert!(short.iter().all(|number| number.len() == 6), "{short:?}");
    }

    /// The build is read from the document's first element, and from
    /// nothing else.
    #[test]
    fn the_build_is_the_one_the_document_states() {
        let document = "<!doctype html>\n<html lang=\"en\" data-build=\"0123456789abcdef\">";
        assert_eq!(stated_build(document), Some("0123456789abcdef"));
        assert_eq!(stated_build("<html lang=\"en\">"), None);
        assert_eq!(stated_build("<html lang=\"en\" data-build=\"0123"), None);
    }
}
