//! The notification key and the token made with it (ADR 0020;
//! [RFC 8292](https://www.rfc-editor.org/rfc/rfc8292), VAPID): what names
//! this climon2 home's web monitor to a push service.
//!
//! A climon2 home has one such key. It is made by the first notification
//! that is sent, so a home that never sends one has none, and it is kept
//! in an owner-only file through the platform's key storage. Whoever
//! copies the file can send notifications to the subscribed browsers
//! until the user revokes everything, and can sign in nowhere (THR-15).
//!
//! The token is two small JSON objects and one signature. The web monitor
//! only ever writes one. It says which push service it is for, when it
//! ends and whom to contact, and nothing of a session or a browser.
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use climon2_platform::key_storage::KeyStore;
use p256::ecdsa::{Signature, SigningKey, signature::Signer as _};
use serde_json::json;
use std::{io, time::Duration};

/// The key's file in the home's `web` folder: the 32 bytes of the private
/// key.
pub(crate) const FILE: &str = "notification.key";
/// The bytes of a private key.
const PRIVATE: usize = 32;
/// The token's first part: the same in every token.
const HEADER: &str = r#"{"typ":"JWT","alg":"ES256"}"#;
/// Whom a push service may contact about what this web monitor sends: the
/// project, the same for every climon2 home (N29).
pub(crate) const CONTACT: &str = "https://github.com/jackgeek/climon2";
/// How long a token lasts from the moment it is made. A push service
/// takes none that lasts over a day.
pub(crate) const LASTS: Duration = Duration::from_secs(12 * 60 * 60);

/// Where random bytes come from.
pub(crate) type Random = fn(&mut [u8]) -> io::Result<()>;

/// The damage that a key file which does not hold a key is.
fn damaged() -> io::Error {
    let message = format!("{FILE} is damaged: no notification is sent");
    io::Error::new(io::ErrorKind::InvalidData, message)
}

/// A climon2 home's notification key.
pub(crate) struct Key(SigningKey);

impl Key {
    /// The key of the home whose key files `store` keeps. A home that has
    /// none gets one made of bytes from `random`, written owner-only
    /// before it is used. A file that holds no key is damage, and is
    /// neither used nor replaced.
    pub(crate) fn of(store: &KeyStore, random: Random) -> io::Result<Self> {
        match store.load(FILE)? {
            Some(kept) => Self::kept(kept),
            None => Self::made(store, random),
        }
    }

    /// The key that the file's contents `kept` are: exactly the bytes
    /// that are written, so a shorter file is no key.
    fn kept(kept: Vec<u8>) -> io::Result<Self> {
        let whole = <[u8; PRIVATE]>::try_from(kept).map_err(|_| damaged())?;
        let key = SigningKey::from_slice(&whole).map_err(|_| damaged())?;
        Ok(Self(key))
    }

    /// A new key of bytes from `random`, written to `store` before it is
    /// used.
    fn made(store: &KeyStore, random: Random) -> io::Result<Self> {
        let mut private = [u8::default(); PRIVATE];
        random(&mut private)?;
        let key = SigningKey::from_slice(&private)
            .map_err(|_| io::Error::other("the random bytes drawn are no key"))?;
        store.store(FILE, &private)?;
        Ok(Self(key))
    }

    /// The public half, as the text a browser subscribes with and a push
    /// service checks a token by.
    pub(crate) fn public(&self) -> String {
        let point = self.0.verifying_key().to_sec1_point(false);
        URL_SAFE_NO_PAD.encode(point.as_bytes())
    }

    /// The token for the push service at `audience`, an origin such as
    /// `https://push.example.net`, that ends at `ends`, a time since the
    /// Unix epoch.
    fn token(&self, audience: &str, ends: Duration) -> String {
        let claims = json!({ "aud": audience, "exp": ends.as_secs(), "sub": CONTACT });
        let signed = format!(
            "{}.{}",
            URL_SAFE_NO_PAD.encode(HEADER),
            URL_SAFE_NO_PAD.encode(claims.to_string())
        );
        let signature: Signature = self.0.sign(signed.as_bytes());
        format!("{signed}.{}", URL_SAFE_NO_PAD.encode(signature.to_bytes()))
    }

    /// The `Authorization` header of a request to the push service at
    /// `audience` that is made at `now`, a time since the Unix epoch.
    pub(crate) fn authorization(&self, audience: &str, now: Duration) -> String {
        let token = self.token(audience, now + LASTS);
        format!("vapid t={token}, k={}", self.public())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::key_files;
    use p256::ecdsa::{VerifyingKey, signature::Verifier as _};
    use serde_json::Value;

    fn b64(text: &str) -> Vec<u8> {
        URL_SAFE_NO_PAD.decode(text).expect("base64url")
    }

    /// Whether `token`'s signature is the one of the key `public` over
    /// its first two parts.
    pub(crate) fn verifies(token: &str, public: &[u8]) -> bool {
        let (signed, signature) = token.rsplit_once('.').expect("three parts");
        let signature = Signature::from_slice(&b64(signature)).expect("64 bytes");
        let key = VerifyingKey::from_sec1_bytes(public).expect("a public key");
        key.verify(signed.as_bytes(), &signature).is_ok()
    }

    /// Random bytes that are the private key 1, 2, 3 and so on to 32.
    pub(crate) fn counted(bytes: &mut [u8]) -> io::Result<()> {
        for (at, byte) in bytes.iter_mut().enumerate() {
            *byte = at as u8 + 1;
        }
        Ok(())
    }

    pub(crate) fn store() -> (tempfile::TempDir, KeyStore) {
        let folder = tempfile::tempdir().unwrap();
        let web = folder.path().join("web");
        let store = KeyStore::open(&web).unwrap();
        (folder, store)
    }

    /// RFC 8292, section 2.4: the example's token, and the key it names.
    const EXAMPLE: &str = "eyJ0eXAiOiJKV1QiLCJhbGciOiJFUzI1NiJ9.eyJhdWQiOiJodHRwczovL3\
        B1c2guZXhhbXBsZS5uZXQiLCJleHAiOjE0NTM1MjM3NjgsInN1YiI6Im1ha\
        Wx0bzpwdXNoQGV4YW1wbGUuY29tIn0.i3CYb7t4xfxCDquptFOepC9GAu_H\
        LGkMlMuCGSK2rpiUfnK9ojFwDXb1JrErtmysazNjjvW2L9OkSSHzvoD1oA";
    const EXAMPLE_KEY: &str =
        "BA1Hxzyi1RUM1b5wjxsn7nGxAszw2u61m164i3MrAIxHF6YK5h4SDYic-dRuU_RCPCfA5aq9ojSwk5Y2EmClBPs";

    /// The contract with RFC 8292: its example verifies as these tests
    /// verify a token, and the web monitor's token has the example's first
    /// part and the example's claims in the example's order.
    #[test]
    fn thr_17_a_token_is_made_as_rfc_8292s_example_is() {
        assert!(verifies(EXAMPLE, &b64(EXAMPLE_KEY)));
        let (_folder, store) = store();
        let key = Key::of(&store, counted).unwrap();
        let ends = Duration::from_secs(1_453_523_768);
        let token = key.token("https://push.example.net", ends);
        let parts: Vec<&str> = token.split('.').collect();
        let example: Vec<&str> = EXAMPLE.split('.').collect();
        assert_eq!(parts.len(), 3);
        assert_eq!(parts[0], example[0]);
        let claims = String::from_utf8(b64(parts[1])).unwrap();
        let expected = String::from_utf8(b64(example[1])).unwrap();
        assert_eq!(
            claims,
            expected.replace("mailto:push@example.com", CONTACT),
            "the example's claims, with climon2's contact"
        );
        assert!(verifies(&token, &b64(&key.public())));
        assert!(!verifies(&token, &b64(EXAMPLE_KEY)));
        assert_eq!(b64(parts[2]).len(), 64);
    }

    /// The header names the scheme, the token and the key, and the token
    /// ends 12 hours after it is made: well within the day a push service
    /// allows.
    #[test]
    fn the_authorization_names_the_token_and_the_key_and_ends_in_12_hours() {
        let (_folder, store) = store();
        let key = Key::of(&store, counted).unwrap();
        let now = Duration::from_secs(1_800_000_000);
        let header = key.authorization("https://push.example.net", now);
        let rest = header.strip_prefix("vapid t=").unwrap();
        let (token, public) = rest.split_once(", k=").unwrap();
        assert_eq!(public, key.public());
        assert_eq!(b64(public).len(), 65);
        assert_eq!(token, key.token("https://push.example.net", now + LASTS));
        let claims: Value = serde_json::from_slice(&b64(token.split('.').nth(1).unwrap())).unwrap();
        assert_eq!(claims["exp"], 1_800_000_000_u64 + 12 * 60 * 60);
        assert_eq!(claims["aud"], "https://push.example.net");
        assert_eq!(claims["sub"], "https://github.com/jackgeek/climon2");
        assert_eq!(claims.as_object().unwrap().len(), 3);
    }

    /// N29, THR-15: a home has no key until one is asked for. The first
    /// asking makes it, owner-only, and every later one reads the same.
    #[test]
    fn the_key_is_made_once_on_first_use_in_an_owner_only_file() {
        let (_folder, store) = store();
        let file = store.directory().join(FILE);
        assert!(!file.exists());
        let made = Key::of(&store, counted).unwrap();
        key_files::assert_owner_only_file(&file);
        let mut expected = [0; PRIVATE];
        counted(&mut expected).unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), expected);
        let unused: Random = |_| panic!("a home that has a key draws no other");
        let read = Key::of(&store, unused).unwrap();
        assert_eq!(read.public(), made.public());
        // The public half of the private key that was drawn.
        let public = SigningKey::from_slice(&expected).unwrap();
        let public = public.verifying_key().to_sec1_point(false);
        assert_eq!(b64(&made.public()), public.as_bytes());
    }

    /// A file that holds no key is damage: it is neither used nor
    /// replaced. Random bytes that fail or are no key make no file.
    #[test]
    fn a_damaged_key_file_is_neither_used_nor_replaced() {
        let (_folder, store) = store();
        let file = store.directory().join(FILE);
        for damage in [&[7; 31][..], &[0; 32], &[0xff; 32], &[7; 33]] {
            store.store(FILE, damage).unwrap();
            let error = Key::of(&store, counted).err().unwrap();
            assert_eq!(error.kind(), io::ErrorKind::InvalidData);
            assert_eq!(
                error.to_string(),
                "notification.key is damaged: no notification is sent"
            );
            assert_eq!(std::fs::read(&file).unwrap(), damage);
        }
        std::fs::remove_file(&file).unwrap();
        let failing: Random = |_| Err(io::Error::other("no random bytes"));
        assert_eq!(
            Key::of(&store, failing).err().unwrap().to_string(),
            "no random bytes"
        );
        let nothing: Random = |_| Ok(());
        assert_eq!(
            Key::of(&store, nothing).err().unwrap().to_string(),
            "the random bytes drawn are no key"
        );
        assert!(!file.exists());
    }
}
