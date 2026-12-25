//! What carries a request to a push service: HTTPS, and nothing else
//! (ADR 0020; ADR 0024; resolution #927, item 30).
//!
//! - **HTTPS only.** A request to any other kind of address is not made.
//! - **Certificates are always checked**, against the certificate
//!   authorities of Mozilla's list, compiled in. Nothing on the machine
//!   adds one or turns the check off.
//! - **No redirect is followed.** An answer that redirects is an answer
//!   like any other: its status comes back and nothing more is sent.
//! - **No proxy.** A proxy that the environment names is not used.
//! - **Public addresses only.** A push host whose name leads to a
//!   loopback, private or link-local address is not contacted.
//! - **Bounded.** A send has [`LIMIT`] from its first step to its answer,
//!   and no more than [`ANSWER_MOST`] bytes of an answer's first line and
//!   headers are read. The answer's body is never read. A test build has
//!   no such limit of time: it reaches only the stand-in on its own
//!   machine, and a test never fails for being slow. Whoever has it sent
//!   can end it before that ([`Carrier::cut`]).
//! - **One request a connection.** No connection is kept for another
//!   request.
//!
//! The request says what [`Post`] holds and nothing else: no header names
//! this program or what it would accept in answer.
//!
//! `ureq` writes the request and reads the answer, and `rustls` speaks
//! TLS under it; the web monitor does neither itself.
use super::post::{Carrier, Post};
use std::{
    io,
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
    time::Duration,
};
use ureq::{
    Agent,
    config::{AutoHeaderValue, Config},
    http::Uri,
    tls::{RootCerts, TlsConfig, TlsProvider},
    unversioned::{
        resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver},
        transport::{DefaultConnector, NextTimeout},
    },
};

/// How long one send may take, from looking up the push host to the end
/// of its answer's headers. It is the give-up on a network that does not
/// answer: a release constant, which no setting and no test hook changes.
pub(crate) const LIMIT: Duration = Duration::from_secs(10);

/// The most bytes of an answer's first line and headers that are read.
const ANSWER_MOST: usize = 8 * 1024;

/// What an address of version 4 is when no push service can be at it:
/// this machine, a private network, the link alone, no address at all,
/// every machine of a network, or a group of machines.
const NOT_PUBLIC_V4: [fn(&Ipv4Addr) -> bool; 7] = [
    Ipv4Addr::is_loopback,
    Ipv4Addr::is_private,
    Ipv4Addr::is_link_local,
    Ipv4Addr::is_unspecified,
    Ipv4Addr::is_broadcast,
    Ipv4Addr::is_multicast,
    is_shared,
];

/// The same for an address of version 6.
const NOT_PUBLIC_V6: [fn(&Ipv6Addr) -> bool; 5] = [
    Ipv6Addr::is_loopback,
    Ipv6Addr::is_unspecified,
    Ipv6Addr::is_unique_local,
    Ipv6Addr::is_unicast_link_local,
    Ipv6Addr::is_multicast,
];

/// Whether `address` is in the range that providers share among their
/// customers, `100.64.0.0/10`, which no push service is reached at.
fn is_shared(address: &Ipv4Addr) -> bool {
    let [first, second, ..] = address.octets();
    first == 100 && second & 0xc0 == 64
}

/// Whether a push service can be at `address`: it is none of the
/// addresses that mean this machine or a network of its own. An address
/// of version 4 written as one of version 6 is judged as what it is.
fn is_public(address: IpAddr) -> bool {
    let v4 = |v4: Ipv4Addr| !NOT_PUBLIC_V4.iter().any(|is| is(&v4));
    match address {
        IpAddr::V4(address) => v4(address),
        IpAddr::V6(address) => address
            .to_ipv4_mapped()
            .map_or_else(|| !NOT_PUBLIC_V6.iter().any(|is| is(&address)), v4),
    }
}

/// How the name of a push host becomes the addresses a request may go
/// to.
#[derive(Debug)]
pub(super) enum Route {
    /// As the system looks the name up, and then to public addresses
    /// alone.
    Looked(DefaultResolver),
    /// To the one address given whatever the name, or nowhere at all: a
    /// test build's, which never looks a name up.
    #[cfg(feature = "test-hooks")]
    Fixed(Option<std::net::SocketAddr>),
}

impl Resolver for Route {
    fn resolve(
        &self,
        uri: &Uri,
        config: &Config,
        timeout: NextTimeout,
    ) -> Result<ResolvedSocketAddrs, ureq::Error> {
        let mut kept = self.empty();
        match self {
            Self::Looked(lookup) => {
                let found = lookup.resolve(uri, config, timeout)?;
                let public = found.iter().filter(|found| is_public(found.ip()));
                public.for_each(|found| kept.push(*found));
            }
            #[cfg(feature = "test-hooks")]
            Self::Fixed(address) => address.iter().for_each(|fixed| kept.push(*fixed)),
        }
        if kept.is_empty() {
            return Err(ureq::Error::HostNotFound);
        }
        Ok(kept)
    }
}

/// The settings every request is made with, when certificates are
/// checked against `roots` and a send may take `limit`.
fn settings(roots: RootCerts, limit: Option<Duration>) -> Config {
    let tls = TlsConfig::builder()
        .provider(TlsProvider::Rustls)
        .root_certs(roots)
        .build();
    Agent::config_builder()
        .https_only(true)
        .max_redirects(0)
        .proxy(None)
        .tls_config(tls)
        .timeout_global(limit)
        .max_response_header_size(ANSWER_MOST)
        .max_idle_connections(0)
        .http_status_as_error(false)
        .user_agent(AutoHeaderValue::None)
        .accept(AutoHeaderValue::None)
        .accept_encoding(AutoHeaderValue::None)
        .build()
}

/// The carrier that speaks HTTPS.
pub(super) struct Https(Agent);

impl Https {
    /// One that checks certificates against `roots`, finds a push
    /// host's addresses by `route` and gives a send up after `limit`.
    pub(super) fn through(roots: RootCerts, route: Route, limit: Option<Duration>) -> Self {
        let connector = DefaultConnector::new();
        Self(Agent::with_parts(settings(roots, limit), connector, route))
    }

    /// The one of a shipped web monitor: Mozilla's certificate
    /// authorities, the system's name lookup, and [`LIMIT`].
    #[cfg_attr(
        all(feature = "test-hooks", not(test)),
        expect(dead_code, reason = "a test build reaches the stand-in alone")
    )]
    pub(super) fn shipped() -> Self {
        let route = Route::Looked(DefaultResolver::default());
        Self::through(RootCerts::WebPki, route, Some(LIMIT))
    }
}

/// `error` of a request, of the kind that says that its time was over when
/// that is what it is.
fn failed(error: ureq::Error) -> io::Error {
    match error {
        ureq::Error::Timeout(_) => io::Error::new(io::ErrorKind::TimedOut, error),
        error => io::Error::other(error),
    }
}

impl Carrier for Https {
    fn carry(&self, post: &Post) -> io::Result<u16> {
        let mut request = self.0.post(post.endpoint.text());
        for (name, value) in post.headers() {
            request = request.header(name, value);
        }
        let answer = request.send(post.body.as_slice()).map_err(failed)?;
        Ok(answer.status().as_u16())
    }

    /// A name that is being looked up and a connection that is being made are
    /// not ended by this, but by [`LIMIT`].
    fn cut(&self) {
        self.0.clone().shutdown();
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::push::post::{Endpoint, tests::post};
    use climon2_test_term::push_service::PushService;
    use ureq::tls::Certificate;

    /// The certificate of `service` and no other.
    pub(in crate::push) fn taking(service: &PushService) -> RootCerts {
        RootCerts::new_with_certs(&[Certificate::from_der(service.certificate()).to_owned()])
    }

    /// A carrier that sends every request to `service`, whatever host it
    /// names, takes the certificate of `service` alone and has no limit
    /// of time.
    fn to(service: &PushService) -> Https {
        let route = Route::Fixed(Some(service.address()));
        Https::through(taking(service), route, None)
    }

    /// The request of [`post`], for the address `endpoint`.
    fn post_to(endpoint: &str) -> Post {
        Post {
            endpoint: Endpoint::read(endpoint).unwrap(),
            ..post()
        }
    }

    /// WPUSH-02 (N31, C20): the request reaches the push service over TLS
    /// as one `POST` to the subscription's address, with its sealed body
    /// whole. It asks for one hour and high urgency, and has no `Topic`
    /// and no header beyond these: none names this program or what it
    /// would take in answer.
    #[test]
    fn wpush_02_a_request_arrives_over_tls_whole_with_its_headers_and_no_other() {
        let service = PushService::start();
        let status = to(&service).carry(&post()).unwrap();
        assert_eq!(status, 201);
        let received = service.received();
        assert_eq!(received.len(), 1);
        let request = &received[0];
        assert_eq!(request.method, "POST");
        assert_eq!(request.path, "/push/JzLQ3raZJfFBR0aqvOMsLrt54w4rJUsV");
        assert_eq!(request.body, [1, 2, 3, 0, 255]);
        let mut headers: Vec<(String, &str)> = request
            .headers
            .iter()
            .map(|(name, value)| (name.to_ascii_lowercase(), value.as_str()))
            .collect();
        headers.sort();
        let expected = [
            ("authorization", "vapid t=token, k=key"),
            ("connection", "close"),
            ("content-encoding", "aes128gcm"),
            ("content-length", "5"),
            ("content-type", "application/octet-stream"),
            ("host", "push.example.net"),
            ("ttl", "3600"),
            ("urgency", "high"),
        ];
        let headers: Vec<(&str, &str)> = headers
            .iter()
            .map(|(name, value)| (name.as_str(), *value))
            .collect();
        assert_eq!(headers, expected);
        // A port and a query are part of the address, and are sent.
        let far = post_to("https://web.push.apple.com:8443/a/b?c=d");
        assert_eq!(to(&service).carry(&far).unwrap(), 201);
        let request = &service.received()[1];
        assert_eq!(request.path, "/a/b?c=d");
        assert_eq!(request.header("host"), Some("web.push.apple.com:8443"));
    }

    /// Whatever the push service answers, its status comes back: an
    /// answer that refuses is no failure of the carrier, and one carrier
    /// sends one request after another.
    #[test]
    fn the_status_of_every_answer_comes_back() {
        let service = PushService::start();
        let carrier = to(&service);
        for status in [200, 201, 202, 400, 403, 404, 410, 413, 429, 500, 503] {
            service.answer_with(status);
            assert_eq!(carrier.carry(&post()).unwrap(), status);
        }
        assert_eq!(service.received().len(), 11);
    }

    /// WPUSH-06 (M36): a request that gets no answer ends when it is given
    /// up, before any limit of time, and its carrier makes no other.
    #[test]
    fn wpush_06_a_request_that_is_given_up_ends() {
        let service = PushService::start();
        service.hold(None);
        let carrier = to(&service);
        std::thread::scope(|scope| {
            let sent = scope.spawn(|| carrier.carry(&post()));
            assert_eq!(service.awaited(1).len(), 1);
            assert!(!sent.is_finished());
            carrier.cut();
            assert!(sent.join().unwrap().is_err());
        });
        service.hold_none();
        assert!(carrier.carry(&post()).is_err());
        assert_eq!(service.received().len(), 1);
    }

    /// Only a time that is over is said to be that.
    #[test]
    fn a_time_that_is_over_is_told_from_every_other_failure() {
        let timeout = failed(ureq::Error::Timeout(ureq::Timeout::Global));
        assert_eq!(timeout.kind(), io::ErrorKind::TimedOut);
        let other = failed(ureq::Error::HostNotFound);
        assert_eq!(other.kind(), io::ErrorKind::Other);
    }

    /// WPUSH-03 (N30): a redirect is never followed. The status of the
    /// answer comes back, and nothing is sent to the address it names,
    /// though that is the same push service.
    #[test]
    fn wpush_03_a_redirect_is_not_followed() {
        let service = PushService::start();
        let carrier = to(&service);
        for (sent, status) in (1..).zip([301, 302, 303, 307, 308]) {
            service.answer_as(status, "Location: https://push.example.net/elsewhere\r\n");
            assert_eq!(carrier.carry(&post()).unwrap(), status);
            let received = service.received();
            assert_eq!(received.len(), sent, "{status}");
            assert!(received.iter().all(|request| request.path != "/elsewhere"));
        }
    }

    /// THR-17: a push service is taken only when its certificate leads to
    /// an authority this carrier takes, and is for the host the
    /// subscription names. The stand-in's own certificate is nothing to a
    /// shipped web monitor's authorities, another stand-in's is not this
    /// one's, and a host the certificate is not for is not this push
    /// service. Nothing of the request reaches a server that is refused.
    #[test]
    fn thr_17_a_certificate_is_always_checked_against_the_authorities_and_the_host() {
        let service = PushService::start();
        let route = || Route::Fixed(Some(service.address()));
        let shipped_authorities = Https::through(RootCerts::WebPki, route(), None);
        assert!(shipped_authorities.carry(&post()).is_err());
        let other = PushService::start();
        let others = Https::through(taking(&other), route(), None);
        assert!(others.carry(&post()).is_err());
        let none = Https::through(RootCerts::new_with_certs(&[]), route(), None);
        assert!(none.carry(&post()).is_err());
        let unnamed = post_to("https://push.example.com/a");
        assert!(to(&service).carry(&unnamed).is_err());
        let resembling = post_to("https://a.b.push.apple.com/a");
        assert!(to(&service).carry(&resembling).is_err());
        assert!(service.received().is_empty());
        assert!(other.received().is_empty());
        // The same request, to the host the certificate is for.
        assert_eq!(to(&service).carry(&post()).unwrap(), 201);
    }

    /// What answers without TLS is no push service: the request is not
    /// sent to it.
    #[test]
    fn what_speaks_no_tls_is_sent_nothing() {
        use std::io::{Read as _, Write as _};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let plain = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let _ = stream.write_all(b"HTTP/1.1 201 Created\r\nContent-Length: 0\r\n\r\n");
            let mut sent = Vec::new();
            let _ = stream.read_to_end(&mut sent);
            sent
        });
        let service = PushService::start();
        let carrier = Https::through(taking(&service), Route::Fixed(Some(address)), None);
        assert!(carrier.carry(&post()).is_err());
        drop(carrier);
        let sent = plain.join().unwrap();
        let sent = String::from_utf8_lossy(&sent);
        assert!(!sent.contains("POST") && !sent.contains("vapid"), "{sent}");
    }

    /// An answer whose first line and headers are longer than 8 KiB is
    /// given up, and one within it is read.
    #[test]
    fn an_answer_is_read_up_to_8_kib_of_headers() {
        let service = PushService::start();
        let carrier = to(&service);
        let filler = |bytes: usize| format!("X-Filler: {}\r\n", "y".repeat(bytes));
        service.answer_as(201, &filler(7 * 1024));
        assert_eq!(carrier.carry(&post()).unwrap(), 201);
        service.answer_as(201, &filler(9 * 1024));
        assert!(carrier.carry(&post()).is_err());
        assert_eq!(ANSWER_MOST, 8192);
    }

    /// N30, K10: a push host whose name leads to this machine is not
    /// contacted, though a push service that would be taken listens
    /// there. With nowhere to go nothing is sent either.
    #[test]
    fn wpush_03_a_name_that_leads_to_a_loopback_address_is_not_contacted() {
        let service = PushService::start();
        let port = service.address().port();
        let looked = Route::Looked(DefaultResolver::default());
        let carrier = Https::through(taking(&service), looked, None);
        // The stand-in listens at the port, and the name is looked up on
        // this machine alone: what comes back is that no address was
        // found, before any connection.
        let local = post_to(&format!("https://localhost:{port}/a"));
        let error = carrier.carry(&local).unwrap_err();
        assert_eq!(error.to_string(), "host not found");
        let nowhere = Https::through(taking(&service), Route::Fixed(None), None);
        let error = nowhere.carry(&post()).unwrap_err();
        assert_eq!(error.to_string(), "host not found");
        assert!(service.received().is_empty());
    }

    /// N30, K10: no push service is at an address of this machine, of a
    /// private network or of the link alone, in either version of the
    /// addresses, and one of version 4 written as version 6 is judged as
    /// what it is.
    #[test]
    fn wpush_03_only_a_public_address_is_one_a_push_service_can_be_at() {
        for refused in [
            "127.0.0.1",
            "127.255.255.254",
            "10.0.0.1",
            "172.16.0.1",
            "172.31.255.255",
            "192.168.1.5",
            "169.254.169.254",
            "0.0.0.0",
            "255.255.255.255",
            "224.0.0.1",
            "100.64.0.0",
            "100.100.100.100",
            "100.127.255.255",
            "::1",
            "::",
            "fc00::1",
            "fd12:3456:789a::1",
            "fe80::1",
            "ff02::1",
            "::ffff:127.0.0.1",
            "::ffff:192.168.1.5",
            "::ffff:100.64.0.1",
        ] {
            assert!(!is_public(refused.parse().unwrap()), "{refused}");
        }
        for public in [
            "17.57.144.10",
            "142.250.74.10",
            "8.8.8.8",
            "172.15.255.255",
            "172.32.0.0",
            "192.167.255.255",
            "100.63.255.255",
            "100.128.0.0",
            "101.64.0.1",
            "99.64.0.1",
            "100.0.0.1",
            "2a00:1450:4001::5f",
            "2620:149:a44::10",
            "::ffff:17.57.144.10",
        ] {
            assert!(is_public(public.parse().unwrap()), "{public}");
        }
    }

    /// ADR 0024: what a shipped web monitor sends with. HTTPS only, no
    /// redirect followed, no proxy, certificates checked against
    /// Mozilla's authorities, ten seconds for a send, 8 KiB of an
    /// answer's headers, no connection kept, and no header of its own.
    #[test]
    fn a_shipped_web_monitor_sends_with_the_recorded_settings() {
        let shipped = Https::shipped();
        let config = shipped.0.config();
        assert!(config.https_only());
        assert_eq!(config.max_redirects(), 0);
        assert!(config.proxy().is_none());
        assert_eq!(config.timeouts().global, Some(Duration::from_secs(10)));
        assert_eq!(config.max_response_header_size(), 8 * 1024);
        assert_eq!(config.max_idle_connections(), 0);
        assert!(!config.http_status_as_error());
        let tls = config.tls_config();
        assert!(matches!(tls.provider(), TlsProvider::Rustls));
        assert!(matches!(tls.root_certs(), RootCerts::WebPki));
        assert!(!tls.disable_verification());
        for header in [
            config.user_agent(),
            config.accept(),
            config.accept_encoding(),
        ] {
            assert!(matches!(header, AutoHeaderValue::None), "{header:?}");
        }
        // A test's carrier differs only in what it was given.
        let service = PushService::start();
        let test = to(&service);
        assert_eq!(test.0.config().timeouts().global, None);
        assert!(test.0.config().https_only());
        assert_eq!(test.0.config().max_redirects(), 0);
        assert!(test.0.config().proxy().is_none());
    }
}
