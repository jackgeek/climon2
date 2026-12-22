//! A browser's public key (ADR 0018; web view protocol, Signing in and
//! pairing): the 65 bytes of an uncompressed point of the curve P-256, and
//! what is derived from them. The web monitor never holds anything else of
//! a browser's credential.
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use sha2::{Digest as _, Sha256};
use std::fmt;

/// The bytes of a public key.
const BYTES: usize = 65;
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
        let bytes = <[u8; BYTES]>::try_from(bytes).ok()?;
        let point = bytes[0] == UNCOMPRESSED && p256::PublicKey::from_sec1_bytes(&bytes).is_ok();
        point.then_some(Self(bytes))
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

    /// The browser ID: the first 8 hexadecimal digits of a hash of the
    /// key, fixed for the life of the pairing.
    pub(crate) fn browser_id(&self) -> String {
        let hash = self.hash("climon2 web browser ID");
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

    pub(crate) const CHECK_OF_BASE: &str = "249807";
    pub(crate) const CHECK_OF_DOUBLED: &str = "274578";
    pub(crate) const ID_OF_BASE: &str = "9ce2277e";
    pub(crate) const ID_OF_DOUBLED: &str = "93f48a3c";
}
