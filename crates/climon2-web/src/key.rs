//! A browser's public key (ADR 0018; web view protocol, Signing in and
//! pairing): the 65 bytes of an uncompressed point of the curve P-256, and
//! what is derived from them. The web monitor never holds anything else of
//! a browser's credential.
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use p256::ecdsa::{Signature, VerifyingKey, signature::Verifier as _};
use sha2::{Digest as _, Sha256};
use std::fmt;

/// The bytes of a public key.
const BYTES: usize = 65;
/// The bytes of a signature: `r`, then `s`.
pub(crate) const SIGNATURE_BYTES: usize = 64;
/// The first byte of an uncompressed point.
const UNCOMPRESSED: u8 = 4;

/// A browser's public key: a point of P-256, checked when it is read.
#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) struct PublicKey([u8; BYTES]);

impl PublicKey {
    /// The key `text` holds as base64url without padding: exactly the 65
    /// bytes of an uncompressed point that is on the curve. None for
    /// anything else, so one key has one text.
    pub(crate) fn read(text: &str) -> Option<Self> {
        let bytes = URL_SAFE_NO_PAD.decode(text).ok()?;
        Self::of(<[u8; BYTES]>::try_from(bytes).ok()?)
    }

    /// The key `bytes` are: an uncompressed point that is on the curve.
    fn of(bytes: [u8; BYTES]) -> Option<Self> {
        let point = bytes[0] == UNCOMPRESSED && p256::PublicKey::from_sec1_bytes(&bytes).is_ok();
        point.then_some(Self(bytes))
    }

    /// The key whose point has the coordinates `x` and `y`, as a passkey
    /// names its own. None when no point of the curve has them.
    pub(crate) fn at(x: &[u8; 32], y: &[u8; 32]) -> Option<Self> {
        let bytes = [&[UNCOMPRESSED][..], x, y].concat();
        Self::of(bytes.try_into().expect("1 and 32 and 32 bytes"))
    }

    /// A key that stands in where none could be read, so that the same
    /// work is done for an answer with no key as for one with a key: the
    /// curve's base point. Whoever is judged with it is refused.
    pub(crate) fn nobody() -> Self {
        let point = p256::AffinePoint::GENERATOR;
        let key = VerifyingKey::from_affine(point).expect("the base point is a key");
        let bytes = key.to_sec1_point(false);
        Self(bytes.as_bytes().try_into().expect("an uncompressed point"))
    }

    /// The key as base64url text, which [`Self::read`] reads back.
    pub(crate) fn text(&self) -> String {
        URL_SAFE_NO_PAD.encode(self.0)
    }

    /// SHA-256 of `label`, one zero byte and the key.
    fn hash(&self, label: &str) -> [u8; 32] {
        let mut hash = Sha256::new();
        hash.update(label.as_bytes());
        hash.update([0]);
        hash.update(self.0);
        hash.finalize().into()
    }

    /// The check number the new browser and the place that started its
    /// pairing both show: the first 8 bytes of the hash, as a big-endian
    /// number, modulo 1,000,000.
    pub(crate) fn check_number(&self) -> CheckNumber {
        let hash = self.hash("climon2 web check number");
        let first = <[u8; 8]>::try_from(&hash[..8]).expect("8 bytes of 32");
        CheckNumber((u64::from_be_bytes(first) % 1_000_000) as u32)
    }

    /// The key's 65 bytes.
    pub(crate) fn bytes(&self) -> &[u8; BYTES] {
        &self.0
    }

    /// Whether `signature`, 64 bytes of `r` then `s`, is this key's ECDSA
    /// signature over SHA-256 of `message`. A signature whose `r` or `s`
    /// is no number of the curve is nobody's. All of it is `p256`'s work
    /// (ADR 0024): nothing here reads a signature.
    pub(crate) fn signed(&self, message: &[u8], signature: &[u8; SIGNATURE_BYTES]) -> bool {
        self.checks(message, Signature::from_slice(signature))
    }

    /// Whether `signature`, in the encoding a passkey's device gives it
    /// (ASN.1 DER: `r` and `s` as two integers of one sequence), is this
    /// key's ECDSA signature over SHA-256 of `message`. `p256` reads the
    /// encoding too (ADR 0024), and bytes that are not exactly one such
    /// signature are nobody's.
    pub(crate) fn signed_by_device(&self, message: &[u8], signature: &[u8]) -> bool {
        self.checks(message, Signature::from_der(signature))
    }

    /// Whether `signature` was read and is this key's over SHA-256 of
    /// `message`.
    fn checks<E>(&self, message: &[u8], signature: Result<Signature, E>) -> bool {
        let key = VerifyingKey::from_sec1_bytes(&self.0).expect("a point, checked when read");
        signature.is_ok_and(|signature| key.verify(message, &signature).is_ok())
    }

    /// The browser ID: the first 8 hexadecimal digits of a hash of the
    /// key, fixed for the life of the pairing.
    pub(crate) fn browser_id(&self) -> String {
        self.id("climon2 web browser ID")
    }

    /// The ID of the passkey that has this key: the first 8 hexadecimal
    /// digits of a hash of the key, of the form of a browser ID and under
    /// a label of its own, so that it names a passkey where a browser ID
    /// names a browser.
    pub(crate) fn passkey_id(&self) -> String {
        self.id("climon2 web passkey ID")
    }

    /// The first 8 hexadecimal digits of the key's hash under `label`.
    fn id(&self, label: &str) -> String {
        let hash = self.hash(label);
        hash[..4].iter().map(|byte| format!("{byte:02x}")).collect()
    }
}

/// A key is public, and still no record or failure message needs it: it
/// is shown by its browser ID.
impl fmt::Debug for PublicKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "PublicKey({})", self.browser_id())
    }
}

/// A check number: six digits. It is shown to the user and never recorded.
#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) struct CheckNumber(u32);

impl CheckNumber {
    /// The six digits, as the command socket carries them.
    pub(crate) fn digits(self) -> String {
        format!("{:06}", self.0)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// The public key of the private key 1: the curve's base point, as
    /// SEC 2 gives it.
    pub(crate) const BASE_POINT: &str = "04\
        6b17d1f2e12c4247f8bce6e563a440f277037d812deb33a0f4a13945d898c296\
        4fe342e2fe1a7f9b8ee7eb4a7c0f9e162bce33576b315ececbb6406837bf51f5";

    /// The public key of the private key 2, from the published test
    /// vectors of P-256 point multiplication.
    pub(crate) const DOUBLED: &str = "04\
        7cf27b188d034f7e8a52380304b51ac3c08969e277f21b35a60b48fc47669978\
        07775510db8ed040293d9ac69f7430dbba7dade63ce982299e04b79d227873d1";

    pub(crate) fn bytes(hex: &str) -> Vec<u8> {
        let digit = |at: usize| u8::from_str_radix(&hex[at..at + 2], 16).unwrap();
        (0..hex.len()).step_by(2).map(digit).collect()
    }

    /// The text a browser sends for the key whose bytes are `hex`.
    pub(crate) fn text(hex: &str) -> String {
        URL_SAFE_NO_PAD.encode(bytes(hex))
    }

    pub(crate) fn key(hex: &str) -> PublicKey {
        PublicKey::read(&text(hex)).expect("a public key")
    }

    /// A key is read from its one text and written back as it.
    #[test]
    fn a_key_is_read_from_its_one_text() {
        let sent = text(BASE_POINT);
        assert_eq!(sent.len(), 87);
        let key = PublicKey::read(&sent).unwrap();
        assert_eq!(key.text(), sent);
        assert_eq!(key.0.to_vec(), bytes(BASE_POINT));
        assert_ne!(key, super::tests::key(DOUBLED));
    }

    /// Anything but the 65 bytes of an uncompressed point on the curve is
    /// no key: a point off the curve, the compressed form of a real point,
    /// another length, padding, the other base64 alphabet and what is no
    /// base64 at all.
    #[test]
    fn what_is_no_point_of_the_curve_is_no_key() {
        let mut off_curve = bytes(BASE_POINT);
        off_curve[64] ^= 1;
        let compressed = [&[2][..], &bytes(BASE_POINT)[1..33]].concat();
        assert!(p256::PublicKey::from_sec1_bytes(&compressed).is_ok());
        let mut hybrid = bytes(BASE_POINT);
        hybrid[0] = 7;
        let good = text(BASE_POINT);
        // The base point's text has `-` or `_` in it only by chance: the
        // other alphabet's text of the same bytes differs when it has.
        let other = base64::engine::general_purpose::STANDARD_NO_PAD.encode(bytes(DOUBLED));
        assert_ne!(other, text(DOUBLED));
        for refused in [
            URL_SAFE_NO_PAD.encode(&off_curve),
            URL_SAFE_NO_PAD.encode(&compressed),
            URL_SAFE_NO_PAD.encode(&hybrid),
            URL_SAFE_NO_PAD.encode([0; 65]),
            URL_SAFE_NO_PAD.encode(&bytes(BASE_POINT)[..64]),
            URL_SAFE_NO_PAD.encode([&bytes(BASE_POINT)[..], &[0]].concat()),
            base64::engine::general_purpose::URL_SAFE.encode(bytes(BASE_POINT)),
            other,
            format!("{good} "),
            format!(" {good}"),
            String::new(),
            "not base64!".to_owned(),
        ] {
            assert!(PublicKey::read(&refused).is_none(), "{refused}");
        }
    }

    /// The check number is the agreed bytes of the agreed hash, written
    /// out here by hand: SHA-256 of the label, a zero byte and the key,
    /// its first 8 bytes as a big-endian number modulo 1,000,000, shown as
    /// six digits.
    #[test]
    fn the_check_number_is_the_agreed_bytes_of_the_agreed_hash() {
        // sha256("climon2 web check number\0" ‖ key), computed with
        // sha256sum for each key.
        for (hex, digits) in [(BASE_POINT, CHECK_OF_BASE), (DOUBLED, CHECK_OF_DOUBLED)] {
            assert_eq!(key(hex).check_number().digits(), digits, "{hex}");
        }
        assert_eq!(CheckNumber(41_977).digits(), "041977");
        assert_eq!(CheckNumber(0).digits(), "000000");
    }

    /// The browser ID is the first 8 hexadecimal digits of the agreed
    /// hash, in lower case.
    #[test]
    fn the_browser_id_is_8_digits_of_the_agreed_hash() {
        for (hex, id) in [(BASE_POINT, ID_OF_BASE), (DOUBLED, ID_OF_DOUBLED)] {
            assert_eq!(key(hex).browser_id(), id, "{hex}");
        }
        assert_eq!(
            format!("{:?}", key(BASE_POINT)),
            format!("PublicKey({ID_OF_BASE})")
        );
    }

    /// The passkey ID is the first 8 hexadecimal digits of the agreed
    /// hash, which is not the browser ID's: computed with sha256sum for
    /// each key.
    #[test]
    fn the_passkey_id_is_8_digits_of_the_agreed_hash() {
        for (hex, id) in [(BASE_POINT, PASSKEY_OF_BASE), (DOUBLED, PASSKEY_OF_DOUBLED)] {
            assert_eq!(key(hex).passkey_id(), id, "{hex}");
        }
    }

    /// A key is the same from its two coordinates as from its text, and
    /// coordinates of no point of the curve are no key.
    #[test]
    fn a_key_is_read_from_its_two_coordinates() {
        let point = bytes(DOUBLED);
        let x: [u8; 32] = point[1..33].try_into().unwrap();
        let mut y: [u8; 32] = point[33..].try_into().unwrap();
        assert_eq!(PublicKey::at(&x, &y), Some(key(DOUBLED)));
        y[31] ^= 1;
        assert_eq!(PublicKey::at(&x, &y), None);
        assert_eq!(PublicKey::at(&y, &x), None);
    }

    /// The public key of RFC 6979's worked example for P-256 (appendix
    /// A.2.5).
    pub(crate) const RFC_6979: &str = "04\
        60fed4ba255a9d31c961eb74c6356d68c049b8923b61fa6ce669622e60f29fb6\
        7903fe1008b8bc99a41ae9e95628bc64f2f1b20c2d7e9f5177a3c294d4462299";
    /// Its signature with SHA-256 over the message `sample`: `r`, then `s`.
    pub(crate) const RFC_6979_SAMPLE: &str = "\
        efd48b2aacb6a8fd1140dd9cd45e81d69d2c877b56aaf991c34d0ea84eaf3716\
        f7cb1c942d657c41d436c7a1b6e29f65f3e900dbb9aff4064dc4ab2f843acda8";
    /// Its signature with SHA-256 over the message `test`.
    const RFC_6979_TEST: &str = "\
        f1abb023518351cd71d881567b1ea663ed3efcf6c5132b354f28d3b0b7d38367\
        019f4113742a2b14bd25926b49c649155f267e60d3814b4c0cc84250e46f0083";
    /// The number of points of the curve: no `r` or `s` reaches it.
    const ORDER: &str = "ffffffff00000000ffffffffffffffffbce6faada7179e84f3b9cac2fc632551";

    pub(crate) fn signature(hex: &str) -> [u8; SIGNATURE_BYTES] {
        bytes(hex).try_into().expect("64 bytes")
    }

    /// A published known answer: the two signatures of RFC 6979's worked
    /// example check under its key, each over its own message alone. The
    /// `s` of the first is in the upper half of its range, as a browser's
    /// may be.
    #[test]
    fn a_published_signature_checks_under_its_key_and_message_alone() {
        let key = key(RFC_6979);
        let (sample, test) = (signature(RFC_6979_SAMPLE), signature(RFC_6979_TEST));
        assert!(key.signed(b"sample", &sample));
        assert!(key.signed(b"test", &test));
        assert!(!key.signed(b"test", &sample), "another message");
        assert!(!key.signed(b"sample", &test));
        assert!(!key.signed(b"sample ", &sample));
        assert!(!super::tests::key(BASE_POINT).signed(b"sample", &sample));
        assert_eq!(key.bytes().to_vec(), bytes(RFC_6979));
    }

    /// A signature with any bit changed checks nothing, and neither does
    /// one whose `r` or `s` is zero or reaches the curve's order.
    #[test]
    fn a_damaged_signature_checks_nothing() {
        let key = key(RFC_6979);
        let good = signature(RFC_6979_SAMPLE);
        for bit in (0..SIGNATURE_BYTES * 8).step_by(37) {
            let mut damaged = good;
            damaged[bit / 8] ^= 1 << (bit % 8);
            assert!(!key.signed(b"sample", &damaged), "bit {bit}");
        }
        let (r, s) = (&RFC_6979_SAMPLE[..64], &RFC_6979_SAMPLE[64..]);
        let zero = "0".repeat(64);
        for (r, s) in [(zero.as_str(), s), (r, &zero), (ORDER, s), (r, ORDER)] {
            let unreal = signature(&format!("{r}{s}"));
            assert!(!key.signed(b"sample", &unreal), "{r} {s}");
        }
    }

    /// `r` and `s`, 32 bytes each as hexadecimal digits, as a passkey's
    /// device encodes a signature: a sequence of two integers, each with
    /// a zero byte before it when its first bit is set.
    pub(crate) fn encoded(hex: &str) -> Vec<u8> {
        let integer = |number: &[u8]| {
            let sign: &[u8] = if number[0] >= 0x80 { &[0] } else { &[] };
            let length = (sign.len() + number.len()) as u8;
            [&[2, length][..], sign, number].concat()
        };
        let raw = bytes(hex);
        let both = [integer(&raw[..32]), integer(&raw[32..])].concat();
        [&[0x30, both.len() as u8][..], &both].concat()
    }

    /// WSIGN-11: the same two published signatures check in the encoding
    /// a passkey's device gives them, each under its key and over its own
    /// message alone.
    #[test]
    fn a_published_signature_checks_in_a_devices_encoding() {
        let key = key(RFC_6979);
        let (sample, test) = (encoded(RFC_6979_SAMPLE), encoded(RFC_6979_TEST));
        assert_eq!((sample.len(), test.len()), (72, 71));
        assert!(key.signed_by_device(b"sample", &sample));
        assert!(key.signed_by_device(b"test", &test));
        assert!(!key.signed_by_device(b"test", &sample), "another message");
        assert!(!super::tests::key(BASE_POINT).signed_by_device(b"sample", &sample));
    }

    /// Bytes that are not exactly one signature in that encoding check
    /// nothing: the 64 bytes of the other encoding, a byte more or less,
    /// a changed bit, nothing at all, and an `r` or `s` that is zero or
    /// reaches the curve's order.
    #[test]
    fn what_is_not_one_encoded_signature_checks_nothing() {
        let key = key(RFC_6979);
        let good = encoded(RFC_6979_SAMPLE);
        let mut longer = good.clone();
        longer.push(0);
        let refused = [
            bytes(RFC_6979_SAMPLE),
            longer,
            good[..good.len() - 1].to_vec(),
            Vec::new(),
        ];
        for refused in refused {
            assert!(!key.signed_by_device(b"sample", &refused), "{refused:?}");
        }
        for bit in (0..good.len() * 8).step_by(37) {
            let mut damaged = good.clone();
            damaged[bit / 8] ^= 1 << (bit % 8);
            assert!(!key.signed_by_device(b"sample", &damaged), "bit {bit}");
        }
        let (r, s) = (&RFC_6979_SAMPLE[..64], &RFC_6979_SAMPLE[64..]);
        let zero = "0".repeat(64);
        for (r, s) in [(zero.as_str(), s), (r, &zero), (ORDER, s), (r, ORDER)] {
            let unreal = encoded(&format!("{r}{s}"));
            assert!(!key.signed_by_device(b"sample", &unreal), "{r} {s}");
        }
    }

    pub(crate) const CHECK_OF_BASE: &str = "249807";
    pub(crate) const CHECK_OF_DOUBLED: &str = "274578";
    pub(crate) const ID_OF_BASE: &str = "9ce2277e";
    pub(crate) const ID_OF_DOUBLED: &str = "93f48a3c";
    /// The passkey IDs of the same two keys.
    pub(crate) const PASSKEY_OF_BASE: &str = "69061b90";
    pub(crate) const PASSKEY_OF_DOUBLED: &str = "1fe5bd18";
    /// Two keys of small private numbers, of which the first has as its
    /// browser ID what the second has as its passkey ID: [`SAME_ID`].
    pub(crate) const BROWSER_OF_SAME: &str = "04\
        5d548b9dc709dc542028b2fa6061c6dc5a07501e214a59964a554b54cefeda9c\
        257f17ff0dbc322c042b9fdcf1197c649a5463042e6e72fb9b7e63e0471e861a";
    pub(crate) const PASSKEY_OF_SAME: &str = "04\
        2fe37148aea6b13bf87381cf219bf4a16755ac881e907d13f224d4fb4594eebc\
        ea197a4930121d2b2790f5dd3c6011d2316a93a23a711fa36336c5c7fc4c309c";
    pub(crate) const SAME_ID: &str = "5a0f34de";

    /// A browser ID and a passkey ID are of one form, so two keys can
    /// have the same 8 digits as the one's browser ID and the other's
    /// passkey ID.
    #[test]
    fn a_browser_id_can_be_another_keys_passkey_id() {
        assert_eq!(key(BROWSER_OF_SAME).browser_id(), SAME_ID);
        assert_eq!(key(PASSKEY_OF_SAME).passkey_id(), SAME_ID);
        assert_ne!(key(BROWSER_OF_SAME).passkey_id(), SAME_ID);
    }
}
