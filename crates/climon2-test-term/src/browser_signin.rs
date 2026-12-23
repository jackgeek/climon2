//! A browser stand-in that signs in on a web monitor's socket (spec #1300,
//! WSIGN-01): it opens the socket as the page does, reads its challenge
//! and answers with a signature of its own key.
//!
//! Everything here is written from the web view protocol's sign-in page
//! and from RFC 6455, and from nothing in the web monitor: the opening
//! request, the frames, the bytes that are signed and the message that
//! carries the signature. So a mistake in the web monitor's reading of
//! the protocol is not repeated here, and the two meet only where both
//! are right. The signature itself is made by the same P-256 library the
//! web monitor checks it with; the web monitor's own tests hold that
//! library to published signatures.
use crate::{
    browser::{self, Request},
    browser_pairing::Browser,
    give_up, web,
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use p256::ecdsa::{Signature, SigningKey, signature::Signer as _};
use std::{
    io::{self, Read as _, Write as _},
    net::{SocketAddr, TcpStream},
};

/// The key RFC 6455 opens its example socket with, and the value its
/// server accepts it with (section 1.3).
const KEY: &str = "dGhlIHNhbXBsZSBub25jZQ==";
const ACCEPT: &str = "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=";
/// The key a browser's frames are masked with here: any four bytes do.
const MASK: [u8; 4] = [0x37, 0xfa, 0x21, 0x3d];

/// The kinds of frame (RFC 6455, section 5.2).
pub const TEXT: u8 = 0x1;
pub const BINARY: u8 = 0x2;
pub const CLOSE: u8 = 0x8;
pub const PING: u8 = 0x9;
pub const PONG: u8 = 0xa;

/// The close codes of the web view protocol.
pub const RELOAD: u16 = 4000;
pub const NOT_PAIRED: u16 = 4003;
pub const VIOLATION: u16 = 4007;

/// The `hello` of a page that the user opened and that shows no session,
/// from the web view protocol's Hello section.
pub const HELLO: &str = "{\"type\":\"hello\",\"opened\":\"user\",\"session\":null,\
                         \"notification\":null,\"report\":{\"visible\":true,\"focused\":true,\
                         \"presence\":\"covered\",\"size\":null,\"scrolled\":false,\
                         \"highlighted\":null}}";
pub const PONG_MESSAGE: &str = "{\"type\":\"pong\"}";
/// No message of the protocol is larger, in either direction.
const MESSAGE_MOST: u64 = 65_536;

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

/// The request that opens the socket of the web monitor named `host`, for
/// a page of `build` at `localhost`, as that page sends it.
#[must_use]
pub fn opening(host: &str, build: &str) -> Request {
    opening_from(&format!("http://{host}"), build)
}

/// The request that opens the socket for a page of `build` that was
/// loaded from `origin`, such as `https://web.example.com`, as that page
/// sends it.
///
/// # Panics
///
/// When `origin` names no scheme.
#[must_use]
pub fn opening_from(origin: &str, build: &str) -> Request {
    let (_, host) = origin.split_once("://").expect("a scheme");
    Request::new("GET", &format!("/socket?build={build}"))
        .host(host)
        .origin(origin)
        .header("Upgrade: websocket")
        .header("Connection: Upgrade")
        .header(&format!("Sec-WebSocket-Key: {KEY}"))
        .header("Sec-WebSocket-Version: 13")
}

/// One frame the web monitor sent.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Frame {
    pub kind: u8,
    pub payload: Vec<u8>,
    /// The frame as it came, byte for byte.
    pub bytes: Vec<u8>,
}

impl Frame {
    /// The text of a text frame.
    #[must_use]
    pub fn text(&self) -> Option<&str> {
        let text = std::str::from_utf8(&self.payload).ok();
        text.filter(|_| self.kind == TEXT)
    }

    /// The code of a close frame that carries a code and nothing more.
    #[must_use]
    pub fn close_code(&self) -> Option<u16> {
        let code: [u8; 2] = self.payload.as_slice().try_into().ok()?;
        (self.kind == CLOSE).then(|| u16::from_be_bytes(code))
    }
}

/// What a socket gave next.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Heard {
    Frame(Frame),
    /// The web monitor ended the connection, or reset it.
    Ended,
}

/// An open socket of a web monitor, from the browser's end.
#[derive(Debug)]
pub struct Socket {
    stream: TcpStream,
    /// The address the socket was opened at, as the browser names it:
    /// its origin.
    address: String,
}

impl Socket {
    /// Sends `request` to the web monitor at `address`. When the answer
    /// is the 101 that opens a socket, checked against RFC 6455 and the
    /// headers every answer carries, gives the socket; and otherwise the
    /// bytes of the answer, read to the end of the connection.
    ///
    /// # Panics
    ///
    /// When the web monitor cannot be reached, a 101 fails a check, or
    /// nothing comes within the give-up limit.
    pub fn open(address: SocketAddr, host: &str, request: &Request) -> Result<Self, Vec<u8>> {
        Self::open_from(address, &format!("http://{host}"), request)
    }

    /// As [`Self::open`], for a page that was loaded from `origin`, which
    /// is what a browser signs in at on this socket.
    ///
    /// # Panics
    ///
    /// As [`Self::open`].
    pub fn open_from(
        address: SocketAddr,
        origin: &str,
        request: &Request,
    ) -> Result<Self, Vec<u8>> {
        Self::open_held(address, origin, request, true)
    }

    /// As [`Self::open_from`], at a program that answers where the web
    /// monitor did and is not it, such as the impostor stand-in: its 101
    /// is held to nothing but opening the socket, as a browser holds it.
    ///
    /// # Errors
    ///
    /// The bytes of an answer that is no upgrade.
    ///
    /// # Panics
    ///
    /// When the program cannot be reached, or nothing comes within the
    /// give-up limit.
    pub fn open_at_another(
        address: SocketAddr,
        origin: &str,
        request: &Request,
    ) -> Result<Self, Vec<u8>> {
        Self::open_held(address, origin, request, false)
    }

    /// Opens the socket, and holds the 101 to the headers every answer
    /// of a web monitor carries when `checked` says so.
    fn open_held(
        address: SocketAddr,
        origin: &str,
        request: &Request,
        checked: bool,
    ) -> Result<Self, Vec<u8>> {
        let mut stream = TcpStream::connect(address)
            .unwrap_or_else(|error| panic!("connect to {address}: {error}"));
        give_up::limit_tcp_reads(&stream);
        stream.set_nodelay(true).expect("send frames at once");
        stream
            .write_all(&request.bytes())
            .expect("send the request");
        let mut head = Vec::new();
        while !head.ends_with(b"\r\n\r\n") {
            let mut byte = [0];
            match stream.read(&mut byte) {
                Ok(1) => head.push(byte[0]),
                Ok(_) | Err(_) => return Err(head),
            }
        }
        if !head.starts_with(b"HTTP/1.1 101 ") {
            let _ = stream.read_to_end(&mut head);
            return Err(head);
        }
        let answer = web::Answer::parse(&head).expect("an HTTP answer");
        assert_eq!(answer.status, "HTTP/1.1 101 Switching Protocols");
        let upgrade = answer.header("Upgrade").expect("one Upgrade header");
        assert!(upgrade.eq_ignore_ascii_case("websocket"), "{answer:#?}");
        let connection = answer.header("Connection").expect("one Connection header");
        assert!(connection.eq_ignore_ascii_case("upgrade"), "{answer:#?}");
        assert_eq!(answer.header("Sec-WebSocket-Accept"), Some(ACCEPT));
        for never in ["Sec-WebSocket-Protocol", "Sec-WebSocket-Extensions"] {
            assert_eq!(answer.header(never), None, "{answer:#?}");
        }
        // The rest is what a web monitor's answer carries.
        if let Some(fault) = browser::upgrade_fault(&answer).filter(|_| checked) {
            panic!("the answer that opens the socket: {fault}\n{answer:#?}");
        }
        Ok(Self {
            stream,
            address: origin.to_owned(),
        })
    }

    /// The address the socket was opened at: what a browser signs in at.
    #[must_use]
    pub fn address(&self) -> &str {
        &self.address
    }

    fn read(&mut self, bytes: &mut [u8], whole: &mut Vec<u8>) -> io::Result<()> {
        self.stream.read_exact(bytes)?;
        whole.extend_from_slice(bytes);
        Ok(())
    }

    /// One frame, read whole.
    fn frame(&mut self) -> io::Result<Frame> {
        let mut bytes = Vec::new();
        let mut start = [0; 2];
        self.read(&mut start, &mut bytes)?;
        assert_eq!(start[0] & 0xf0, 0x80, "a whole frame with no extension");
        assert_eq!(start[1] & 0x80, 0, "a server masks no frame");
        let length = match start[1] {
            126 => {
                let mut length = [0; 2];
                self.read(&mut length, &mut bytes)?;
                usize::from(u16::from_be_bytes(length))
            }
            127 => {
                let mut length = [0; 8];
                self.read(&mut length, &mut bytes)?;
                let length = u64::from_be_bytes(length);
                assert!(length <= MESSAGE_MOST, "a message of {length} bytes");
                length as usize
            }
            short => usize::from(short),
        };
        let mut payload = vec![0; length];
        self.read(&mut payload, &mut bytes)?;
        Ok(Frame {
            kind: start[0] & 0x0f,
            payload,
            bytes,
        })
    }

    /// What the web monitor sent next: a frame, or the end of the
    /// connection.
    ///
    /// # Panics
    ///
    /// When neither comes within the give-up limit, or a frame is not
    /// one a server may send.
    pub fn hear(&mut self) -> Heard {
        match self.frame() {
            Ok(frame) => Heard::Frame(frame),
            Err(error) => {
                let waited = [io::ErrorKind::WouldBlock, io::ErrorKind::TimedOut];
                assert!(!waited.contains(&error.kind()), "the socket gave nothing");
                Heard::Ended
            }
        }
    }

    /// Sends one whole frame of `kind`, masked as a browser's is. False
    /// when the web monitor takes no more.
    pub fn send(&mut self, kind: u8, payload: &[u8]) -> bool {
        let mut frame = vec![0x80 | kind];
        match u16::try_from(payload.len()) {
            Ok(short) if short < 126 => frame.push(0x80 | short as u8),
            Ok(length) => {
                frame.push(0x80 | 126);
                frame.extend(length.to_be_bytes());
            }
            Err(_) => {
                frame.push(0x80 | 127);
                frame.extend((payload.len() as u64).to_be_bytes());
            }
        }
        frame.extend(MASK);
        let masked = payload.iter().zip(MASK.iter().cycle());
        frame.extend(masked.map(|(byte, mask)| byte ^ mask));
        self.stream.write_all(&frame).is_ok()
    }

    /// Sends `text` as one message.
    ///
    /// # Panics
    ///
    /// When the web monitor does not take it.
    pub fn say(&mut self, text: &str) {
        assert!(self.send(TEXT, text.as_bytes()), "the socket took no text");
    }

    /// The message the web monitor sent next.
    ///
    /// # Panics
    ///
    /// When what comes next is not a text message of a JSON object.
    pub fn message(&mut self) -> serde_json::Value {
        let heard = self.hear();
        let Heard::Frame(frame) = &heard else {
            panic!("no message came: {heard:?}");
        };
        let text = frame.text().unwrap_or_else(|| panic!("no text: {frame:?}"));
        let message: serde_json::Value = serde_json::from_str(text).expect("JSON");
        assert!(message["type"].is_string(), "{message}");
        message
    }

    /// The nonce of the challenge the web monitor sends first: its 32
    /// bytes.
    ///
    /// # Panics
    ///
    /// When what comes next is not a challenge as the protocol has it.
    pub fn challenge(&mut self) -> Vec<u8> {
        let message = self.message();
        let members = message.as_object().expect("an object");
        assert_eq!(members.len(), 2, "{message}");
        assert_eq!(message["type"], "challenge");
        let nonce = message["nonce"].as_str().expect("a nonce");
        let nonce = URL_SAFE_NO_PAD.decode(nonce).expect("base64url");
        assert_eq!(nonce.len(), 32, "{message}");
        nonce
    }

    /// What the web monitor sent next that is no `browsers` message. The
    /// list of paired browsers is told again to every web view whenever a
    /// browser connects or leaves, so it may come at any moment while a
    /// test has other connections; a test of the list reads it with
    /// [`Self::message`].
    pub fn hear_past_lists(&mut self) -> Heard {
        loop {
            let heard = self.hear();
            let Heard::Frame(frame) = &heard else {
                return heard;
            };
            let message = frame.text().map(serde_json::from_str::<serde_json::Value>);
            let Some(Ok(message)) = message else {
                return heard;
            };
            if message["type"] != "browsers" {
                return heard;
            }
        }
    }

    /// Asks the web monitor whether it is still there, and returns
    /// whether the next thing it sends is the answer to that. So the web
    /// monitor sent nothing else first but lists of paired browsers
    /// ([`Self::hear_past_lists`]), and still holds the socket.
    pub fn is_open_and_quiet(&mut self) -> bool {
        let asked = b"still there?";
        if !self.send(PING, asked) {
            return false;
        }
        matches!(self.hear_past_lists(), Heard::Frame(frame) if frame.kind == PONG && frame.payload == asked)
    }

    /// The close frame the web monitor sent next, after nothing but lists
    /// of paired browsers ([`Self::hear_past_lists`]). The stand-in
    /// answers it as a browser does, and the web monitor then ends the
    /// connection.
    ///
    /// # Panics
    ///
    /// When what comes next is not a close with a code, or the connection
    /// does not end after it.
    pub fn closed(&mut self) -> Frame {
        let heard = self.hear_past_lists();
        let Heard::Frame(frame) = heard else {
            panic!("the connection ended with no close frame");
        };
        assert!(frame.close_code().is_some(), "no close: {frame:?}");
        let _ = self.send(CLOSE, &frame.payload);
        assert_eq!(self.hear(), Heard::Ended, "after the close");
        frame
    }
}

/// How a browser's answer to its challenge differs from the right one.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Answering {
    /// Not at all.
    Rightly,
    /// It signs for another address than the one it is at.
    AnotherAddress,
    /// One bit of the signature is changed.
    Damaged,
    /// The signature is the right length and all zero.
    Empty,
}

impl Browser {
    /// Opens the socket as its page does.
    ///
    /// # Panics
    ///
    /// When the socket does not open.
    #[must_use]
    pub fn socket(&self) -> Socket {
        self.opened().unwrap_or_else(|answer| {
            panic!("the socket did not open: {}", answer.escape_ascii());
        })
    }

    /// Asks for the socket as its page does: the socket, or the answer
    /// that refused it.
    ///
    /// # Errors
    ///
    /// The bytes of an answer that is no upgrade.
    pub fn opened(&self) -> Result<Socket, Vec<u8>> {
        let origin = self.origin();
        Socket::open_from(
            self.address(),
            &origin,
            &opening_from(&origin, self.build()),
        )
    }

    /// Opens the socket as its page does, at a program that answers
    /// where the web monitor did and is not it: the browser cannot tell.
    ///
    /// # Panics
    ///
    /// When the socket does not open.
    #[must_use]
    pub fn socket_at_another(&self) -> Socket {
        let origin = self.origin();
        let request = opening_from(&origin, self.build());
        Socket::open_at_another(self.address(), &origin, &request).unwrap_or_else(|answer| {
            panic!("the socket did not open: {}", answer.escape_ascii());
        })
    }

    /// Opens the socket as a page that reached the web monitor under the
    /// name `host` does.
    ///
    /// # Panics
    ///
    /// When the socket does not open.
    #[must_use]
    pub fn socket_at(&self, host: &str) -> Socket {
        let request = opening(host, self.build());
        Socket::open(self.address(), host, &request).unwrap_or_else(|answer| {
            panic!("the socket did not open: {}", answer.escape_ascii());
        })
    }

    /// Its answer to the challenge `nonce` on `socket`, right or wrong in
    /// the one way `answering` names. A `nonce` that is another
    /// connection's makes an answer for that connection.
    #[must_use]
    pub fn answer(&self, socket: &Socket, nonce: &[u8], answering: Answering) -> String {
        let public = self.public_key();
        let address = match answering {
            Answering::AnotherAddress => format!("{}0", socket.address()),
            _ => socket.address().to_owned(),
        };
        let bytes = signed_bytes(nonce, &public, &address);
        let mut signature = signature(self.signing_key(), &bytes);
        match answering {
            Answering::Damaged => signature[40] ^= 1,
            Answering::Empty => signature.fill(0),
            _ => {}
        }
        sign_in(&public, &signature)
    }

    /// Opens the socket and signs in on it.
    ///
    /// # Panics
    ///
    /// When the socket does not open or sends no challenge.
    #[must_use]
    pub fn sign_in(&self) -> Socket {
        let mut socket = self.socket();
        let nonce = socket.challenge();
        socket.say(&self.answer(&socket, &nonce, Answering::Rightly));
        socket
    }

    /// Signs in and says `hello`: a web view's socket.
    ///
    /// # Panics
    ///
    /// As [`Self::sign_in`] does.
    #[must_use]
    pub fn view(&self) -> Socket {
        let mut socket = self.sign_in();
        socket.say(HELLO);
        socket
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(hex: &str) -> Vec<u8> {
        let digits: Vec<u8> = hex.bytes().collect();
        let byte = |pair: &[u8]| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16);
        digits.chunks(2).map(|pair| byte(pair).unwrap()).collect()
    }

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

    /// A frame is masked as RFC 6455 has it: its own example, "Hello"
    /// (section 5.7).
    #[test]
    fn a_frame_is_masked_as_rfc_6455_has_it() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let stream = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (mut other, _) = listener.accept().unwrap();
        let mut socket = Socket {
            stream,
            address: String::new(),
        };
        assert!(socket.send(TEXT, b"Hello"));
        let mut sent = [0; 11];
        other.read_exact(&mut sent).unwrap();
        assert_eq!(sent.to_vec(), bytes("818537fa213d7f9f4d5158"));
        // And a server's frames are read as it has them: its unmasked
        // "Hello", a close with a code, and a longer frame.
        other.write_all(&bytes("810548656c6c6f")).unwrap();
        other.write_all(&bytes("88020fa3")).unwrap();
        let long = [bytes("817e0100"), vec![b'a'; 256]].concat();
        other.write_all(&long).unwrap();
        drop(other);
        let Heard::Frame(hello) = socket.hear() else {
            panic!("no frame");
        };
        assert_eq!(hello.text(), Some("Hello"));
        assert_eq!(hello.close_code(), None);
        let Heard::Frame(close) = socket.hear() else {
            panic!("no frame");
        };
        assert_eq!((close.kind, close.close_code()), (CLOSE, Some(4003)));
        assert_eq!(close.bytes, bytes("88020fa3"));
        let Heard::Frame(long) = socket.hear() else {
            panic!("no frame");
        };
        assert_eq!(long.payload.len(), 256);
        assert_eq!(socket.hear(), Heard::Ended);
    }
}
