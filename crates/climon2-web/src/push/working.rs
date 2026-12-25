//! How notifications stand, as `c2 web status` says it (resolution #1142,
//! items 11 to 13; resolution #1130, items 13 and 14): whether they are
//! offered, in how many paired browsers they are on, each of those that
//! is not working because its push host is no longer known, and the push
//! hosts that were refused when a browser tried to turn them on.
//!
//! Only the serving machine is told this. A web view learns that turning
//! notifications on did not work, and never which host it was about.
//!
//! - **Not working** is said of a subscription that is kept and sent
//!   nothing: its host was listed in the setting once and is not now. It
//!   works again when the web monitor is started with the host listed.
//! - **Refused** is said of a host at which nothing was kept, made or
//!   sent. The web monitor remembers the last [`REFUSED_MOST`] such hosts
//!   since it started, each with the browser that named it last, and
//!   nothing else of the address. It keeps them in no file.
//! - A host is named here only when listing it would allow it. An
//!   address that is no `https` address of a host name has no host that
//!   could be listed, and the terminal alone says that it was refused.
use super::{
    hosts::{Hosts, SETTING},
    subscriptions::Subscription,
};
use serde::{Deserialize, Serialize};

/// The most refused push hosts that are remembered.
pub(crate) const REFUSED_MOST: usize = 8;

/// Before a line about the line `notifications:` above it.
const UNDER: &str = "  ";

/// A browser, by its browser ID, and the push host its address names.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) struct At {
    browser: String,
    host: String,
}

/// The push hosts that were refused since the web monitor started, the
/// oldest first.
#[derive(Debug, Default)]
pub(super) struct Refusals(Vec<At>);

impl Refusals {
    /// `browser` tried to turn notifications on at `host`, which is not
    /// known: it is the newest of them. A host is remembered once, with
    /// the browser that named it last, and the oldest goes when there
    /// would be more than [`REFUSED_MOST`].
    pub(super) fn refused(&mut self, browser: String, host: &str) {
        self.0.retain(|one| one.host != host);
        let over = (self.0.len() + 1).saturating_sub(REFUSED_MOST);
        self.0.drain(..over);
        let host = host.to_owned();
        self.0.push(At { browser, host });
    }
}

/// How notifications stand: the member `notifications` of the `status`
/// message (web-control protocol, status).
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) struct Working {
    /// Whether a browser can turn them on.
    offered: bool,
    /// Why not, when they are not offered.
    why: Option<String>,
    /// In how many paired browsers they are on and working.
    on: usize,
    /// The paired browsers in which they are on and not working, each
    /// with the push host that is no longer known.
    not_working: Vec<At>,
    /// The push hosts that were refused, each with the browser that
    /// named it last.
    refused: Vec<At>,
    /// The setting that would allow a host named here.
    setting: String,
}

impl Working {
    /// Notifications are not offered, because of `why`.
    pub(super) fn none(why: &str) -> Self {
        Self {
            offered: false,
            why: Some(why.to_owned()),
            on: 0,
            not_working: Vec::new(),
            refused: Vec::new(),
            setting: SETTING.to_owned(),
        }
    }

    /// Notifications are offered: `counting` are the subscriptions of
    /// the browsers that are paired now, `hosts` says where a
    /// notification may go, and `refused` is what was refused.
    pub(super) fn of<'a>(
        hosts: &Hosts,
        counting: impl Iterator<Item = &'a Subscription>,
        refused: &Refusals,
    ) -> Self {
        let at = |one: &Subscription| At {
            browser: one.browser.browser_id(),
            host: one.endpoint.host().to_owned(),
        };
        let (working, not_working): (Vec<At>, Vec<At>) =
            counting.map(at).partition(|at| hosts.allow(&at.host));
        Self {
            offered: true,
            why: None,
            on: working.len(),
            not_working,
            refused: refused.0.clone(),
            setting: SETTING.to_owned(),
        }
    }

    /// The first line: whether they are offered, and in how many
    /// browsers they are on.
    fn first(&self) -> String {
        if !self.offered {
            let why = self
                .why
                .as_deref()
                .unwrap_or("The web monitor does not say why.");
            return format!("notifications: not offered. {why}\n");
        }
        let browsers = if self.on == 1 { "browser" } else { "browsers" };
        format!("notifications: on in {} {browsers}\n", self.on)
    }

    /// The lines of `c2 web status` that say it: the first, a line for
    /// each browser in which they are not working, a line for each push
    /// host that was refused, and after any of those how a host is
    /// allowed.
    pub(crate) fn lines(&self) -> String {
        let line = |what: &str, at: &At| {
            format!(
                "{UNDER}browser {}: {what}, its push host {} is not known\n",
                at.browser, at.host
            )
        };
        let not_working = self.not_working.iter().map(|at| line("not working", at));
        let refused = self.refused.iter().map(|at| line("not turned on", at));
        let named: Vec<String> = not_working.chain(refused).collect();
        let advice = if named.is_empty() {
            String::new()
        } else {
            format!(
                "{UNDER}To allow a push host, add it to {} and start c2 web again.\n",
                self.setting
            )
        };
        format!("{}{}{advice}", self.first(), named.concat())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::push::{
        hosts::tests::listing,
        subscriptions::tests::{HERE, paired, subscription_at},
    };
    use serde_json::json;

    const SETTING: &str = "web.notifications.extra_push_hosts";

    fn refusals(refused: &[(&str, &str)]) -> Refusals {
        let mut refusals = Refusals::default();
        for (browser, host) in refused {
            refusals.refused((*browser).to_owned(), host);
        }
        refusals
    }

    fn hosts_of(refusals: &Refusals) -> Vec<(&str, &str)> {
        let hosts = refusals.0.iter();
        hosts
            .map(|at| (at.browser.as_str(), at.host.as_str()))
            .collect()
    }

    /// How notifications stand in a test that has nothing to say of
    /// them: they are not offered.
    pub(crate) fn none() -> Working {
        Working::none("not in this test")
    }

    /// K13: a refused push host is remembered once, with the browser
    /// that named it last, in the order of the refusals. No more than 8
    /// are remembered, however many a browser names: the oldest goes.
    #[test]
    fn wcmd_02_the_last_refused_push_hosts_are_remembered_and_no_more() {
        assert_eq!(REFUSED_MOST, 8);
        let mut refusals = refusals(&[("aa", "one.example"), ("bb", "two.example")]);
        assert_eq!(
            hosts_of(&refusals),
            [("aa", "one.example"), ("bb", "two.example")]
        );
        // Again, by another browser: it is the newest, and there once.
        refusals.refused("cc".to_owned(), "one.example");
        assert_eq!(
            hosts_of(&refusals),
            [("bb", "two.example"), ("cc", "one.example")]
        );
        let names: Vec<String> = (0..9).map(|n| format!("host{n}.example")).collect();
        for name in &names[..6] {
            refusals.refused("dd".to_owned(), name);
        }
        assert_eq!(refusals.0.len(), 8, "eight are all remembered");
        assert_eq!(hosts_of(&refusals)[0], ("bb", "two.example"));
        refusals.refused("dd".to_owned(), &names[6]);
        assert_eq!(refusals.0.len(), 8);
        assert_eq!(hosts_of(&refusals)[0], ("cc", "one.example"));
        assert_eq!(hosts_of(&refusals)[7], ("dd", "host6.example"));
        // One that is remembered takes no other's place.
        refusals.refused("ee".to_owned(), "one.example");
        assert_eq!(refusals.0.len(), 8);
        assert_eq!(hosts_of(&refusals)[0], ("dd", "host0.example"));
        assert_eq!(hosts_of(&refusals)[7], ("ee", "one.example"));
        for name in &names[7..] {
            refusals.refused("dd".to_owned(), name);
        }
        assert_eq!(refusals.0.len(), 8);
        assert_eq!(hosts_of(&refusals)[0], ("dd", "host2.example"));
    }

    /// WCMD-02 (C11, C12; K13, K14): notifications that are offered are
    /// on in the browsers whose push host is known or listed; one whose
    /// host is not is not working, and is named with its host. Each
    /// refused host is named with its browser, and the setting that
    /// would allow them is named once. The text and the JSON say the
    /// same.
    #[test]
    fn wcmd_02_how_notifications_stand_is_said_with_each_host_that_is_not_known() {
        let id = paired(HERE).browser.key.browser_id();
        let known = subscription_at(HERE, "https://push.example.net/secret-path");
        let apple = subscription_at(HERE, "https://web.push.apple.com/secret-path");
        let gone = subscription_at(HERE, "https://gone.example.org/secret-path");
        let hosts = listing(&["push.example.net"]);

        let nobody = Working::of(&hosts, [].iter(), &Refusals::default());
        assert_eq!(nobody.lines(), "notifications: on in 0 browsers\n");
        let expected = json!({
            "offered": true, "why": null, "on": 0, "not_working": [], "refused": [],
            "setting": SETTING,
        });
        assert_eq!(json!(nobody), expected);

        let one = Working::of(&hosts, [known.clone()].iter(), &Refusals::default());
        assert_eq!(one.lines(), "notifications: on in 1 browser\n");
        assert_eq!(json!(one)["on"], 1);

        let refused = refusals(&[
            ("0d3e77c4", "unlisted.example.org"),
            ("5f2c91ab", "localhost"),
        ]);
        let all = [known, gone, apple];
        let standing = Working::of(&hosts, all.iter(), &refused);
        let text = format!(
            "notifications: on in 2 browsers\n  \
               browser {id}: not working, its push host gone.example.org is not known\n  \
               browser 0d3e77c4: not turned on, its push host unlisted.example.org is not known\n  \
               browser 5f2c91ab: not turned on, its push host localhost is not known\n  \
               To allow a push host, add it to web.notifications.extra_push_hosts and start c2 \
             web again.\n"
        );
        assert_eq!(standing.lines(), text);
        let expected = json!({
            "offered": true, "why": null, "on": 2,
            "not_working": [{ "browser": id, "host": "gone.example.org" }],
            "refused": [
                { "browser": "0d3e77c4", "host": "unlisted.example.org" },
                { "browser": "5f2c91ab", "host": "localhost" },
            ],
            "setting": SETTING,
        });
        assert_eq!(json!(standing), expected);
        assert!(!json!(standing).to_string().contains("secret-path"));
        // What a command reads is what the web monitor said.
        let read: Working = serde_json::from_value(expected).unwrap();
        assert_eq!(read, standing);

        // Only a refusal, or only one that is not working, has the advice too.
        let only = Working::of(&hosts, [].iter(), &refusals(&[("aa", "b.example")]));
        assert_eq!(
            only.lines(),
            "notifications: on in 0 browsers\n  \
               browser aa: not turned on, its push host b.example is not known\n  \
               To allow a push host, add it to web.notifications.extra_push_hosts and start c2 \
             web again.\n"
        );
        let only = Working::of(&Hosts::default(), all[..1].iter(), &Refusals::default());
        assert_eq!(
            only.lines(),
            format!(
                "notifications: on in 0 browsers\n  \
                   browser {id}: not working, its push host push.example.net is not known\n  \
                   To allow a push host, add it to web.notifications.extra_push_hosts and start \
                 c2 web again.\n"
            )
        );
    }

    /// WCMD-02 (C19): where notifications are not offered, the status
    /// says so with the reason, and names no browser and no host.
    #[test]
    fn wcmd_02_notifications_that_are_not_offered_are_said_with_the_reason() {
        let off = Working::none("Notifications are turned off on the serving machine.");
        assert_eq!(
            off.lines(),
            "notifications: not offered. Notifications are turned off on the serving machine.\n"
        );
        let expected = json!({
            "offered": false,
            "why": "Notifications are turned off on the serving machine.",
            "on": 0, "not_working": [], "refused": [], "setting": SETTING,
        });
        assert_eq!(json!(off), expected);
        assert_eq!(
            none().lines(),
            "notifications: not offered. not in this test\n"
        );
        // An answer that gives no reason is still said.
        let mut silent = off;
        silent.why = None;
        assert_eq!(
            silent.lines(),
            "notifications: not offered. The web monitor does not say why.\n"
        );
    }
}
