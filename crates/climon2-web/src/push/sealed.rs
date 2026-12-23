//! A notification as only its browser can read it (ADR 0020; THR-17 of
//! the threat model): the message encryption of Web Push
//! ([RFC 8291](https://www.rfc-editor.org/rfc/rfc8291)), which is one
//! record of the `aes128gcm` content coding
//! ([RFC 8188](https://www.rfc-editor.org/rfc/rfc8188)).
//!
//! The steps are the RFCs': one key agreement with the browser's key, two
//! key derivations and one sealed record. Every primitive is a crate's
//! (ADR 0024): `p256` agrees the key, `hkdf` derives and `aes-gcm` seals.
//! The tests reproduce both RFCs' worked examples byte for byte.
//!
//! The caller says how many bytes the whole body takes, and the clear
//! text is padded inside the sealed part to reach exactly that: a body's
//! size says nothing of what it holds.
use aes_gcm::{Aes128Gcm, KeyInit as _, aead::AeadInOut as _};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use hkdf::Hkdf;
use p256::{PublicKey, SecretKey, elliptic_curve::sec1::ToSec1Point as _};
use sha2::Sha256;

/// The bytes of a salt.
pub(crate) const SALT: usize = 16;
/// The bytes of the secret a browser gives with its subscription.
const AUTH: usize = 16;
/// The bytes of an uncompressed point of P-256.
const POINT: usize = 65;
/// The bytes of a private key of P-256.
pub(crate) const PRIVATE: usize = 32;
/// The bytes of AES-128-GCM's tag.
const TAG: usize = 16;
/// The record size every body states. A body is one record, which is
/// never longer.
const RECORD_MOST: u32 = 4096;
/// What ends the clear text of the last record, before its padding.
const LAST: u8 = 2;

/// The keys of a subscription: the browser's public key and the secret it
/// gave with it. Both are checked when they are read.
#[derive(Clone)]
pub(crate) struct Receiver {
    key: PublicKey,
    point: [u8; POINT],
    auth: [u8; AUTH],
}

impl Receiver {
    /// The keys that `p256dh` and `auth` hold as base64url without
    /// padding: an uncompressed point that is on the curve, and 16 bytes.
    /// None for anything else.
    pub(crate) fn read(p256dh: &str, auth: &str) -> Option<Self> {
        let point: [u8; POINT] = decoded(p256dh)?;
        let auth = decoded(auth)?;
        let key = PublicKey::from_sec1_bytes(&point).ok()?;
        Some(Self { key, point, auth })
    }

    /// The two texts it was read from: the key and the secret.
    pub(crate) fn texts(&self) -> (String, String) {
        (
            URL_SAFE_NO_PAD.encode(self.point),
            URL_SAFE_NO_PAD.encode(self.auth),
        )
    }
}

/// The `N` bytes that `text` holds as base64url without padding.
fn decoded<const N: usize>(text: &str) -> Option<[u8; N]> {
    URL_SAFE_NO_PAD.decode(text).ok()?.try_into().ok()
}

/// The random bytes one notification takes: the private key it is sent
/// with, used once, and the salt.
pub(crate) struct Drawn {
    pub(crate) key: [u8; PRIVATE],
    pub(crate) salt: [u8; SALT],
}

/// `N` bytes derived from `prk` for `info`.
fn expand<const N: usize>(prk: &Hkdf<Sha256>, info: &[u8]) -> [u8; N] {
    let mut derived = [u8::default(); N];
    prk.expand(info, &mut derived)
        .expect("far fewer bytes than HKDF gives");
    derived
}

/// RFC 8188, sections 2.2 and 2.3: seals `text` in place as the one
/// record of a body, with the key and the nonce derived from `secret` and
/// `salt`. The record's tag.
fn seal(secret: &[u8], salt: &[u8; SALT], text: &mut [u8]) -> Option<[u8; TAG]> {
    let prk = Hkdf::<Sha256>::new(Some(salt), secret);
    let key: [u8; 16] = expand(&prk, b"Content-Encoding: aes128gcm\0");
    let nonce: [u8; 12] = expand(&prk, b"Content-Encoding: nonce\0");
    let cipher = Aes128Gcm::new_from_slice(&key).expect("16 bytes are a key");
    let tag = cipher.encrypt_inout_detached(&nonce.into(), b"", text.into());
    Some(tag.ok()?.into())
}

/// RFC 8188, section 2.1: the header of a body whose one record is sealed
/// with `salt` and the key named `key_id`. None when the name is longer
/// than its one byte of length can say.
fn header(salt: &[u8; SALT], key_id: &[u8]) -> Option<Vec<u8>> {
    let mut header = salt.to_vec();
    header.extend_from_slice(&RECORD_MOST.to_be_bytes());
    header.push(u8::try_from(key_id.len()).ok()?);
    header.extend_from_slice(key_id);
    Some(header)
}

/// How many zeros follow a clear text of `clear` bytes in a body of `size`
/// bytes whose header takes `header` of them. None when the clear text
/// does not fit, or the record would be longer than a record may be.
fn padding(size: usize, header: usize, clear: usize) -> Option<usize> {
    let record = size.checked_sub(header)?;
    let fits = record <= RECORD_MOST as usize;
    record.checked_sub(clear + 1 + TAG).filter(|_| fits)
}

/// RFC 8188: a body of exactly `size` bytes that is one record, sealed
/// with keys derived from `secret` and `salt`. It holds `clear`, padded
/// with zeros, and names the key `key_id`. None when `clear` does not fit
/// `size`, or `size` is more than one record may take.
fn record(
    secret: &[u8],
    salt: &[u8; SALT],
    key_id: &[u8],
    clear: &[u8],
    size: usize,
) -> Option<Vec<u8>> {
    let mut body = header(salt, key_id)?;
    let start = body.len();
    let padding = padding(size, start, clear.len())?;
    body.extend_from_slice(clear);
    body.push(LAST);
    body.resize(body.len() + padding, u8::default());
    let tag = seal(secret, salt, &mut body[start..])?;
    body.extend_from_slice(&tag);
    Some(body)
}

/// RFC 8291: a body of exactly `size` bytes that only the browser `to`
/// can open, holding `clear`, made with the random bytes `drawn`. None
/// when `clear` does not fit `size`, or `drawn` holds no private key (one
/// draw in 2^32 at the very most is none).
pub(crate) fn sealed(clear: &[u8], size: usize, to: &Receiver, drawn: &Drawn) -> Option<Vec<u8>> {
    let sender = SecretKey::from_slice(&drawn.key).ok()?;
    let point = sender.public_key().to_sec1_point(false);
    let shared = sender.diffie_hellman(&to.key);
    let mut info = b"WebPush: info\0".to_vec();
    info.extend_from_slice(&to.point);
    info.extend_from_slice(point.as_bytes());
    let prk = shared.extract::<Sha256>(Some(&to.auth));
    let secret: [u8; 32] = expand(&prk, &info);
    record(&secret, &drawn.salt, point.as_bytes(), clear, size)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn b64(text: &str) -> Vec<u8> {
        let text: String = text.split_whitespace().collect();
        URL_SAFE_NO_PAD.decode(text).expect("base64url")
    }

    /// RFC 8291, appendix A: the browser's keys.
    pub(crate) const BROWSER_PUBLIC: &str =
        "BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4";
    pub(crate) const BROWSER_PRIVATE: &str = "q1dXpw3UpT5VOmu_cf_v6ih07Aems3njxI-JWgLcM94";
    pub(crate) const BROWSER_AUTH: &str = "BTBZMqHH6r4Tts7J_aSIgg";
    /// RFC 8291, appendix A: the sender's private key and the salt.
    const SENDER_PRIVATE: &str = "yfWPiYE-n46HLnH0KqZOF1fJJU3MYrct3AELtAQ-oRw";
    const EXAMPLE_SALT: &str = "DGv6ra1nlYgDCS1FRnbzlw";
    const EXAMPLE_CLEAR: &[u8] = b"When I grow up, I want to be a watermelon";
    /// RFC 8291, section 5: the whole body of the example.
    const EXAMPLE_BODY: &str = "DGv6ra1nlYgDCS1FRnbzlwAAEABBBP4z9KsN6nGRTbVYI_c7VJSPQTBtkgcy27ml
        mlMoZIIgDll6e3vCYLocInmYWAmS6TlzAC8wEqKK6PBru3jl7A_yl95bQpu6cVPT
        pK4Mqgkf1CXztLVBSt2Ks3oZwbuwXPXLWyouBWLVWGNWQexSgSxsj_Qulcy4a-fN";

    pub(crate) fn browser() -> Receiver {
        Receiver::read(BROWSER_PUBLIC, BROWSER_AUTH).unwrap()
    }

    fn example_draw() -> Drawn {
        Drawn {
            key: b64(SENDER_PRIVATE).try_into().unwrap(),
            salt: b64(EXAMPLE_SALT).try_into().unwrap(),
        }
    }

    /// What the browser of RFC 8291's example reads in `body`: the clear
    /// text and its padding, with the delimiter between them. It is the
    /// receiver's side of both RFCs, written for these tests alone.
    pub(crate) fn opened(body: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
        let (salt, rest) = body.split_at_checked(SALT)?;
        let (_, rest) = rest.split_at_checked(4)?;
        let (id_length, rest) = rest.split_first()?;
        let (sender, rest) = rest.split_at_checked(usize::from(*id_length))?;
        let private = SecretKey::from_slice(&b64(BROWSER_PRIVATE)).unwrap();
        let shared = private.diffie_hellman(&PublicKey::from_sec1_bytes(sender).ok()?);
        let mut info = b"WebPush: info\0".to_vec();
        info.extend_from_slice(&b64(BROWSER_PUBLIC));
        info.extend_from_slice(sender);
        let prk = shared.extract::<Sha256>(Some(&b64(BROWSER_AUTH)));
        let secret: [u8; 32] = expand(&prk, &info);
        let prk = Hkdf::<Sha256>::new(Some(salt), &secret);
        let key: [u8; 16] = expand(&prk, b"Content-Encoding: aes128gcm\0");
        let nonce: [u8; 12] = expand(&prk, b"Content-Encoding: nonce\0");
        let (sealed, tag) = rest.split_at_checked(rest.len().checked_sub(TAG)?)?;
        let mut clear = sealed.to_vec();
        let cipher = Aes128Gcm::new_from_slice(&key).unwrap();
        let tag = <[u8; TAG]>::try_from(tag).unwrap();
        cipher
            .decrypt_inout_detached(&nonce.into(), b"", clear.as_mut_slice().into(), &tag.into())
            .ok()?;
        let end = clear.iter().rposition(|byte| *byte != 0)?;
        let padding = clear.split_off(end + 1);
        (clear.pop() == Some(LAST)).then_some((clear, padding))
    }

    /// The contract with RFC 8291: its worked example, byte for byte.
    /// Evidence for THR-17.
    #[test]
    fn thr_17_rfc_8291s_example_is_reproduced_byte_for_byte() {
        let expected = b64(EXAMPLE_BODY);
        let body = sealed(EXAMPLE_CLEAR, expected.len(), &browser(), &example_draw());
        assert_eq!(body, Some(expected));
    }

    /// The contract with RFC 8188: the example of its section 3.1, which
    /// names no key, byte for byte.
    #[test]
    fn thr_17_rfc_8188s_example_is_reproduced_byte_for_byte() {
        let secret = b64("yqdlZ-tYemfogSmv7Ws5PQ");
        let salt: [u8; SALT] = b64("I1BsxtFttlv3u_Oo94xnmw").try_into().unwrap();
        let expected =
            b64("I1BsxtFttlv3u_Oo94xnmwAAEAAA-NAVub2qFgBEuQKRapoZu-IxkIva3MEB1PD-ly8Thjg");
        let body = record(&secret, &salt, b"", b"I am the walrus", expected.len());
        assert_eq!(body, Some(expected));
    }

    /// Every body is exactly the size that was asked for, whatever it
    /// holds: the clear text is followed by its delimiter and by zeros.
    #[test]
    fn thr_17_a_body_is_padded_with_zeros_to_exactly_the_size_asked_for() {
        let least = b64(EXAMPLE_BODY).len() - EXAMPLE_CLEAR.len();
        for (clear, size) in [
            (&b""[..], least),
            (b"", 2048),
            (b"a", 2048),
            (EXAMPLE_CLEAR, 2048),
            (&[b'x'; 2048 - 103], 2048),
        ] {
            let body = sealed(clear, size, &browser(), &example_draw()).unwrap();
            assert_eq!(body.len(), size);
            let (read, padding) = opened(&body).unwrap();
            assert_eq!(read, clear);
            assert_eq!(padding.len(), size - least - clear.len());
            assert!(padding.iter().all(|byte| *byte == 0));
        }
    }

    /// A clear text that does not fit the size is never cut and never
    /// makes a larger body: nothing is made.
    #[test]
    fn a_clear_text_that_does_not_fit_makes_no_body() {
        let least = b64(EXAMPLE_BODY).len() - EXAMPLE_CLEAR.len();
        let made = |clear: &[u8], size| sealed(clear, size, &browser(), &example_draw());
        assert!(made(b"", least).is_some());
        assert!(made(b"", least - 1).is_none());
        assert!(made(b"ab", least + 1).is_none());
        assert!(made(b"", 0).is_none());
        // One record holds at most what the body says a record holds.
        let header = SALT + 4 + 1 + POINT;
        assert!(made(b"", header + 4096).is_some());
        assert!(made(b"", header + 4097).is_none());
        // A key's name that its one byte of length cannot count.
        let salt = [u8::default(); SALT];
        assert!(record(b"secret", &salt, &[1; 255], b"", 1024).is_some());
        assert!(record(b"secret", &salt, &[1; 256], b"", 1024).is_none());
    }

    /// Two notifications never share a key: other random bytes give
    /// another body, in the salt, the sender's key and the sealed part.
    #[test]
    fn other_random_bytes_make_another_body() {
        let example = sealed(b"same", 256, &browser(), &example_draw()).unwrap();
        let mut other = example_draw();
        other.salt[0] ^= 1;
        let salted = sealed(b"same", 256, &browser(), &other).unwrap();
        assert_ne!(example[..SALT], salted[..SALT]);
        assert_eq!(example[SALT..86], salted[SALT..86]);
        assert_ne!(example[86..], salted[86..]);
        let mut other = example_draw();
        other.key[31] ^= 1;
        let keyed = sealed(b"same", 256, &browser(), &other).unwrap();
        assert_ne!(example[21..86], keyed[21..86]);
        assert_eq!(opened(&keyed).unwrap().0, b"same");
        // Random bytes that are no private key make nothing.
        other.key = [0; PRIVATE];
        assert!(sealed(b"same", 256, &browser(), &other).is_none());
    }

    /// A subscription's keys are an uncompressed point on the curve and
    /// 16 bytes, as base64url without padding, and nothing else.
    #[test]
    fn a_subscriptions_keys_are_checked_when_read() {
        assert!(Receiver::read(BROWSER_PUBLIC, BROWSER_AUTH).is_some());
        let mut off_curve = b64(BROWSER_PUBLIC);
        off_curve[64] ^= 1;
        let off_curve = URL_SAFE_NO_PAD.encode(off_curve);
        let padded = format!("{BROWSER_AUTH}==");
        let short = &BROWSER_AUTH[..20];
        for (p256dh, auth) in [
            (off_curve.as_str(), BROWSER_AUTH),
            (&BROWSER_PUBLIC[..80], BROWSER_AUTH),
            ("not base64!", BROWSER_AUTH),
            (BROWSER_PUBLIC, padded.as_str()),
            (BROWSER_PUBLIC, short),
            (BROWSER_PUBLIC, "not base64!"),
            (BROWSER_PUBLIC, BROWSER_PUBLIC),
        ] {
            assert!(Receiver::read(p256dh, auth).is_none(), "{p256dh} {auth}");
        }
    }
}
