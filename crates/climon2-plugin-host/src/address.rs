//! The address shapes the host accepts from a plugin (#905, items 25 and
//! 26). A plugin's words are untrusted: each address is checked here, where
//! it comes in, and one outside its shape is dropped. Holding one of these
//! types proves the check was made.
use crate::facts::Facts;
use serde_json::Value;
use std::{
    fmt,
    net::{IpAddr, Ipv6Addr},
};

/// The most characters a host may have.
const LONGEST_HOST: usize = 253;

/// The most characters one label of a DNS name may have.
const LONGEST_LABEL: usize = 63;

/// The most characters a transport address may have.
const LONGEST_TRANSPORT: usize = 255;

pub(crate) const HTTPS: &str = "https://";
const HTTPS_PORT: u16 = 443;

/// A host and a port to dial: a candidate, or a relay's own address. The
/// host is a DNS name or an IP literal of at most 253 characters, loopback
/// included, and the port is from 1 to 65535.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HostPort {
    host: String,
    port: u16,
}

impl HostPort {
    /// The host and port `given` holds in its `host` and `port` fields, if
    /// both are there and in shape.
    pub fn read(given: &Value) -> Option<Self> {
        let host = host_given(given.get("host")?)?;
        let port = port_given(given.get("port")?)?;
        Some(Self { host, port })
    }

    /// The host and port `text` writes as `<host>:<port>`, an IPv6 literal
    /// in brackets, as [`HostPort`] is displayed: how a host tells an
    /// address it may dial as it is from one that only a plugin can use.
    /// The port is 1 to 5 digits.
    pub fn typed(text: &str) -> Option<Self> {
        let (host, port) = text.rsplit_once(':')?;
        let host = host_written(host)?;
        let port = port_written(port)?;
        Some(Self { host, port })
    }

    pub fn host(&self) -> &str {
        &self.host
    }

    pub fn port(&self) -> u16 {
        self.port
    }
}

/// The host `written` before an address's last colon: an IPv6 literal in
/// brackets, or a DNS name or an IPv4 literal as it is.
fn host_written(written: &str) -> Option<String> {
    let bracketed = written
        .strip_prefix('[')
        .and_then(|host| host.strip_suffix(']'));
    let Some(literal) = bracketed else {
        return host_given(&Value::from(written)).filter(|host| !host.contains(':'));
    };
    let literal = literal.parse::<Ipv6Addr>().ok().map(|_| literal);
    literal.map(str::to_owned)
}

/// The host `given` is, if it is a DNS name or an IP literal.
fn host_given(given: &Value) -> Option<String> {
    let host = given.as_str()?;
    let literal = host.parse::<IpAddr>().is_ok();
    (literal || is_name(host)).then(|| host.to_owned())
}

/// The port `given` is, if it is a whole number from 1 to 65535.
fn port_given(given: &Value) -> Option<u16> {
    let port = u16::try_from(given.as_u64()?).ok();
    port.filter(|port| *port != 0)
}

/// `<host>:<port>`, an IPv6 literal in brackets.
impl fmt::Display for HostPort {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { host, port } = self;
        if host.contains(':') {
            write!(formatter, "[{host}]:{port}")
        } else {
            write!(formatter, "{host}:{port}")
        }
    }
}

/// Whether `host` has the form of a DNS name: labels of ASCII letters,
/// digits and hyphens with a dot between them, and no dot at either end.
fn is_name(host: &str) -> bool {
    host.len() <= LONGEST_HOST && host.split('.').all(is_label)
}

fn is_label(label: &str) -> bool {
    let fits = (1..=LONGEST_LABEL).contains(&label.len());
    fits && label
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
}

/// A transport address: 1 to 255 printable ASCII characters, none a space.
/// Only its plugin knows what it means; climon2 never dials it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TransportAddress(String);

impl TransportAddress {
    pub fn read(text: &str) -> Option<Self> {
        let fits = (1..=LONGEST_TRANSPORT).contains(&text.len());
        let printable = text.bytes().all(|byte| byte.is_ascii_graphic());
        (fits && printable).then(|| Self(text.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A web address: an `https` origin with a host name and an optional port,
/// and nothing more. The name is kept in lower case.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WebAddress {
    host: String,
    port: u16,
}

impl WebAddress {
    pub fn read(text: &str) -> Option<Self> {
        let named = text.strip_prefix(HTTPS)?;
        let (host, port) = match named.split_once(':') {
            Some((host, port)) => (host, port_written(port)?),
            None => (named, HTTPS_PORT),
        };
        is_name(host).then(|| Self {
            host: host.to_ascii_lowercase(),
            port,
        })
    }

    pub fn host(&self) -> &str {
        &self.host
    }

    /// The port, 443 when the address names none.
    pub fn port(&self) -> u16 {
        self.port
    }
}

/// The origin as a browser writes it: without the port when it is 443.
impl fmt::Display for WebAddress {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { host, port } = self;
        if *port == HTTPS_PORT {
            write!(formatter, "{HTTPS}{host}")
        } else {
            write!(formatter, "{HTTPS}{host}:{port}")
        }
    }
}

/// The port `digits` write, from 1 to 65535.
fn port_written(digits: &str) -> Option<u16> {
    let written = digits.bytes().all(|byte| byte.is_ascii_digit());
    let port = digits.parse().ok().filter(|port| *port != 0)?;
    written.then_some(port)
}

/// One address of an `up` notice, in the shape its role has.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Address {
    /// The web role's: where a browser reaches the web monitor, and what
    /// the plugin says of it.
    Web(WebAddress, Facts),
    /// The relay end's, when a hub can dial it as it is.
    Dial(HostPort),
    /// The relay end's, when only the hub's plugin can make sense of it.
    Transport(TransportAddress),
}

impl Address {
    /// The web role's address in `given`: its `origin`, and the facts beside
    /// it. No fact makes it unusable.
    pub(crate) fn web(given: &Value) -> Option<Self> {
        let origin = given.get("origin")?.as_str()?;
        WebAddress::read(origin).map(|address| Self::Web(address, Facts::read(given)))
    }

    /// The relay end's address in `given`: its `transport` where it has
    /// one, and otherwise its `host` and `port`.
    pub(crate) fn relay(given: &Value) -> Option<Self> {
        match given.get("transport") {
            Some(transport) => TransportAddress::read(transport.as_str()?).map(Self::Transport),
            None => HostPort::read(given).map(Self::Dial),
        }
    }
}
