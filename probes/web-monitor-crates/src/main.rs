//! Probe for #1322 and ADR 0024: does each crate the web monitor may link
//! build here, and do the job the ADR trusts it with? Each function does one
//! job once and panics if the crate cannot. It contacts nothing outside this
//! machine.

use aws_lc_rs::{aead, agreement, hkdf, hmac, rand::SecureRandom as _, signature};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use std::io::{Read as _, Write as _};
use std::net::{TcpListener, TcpStream};

fn b64(text: &str) -> Vec<u8> {
    let text: String = text.split_whitespace().collect();
    B64.decode(text).expect("base64url")
}

struct Len(usize);
impl hkdf::KeyType for Len {
    fn len(&self) -> usize {
        self.0
    }
}

fn expand(prk: &hkdf::Prk, info: &[u8], len: usize) -> Vec<u8> {
    let mut out = vec![0; len];
    prk.expand(&[info], Len(len))
        .expect("length")
        .fill(&mut out)
        .expect("fill");
    out
}

/// RFC 8291, section 5 and appendix A: the worked example, byte for byte.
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

    let private = agreement::PrivateKey::from_private_key(&agreement::ECDH_P256, &as_private)
        .expect("sender key");
    assert_eq!(
        private.compute_public_key().expect("public").as_ref(),
        &as_public[..]
    );
    let peer = agreement::UnparsedPublicKey::new(&agreement::ECDH_P256, &ua_public);
    let ecdh = agreement::agree(&private, peer, (), |shared| Ok(shared.to_vec())).expect("ecdh");
    assert_eq!(ecdh, b64("kyrL1jIIOHEzg3sM2ZWRHDRB62YACZhhSlknJ672kSs"));

    let mut key_info = b"WebPush: info\0".to_vec();
    key_info.extend_from_slice(&ua_public);
    key_info.extend_from_slice(&as_public);
    let prk_key = hkdf::Salt::new(hkdf::HKDF_SHA256, &auth).extract(&ecdh);
    let ikm = expand(&prk_key, &key_info, 32);
    assert_eq!(ikm, b64("S4lYMb_L0FxCeq0WhDx813KgSYqU26kOyzWUdsXYyrg"));

    let prk = hkdf::Salt::new(hkdf::HKDF_SHA256, &salt).extract(&ikm);
    let cek = expand(&prk, b"Content-Encoding: aes128gcm\0", 16);
    let nonce = expand(&prk, b"Content-Encoding: nonce\0", 12);
    assert_eq!(cek, b64("oIhVW04MRdy2XN9CiKLxTg"));
    assert_eq!(nonce, b64("4h_95klXJ5E_qnoN"));

    let key = aead::LessSafeKey::new(aead::UnboundKey::new(&aead::AES_128_GCM, &cek).expect("key"));
    let mut record = plaintext.to_vec();
    record.push(2);
    let nonce = aead::Nonce::try_assume_unique_for_key(&nonce).expect("nonce");
    key.seal_in_place_append_tag(nonce, aead::Aad::empty(), &mut record)
        .expect("seal");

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
    println!(
        "web push: RFC 8291 worked example reproduced, {} bytes",
        body.len()
    );
}

/// The credential's 64-byte signature, a passkey's DER signature, VAPID's
/// signing, the passkey challenge's HMAC and random bytes.
fn signatures() {
    let rng = aws_lc_rs::rand::SystemRandom::new();
    let fixed = signature::EcdsaKeyPair::generate(&signature::ECDSA_P256_SHA256_FIXED_SIGNING)
        .expect("generate");
    use signature::KeyPair as _;
    let public = fixed.public_key().as_ref().to_vec();
    assert_eq!((public.len(), public[0]), (65, 4));
    let message = b"climon2 web sign-in\0nonce";
    let signed = fixed.sign(&rng, message).expect("sign");
    assert_eq!(signed.as_ref().len(), 64);
    let verify = |algorithm, signature: &[u8], message: &[u8]| {
        signature::UnparsedPublicKey::new(algorithm, &public)
            .verify(message, signature)
            .is_ok()
    };
    assert!(verify(
        &signature::ECDSA_P256_SHA256_FIXED,
        signed.as_ref(),
        message
    ));
    assert!(!verify(
        &signature::ECDSA_P256_SHA256_FIXED,
        signed.as_ref(),
        b"other"
    ));

    // The same key signing in DER, as an authenticator does.
    let pkcs8 = fixed.to_pkcs8v1().expect("pkcs8");
    let der_pair = signature::EcdsaKeyPair::from_pkcs8(
        &signature::ECDSA_P256_SHA256_ASN1_SIGNING,
        pkcs8.as_ref(),
    )
    .expect("reload");
    let der = der_pair.sign(&rng, message).expect("sign");
    assert_eq!(der.as_ref()[0], 0x30);
    assert!(verify(
        &signature::ECDSA_P256_SHA256_ASN1,
        der.as_ref(),
        message
    ));
    assert!(!verify(
        &signature::ECDSA_P256_SHA256_FIXED,
        der.as_ref(),
        message
    ));

    // A point that is not on the curve is refused.
    let mut off_curve = public.clone();
    off_curve[64] ^= 1;
    assert!(
        signature::UnparsedPublicKey::new(&signature::ECDSA_P256_SHA256_FIXED, &off_curve)
            .verify(message, signed.as_ref())
            .is_err()
    );

    let key = hmac::Key::new(hmac::HMAC_SHA256, &[7; 32]);
    let tag = hmac::sign(&key, b"climon2 web passkey\0");
    assert_eq!(tag.as_ref().len(), 32);
    assert!(hmac::verify(&key, b"climon2 web passkey\0", tag.as_ref()).is_ok());

    let mut nonce = [0u8; 32];
    rng.fill(&mut nonce).expect("random");
    assert_ne!(nonce, [0u8; 32]);
    println!("signatures: fixed and DER ECDSA P-256, HMAC-SHA-256 and random bytes work");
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
    http_and_websocket();
    https_client();
    passkey_structures();
    qr();
}
