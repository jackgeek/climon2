//! The push service stand-in (spec #1300, Testing Decisions; ADR 0020):
//! it receives what a web monitor sends a push service, and opens it as
//! the browser that subscribed would. No test contacts a real push
//! service.
//!
//! Everything here is written from the standards and from nothing in the
//! web monitor: the request of RFC 8030, the token of RFC 8292, and the
//! receiver's side of RFC 8291 and RFC 8188. So a mistake in the web
//! monitor's reading of them is not repeated here. The primitives
//! (P-256, HKDF, AES-128-GCM) are the same libraries the web monitor
//! uses; its own tests hold what it makes with them to the RFCs' worked
//! examples.
//!
//! It listens on a loopback address and speaks plain HTTP: a test build
//! of the web monitor is told its address (`CLIMON2_WEB_PUSH_STAND_IN`),
//! and sends there whatever push service a subscription names.
use crate::give_up;
use aes_gcm::{Aes128Gcm, KeyInit as _, aead::AeadInOut as _};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use hkdf::Hkdf;
use p256::{
    PublicKey, SecretKey,
    ecdsa::{Signature, VerifyingKey, signature::Verifier as _},
    elliptic_curve::{Generate as _, sec1::ToSec1Point as _},
};
use sha2_current::Sha256;
use std::{
    io::{self, Read as _, Write as _},
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, AtomicU16, Ordering},
    },
    thread,
};

/// The variable that tells a test build of the web monitor where the
/// stand-in listens.
pub const VARIABLE: &str = "CLIMON2_WEB_PUSH_STAND_IN";
/// The origin of the push service that the stand-in's subscriptions name.
/// Nothing answers at it: the name is reserved for examples.
pub const ORIGIN: &str = "https://push.example.net";
/// The most bytes of a request that are read.
const REQUEST_MOST: usize = 64 * 1024;

/// One request that came to the stand-in.
#[derive(Clone, Debug)]
pub struct Received {
    pub method: String,
    pub path: String,
    /// The headers, in the order they came, with their names as sent.
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Received {
    /// The value of the header `name`, when the request has it once.
    #[must_use]
    pub fn header(&self, name: &str) -> Option<&str> {
        let mut named = self
            .headers
            .iter()
            .filter(|(header, _)| header.eq_ignore_ascii_case(name));
        let first = named.next()?;
        named.next().is_none().then_some(first.1.as_str())
    }

    /// The names of the headers, in lower case and sorted.
    #[must_use]
    pub fn header_names(&self) -> Vec<String> {
        let mut names: Vec<_> = self
            .headers
            .iter()
            .map(|(name, _)| name.to_ascii_lowercase())
            .collect();
        names.sort();
        names
    }

    /// The token of the `Authorization` header (RFC 8292, section 3),
    /// checked as a push service checks it: its signature is the one of
    /// the key the header names, over its first two parts. The claims as
    /// JSON text, and that key as the text a browser subscribes with.
    ///
    /// # Errors
    ///
    /// Says what is wrong with the header or the token.
    pub fn vapid(&self) -> Result<(String, String), String> {
        let header = self.header("authorization").ok_or("no Authorization")?;
        let rest = header.strip_prefix("vapid t=").ok_or("not vapid")?;
        let (token, key) = rest.split_once(", k=").ok_or("no key")?;
        let parts: Vec<&str> = token.split('.').collect();
        let [header, claims, signature] = parts[..] else {
            return Err("a token has three parts".to_owned());
        };
        let decoded = |part: &str| {
            URL_SAFE_NO_PAD
                .decode(part)
                .map_err(|error| error.to_string())
        };
        if decoded(header)? != br#"{"typ":"JWT","alg":"ES256"}"# {
            return Err("not an ES256 token".to_owned());
        }
        let signature = Signature::from_slice(&decoded(signature)?).map_err(|e| e.to_string())?;
        let public = VerifyingKey::from_sec1_bytes(&decoded(key)?).map_err(|e| e.to_string())?;
        let signed = format!("{header}.{claims}");
        public
            .verify(signed.as_bytes(), &signature)
            .map_err(|_| "the signature is not the key's")?;
        let claims = String::from_utf8(decoded(claims)?).map_err(|e| e.to_string())?;
        Ok((claims, key.to_owned()))
    }
}

/// A browser's side of a subscription: the keys it would keep, and what
/// it would give the web monitor.
pub struct Subscription {
    private: SecretKey,
    auth: [u8; 16],
    path: String,
}

/// What a browser reads in a notification.
#[derive(Debug, Eq, PartialEq)]
pub struct Opened {
    /// The clear text.
    pub clear: Vec<u8>,
    /// How many bytes of padding followed it.
    pub padding: usize,
}

impl Subscription {
    /// A new subscription whose address ends in `name`, with keys of its
    /// own.
    ///
    /// # Panics
    ///
    /// When the operating system gives no random bytes.
    #[must_use]
    pub fn new(name: &str) -> Self {
        let mut auth = [0; 16];
        getrandom(&mut auth);
        Self {
            private: SecretKey::try_generate().expect("a random key"),
            auth,
            path: format!("/send/{name}"),
        }
    }

    /// The address notifications are sent to.
    #[must_use]
    pub fn endpoint(&self) -> String {
        format!("{ORIGIN}{}", self.path)
    }

    /// The address notifications are sent to when the browser's push
    /// service is at `host`, such as `web.push.apple.com`. Nothing is
    /// ever sent to that host: a test build sends to the stand-in alone.
    #[must_use]
    pub fn endpoint_at(&self, host: &str) -> String {
        format!("https://{host}{}", self.path)
    }

    /// The path of that address.
    #[must_use]
    pub fn path(&self) -> &str {
        &self.path
    }

    fn public(&self) -> Vec<u8> {
        let point = self.private.public_key().to_sec1_point(false);
        point.as_bytes().to_vec()
    }

    /// The public key, as a browser gives it.
    #[must_use]
    pub fn p256dh(&self) -> String {
        URL_SAFE_NO_PAD.encode(self.public())
    }

    /// The secret, as a browser gives it.
    #[must_use]
    pub fn auth(&self) -> String {
        URL_SAFE_NO_PAD.encode(self.auth)
    }

    /// Opens `body` as the browser of this subscription does (RFC 8291,
    /// section 4; RFC 8188, section 2): one record, whose keys come from
    /// the sender's key in its header and this subscription's own.
    ///
    /// # Errors
    ///
    /// Says why this browser cannot read `body`.
    pub fn open(&self, body: &[u8]) -> Result<Opened, String> {
        let short = || "shorter than its header".to_owned();
        let (salt, rest) = body.split_at_checked(16).ok_or_else(short)?;
        let (record_size, rest) = rest.split_at_checked(4).ok_or_else(short)?;
        let (key_length, rest) = rest.split_first().ok_or_else(short)?;
        let (sender, record) = rest
            .split_at_checked(usize::from(*key_length))
            .ok_or_else(short)?;
        let record_size = u32::from_be_bytes(record_size.try_into().expect("4 bytes"));
        if record.len() > record_size as usize {
            return Err(format!("more than one record of {record_size} bytes"));
        }
        let sender_key = PublicKey::from_sec1_bytes(sender).map_err(|e| e.to_string())?;
        if sender.len() != 65 {
            return Err("the sender's key is not an uncompressed point".to_owned());
        }
        let shared = self.private.diffie_hellman(&sender_key);

        // RFC 8291, section 3.4.
        let mut key_info = b"WebPush: info\0".to_vec();
        key_info.extend_from_slice(&self.public());
        key_info.extend_from_slice(sender);
        let mut input = [0; 32];
        Hkdf::<Sha256>::new(Some(&self.auth), shared.raw_secret_bytes())
            .expand(&key_info, &mut input)
            .expect("32 bytes");

        // RFC 8188, sections 2.2 and 2.3.
        let derived = Hkdf::<Sha256>::new(Some(salt), &input);
        let (mut key, mut nonce) = ([0; 16], [0; 12]);
        derived
            .expand(b"Content-Encoding: aes128gcm\0", &mut key)
            .expect("16 bytes");
        derived
            .expand(b"Content-Encoding: nonce\0", &mut nonce)
            .expect("12 bytes");

        let sealed = record.len().checked_sub(16).ok_or("no room for a tag")?;
        let (sealed, tag) = record.split_at(sealed);
        let tag: [u8; 16] = tag.try_into().expect("16 bytes");
        let mut clear = sealed.to_vec();
        Aes128Gcm::new_from_slice(&key)
            .expect("a key")
            .decrypt_inout_detached(&nonce.into(), b"", clear.as_mut_slice().into(), &tag.into())
            .map_err(|_| "it does not open with this subscription's keys")?;

        // RFC 8188, section 2: the last record's clear text ends with a
        // byte 2, and only zeros follow it.
        let delimiter = clear
            .iter()
            .rposition(|byte| *byte != 0)
            .filter(|at| clear[*at] == 2)
            .ok_or("no delimiter of a last record")?;
        let padding = clear.len() - delimiter - 1;
        clear.truncate(delimiter);
        Ok(Opened { clear, padding })
    }
}

fn getrandom(bytes: &mut [u8]) {
    climon2_platform::randomness::fill(bytes).expect("random bytes");
}

/// The stand-in while it listens.
pub struct PushService {
    address: SocketAddr,
    received: Arc<Mutex<Vec<Received>>>,
    stopped: Arc<AtomicBool>,
    /// The status it answers with.
    status: Arc<AtomicU16>,
}

impl PushService {
    /// Starts a stand-in on a loopback port of its own, which answers
    /// every request as a push service that took the notification, until
    /// [`Self::answer_with`] has it answer otherwise.
    ///
    /// # Panics
    ///
    /// When it cannot listen.
    #[must_use]
    pub fn start() -> Self {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("a loopback port");
        let address = listener.local_addr().expect("its address");
        let received = Arc::new(Mutex::new(Vec::new()));
        let stopped = Arc::new(AtomicBool::new(false));
        let (kept, stop) = (Arc::clone(&received), Arc::clone(&stopped));
        let status = Arc::new(AtomicU16::new(201));
        let answered = Arc::clone(&status);
        thread::spawn(move || {
            for stream in listener.incoming() {
                if stop.load(Ordering::Acquire) {
                    return;
                }
                let Ok(mut stream) = stream else { continue };
                if let Ok(request) = request(&mut stream) {
                    kept.lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .push(request);
                    let status = answered.load(Ordering::Acquire);
                    let answer = format!("HTTP/1.1 {status} Answered\r\nContent-Length: 0\r\n\r\n");
                    let _ = stream.write_all(answer.as_bytes());
                }
            }
        });
        Self {
            address,
            received,
            stopped,
            status,
        }
    }

    /// Has it answer every request from now on with `status`, such as 410
    /// for a subscription that is gone. It still keeps what it receives.
    pub fn answer_with(&self, status: u16) {
        self.status.store(status, Ordering::Release);
    }

    /// Where it listens: what [`VARIABLE`] is set to.
    #[must_use]
    pub fn address(&self) -> SocketAddr {
        self.address
    }

    /// Every request that came so far, in the order they came.
    #[must_use]
    pub fn received(&self) -> Vec<Received> {
        let received = self.received.lock().unwrap_or_else(PoisonError::into_inner);
        received.clone()
    }

    /// The requests, once `count` have come.
    ///
    /// # Panics
    ///
    /// When fewer have come at the give-up limit.
    #[must_use]
    pub fn awaited(&self, count: usize) -> Vec<Received> {
        give_up::wait_for("requests to the push service stand-in", || {
            Some(self.received()).filter(|received| received.len() >= count)
        })
    }
}

impl Drop for PushService {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Release);
        // Wakes the thread, which then sees that it is stopped.
        let _ = TcpStream::connect(self.address);
    }
}

/// Reads one request from `stream`: its head, by `httparse`, and as many
/// bytes of body as its `Content-Length` says.
fn request(stream: &mut TcpStream) -> io::Result<Received> {
    let mut read = Vec::new();
    let mut buffer = [0; 4096];
    loop {
        let mut headers = [httparse::EMPTY_HEADER; 32];
        let mut parsed = httparse::Request::new(&mut headers);
        let status = parsed.parse(&read).map_err(io::Error::other)?;
        if let httparse::Status::Complete(head) = status {
            let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
            let mut received = Received {
                method: parsed.method.unwrap_or_default().to_owned(),
                path: parsed.path.unwrap_or_default().to_owned(),
                headers: parsed
                    .headers
                    .iter()
                    .map(|header| (header.name.to_owned(), text(header.value)))
                    .collect(),
                body: read[head..].to_vec(),
            };
            let length = received.header("content-length");
            let length: usize = length.and_then(|length| length.parse().ok()).unwrap_or(0);
            if length > REQUEST_MOST {
                return Err(io::Error::other("a body too large for a notification"));
            }
            while received.body.len() < length {
                let count = stream.read(&mut buffer)?;
                if count == 0 {
                    return Err(io::ErrorKind::UnexpectedEof.into());
                }
                received.body.extend_from_slice(&buffer[..count]);
            }
            return Ok(received);
        }
        let count = stream.read(&mut buffer)?;
        read.extend_from_slice(&buffer[..count]);
        if count == 0 || read.len() > REQUEST_MOST {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b64(text: &str) -> Vec<u8> {
        let text: String = text.split_whitespace().collect();
        URL_SAFE_NO_PAD.decode(text).expect("base64url")
    }

    /// The browser of RFC 8291's appendix A.
    fn example_browser() -> Subscription {
        let private = b64("q1dXpw3UpT5VOmu_cf_v6ih07Aems3njxI-JWgLcM94");
        Subscription {
            private: SecretKey::from_slice(&private).unwrap(),
            auth: b64("BTBZMqHH6r4Tts7J_aSIgg").try_into().unwrap(),
            path: "/send/example".to_owned(),
        }
    }

    /// RFC 8291, section 5: the example's body.
    const EXAMPLE: &str = "DGv6ra1nlYgDCS1FRnbzlwAAEABBBP4z9KsN6nGRTbVYI_c7VJSPQTBtkgcy27ml
        mlMoZIIgDll6e3vCYLocInmYWAmS6TlzAC8wEqKK6PBru3jl7A_yl95bQpu6cVPT
        pK4Mqgkf1CXztLVBSt2Ks3oZwbuwXPXLWyouBWLVWGNWQexSgSxsj_Qulcy4a-fN";

    /// The stand-in opens RFC 8291's worked example as its browser does,
    /// so what it opens in a test is opened as the standard says.
    #[test]
    fn the_stand_in_opens_rfc_8291s_example() {
        let browser = example_browser();
        assert_eq!(
            browser.p256dh(),
            "BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4"
        );
        assert_eq!(browser.auth(), "BTBZMqHH6r4Tts7J_aSIgg");
        let opened = browser.open(&b64(EXAMPLE)).unwrap();
        assert_eq!(opened.clear, b"When I grow up, I want to be a watermelon");
        assert_eq!(opened.padding, 0);
    }

    /// A body that was changed anywhere, or that was sealed for another
    /// browser, does not open.
    #[test]
    fn a_changed_body_or_another_browsers_does_not_open() {
        let body = b64(EXAMPLE);
        for at in [0, 15, 20, 22, 85, 86, body.len() - 17, body.len() - 1] {
            let mut changed = body.clone();
            changed[at] ^= 1;
            assert!(example_browser().open(&changed).is_err(), "byte {at}");
        }
        assert!(example_browser().open(&body[..body.len() - 1]).is_err());
        assert!(example_browser().open(&body[..40]).is_err());
        let other = Subscription::new("other");
        assert_eq!(
            other.open(&body).unwrap_err(),
            "it does not open with this subscription's keys"
        );
        assert_eq!(other.endpoint(), "https://push.example.net/send/other");
    }

    /// RFC 8292, section 2.4: the example's request is taken, and one
    /// whose signature is another key's is not.
    #[test]
    fn the_stand_in_checks_a_token_as_rfc_8292s_example_is_made() {
        let token = "eyJ0eXAiOiJKV1QiLCJhbGciOiJFUzI1NiJ9.eyJhdWQiOiJodHRwczovL3\
            B1c2guZXhhbXBsZS5uZXQiLCJleHAiOjE0NTM1MjM3NjgsInN1YiI6Im1ha\
            Wx0bzpwdXNoQGV4YW1wbGUuY29tIn0.i3CYb7t4xfxCDquptFOepC9GAu_H\
            LGkMlMuCGSK2rpiUfnK9ojFwDXb1JrErtmysazNjjvW2L9OkSSHzvoD1oA";
        let key = "BA1Hxzyi1RUM1b5wjxsn7nGxAszw2u61m164i3MrAIxHF6YK5h4SDYic-dRuU_RCPCfA5aq9ojSwk5Y2EmClBPs";
        let with = |authorization: String| Received {
            method: "POST".to_owned(),
            path: "/send/example".to_owned(),
            headers: vec![("Authorization".to_owned(), authorization)],
            body: Vec::new(),
        };
        let (claims, named) = with(format!("vapid t={token}, k={key}")).vapid().unwrap();
        assert_eq!(
            claims,
            r#"{"aud":"https://push.example.net","exp":1453523768,"sub":"mailto:push@example.com"}"#
        );
        assert_eq!(named, key);
        let other = Subscription::new("other").p256dh();
        assert_eq!(
            with(format!("vapid t={token}, k={other}"))
                .vapid()
                .unwrap_err(),
            "the signature is not the key's"
        );
        assert!(with(format!("Bearer {token}")).vapid().is_err());
    }

    /// A request that comes over loopback is kept whole, and answered as
    /// a push service that took it.
    #[test]
    fn a_request_is_kept_whole_and_answered_201() {
        let service = PushService::start();
        let mut stream = TcpStream::connect(service.address()).unwrap();
        stream
            .write_all(b"POST /send/a HTTP/1.1\r\nHost: push.example.net\r\nTTL: 3600\r\nContent-Length: 3\r\n\r\n\x00\x01")
            .unwrap();
        stream.write_all(b"\x02").unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        assert!(answer.starts_with("HTTP/1.1 201 "), "{answer}");
        // Told to answer otherwise, it does from the next request on, and
        // still keeps what it receives.
        service.answer_with(410);
        let mut stream = TcpStream::connect(service.address()).unwrap();
        stream
            .write_all(b"POST /send/b HTTP/1.1\r\nContent-Length: 0\r\n\r\n")
            .unwrap();
        let mut refused = String::new();
        stream.read_to_string(&mut refused).unwrap();
        assert!(refused.starts_with("HTTP/1.1 410 "), "{refused}");
        assert_eq!(service.awaited(2)[1].path, "/send/b");
        service.answer_with(201);
        let received = service.awaited(2);
        assert_eq!(received.len(), 2);
        assert_eq!(
            (received[0].method.as_str(), received[0].path.as_str()),
            ("POST", "/send/a")
        );
        assert_eq!(received[0].header("ttl"), Some("3600"));
        assert_eq!(received[0].header("topic"), None);
        assert_eq!(
            received[0].header_names(),
            ["content-length", "host", "ttl"]
        );
        assert_eq!(received[0].body, [0, 1, 2]);
    }
}
