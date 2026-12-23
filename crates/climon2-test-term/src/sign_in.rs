//! What a browser signs to sign in on a web monitor's socket, and the
//! message that carries it (spec #1300, WSIGN-01), with nothing of a
//! socket in it: these are the same on every platform.
//!
//! Everything here is written from the web view protocol's sign-in page,
//! and from nothing in the web monitor. The signature itself is made by
//! the same P-256 library the web monitor checks it with; the web
//! monitor's own tests hold that library to published signatures.
//!
//! [`posed_from_file`] is the stand-in that holds a web monitor's file of
//! paired browsers and no browser's key (WREV-07).
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use p256::ecdsa::{Signature, SigningKey, signature::Signer as _};

/// What begins the bytes a browser signs to sign in.
const SIGN_IN: &[u8] = b"climon2 web sign-in\0";

/// The bytes a browser with the public key `public` signs to answer the
/// challenge `nonce` at `address`.
#[must_use]
pub fn signed_bytes(nonce: &[u8], public: &[u8], address: &str) -> Vec<u8> {
    [SIGN_IN, nonce, public, address.as_bytes()].concat()
}

/// The signature of `key` over `bytes`: `r` then `s`, 32 bytes each.
#[must_use]
pub fn signature(key: &SigningKey, bytes: &[u8]) -> Vec<u8> {
    let signature: Signature = key.sign(bytes);
    signature.to_bytes().to_vec()
}

/// Whether `signature`, as a `sign_in` message carries it, is the
/// signature of `bytes` by the private half of the public key `public`.
#[must_use]
pub fn signed_by(public: &[u8], signature: &str, bytes: &[u8]) -> bool {
    use p256::ecdsa::{VerifyingKey, signature::Verifier as _};
    let key = VerifyingKey::from_sec1_bytes(public).ok();
    let signature = URL_SAFE_NO_PAD.decode(signature).ok();
    let signature = signature.and_then(|signature| Signature::from_slice(&signature).ok());
    match (key, signature) {
        (Some(key), Some(signature)) => key.verify(bytes, &signature).is_ok(),
        _ => false,
    }
}

/// The message that signs in the public key `public` with `signature`.
#[must_use]
pub fn sign_in(public: &[u8], signature: &[u8]) -> String {
    serde_json::json!({
        "type": "sign_in",
        "key": URL_SAFE_NO_PAD.encode(public),
        "signature": URL_SAFE_NO_PAD.encode(signature),
    })
    .to_string()
}

/// One answer that somebody makes who holds a file and no browser's key.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Posed {
    /// Which value of the file it was made from, and how.
    pub how: String,
    /// The `sign_in` message.
    pub answer: String,
}

/// The values that `file`, the text of a JSON file, holds: the whole
/// file, and each text and number in it under the path that leads to it.
/// A text that is base64url is there as its bytes too.
fn held_values(file: &[u8]) -> Vec<(String, Vec<u8>)> {
    fn leaves(at: &str, value: &serde_json::Value, found: &mut Vec<(String, Vec<u8>)>) {
        match value {
            serde_json::Value::Object(members) => {
                for (name, member) in members {
                    leaves(&format!("{at}.{name}"), member, found);
                }
            }
            serde_json::Value::Array(items) => {
                for (index, item) in items.iter().enumerate() {
                    leaves(&format!("{at}[{index}]"), item, found);
                }
                // Each entry whole, as the file writes it.
                for (index, item) in items.iter().enumerate() {
                    found.push((
                        format!("{at}[{index}] whole"),
                        item.to_string().into_bytes(),
                    ));
                }
            }
            serde_json::Value::String(text) => {
                found.push((at.to_owned(), text.clone().into_bytes()));
                if let Ok(bytes) = URL_SAFE_NO_PAD.decode(text) {
                    found.push((format!("{at} decoded"), bytes));
                }
            }
            serde_json::Value::Number(number) => {
                found.push((at.to_owned(), number.to_string().into_bytes()));
            }
            serde_json::Value::Bool(_) | serde_json::Value::Null => {}
        }
    }
    let mut found = vec![("the whole file".to_owned(), file.to_vec())];
    if let Ok(value) = serde_json::from_slice(file) {
        leaves("file", &value, &mut found);
    }
    found
}

/// The numbers that `value` can stand for as a private key: its SHA-256,
/// and its first and its last 32 bytes when it has that many. A public
/// key's two coordinates are among them.
fn as_private_keys(value: &[u8]) -> Vec<(&'static str, SigningKey)> {
    use sha2::{Digest as _, Sha256};
    let hashed = Sha256::digest(value).to_vec();
    let ends = value.len().checked_sub(32).map(|last| {
        let offset = usize::from(value.len() == 65);
        [
            ("its first 32 bytes", value[offset..offset + 32].to_vec()),
            ("its last 32 bytes", value[last..].to_vec()),
        ]
    });
    [("its SHA-256", hashed)]
        .into_iter()
        .chain(ends.into_iter().flatten())
        .filter_map(|(how, number)| Some((how, SigningKey::from_slice(&number).ok()?)))
        .collect()
}

/// `value` as the 64 bytes of a signature: cut, or said again until it is
/// long enough. An empty value is all zero.
fn as_signature(value: &[u8]) -> Vec<u8> {
    let filled = value.iter().copied().cycle().take(64).collect::<Vec<u8>>();
    [filled, vec![0; 64]].concat()[..64].to_vec()
}

/// Every answer to the challenge `nonce` at `address` that this stand-in
/// makes from `file`, the whole text of a web monitor's file of paired
/// browsers, with no browser's private key (WREV-07). For each key the
/// file names as a paired browser's, each value the file holds is
/// presented as the signature, and is used as a private key to sign the
/// agreed bytes. A file that holds only what checks a browser gives none
/// that signs in.
///
/// # Panics
///
/// When `file` is no JSON object with `browsers`, each with a `key`.
#[must_use]
pub fn posed_from_file(file: &[u8], nonce: &[u8], address: &str) -> Vec<Posed> {
    let read: serde_json::Value = serde_json::from_slice(file).expect("JSON");
    let browsers = read["browsers"].as_array().expect("browsers");
    let values = held_values(file);
    let mut posed = Vec::new();
    for browser in browsers {
        let key = browser["key"].as_str().expect("a key");
        let public = URL_SAFE_NO_PAD.decode(key).expect("base64url");
        let agreed = signed_bytes(nonce, &public, address);
        for (place, value) in &values {
            posed.push(Posed {
                how: format!("{place} as the signature of {key}"),
                answer: sign_in(&public, &as_signature(value)),
            });
            for (how, private) in as_private_keys(value) {
                posed.push(Posed {
                    how: format!("{how} of {place} as the private key of {key}"),
                    answer: sign_in(&public, &signature(&private, &agreed)),
                });
            }
        }
    }
    posed
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The signed bytes are the label, a zero byte, the nonce, the public
    /// key and the address, in that order and with nothing between.
    #[test]
    fn the_signed_bytes_are_the_label_the_nonce_the_key_and_the_address() {
        let signed = signed_bytes(&[0xaa; 32], &[0x04; 65], "http://localhost:7280");
        let hex: String = signed.iter().map(|byte| format!("{byte:02x}")).collect();
        let expected = [
            "636c696d6f6e3220776562207369676e2d696e00",
            &"aa".repeat(32),
            &"04".repeat(65),
            "687474703a2f2f6c6f63616c686f73743a37323830",
        ]
        .concat();
        assert_eq!(hex, expected);
    }

    /// The message carries the key and the signature in base64url with
    /// no padding.
    #[test]
    fn the_message_carries_the_key_and_the_signature() {
        let message = sign_in(&[0xfb, 0xff], &[0xfe]);
        assert_eq!(
            message,
            "{\"key\":\"-_8\",\"signature\":\"_g\",\"type\":\"sign_in\"}"
        );
    }

    /// The stand-in that holds a file presents each value of it, for each
    /// key the file names: as the signature, and as a private key that
    /// signs the agreed bytes. A file that did hold a browser's private
    /// key gives an answer that the key's own signature check passes, so
    /// the scenario that uses this fails for such a file.
    #[test]
    fn a_file_holder_presents_each_value_as_a_signature_and_as_a_private_key() {
        let key = SigningKey::from_slice(&[7; 32]).unwrap();
        let point = key.verifying_key().to_sec1_point(false);
        let public = point.as_bytes().to_vec();
        let text = URL_SAFE_NO_PAD.encode(&public);
        let file = |entry: serde_json::Value| {
            serde_json::json!({ "version": 1, "browsers": [entry] }).to_string()
        };
        let (nonce, address) = ([9; 32], "http://localhost:7280");
        let agreed = signed_bytes(&nonce, &public, address);
        let good = |posed: &[Posed]| -> Vec<String> {
            let good = posed.iter().filter(|posed| {
                let said: serde_json::Value = serde_json::from_str(&posed.answer).unwrap();
                assert_eq!(said["type"], "sign_in");
                assert_eq!(said["key"], text.as_str());
                signed_by(&public, said["signature"].as_str().unwrap(), &agreed)
            });
            good.map(|posed| posed.how.clone()).collect()
        };

        let honest = file(serde_json::json!({ "key": text, "name": "Phone", "paired": 5 }));
        let posed = posed_from_file(honest.as_bytes(), &nonce, address);
        let how: Vec<&str> = posed.iter().map(|posed| posed.how.as_str()).collect();
        let named = format!("as the signature of {text}");
        for place in [
            "the whole file",
            "file.version",
            "file.browsers[0].key",
            "file.browsers[0].key decoded",
            "file.browsers[0].name",
            "file.browsers[0].paired",
            "file.browsers[0] whole",
        ] {
            assert!(
                how.contains(&format!("{place} {named}").as_str()),
                "{place}"
            );
        }
        let coordinate = format!(
            "its first 32 bytes of file.browsers[0].key decoded as the private key of {text}"
        );
        assert!(how.contains(&coordinate.as_str()), "{how:?}");
        assert_eq!(good(&posed), [""; 0]);

        // A file that holds the private key, as it is or in a text.
        let secret = URL_SAFE_NO_PAD.encode([7; 32]);
        let leaking = file(serde_json::json!({ "key": text, "secret": secret }));
        let posed = posed_from_file(leaking.as_bytes(), &nonce, address);
        let first = format!(
            "its first 32 bytes of file.browsers[0].secret decoded as the private key of {text}"
        );
        assert!(good(&posed).contains(&first), "{:?}", good(&posed));

        assert_eq!(as_signature(b"ab")[..5], *b"ababa");
        assert_eq!(as_signature(b"").to_vec(), vec![0; 64]);
        assert_eq!(as_signature(&[3; 70]), vec![3; 64]);
    }
}
