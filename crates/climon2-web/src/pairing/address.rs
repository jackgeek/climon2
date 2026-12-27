//! The address a pairing is started for, and the one judgement of whether
//! a browser is at it (spec #2306, stories 104 to 106; WCON-01). A code is
//! good there and nowhere else, whichever place started the pairing.
use crate::request::Addresses;
use climon2_core::config::web::is_localhost;

/// The address a pairing is started for: one a browser can reach this web
/// monitor at. It is made here alone, so no pairing has another.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct PairingAddress(String);

impl PairingAddress {
    /// `address`, written as a browser names it: a public address that is
    /// one of `served`, or `localhost` on any port, because a browser may
    /// reach it through a forward from another local port. None for
    /// anything else.
    pub(crate) fn of(address: &str, served: &Addresses) -> Option<Self> {
        let reached = served.serves(address) || is_localhost(address);
        reached.then(|| Self(address.to_owned()))
    }

    /// The address as its pairing was started for it.
    pub(crate) fn text(&self) -> &str {
        &self.0
    }

    /// Whether the address `came`, which a browser's request was sent to
    /// and which passed the checks of [`crate::request`], is this one: the
    /// same public address byte for byte, or `localhost` for `localhost`,
    /// each on any port.
    pub(crate) fn is(&self, came: &str) -> bool {
        self.0 == came || (is_localhost(&self.0) && is_localhost(came))
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use climon2_core::config::web::Origin;

    const LISTED: [&str; 2] = ["https://web.example.com", "https://web.example.com:8443"];

    fn served() -> Addresses {
        let listed = LISTED.map(|address| Origin::parse(address).unwrap());
        Addresses::new(7280, &listed)
    }

    /// `address` as one that a pairing is started for.
    pub(crate) fn at(address: &str) -> PairingAddress {
        PairingAddress::of(address, &served()).expect("an address that is served")
    }

    /// WCON-01: a pairing is for a public address that is served, exactly
    /// as it is written, or for `localhost` on any port, and for nothing
    /// else.
    #[test]
    fn wcon_01_a_pairing_is_for_a_served_address_or_localhost_on_any_port() {
        for address in LISTED.into_iter().chain([
            "http://localhost:7280",
            "http://localhost:9000",
            "http://localhost",
        ]) {
            assert_eq!(at(address).text(), address);
        }
        for address in [
            "https://localhost:7280",
            "http://localhost:7280/",
            "http://127.0.0.1:7280",
            "http://web.example.com",
            "https://web.example.com:443",
            "https://Web.example.com",
            "https://unlisted.example.org",
            "",
        ] {
            assert_eq!(PairingAddress::of(address, &served()), None, "{address}");
        }
    }

    /// WCON-01: a browser is at a pairing's address when it is at that
    /// public address, host and port, or when both are `localhost`,
    /// whatever their ports.
    #[test]
    fn wcon_01_localhost_on_any_port_is_one_address_and_a_public_one_is_itself() {
        let local = [
            "http://localhost:7280",
            "http://localhost:9000",
            "http://localhost",
        ];
        for one in local {
            for other in local {
                assert!(at(one).is(other), "{one} {other}");
            }
            for public in LISTED {
                assert!(!at(one).is(public), "{one} {public}");
                assert!(!at(public).is(one), "{public} {one}");
            }
        }
        for one in LISTED {
            for other in LISTED {
                assert_eq!(at(one).is(other), one == other, "{one} {other}");
            }
        }
        for came in ["http://127.0.0.1:7280", "https://localhost:7280", ""] {
            assert!(!at("http://localhost:7280").is(came), "{came}");
        }
    }
}
