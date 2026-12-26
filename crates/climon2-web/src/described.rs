//! What the web monitor says of its addresses when it starts (spec #1300,
//! Serving; resolution #235, item 10; resolution #1014, item 31): for each
//! public address who can read its traffic and, where a transport reported
//! it, whether anyone can reach it, and then the advice to stop the
//! transport with the web monitor. The sentences are those of resolution
//! #938, item 34.
//!
//! What it covers and what it does not: an address the user listed is one
//! the web monitor knows nothing of, so it gets the worst sentence of who
//! reads it, and the web monitor says that it cannot tell who reaches it.
//! `localhost` is served on any port a request names, so the web monitor
//! cannot tell what else forwards to its port, and says so too. It never
//! finds out by itself where it is reachable (ADR 0017).
use crate::transport::{Reach, Reader, Reported};
use climon2_core::config::web::Origin;

/// What follows the last address: resolution #1014, item 31.
const ADVICE: &str = "Stop the transport when you stop the web monitor, and take particular \
    care on a machine other people can log in to.";

/// Under `localhost`.
const FORWARDED: &str = "The web monitor cannot tell what forwards to this port: whatever does \
    is served as localhost, and only a paired browser gets in.";

const DEVICES: &str = "Only your own devices can read this traffic.";
const THIRD_PARTY: &str = "Treat this address as readable and changeable by a third party.";
const GATED: &str = "The provider lets in only the people you allowed; after that, only a \
    paired browser gets in.";
const OPEN: &str = "Anyone who knows this address can reach it; only a paired browser gets in.";

/// Under an address the user listed, of which no transport says anything.
const REACH_UNKNOWN: &str = "The web monitor cannot tell whether this address is open to \
    anyone; only a paired browser gets in.";

/// Before an address.
pub(crate) const ADDRESS: &str = "  ";
/// Before a sentence about the address above it.
pub(crate) const SENTENCE: &str = "      ";
/// Between an address and the transport that reported it.
pub(crate) const TAG: &str = "        ";

/// The lines about the addresses of a web monitor on `port`: `localhost`,
/// each of the `listed` public addresses, each of the `reported` ones,
/// and the advice.
pub(crate) fn lines(port: u16, listed: &[Origin], reported: &[Reported]) -> Vec<String> {
    let mut lines = vec![
        format!("{ADDRESS}http://localhost:{port}"),
        format!("{SENTENCE}{FORWARDED}"),
    ];
    lines.extend(listed.iter().flat_map(hand_listed));
    lines.extend(reported.iter().flat_map(by_transport));
    lines.push(ADVICE.to_owned());
    lines
}

/// An address the user listed: nothing is known of it.
fn hand_listed(address: &Origin) -> [String; 3] {
    [
        format!("{ADDRESS}{address}"),
        format!("{SENTENCE}{THIRD_PARTY}"),
        format!("{SENTENCE}{REACH_UNKNOWN}"),
    ]
}

/// An address a transport reported, with its two sentences, or the one
/// line that says it is not served.
fn by_transport(reported: &Reported) -> Vec<String> {
    let name = reported.transport.as_str();
    let Some(address) = &reported.address else {
        return vec![format!(
            "{ADDRESS}transport {name}: an address it reported is not an \"https://\" origin \
             and is not served"
        )];
    };
    vec![
        format!("{ADDRESS}{address}{TAG}transport {name}"),
        format!("{SENTENCE}{}", reads(reported.reads.as_ref())),
        format!("{SENTENCE}{}", reach(reported.reach)),
    ]
}

/// The sentence of who can read an address: the worst one when it is not
/// known.
fn reads(reader: Option<&Reader>) -> String {
    match reader {
        Some(Reader::Devices) => DEVICES.to_owned(),
        Some(Reader::Provider(provider)) => {
            format!("{provider} can read and change everything sent through this address.")
        }
        None => THIRD_PARTY.to_owned(),
    }
}

/// The sentence of who can reach an address: the worst one when it is not
/// known.
fn reach(reach: Option<Reach>) -> &'static str {
    match reach {
        Some(Reach::Gated) => GATED,
        Some(Reach::Open) | None => OPEN,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use climon2_core::config::web::PluginName;

    const LOCALHOST: [&str; 2] = [
        "  http://localhost:7280",
        "      The web monitor cannot tell what forwards to this port: whatever does is served \
         as localhost, and only a paired browser gets in.",
    ];
    const ADVICE: &str = "Stop the transport when you stop the web monitor, and take particular \
        care on a machine other people can log in to.";

    fn origin(text: &str) -> Origin {
        Origin::parse(text).unwrap()
    }

    fn reported(address: &str, reads: Option<Reader>, reach: Option<Reach>) -> Reported {
        Reported {
            transport: PluginName::parse("tailscale").unwrap(),
            address: Origin::parse(address),
            reads,
            reach,
        }
    }

    /// The lines between those of `localhost` and the advice, which every
    /// start has.
    fn between(port: u16, listed: &[Origin], reported: &[Reported]) -> Vec<String> {
        let mut lines = lines(port, listed, reported);
        assert_eq!(lines.pop().as_deref(), Some(ADVICE));
        assert_eq!(lines[0], format!("  http://localhost:{port}"));
        assert_eq!(lines[1], LOCALHOST[1]);
        lines.split_off(2)
    }

    /// WREQ-06 (R10, A31), with no public address: `localhost` on the
    /// web monitor's port, what the web monitor cannot tell of it, and the
    /// advice.
    #[test]
    fn wreq_06_with_no_public_address_it_names_localhost_and_gives_the_advice() {
        assert_eq!(lines(7280, &[], &[]), [LOCALHOST[0], LOCALHOST[1], ADVICE]);
        assert_eq!(lines(7399, &[], &[])[0], "  http://localhost:7399");
    }

    /// WREQ-06 (R10): each address the user listed is to be treated as
    /// readable and changeable by a third party, and the web monitor says
    /// that it cannot tell who reaches it: no transport reported it.
    #[test]
    fn wreq_06_a_listed_address_is_treated_as_readable_by_a_third_party() {
        let listed = [
            origin("https://web.example.com"),
            origin("https://tunnel.example.net:8443"),
        ];
        let sentences = [
            "      Treat this address as readable and changeable by a third party.",
            "      The web monitor cannot tell whether this address is open to anyone; only a \
             paired browser gets in.",
        ];
        assert_eq!(
            between(7280, &listed, &[]),
            [
                "  https://web.example.com",
                sentences[0],
                sentences[1],
                "  https://tunnel.example.net:8443",
                sentences[0],
                sentences[1],
            ]
        );
    }

    /// WREQ-06 (R10; D34, D36), through the seam: an address a transport
    /// reported is tagged with the transport and followed by the fixed
    /// sentence of each of its two facts. A fact that is missing gets the
    /// worst sentence of its kind. It comes after the listed addresses.
    #[test]
    fn wreq_06_a_reported_address_has_the_sentence_of_each_fact() {
        let devices = "      Only your own devices can read this traffic.";
        let microsoft = "      Microsoft can read and change everything sent through this address.";
        let third = "      Treat this address as readable and changeable by a third party.";
        let gated = "      The provider lets in only the people you allowed; after that, only a \
                     paired browser gets in.";
        let open =
            "      Anyone who knows this address can reach it; only a paired browser gets in.";
        let provider = || Some(Reader::Provider("Microsoft".to_owned()));
        for (reads, reach, sentences) in [
            (Some(Reader::Devices), Some(Reach::Gated), [devices, gated]),
            (Some(Reader::Devices), Some(Reach::Open), [devices, open]),
            (Some(Reader::Devices), None, [devices, open]),
            (provider(), Some(Reach::Gated), [microsoft, gated]),
            (provider(), Some(Reach::Open), [microsoft, open]),
            (provider(), None, [microsoft, open]),
            (None, Some(Reach::Gated), [third, gated]),
            (None, Some(Reach::Open), [third, open]),
            (None, None, [third, open]),
        ] {
            let one = reported("https://box.tail1234.ts.net", reads, reach);
            assert_eq!(
                between(7280, &[], &[one]),
                [
                    "  https://box.tail1234.ts.net        transport tailscale",
                    sentences[0],
                    sentences[1]
                ]
            );
        }
        let listed = [origin("https://web.example.com")];
        let both = [
            reported(
                "https://one.example",
                Some(Reader::Devices),
                Some(Reach::Gated),
            ),
            reported("https://two.example:8443", None, Some(Reach::Open)),
        ];
        let lines = between(7280, &listed, &both);
        let addresses: Vec<&str> = lines.iter().step_by(3).map(String::as_str).collect();
        assert_eq!(
            addresses,
            [
                "  https://web.example.com",
                "  https://one.example        transport tailscale",
                "  https://two.example:8443        transport tailscale",
            ]
        );
        assert_eq!(lines.len(), 9);
    }

    /// T5: what a transport reported that is no address gets one line,
    /// which names the transport and repeats nothing of what it reported.
    #[test]
    fn a_report_that_is_no_address_is_said_to_be_not_served() {
        let refused = reported("https://box.example/\u{1b}[2J", Some(Reader::Devices), None);
        assert_eq!(
            between(7280, &[], &[refused]),
            [
                "  transport tailscale: an address it reported is not an \"https://\" origin and \
              is not served"
            ]
        );
    }
}
