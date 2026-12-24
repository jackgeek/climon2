//! The transport the user chose (spec #1300, Serving; resolution #235,
//! items 4 and 10; resolution #1142, item 18): the one seam through which
//! a transport plugin is found, started and heard.
//!
//! This release has no plugin machinery, so the web monitor finds none
//! installed ([`NoPlugins`]) and only tests drive the seam. The transport
//! plugin specification
//! ([#895](https://github.com/jackgeek/climon2/issues/895)) drives it
//! later. Until then a `web.transport` other than `none` stops the start.
//!
//! What a plugin reports is taken as it means it and checked in form
//! (#654, items 5, 8 and 22): the web monitor reads each address itself,
//! and a fact it is not told gets the worst sentence of its kind
//! ([`crate::described`]). An address that passes is served for this run
//! only. Nothing here is written to `config.toml`.
use climon2_core::config::web::{Origin, PluginName, Transport};
use serde::{Deserialize, Serialize};
use std::io;

/// The transport plugins that are installed.
pub(crate) trait Plugins {
    /// The installed plugin named `name`, if there is one. It is not
    /// started yet.
    fn installed(&self, name: &PluginName) -> Option<Box<dyn Plugin>>;
}

/// One installed transport plugin.
pub(crate) trait Plugin {
    /// Starts the transport that carries to the web monitor's loopback
    /// port `port`, which is all it is told of the web monitor, and gives
    /// what it reports.
    fn start(&mut self, port: u16) -> Vec<Report>;
}

/// What this release finds installed: nothing.
pub(crate) struct NoPlugins;

impl Plugins for NoPlugins {
    fn installed(&self, _: &PluginName) -> Option<Box<dyn Plugin>> {
        None
    }
}

/// What a plugin says of one address it made, as it said it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Report {
    /// The address, which the web monitor reads itself.
    pub(crate) address: String,
    /// Who can read the traffic. None when the plugin did not say, or said
    /// what the web monitor does not know.
    pub(crate) reads: Option<Reads>,
    /// Who can reach the address. None as for `reads`.
    pub(crate) reach: Option<Reach>,
}

/// Who can read the traffic of an address, as a plugin reports it.
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "only the transport plugin specification's code, and tests, make one"
    )
)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Reads {
    /// The user's own devices only.
    Devices,
    /// The provider, by the name the plugin gave it.
    Provider(String),
}

/// Who can reach an address, as a plugin reports it.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Reach {
    /// The provider lets in only the people the user allowed.
    Gated,
    /// Anyone who knows the address.
    Open,
}

/// The transport plugin the settings name, found installed and not yet
/// started.
pub(crate) struct Chosen {
    name: PluginName,
    plugin: Box<dyn Plugin>,
}

/// The plugin that `transport` names, among `plugins`: none for `"none"`.
/// A name that no installed plugin has refuses the start.
pub(crate) fn chosen(transport: &Transport, plugins: &dyn Plugins) -> io::Result<Option<Chosen>> {
    let Transport::Plugin(name) = transport else {
        return Ok(None);
    };
    let plugin = plugins.installed(name).ok_or_else(|| missing(name))?;
    let name = name.clone();
    Ok(Some(Chosen { name, plugin }))
}

/// Why the web monitor does not start when no installed plugin is named
/// `name`.
fn missing(name: &PluginName) -> io::Error {
    io::Error::other(format!(
        "no transport plugin named \"{}\" is installed (the web.transport setting, or \
         --transport, names it; \"none\" starts no transport)",
        name.as_str()
    ))
}

/// An address a transport reported, as the web monitor took it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Reported {
    /// The plugin that reported it.
    pub(crate) transport: PluginName,
    /// The address, or none when what was reported is not an `https`
    /// origin: that one is not served.
    pub(crate) address: Option<Origin>,
    /// Who can read its traffic, when the web monitor knows.
    pub(crate) reads: Option<Reader>,
    /// Who can reach it, when the web monitor knows.
    pub(crate) reach: Option<Reach>,
}

/// Who can read the traffic of a reported address.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Reader {
    Devices,
    /// The provider's name, cut to what is shown of it.
    Provider(String),
}

/// The most characters of a provider's name that are shown.
const PROVIDER_MOST: usize = 40;

impl Reader {
    /// `reads` as the web monitor shows it. A provider's name is cut to
    /// its first 40 characters that are a space or visible ASCII; a name
    /// with none says nothing of who reads.
    fn of(reads: Reads) -> Option<Self> {
        match reads {
            Reads::Devices => Some(Self::Devices),
            Reads::Provider(name) => {
                let shown = |one: &char| *one == ' ' || one.is_ascii_graphic();
                let name: String = name.chars().filter(shown).take(PROVIDER_MOST).collect();
                let name = name.trim();
                (!name.is_empty()).then(|| Self::Provider(name.to_owned()))
            }
        }
    }
}

impl Chosen {
    /// Starts the transport for the loopback port `port`, and takes what
    /// it reports.
    pub(crate) fn start(mut self, port: u16) -> Vec<Reported> {
        let reports = self.plugin.start(port);
        let taken = |report: Report| Reported {
            transport: self.name.clone(),
            address: Origin::parse(&report.address),
            reads: report.reads.and_then(Reader::of),
            reach: report.reach,
        };
        reports.into_iter().map(taken).collect()
    }
}

/// The addresses of `reported` that are served.
pub(crate) fn served(reported: &[Reported]) -> impl Iterator<Item = &Origin> {
    reported.iter().filter_map(|one| one.address.as_ref())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::{cell::RefCell, rc::Rc};

    /// A plugin stand-in: installed under one name, it reports what the
    /// test gave it and notes each port it was started for.
    #[derive(Clone)]
    pub(crate) struct StandIn {
        pub(crate) name: &'static str,
        pub(crate) reports: Vec<Report>,
        pub(crate) started: Rc<RefCell<Vec<u16>>>,
    }

    impl StandIn {
        pub(crate) fn named(name: &'static str, reports: Vec<Report>) -> Self {
            Self {
                name,
                reports,
                started: Rc::default(),
            }
        }
    }

    impl Plugins for StandIn {
        fn installed(&self, name: &PluginName) -> Option<Box<dyn Plugin>> {
            (name.as_str() == self.name).then(|| Box::new(self.clone()) as Box<dyn Plugin>)
        }
    }

    impl Plugin for StandIn {
        fn start(&mut self, port: u16) -> Vec<Report> {
            self.started.borrow_mut().push(port);
            self.reports.clone()
        }
    }

    pub(crate) fn report(address: &str, reads: Option<Reads>, reach: Option<Reach>) -> Report {
        Report {
            address: address.to_owned(),
            reads,
            reach,
        }
    }

    fn transport(name: &str) -> Transport {
        Transport::parse(name).unwrap()
    }

    fn refusal(found: io::Result<Option<Chosen>>) -> String {
        found.err().expect("the start is refused").to_string()
    }

    /// `"none"` starts no plugin, whatever is installed. A name that no
    /// installed plugin has refuses the start, naming the setting and the
    /// flag: this release finds no plugin installed at all.
    #[test]
    fn a_transport_that_names_no_installed_plugin_refuses_the_start() {
        let installed = StandIn::named("tailscale", Vec::new());
        assert!(chosen(&Transport::None, &installed).unwrap().is_none());
        assert!(chosen(&Transport::None, &NoPlugins).unwrap().is_none());
        assert!(installed.started.borrow().is_empty());
        let said = |name: &str| {
            format!(
                "no transport plugin named \"{name}\" is installed (the web.transport setting, \
                 or --transport, names it; \"none\" starts no transport)"
            )
        };
        let other = chosen(&transport("ngrok"), &installed);
        assert_eq!(refusal(other), said("ngrok"));
        for name in ["tailscale", "devtunnel", "ngrok", "ssh"] {
            let found = chosen(&transport(name), &NoPlugins);
            assert_eq!(refusal(found), said(name));
        }
    }

    /// R10, T3: the chosen plugin is started once, with the loopback port,
    /// only when it is asked to start, and each address it reports is
    /// taken under its name.
    #[test]
    fn the_chosen_plugin_is_started_with_the_port_and_its_reports_are_taken() {
        let reports = vec![
            report(
                "https://box.tail1234.ts.net",
                Some(Reads::Devices),
                Some(Reach::Gated),
            ),
            report(
                "https://abc-7280.euw.devtunnels.ms:8443",
                Some(Reads::Provider("Microsoft".to_owned())),
                Some(Reach::Open),
            ),
            report("https://quiet.example", None, None),
        ];
        let installed = StandIn::named("mytunnel", reports);
        let found = chosen(&transport("mytunnel"), &installed).unwrap().unwrap();
        assert!(installed.started.borrow().is_empty(), "not started yet");
        let reported = found.start(7399);
        assert_eq!(*installed.started.borrow(), [7399]);
        let name = PluginName::parse("mytunnel").unwrap();
        let taken = |address: &str, reads, reach| Reported {
            transport: name.clone(),
            address: Origin::parse(address),
            reads,
            reach,
        };
        assert_eq!(
            reported,
            [
                taken(
                    "https://box.tail1234.ts.net",
                    Some(Reader::Devices),
                    Some(Reach::Gated)
                ),
                taken(
                    "https://abc-7280.euw.devtunnels.ms:8443",
                    Some(Reader::Provider("Microsoft".to_owned())),
                    Some(Reach::Open)
                ),
                taken("https://quiet.example", None, None),
            ]
        );
        let all: Vec<String> = served(&reported).map(ToString::to_string).collect();
        assert_eq!(
            all,
            [
                "https://box.tail1234.ts.net",
                "https://abc-7280.euw.devtunnels.ms:8443",
                "https://quiet.example"
            ]
        );
    }

    /// T5: the web monitor reads each reported address itself. Only an
    /// `https` origin, a host name and an optional port, is served; the
    /// rest are kept as refused, and none is served in their place.
    #[test]
    fn a_reported_address_that_is_no_https_origin_is_not_served() {
        let refused = [
            "http://box.example",
            "box.example",
            "https://box.example/",
            "https://box.example/path",
            "https://user@box.example",
            "https://box.example:0",
            "https://127.0.0.1",
            "https://[::1]",
            "https://localhost\u{1b}[2J",
            "https://box.example\n",
            " https://box.example",
            "",
        ];
        let mut reports: Vec<Report> = refused
            .iter()
            .map(|address| report(address, Some(Reads::Devices), Some(Reach::Gated)))
            .collect();
        reports.push(report("https://Good.Example:443", None, None));
        let installed = StandIn::named("mytunnel", reports);
        let found = chosen(&transport("mytunnel"), &installed).unwrap().unwrap();
        let reported = found.start(7280);
        assert_eq!(reported.len(), refused.len() + 1);
        for one in &reported[..refused.len()] {
            assert_eq!(one.address, None);
        }
        let all: Vec<String> = served(&reported).map(ToString::to_string).collect();
        assert_eq!(all, ["https://good.example"]);
    }

    /// D35: a provider's name is shown as given, cut to 40 characters
    /// that can be printed. This release prints a space and visible ASCII
    /// only, and a name with nothing of them is no name.
    #[test]
    fn a_providers_name_is_cut_to_40_printable_characters() {
        let shown = |name: &str| Reader::of(Reads::Provider(name.to_owned()));
        let provider = |name: &str| Some(Reader::Provider(name.to_owned()));
        assert_eq!(Reader::of(Reads::Devices), Some(Reader::Devices));
        assert_eq!(shown("Microsoft"), provider("Microsoft"));
        assert_eq!(
            shown("Example Tunnels, Inc."),
            provider("Example Tunnels, Inc.")
        );
        let forty = "a".repeat(40);
        assert_eq!(shown(&forty), provider(&forty));
        assert_eq!(shown(&format!("{forty}b")), provider(&forty));
        let hidden = "\u{1b}[2JMi\ncro\u{202e}soft\u{7f}\u{9b}é~";
        assert_eq!(shown(hidden), provider("[2JMicrosoft~"));
        let long = format!("\u{1}{}", "ab".repeat(30));
        assert_eq!(shown(&long), provider(&"ab".repeat(20)));
        assert_eq!(shown("  ngrok  "), provider("ngrok"));
        for nameless in ["", " ", "\u{1b}\n", "é\u{202e}"] {
            assert_eq!(shown(nameless), None, "{nameless:?}");
        }
    }
}
