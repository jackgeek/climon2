//! What makes and sends the requests, on a thread of its own, and records
//! each send (resolution #1132, item 11).
//!
//! It is told of two things, in the order they happened: what is news of
//! a session, and who is subscribed from now on. A browser that has just
//! turned notifications on is sent one test notification (resolution
//! #927, item 14).
//!
//! A notification goes only to a browser that is paired at that moment,
//! at the address it was paired at: the paired browsers are read again
//! for each one. A subscription whose browser is no longer paired is sent
//! nothing, which is recorded at the most detailed level alone. The same
//! holds for a subscription whose push host is neither known nor listed
//! at that moment ([`Hosts`]): it is kept, and sent nothing.
//!
//! Each send is one record: the browser's ID, the push host, the kind,
//! the session reference and the result. It holds nothing else of the
//! subscription: neither its address beyond the host nor its keys.
use super::{
    BODY,
    holding::Release,
    hosts::Hosts,
    post::{Carrier, Post},
    sealed::{self, Drawn},
    subscriptions::Subscription,
    tags::Tags,
    text::{self, Kind},
    token::{Key, Random},
};
use crate::{
    browsers::{self, Paired},
    pairing::Whose,
};
use climon2_platform::key_storage::KeyStore;
use std::{io, sync::mpsc::Receiver, time::Duration};

/// The bits of 64 random ones that a session's number leaves out: it keeps
/// 53, the most a number of a page holds exactly.
const TAG_SPARE_BITS: u32 = 11;

/// What the thread that sends is told.
pub(super) enum Told {
    /// Something happened to a session, and it is to be told now.
    News(Release),
    /// Who is subscribed from now on, and the one that has just turned
    /// notifications on, if that is what changed.
    Subscribed {
        all: Vec<Subscription>,
        test: Option<Box<Subscription>>,
    },
    /// A command changed the home's files: who is subscribed as the file
    /// of subscriptions has it now. The notification key that was held
    /// is the home's no longer, or may not be.
    Reread(Vec<Subscription>),
}

/// What a send came to.
enum Outcome {
    /// The push service took it.
    Accepted,
    /// The push service answered that it does not take it.
    Refused,
    /// No answer came from the push service.
    Unreachable,
    /// The request could not be made, so nothing was sent.
    NotMade(io::Error),
}

impl Outcome {
    /// What the answer `carried` of a push service is.
    fn of(carried: io::Result<u16>) -> Self {
        match carried {
            Ok(status) if (200..300).contains(&status) => Self::Accepted,
            Ok(_) => Self::Refused,
            Err(_) => Self::Unreachable,
        }
    }

    /// The result a record names.
    fn word(&self) -> &'static str {
        match self {
            Self::Accepted => "accepted",
            Self::Refused => "refused",
            Self::Unreachable => "unreachable",
            Self::NotMade(_) => "not made",
        }
    }
}

/// What makes and sends the requests.
pub(super) struct Outbox {
    /// The home's key files, in its `web` folder.
    pub(super) store: KeyStore,
    pub(super) subscriptions: Vec<Subscription>,
    pub(super) carrier: Box<dyn Carrier>,
    pub(super) random: Random,
    /// The date, as the time since the Unix epoch.
    pub(super) wall: fn() -> Duration,
    /// The home's notification key, once the first notification needed it.
    pub(super) key: Option<Key>,
    /// The number that stands for each session in its notifications. This
    /// thread alone draws them.
    pub(super) tags: Tags,
    /// The hosts a notification may be sent to.
    pub(super) hosts: Hosts,
}

/// Why `to` is not told of an event now, with `paired` as the paired
/// browsers and `but` as those whose web views say it, if so.
fn passed_over(to: &Subscription, paired: &[Paired], but: &[Whose]) -> Option<&'static str> {
    if !to.of(paired) {
        return Some(NOT_PAIRED);
    }
    but.contains(&to.whose()).then_some(SAID_THERE)
}

impl Outbox {
    /// The home's notification key, made if the home has none.
    fn key(&mut self) -> io::Result<&Key> {
        if self.key.is_none() {
            self.key = Some(Key::of(&self.store, self.random)?);
        }
        Ok(self.key.as_ref().expect("it was just made"))
    }

    /// A number of 53 random bits: a page reads it as a number without
    /// losing any of it, and it means nothing to anybody else.
    fn drawn(&self) -> io::Result<u64> {
        let mut drawn = [u8::default(); 8];
        (self.random)(&mut drawn)?;
        Ok(u64::from_be_bytes(drawn) >> TAG_SPARE_BITS)
    }

    /// The number that stands for `session` in its notifications: drawn
    /// when the session is first told of, and the same for as long as
    /// this web monitor runs, so that a device can replace the session's
    /// older notification. A notification about no session has a number
    /// of its own.
    fn tag(&mut self, session: Option<&str>) -> io::Result<u64> {
        match session {
            Some(session) => self.tags.of(session, || self.drawn()),
            None => self.drawn(),
        }
    }

    /// The request that tells `to` of `kind` under `label`, with the
    /// number `tag`.
    fn post(&mut self, kind: Kind, label: &str, to: &Subscription, tag: u64) -> io::Result<Post> {
        let navigate = format!("{}/#notification={tag}", to.address);
        let tag = tag.to_string();
        let payload = text::payload(kind, label, to.hide_names, &navigate, &tag);
        let mut drawn = Drawn {
            key: [u8::default(); sealed::PRIVATE],
            salt: [u8::default(); sealed::SALT],
        };
        (self.random)(&mut drawn.key)?;
        (self.random)(&mut drawn.salt)?;
        let body = sealed::sealed(payload.as_bytes(), BODY, &to.to, &drawn)
            .ok_or_else(|| io::Error::other("the notification could not be sealed"))?;
        let now = (self.wall)();
        let authorization = self.key()?.authorization(&to.endpoint.origin(), now);
        Ok(Post {
            endpoint: to.endpoint.clone(),
            authorization,
            body,
        })
    }

    /// Sends `to` one notification of `kind` about `session`, labelled
    /// `label`, and records what it came to. It is not tried again. A
    /// subscription whose push host is not known now is sent nothing.
    fn send(&mut self, to: &Subscription, kind: Kind, session: Option<&str>, label: &str) {
        if !self.hosts.allow(to.endpoint.host()) {
            return withheld(to, kind, session, HOST_NOT_KNOWN);
        }
        let made = self
            .tag(session)
            .and_then(|tag| self.post(kind, label, to, tag));
        let outcome = match made {
            Ok(post) => Outcome::of(self.carrier.carry(&post)),
            Err(error) => Outcome::NotMade(error),
        };
        record(to, kind, session, &outcome);
    }

    /// The paired browsers of the home. None when they cannot be read, which
    /// is recorded.
    fn paired(&self) -> Option<Vec<Paired>> {
        let read = browsers::read(self.store.directory());
        read.inspect_err(|error| {
            tracing::warn!(%error, "notifications not sent: who is paired is not known");
        })
        .ok()
    }

    /// Tells every subscribed browser that is paired now of the event that
    /// is released, but for those whose web views say it. One that is not
    /// paired is sent nothing. When the paired browsers cannot be
    /// read nobody is sent anything.
    fn tell(&mut self, Release { event, but }: &Release) {
        let Some(paired) = self.paired() else {
            return;
        };
        let session = Some(event.session.as_str());
        for to in self.subscriptions.clone() {
            match passed_over(&to, &paired, but) {
                None => self.send(&to, event.kind, session, &event.label),
                Some(reason) => withheld(&to, event.kind, session, reason),
            }
        }
    }

    /// Does what `told` says.
    pub(super) fn hears(&mut self, told: Told) {
        match told {
            Told::News(release) => self.tell(&release),
            Told::Subscribed { all, test } => {
                self.subscriptions = all;
                if let Some(to) = test {
                    self.send(&to, Kind::Test, None, "");
                }
            }
            Told::Reread(all) => {
                self.subscriptions = all;
                // The next notification reads the home's key anew.
                self.key = None;
            }
        }
    }

    /// Does what it is told on `news`, until nothing more can come.
    pub(super) fn run(mut self, news: &Receiver<Told>) {
        for told in news {
            self.hears(told);
        }
    }
}

/// Records the send to `to` of `kind` about `session` that came to
/// `outcome`: one record, which names the browser, the push host, the
/// kind, the session and the result.
fn record(to: &Subscription, kind: Kind, session: Option<&str>, outcome: &Outcome) {
    let browser = to.browser.browser_id();
    let (host, kind, result) = (to.endpoint.host(), kind.word(), outcome.word());
    match outcome {
        Outcome::Accepted => {
            tracing::info!(browser, host, kind, session, result, "notification sent");
        }
        Outcome::Refused | Outcome::Unreachable => {
            tracing::warn!(
                browser,
                host,
                kind,
                session,
                result,
                "notification not sent"
            );
        }
        Outcome::NotMade(error) => {
            tracing::warn!(browser, host, kind, session, result, %error, "notification not sent");
        }
    }
}

/// Why a notification is withheld from a subscription whose browser is
/// not paired.
const NOT_PAIRED: &str = "not paired";
/// Why a notification is withheld from a subscription whose browser has a
/// web view that can be seen, or that showed the toast.
const SAID_THERE: &str = "web view open";
/// Why a notification is withheld from a subscription whose push host is
/// neither known nor listed.
const HOST_NOT_KNOWN: &str = "push host not known";

/// Records, at the most detailed level alone, that `to` was sent nothing
/// of `kind` about `session`, for `reason`.
fn withheld(to: &Subscription, kind: Kind, session: Option<&str>, reason: &str) {
    let browser = to.browser.browser_id();
    let (host, kind) = (to.endpoint.host(), kind.word());
    tracing::trace!(
        browser,
        host,
        kind,
        session,
        reason,
        "notification withheld"
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        log::tests::{Held, logged, logged_at},
        push::{
            hosts::tests::listing,
            news::Event,
            subscribed,
            subscriptions::tests::{HERE, entry, paired},
            tests::{Kept, home, hosts, read, wall},
            token,
        },
    };
    use climon2_platform::randomness;
    use serde_json::{Value, json};
    use std::path::Path;

    fn outbox(web: &Path, kept: &Kept, random: Random) -> Outbox {
        let (store, subscriptions, _) = subscribed(web).unwrap();
        Outbox {
            store,
            subscriptions,
            carrier: Box::new(kept.clone()),
            random,
            wall,
            key: None,
            tags: Tags::default(),
            hosts: hosts(),
        }
    }

    fn news(session: &str) -> Told {
        let event = Event {
            session: session.to_owned(),
            kind: Kind::Failed,
            label: "make-secret".to_owned(),
        };
        released(event)
    }

    /// `event`, to be told to every subscribed browser.
    fn released(event: Event) -> Told {
        let but = Vec::new();
        Told::News(Release { event, but })
    }

    /// The entry of [`entry`]'s browser at `address`, sent to `endpoint`.
    fn sent_to(address: &str, endpoint: &str) -> Value {
        let mut entry = entry(address);
        entry["endpoint"] = json!(endpoint);
        entry
    }

    /// A request that fails, or that the push service refuses, is not
    /// tried again and holds nothing back: the next browser and the next
    /// event are told.
    #[test]
    fn a_request_that_fails_holds_nothing_back() {
        let second = sent_to(HERE, "https://push.example.net/push/two");
        let (_folder, web) = home(&[entry(HERE), second]);
        for status in [None, Some(410), Some(199), Some(300), Some(200), Some(299)] {
            let kept = Kept::answering(status);
            let mut outbox = outbox(&web, &kept, randomness::fill);
            outbox.hears(news("a"));
            outbox.hears(news("b"));
            assert_eq!(kept.posts().len(), 4, "{status:?}");
        }
    }

    /// Without random bytes nothing is sealed and nothing is sent: no
    /// request, no key and no number for the session.
    #[test]
    fn without_random_bytes_nothing_is_sent() {
        let (_folder, web) = home(&[entry(HERE)]);
        let kept = Kept::answering(Some(201));
        let mut outbox = outbox(&web, &kept, |_| Err(io::Error::other("no random bytes")));
        outbox.hears(news("a"));
        assert!(kept.posts().is_empty());
        assert_eq!(outbox.tags.count(), 0);
        assert!(!web.join(token::FILE).exists());
        let error = outbox.tag(Some("a")).unwrap_err();
        assert_eq!(error.to_string(), "no random bytes");
        assert_eq!(outbox.tag(None).unwrap_err().to_string(), "no random bytes");
        // Random bytes that are no key seal nothing either.
        let mut outbox = self::outbox(&web, &kept, |_| Ok(()));
        let to = outbox.subscriptions[0].clone();
        let error = outbox.post(Kind::Failed, "make", &to, 1).unwrap_err();
        assert_eq!(error.to_string(), "the notification could not be sealed");
        assert!(kept.posts().is_empty());
    }

    /// The number that stands for a session is the first 53 bits of the
    /// random bytes drawn for it, drawn once. A notification about no
    /// session has a number drawn for it alone.
    #[test]
    fn a_sessions_number_is_53_random_bits_drawn_once() {
        let (_folder, web) = home(&[entry(HERE)]);
        let kept = Kept::answering(Some(201));
        let mut outbox = outbox(&web, &kept, token::tests::counted);
        assert_eq!(outbox.tag(Some("a")).unwrap(), 0x0102_0304_0506_0708 >> 11);
        assert_eq!(outbox.tag(None).unwrap(), 0x0102_0304_0506_0708 >> 11);
        assert_eq!(outbox.tags.count(), 1, "kept for the session alone");
        outbox.random = |_| panic!("drawn once");
        assert_eq!(outbox.tag(Some("a")).unwrap(), 0x0102_0304_0506_0708 >> 11);
        assert_eq!(outbox.tags.count(), 1);
        // The largest is the largest number a page holds exactly.
        outbox.random = |bytes| {
            bytes.fill(0xff);
            Ok(())
        };
        assert_eq!(outbox.tag(Some("b")).unwrap(), 9_007_199_254_740_991);
        assert_eq!(outbox.tag(None).unwrap(), 9_007_199_254_740_991);
    }

    /// N14: the browser that has just turned notifications on is sent one
    /// test notification, and no other browser is. Who is subscribed is
    /// from then on who the thread was told.
    #[test]
    fn wpush_01_the_browser_that_turned_them_on_gets_one_test_notification() {
        let other = sent_to(HERE, "https://push.example.net/push/two");
        let (_folder, web) = home(&[entry(HERE), other]);
        let kept = Kept::answering(Some(201));
        let mut outbox = outbox(&web, &kept, randomness::fill);
        let all = outbox.subscriptions.clone();
        let test = Some(Box::new(all[1].clone()));
        outbox.hears(Told::Subscribed { all, test });
        let posts = kept.posts();
        assert_eq!(posts.len(), 1);
        assert_eq!(
            posts[0].endpoint.text(),
            "https://push.example.net/push/two"
        );
        let said = read(&posts[0]);
        let tag = said["notification"]["tag"].as_str().unwrap();
        let expected = json!({
            "web_push": 8030,
            "notification": {
                "title": "climon2",
                "body": "Notifications are on",
                "navigate": format!("{HERE}/#notification={tag}"),
                "tag": tag,
            },
        });
        assert_eq!(said, expected);
        assert_eq!(outbox.tags.count(), 0, "it stands for no session");
        assert_eq!(outbox.subscriptions.len(), 2);

        // Nobody is subscribed any more: nobody is told.
        let all = Vec::new();
        outbox.hears(Told::Subscribed { all, test: None });
        outbox.hears(news("a"));
        assert_eq!(kept.posts().len(), 1);
        assert!(outbox.subscriptions.is_empty());
    }

    /// WREV-02 (N29, C14): once a command has changed the home's files,
    /// the thread sends to who the file of subscriptions has now, and
    /// signs with the key the home has then: the key it held before is
    /// used no more.
    #[test]
    fn wrev_02_after_a_reread_the_key_that_was_held_is_used_no_more() {
        let (_folder, web) = home(&[entry(HERE)]);
        let kept = Kept::answering(Some(201));
        let mut outbox = outbox(&web, &kept, randomness::fill);
        let public = |post: &Post| {
            let (_, key) = post.authorization.split_once(", k=").unwrap();
            key.to_owned()
        };
        outbox.hears(news("a"));
        let first = public(&kept.posts()[0]);
        outbox.hears(news("b"));
        assert_eq!(public(&kept.posts()[1]), first, "the key is held");

        std::fs::remove_file(web.join(token::FILE)).unwrap();
        outbox.hears(Told::Reread(outbox.subscriptions.clone()));
        outbox.hears(news("c"));
        let posts = kept.posts();
        assert_eq!(posts.len(), 3);
        assert_ne!(public(&posts[2]), first, "a key of the home's new file");
        let made = Key::of(&outbox.store, randomness::fill).unwrap();
        assert_eq!(public(&posts[2]), made.public());

        outbox.hears(Told::Reread(Vec::new()));
        outbox.hears(news("d"));
        assert_eq!(kept.posts().len(), 3, "nobody is subscribed");
    }

    /// THR-18: a notification goes only to a browser that is paired at
    /// that moment, at the address it was paired at. When who is paired
    /// cannot be read, nobody is sent anything.
    #[test]
    fn thr_18_only_a_browser_that_is_paired_now_is_sent_a_notification() {
        let elsewhere = sent_to("http://localhost:1", "https://push.example.net/push/two");
        let (_folder, web) = home(&[entry(HERE), elsewhere]);
        let kept = Kept::answering(Some(201));
        let mut outbox = outbox(&web, &kept, randomness::fill);
        assert_eq!(outbox.subscriptions.len(), 2);
        outbox.hears(news("a"));
        let posts = kept.posts();
        assert_eq!(posts.len(), 1);
        assert_eq!(
            posts[0].endpoint.text(),
            "https://push.example.net/push/one"
        );

        // The other address is paired too, later.
        let later = paired("http://localhost:1").browser;
        browsers::add(&web, &later, Duration::from_secs(9)).unwrap();
        outbox.hears(news("a"));
        assert_eq!(kept.posts().len(), 3);

        // Nobody is paired any more.
        let nobody = json!({ "version": 1, "browsers": [] }).to_string();
        std::fs::write(web.join("browsers.json"), nobody).unwrap();
        outbox.hears(news("a"));
        assert_eq!(kept.posts().len(), 3);

        std::fs::write(web.join("browsers.json"), "{").unwrap();
        let held = Held::with_room(usize::MAX);
        logged(&held, |_| outbox.hears(news("a")));
        assert_eq!(kept.posts().len(), 3);
        let log = held.text();
        assert_eq!(log.lines().count(), 1, "{log}");
        assert!(log.contains(" WARN "), "{log}");
        assert!(
            log.contains(
                "notifications not sent: who is paired is not known error=browsers.json is damaged"
            ),
            "{log}"
        );
    }

    /// WREV-01, THR-18: a browser that is revoked is sent no notification
    /// from then on, though its subscription is still kept: by a web
    /// view's request, and by the command, whose change of the file is
    /// what counts here, before any `reread` and with none.
    #[test]
    fn wrev_01_a_revoked_browser_is_sent_no_notification() {
        let id = paired(HERE).id();
        let by_request: fn(&Path, &str) = |web, id| {
            let (by, mut access) = (paired(HERE).browser, crate::access::Access::default());
            let done = crate::views::Revoking::of(web).revokes(id, &by, &mut access);
            assert!(done.is_ok(), "{done:?}");
        };
        let by_command: fn(&Path, &str) = crate::revoke::tests::revoked_by_the_command;
        for revoke in [by_request, by_command] {
            let (_folder, web) = home(&[entry(HERE)]);
            let kept = Kept::answering(Some(201));
            let mut outbox = outbox(&web, &kept, randomness::fill);
            outbox.hears(news("a"));
            assert_eq!(kept.posts().len(), 1, "paired, it is told");
            revoke(&web, &id);
            outbox.hears(news("a"));
            outbox.hears(news("b"));
            assert_eq!(kept.posts().len(), 1, "revoked, it is told nothing");
            assert_eq!(outbox.subscriptions.len(), 1, "its subscription is kept");
        }
    }

    /// What `told` leaves in the log of an outbox whose carrier answers
    /// `status` and whose random bytes come from `random`, for the
    /// records that pass `filter`.
    fn recorded(filter: &str, status: Option<u16>, random: Random, told: Vec<Told>) -> String {
        let elsewhere = sent_to("http://localhost:1", "https://other.example.org/x");
        let (_folder, web) = home(&[entry(HERE), elsewhere]);
        let mut outbox = outbox(&web, &Kept::answering(status), random);
        let held = Held::with_room(usize::MAX);
        logged_at(filter, &held, |_| {
            told.into_iter().for_each(|told| outbox.hears(told))
        });
        held.text()
    }

    /// WLOG-07 (D11): each send is one record with the browser's ID, the
    /// push host, the kind, the session reference and the result, at the
    /// normal level. It holds nothing else: not the rest of the address,
    /// no key and nothing the session says.
    #[test]
    fn wlog_07_each_send_is_one_record_with_browser_host_kind_session_and_result() {
        let id = paired(HERE).browser.key.browser_id();
        let who = format!("browser=\"{id}\" host=\"push.example.net\"");
        let fill: Random = randomness::fill;
        let cases = [
            (Some(201), fill, "INFO", "notification sent", "accepted", ""),
            (
                Some(410),
                fill,
                "WARN",
                "notification not sent",
                "refused",
                "",
            ),
            (
                Some(300),
                fill,
                "WARN",
                "notification not sent",
                "refused",
                "",
            ),
            (
                Some(199),
                fill,
                "WARN",
                "notification not sent",
                "refused",
                "",
            ),
            (
                None,
                fill,
                "WARN",
                "notification not sent",
                "unreachable",
                "",
            ),
            (
                Some(201),
                |_| Err(io::Error::other("no random bytes")),
                "WARN",
                "notification not sent",
                "not made",
                " error=no random bytes",
            ),
        ];
        for (status, random, level, message, result, error) in cases {
            let log = recorded("info", status, random, vec![news("laptop/0b7c")]);
            assert_eq!(log.lines().count(), 1, "{log}");
            assert!(log.contains(&format!(" {level} ")), "{log}");
            let record = format!(
                "{message} {who} kind=\"outcome\" session=\"laptop/0b7c\" result=\"{result}\"{error}"
            );
            assert!(log.trim_end().ends_with(&record), "{record}\n{log}");
            for secret in ["/push/one", "make-secret", "BDd3", "localhost"] {
                assert!(!log.contains(secret), "{secret}: {log}");
            }
        }
        // The test notification is about no session.
        let (_folder, web) = home(&[entry(HERE)]);
        let (_, all, _) = subscribed(&web).unwrap();
        let test = Some(Box::new(all[0].clone()));
        let told = vec![Told::Subscribed { all, test }];
        let log = recorded("info", Some(201), fill, told);
        assert_eq!(log.lines().count(), 1, "{log}");
        let record = format!("notification sent {who} kind=\"test\" result=\"accepted\"");
        assert!(log.trim_end().ends_with(&record), "{log}");
        // Attention is the other kind of an event.
        let attention = released(Event {
            session: "a".to_owned(),
            kind: Kind::Attention,
            label: String::new(),
        });
        let log = recorded("info", Some(201), fill, vec![attention]);
        assert!(log.contains("kind=\"attention\" session=\"a\""), "{log}");
    }

    /// WLOG-07 (D11): a notification that is withheld, because its
    /// browser is not paired, is recorded only at the most detailed
    /// level, with the same fields and the reason.
    #[test]
    fn wlog_07_a_withheld_notification_is_recorded_only_at_the_most_detailed_level() {
        let fill: Random = randomness::fill;
        let log = recorded("debug", Some(201), fill, vec![news("a")]);
        assert_eq!(log.lines().count(), 1, "{log}");
        assert!(!log.contains("withheld"), "{log}");
        let log = recorded("trace", Some(201), fill, vec![news("a")]);
        let records: Vec<&str> = log.lines().collect();
        assert_eq!(records.len(), 2, "{log}");
        assert!(records[1].contains(" TRACE "), "{log}");
        let id = paired(HERE).browser.key.browser_id();
        let record = format!(
            "notification withheld browser=\"{id}\" host=\"other.example.org\" kind=\"outcome\" \
             session=\"a\" reason=\"not paired\""
        );
        assert!(records[1].ends_with(&record), "{log}");
    }

    /// WPUSH-04 (N17): a browser that is left out, because its web view says
    /// it, is sent nothing, which is recorded at the most detailed level
    /// alone. The same browser as it is paired at another address is
    /// another paired browser.
    #[test]
    fn wpush_04_a_browser_whose_web_view_says_it_is_sent_nothing() {
        let (_folder, web) = home(&[entry(HERE)]);
        let kept = Kept::answering(Some(201));
        let mut outbox = outbox(&web, &kept, randomness::fill);
        let release = |but| {
            let kind = Kind::Attention;
            let (session, label) = ("a".to_owned(), String::new());
            let event = Event {
                session,
                kind,
                label,
            };
            Told::News(Release { event, but })
        };
        let here = paired(HERE).browser.whose();
        let elsewhere = paired("https://elsewhere.example").browser.whose();
        let held = Held::with_room(usize::MAX);
        logged(&held, |_| {
            outbox.hears(release(vec![elsewhere.clone(), here]));
        });
        assert_eq!(kept.posts().len(), 0);
        let log = held.text();
        assert_eq!(log.lines().count(), 1, "{log}");
        let id = paired(HERE).browser.key.browser_id();
        let record = format!(
            "notification withheld browser=\"{id}\" host=\"push.example.net\" \
             kind=\"attention\" session=\"a\" reason=\"web view open\""
        );
        assert!(
            log.contains(" TRACE ") && log.trim_end().ends_with(&record),
            "{log}"
        );
        outbox.hears(release(vec![elsewhere]));
        assert_eq!(kept.posts().len(), 1);
    }

    /// WPUSH-03 (K14): the host is asked about again for every send. A
    /// subscription whose host is no longer known, because the setting
    /// no longer lists it, is kept and sent nothing, not even the test
    /// notification, which is recorded at the most detailed level alone.
    /// Listed again, it is sent to again.
    #[test]
    fn wpush_03_a_subscription_whose_host_is_no_longer_known_is_kept_and_sent_nothing() {
        let other = "https://other.example.org/push/two";
        let (_folder, web) = home(&[entry(HERE), sent_to(HERE, other)]);
        let kept = Kept::answering(Some(201));
        let mut outbox = outbox(&web, &kept, randomness::fill);
        let both = listing(&["push.example.net", "other.example.org"]);
        outbox.hosts = both.clone();
        outbox.hears(news("a"));
        assert_eq!(kept.posts().len(), 2);

        outbox.hosts = listing(&["push.example.net"]);
        let held = Held::with_room(usize::MAX);
        logged_at("trace", &held, |_| {
            outbox.hears(news("a"));
            let all = outbox.subscriptions.clone();
            let test = Some(Box::new(all[1].clone()));
            outbox.hears(Told::Subscribed { all, test });
        });
        let posts = kept.posts();
        assert_eq!(posts.len(), 3);
        assert_eq!(
            posts[2].endpoint.text(),
            "https://push.example.net/push/one"
        );
        assert_eq!(outbox.subscriptions.len(), 2, "it is kept");
        let log = held.text();
        let records: Vec<&str> = log.lines().collect();
        assert_eq!(records.len(), 3, "{log}");
        let id = paired(HERE).browser.key.browser_id();
        for (record, kind, session) in [
            (records[1], "outcome", " session=\"a\""),
            (records[2], "test", ""),
        ] {
            assert!(record.contains(" TRACE "), "{log}");
            let expected = format!(
                "notification withheld browser=\"{id}\" host=\"other.example.org\" \
                 kind=\"{kind}\"{session} reason=\"push host not known\""
            );
            assert!(record.ends_with(&expected), "{log}");
        }
        assert!(!log.contains("push/two"), "{log}");

        outbox.hosts = both;
        outbox.hears(news("a"));
        assert_eq!(kept.posts().len(), 5);
    }

    /// The thread does what it is told in the order it was told, until
    /// nothing more can come.
    #[test]
    fn the_thread_does_what_it_is_told_until_nothing_more_can_come() {
        let (_folder, web) = home(&[entry(HERE)]);
        let kept = Kept::answering(Some(201));
        let outbox = outbox(&web, &kept, randomness::fill);
        let (news, told) = std::sync::mpsc::channel();
        news.send(self::news("a")).unwrap();
        let all = Vec::new();
        news.send(Told::Subscribed { all, test: None }).unwrap();
        news.send(self::news("b")).unwrap();
        drop(news);
        outbox.run(&told);
        assert_eq!(kept.posts().len(), 1);
    }
}
