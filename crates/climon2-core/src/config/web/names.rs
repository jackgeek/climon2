//! The names the `web` section holds: the `https` origins a web monitor
//! is served at, the push service hosts it may send to, and the transport
//! plugin it starts (#1142, items 17 and 22; #902, item 2).
use std::fmt;

/// A host name as DNS writes it, in lower case: labels of letters, digits
/// and hyphens, joined by dots. An address, a wildcard, a scheme or a port
/// is not one.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HostName(String);

/// The longest host name DNS allows, in bytes.
const LONGEST_HOST: usize = 253;
/// The longest label of a host name, in bytes.
const LONGEST_LABEL: usize = 63;

impl HostName {
    /// `text` as a host name, if it is one; upper case is read as lower.
    pub fn parse(text: &str) -> Option<Self> {
        let lower = text.to_ascii_lowercase();
        let last = lower.rsplit('.').next().unwrap_or_default();
        let numeric = last.bytes().all(|byte| byte.is_ascii_digit());
        let labels = lower.split('.').all(label);
        (lower.len() <= LONGEST_HOST && labels && !numeric).then_some(Self(lower))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Whether `label` is 1 to 63 letters, digits and hyphens, with no hyphen
/// at either end.
fn label(label: &str) -> bool {
    let sized = (1..=LONGEST_LABEL).contains(&label.len());
    let spelled = label
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-');
    sized && spelled && !label.starts_with('-') && !label.ends_with('-')
}

impl fmt::Display for HostName {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// An `https` origin: a host name and a port, written as a browser writes
/// it, with no port when it is 443 and no path.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Origin {
    host: HostName,
    /// `None` for 443.
    port: Option<u16>,
}

/// The port `https` means when an origin names none.
const HTTPS_PORT: u16 = 443;

impl Origin {
    /// `text` as an origin, if it is `https://`, a host name and an
    /// optional port, and nothing more.
    pub fn parse(text: &str) -> Option<Self> {
        let rest = text.strip_prefix("https://")?;
        let (host, port) = rest
            .split_once(':')
            .map_or(Some((rest, None)), |(host, digits)| {
                port(digits).map(|port| (host, Some(port)))
            })?;
        HostName::parse(host).map(|host| Self {
            host,
            port: port.filter(|port| *port != HTTPS_PORT),
        })
    }

    pub fn host(&self) -> &HostName {
        &self.host
    }

    /// Its port: 443 when the origin names none.
    pub fn port(&self) -> u16 {
        self.port.unwrap_or(HTTPS_PORT)
    }
}

/// `digits` as a port: 1 to 65535, with no sign and no leading zero.
pub fn port(digits: &str) -> Option<u16> {
    let canonical = digits.bytes().all(|digit| digit.is_ascii_digit()) && !digits.starts_with('0');
    digits.parse().ok().filter(|port| canonical && *port != 0)
}

/// What a page at `localhost` names itself with, before its port.
const LOCALHOST: &str = "http://localhost";

/// Whether `address` is `localhost` over plain HTTP as a browser writes
/// it: with a port or with none, and with nothing more.
pub fn is_localhost(address: &str) -> bool {
    let Some(rest) = address.strip_prefix(LOCALHOST) else {
        return false;
    };
    rest.is_empty() || rest.strip_prefix(':').and_then(port).is_some()
}

impl fmt::Display for Origin {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { host, port } = self;
        match port {
            Some(port) => write!(formatter, "https://{host}:{port}"),
            None => write!(formatter, "https://{host}"),
        }
    }
}

/// The transport plugin `web.transport` names, or none.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub enum Transport {
    /// `"none"`: no plugin is started.
    #[default]
    None,
    Plugin(PluginName),
}

/// The word that starts no plugin, which no plugin may have as its name.
const NONE: &str = "none";

impl Transport {
    /// `text` as a transport, if it is `"none"` or a plugin's name.
    pub fn parse(text: &str) -> Option<Self> {
        if text == NONE {
            return Some(Self::None);
        }
        PluginName::parse(text).map(Self::Plugin)
    }

    /// As the file writes it.
    pub fn name(&self) -> &str {
        match self {
            Self::None => NONE,
            Self::Plugin(name) => name.as_str(),
        }
    }
}

/// A transport plugin's name (#902, item 2): 1 to 32 of `a-z`, `0-9` and
/// `-`, starting with a letter.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PluginName(String);

/// The longest plugin name, in bytes.
const LONGEST_PLUGIN: usize = 32;

impl PluginName {
    pub fn parse(text: &str) -> Option<Self> {
        let first = text
            .bytes()
            .next()
            .is_some_and(|first| first.is_ascii_lowercase());
        let named = first && text.bytes().all(plugin_byte) && text != NONE;
        (named && text.len() <= LONGEST_PLUGIN).then(|| Self(text.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Whether `byte` may be in a plugin's name.
fn plugin_byte(byte: u8) -> bool {
    byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-'
}

#[cfg(test)]
mod tests {
    use super::*;

    fn host(text: &str) -> Option<String> {
        HostName::parse(text).map(|host| host.to_string())
    }

    #[test]
    fn a_host_name_is_dns_labels_in_lower_case() {
        let longest_label = "a".repeat(63);
        let longest = [
            &"a".repeat(63)[..],
            &"b".repeat(63),
            &"c".repeat(63),
            &"d".repeat(61),
        ]
        .join(".");
        assert_eq!(longest.len(), 253);
        for (text, expected) in [
            ("fcm.googleapis.com", Some("fcm.googleapis.com")),
            ("Push.Example.COM", Some("push.example.com")),
            ("localhost", Some("localhost")),
            ("a-b.example", Some("a-b.example")),
            ("x1.example.c0m", Some("x1.example.c0m")),
            (&longest_label[..], Some(&longest_label[..])),
            (&longest[..], Some(&longest[..])),
        ] {
            assert_eq!(host(text).as_deref(), expected, "{text}");
        }
        let too_long = format!("{longest}a");
        let label_too_long = "a".repeat(64);
        for text in [
            "",
            ".",
            "example.com.",
            ".example.com",
            "a..b",
            "*.example.com",
            "-a.example",
            "a-.example",
            "a_b.example",
            "1.2.3.4",
            "example.123",
            "[::1]",
            "example.com:443",
            "https://example.com",
            "exämple.com",
            &too_long[..],
            &label_too_long[..],
        ] {
            assert_eq!(host(text), None, "{text}");
        }
    }

    /// WCON-01: `localhost` is recognised on every port a browser can
    /// write, and in no other spelling.
    #[test]
    fn wcon_01_localhost_is_recognised_on_any_port() {
        for address in [
            "http://localhost",
            "http://localhost:1",
            "http://localhost:7280",
            "http://localhost:65535",
        ] {
            assert!(is_localhost(address), "{address}");
        }
        for address in [
            "",
            "localhost",
            "localhost:7280",
            "http://",
            "https://localhost",
            "http://LOCALHOST",
            "http://localhost:",
            "http://localhost:0",
            "http://localhost:07280",
            "http://localhost:65536",
            "http://localhost:80a",
            "http://localhost/",
            "http://localhost:7280/",
            "http://localhost.example.com",
            "http://a.localhost",
            "http://127.0.0.1",
            "http://[::1]:7280",
        ] {
            assert!(!is_localhost(address), "{address}");
        }
    }

    fn origin(text: &str) -> Option<(String, u16)> {
        Origin::parse(text).map(|origin| (origin.to_string(), origin.port()))
    }

    #[test]
    fn an_origin_is_https_a_host_name_and_an_optional_port() {
        let own = |text: &str, port| Some((text.to_owned(), port));
        assert_eq!(
            origin("https://example.com"),
            own("https://example.com", 443)
        );
        assert_eq!(
            origin("https://Example.com:443"),
            own("https://example.com", 443)
        );
        assert_eq!(origin("https://a.example:1"), own("https://a.example:1", 1));
        assert_eq!(
            origin("https://a.example:65535"),
            own("https://a.example:65535", 65535)
        );
        assert_eq!(
            Origin::parse("https://a.example:8443").map(|o| o.host().to_string()),
            Some("a.example".to_owned())
        );
        for text in [
            "",
            "example.com",
            "http://example.com",
            "HTTPS://example.com",
            "https://",
            "https://example.com/",
            "https://example.com/path",
            "https://example.com?query",
            "https://user@example.com",
            "https://example.com:",
            "https://example.com:0",
            "https://example.com:08443",
            "https://example.com:+1",
            "https://example.com:65536",
            "https://example.com:1:2",
            "https://1.2.3.4",
            "https://[::1]:8443",
            "https://*.example.com",
        ] {
            assert_eq!(origin(text), None, "{text}");
        }
    }

    #[test]
    fn a_transport_is_none_or_a_plugin_name() {
        let name = |text: &str| Transport::parse(text).map(|t| t.name().to_owned());
        assert_eq!(Transport::parse("none"), Some(Transport::None));
        assert_eq!(Transport::default().name(), "none");
        let longest = format!("a{}", "-9".repeat(15) + "z");
        assert_eq!(longest.len(), 32);
        for text in ["tailscale", "a", "dev-tunnel2", "a-", &longest[..]] {
            assert_eq!(name(text).as_deref(), Some(text), "{text}");
        }
        let too_long = format!("{longest}a");
        for text in [
            "",
            "None",
            "Tailscale",
            "1abc",
            "-abc",
            "a_b",
            "a.b",
            "a b",
            &too_long[..],
        ] {
            assert_eq!(name(text), None, "{text}");
        }
        assert_eq!(PluginName::parse("none"), None);
    }
}
