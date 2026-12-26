//! How the notifications of one paired browser stand (resolution #927, item
//! 23; resolution #1142, items 11 and 12): what `c2 web list`, the `list`
//! answer and the `browsers` message of a web view say of them, judged
//! here and nowhere else.
//!
//! - **On** is said of a browser for which a subscription is kept.
//! - **Not working** is said of one whose subscription is kept and sent
//!   nothing, because its push host is neither known nor listed now
//!   ([`Hosts`]). It works again when the web monitor is started with the
//!   host listed. The host itself is said to the serving machine alone
//!   ([`super::working`]).
//! - **Ended** is said of one whose push service said that the
//!   subscription is gone: its browser makes another when it is next open.
//! - Where notifications are not offered they are off in every browser.
//!
//! A web monitor that runs says how they stand by what it holds
//! ([`super::Subscribers::stands`]). With none running, a command reads the
//! home's file and judges by the settings as they are then ([`Filed`]).
use super::{
    hosts::Hosts,
    subscriptions::{self, Kept, Subscription},
};
use crate::pairing::Browser;
use climon2_platform::key_storage::KeyStore;
use std::{io, path::Path};

/// How the notifications of a paired browser stand.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Stands {
    Off,
    /// They were on, and the push service ended the browser's subscription:
    /// the browser is to make another.
    Ended,
    On {
        hide_names: bool,
    },
    /// They are on, and nothing is sent: the browser's push host is not one
    /// that is sent to now.
    NotWorking {
        hide_names: bool,
    },
}

impl Stands {
    /// How `kept` and `hosts` say that the notifications of `browser` stand.
    pub(super) fn of(kept: &Kept, hosts: &Hosts, browser: &Browser) -> Self {
        let same = |held: &&Subscription| held.is_of(&browser.key, &browser.address);
        match kept.held.iter().find(same) {
            Some(held) if hosts.allow(held.endpoint.host()) => Self::On {
                hide_names: held.hide_names,
            },
            Some(held) => Self::NotWorking {
                hide_names: held.hide_names,
            },
            None if kept.has_ended(&browser.whose()) => Self::Ended,
            None => Self::Off,
        }
    }

    /// Whether a subscription is kept for the browser.
    pub(crate) fn is_on(self) -> bool {
        match self {
            Self::On { .. } | Self::NotWorking { .. } => true,
            Self::Off | Self::Ended => false,
        }
    }

    /// Whether the browser is sent notifications.
    pub(crate) fn works(self) -> bool {
        match self {
            Self::On { .. } => true,
            Self::Off | Self::Ended | Self::NotWorking { .. } => false,
        }
    }

    /// Whether the browser's notifications say fixed words and no session's
    /// name.
    pub(crate) fn hides_names(self) -> bool {
        match self {
            Self::On { hide_names } | Self::NotWorking { hide_names } => hide_names,
            Self::Off | Self::Ended => false,
        }
    }

    /// What the table of `c2 web list` says of it.
    pub(crate) fn word(self) -> &'static str {
        match self {
            Self::On { .. } => "on",
            Self::NotWorking { .. } => "not working",
            Self::Off | Self::Ended => "off",
        }
    }
}

/// How notifications stand in a home in which no web monitor runs, as its
/// file of subscriptions and the settings have it.
pub(crate) struct Filed {
    /// What the file holds. None where the settings do not allow
    /// notifications: they are off in every browser then.
    kept: Option<Kept>,
    hosts: Hosts,
}

impl Filed {
    /// Of the home whose `web` folder is `folder`, where the setting
    /// `web.notifications.enabled` is `allowed` and notifications go to
    /// `hosts`. Nothing is made or changed for the asking. A file that is
    /// damaged is a failure.
    pub(crate) fn read(folder: &Path, allowed: bool, hosts: Hosts) -> io::Result<Self> {
        if !allowed || !folder.exists() {
            let kept = allowed.then(Kept::default);
            return Ok(Self { kept, hosts });
        }
        let kept = subscriptions::read(&KeyStore::open(folder)?)?;
        Ok(Self {
            kept: Some(kept),
            hosts,
        })
    }

    /// How the notifications of `browser` stand.
    pub(crate) fn stands(&self, browser: &Browser) -> Stands {
        let kept = self.kept.as_ref();
        kept.map_or(Stands::Off, |kept| Stands::of(kept, &self.hosts, browser))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::push::{
        hosts::tests::listing,
        subscriptions::tests::{ENDPOINT, HERE, entry, file, paired},
        token::tests::store,
    };
    use serde_json::json;

    const THERE: &str = "https://c2.example.org";
    const LISTED: [&str; 1] = ["push.example.net"];

    /// A home whose file holds a subscription for the browser at [`HERE`],
    /// which hides names when `hide`, and that the one at [`THERE`] ended.
    fn home(hide: bool) -> (tempfile::TempDir, KeyStore) {
        let (folder, store) = store();
        let mut held = entry(HERE);
        held["hide_names"] = json!(hide);
        let mut whole: serde_json::Value = serde_json::from_slice(&file(&[held])).unwrap();
        let ended = entry(THERE);
        whole["ended"] = json!([{
            "browser": ended["browser"], "address": THERE, "hide_names": true,
        }]);
        store
            .store(subscriptions::FILE, whole.to_string().as_bytes())
            .unwrap();
        (folder, store)
    }

    /// N23, C11, C12: a browser's notifications are on while a subscription
    /// is kept for it, not working while its push host is not sent to, ended
    /// when its push service said so, and off otherwise.
    #[test]
    fn wcmd_04_notifications_are_on_not_working_ended_or_off() {
        for hide in [false, true] {
            let (_folder, store) = home(hide);
            let kept = subscriptions::read(&store).unwrap();
            let (here, there) = (paired(HERE).browser, paired(THERE).browser);
            let elsewhere = paired("http://localhost:1").browser;
            let known = listing(&LISTED);
            let on = Stands::On { hide_names: hide };
            assert_eq!(Stands::of(&kept, &known, &here), on);
            assert_eq!(Stands::of(&kept, &known, &there), Stands::Ended);
            assert_eq!(Stands::of(&kept, &known, &elsewhere), Stands::Off);
            let unknown = listing(&[]);
            let not_working = Stands::NotWorking { hide_names: hide };
            assert_eq!(Stands::of(&kept, &unknown, &here), not_working);
            assert_eq!(Stands::of(&kept, &unknown, &there), Stands::Ended);

            let said = |stands: Stands| {
                (
                    stands.is_on(),
                    stands.works(),
                    stands.hides_names(),
                    stands.word(),
                )
            };
            assert_eq!(said(on), (true, true, hide, "on"));
            assert_eq!(said(not_working), (true, false, hide, "not working"));
            assert_eq!(said(Stands::Ended), (false, false, false, "off"));
            assert_eq!(said(Stands::Off), (false, false, false, "off"));
        }
        assert!(ENDPOINT.contains(LISTED[0]));
    }

    /// C5: with no web monitor running the home's file says how they
    /// stand, judged by the settings as they are: off everywhere where the
    /// setting does not allow them, and nothing is made for the asking.
    #[test]
    fn wcmd_04_a_stopped_home_says_how_notifications_stand_by_its_file() {
        let (folder, store) = home(false);
        let web = store.directory();
        let here = paired(HERE).browser;
        let filed = Filed::read(web, true, listing(&LISTED)).unwrap();
        assert_eq!(filed.stands(&here), Stands::On { hide_names: false });
        assert_eq!(filed.stands(&paired(THERE).browser), Stands::Ended);
        let unlisted = Filed::read(web, true, listing(&[])).unwrap();
        let not_working = Stands::NotWorking { hide_names: false };
        assert_eq!(unlisted.stands(&here), not_working);
        let off = Filed::read(web, false, listing(&LISTED)).unwrap();
        assert_eq!(off.stands(&here), Stands::Off);

        store.store(subscriptions::FILE, b"{").unwrap();
        let damaged = Filed::read(web, true, listing(&LISTED));
        assert_eq!(
            damaged.err().map(|error| error.kind()),
            Some(io::ErrorKind::InvalidData)
        );
        assert!(
            Filed::read(web, false, listing(&LISTED)).is_ok(),
            "not read"
        );

        let none = folder.path().join("none");
        let filed = Filed::read(&none, true, listing(&LISTED)).unwrap();
        assert_eq!(filed.stands(&here), Stands::Off);
        assert!(!none.exists(), "no folder is made for the asking");
    }
}
