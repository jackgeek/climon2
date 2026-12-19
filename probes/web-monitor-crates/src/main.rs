//! Probe for #1322 and ADR 0024: does each crate the web monitor may link
//! build here, and do the job the ADR trusts it with? Each function does one
//! job once and panics if the crate cannot. It contacts nothing outside this
//! machine.

use aes_gcm::{Aes128Gcm, aead::AeadInOut as _};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use hkdf::Hkdf;
use hmac::{Hmac, KeyInit as _, Mac as _};
use p256::ecdsa::signature::{Signer as _, Verifier as _};
use p256::ecdsa::{DerSignature, Signature, SigningKey, VerifyingKey};
use p256::elliptic_curve::{Generate as _, sec1::ToSec1Point as _};
use p256::{PublicKey, SecretKey};
use sha2::{Digest as _, Sha256};
use std::io::{Read as _, Write as _};
use std::net::{TcpListener, TcpStream};

fn b64(text: &str) -> Vec<u8> {
    let text: String = text.split_whitespace().collect();
    B64.decode(text).expect("base64url")
}

fn hex(text: &str) -> Vec<u8> {
    let digit = |at: usize| u8::from_str_radix(&text[at..at + 2], 16).expect("hex");
    (0..text.len()).step_by(2).map(digit).collect()
}

fn expand(prk: &Hkdf<Sha256>, info: &[u8], len: usize) -> Vec<u8> {
    let mut out = vec![0; len];
    prk.expand(info, &mut out).expect("length");
    out
}

/// A key agreement key's public half, as the 65 bytes Web Push sends.
fn public_bytes(key: &SecretKey) -> Vec<u8> {
    key.public_key().to_sec1_point(false).as_bytes().to_vec()
}

/// RFC 8291, section 5 and appendix A: the worked example, byte for byte.
/// `p256` loads the example's own sender key, so every step can be compared.
fn web_push_vector() {
    let plaintext = b"When I grow up, I want to be a watermelon";
    let as_private = b64("yfWPiYE-n46HLnH0KqZOF1fJJU3MYrct3AELtAQ-oRw");
    let as_public = b64(
        "BP4z9KsN6nGRTbVYI_c7VJSPQTBtkgcy27mlmlMoZIIg Dll6e3vCYLocInmYWAmS6TlzAC8wEqKK6PBru3jl7A8",
    );
    let ua_public = b64(
        "BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV- JvLexhqUzORcx aOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4",
    );
    let salt = b64("DGv6ra1nlYgDCS1FRnbzlw");
    let auth = b64("BTBZMqHH6r4Tts7J_aSIgg");

    let private = SecretKey::from_slice(&as_private).expect("sender key");
    assert_eq!(public_bytes(&private), as_public);
    let peer = PublicKey::from_sec1_bytes(&ua_public).expect("receiver key");
    let ecdh = private.diffie_hellman(&peer);
    assert_eq!(
        ecdh.raw_secret_bytes().as_slice(),
        b64("kyrL1jIIOHEzg3sM2ZWRHDRB62YACZhhSlknJ672kSs")
    );

    let mut key_info = b"WebPush: info\0".to_vec();
    key_info.extend_from_slice(&ua_public);
    key_info.extend_from_slice(&as_public);
    let prk_key = ecdh.extract::<Sha256>(Some(&auth));
    let ikm = expand(&prk_key, &key_info, 32);
    assert_eq!(ikm, b64("S4lYMb_L0FxCeq0WhDx813KgSYqU26kOyzWUdsXYyrg"));

    let prk = Hkdf::<Sha256>::new(Some(&salt), &ikm);
    let cek = expand(&prk, b"Content-Encoding: aes128gcm\0", 16);
    let nonce = expand(&prk, b"Content-Encoding: nonce\0", 12);
    assert_eq!(cek, b64("oIhVW04MRdy2XN9CiKLxTg"));
    assert_eq!(nonce, b64("4h_95klXJ5E_qnoN"));

    let cipher = Aes128Gcm::new_from_slice(&cek).expect("key");
    let nonce = nonce.as_slice().try_into().expect("nonce");
    let mut record = plaintext.to_vec();
    record.push(2);
    let tag = cipher
        .encrypt_inout_detached(&nonce, b"", record.as_mut_slice().into())
        .expect("seal");
    record.extend_from_slice(&tag);

    let mut body = salt.clone();
    body.extend_from_slice(&4096u32.to_be_bytes());
    body.push(65);
    body.extend_from_slice(&as_public);
    body.extend_from_slice(&record);
    let expected = b64(
        "DGv6ra1nlYgDCS1FRnbzlwAAEABBBP4z9KsN6nGRTbVYI_c7VJSPQTBtkgcy27ml
         mlMoZIIgDll6e3vCYLocInmYWAmS6TlzAC8wEqKK6PBru3jl7A_yl95bQpu6cVPT
         pK4Mqgkf1CXztLVBSt2Ks3oZwbuwXPXLWyouBWLVWGNWQexSgSxsj_Qulcy4a-fN",
    );
    assert_eq!(body, expected);

    // What the web monitor does for each notification: a sender key drawn
    // from the operating system. Both ends then reach one shared secret.
    let sender = SecretKey::try_generate().expect("random key");
    let receiver = SecretKey::try_generate().expect("random key");
    assert_eq!(
        (public_bytes(&sender).len(), public_bytes(&sender)[0]),
        (65, 4)
    );
    assert_ne!(public_bytes(&sender), public_bytes(&receiver));
    assert_eq!(
        sender
            .diffie_hellman(&receiver.public_key())
            .raw_secret_bytes(),
        receiver
            .diffie_hellman(&sender.public_key())
            .raw_secret_bytes()
    );
    // A point that is not on the curve is no key.
    let mut off_curve = ua_public.clone();
    off_curve[64] ^= 1;
    assert!(PublicKey::from_sec1_bytes(&off_curve).is_err());
    println!(
        "web push: RFC 8291 worked example reproduced, {} bytes; a sender key drawn from the system agrees",
        body.len()
    );
}

/// The credential's 64-byte signature, a passkey's DER signature, the
/// passkey challenge's HMAC, SHA-256 and random bytes.
fn signatures() {
    // Signing with a given key gives the known answer of RFC 6979, A.2.5.
    let known = SigningKey::from_slice(&hex(
        "C9AFA9D845BA75166B5C215767B1D6934E50C3DB36E89B127B8A622B120F6721",
    ))
    .expect("signing key");
    let answer: Signature = known.sign(b"sample");
    assert_eq!(
        answer.to_bytes().as_slice(),
        hex(concat!(
            "EFD48B2AACB6A8FD1140DD9CD45E81D69D2C877B56AAF991C34D0EA84EAF3716",
            "F7CB1C942D657C41D436C7A1B6E29F65F3E900DBB9AFF4064DC4AB2F843ACDA8"
        ))
    );

    let key = SigningKey::try_generate().expect("random key");
    let public = key.verifying_key().to_sec1_point(false).as_bytes().to_vec();
    assert_eq!((public.len(), public[0]), (65, 4));
    let message = b"climon2 web sign-in\0nonce";
    let signed: Signature = key.sign(message);
    let fixed = signed.to_bytes();
    assert_eq!(fixed.len(), 64);
    let verifier = VerifyingKey::from_sec1_bytes(&public).expect("public key");
    // Each encoding is read by its own reader, so one is never taken for the other.
    let verify_fixed = |signature: &[u8], message: &[u8]| {
        Signature::from_slice(signature).is_ok_and(|read| verifier.verify(message, &read).is_ok())
    };
    let verify_der = |signature: &[u8], message: &[u8]| {
        DerSignature::from_bytes(signature)
            .is_ok_and(|read| verifier.verify(message, &read).is_ok())
    };
    assert!(verify_fixed(&fixed, message));
    assert!(!verify_fixed(&fixed, b"other"));

    // The same key signing in DER, as an authenticator does.
    let der: DerSignature = key.sign(message);
    let der = der.as_bytes();
    assert_eq!(der[0], 0x30);
    assert!(verify_der(der, message));
    assert!(!verify_der(der, b"other"));
    assert!(!verify_fixed(der, message));
    assert!(!verify_der(&fixed, message));

    // A point that is not on the curve is refused.
    let mut off_curve = public.clone();
    off_curve[64] ^= 1;
    assert!(VerifyingKey::from_sec1_bytes(&off_curve).is_err());

    // SHA-256 of "abc" (FIPS 180-4) and HMAC-SHA-256, RFC 4231 test case 2.
    assert_eq!(
        Sha256::digest(b"abc").as_slice(),
        hex("BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD")
    );
    let mac = |data: &[u8]| {
        let mut mac = Hmac::<Sha256>::new_from_slice(b"Jefe").expect("key");
        mac.update(data);
        mac
    };
    let tag = mac(b"what do ya want for nothing?").finalize().into_bytes();
    assert_eq!(
        tag.as_slice(),
        hex("5BDCC146BF60754E6A042426089575C75A003F089D2739839DEC58B964EC3843")
    );
    assert!(
        mac(b"what do ya want for nothing?")
            .verify_slice(&tag)
            .is_ok()
    );
    assert!(mac(b"something else").verify_slice(&tag).is_err());

    let mut nonce = [[0u8; 32]; 2];
    getrandom::fill(&mut nonce[0]).expect("random");
    getrandom::fill(&mut nonce[1]).expect("random");
    assert_ne!(nonce[0], [0u8; 32]);
    assert_ne!(nonce[0], nonce[1]);
    println!(
        "signatures: RFC 6979 answer reproduced; fixed and DER ECDSA P-256, SHA-256, HMAC-SHA-256 and random bytes work"
    );
}

/// The token that names the web monitor to a push service (RFC 8292): two
/// JSON objects and one ES256 signature, 64 bytes.
fn push_service_token() {
    // The RFC's own example, section 2.4: its token verifies under its key.
    let example = "eyJ0eXAiOiJKV1QiLCJhbGciOiJFUzI1NiJ9.eyJhdWQiOiJodHRwczovL3\
        B1c2guZXhhbXBsZS5uZXQiLCJleHAiOjE0NTM1MjM3NjgsInN1YiI6Im1ha\
        Wx0bzpwdXNoQGV4YW1wbGUuY29tIn0.i3CYb7t4xfxCDquptFOepC9GAu_H\
        LGkMlMuCGSK2rpiUfnK9ojFwDXb1JrErtmysazNjjvW2L9OkSSHzvoD1oA";
    let example_key = b64(
        "BA1Hxzyi1RUM1b5wjxsn7nGxAszw2u61m164i3MrAIxHF6YK5h4SDYic-dR uU_RCPCfA5aq9ojSwk5Y2EmClBPs",
    );
    let verifies = |token: &str, public: &[u8]| {
        let (signed, signature) = token.rsplit_once('.').expect("three parts");
        let signature = Signature::from_slice(&b64(signature)).expect("64 bytes");
        VerifyingKey::from_sec1_bytes(public)
            .expect("public key")
            .verify(signed.as_bytes(), &signature)
            .is_ok()
    };
    assert!(verifies(example, &example_key));

    // The web monitor's own: the same two objects, signed by a key of its own.
    let header = br#"{"typ":"JWT","alg":"ES256"}"#;
    let claims =
        br#"{"aud":"https://push.example.net","exp":1453523768,"sub":"mailto:push@example.com"}"#;
    let signed = format!("{}.{}", B64.encode(header), B64.encode(claims));
    assert_eq!(
        Some(signed.as_str()),
        example.rsplit_once('.').map(|parts| parts.0)
    );
    let key = SigningKey::try_generate().expect("random key");
    let signature: Signature = key.sign(signed.as_bytes());
    let token = format!("{signed}.{}", B64.encode(signature.to_bytes()));
    let public = key.verifying_key().to_sec1_point(false);
    assert!(verifies(&token, public.as_bytes()));
    assert!(!verifies(&token, &example_key));
    println!(
        "push service token: RFC 8292 example verified; an ES256 token written, {} characters",
        token.len()
    );
}

/// One port answers plain HTTP and upgrades to a WebSocket: `httparse`
/// reads the request, the web monitor's own code answers, and `tungstenite`
/// takes the stream over.
fn http_and_websocket() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let address = listener.local_addr().expect("address");
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("accept");
        let mut head = Vec::new();
        let mut byte = [0u8; 1];
        while !head.ends_with(b"\r\n\r\n") {
            stream.read_exact(&mut byte).expect("read");
            head.push(byte[0]);
        }
        let mut headers = [httparse::EMPTY_HEADER; 32];
        let mut request = httparse::Request::new(&mut headers);
        let status = request.parse(&head).expect("parse");
        assert!(status.is_complete());
        assert_eq!(
            (request.method, request.path),
            (Some("GET"), Some("/socket?build=abc"))
        );
        let key = request
            .headers
            .iter()
            .find(|header| header.name.eq_ignore_ascii_case("sec-websocket-key"))
            .expect("key")
            .value;
        let accept = tungstenite::handshake::derive_accept_key(key);
        write!(
            stream,
            "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
        )
        .expect("answer");
        let mut config = tungstenite::protocol::WebSocketConfig::default();
        config.max_message_size = Some(64 * 1024);
        config.max_frame_size = Some(64 * 1024);
        let mut socket = tungstenite::WebSocket::from_raw_socket(
            stream,
            tungstenite::protocol::Role::Server,
            Some(config),
        );
        let message = socket.read().expect("message");
        assert_eq!(message.to_text().expect("text"), "{\"type\":\"hello\"}");
        socket
            .send(tungstenite::Message::binary(vec![1u8, 2, 3]))
            .expect("send");
        // A message over the limit is refused, not buffered.
        assert!(socket.read().is_err());
    });
    let (mut client, response) = tungstenite::client::client(
        format!("ws://{address}/socket?build=abc"),
        TcpStream::connect(address).expect("connect"),
    )
    .expect("handshake");
    assert_eq!(response.status().as_u16(), 101);
    client
        .send(tungstenite::Message::text("{\"type\":\"hello\"}"))
        .expect("send");
    assert_eq!(
        client.read().expect("binary").into_data().as_ref(),
        [1, 2, 3]
    );
    let _ = client.send(tungstenite::Message::binary(vec![0u8; 64 * 1024 + 1]));
    server.join().expect("server");
    println!("http and websocket: one port, httparse then tungstenite, 64 KiB limit enforced");
}

/// The outbound client: HTTPS only, no redirect followed, no proxy read
/// from the environment, roots compiled in.
fn https_client() {
    use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .https_only(true)
        .max_redirects(0)
        .proxy(None)
        .http_status_as_error(false)
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::Rustls)
                .root_certs(RootCerts::WebPki)
                .build(),
        )
        .build()
        .into();
    // Plain HTTP is refused before any connection is made.
    let refused = agent.post("http://127.0.0.1:9/").send(&[0u8; 4][..]);
    assert!(
        matches!(refused, Err(ureq::Error::RequireHttpsOnly(_))),
        "{refused:?}"
    );
    println!("https client: plain HTTP refused, redirects off, no proxy, compiled-in roots");
}

/// A passkey's attestation object and COSE key.
fn passkey_structures() {
    use coset::{AsCborValue as _, CborSerializable as _, iana};
    let key = coset::CoseKeyBuilder::new_ec2_pub_key(
        iana::EllipticCurve::P_256,
        vec![1; 32],
        vec![2; 32],
    )
    .algorithm(iana::Algorithm::ES256)
    .build();
    let mut auth_data = vec![0u8; 37 + 16 + 2];
    auth_data.extend_from_slice(&key.to_vec().expect("encode"));
    auth_data.extend_from_slice(&[0xA0]); // an extensions map follows the key
    let object = ciborium::Value::Map(vec![
        (
            ciborium::Value::Text("fmt".into()),
            ciborium::Value::Text("none".into()),
        ),
        (
            ciborium::Value::Text("attStmt".into()),
            ciborium::Value::Map(vec![]),
        ),
        (
            ciborium::Value::Text("authData".into()),
            ciborium::Value::Bytes(auth_data),
        ),
    ]);
    let mut encoded = Vec::new();
    ciborium::into_writer(&object, &mut encoded).expect("encode");

    let decoded: ciborium::Value = ciborium::from_reader(&encoded[..]).expect("decode");
    let ciborium::Value::Map(entries) = decoded else {
        panic!("map")
    };
    let auth_data = entries
        .iter()
        .find_map(|(name, value)| (name.as_text() == Some("authData")).then(|| value.as_bytes()))
        .flatten()
        .expect("authData");
    let mut rest = &auth_data[37 + 16 + 2..];
    let value: ciborium::Value = ciborium::from_reader(&mut rest).expect("one item");
    assert_eq!(rest, [0xA0], "the reader stops after the key");
    let key = coset::CoseKey::from_cbor_value(value).expect("COSE key");
    assert_eq!(key.kty, coset::KeyType::Assigned(iana::KeyType::EC2));
    assert_eq!(
        key.alg,
        Some(coset::Algorithm::Assigned(iana::Algorithm::ES256))
    );
    let x = key
        .params
        .iter()
        .find(|(label, _)| *label == coset::Label::Int(iana::Ec2KeyParameter::X as i64))
        .and_then(|(_, value)| value.as_bytes())
        .expect("x");
    assert_eq!(x, &vec![1u8; 32]);
    // Truncated input is an error, not a panic.
    assert!(ciborium::from_reader::<ciborium::Value, _>(&encoded[..encoded.len() - 3]).is_err());
    println!("passkey structures: attestation object and COSE key read, trailing data left");
}

fn qr() {
    let code = qrcode::QrCode::new(b"https://buildbox.example.net/#pair=ABCD2345").expect("QR");
    let drawn = code
        .render::<qrcode::render::unicode::Dense1x2>()
        .quiet_zone(true)
        .build();
    let lines = drawn.lines().count();
    assert!(lines > 10);
    println!(
        "{drawn}\nqr: {} modules wide, {lines} terminal lines",
        code.width()
    );
}

fn main() {
    println!(
        "platform: {} {}",
        std::env::consts::OS,
        std::env::consts::ARCH
    );
    web_push_vector();
    signatures();
    push_service_token();
    http_and_websocket();
    https_client();
    passkey_structures();
    qr();
}
