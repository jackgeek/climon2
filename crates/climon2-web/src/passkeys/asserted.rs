//! What a browser returns when a passkey is used (web view protocol,
//! Pairing with a passkey), and the checks that decide whether it stands
//! for its user.
//!
//! A passkey was used for a request only when all of this holds:
//!
//! - The browser says that it used a passkey, for the challenge the
//!   request returns, on a page of the address the request came to, and
//!   not inside another site's page.
//! - The device says that it used it for that address's host name, that
//!   its user was present and that it **verified its user**. Its
//!   authenticator data holds that and a counter, and nothing more.
//! - The signature is the passkey's own, over the authenticator data and
//!   the hash of the client data, exactly as they were sent.
//!
//! Everything else is refused, and nothing here says why. The counter is
//! not read: a passkey that a password manager syncs has none, so a copy
//! of a passkey is not told from the passkey.
//!
//! The JSON is read by `serde_json` and the signature by `p256` (ADR
//! 0024). Only the authenticator data, whose layout is fixed, is read
//! here.
use super::attested::{self, Asked};
use crate::{json, key::PublicKey};
use sha2::{Digest as _, Sha256};

/// What a browser's client data says when a passkey was used.
const USED: &str = "webauthn.get";
/// The bytes of the authenticator data of a passkey that is used: the
/// hash of the relying party, the flags and a counter.
const DATA_BYTES: usize = 37;
/// The flags that are judged: user present, user verified, a new
/// credential's data follows, and extensions follow.
const JUDGED: u8 = 0xc5;
/// What the judged flags must be: the user was present and verified, and
/// nothing follows.
const REQUIRED: u8 = 0x05;

/// What `POST /passkey` sent of a passkey's use, each as base64url text.
#[derive(Clone, Copy)]
pub(crate) struct Sent<'a> {
    pub(crate) client_data: &'a str,
    pub(crate) authenticator_data: &'a str,
    pub(crate) signature: &'a str,
}

/// The challenge that the client data `client_data`, base64url text,
/// names: the bytes its browser was given to have signed. None when it
/// names none.
pub(crate) fn challenge(client_data: &str) -> Option<Vec<u8>> {
    let client = attested::client(client_data)?;
    let [challenge] = json::texts(&client, ["challenge"])?;
    attested::bytes(challenge)
}

/// Whether `sent` is a use of the passkey with the public key `key` for
/// `asked`, by a device that verified its user.
pub(crate) fn asserted(sent: Sent<'_>, asked: Asked<'_>, key: &PublicKey) -> bool {
    let said = attested::said(sent.client_data, USED, asked);
    let device = attested::bytes(sent.authenticator_data);
    let verified = device.is_some_and(|data| verified_for(&data, asked.address));
    said && verified && signed(sent, key)
}

/// Whether the authenticator data `data` says that the device used a
/// passkey for the host name of `address` with its user present and
/// verified, and holds nothing more.
fn verified_for(data: &[u8], address: &str) -> bool {
    let Some((party, rest)) = data.split_first_chunk::<32>() else {
        return false;
    };
    let named = attested::relying_party(address)
        .is_some_and(|relying_party| party == Sha256::digest(relying_party).as_slice());
    named && data.len() == DATA_BYTES && rest[0] & JUDGED == REQUIRED
}

/// Whether the signature of `sent` is `key`'s over its authenticator
/// data and the hash of its client data.
fn signed(sent: Sent<'_>, key: &PublicKey) -> bool {
    let parts = [sent.authenticator_data, sent.client_data, sent.signature];
    let [Some(data), Some(client), Some(signature)] = parts.map(attested::bytes) else {
        return false;
    };
    let signed = [&data[..], &Sha256::digest(client)[..]].concat();
    key.signed_by_device(&signed, &signature)
}

#[cfg(test)]
pub(crate) mod tests {
    // WSIGN-11 of the web monitor acceptance documents, at Contract: what
    // counts as a passkey's use and what is refused. Each expectation is
    // written from the web view protocol's Pairing with a passkey and
    // from Web Authentication's assertion, and each use is made by the
    // browser stand-in's own device (`climon2_test_term::browser_passkey`),
    // which shares nothing with the code above.
    use super::*;
    use crate::key::tests::{BASE_POINT, key as key_of};
    use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
    use climon2_test_term::browser_passkey::{
        self as device, ATTESTED, BACKED_UP, BACKUP_ELIGIBLE, Created, Device, EXTENSIONS, PRESENT,
        Used, VERIFIED,
    };

    const HERE: &str = "http://localhost:7280";
    const CHALLENGE: [u8; 40] = [7; 40];
    const ASKED: Asked<'static> = Asked {
        challenge: &CHALLENGE,
        address: HERE,
    };
    pub(crate) const VERIFYING: Device = Device {
        verifies_user: true,
    };

    fn text(bytes: &[u8]) -> String {
        URL_SAFE_NO_PAD.encode(bytes)
    }

    /// The public key of the passkey `made`.
    pub(crate) fn key(made: &Created) -> PublicKey {
        PublicKey::read(&text(&made.public)).unwrap()
    }

    /// Whether what `used` sends, with `change` made to it, is a use of
    /// the passkey with the public key `key` for `asked`.
    fn judged(
        used: &Used,
        key: &PublicKey,
        asked: Asked<'_>,
        change: impl FnOnce(&mut Sent<'_>),
    ) -> bool {
        let [client_data, authenticator_data, signature] =
            [&used.client_data, &used.authenticator_data, &used.signature].map(|bytes| text(bytes));
        let mut sent = Sent {
            client_data: &client_data,
            authenticator_data: &authenticator_data,
            signature: &signature,
        };
        change(&mut sent);
        asserted(sent, asked, key)
    }

    /// Whether `used` is a use of `made` for `asked`.
    fn stands_for(used: &Used, made: &Created, asked: Asked<'_>) -> bool {
        judged(used, &key(made), asked, |_| {})
    }

    fn stands(used: &Used, made: &Created) -> bool {
        stands_for(used, made, ASKED)
    }

    /// A passkey, and a use of it for [`ASKED`] by a device that
    /// verified its user.
    fn used() -> (Created, Used) {
        let made = VERIFYING.create(&[1; 32], HERE);
        let used = VERIFYING.uses(&made, &CHALLENGE, HERE);
        (made, used)
    }

    /// `used` with the authenticator data and the client data that
    /// `change` makes of its own, signed by the passkey `made` after the
    /// change: what a device that says otherwise would return.
    fn saying(
        made: &Created,
        used: &Used,
        change: impl FnOnce(&mut Vec<u8>, &mut Vec<u8>),
    ) -> Used {
        let mut changed = used.clone();
        change(&mut changed.authenticator_data, &mut changed.client_data);
        changed.signature = device::signature(
            &made.private,
            &changed.authenticator_data,
            &changed.client_data,
        );
        changed
    }

    /// `used` with `flags` in its authenticator data, signed so.
    fn flagged(made: &Created, used: &Used, flags: u8) -> Used {
        saying(made, used, |data, _| data[32] = flags)
    }

    /// `used` with the client data `client`, signed so.
    fn said(made: &Created, used: &Used, client: &str) -> Used {
        saying(made, used, |_, data| *data = client.as_bytes().to_vec())
    }

    /// WSIGN-11 (P10, W9): a passkey that its device used for the
    /// challenge, at the address, with its user verified, stands for its
    /// user. A device that did not verify its user does not, though all
    /// the rest is the same and the signature is the passkey's own.
    #[test]
    fn wsign_11_a_passkey_counts_only_when_its_device_verified_the_user() {
        let (made, used) = used();
        assert!(stands(&used, &made));
        let unverified = Device {
            verifies_user: false,
        };
        assert!(!stands(&unverified.uses(&made, &CHALLENGE, HERE), &made));
    }

    /// The flags that are judged: the user was present and verified, and
    /// neither a new credential nor an extension follows. Whether the
    /// passkey may be backed up, and is, is not judged.
    #[test]
    fn the_device_says_present_and_verified_and_nothing_more() {
        let (made, used) = used();
        let good = PRESENT | VERIFIED;
        for accepted in [
            good,
            good | BACKUP_ELIGIBLE,
            good | BACKUP_ELIGIBLE | BACKED_UP,
        ] {
            assert!(
                stands(&flagged(&made, &used, accepted), &made),
                "{accepted:#x}"
            );
        }
        for refused in [
            PRESENT,
            VERIFIED,
            0,
            good | ATTESTED,
            good | EXTENSIONS,
            good | ATTESTED | EXTENSIONS,
            0xff,
        ] {
            assert!(
                !stands(&flagged(&made, &used, refused), &made),
                "{refused:#x}"
            );
        }
    }

    /// The authenticator data is the 37 bytes of a passkey's use for the
    /// host name of the address, and nothing more or less.
    #[test]
    fn the_authenticator_data_is_for_the_address_and_holds_nothing_more() {
        let (made, used) = used();
        let longer = saying(&made, &used, |data, _| data.push(0));
        let shorter = saying(&made, &used, |data, _| data.truncate(36));
        let headless = saying(&made, &used, |data, _| data.truncate(31));
        let empty = saying(&made, &used, |data, _| data.clear());
        let elsewhere = saying(&made, &used, |data, _| {
            *data = device::assertion_data("buildbox.example.net", PRESENT | VERIFIED);
        });
        for refused in [&longer, &shorter, &headless, &empty, &elsewhere] {
            assert!(!stands(refused, &made), "{:?}", refused.authenticator_data);
        }
        // The same passkey, used at an address of another host name.
        let there = "https://buildbox.example.net";
        let other = VERIFYING.uses(&made, &CHALLENGE, there);
        let asked = Asked {
            address: there,
            ..ASKED
        };
        assert!(stands_for(&other, &made, asked));
        assert!(!stands_for(&other, &made, ASKED));
        assert!(!stands_for(&used, &made, asked));
        // An address with no scheme has no host name.
        let nowhere = Asked {
            address: "localhost:7280",
            ..ASKED
        };
        let unnamed = saying(&made, &used, |_, client| {
            *client = device::client_data("webauthn.get", &CHALLENGE, "localhost:7280");
        });
        assert!(!stands_for(&unnamed, &made, nowhere));
    }

    /// The browser says that a passkey was used, for the challenge, on a
    /// page of the address, and not inside another site's page.
    #[test]
    fn the_browser_says_that_a_passkey_was_used_for_the_challenge_at_the_address() {
        let (made, used) = used();
        let challenge = text(&CHALLENGE);
        let client = |kind: &str, challenge: &str, origin: &str, cross: &str| {
            format!(
                "{{\"type\":\"{kind}\",\"challenge\":\"{challenge}\",\"origin\":\"{origin}\"{cross}}}"
            )
        };
        let good = client("webauthn.get", &challenge, HERE, "");
        assert!(stands(&said(&made, &used, &good), &made));
        let other = text(&[8; 40]);
        for refused in [
            client("webauthn.create", &challenge, HERE, ""),
            client("webauthn.get", &other, HERE, ""),
            client("webauthn.get", &challenge, "http://localhost:7281", ""),
            client("webauthn.get", &challenge, "https://localhost:7280", ""),
            client("webauthn.get", &challenge, HERE, ",\"crossOrigin\":true"),
            "[]".to_owned(),
            String::new(),
        ] {
            assert!(!stands(&said(&made, &used, &refused), &made), "{refused}");
        }
        let another = Asked {
            challenge: &[8; 40],
            ..ASKED
        };
        assert!(!stands_for(&used, &made, another));
    }

    /// The signature is the passkey's own, over the authenticator data
    /// and the client data exactly as they were sent. Another passkey's,
    /// one over other data, and one that is not a signature are refused.
    #[test]
    fn the_signature_is_the_passkeys_own_over_what_was_sent() {
        let (made, used) = used();
        let other = VERIFYING.create(&[1; 32], HERE);
        assert!(!stands(&used, &other), "another passkey's key");
        assert!(!stands(&VERIFYING.uses(&other, &CHALLENGE, HERE), &made));
        assert!(!asserted_with(&used, &made, |sent| sent.signature = "!"));
        assert!(!asserted_with(&used, &made, |sent| sent.signature = ""));
        assert!(!asserted_with(&used, &made, |sent| sent.client_data = "!"));
        assert!(!asserted_with(&used, &made, |sent| {
            sent.authenticator_data = "!";
        }));
        // What was signed is not what is sent: a flag set afterwards, and
        // client data with a space more.
        let mut reflagged = used.clone();
        reflagged.authenticator_data[32] |= 0x02;
        assert!(!stands(&reflagged, &made));
        let mut respaced = used.clone();
        respaced.client_data.push(b' ');
        assert!(!stands(&respaced, &made));
        // The key of the private key 1 signed nothing here.
        assert!(!judged(&used, &key_of(BASE_POINT), ASKED, |_| {}));
    }

    /// Whether what `used` sends counts for `made` once `change` put
    /// other text in place of one of its parts.
    fn asserted_with(used: &Used, made: &Created, change: impl FnOnce(&mut Sent<'_>)) -> bool {
        judged(used, &key(made), ASKED, change)
    }

    /// The challenge a request returns is the one its client data names.
    /// Client data that names none, or one that is no base64url text,
    /// returns none.
    #[test]
    fn the_challenge_returned_is_the_one_the_client_data_names() {
        let (_, used) = used();
        assert_eq!(
            challenge(&text(&used.client_data)),
            Some(CHALLENGE.to_vec())
        );
        for none in [
            "{\"type\":\"webauthn.get\"}",
            "{\"challenge\":7}",
            "{\"challenge\":\"!\"}",
            "[]",
            "",
        ] {
            assert_eq!(challenge(&text(none.as_bytes())), None, "{none}");
        }
        assert_eq!(challenge("!"), None);
        assert_eq!(challenge(&text(b"{\"challenge\":\"\"}")), Some(Vec::new()));
    }
}
