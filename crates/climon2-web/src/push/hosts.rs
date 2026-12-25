//! Which hosts a notification may be sent to (ADR 0020; resolution #927,
//! item 30; resolution #1130, items 7 to 16): a known push host, or a host
//! the user listed by its exact name in
//! `web.notifications.extra_push_hosts`. The address comes from the
//! browser, so the rule is asked when a browser turns notifications on
//! and again for every send.
//!
//! A known push host is any host under a domain that a company runs for
//! push alone, and for Google, which has no such domain, one of two exact
//! names. A name that only resembles one is not known, and neither is an
//! address written as numbers: a push host is always a name.
use climon2_core::config::web::HostName;

/// The setting that lists more hosts, as the serving machine names it.
pub(crate) const SETTING: &str = "web.notifications.extra_push_hosts";

/// A company whose push service is known.
struct Company {
    name: &'static str,
    /// The domains it runs for push alone: every host under one is its.
    domains: &'static [&'static str],
    /// Its push hosts that are known by their exact names.
    names: &'static [&'static str],
}

/// The companies whose push services are known (resolution #1130, item 7).
const COMPANIES: [Company; 4] = [
    Company {
        name: "Apple",
        domains: &["push.apple.com"],
        names: &[],
    },
    Company {
        name: "Google",
        domains: &[],
        names: &["fcm.googleapis.com", "jmt17.google.com"],
    },
    Company {
        name: "Microsoft",
        domains: &["notify.windows.com"],
        names: &[],
    },
    Company {
        name: "Mozilla",
        domains: &["push.services.mozilla.com"],
        names: &[],
    },
];

/// The companies of [`COMPANIES`], as the serving machine names them.
const COMPANIES_SAID: &str = "Apple, Google, Microsoft and Mozilla";

impl Company {
    /// Whether `host` is one of its push hosts.
    fn runs(&self, host: &str) -> bool {
        let under = |domain: &&str| {
            let front = host.strip_suffix(domain);
            front.is_some_and(|front| front.ends_with('.'))
        };
        self.names.contains(&host) || self.domains.iter().any(under)
    }
}

/// `text` as a push host's name, in the one form every name is compared
/// in, where a browser gives an address and where one is sent to: a name
/// as DNS writes it, in lower case, with nothing before or after it.
///
/// - **Case.** A name with a capital letter is not one. A browser writes
///   an address's host in lower case, and so does the setting, which
///   reads what the user wrote in capitals as lower case.
/// - **A dot at the end** makes it another text, and no name here.
/// - **A port** is no part of a name: an address that names one is not a
///   push host's, the HTTPS port among them, which a browser never
///   writes.
/// - **An address written as numbers** is no name: a push host is always
///   a name.
pub(crate) fn named(text: &str) -> Option<HostName> {
    HostName::parse(text).filter(|name| name.as_str() == text)
}

/// The hosts a notification may be sent to.
#[derive(Clone, Debug, Default)]
pub(crate) struct Hosts {
    /// The hosts the user listed, each an exact name in lower case.
    listed: Vec<String>,
}

impl Hosts {
    /// The known push hosts and the hosts `listed` in the setting.
    pub(crate) fn with(listed: &[HostName]) -> Self {
        let listed = listed.iter().map(ToString::to_string).collect();
        Self { listed }
    }

    /// Who runs `host`, as the serving machine names it: the company of a
    /// known push host, or the host itself when the user listed it. None
    /// for any other host, which is sent nothing.
    pub(crate) fn contact(&self, host: &str) -> Option<&str> {
        let name = named(host)?;
        let host = name.as_str();
        let company = COMPANIES.iter().find(|company| company.runs(host));
        let listed = || self.listed.iter().find(|listed| *listed == host);
        company
            .map(|company| company.name)
            .or_else(|| listed().map(String::as_str))
    }

    /// Whether a notification may be sent to `host`.
    pub(crate) fn allow(&self, host: &str) -> bool {
        self.contact(host).is_some()
    }

    /// Where notifications go, as the serving machine says when it
    /// starts: the companies whose push services are known, and each
    /// host the user listed.
    pub(crate) fn said(&self) -> String {
        if self.listed.is_empty() {
            return format!("They go only to the push services of {COMPANIES_SAID}.");
        }
        let listed = self.listed.join(", ");
        format!(
            "They go only to the push services of {COMPANIES_SAID} and to the hosts that \
             {SETTING} lists: {listed}."
        )
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// The rule with `listed` in the setting.
    pub(crate) fn listing(listed: &[&str]) -> Hosts {
        let names: Vec<HostName> = listed
            .iter()
            .map(|name| HostName::parse(name).expect("a host name"))
            .collect();
        Hosts::with(&names)
    }

    /// WPUSH-03 (N30; K10, K15): a push host is compared in one form: a
    /// name as DNS writes it, in lower case, with no dot after it and no
    /// port. Upper case, a dot at the end, a port and an address written
    /// as numbers are each no such name, at a known push host as at any
    /// other.
    #[test]
    fn wpush_03_a_push_host_is_compared_in_one_form() {
        let named = |text: &str| named(text).map(|name| name.to_string());
        for name in [
            "web.push.apple.com",
            "fcm.googleapis.com",
            "a",
            "xn--bcher-kva.example",
            "a-1.b2",
        ] {
            assert_eq!(named(name).as_deref(), Some(name));
        }
        for refused in [
            // Upper case.
            "Web.push.apple.com",
            "FCM.GOOGLEAPIS.COM",
            // A dot at the end, or one too many.
            "web.push.apple.com.",
            "fcm.googleapis.com.",
            ".fcm.googleapis.com",
            "web..push.apple.com",
            // A port, the HTTPS port among them.
            "web.push.apple.com:443",
            "fcm.googleapis.com:8443",
            "fcm.googleapis.com:",
            // An address written as numbers.
            "127.0.0.1",
            "192.168.1.5",
            "17.0.0.1",
            "1",
            "fcm.googleapis.com.1",
            "[::1]",
            "::1",
            "[2001:db8::1]",
            // What is no name at all.
            "user@fcm.googleapis.com",
            "fcm.googleapis.com/a",
            "*.push.apple.com",
            "fcm_googleapis.com",
            "-a.example",
            "a-.example",
            " fcm.googleapis.com",
            "bücher.example",
            "",
        ] {
            assert_eq!(named(refused), None, "{refused}");
            assert!(!listing(&["push.example.net"]).allow(refused), "{refused}");
        }
        let longest = format!("{}.b", "a".repeat(63));
        assert_eq!(named(&longest), Some(longest.clone()));
        assert_eq!(named(&format!("a{longest}")), None);
    }

    /// WPUSH-03 (K7): each known push host is allowed with nothing
    /// listed, and named by its company.
    #[test]
    fn wpush_03_each_known_push_host_is_allowed_and_named_by_its_company() {
        let hosts = Hosts::default();
        for (host, company) in [
            ("web.push.apple.com", "Apple"),
            ("api.push.apple.com", "Apple"),
            ("a.b.push.apple.com", "Apple"),
            ("fcm.googleapis.com", "Google"),
            ("jmt17.google.com", "Google"),
            ("wns2-by3p.notify.windows.com", "Microsoft"),
            ("db5p.notify.windows.com", "Microsoft"),
            ("updates.push.services.mozilla.com", "Mozilla"),
        ] {
            assert_eq!(hosts.contact(host), Some(company), "{host}");
            assert!(hosts.allow(host), "{host}");
        }
    }

    /// WPUSH-03 (K7, K9, K10): a name that only resembles a known push
    /// host is not one, and neither is the bare domain, any other host of
    /// Google's, or an address written as numbers.
    #[test]
    fn wpush_03_a_name_that_only_resembles_a_known_push_host_is_refused() {
        let hosts = Hosts::default();
        for host in [
            "push.apple.com",
            "notify.windows.com",
            "push.services.mozilla.com",
            "webpush.apple.com",
            "xpush.apple.com",
            "web.push.apple.com.example.net",
            "push.apple.com.example.net",
            "web.push.apple.co",
            "web.push.apple.comm",
            "apple.com",
            "googleapis.com",
            "www.googleapis.com",
            "a.fcm.googleapis.com",
            "fcm.googleapis.com.example.net",
            "jmt18.google.com",
            "google.com",
            "mozilla.com",
            "services.mozilla.com",
            "push.example.net",
            "localhost",
            "127.0.0.1",
            "192.168.1.5",
            "10.0.0.1",
            // What is no name as DNS writes it.
            ".push.apple.com",
            "a..push.apple.com",
            "web.push.apple.com.",
            "-.push.apple.com",
            "WEB.push.apple.com",
            "",
        ] {
            assert_eq!(hosts.contact(host), None, "{host}");
            assert!(!hosts.allow(host), "{host}");
        }
    }

    /// WPUSH-03 (K15): a listed host is allowed by its exact name alone,
    /// and named as itself. Nothing under it or around it is allowed, and
    /// a known push host stays its company's.
    #[test]
    fn wpush_03_a_listed_host_is_allowed_by_its_exact_name_alone() {
        let hosts = listing(&["push.example.net", "Other.Example", "web.push.apple.com"]);
        assert_eq!(
            hosts.listed,
            ["push.example.net", "other.example", "web.push.apple.com"]
        );
        assert_eq!(hosts.contact("push.example.net"), Some("push.example.net"));
        assert_eq!(hosts.contact("other.example"), Some("other.example"));
        assert_eq!(hosts.contact("web.push.apple.com"), Some("Apple"));
        assert_eq!(hosts.contact("fcm.googleapis.com"), Some("Google"));
        for host in [
            "a.push.example.net",
            "push.example.net.example.org",
            "xpush.example.net",
            "example.net",
            "Other.Example",
            "push.example.ne",
        ] {
            assert!(!hosts.allow(host), "{host}");
        }
        // Removed from the list, it is no longer allowed.
        assert!(!listing(&["other.example"]).allow("push.example.net"));
    }

    /// K16: at start the serving machine names the companies whose push
    /// services are known, every one of them, and each host the user
    /// listed.
    #[test]
    fn wpush_03_the_companies_and_each_listed_host_are_named() {
        let names: Vec<&str> = COMPANIES.iter().map(|company| company.name).collect();
        assert_eq!(names, ["Apple", "Google", "Microsoft", "Mozilla"]);
        assert_eq!(
            Hosts::default().said(),
            "They go only to the push services of Apple, Google, Microsoft and Mozilla."
        );
        assert_eq!(
            listing(&["push.example.net", "other.example"]).said(),
            "They go only to the push services of Apple, Google, Microsoft and Mozilla and to \
             the hosts that web.notifications.extra_push_hosts lists: push.example.net, \
             other.example."
        );
    }
}
