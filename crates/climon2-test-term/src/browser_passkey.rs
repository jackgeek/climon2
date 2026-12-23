//! A browser stand-in's passkey device (spec #1300, WSIGN-10, WSIGN-11
//! and WLIM-03): what a browser returns when its page asks the device for
//! a new passkey, and when it asks the device to use one, made here as a
//! device and a browser make it.
//!
//! Everything here is written from the web view protocol's sign-in page,
//! from Web Authentication Level 3 (the client data, the authenticator
//! data, the attestation object of a registration and the signature of an
//! assertion), from RFC 8949 (CBOR) and from RFC 9053 (the COSE key of
//! ES256), and from nothing in the web monitor. The CBOR and the
//! signature's encoding are written out byte by byte, with no library,
//! so a mistake in the web monitor's reading is not repeated here. Each
//! part is its own function, so a test can make one part wrong and leave
//! the rest as a device makes it.
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use p256::{
    ecdsa::{Signature, SigningKey, signature::Signer as _},
    elliptic_curve::Generate as _,
};
use sha2_current::{Digest as _, Sha256};

/// The flags of authenticator data (Web Authentication, section 6.1): the
/// user was present, the user was verified, the passkey may be backed up
/// and is, and the data of a new credential follows.
pub const PRESENT: u8 = 0x01;
pub const VERIFIED: u8 = 0x04;
pub const BACKUP_ELIGIBLE: u8 = 0x08;
pub const BACKED_UP: u8 = 0x10;
pub const ATTESTED: u8 = 0x40;
pub const EXTENSIONS: u8 = 0x80;

/// A device that makes passkeys: a phone's or a password manager's.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Device {
    /// Whether it checks who uses it, by a fingerprint for example, before
    /// it makes or uses a passkey.
    pub verifies_user: bool,
}

/// What a browser returns to its page for a passkey that was just made.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Created {
    /// The credential ID.
    pub credential: Vec<u8>,
    /// The client data: JSON, as the browser wrote it.
    pub client_data: Vec<u8>,
    /// The attestation object: CBOR.
    pub attestation: Vec<u8>,
    /// The passkey's public key, as the 65 bytes of an uncompressed point.
    pub public: Vec<u8>,
    /// The passkey's private key, 32 bytes, which never leaves a real
    /// device: the stand-in signs with it when the passkey is used.
    pub private: Vec<u8>,
}

/// What a browser returns to its page for a passkey that was just used.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Used {
    /// The credential ID of the passkey.
    pub credential: Vec<u8>,
    /// The client data: JSON, as the browser wrote it.
    pub client_data: Vec<u8>,
    /// The authenticator data: 37 bytes.
    pub authenticator_data: Vec<u8>,
    /// The device's signature, as a device encodes one.
    pub signature: Vec<u8>,
}

impl Device {
    /// Makes a passkey for the page at `origin`, such as
    /// `http://localhost:7280`, that gave `challenge`: a new key, synced
    /// as a password manager's is, with no attestation.
    ///
    /// # Panics
    ///
    /// When the system gives no key.
    #[must_use]
    pub fn create(self, challenge: &[u8], origin: &str) -> Created {
        let key = SigningKey::try_generate().expect("a new key");
        // The blanket check looks for it wherever the run wrote.
        crate::blanket::key(&key.to_bytes());
        let public = key.verifying_key().to_sec1_point(false).as_bytes().to_vec();
        // Any bytes of the device's choosing: here 16 of a hash of the key.
        let credential = Sha256::digest(&public)[..16].to_vec();
        let verified = if self.verifies_user { VERIFIED } else { 0 };
        let flags = PRESENT | verified | BACKUP_ELIGIBLE | BACKED_UP | ATTESTED;
        let data = authenticator_data(
            relying_party(origin),
            flags,
            &credential,
            &cose_key(&public),
        );
        Created {
            client_data: client_data("webauthn.create", challenge, origin),
            attestation: attestation_object(&data),
            credential,
            public,
            private: key.to_bytes().to_vec(),
        }
    }

    /// Uses `passkey` for the page at `origin` that gave `challenge`:
    /// the device says whether it verified its user, and signs.
    #[must_use]
    pub fn uses(self, passkey: &Created, challenge: &[u8], origin: &str) -> Used {
        let verified = if self.verifies_user { VERIFIED } else { 0 };
        let flags = PRESENT | verified | BACKUP_ELIGIBLE | BACKED_UP;
        let client_data = client_data("webauthn.get", challenge, origin);
        let authenticator_data = assertion_data(relying_party(origin), flags);
        Used {
            signature: signature(&passkey.private, &authenticator_data, &client_data),
            credential: passkey.credential.clone(),
            client_data,
            authenticator_data,
        }
    }
}

impl Used {
    /// The body of the `POST /passkey` that pairs the browser whose
    /// public key is `key`, base64url text, under `name`.
    #[must_use]
    pub fn request(&self, key: &str, name: &str) -> serde_json::Value {
        serde_json::json!({
            "key": key,
            "name": name,
            "credential": URL_SAFE_NO_PAD.encode(&self.credential),
            "client_data": URL_SAFE_NO_PAD.encode(&self.client_data),
            "authenticator_data": URL_SAFE_NO_PAD.encode(&self.authenticator_data),
            "signature": URL_SAFE_NO_PAD.encode(&self.signature),
        })
    }
}

/// Authenticator data of a passkey that is used, for the relying party
/// `relying_party` with `flags` (Web Authentication, section 6.1): the
/// hash of the relying party, the flags and a zero counter, 37 bytes.
#[must_use]
pub fn assertion_data(relying_party: &str, flags: u8) -> Vec<u8> {
    [&Sha256::digest(relying_party)[..], &[flags], &[0; 4]].concat()
}

/// `r` and `s`, 32 bytes each, as a device encodes a signature (Web
/// Authentication, section 6.5.5): an ASN.1 DER sequence of two
/// integers, each without leading zero bytes and with one zero byte
/// before a first bit that is set.
///
/// # Panics
///
/// When `raw` is not 64 bytes.
#[must_use]
pub fn encoded(raw: &[u8]) -> Vec<u8> {
    assert_eq!(raw.len(), 64, "r and s");
    let integer = |number: &[u8]| {
        let zeros = number.iter().take_while(|byte| **byte == 0).count();
        let number = &number[zeros.min(number.len() - 1)..];
        let sign: &[u8] = if number[0] >= 0x80 { &[0] } else { &[] };
        let length = u8::try_from(sign.len() + number.len()).expect("33 bytes at most");
        [&[0x02, length][..], sign, number].concat()
    };
    let both = [integer(&raw[..32]), integer(&raw[32..])].concat();
    let length = u8::try_from(both.len()).expect("70 bytes at most");
    [&[0x30, length][..], &both].concat()
}

/// The signature of the passkey whose private key is `private` over
/// `authenticator_data` and the SHA-256 of `client_data` (Web
/// Authentication, section 6.3.3), as a device encodes it.
///
/// # Panics
///
/// When `private` is no private key.
#[must_use]
pub fn signature(private: &[u8], authenticator_data: &[u8], client_data: &[u8]) -> Vec<u8> {
    let key = SigningKey::from_slice(private).expect("a private key");
    let signed = [authenticator_data, &Sha256::digest(client_data)[..]].concat();
    let signature: Signature = key.sign(&signed);
    encoded(&signature.to_bytes())
}

/// The ID that names the passkey with the public key `public` in lists
/// and records (web view protocol, the passkey ID): the first 8
/// hexadecimal digits of SHA-256 of the label, a zero byte and the key.
#[must_use]
pub fn passkey_id(public: &[u8]) -> String {
    let hash = Sha256::digest([b"climon2 web passkey ID\0", public].concat());
    hash[..4].iter().map(|byte| format!("{byte:02x}")).collect()
}

impl Created {
    /// The ID that names this passkey in lists and records.
    #[must_use]
    pub fn passkey_id(&self) -> String {
        passkey_id(&self.public)
    }

    /// The `passkey_add` request with the number `id` that names the
    /// passkey `name`.
    #[must_use]
    pub fn request(&self, id: u64, name: &str) -> serde_json::Value {
        serde_json::json!({
            "type": "passkey_add",
            "id": id,
            "name": name,
            "credential": URL_SAFE_NO_PAD.encode(&self.credential),
            "client_data": URL_SAFE_NO_PAD.encode(&self.client_data),
            "attestation": URL_SAFE_NO_PAD.encode(&self.attestation),
        })
    }
}

/// The relying party of a page at `origin`: its host name, without the
/// scheme and the port.
///
/// # Panics
///
/// When `origin` has no scheme.
#[must_use]
pub fn relying_party(origin: &str) -> &str {
    let (_, host) = origin.split_once("://").expect("a scheme");
    match host.rsplit_once(':') {
        Some((name, port)) if port.bytes().all(|byte| byte.is_ascii_digit()) => name,
        _ => host,
    }
}

/// The client data a browser writes for a ceremony of `kind`
/// (`webauthn.create` when a passkey is made) with `challenge` at
/// `origin`.
#[must_use]
pub fn client_data(kind: &str, challenge: &[u8], origin: &str) -> Vec<u8> {
    let challenge = URL_SAFE_NO_PAD.encode(challenge);
    format!(
        "{{\"type\":\"{kind}\",\"challenge\":\"{challenge}\",\"origin\":\"{origin}\",\
         \"crossOrigin\":false}}"
    )
    .into_bytes()
}

/// The head of a CBOR item of the major type `major` with the length or
/// value `count` (RFC 8949, section 3).
fn head(major: u8, count: usize) -> Vec<u8> {
    let major = major << 5;
    match count {
        0..24 => vec![major | count as u8],
        24..256 => vec![major | 24, count as u8],
        _ => {
            let count = u16::try_from(count).expect("a short item");
            [&[major | 25][..], &count.to_be_bytes()].concat()
        }
    }
}

/// A CBOR byte string that holds `bytes`.
#[must_use]
pub fn byte_string(bytes: &[u8]) -> Vec<u8> {
    [head(2, bytes.len()).as_slice(), bytes].concat()
}

/// A CBOR text string that holds `text`.
fn text_string(text: &str) -> Vec<u8> {
    [head(3, text.len()).as_slice(), text.as_bytes()].concat()
}

/// The COSE key of the ES256 public key `public`, the 65 bytes of an
/// uncompressed point (RFC 9053, section 7.1): a map of the key type EC2,
/// the algorithm ES256, the curve P-256 and the two coordinates.
///
/// # Panics
///
/// When `public` is not 65 bytes.
#[must_use]
pub fn cose_key(public: &[u8]) -> Vec<u8> {
    assert_eq!(public.len(), 65, "an uncompressed point");
    let (x, y) = public[1..].split_at(32);
    [
        // A map of five: 1 (kty) is 2 (EC2), 3 (alg) is -7 (ES256), -1
        // (crv) is 1 (P-256), then -2 (x) and -3 (y).
        &[0xa5, 0x01, 0x02, 0x03, 0x26, 0x20, 0x01, 0x21][..],
        &byte_string(x),
        &[0x22],
        &byte_string(y),
    ]
    .concat()
}

/// Authenticator data for the relying party `relying_party` with `flags`,
/// that attests the credential `credential` with the public key
/// `cose_key` (Web Authentication, sections 6.1 and 6.5.1). The signature
/// counter and the device's model are zero, as a synced passkey's are.
///
/// # Panics
///
/// When `credential` is longer than a length of two bytes says.
#[must_use]
pub fn authenticator_data(
    relying_party: &str,
    flags: u8,
    credential: &[u8],
    cose_key: &[u8],
) -> Vec<u8> {
    let length = u16::try_from(credential.len()).expect("a short credential ID");
    [
        &Sha256::digest(relying_party)[..],
        &[flags],
        &[0; 4],
        &[0; 16],
        &length.to_be_bytes(),
        credential,
        cose_key,
    ]
    .concat()
}

/// The attestation object that holds `authenticator_data` and attests
/// nothing about the device (Web Authentication, section 8.7): a map of
/// `fmt`, which is `none`, `attStmt`, an empty map, and `authData`.
#[must_use]
pub fn attestation_object(authenticator_data: &[u8]) -> Vec<u8> {
    [
        &[0xa3][..],
        &text_string("fmt"),
        &text_string("none"),
        &text_string("attStmt"),
        &[0xa0],
        &text_string("authData"),
        &byte_string(authenticator_data),
    ]
    .concat()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RFC 8949, appendix A: the heads of items of each length, and the
    /// strings of its examples.
    #[test]
    fn items_are_written_as_rfc_8949_writes_them() {
        assert_eq!(byte_string(&[]), [0x40]);
        assert_eq!(byte_string(&[1, 2, 3, 4]), [0x44, 1, 2, 3, 4]);
        assert_eq!(text_string("a"), [0x61, 0x61]);
        assert_eq!(text_string("IETF"), [0x64, 0x49, 0x45, 0x54, 0x46]);
        assert_eq!(head(0, 23), [0x17]);
        assert_eq!(head(0, 24), [0x18, 0x18]);
        assert_eq!(head(0, 255), [0x18, 0xff]);
        assert_eq!(head(0, 256), [0x19, 0x01, 0x00]);
        assert_eq!(head(0, 1000), [0x19, 0x03, 0xe8]);
        assert_eq!(byte_string(&[7; 24])[..2], [0x58, 24]);
        assert_eq!(byte_string(&[7; 300])[..3], [0x59, 0x01, 0x2c]);
    }

    /// The passkey ID of the curve's base point, computed with sha256sum.
    #[test]
    fn the_passkey_id_is_8_digits_of_the_agreed_hash() {
        let base = "046b17d1f2e12c4247f8bce6e563a440f277037d812deb33a0f4a13945d898c296\
                    4fe342e2fe1a7f9b8ee7eb4a7c0f9e162bce33576b315ececbb6406837bf51f5";
        let digit = |at: usize| u8::from_str_radix(&base[at..at + 2], 16).unwrap();
        let public: Vec<u8> = (0..base.len()).step_by(2).map(digit).collect();
        assert_eq!(passkey_id(&public), "69061b90");
    }

    /// The relying party is the page's host name alone.
    #[test]
    fn the_relying_party_is_the_host_name() {
        assert_eq!(relying_party("http://localhost:7280"), "localhost");
        assert_eq!(
            relying_party("https://buildbox.example.net"),
            "buildbox.example.net"
        );
    }

    /// A device's passkey is laid out as Web Authentication has it: the
    /// hash of the relying party, the flags, a zero counter, a zero model,
    /// the credential ID with its length and the key, inside an
    /// attestation object of the format `none`.
    #[test]
    fn a_passkey_is_laid_out_as_web_authentication_has_it() {
        let device = Device {
            verifies_user: true,
        };
        let made = device.create(&[9; 32], "http://localhost:7280");
        assert_eq!(made.credential.len(), 16);
        assert_eq!((made.public.len(), made.public[0]), (65, 4));
        let challenge = URL_SAFE_NO_PAD.encode([9; 32]);
        let client = format!(
            "{{\"type\":\"webauthn.create\",\"challenge\":\"{challenge}\",\
             \"origin\":\"http://localhost:7280\",\"crossOrigin\":false}}"
        );
        assert_eq!(made.client_data, client.as_bytes());
        // The key: 10 bytes of labels and heads around two coordinates.
        let key = cose_key(&made.public);
        assert_eq!(key.len(), 77);
        assert_eq!(key[..10], [0xa5, 1, 2, 3, 0x26, 0x20, 1, 0x21, 0x58, 32]);
        assert_eq!(key[10..42], made.public[1..33]);
        assert_eq!(key[42..45], [0x22, 0x58, 32]);
        assert_eq!(key[45..], made.public[33..]);
        let data = authenticator_data("localhost", 0x5d, &made.credential, &key);
        assert_eq!(data.len(), 37 + 16 + 2 + 16 + 77);
        // SHA-256 of "localhost", which any tool gives.
        let hash = "49960de5880e8c687434170f6476605b8fe4aeb9a28632c7995cf3ba831d9763";
        let hex: String = data[..32]
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        assert_eq!(hex, hash);
        assert_eq!(data[32], 0x5d);
        assert_eq!(data[33..53], [0; 20]);
        assert_eq!(data[53..55], [0, 16]);
        assert_eq!(data[55..71], made.credential[..]);
        assert_eq!(data[71..], key[..]);
        let mut object = vec![0xa3, 0x63];
        object.extend(b"fmt\x64none\x67attStmt\xa0\x68authData\x58\x94");
        object.extend(&data);
        assert_eq!(made.attestation, object);
        // A device that does not verify its user says so, and no more.
        let unverified = Device {
            verifies_user: false,
        }
        .create(&[9; 32], "http://localhost:7280");
        assert_eq!(unverified.attestation[object.len() - data.len() + 32], 0x59);
        assert_ne!(
            unverified.credential, made.credential,
            "a new key each time"
        );
        let request = made.request(4, "Phone");
        assert_eq!(request["type"], "passkey_add");
        assert_eq!(request["id"], 4);
        assert_eq!(request["name"], "Phone");
        assert_eq!(
            request["credential"],
            URL_SAFE_NO_PAD.encode(&made.credential)
        );
        assert_eq!(request["client_data"], URL_SAFE_NO_PAD.encode(client));
        assert_eq!(request["attestation"], URL_SAFE_NO_PAD.encode(&object));
        assert_eq!(request.as_object().unwrap().len(), 6);
    }

    /// A signature is encoded as ASN.1 DER has two integers: RFC 6979's
    /// worked example for P-256 (appendix A.2.5), whose `r` and `s` both
    /// have their first bit set, and numbers with leading zero bytes.
    #[test]
    fn a_signature_is_encoded_as_two_integers_of_one_sequence() {
        let digit = |hex: &str, at: usize| u8::from_str_radix(&hex[at..at + 2], 16).unwrap();
        let bytes =
            |hex: &str| -> Vec<u8> { (0..hex.len()).step_by(2).map(|at| digit(hex, at)).collect() };
        let r = "efd48b2aacb6a8fd1140dd9cd45e81d69d2c877b56aaf991c34d0ea84eaf3716";
        let s = "f7cb1c942d657c41d436c7a1b6e29f65f3e900dbb9aff4064dc4ab2f843acda8";
        let expected = format!("3046022100{r}022100{s}");
        assert_eq!(encoded(&bytes(&format!("{r}{s}"))), bytes(&expected));

        let mut small = [0; 64];
        (small[31], small[62], small[63]) = (0x7f, 0x80, 0x01);
        assert_eq!(
            encoded(&small),
            [0x30, 0x08, 0x02, 0x01, 0x7f, 0x02, 0x03, 0x00, 0x80, 0x01]
        );
        assert_eq!(
            encoded(&[0; 64]),
            [0x30, 0x06, 0x02, 0x01, 0, 0x02, 0x01, 0]
        );
    }

    /// A passkey that is used is laid out as Web Authentication has it:
    /// client data that says so, 37 bytes of authenticator data without a
    /// credential, and a signature over them that checks under the
    /// passkey's public key.
    #[test]
    fn a_used_passkey_is_laid_out_as_web_authentication_has_it() {
        use p256::ecdsa::{VerifyingKey, signature::Verifier as _};
        let origin = "https://buildbox.example.net";
        for verifies_user in [true, false] {
            let device = Device { verifies_user };
            let made = device.create(&[9; 32], origin);
            let used = device.uses(&made, &[5; 40], origin);
            let challenge = URL_SAFE_NO_PAD.encode([5; 40]);
            let client = format!(
                "{{\"type\":\"webauthn.get\",\"challenge\":\"{challenge}\",\
                 \"origin\":\"{origin}\",\"crossOrigin\":false}}"
            );
            assert_eq!(used.client_data, client.as_bytes());
            assert_eq!(used.credential, made.credential);
            let data = &used.authenticator_data;
            assert_eq!(data.len(), 37);
            assert_eq!(data[..32], Sha256::digest("buildbox.example.net")[..]);
            let flags = if verifies_user { 0x1d } else { 0x19 };
            assert_eq!(data[32..], [flags, 0, 0, 0, 0]);

            let key = VerifyingKey::from_sec1_bytes(&made.public).unwrap();
            let signature = Signature::from_der(&used.signature).unwrap();
            let signed = [&data[..], &Sha256::digest(&used.client_data)[..]].concat();
            assert!(key.verify(&signed, &signature).is_ok());
            let body = used.request("KEY", "Phone");
            assert_eq!(body["key"], "KEY");
            assert_eq!(body["name"], "Phone");
            assert_eq!(body["signature"], URL_SAFE_NO_PAD.encode(&used.signature));
            assert_eq!(body.as_object().unwrap().len(), 6);
        }
    }
}
