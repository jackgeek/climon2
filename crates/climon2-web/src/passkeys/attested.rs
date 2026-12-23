//! What a browser returns when a passkey is made (web view protocol,
//! Adding a passkey), and the checks that decide whether it is kept.
//!
//! A passkey is kept only when all of this holds:
//!
//! - The browser says that it made a passkey, for the challenge this
//!   connection was given, on a page of the address its paired browser
//!   was paired at, and not inside another site's page.
//! - The device says that it made it for that address's host name, that
//!   its user was present and that it **verified its user**.
//! - The attestation object is exactly the one the protocol names: it
//!   attests nothing about the device, and holds one new credential with
//!   the credential ID the browser named and an ES256 key that is a point
//!   of the curve P-256, with no extension and nothing after it.
//!
//! Everything else is refused, and every refusal is the same. Which make
//! of device made a passkey is not checked: no attestation is asked for.
//!
//! The JSON is read by `serde_json`, the CBOR by `ciborium`, the COSE key
//! by `coset` and the point by `p256` (ADR 0024). Only the authenticator
//! data, whose layout is fixed, is read here.
use crate::{json, key::PublicKey};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use ciborium::Value as Cbor;
use coset::{AsCborValue as _, CoseKey, CoseKeyBuilder, Label, iana};
use sha2::{Digest as _, Sha256};

/// The bytes of a challenge.
pub(crate) const CHALLENGE_BYTES: usize = 32;
/// The most bytes of a credential ID, which is Web Authentication's own
/// limit. One has at least one byte.
pub(crate) const CREDENTIAL_MOST: usize = 1023;

/// What a browser's client data says when a passkey was made.
const MADE: &str = "webauthn.create";
/// The bytes of authenticator data before a credential ID: the hash of
/// the relying party, the flags, a counter, the device's model and the
/// length of the credential ID.
const BEFORE_CREDENTIAL: usize = 55;
/// The flags that are judged: user present, user verified, a new
/// credential's data follows, and extensions follow.
const JUDGED: u8 = 0xc5;
/// What the judged flags must be: all of them but the extensions.
const REQUIRED: u8 = 0x45;

/// What `passkey_add` sent of a passkey, each as base64url text.
#[derive(Clone, Copy)]
pub(crate) struct Sent<'a> {
    pub(crate) credential: &'a str,
    pub(crate) client_data: &'a str,
    pub(crate) attestation: &'a str,
}

/// What a passkey must have been made for.
#[derive(Clone, Copy)]
pub(crate) struct Asked<'a> {
    /// The challenge that was given for it.
    pub(crate) challenge: &'a [u8],
    /// The address it must have been made or used at, such as
    /// `http://localhost:7280`: the one its paired browser was paired
    /// at, or the one a request came to.
    pub(crate) address: &'a str,
}

/// The credential ID and the public key of the passkey that `sent`
/// holds, when it was made for `asked` by a device that verified its
/// user. None for anything else.
pub(crate) fn attested(sent: Sent<'_>, asked: Asked<'_>) -> Option<(Vec<u8>, PublicKey)> {
    let credential = credential(sent.credential)?;
    let key = device_key(sent.attestation, &credential, asked.address)?;
    said(sent.client_data, MADE, asked).then_some((credential, key))
}

/// The bytes `text` holds as base64url without padding.
pub(super) fn bytes(text: &str) -> Option<Vec<u8>> {
    URL_SAFE_NO_PAD.decode(text).ok()
}

/// The credential ID `text` holds as base64url without padding: 1 to
/// [`CREDENTIAL_MOST`] bytes.
pub(crate) fn credential(text: &str) -> Option<Vec<u8>> {
    bytes(text).filter(|credential| (1..=CREDENTIAL_MOST).contains(&credential.len()))
}

/// The relying party of a passkey made at `address`: its host name,
/// without the scheme and the port. None for what has no scheme.
pub(super) fn relying_party(address: &str) -> Option<&str> {
    let (_, host) = address.split_once("://")?;
    Some(match host.rsplit_once(':') {
        Some((name, port)) if port.bytes().all(|byte| byte.is_ascii_digit()) => name,
        _ => host,
    })
}

/// The JSON object that `client_data`, base64url text, holds.
pub(super) fn client(client_data: &str) -> Option<serde_json::Value> {
    bytes(client_data).and_then(|client| json::object(&client))
}

/// Whether `client_data`, base64url text, is one JSON object in which
/// the browser says that it did what `kind` names, making a passkey or
/// using one, for `asked`.
pub(super) fn said(client_data: &str, kind: &str, asked: Asked<'_>) -> bool {
    client(client_data).is_some_and(|client| agrees(&client, kind, asked))
}

/// Whether the browser's client data `client` says that it did what
/// `kind` names for `asked`, in a page of its own. A browser may say
/// more than this, which is not read.
fn agrees(client: &serde_json::Value, kind: &str, asked: Asked<'_>) -> bool {
    let Some([said, challenge, origin]) = json::texts(client, ["type", "challenge", "origin"])
    else {
        return false;
    };
    let own_page = client
        .get("crossOrigin")
        .is_none_or(|cross| *cross == serde_json::Value::Bool(false));
    let asked_for = challenge == URL_SAFE_NO_PAD.encode(asked.challenge) && origin == asked.address;
    own_page && said == kind && asked_for
}

/// The public key that the attestation object `attestation`, base64url
/// text, attests for the credential ID `credential`, when its device
/// made it for the host name of `address`.
fn device_key(attestation: &str, credential: &[u8], address: &str) -> Option<PublicKey> {
    let data = authenticator_data(&bytes(attestation)?)?;
    attested_key(&data, credential, relying_party(address)?)
}

/// The member `name` of the CBOR map `members`.
fn member<'a>(members: &'a [(Cbor, Cbor)], name: &str) -> Option<&'a Cbor> {
    let named = |(label, _): &&(Cbor, Cbor)| label.as_text() == Some(name);
    members.iter().find(named).map(|(_, value)| value)
}

/// Whether the attestation object's `members` attest nothing about the
/// device: `fmt` is `none` and `attStmt` is an empty map.
fn unattested(members: &[(Cbor, Cbor)]) -> bool {
    let format = member(members, "fmt").and_then(Cbor::as_text);
    let statement = member(members, "attStmt").and_then(Cbor::as_map);
    format == Some("none") && statement.is_some_and(Vec::is_empty)
}

/// The authenticator data of the attestation object `attestation`: one
/// CBOR map of exactly `fmt`, which is `none`, `attStmt`, which is empty,
/// and `authData`, with nothing after it.
fn authenticator_data(attestation: &[u8]) -> Option<Vec<u8>> {
    let mut rest = attestation;
    let object: Cbor = ciborium::from_reader(&mut rest).ok()?;
    let members = object.as_map().filter(|members| members.len() == 3)?;
    let data = member(members, "authData").and_then(Cbor::as_bytes);
    data.filter(|_| unattested(members) && rest.is_empty())
        .cloned()
}

/// Whether the bytes `before` the credential ID in authenticator data
/// say that the device made a credential for `relying_party` with its
/// user present and verified, with an ID of `length` bytes and no
/// extension.
fn made_for(before: &[u8], relying_party: &str, length: usize) -> bool {
    let (party, rest) = before.split_at(32);
    let stated = usize::from(u16::from_be_bytes([rest[21], rest[22]]));
    party == Sha256::digest(relying_party).as_slice()
        && rest[0] & JUDGED == REQUIRED
        && stated == length
}

/// The public key that the authenticator data `data` attests for the
/// credential ID `credential`, when the device made it for
/// `relying_party` with its user present and verified, and `data` holds
/// that credential and nothing more.
fn attested_key(data: &[u8], credential: &[u8], relying_party: &str) -> Option<PublicKey> {
    let (before, rest) = data.split_at_checked(BEFORE_CREDENTIAL)?;
    let sound = made_for(before, relying_party, credential.len());
    let key = rest.strip_prefix(credential).filter(|_| sound)?;
    es256(key)
}

/// The key that `bytes` are: one CBOR item with nothing after it, which
/// is a COSE key of exactly the key type EC2, the algorithm ES256, the
/// curve P-256 and two coordinates of 32 bytes, in that order, which are
/// a point of the curve.
fn es256(bytes: &[u8]) -> Option<PublicKey> {
    let mut rest = bytes;
    let item: Cbor = ciborium::from_reader(&mut rest).ok()?;
    let key = CoseKey::from_cbor_value(item).ok()?;
    point(&key).filter(|_| rest.is_empty())
}

/// The coordinate that `key` holds under `label`: 32 bytes.
fn coordinate(key: &CoseKey, label: iana::Ec2KeyParameter) -> Option<[u8; 32]> {
    let named = |(named, _): &&(Label, Cbor)| *named == Label::Int(label as i64);
    let (_, value) = key.params.iter().find(named)?;
    <[u8; 32]>::try_from(value.as_bytes()?.as_slice()).ok()
}

/// The point of P-256 that `key` names, when `key` is an ES256 public
/// key and holds nothing else.
fn point(key: &CoseKey) -> Option<PublicKey> {
    let x = coordinate(key, iana::Ec2KeyParameter::X)?;
    let y = coordinate(key, iana::Ec2KeyParameter::Y)?;
    let exact = CoseKeyBuilder::new_ec2_pub_key(iana::EllipticCurve::P_256, x.into(), y.into())
        .algorithm(iana::Algorithm::ES256)
        .build();
    PublicKey::at(&x, &y).filter(|_| *key == exact)
}

#[cfg(test)]
pub(crate) mod tests {
    // WSIGN-10 of the web monitor acceptance documents, at Contract: what
    // is kept as a passkey and what is refused. Each expectation is
    // written from the web view protocol's Adding a passkey and from Web
    // Authentication's registration, and each passkey is made by the
    // browser stand-in's own device (`climon2_test_term::browser_passkey`),
    // which shares nothing with the code above.
    use super::*;
    use crate::key::tests::{BASE_POINT, bytes as hex};
    use climon2_test_term::browser_passkey::{
        self as device, ATTESTED, BACKED_UP, BACKUP_ELIGIBLE, Created, Device, EXTENSIONS, PRESENT,
        VERIFIED,
    };

    pub(crate) const HERE: &str = "http://localhost:7280";
    pub(crate) const CHALLENGE: [u8; CHALLENGE_BYTES] = [7; CHALLENGE_BYTES];
    const ASKED: Asked<'static> = Asked {
        challenge: &CHALLENGE,
        address: HERE,
    };
    /// The flags of a synced passkey whose device verified its user.
    const FLAGS: u8 = PRESENT | VERIFIED | BACKUP_ELIGIBLE | BACKED_UP | ATTESTED;

    /// A passkey of a device that verifies its user, made for [`ASKED`].
    pub(crate) fn made() -> Created {
        let device = Device {
            verifies_user: true,
        };
        device.create(&CHALLENGE, HERE)
    }

    fn text(bytes: &[u8]) -> String {
        URL_SAFE_NO_PAD.encode(bytes)
    }

    /// What is kept of `created` when it was asked for with `asked`.
    fn kept_for(created: &Created, asked: Asked<'_>) -> Option<(Vec<u8>, PublicKey)> {
        let [credential, client_data, attestation] = [
            &created.credential,
            &created.client_data,
            &created.attestation,
        ]
        .map(|bytes| text(bytes));
        let sent = Sent {
            credential: &credential,
            client_data: &client_data,
            attestation: &attestation,
        };
        attested(sent, asked)
    }

    fn kept(created: &Created) -> Option<(Vec<u8>, PublicKey)> {
        kept_for(created, ASKED)
    }

    /// `created` with the authenticator data and the COSE key that `change`
    /// makes of its own, which a device made for `localhost` with
    /// [`FLAGS`].
    fn with_data(created: &Created, change: impl FnOnce(&mut Vec<u8>, &mut Vec<u8>)) -> Created {
        let mut key = device::cose_key(&created.public);
        let mut data = device::authenticator_data("localhost", FLAGS, &created.credential, &[]);
        change(&mut data, &mut key);
        data.extend(key);
        Created {
            attestation: device::attestation_object(&data),
            ..created.clone()
        }
    }

    /// `created` with `flags` in its authenticator data.
    fn flagged(created: &Created, flags: u8) -> Created {
        with_data(created, |data, _| data[32] = flags)
    }

    /// `created` with the COSE key `key`.
    fn keyed(created: &Created, key: &[u8]) -> Created {
        with_data(created, |_, own| *own = key.to_vec())
    }

    /// `created` with the client data `client`.
    fn said(created: &Created, client: &str) -> Created {
        Created {
            client_data: client.as_bytes().to_vec(),
            ..created.clone()
        }
    }

    /// The client data of a passkey made for [`ASKED`], with `rest` after
    /// its three members.
    fn client(rest: &str) -> String {
        let challenge = text(&CHALLENGE);
        format!(
            "{{\"type\":\"webauthn.create\",\"challenge\":\"{challenge}\",\"origin\":\"{HERE}\"{rest}}}"
        )
    }

    /// WSIGN-10 (P10, W9): the passkey of a device that verified its user,
    /// made for the challenge and the address, is kept: its credential ID
    /// and its public key, whether or not it is synced.
    #[test]
    fn wsign_10_a_passkey_whose_device_verified_its_user_is_kept() {
        let made = made();
        let (credential, key) = kept(&made).expect("kept");
        assert_eq!(credential, made.credential);
        assert_eq!(key.bytes().to_vec(), made.public);
        // The same passkey laid out again here is the same.
        assert_eq!(
            kept(&with_data(&made, |_, _| {})).map(|kept| kept.1),
            Some(key)
        );
        let unsynced = flagged(&made, PRESENT | VERIFIED | ATTESTED);
        assert_eq!(kept(&unsynced).map(|kept| kept.1), Some(key));
        // An address without a port, and one with a path of names.
        for address in ["https://buildbox.example.net", "https://localhost"] {
            let device = Device {
                verifies_user: true,
            };
            let made = device.create(&CHALLENGE, address);
            let asked = Asked { address, ..ASKED };
            assert!(kept_for(&made, asked).is_some(), "{address}");
            assert!(kept(&made).is_none(), "{address} is not {HERE}");
        }
    }

    /// WSIGN-10 (P10, W9): a passkey whose device did not verify its user
    /// is refused, and so is one whose device does not say that its user
    /// was present, that a credential follows, or says that extensions do.
    #[test]
    fn wsign_10_a_passkey_whose_device_did_not_verify_its_user_is_refused() {
        let device = Device {
            verifies_user: false,
        };
        assert_eq!(kept(&device.create(&CHALLENGE, HERE)), None);
        let made = made();
        for (name, flags) in [
            ("not verified", FLAGS & !VERIFIED),
            ("not present", FLAGS & !PRESENT),
            ("no credential", FLAGS & !ATTESTED),
            ("extensions", FLAGS | EXTENSIONS),
            ("nothing", 0),
            ("verified alone", VERIFIED),
        ] {
            assert_eq!(kept(&flagged(&made, flags)), None, "{name}");
        }
        // Extensions that are there are refused too.
        let extended = with_data(&made, |data, key| {
            data[32] = FLAGS | EXTENSIONS;
            key.push(0xa0);
        });
        assert_eq!(kept(&extended), None);
    }

    /// A passkey made for another challenge, at another address or for
    /// another relying party is refused.
    #[test]
    fn a_passkey_made_for_another_challenge_or_address_is_refused() {
        let made = made();
        let mut other = CHALLENGE;
        other[31] ^= 1;
        let asked = Asked {
            challenge: &other,
            ..ASKED
        };
        assert_eq!(kept_for(&made, asked), None, "another challenge");
        for address in [
            "http://localhost:7281",
            "https://localhost:7280",
            "http://localhost",
            "http://localhost:7280/",
            "http://LOCALHOST:7280",
            "http://example.net:7280",
            "localhost:7280",
            "",
        ] {
            let asked = Asked { address, ..ASKED };
            assert_eq!(kept_for(&made, asked), None, "{address}");
        }
        // The browser names the address, and the device another host.
        let elsewhere = with_data(&made, |data, _| {
            let hash = device::authenticator_data("example.net", FLAGS, &[], &[]);
            data[..32].copy_from_slice(&hash[..32]);
        });
        assert_eq!(kept(&elsewhere), None);
        // An address with no port names its whole host.
        let asked = Asked {
            address: "http://localhost.example.net",
            ..ASKED
        };
        let there = said(
            &made,
            &client("").replace(HERE, "http://localhost.example.net"),
        );
        assert_eq!(kept_for(&there, asked), None);
    }

    /// The client data must be one JSON object that says a passkey was
    /// made, for the challenge and the address, in a page of its own. It
    /// may say more.
    #[test]
    fn the_client_data_must_say_that_a_passkey_was_made_here() {
        let made = made();
        for accepted in [
            client(""),
            client(",\"crossOrigin\":false"),
            client(",\"other_keys_can_be_added_here\":\"do not compare\""),
            client(",\"crossOrigin\":false,\"more\":{\"type\":1,\"type\":2}"),
        ] {
            assert!(kept(&said(&made, &accepted)).is_some(), "{accepted}");
        }
        let good = client("");
        let challenge = text(&CHALLENGE);
        for refused in [
            good.replace("webauthn.create", "webauthn.get"),
            good.replace("webauthn.create", "webauthn.create "),
            good.replace(&challenge, &text(&[8; 32])),
            good.replace(&challenge, &format!("{challenge}=")),
            good.replace(&challenge, &challenge[..42]),
            good.replace(HERE, "http://localhost:7281"),
            good.replace(HERE, "https://localhost:7280"),
            good.replace("\"type\":\"webauthn.create\",", ""),
            good.replace(&format!("\"challenge\":\"{challenge}\","), ""),
            good.replace(&format!(",\"origin\":\"{HERE}\""), ""),
            good.replace("\"webauthn.create\"", "1"),
            client(",\"crossOrigin\":true"),
            client(",\"crossOrigin\":null"),
            client(",\"crossOrigin\":\"false\""),
            client(",\"type\":\"webauthn.create\""),
            client(",\"origin\":\"http://localhost:7281\""),
            format!("[{good}]"),
            format!("{good}{good}"),
            good[..good.len() - 1].to_owned(),
            String::new(),
        ] {
            assert_eq!(kept(&said(&made, &refused)), None, "{refused}");
        }
        let not_text = Created {
            client_data: vec![0xff, 0xfe],
            ..made
        };
        assert_eq!(kept(&not_text), None);
    }

    /// The three parts are base64url without padding, and nothing else.
    #[test]
    fn each_part_is_base64url_without_padding() {
        let made = made();
        let good = [&made.credential, &made.client_data, &made.attestation].map(|part| text(part));
        let sent = |parts: &[String; 3]| {
            let sent = Sent {
                credential: &parts[0],
                client_data: &parts[1],
                attestation: &parts[2],
            };
            attested(sent, ASKED)
        };
        assert!(sent(&good).is_some());
        for part in 0..3 {
            for spoil in [
                |text: &str| format!("{text}="),
                |text: &str| format!("{text}!"),
                |text: &str| format!(" {text}"),
                |text: &str| text.replace(['-', '_'], "+"),
                |_: &str| String::new(),
            ] {
                let mut parts = good.clone();
                parts[part] = spoil(&good[part]);
                if parts[part] != good[part] {
                    assert_eq!(sent(&parts), None, "part {part}: {}", parts[part]);
                }
            }
        }
        // The attestation object's text has one of the two characters.
        assert!(good[2].contains(['-', '_']), "{}", good[2]);
    }

    /// The credential ID is the one the device attests, of 1 to 1,023
    /// bytes.
    #[test]
    fn the_credential_id_is_the_devices_and_of_1_to_1023_bytes() {
        let made = made();
        let other = Created {
            credential: vec![1; 16],
            ..made.clone()
        };
        assert_eq!(kept(&other), None, "another than the device's");
        let sized = |length: usize| {
            let created = Created {
                credential: vec![5; length],
                ..made.clone()
            };
            with_data(&created, |_, _| {})
        };
        assert_eq!(kept(&sized(0)), None);
        for length in [1, 16, 255, 256, 1023] {
            let kept = kept(&sized(length)).expect("kept");
            assert_eq!(kept.0, vec![5; length]);
        }
        assert_eq!(kept(&sized(1024)), None);
        // One byte more or less than the device's length says.
        for change in [1_u8, 0xff] {
            let off = with_data(&made, |data, _| data[54] = data[54].wrapping_add(change));
            assert_eq!(kept(&off), None, "{change}");
        }
        let long = with_data(&made, |data, _| data[53] = 1);
        assert_eq!(kept(&long), None, "a length past the end");
    }

    /// The attestation object is one CBOR map of `fmt`, `attStmt` and
    /// `authData` that attests nothing, with nothing after it.
    #[test]
    fn the_attestation_object_attests_nothing_and_has_nothing_after_it() {
        let made = made();
        let good = &made.attestation;
        let data = &good[good.len() - 148..];
        let head = &good[..good.len() - 148];
        assert_eq!(
            head,
            b"\xa3\x63fmt\x64none\x67attStmt\xa0\x68authData\x58\x94"
        );
        let object = |bytes: Vec<u8>| Created {
            attestation: bytes,
            ..made.clone()
        };
        // In another order it is the same object.
        let reordered = [
            b"\xa3\x68authData\x58\x94",
            data,
            b"\x67attStmt\xa0\x63fmt\x64none",
        ];
        assert!(kept(&object(reordered.concat())).is_some());
        let with_head = |head: &[u8]| object([head, data].concat());
        for (name, refused) in [
            ("a byte after it", object([&good[..], &[0]].concat())),
            ("a second object", object([&good[..], &good[..]].concat())),
            ("cut short", object(good[..good.len() - 1].to_vec())),
            ("nothing", object(Vec::new())),
            ("no map", object(device::byte_string(data))),
            (
                "another format",
                with_head(b"\xa3\x63fmt\x66packed\x67attStmt\xa0\x68authData\x58\x94"),
            ),
            (
                "a format that is no text",
                with_head(b"\xa3\x63fmt\x44none\x67attStmt\xa0\x68authData\x58\x94"),
            ),
            (
                "a statement",
                with_head(b"\xa3\x63fmt\x64none\x67attStmt\xa1\x01\x02\x68authData\x58\x94"),
            ),
            (
                "a statement that is no map",
                with_head(b"\xa3\x63fmt\x64none\x67attStmt\x80\x68authData\x58\x94"),
            ),
            (
                "no format",
                with_head(b"\xa2\x67attStmt\xa0\x68authData\x58\x94"),
            ),
            (
                "no statement",
                with_head(b"\xa2\x63fmt\x64none\x68authData\x58\x94"),
            ),
            (
                "no data",
                object(b"\xa2\x63fmt\x64none\x67attStmt\xa0".to_vec()),
            ),
            (
                "one more member",
                with_head(b"\xa4\x61x\x01\x63fmt\x64none\x67attStmt\xa0\x68authData\x58\x94"),
            ),
            (
                "data that is text",
                object(b"\xa3\x63fmt\x64none\x67attStmt\xa0\x68authData\x64none".to_vec()),
            ),
        ] {
            assert_eq!(kept(&refused), None, "{name}");
        }
    }

    /// The authenticator data holds the credential and its key whole, and
    /// nothing after the key.
    #[test]
    fn the_authenticator_data_holds_one_credential_and_nothing_more() {
        let made = made();
        let whole = with_data(&made, |_, _| {});
        assert!(kept(&whole).is_some());
        let after = with_data(&made, |_, key| key.push(0));
        assert_eq!(kept(&after), None, "a byte after the key");
        let twice = with_data(&made, |_, key| key.extend(key.clone()));
        assert_eq!(kept(&twice), None, "a second key");
        // Cut anywhere, it is no passkey: before the credential, in it,
        // and in the key.
        let full = device::authenticator_data(
            "localhost",
            FLAGS,
            &made.credential,
            &device::cose_key(&made.public),
        );
        for length in [0, 1, 32, 36, 37, 54, 55, 56, 70, 71, 72, 147] {
            let cut = Created {
                attestation: device::attestation_object(&full[..length]),
                ..made.clone()
            };
            assert_eq!(kept(&cut), None, "{length} bytes");
        }
    }

    /// The key is an ES256 key and no other: a COSE key of the key type
    /// EC2, the algorithm ES256 and the curve P-256, with two coordinates
    /// of 32 bytes that are a point of the curve, and nothing else.
    #[test]
    fn the_key_is_an_es256_key_and_no_other() {
        let made = made();
        let good = device::cose_key(&made.public);
        let (x, y) = (&made.public[1..33], &made.public[33..]);
        let coordinates = [&[0x21][..], &good[8..42], &[0x22], &good[43..]].concat();
        assert_eq!(
            good,
            [&[0xa5, 1, 2, 3, 0x26, 0x20, 1][..], &coordinates].concat()
        );
        let with_head = |head: &[u8]| [head, &coordinates].concat();
        let base = hex(BASE_POINT);
        let mut off_curve = made.public.clone();
        off_curve[64] ^= 1;
        for (name, key) in [
            // ES384, EdDSA and RS256 are other algorithms.
            ("ES384", with_head(&[0xa5, 1, 2, 3, 0x38, 0x22, 0x20, 1])),
            ("EdDSA", with_head(&[0xa5, 1, 2, 3, 0x27, 0x20, 1])),
            ("RS256", with_head(&[0xa5, 1, 2, 3, 0x39, 1, 0, 0x20, 1])),
            ("no algorithm", with_head(&[0xa4, 1, 2, 0x20, 1])),
            (
                "the key type OKP",
                with_head(&[0xa5, 1, 1, 3, 0x26, 0x20, 1]),
            ),
            ("no key type", with_head(&[0xa4, 3, 0x26, 0x20, 1])),
            (
                "the curve P-384",
                with_head(&[0xa5, 1, 2, 3, 0x26, 0x20, 2]),
            ),
            ("no curve", with_head(&[0xa4, 1, 2, 3, 0x26])),
            (
                "a key ID",
                with_head(&[0xa6, 1, 2, 2, 0x41, 9, 3, 0x26, 0x20, 1]),
            ),
            (
                "an operation",
                with_head(&[0xa6, 1, 2, 3, 0x26, 4, 0x81, 2, 0x20, 1]),
            ),
            (
                "a private part",
                [
                    &[0xa6, 1, 2, 3, 0x26, 0x20, 1][..],
                    &coordinates,
                    &[0x23, 0x41, 1],
                ]
                .concat(),
            ),
            (
                "a member twice",
                [&[0xa6, 1, 2, 3, 0x26, 0x20, 1, 0x20, 1][..], &coordinates].concat(),
            ),
            (
                "the coordinates in the other order",
                [
                    &[0xa5, 1, 2, 3, 0x26, 0x20, 1, 0x22][..],
                    &good[43..],
                    &[0x21],
                    &good[8..42],
                ]
                .concat(),
            ),
            (
                "no y",
                [
                    &[0xa4, 1, 2, 3, 0x26, 0x20, 1, 0x21][..],
                    &device::byte_string(x),
                ]
                .concat(),
            ),
            (
                "no x",
                [
                    &[0xa4, 1, 2, 3, 0x26, 0x20, 1, 0x22][..],
                    &device::byte_string(y),
                ]
                .concat(),
            ),
            (
                "a y that is a sign",
                [
                    &[0xa5, 1, 2, 3, 0x26, 0x20, 1, 0x21][..],
                    &device::byte_string(x),
                    &[0x22, 0xf5],
                ]
                .concat(),
            ),
            (
                "an x of 31 bytes",
                [
                    &[0xa5, 1, 2, 3, 0x26, 0x20, 1, 0x21][..],
                    &device::byte_string(&x[1..]),
                    &[0x22],
                    &device::byte_string(y),
                ]
                .concat(),
            ),
            (
                "a y of 33 bytes",
                [
                    &[0xa5, 1, 2, 3, 0x26, 0x20, 1, 0x21][..],
                    &device::byte_string(x),
                    &[0x22],
                    &device::byte_string(&[y, &[0]].concat()),
                ]
                .concat(),
            ),
            ("a point off the curve", device::cose_key(&off_curve)),
            ("no map", device::byte_string(&made.public)),
            ("nothing", Vec::new()),
        ] {
            assert_eq!(kept(&keyed(&made, &key)), None, "{name}");
        }
        // Another point of the curve is another key.
        let other = keyed(&made, &device::cose_key(&base));
        let (_, key) = kept(&other).expect("a key");
        assert_eq!(key.bytes().to_vec(), base);
    }

    /// The relying party is the address's host name, without its scheme
    /// and its port.
    #[test]
    fn the_relying_party_is_the_host_name_of_the_address() {
        for (address, party) in [
            (HERE, Some("localhost")),
            ("http://localhost", Some("localhost")),
            ("https://buildbox.example.net", Some("buildbox.example.net")),
            (
                "https://buildbox.example.net:8443",
                Some("buildbox.example.net"),
            ),
            ("http://[::1]:7280", Some("[::1]")),
            ("http://[::1]", Some("[::1]")),
            ("localhost:7280", None),
            ("", None),
        ] {
            assert_eq!(relying_party(address), party, "{address}");
        }
    }
}
