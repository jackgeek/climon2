//! The challenge of a pairing with a passkey (web view protocol, Pairing
//! with a passkey; resolution #1143, item 9; #1134, item 30). The web
//! monitor keeps nothing between the request that is given a challenge
//! and the request that returns it: a challenge says until when it is
//! good and carries a code that only this web monitor can make, over
//! that time, the key that asked and the address it asked at. So a
//! challenge is recognised when it returns, and only
//!
//! - within [`GOOD_FOR`] of the moment it was given, on the web
//!   monitor's own clock,
//! - for the key that asked,
//! - at the address it asked at,
//! - by the web monitor that gave it, for as long as it runs: the secret
//!   behind the code is drawn when it is first needed and kept in memory
//!   only.
//!
//! A challenge is not secret and is not spent: recognising one changes
//! nothing here. What it admits is decided by what returns with it.
use crate::key::PublicKey;
use hmac::{Hmac, KeyInit as _, Mac as _};
use sha2::Sha256;
use std::{fmt, io, time::Duration};

/// How long a challenge is good for.
pub(crate) const GOOD_FOR: Duration = Duration::from_secs(120);
/// The bytes that say until when a challenge is good: milliseconds on the
/// web monitor's monotonic clock, as a big-endian number.
const UNTIL_BYTES: usize = 8;
/// The bytes of a challenge: until when it is good, then the code.
pub(crate) const BYTES: usize = UNTIL_BYTES + 32;
/// The bytes of the secret.
const SECRET_BYTES: usize = 32;
/// What the code is made over before anything else, so that it is the
/// code of nothing else.
const LABEL: &[u8] = b"climon2 web passkey\0";

/// What gives random bytes: the operating system, or a test.
type Random = fn(&mut [u8]) -> io::Result<()>;

/// Who a challenge is for: the key that asked, at the address it asked
/// at, such as `http://localhost:7280`.
#[derive(Clone, Copy)]
pub(crate) struct Asker<'a> {
    pub(crate) key: &'a PublicKey,
    pub(crate) address: &'a str,
}

/// What makes and recognises the challenges of one run of a web monitor.
pub(crate) struct Mint {
    secret: [u8; SECRET_BYTES],
}

/// The secret is never recorded.
impl fmt::Debug for Mint {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Mint")
    }
}

impl Mint {
    /// A mint with a new secret, drawn from `random`.
    pub(crate) fn draw(random: Random) -> io::Result<Self> {
        let mut secret = [u8::default(); SECRET_BYTES];
        random(&mut secret)?;
        Ok(Self { secret })
    }

    /// The code of a challenge for `asker` that is good until `until`.
    fn code(&self, until: [u8; UNTIL_BYTES], asker: Asker<'_>) -> Hmac<Sha256> {
        let mut code =
            Hmac::<Sha256>::new_from_slice(&self.secret).expect("HMAC takes a key of any size");
        code.update(LABEL);
        code.update(&until);
        code.update(asker.key.bytes());
        code.update(asker.address.as_bytes());
        code
    }

    /// A challenge for `asker`, given at the monotonic reading `now` and
    /// good for [`GOOD_FOR`] from then: to the millisecond, and for no
    /// whole millisecond more.
    pub(crate) fn gives(&self, asker: Asker<'_>, now: Duration) -> [u8; BYTES] {
        let until = now.saturating_add(GOOD_FOR).as_nanos().div_ceil(1_000_000);
        let until = u64::try_from(until).unwrap_or(u64::MAX).to_be_bytes();
        let code = self.code(until, asker).finalize().into_bytes();
        let mut challenge = [u8::default(); BYTES];
        challenge[..UNTIL_BYTES].copy_from_slice(&until);
        challenge[UNTIL_BYTES..].copy_from_slice(&code);
        challenge
    }

    /// Whether `challenge` is one that this mint gave `asker` and that
    /// is still good at the monotonic reading `now`. The code is compared
    /// whole, in the same time wherever it differs (`hmac`'s work).
    pub(crate) fn recognises(&self, challenge: &[u8], asker: Asker<'_>, now: Duration) -> bool {
        let Some((until, code)) = challenge.split_first_chunk::<UNTIL_BYTES>() else {
            return false;
        };
        let own = self.code(*until, asker).verify_slice(code).is_ok();
        own && now <= Duration::from_millis(u64::from_be_bytes(*until))
    }
}

#[cfg(test)]
pub(crate) mod tests {
    // WSIGN-11 of the web monitor acceptance documents, at Contract: the
    // four bounds of a challenge. Each expectation is written from the
    // web view protocol's Pairing with a passkey and from resolution
    // #1143, item 9. The known answer was worked out apart from this
    // code, with another HMAC-SHA-256.
    use super::*;
    use crate::{
        key::tests::{BASE_POINT, DOUBLED, bytes as hex, key},
        passkeys::tests::counted,
    };

    const HERE: &str = "http://localhost:7280";
    const AT: Duration = Duration::from_secs(50);
    const MILLI: Duration = Duration::from_millis(1);

    /// Random bytes that are all 9.
    pub(crate) fn nines(bytes: &mut [u8]) -> io::Result<()> {
        bytes.fill(9);
        Ok(())
    }

    fn dry(_: &mut [u8]) -> io::Result<()> {
        Err(io::Error::other("no random bytes"))
    }

    fn mint() -> Mint {
        Mint::draw(counted).unwrap()
    }

    /// The challenge that [`mint`] gives the key of the private key 1 at
    /// [`HERE`] and [`AT`].
    fn given() -> [u8; BYTES] {
        let key = key(BASE_POINT);
        let asker = Asker {
            key: &key,
            address: HERE,
        };
        mint().gives(asker, AT)
    }

    /// Whether `mint` recognises `challenge` for the key `hex` at
    /// `address` and `now`.
    fn recognised(mint: &Mint, challenge: &[u8], hex: &str, address: &str, now: Duration) -> bool {
        let key = key(hex);
        let asker = Asker { key: &key, address };
        mint.recognises(challenge, asker, now)
    }

    /// The challenge is 40 bytes: until when it is good, 2 minutes ahead
    /// in milliseconds, then HMAC-SHA-256 under the secret of the label,
    /// that time, the key and the address. It is recognised by the mint
    /// that gave it, at once.
    #[test]
    fn a_challenge_is_its_expiry_and_a_code_over_the_key_and_the_address() {
        let expected = "0000000000029810\
            b4a6eb19fe7f26a777dfea9eebb714e2a6cfe65b6ba219d0a57456f8798d55a5";
        assert_eq!(given().to_vec(), hex(expected));
        assert_eq!(BYTES, 40);
        assert!(recognised(&mint(), &given(), BASE_POINT, HERE, AT));
        assert!(Mint::draw(dry).is_err());
        assert_eq!(format!("{:?}", mint()), "Mint", "the secret is not shown");
    }

    /// The first bound: 2 minutes. A challenge is good at 120,000 ms and
    /// not at 120,001 ms, counted from the reading it was given at,
    /// whatever part of a millisecond that reading had.
    #[test]
    fn wsign_11_a_challenge_is_good_for_2_minutes_to_the_millisecond() {
        assert_eq!(GOOD_FOR, Duration::from_secs(120));
        let mint = mint();
        let good = |challenge: &[u8], now| recognised(&mint, challenge, BASE_POINT, HERE, now);
        assert!(good(&given(), AT + GOOD_FOR));
        assert!(!good(&given(), AT + GOOD_FOR + MILLI));
        assert!(!good(&given(), AT + 100 * GOOD_FOR));

        let between = AT + Duration::from_micros(250);
        let key = key(BASE_POINT);
        let asker = Asker {
            key: &key,
            address: HERE,
        };
        let late = mint.gives(asker, between);
        assert!(good(&late, between + GOOD_FOR));
        assert!(!good(&late, between + GOOD_FOR + MILLI));
        // A time that no number of the challenge holds is the latest one.
        let last = mint.gives(asker, Duration::MAX);
        assert_eq!(last[..UNTIL_BYTES], [0xff; UNTIL_BYTES]);
    }

    /// The second and third bounds: the key that asked, at the address
    /// it asked at. Another key, another address, and the same host name
    /// with another scheme or port are not recognised.
    #[test]
    fn wsign_11_a_challenge_is_for_the_key_that_asked_at_the_address_asked() {
        let mint = mint();
        assert!(!recognised(&mint, &given(), DOUBLED, HERE, AT));
        let elsewhere = [
            "http://localhost:7281",
            "https://localhost:7280",
            "http://localhost",
            "https://web.example.com",
            "http://localhost:7280/",
            "",
        ];
        for address in elsewhere {
            assert!(
                !recognised(&mint, &given(), BASE_POINT, address, AT),
                "{address}"
            );
        }
    }

    /// The fourth bound: until a restart. A web monitor that started
    /// again has another secret, and recognises none of the challenges
    /// that were given before.
    #[test]
    fn wsign_11_a_challenge_is_recognised_by_the_run_that_gave_it_alone() {
        let again = Mint::draw(nines).unwrap();
        assert!(!recognised(&again, &given(), BASE_POINT, HERE, AT));
        let key = key(BASE_POINT);
        let asker = Asker {
            key: &key,
            address: HERE,
        };
        assert!(again.recognises(&again.gives(asker, AT), asker, AT));
    }

    /// Nobody but the mint makes a challenge: one with a later time and
    /// the same code, one with any bit changed, and anything of another
    /// length are not recognised.
    #[test]
    fn a_changed_challenge_is_not_recognised() {
        let mint = mint();
        let good = given();
        let late = AT + GOOD_FOR + MILLI;
        let mut extended = good;
        extended[..UNTIL_BYTES].copy_from_slice(&u64::MAX.to_be_bytes());
        assert!(!recognised(&mint, &extended, BASE_POINT, HERE, late));
        for bit in (0..BYTES * 8).step_by(13) {
            let mut changed = good;
            changed[bit / 8] ^= 1 << (bit % 8);
            assert!(
                !recognised(&mint, &changed, BASE_POINT, HERE, AT),
                "bit {bit}"
            );
        }
        let longer = [&good[..], &[0]].concat();
        for other in [&good[..BYTES - 1], &longer, &good[..UNTIL_BYTES], &[]] {
            assert!(
                !recognised(&mint, other, BASE_POINT, HERE, AT),
                "{} bytes",
                other.len()
            );
        }
    }
}
