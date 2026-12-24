//! The transport stand-in (spec #1300, Testing Decisions; ADR 0017): a
//! test-only HTTPS front on this machine that gives a web monitor a
//! public address. It is never shipped.
//!
//! - [`Transport::open`] makes a front for one host name, on a port of
//!   its own, with a certificate made for that name there and then.
//!   [`Transport::address`] is the public address to list in
//!   `web.addresses`, and [`Transport::forward_to`] names the web monitor
//!   it carries to, once that one listens.
//! - The front speaks TLS 1.3 to whoever connects, and plain HTTP to the
//!   web monitor on loopback, as a real transport does. It treats the
//!   address headers of each connection's request as its [`Headers`] say
//!   ([`headers`]), and carries every other byte, in both directions, as
//!   it came.
//! - **A front that alters traffic.** One made by
//!   [`Transport::open_changing`] changes one byte of each file whose
//!   path ends as it is told, on its way to the browser ([`alter`]).
//! - **When it reaches the web monitor.** A front made by
//!   [`Transport::open`] connects to the web monitor once a request's
//!   first line and headers have come over TLS. One made by
//!   [`Transport::open_connecting_first`] connects for every connection
//!   it accepts, before anything has come, and in the order it accepted
//!   them: a visitor that never finishes its TLS handshake then holds a
//!   connection of the web monitor, which ends it as it ends any that
//!   says nothing. When the web monitor ends such a connection, the front
//!   ends the visitor's.
//! - **Trust.** The certificate is signed by itself and exists only in
//!   the memory of the test that opened the front. Nothing vouches for it
//!   but the test: [`Transport::door`] is a plain port whose connections
//!   are carried to the front over TLS by a client that trusts exactly
//!   that certificate, for exactly that name, so that a test program
//!   which speaks plain HTTP reaches the web monitor as a browser that
//!   trusts the front would. [`Transport::certificate_pem`] is the
//!   certificate for a real browser that a test tells to trust it. No
//!   released program holds the certificate, its key or a way to accept
//!   it.
//!
//! The stand-in waits for nothing but bytes: it has no timer.
pub mod alter;
pub mod headers;

pub use headers::{Forwarded, Header, Headers};

use alter::Answer;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use headers::Ends;
use rustls::{
    ClientConfig, ClientConnection, ConnectionCommon, RootCertStore, ServerConfig,
    ServerConnection,
    crypto::aws_lc_rs,
    pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName},
};
use std::{
    io::{self, Read, Write},
    net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream},
    ops::DerefMut,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};

/// The most bytes of a request the front holds while it looks for the
/// end of the first line and headers. A request with more is carried as
/// it came.
const HEAD_MOST: usize = 64 * 1024;

/// How many bytes are carried at a time.
const PIECE: usize = 16 * 1024;

/// What every connection of one front shares.
struct Route {
    /// The host name the front answers for.
    name: String,
    /// The front's own port.
    port: u16,
    headers: Headers,
    /// Whether the web monitor is connected to before anything has come
    /// over TLS.
    first: bool,
    /// How the path of a file ends of which one byte is changed on its
    /// way to the browser. None for a front that changes nothing.
    changes: Option<String>,
    /// The web monitor's listener, once it is known.
    backend: OnceLock<SocketAddr>,
}

impl Route {
    /// The front's public address as `Host` names it.
    fn host(&self) -> String {
        format!("{}:{}", self.name, self.port)
    }

    /// Whether one byte is changed of the answer to the request with the
    /// first line and headers `head`.
    fn changes(&self, head: &[u8]) -> bool {
        let ending = self.changes.as_deref().zip(alter::path(head));
        ending.is_some_and(|(ending, path)| path.ends_with(ending))
    }

    /// A new connection to the web monitor.
    fn connected(&self) -> io::Result<TcpStream> {
        let backend = self.backend.get().ok_or(io::ErrorKind::NotConnected)?;
        let plain = TcpStream::connect(backend)?;
        plain.set_nodelay(true)?;
        Ok(plain)
    }
}

/// A transport stand-in: one HTTPS front, and the door of a client that
/// trusts it.
pub struct Transport {
    route: Arc<Route>,
    front: SocketAddr,
    door: SocketAddr,
    /// The front's certificate, as DER.
    certificate: Vec<u8>,
}

impl Transport {
    /// Opens a front that answers for the host name `name` and treats the
    /// address headers as `headers` say. It carries nothing until
    /// [`Self::forward_to`] names the web monitor.
    ///
    /// # Panics
    ///
    /// When loopback has no free port, or `name` is no host name.
    #[must_use]
    pub fn open(name: &str, headers: Headers) -> Self {
        Self::opened(name, headers, false, None)
    }

    /// As [`Self::open`], with a front that alters traffic: of each file
    /// whose path ends with `ending`, one byte is not the one the web
    /// monitor sent when it reaches the browser ([`alter`]).
    ///
    /// # Panics
    ///
    /// When loopback has no free port, or `name` is no host name.
    #[must_use]
    pub fn open_changing(name: &str, headers: Headers, ending: &str) -> Self {
        Self::opened(name, headers, false, Some(ending.to_owned()))
    }

    /// As [`Self::open`], with a front that connects to the web monitor
    /// for every connection it accepts, before anything has come over
    /// TLS, in the order it accepted them. The door's connections reach
    /// the front in the order they came to the door.
    ///
    /// # Panics
    ///
    /// When loopback has no free port, or `name` is no host name.
    #[must_use]
    pub fn open_connecting_first(name: &str, headers: Headers) -> Self {
        Self::opened(name, headers, true, None)
    }

    fn opened(name: &str, headers: Headers, first: bool, changes: Option<String>) -> Self {
        let made = rcgen::generate_simple_self_signed(vec![name.to_owned()])
            .unwrap_or_else(|error| panic!("a certificate for {name}: {error}"));
        let certificate = made.cert.der().clone();
        let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(made.key_pair.serialize_der()));
        let front = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("a port for the front");
        let door = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("a port for the door");
        let (front_at, door_at) = (address_of(&front), address_of(&door));
        let route = Arc::new(Route {
            name: name.to_owned(),
            port: front_at.port(),
            headers,
            first,
            changes,
            backend: OnceLock::new(),
        });
        let server = Arc::new(server(certificate.clone(), key));
        let client = Arc::new(trusting(std::slice::from_ref(&certificate)));
        let (connecting, fronted) = (Arc::clone(&route), Arc::clone(&route));
        each_connection(
            front,
            move |_| {
                connecting
                    .first
                    .then(|| connecting.connected().ok())
                    .flatten()
            },
            move |secure, plain| {
                let _ = serve(secure, plain, Arc::clone(&server), &fronted);
            },
        );
        let name = ServerName::try_from(name.to_owned()).expect("a host name");
        each_connection(
            door,
            move |_| TcpStream::connect(front_at),
            move |plain, secure| {
                let _ = enter(plain, secure, Arc::clone(&client), name.clone());
            },
        );
        Self {
            route,
            front: front_at,
            door: door_at,
            certificate: certificate.to_vec(),
        }
    }

    /// Names the web monitor's listener the front carries to. The first
    /// one named stays.
    pub fn forward_to(&self, backend: SocketAddr) {
        let _ = self.route.backend.set(backend);
    }

    /// The public address the front gives a web monitor, as its
    /// `web.addresses` setting lists it and as a browser names it.
    #[must_use]
    pub fn address(&self) -> String {
        format!("https://{}", self.host())
    }

    /// The public address as a `Host` header names it.
    #[must_use]
    pub fn host(&self) -> String {
        self.route.host()
    }

    /// Where the front listens, for a client that speaks TLS itself.
    #[must_use]
    pub fn front(&self) -> SocketAddr {
        self.front
    }

    /// The plain port of a client that trusts the front: what is sent
    /// here reaches the front over TLS, under the front's name.
    #[must_use]
    pub fn door(&self) -> SocketAddr {
        self.door
    }

    /// The front's certificate as DER.
    #[must_use]
    pub fn certificate(&self) -> &[u8] {
        &self.certificate
    }

    /// The front's certificate as PEM, for a browser that a test tells
    /// to trust it.
    #[must_use]
    pub fn certificate_pem(&self) -> String {
        let encoded = STANDARD.encode(&self.certificate);
        let lines: Vec<&str> = encoded
            .as_bytes()
            .chunks(64)
            .map(|line| std::str::from_utf8(line).expect("base64 is ASCII"))
            .collect();
        format!(
            "-----BEGIN CERTIFICATE-----\n{}\n-----END CERTIFICATE-----\n",
            lines.join("\n")
        )
    }
}

fn address_of(listener: &TcpListener) -> SocketAddr {
    listener.local_addr().expect("the listener's address")
}

/// Runs `serve` for each connection `listener` accepts, each on a thread
/// of its own, for as long as the test's process lives. What `first`
/// makes of a connection is made before the next one is accepted, and is
/// given to `serve` with it.
fn each_connection<T: Send + 'static>(
    listener: TcpListener,
    first: impl Fn(&TcpStream) -> T + Send + 'static,
    serve: impl Fn(TcpStream, T) + Send + Sync + 'static,
) {
    let serve = Arc::new(serve);
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let made = first(&stream);
            let serve = Arc::clone(&serve);
            thread::spawn(move || serve(stream, made));
        }
    });
}

/// A TLS 1.3 server that presents `certificate`, whose private key is
/// `key`.
fn server(certificate: CertificateDer<'static>, key: PrivateKeyDer<'static>) -> ServerConfig {
    let builder = ServerConfig::builder_with_provider(Arc::new(aws_lc_rs::default_provider()))
        .with_safe_default_protocol_versions()
        .expect("TLS 1.3");
    builder
        .with_no_client_auth()
        .with_single_cert(vec![certificate], key)
        .expect("the front's own certificate")
}

/// A TLS client that accepts a server only when its certificate is one of
/// `certificates`, for the name it is asked under.
///
/// # Panics
///
/// When one of `certificates` is no certificate.
#[must_use]
pub fn trusting(certificates: &[CertificateDer<'static>]) -> ClientConfig {
    let mut roots = RootCertStore::empty();
    for certificate in certificates {
        roots.add(certificate.clone()).expect("a certificate");
    }
    let builder = ClientConfig::builder_with_provider(Arc::new(aws_lc_rs::default_provider()))
        .with_safe_default_protocol_versions()
        .expect("TLS 1.3");
    builder.with_root_certificates(roots).with_no_client_auth()
}

/// One connection to the front: reads the request's first line and
/// headers, sends them on as the route's [`Headers`] say, and carries the
/// rest both ways. `connected` is its connection to the web monitor when
/// that was made first; the visitor's connection then ends when that one
/// does. Otherwise a connection that sends nothing over TLS, one that is
/// not TLS included, is not carried at all.
fn serve(
    mut secure: TcpStream,
    connected: Option<TcpStream>,
    config: Arc<ServerConfig>,
    route: &Route,
) -> io::Result<()> {
    let asked = Arc::new(AtomicBool::new(false));
    if let Some(plain) = &connected {
        ending_with(plain, &secure, Arc::clone(&asked))?;
    }
    let mut tls = ServerConnection::new(config).map_err(io::Error::other)?;
    let begun = begun(&mut rustls::Stream::new(&mut tls, &mut secure));
    if begun.is_empty() {
        // Whoever sent nothing over TLS reaches no web monitor, or holds
        // its connection no longer.
        if let Some(plain) = connected {
            let _ = plain.shutdown(Shutdown::Both);
        }
        return Ok(());
    }
    asked.store(true, Ordering::Release);
    let mut plain = match connected {
        Some(plain) => plain,
        None => route.connected()?,
    };
    let ends = Ends {
        public: &route.host(),
        port: plain.peer_addr()?.port(),
    };
    let head = headers::head_length(&begun).unwrap_or(0);
    let (head, rest) = begun.split_at(head);
    // A web monitor that answers before it has read all of this may take
    // no more of it: its answer is carried all the same.
    let changes = route.changes(head);
    let mut forwarded = headers::forwarded(head, route.headers, ends);
    if changes {
        forwarded = alter::uncompressed(&forwarded);
    }
    let _ = plain
        .write_all(&forwarded)
        .and_then(|()| plain.write_all(rest));
    carry(tls, secure, plain, changes.then(Answer::default));
    Ok(())
}

/// Ends `secure` when `plain` ends before anything was `asked` of it: a
/// web monitor that ends a connection which asked nothing of it ends the
/// visitor's. Once something was asked, or `plain` sends, this is over,
/// and nothing was taken from `plain`.
fn ending_with(plain: &TcpStream, secure: &TcpStream, asked: Arc<AtomicBool>) -> io::Result<()> {
    let (plain, secure) = (plain.try_clone()?, secure.try_clone()?);
    thread::spawn(move || {
        let sent = plain.peek(&mut [u8::default()]);
        if !sent.is_ok_and(|sent| sent > 0) && !asked.load(Ordering::Acquire) {
            let _ = secure.shutdown(Shutdown::Both);
        }
    });
    Ok(())
}

/// What `stream` sends up to the end of its request's first line and
/// headers, with whatever came with them: less when it ends first, and
/// [`HEAD_MOST`] or more when they do not end.
fn begun(stream: &mut impl Read) -> Vec<u8> {
    let mut begun = Vec::new();
    let mut piece = [u8::default(); PIECE];
    while headers::head_length(&begun).is_none() && begun.len() < HEAD_MOST {
        match stream.read(&mut piece) {
            Ok(read) if read > 0 => begun.extend_from_slice(&piece[..read]),
            _ => break,
        }
    }
    begun
}

/// One connection to the door: carried over `secure`, its connection to
/// the front, by a TLS client of `config` that asks for `name`. A front
/// it does not trust gets nothing, and the connection ends.
fn enter(
    plain: TcpStream,
    secure: io::Result<TcpStream>,
    config: Arc<ClientConfig>,
    name: ServerName<'static>,
) -> io::Result<()> {
    let mut secure = secure?;
    secure.set_nodelay(true)?;
    plain.set_nodelay(true)?;
    let mut tls = ClientConnection::new(config, name).map_err(io::Error::other)?;
    while tls.is_handshaking() {
        tls.complete_io(&mut secure)?;
    }
    carry(tls, secure, plain, None);
    Ok(())
}

/// Carries bytes between `secure`, the TLS connection `tls` runs over,
/// and `plain`, both ways at once, until each side has ended. Returns
/// when what came over TLS has ended. With `changed`, what `plain` sends
/// is an answer of which one byte is changed on the way.
fn carry<C, D>(tls: C, secure: TcpStream, plain: TcpStream, changed: Option<Answer>)
where
    C: DerefMut<Target = ConnectionCommon<D>> + Send + 'static,
{
    let tls = Arc::new(Mutex::new(tls));
    let clones = secure
        .try_clone()
        .and_then(|secure| Ok((secure, plain.try_clone()?)));
    let Ok((secure_out, plain_out)) = clones else {
        return;
    };
    let outward = Arc::clone(&tls);
    thread::spawn(move || encrypt(&outward, &plain_out, &secure_out, changed));
    decrypt(&tls, &secure, &plain);
}

/// Carries what `plain` sends to `secure`, encrypted, until `plain` ends:
/// then the TLS connection is closed in that direction. Nothing is held
/// while a socket is waited on. With `changed`, what `plain` sends passes
/// through it first.
fn encrypt<C, D>(
    tls: &Mutex<C>,
    mut plain: &TcpStream,
    mut secure: &TcpStream,
    mut changed: Option<Answer>,
) where
    C: DerefMut<Target = ConnectionCommon<D>>,
{
    let mut piece = [u8::default(); PIECE];
    loop {
        let read = plain.read(&mut piece).unwrap_or(0);
        if let Some(answer) = &mut changed {
            answer.pass(&mut piece[..read]);
        }
        let mut records = Vec::new();
        {
            let mut tls = tls.lock().expect("the connection");
            if read == 0 {
                tls.send_close_notify();
            } else if tls.writer().write_all(&piece[..read]).is_err() {
                return;
            }
            while tls.wants_write() {
                if tls.write_tls(&mut records).is_err() {
                    return;
                }
            }
        }
        if secure.write_all(&records).is_err() {
            let _ = plain.shutdown(Shutdown::Read);
            return;
        }
        if read == 0 {
            let _ = secure.shutdown(Shutdown::Write);
            return;
        }
    }
}

/// Carries what `secure` sends to `plain`, decrypted, until the TLS
/// connection ends in that direction: then `plain` is ended in it too.
fn decrypt<C, D>(tls: &Mutex<C>, mut secure: &TcpStream, mut plain: &TcpStream)
where
    C: DerefMut<Target = ConnectionCommon<D>>,
{
    let mut piece = [u8::default(); PIECE];
    let mut read = 0;
    loop {
        let (text, open) = decrypted(&mut *tls.lock().expect("the connection"), &piece[..read]);
        if plain.write_all(&text).is_err() || !open {
            break;
        }
        read = secure.read(&mut piece).unwrap_or(0);
        if read == 0 {
            break;
        }
    }
    let _ = plain.shutdown(Shutdown::Write);
}

/// What `tls` makes of `records`, bytes that came over its connection:
/// the text they held, and whether the connection is still open in that
/// direction.
fn decrypted<D>(tls: &mut ConnectionCommon<D>, mut records: &[u8]) -> (Vec<u8>, bool) {
    let mut text = Vec::new();
    loop {
        let fed = records.is_empty() || tls.read_tls(&mut records).is_ok();
        if !fed || tls.process_new_packets().is_err() {
            return (text, false);
        }
        let mut piece = [u8::default(); PIECE];
        loop {
            match tls.reader().read(&mut piece) {
                Ok(read) if read > 0 => text.extend_from_slice(&piece[..read]),
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
                _ => return (text, false),
            }
        }
        if records.is_empty() {
            return (text, true);
        }
    }
}
