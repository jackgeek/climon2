//! Makes the request that tells one browser of one thing: its number, its
//! payload, sealed for that browser alone, and the token that the home's
//! notification key signs. Each request is made anew, also when what it says
//! was tried before: no two have the same salt or key.
use super::{
    BODY,
    lane::Message,
    post::Post,
    sealed::{self, Drawn},
    subscriptions::Subscription,
    tags::Tags,
    text::{self, Kind},
    token::{Key, Random},
};
use climon2_platform::key_storage::KeyStore;
use std::{io, time::Duration};

/// The bits of 64 random ones that a session's number leaves out: it keeps
/// 53, the most a number of a page holds exactly.
const TAG_SPARE_BITS: u32 = 11;

/// The number of the notification that says that more occurred. It stands for
/// no session, so a tap goes to the sessions list, and it is always the same,
/// so that the notification replaces its older one.
const MORE_TAG: u64 = 0;

/// What makes the requests.
pub(super) struct Composer {
    /// The home's key files, in its `web` folder.
    pub(super) store: KeyStore,
    pub(super) random: Random,
    /// The date, as the time since the Unix epoch.
    pub(super) wall: fn() -> Duration,
    /// The home's notification key, once the first notification needed it.
    pub(super) key: Option<Key>,
    /// The number that stands for each session in its notifications. This
    /// thread alone draws them.
    pub(super) tags: Tags,
}

impl Composer {
    /// The request that tells `to` what `message` says.
    pub(super) fn request(&mut self, message: &Message, to: &Subscription) -> io::Result<Post> {
        let tag = self.tag(message)?;
        self.post(message, to, tag)
    }

    /// The home's notification key, made if the home has none.
    fn key(&mut self) -> io::Result<&Key> {
        if self.key.is_none() {
            self.key = Some(Key::of(&self.store, self.random)?);
        }
        Ok(self.key.as_ref().expect("it was just made"))
    }

    /// A number of 53 random bits, and never [`MORE_TAG`]: a page reads it as
    /// a number without losing any of it, and it means nothing to anybody
    /// else.
    pub(super) fn drawn(&self) -> io::Result<u64> {
        let mut drawn = [u8::default(); 8];
        (self.random)(&mut drawn)?;
        Ok((u64::from_be_bytes(drawn) >> TAG_SPARE_BITS).max(MORE_TAG + 1))
    }

    /// The number of the notification `message`. The one that stands for a
    /// session is drawn when the session is first told of, and the same for
    /// as long as this web monitor runs, so that a device can replace the
    /// session's older notification. A test notification has a number of its
    /// own.
    pub(super) fn tag(&mut self, message: &Message) -> io::Result<u64> {
        match (&message.session, message.kind) {
            (Some(session), _) => self.tags.of(session, || self.drawn()),
            (None, Kind::More) => Ok(MORE_TAG),
            (None, _) => self.drawn(),
        }
    }

    /// The request that tells `to` what `message` says, with the number
    /// `tag`.
    pub(super) fn post(
        &mut self,
        message: &Message,
        to: &Subscription,
        tag: u64,
    ) -> io::Result<Post> {
        let navigate = format!("{}/#notification={tag}", to.address);
        let (tag, label) = (tag.to_string(), &message.label);
        let payload = text::payload(message.kind, label, to.hide_names, &navigate, &tag);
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::push::{
        subscribed,
        subscriptions::tests::{HERE, entry},
        tests::{home, wall},
        token,
    };
    use std::path::Path;

    fn composer(web: &Path, random: Random) -> Composer {
        Composer {
            store: subscribed(web).unwrap().0,
            random,
            wall,
            key: None,
            tags: Tags::default(),
        }
    }

    /// What a notification about `session` says.
    fn about(session: &str) -> Message {
        Message {
            kind: Kind::Failed,
            session: Some(session.to_owned()),
            label: "make".to_owned(),
        }
    }

    /// Without random bytes no request is made, and no number is kept.
    #[test]
    fn without_random_bytes_no_request_is_made() {
        let (_folder, web) = home(&[entry(HERE)]);
        let to = subscribed(&web).unwrap().1.held[0].clone();
        let mut dry = composer(&web, |_| Err(io::Error::other("no random bytes")));
        for message in [about("a"), Message::alone(Kind::Test)] {
            let error = dry.request(&message, &to).unwrap_err();
            assert_eq!(error.to_string(), "no random bytes");
        }
        assert_eq!(dry.tags.count(), 0);
        // Random bytes that are no key seal nothing either.
        let mut zeros = composer(&web, |_| Ok(()));
        let error = zeros.post(&about("a"), &to, 1).unwrap_err();
        assert_eq!(error.to_string(), "the notification could not be sealed");
    }

    /// WPUSH-05 (M33): the notification that says more occurred has the
    /// number 0, which no session's and no test's is, whatever is drawn.
    #[test]
    fn wpush_05_no_number_that_is_drawn_is_the_one_that_says_more_occurred() {
        let (_folder, web) = home(&[]);
        let mut zeros = composer(&web, |bytes| {
            bytes.fill(0);
            Ok(())
        });
        assert_eq!(zeros.tag(&Message::alone(Kind::More)).unwrap(), 0);
        assert_eq!(zeros.tag(&Message::alone(Kind::Test)).unwrap(), 1);
        assert_eq!(zeros.tag(&about("a")).unwrap(), 1);
    }

    /// The number that stands for a session is the first 53 bits of the
    /// random bytes drawn for it, drawn once. A notification about no
    /// session has a number drawn for it alone.
    #[test]
    fn a_sessions_number_is_53_random_bits_drawn_once() {
        let (_folder, web) = home(&[entry(HERE)]);
        let mut composer = self::composer(&web, token::tests::counted);
        assert_eq!(
            composer.tag(&about("a")).unwrap(),
            0x0102_0304_0506_0708 >> 11
        );
        assert_eq!(
            composer.tag(&Message::alone(Kind::Test)).unwrap(),
            0x0102_0304_0506_0708 >> 11
        );
        assert_eq!(composer.tags.count(), 1, "kept for the session alone");
        composer.random = |_| panic!("drawn once");
        assert_eq!(
            composer.tag(&about("a")).unwrap(),
            0x0102_0304_0506_0708 >> 11
        );
        assert_eq!(composer.tags.count(), 1);
        // The largest is the largest number a page holds exactly.
        composer.random = |bytes| {
            bytes.fill(0xff);
            Ok(())
        };
        assert_eq!(composer.tag(&about("b")).unwrap(), 9_007_199_254_740_991);
        assert_eq!(
            composer.tag(&Message::alone(Kind::Test)).unwrap(),
            9_007_199_254_740_991
        );
    }
}
