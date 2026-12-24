//! The transport stand-in carries a connection to a web monitor over TLS
//! and back, treats the address headers as it is told, and is trusted
//! only by a client that was given its certificate.
use climon2_test_term::give_up;
use climon2_transport_stand_in::{Headers, Transport, trusting};
use rustls::{
    ClientConnection, RootCertStore, StreamOwned,
    pki_types::{CertificateDer, ServerName},
};
use std::{
    io::{Read, Write},
    net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream},
    sync::{Arc, mpsc},
    thread,
};

const NAME: &str = "front.example";

/// What stands for a web monitor: for each connection, reads a request's
/// first line and headers, reports them, and then does `after` with the
/// connection.
fn backend(after: impl Fn(TcpStream) + Send + 'static) -> (SocketAddr, mpsc::Receiver<String>) {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let address = listener.local_addr().unwrap();
    let (heads, received) = mpsc::channel();
    thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            give_up::limit_tcp_reads(&stream);
            let mut head = Vec::new();
            while !head.ends_with(b"\r\n\r\n") {
                let mut byte = [u8::default()];
                match stream.read(&mut byte) {
                    Ok(1) => head.push(byte[0]),
                    _ => break,
                }
            }
            let _ = heads.send(String::from_utf8(head).unwrap());
            after(stream);
        }
    });
    (address, received)
}

/// Answers with `answer` and ends the connection.
fn answering(answer: &'static [u8]) -> impl Fn(TcpStream) + Send + 'static {
    move |mut stream| stream.write_all(answer).unwrap()
}

fn connected(address: SocketAddr) -> TcpStream {
    let stream = TcpStream::connect(address).unwrap();
    give_up::limit_tcp_reads(&stream);
    stream
}

/// Everything that comes back for `request` sent to `address`, to the
/// end of the connection.
fn asked(address: SocketAddr, request: &[u8]) -> Vec<u8> {
    let mut stream = connected(address);
    stream.write_all(request).unwrap();
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer).unwrap();
    answer
}

const REQUEST: &str = "GET /x HTTP/1.1\r\nHost: HOST\r\nOrigin: https://HOST\r\n\r\n";
const ANSWER: &[u8] = b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n";

/// Through the door, a request reaches the web monitor with its address
/// headers as the transport was told to treat them, and the answer comes
/// back whole, with the end of the connection after it.
#[test]
fn a_request_is_carried_with_its_headers_as_told_and_the_answer_comes_back() {
    for headers in [Headers::UNCHANGED, Headers::REWRITTEN, Headers::PASSED] {
        let (monitor, heads) = backend(answering(ANSWER));
        let transport = Transport::open(NAME, headers);
        transport.forward_to(monitor);
        let host = transport.host();
        assert_eq!(host, format!("{NAME}:{}", transport.front().port()));
        assert_eq!(transport.address(), format!("https://{host}"));
        let request = REQUEST.replace("HOST", &host);
        assert_eq!(asked(transport.door(), request.as_bytes()), ANSWER);
        let local = format!("localhost:{}", monitor.port());
        let expected = if headers == Headers::UNCHANGED {
            format!(
                "GET /x HTTP/1.1\r\nHost: {host}\r\nOrigin: https://{host}\r\n\
                 X-Forwarded-Host: {host}\r\n\r\n"
            )
        } else if headers == Headers::REWRITTEN {
            format!(
                "GET /x HTTP/1.1\r\nHost: {local}\r\nOrigin: http://{local}\r\n\
                 X-Forwarded-Host: {host}\r\n\r\n"
            )
        } else {
            request.clone()
        };
        assert_eq!(heads.recv().unwrap(), expected, "{headers:?}");
    }
}

/// A front that changes the files whose path ends as it is told sends
/// the request for one on without its `Accept-Encoding` header, and turns
/// over one bit of the eighth byte of the answer's body. A request for
/// any other path, and its answer, pass as they came, and so does
/// everything through a front that changes nothing.
#[test]
fn a_front_that_changes_a_file_changes_one_byte_of_it_and_of_no_other() {
    const FILE: &[u8] = b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\n0123456789";
    const CHANGED: &[u8] = b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\n0123456689";
    let request = |path: &str, host: &str| {
        format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nAccept-Encoding: gzip, br\r\n\r\n")
    };
    let (monitor, heads) = backend(answering(FILE));
    let changing = Transport::open_changing(NAME, Headers::PASSED, ".js");
    changing.forward_to(monitor);
    let host = changing.host();

    let script = request("/assets/main.0f.js", &host);
    assert_eq!(asked(changing.door(), script.as_bytes()), CHANGED);
    let sent = format!("GET /assets/main.0f.js HTTP/1.1\r\nHost: {host}\r\n\r\n");
    assert_eq!(heads.recv().unwrap(), sent);

    for path in ["/assets/main.0f.css", "/assets/main.js.map", "/", "/.js/"] {
        let other = request(path, &host);
        assert_eq!(asked(changing.door(), other.as_bytes()), FILE, "{path}");
        assert_eq!(heads.recv().unwrap(), other, "{path}");
    }

    let plain = Transport::open(NAME, Headers::PASSED);
    plain.forward_to(monitor);
    let script = request("/assets/main.0f.js", &plain.host());
    assert_eq!(asked(plain.door(), script.as_bytes()), FILE);
    assert_eq!(heads.recv().unwrap(), script);
}

/// After the request's headers the connection is carried both ways for
/// as long as both ends keep it, as a WebSocket needs, a megabyte at a
/// time included. When the browser's side ends, so does the web
/// monitor's.
#[test]
fn a_connection_is_carried_both_ways_until_it_ends() {
    let (monitor, heads) = backend(|mut stream| {
        let mut piece = [u8::default(); 4096];
        loop {
            match stream.read(&mut piece) {
                Ok(read) if read > 0 => stream.write_all(&piece[..read]).unwrap(),
                _ => break,
            }
        }
        stream.write_all(b"ended").unwrap();
    });
    let transport = Transport::open(NAME, Headers::UNCHANGED);
    transport.forward_to(monitor);
    let mut stream = connected(transport.door());
    stream
        .write_all(b"GET /socket HTTP/1.1\r\n\r\nfirst")
        .unwrap();
    let mut echoed = [u8::default(); 5];
    stream.read_exact(&mut echoed).unwrap();
    assert_eq!(&echoed, b"first", "what came with the headers is carried");
    assert!(
        heads
            .recv()
            .unwrap()
            .starts_with("GET /socket HTTP/1.1\r\n")
    );
    for round in 0..3_u8 {
        let sent = vec![round; 1024 * 1024];
        let mut writer = stream.try_clone().unwrap();
        let writing = {
            let sent = sent.clone();
            thread::spawn(move || writer.write_all(&sent).unwrap())
        };
        let mut back = vec![u8::default(); sent.len()];
        stream.read_exact(&mut back).unwrap();
        writing.join().unwrap();
        assert!(back == sent, "round {round}");
    }
    stream.shutdown(Shutdown::Write).unwrap();
    let mut last = Vec::new();
    stream.read_to_end(&mut last).unwrap();
    assert_eq!(last, b"ended");
}

/// A TLS client over `stream` that trusts `certificates` and asks for
/// `name`, and what came of its handshake and one request.
fn over_tls(
    front: SocketAddr,
    certificates: &[CertificateDer<'static>],
    name: &str,
) -> std::io::Result<Vec<u8>> {
    let name = ServerName::try_from(name.to_owned()).unwrap();
    let connection = ClientConnection::new(Arc::new(trusting(certificates)), name).unwrap();
    let mut stream = StreamOwned::new(connection, connected(front));
    stream.write_all(b"GET /x HTTP/1.1\r\n\r\n")?;
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer)?;
    Ok(answer)
}

/// The front is trusted by a client that was given its certificate and
/// asks for its name, and by no other: not by one given no certificate
/// or another front's, and not under another name. The certificate as
/// PEM is the same one. What is not TLS gets no answer and reaches no
/// web monitor.
#[test]
fn the_front_is_trusted_only_with_its_certificate_and_under_its_name() {
    let (monitor, heads) = backend(answering(ANSWER));
    let transport = Transport::open(NAME, Headers::PASSED);
    transport.forward_to(monitor);
    let other = Transport::open(NAME, Headers::PASSED);
    let own = CertificateDer::from(transport.certificate().to_vec());
    let foreign = CertificateDer::from(other.certificate().to_vec());
    assert_ne!(own, foreign, "each front has a certificate of its own");
    let front = transport.front();
    assert_eq!(
        over_tls(front, std::slice::from_ref(&own), NAME).unwrap(),
        ANSWER
    );
    assert_eq!(heads.recv().unwrap(), "GET /x HTTP/1.1\r\n\r\n");
    assert!(over_tls(front, &[], NAME).is_err());
    assert!(over_tls(front, &[foreign], NAME).is_err());
    assert!(over_tls(front, std::slice::from_ref(&own), "other.example").is_err());
    let plain = asked(front, b"GET /x HTTP/1.1\r\n\r\n");
    assert!(!plain.starts_with(b"HTTP/"), "{}", plain.escape_ascii());
    assert!(
        heads.try_recv().is_err(),
        "nothing else reached the web monitor"
    );

    let pem = transport.certificate_pem();
    let body: String = pem
        .strip_prefix("-----BEGIN CERTIFICATE-----\n")
        .and_then(|rest| rest.strip_suffix("\n-----END CERTIFICATE-----\n"))
        .expect("a PEM certificate")
        .lines()
        .inspect(|line| assert!(line.len() <= 64, "{line}"))
        .collect();
    let mut roots = RootCertStore::empty();
    let decoded = base64_decoded(&body);
    assert_eq!(decoded, transport.certificate());
    roots.add(CertificateDer::from(decoded)).unwrap();
}

/// Standard base64, decoded by this test's own code.
fn base64_decoded(text: &str) -> Vec<u8> {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let sextets = text.bytes().filter(|byte| *byte != b'=');
    let sextets: Vec<u32> = sextets
        .map(|byte| ALPHABET.iter().position(|one| *one == byte).unwrap() as u32)
        .collect();
    let mut bytes = Vec::new();
    for group in sextets.chunks(4) {
        let bits =
            group.iter().fold(0, |bits, sextet| (bits << 6) | sextet) << (6 * (4 - group.len()));
        let whole = [(bits >> 16) as u8, (bits >> 8) as u8, bits as u8];
        bytes.extend_from_slice(&whole[..group.len() - 1]);
    }
    bytes
}

/// A front that was told of no web monitor carries nothing, and one that
/// was told of two keeps the first.
#[test]
fn a_front_carries_to_the_first_web_monitor_it_is_told_of() {
    let transport = Transport::open(NAME, Headers::PASSED);
    assert!(asked(transport.door(), b"GET /x HTTP/1.1\r\n\r\n").is_empty());
    let (first, _) = backend(answering(b"first"));
    let (second, _) = backend(answering(b"second"));
    transport.forward_to(first);
    transport.forward_to(second);
    assert_eq!(
        asked(transport.door(), b"GET /x HTTP/1.1\r\n\r\n"),
        b"first"
    );
}

/// Whether `stream` ended, having sent nothing more.
fn ended(stream: &mut TcpStream) -> bool {
    match stream.read(&mut [u8::default()]) {
        Ok(read) => read == 0,
        Err(error) => error.kind() == std::io::ErrorKind::ConnectionReset,
    }
}

/// A front that connects first holds one connection of the web monitor
/// for each of its own, in their order, before anything has come over
/// TLS: for a visitor that never begins TLS, one that stops within its
/// handshake and one that stops within its headers. When the web monitor
/// ends a connection that was sent nothing, its visitor's ends too, and
/// no other. When a visitor leaves, its connection of the web monitor
/// ends. A whole request is carried on the connection that was made for
/// it.
#[test]
fn a_front_that_connects_first_holds_a_connection_of_the_web_monitor_for_each_of_its_own() {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let transport = Transport::open_connecting_first(NAME, Headers::UNCHANGED);
    transport.forward_to(listener.local_addr().unwrap());
    let held = || {
        let stream = listener.accept().unwrap().0;
        give_up::limit_tcp_reads(&stream);
        stream
    };
    let mut silent = connected(transport.front());
    let silent_held = held();
    let mut stalled = connected(transport.front());
    stalled.write_all(&[0x16, 0x03, 0x01]).unwrap();
    let stalled_held = held();
    let mut partial = connected(transport.door());
    partial.write_all(b"GET /x HTTP/1.1\r\n").unwrap();
    let partial_held = held();
    let leaving = connected(transport.front());
    let mut left_held = held();

    // Each visitor's connection ends with its own of the web monitor.
    drop(stalled_held);
    assert!(ended(&mut stalled));
    drop(partial_held);
    assert!(ended(&mut partial));
    drop(silent_held);
    assert!(ended(&mut silent));
    drop(leaving);
    assert!(ended(&mut left_held));

    let mut whole = connected(transport.door());
    let host = transport.host();
    let request = REQUEST.replace("HOST", &host);
    whole.write_all(request.as_bytes()).unwrap();
    let mut carried = held();
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        let mut byte = [u8::default()];
        carried.read_exact(&mut byte).unwrap();
        head.push(byte[0]);
    }
    let expected = format!(
        "GET /x HTTP/1.1\r\nHost: {host}\r\nOrigin: https://{host}\r\n\
         X-Forwarded-Host: {host}\r\n\r\n"
    );
    assert_eq!(String::from_utf8(head).unwrap(), expected);
    carried.write_all(ANSWER).unwrap();
    drop(carried);
    let mut answer = Vec::new();
    whole.read_to_end(&mut answer).unwrap();
    assert_eq!(answer, ANSWER);
}
