//! The toast queue (spec #73, "Presentation (Toasts)" and "Toast
//! eligibility"; #115; #859): pure, but for a log line as each toast's
//! title shows. A toast announces an attention episode
//! or a final outcome once per run, never while this monitor views the
//! session it is about: the ledger, keyed per session by episode or the one
//! final outcome, lasts the whole run. Copies and notices, which are about
//! no session, join the same queue. The queue holds three toasts, the one
//! shown among them (owner decision on #115, 2026-11-16), then one more
//! toast stands for everything after them.
//! A consumer with several views has the one queue for all of them, each
//! toast for the views it is meant for (`views`, #1319).
//! One toast shows at a time: drawn, its label held, faded, and erased, at
//! the timings its consumer gives. The hold, and the bell of a toast that
//! rings, start once the frame showing its full title has been written to
//! the consumer's device (owner decision on #115, 2026-11-17). Where a
//! toast sits, whether it fits and what it covers are its consumer's to say
//! (ADR 0011): the queue asks, and never places one. A consumer whose
//! layout no longer has room for the shown toast hands it back
//! ([`Toasts::requeue`]), to show again later without a second bell.
//! A tip ([`Toasts::tip`], #2082) is outside that queue: it takes none of
//! its places, shows only when nothing in it waits, for a hold of its own,
//! and leaves for good once another toast can show.
use crate::{SessionState, machine::SessionAt, registry::News};
use std::{
    collections::{BTreeSet, VecDeque},
    time::{Duration, Instant},
};

mod bells;
mod shown;
mod timing;
mod views;

use crate::HolderId;
use shown::{Queued, Shown};
pub use timing::{Schedule, Text, Timings, schedule, text};
use views::Views;

/// The toast that follows a full queue (owner decision on #115).
pub const MORE: &str = "More events occurred. Check sessions list";
/// What a [`Kind::Unconfirmed`] toast says about the session called `name`:
/// its name, or its label without one (owner's wording on #2114).
pub fn unconfirmed(name: &str) -> String {
    format!("Some keys may not have reached {name}. Check before typing them again.")
}

/// How many toasts the queue holds, the one shown among them.
const QUEUED: usize = 3;

/// What raised a toast, which its consumer shows by its border's colour
/// (toasts.md, "Border colour").
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    /// What every view meant to see it is shown ahead of any other toast,
    /// as who was paired or revoked (#1137): no overflow toast stands for
    /// it, and a dismissal keeps it from no view that has yet to show it.
    /// The terminal interface raises none.
    Announcement,
    Attention,
    Failed,
    Succeeded,
    Copy,
    Overflow,
    Notice,
    /// A link toast: a relay's link is now in this state, whose label the
    /// toast says (#1492).
    Link(SessionState),
    /// The first-run toast, or a tip.
    Hint,
    /// Keys typed into its session, or text pasted, may not have arrived
    /// (#2114). Its label is the session's; [`unconfirmed`] says the rest.
    Unconfirmed,
}

impl Kind {
    /// Whether a toast of this kind rings the bell: attention and final
    /// outcomes do, nothing else (toasts.md, "The bell").
    pub fn rings(self) -> bool {
        matches!(self, Self::Attention | Self::Failed | Self::Succeeded)
    }

    /// The kind of toast `news` raises.
    fn of(news: News) -> Self {
        match news {
            News::Attention(_) => Self::Attention,
            News::Final { succeeded: true } => Self::Succeeded,
            News::Final { succeeded: false } => Self::Failed,
        }
    }
}

/// What one toast says, what raised it and the session it is about, if
/// any: its label, or [`MORE`], and the line under it a copy too large to
/// offer has. No toast carries a key hint (#851).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Toast {
    pub kind: Kind,
    pub session: Option<SessionAt>,
    /// The relay the toast names, by the name this monitor remembers it
    /// by: a remote session's copy, or a link toast's relay (#1474). Its
    /// consumer shows it apart from the label, never as part of that text;
    /// the machine of any other toast about a session is its row's.
    pub machine: Option<String>,
    pub label: String,
    pub detail: Option<String>,
}

/// The toasts of one monitor run.
pub struct Toasts {
    timings: Timings,
    /// What each session already announced: toasted, or a final outcome
    /// first learned while viewed.
    ledger: BTreeSet<(SessionAt, News)>,
    waiting: VecDeque<Queued>,
    /// The [`MORE`] toast follows the waiting ones.
    more: bool,
    /// The views the [`MORE`] toast is for: none while it does not follow.
    left_out: Views,
    /// The announcements waiting to show, before every other toast.
    announcements: VecDeque<Queued>,
    /// The tip waiting for a moment when nothing else does.
    tip: Option<Queued>,
    /// Every view there is.
    views: Views,
    /// The views whose bell is to ring and was not asked for yet (`bells`).
    bells: Views,
    shown: Option<Shown>,
}

/// The shown toast as it is at one moment, for a consumer to draw.
pub struct Showing<'a> {
    pub toast: &'a Toast,
    /// How long ago it began.
    pub elapsed: Duration,
    pub schedule: Schedule,
    pub timings: Timings,
}

impl Default for Toasts {
    fn default() -> Self {
        Self::new(Timings::default())
    }
}

impl Toasts {
    /// No toasts yet, each to show at `timings`, in the one view of
    /// [`HolderId::SOLE`].
    pub fn new(timings: Timings) -> Self {
        Self {
            timings,
            ledger: BTreeSet::new(),
            waiting: VecDeque::new(),
            more: false,
            left_out: Views::new(),
            announcements: VecDeque::new(),
            tip: None,
            views: Views::from([HolderId::SOLE]),
            bells: Views::new(),
            shown: None,
        }
    }

    /// `id`, labelled `label`, announced `news` while this monitor `viewed`
    /// it or not. Each is toasted at most once per run. A final outcome
    /// learned while viewed is never toasted; an episode first seen while
    /// viewed stays eligible, to be announced again unviewed once a menu
    /// opens. For a consumer with one view.
    pub fn announce(&mut self, id: &SessionAt, news: News, label: String, viewed: bool) {
        self.announced(id, news, label, viewed.then_some(HolderId::SOLE));
    }

    /// [`Toasts::announce`] of news that `viewer` viewed as it arrived, if
    /// any view did: the toast is for every other view. With no view at all
    /// it counts as announced, so that no view that comes later is shown it.
    pub(crate) fn announced(
        &mut self,
        id: &SessionAt,
        news: News,
        label: String,
        viewer: Option<HolderId>,
    ) {
        let views = self.all_but(viewer);
        let viewed = views.is_empty();
        let kind = Kind::of(news);
        let eligible = viewer.is_some_and(|_| kind == Kind::Attention);
        if viewed && eligible || !self.ledger.insert((id.clone(), news)) {
            return;
        }
        if !viewed {
            let toast = Toast {
                kind,
                session: Some(id.clone()),
                machine: None,
                label,
                detail: None,
            };
            self.queue_for(toast, views);
        }
    }

    /// `id`'s clipboard copy's toast (#476): `label`, with `detail` below
    /// it if any, naming `machine` for a remote session. Each copy toasts,
    /// whatever the ledger holds or the monitor views, within the queue's
    /// bound.
    pub(crate) fn copied(
        &mut self,
        id: &SessionAt,
        machine: Option<String>,
        (label, detail): (String, Option<String>),
    ) {
        self.queue(Toast {
            kind: Kind::Copy,
            session: Some(id.clone()),
            machine,
            label,
            detail,
        });
    }

    /// A notice of `kind` saying `text`, about no session (#859): one the
    /// same as a toast queued or shown is dropped.
    pub fn notice(&mut self, kind: Kind, text: String) {
        self.noticed(kind, None, text);
    }

    /// A notice saying the label of `state`, the state the link of the relay
    /// this monitor remembers as `machine` is now in (toasts.md, "Link
    /// toasts"): for every view, and merged as any notice is.
    pub fn link(&mut self, machine: String, state: SessionState) {
        self.noticed(Kind::Link(state), Some(machine), state.text().to_owned());
    }

    /// A tip saying `text`, about no session, to hold for `hold` whatever
    /// the timings say (#2082). It waits outside the queue, so it takes none
    /// of its places, and begins only once nothing in the queue waits. When
    /// another toast can show, a tip on screen leaves at once and does not
    /// come back.
    pub fn tip(&mut self, text: String, hold: Duration) {
        let toast = Toast {
            kind: Kind::Hint,
            session: None,
            machine: None,
            label: text,
            detail: None,
        };
        self.tip = Some(Queued {
            tip: Some(hold),
            ..Queued::new(toast, self.views.clone())
        });
    }

    fn noticed(&mut self, kind: Kind, machine: Option<String>, text: String) {
        let toast = Toast {
            kind,
            session: None,
            machine,
            label: text,
            detail: None,
        };
        self.merge(toast, self.views.clone());
    }

    /// `toast` queues for every view.
    fn queue(&mut self, toast: Toast) {
        self.queue_for(toast, self.views.clone());
    }

    /// The toasts waiting to show, in turn, before any [`MORE`] toast.
    pub fn waiting(&self) -> impl Iterator<Item = &Toast> {
        self.waiting.iter().map(|queued| &queued.toast)
    }

    /// The shown toast, if one shows.
    pub fn shown(&self) -> Option<&Toast> {
        self.shown.as_ref().map(|shown| &shown.content)
    }

    /// The shown toast as it is at `now`, if one shows.
    pub fn showing(&self, now: Instant) -> Option<Showing<'_>> {
        self.shown.as_ref().map(|shown| Showing {
            toast: &shown.content,
            elapsed: shown.elapsed(now),
            schedule: shown.schedule(self.timings),
            timings: shown.timings(self.timings),
        })
    }
}

fn more() -> Toast {
    Toast {
        kind: Kind::Overflow,
        session: None,
        machine: None,
        label: MORE.to_owned(),
        detail: None,
    }
}

#[cfg(test)]
mod tests {
    use super::timing::tests::{DRAW, HOLD, T, at_default, fading, ms};
    use super::*;

    fn id(suffix: u8) -> SessionAt {
        let id = format!("00000000-0000-4000-8000-0000000000{suffix:02x}");
        SessionAt::local(id.parse().unwrap())
    }

    /// An arbitrary instant the tests' clock starts from: they move it on
    /// with durations and never wait for real time to pass.
    fn epoch() -> Instant {
        climon2_platform::clock::epoch()
    }

    /// More toasts than any test queues: the waiting ones, then [`MORE`].
    const SHOWN_AT_MOST: usize = 8;

    /// The frame showing the shown toast's full title finished writing at
    /// `at`.
    fn title(toasts: &mut Toasts, at: Instant) -> bool {
        let began = toasts.shown.as_ref().unwrap().began;
        toasts.titled(began, at)
    }

    /// Whether a toast begins in the frame at `now`.
    fn begins(toasts: &mut Toasts, now: Instant) -> bool {
        let before = toasts.shown.as_ref().map(|shown| shown.began);
        toasts.advance(now, |_| true);
        let after = toasts.shown.as_ref().map(|shown| shown.began);
        after.is_some() && after != before
    }

    /// The label of each toast shown, in turn, until none is left, each
    /// title written as soon as it is drawn. It stops after [`SHOWN_AT_MOST`],
    /// so a queue that never empties fails its test instead of growing
    /// without bound.
    fn shown_in_turn(toasts: &mut Toasts, start: Instant) -> Vec<String> {
        let mut labels = Vec::new();
        let mut now = start;
        while labels.len() < SHOWN_AT_MOST && begins(toasts, now) {
            labels.push(toasts.shown.as_ref().unwrap().content.label.clone());
            title(toasts, now + DRAW);
            now += ms(3100);
        }
        labels
    }

    /// NOT-01 (pure supplement): each attention episode and each final
    /// outcome is toasted at most once per session for the whole run, so a
    /// repeat, as a reconnection brings, toasts nothing; the same episode
    /// of another session toasts. An episode first seen while viewed is not
    /// toasted but stays eligible, toasting once announced unviewed, as a
    /// menu opening announces it; a final outcome learned while viewed
    /// never toasts. No toast carries a key hint (#851).
    #[test]
    fn each_episode_and_final_outcome_toasts_once_unless_viewed() {
        let mut toasts = Toasts::default();
        let (alpha, beta) = (id(1), id(2));
        let announce = |toasts: &mut Toasts, id: &SessionAt, news, viewed| {
            toasts.announce(id, news, format!("{news:?} {id}"), viewed);
        };
        announce(&mut toasts, &alpha, News::Attention(1), false);
        announce(&mut toasts, &alpha, News::Attention(1), false);
        announce(&mut toasts, &beta, News::Attention(1), false);
        announce(&mut toasts, &alpha, News::Attention(2), true);
        announce(&mut toasts, &alpha, News::Final { succeeded: true }, true);
        announce(&mut toasts, &alpha, News::Final { succeeded: true }, false);
        let first: Vec<_> = toasts.waiting.iter().map(|q| q.toast.clone()).collect();
        let attention = |label: &str, id: &SessionAt| Toast {
            kind: Kind::Attention,
            session: Some(id.clone()),
            machine: None,
            label: label.to_owned(),
            detail: None,
        };
        assert_eq!(
            first,
            [
                attention(&format!("Attention(1) {alpha}"), &alpha),
                attention(&format!("Attention(1) {beta}"), &beta),
            ]
        );
        announce(&mut toasts, &alpha, News::Attention(2), false);
        announce(&mut toasts, &alpha, News::Attention(2), false);
        announce(&mut toasts, &beta, News::Final { succeeded: true }, false);
        let labels = shown_in_turn(&mut toasts, epoch());
        assert_eq!(
            labels,
            [
                format!("Attention(1) {alpha}"),
                format!("Attention(1) {beta}"),
                format!("Attention(2) {alpha}"),
                MORE.to_owned(),
            ]
        );
    }

    /// The label of the toast shown at `now`, if one began then; its title
    /// is written as soon as it is drawn.
    fn began(toasts: &mut Toasts, now: Instant) -> Option<String> {
        let began = begins(toasts, now);
        if began {
            title(toasts, now + DRAW);
        }
        began.then(|| toasts.shown.as_ref().unwrap().content.label.clone())
    }

    fn episode(toasts: &mut Toasts, episode: u64) {
        let label = format!("E{episode}");
        toasts.announce(&id(1), News::Attention(episode), label, false);
    }

    /// NOT-02 (pure supplement; owner decision on #115): the queue holds
    /// three toasts, the one shown among them, so the same toasts show
    /// whether frames meet arrivals together or one by one: a fourth makes
    /// the `More events occurred` toast follow the three, every later one
    /// coalescing into it, and once it shows toasts queue again. A toast
    /// begins only in a frame where none shows, one per frame.
    #[test]
    fn the_queue_holds_three_toasts_and_one_more_stands_for_the_rest() {
        let start = epoch();
        let mut together = Toasts::default();
        for number in 1..=5 {
            episode(&mut together, number);
        }
        let mut apart = Toasts::default();
        episode(&mut apart, 1);
        assert_eq!(began(&mut apart, start).as_deref(), Some("E1"));
        assert_eq!(began(&mut apart, start), None);
        episode(&mut apart, 2);
        episode(&mut apart, 3);
        assert!(!apart.more);
        episode(&mut apart, 4);
        assert!(apart.more);
        episode(&mut apart, 5);
        let shown = |toasts: &mut Toasts, first: Instant| {
            let times = (0..5).map(|turn| first + ms(3100) * turn);
            times.map(|now| began(toasts, now)).collect::<Vec<_>>()
        };
        let expected = [Some("E2".to_owned()), Some("E3".to_owned())];
        let after = shown(&mut apart, start + ms(3100));
        assert_eq!(after[..2], expected);
        assert_eq!(after[2..], [Some(MORE.to_owned()), None, None]);
        let all = shown(&mut together, start);
        assert_eq!(all[0].as_deref(), Some("E1"));
        assert_eq!(all[1..3], expected);
        assert_eq!(all[3..], [Some(MORE.to_owned()), None]);
        let mut again = Toasts::default();
        for number in 1..=4 {
            episode(&mut again, number);
        }
        assert_eq!(began(&mut again, start).as_deref(), Some("E1"));
        assert_eq!(began(&mut again, start + ms(3099)), None);
        assert_eq!(began(&mut again, start + ms(3100)).as_deref(), Some("E2"));
        assert_eq!(began(&mut again, start + ms(6200)).as_deref(), Some("E3"));
        let more = start + ms(9300);
        assert_eq!(began(&mut again, more).as_deref(), Some(MORE));
        episode(&mut again, 5);
        assert_eq!(began(&mut again, more + ms(3100)).as_deref(), Some("E5"));
    }

    /// NOT-02 (pure supplement; owner decision on #115, 2026-11-17): the
    /// hold starts when the frame first showing the full title has been
    /// written, however late: until then the title stays, and the toast
    /// never ends. Only that first frame is titling, never one before the
    /// border is drawn, a later one, a redraw or a resize, nor one where
    /// the toast does not fit or none shows; a later write never moves
    /// the hold.
    #[test]
    fn the_hold_starts_when_the_title_has_been_written() {
        let mut toasts = Toasts::default();
        let start = epoch();
        // The consumer places the toast.
        let host = true;
        assert_eq!(toasts.titling(start + DRAW, host), None);
        assert!(!toasts.titled(start, start + DRAW));
        toasts.announce(
            &id(1),
            News::Final { succeeded: true },
            "Build".to_owned(),
            false,
        );
        toasts.advance(start, |_| host);
        assert_eq!(toasts.titling(start + ms(399), host), None);
        assert_eq!(toasts.titling(start + DRAW, host), Some(start));
        assert_eq!(toasts.titling(start + DRAW, false), None);
        let late = start + ms(5000);
        toasts.advance(late, |_| host);
        let shown = toasts.shown.as_ref().unwrap();
        assert_eq!(shown.text(late, T), Text::Shown);
        assert_eq!(toasts.titling(late, host), Some(start));
        assert!(!toasts.titled(start + ms(1), late));
        assert!(toasts.titled(start, late));
        assert!(!toasts.titled(start, late + ms(1000)));
        assert_eq!(toasts.titling(late + ms(1), host), None);
        assert_eq!(toasts.titling(late + ms(1), host), None);
        let shown = toasts.shown.as_ref().unwrap();
        assert_eq!(shown.titled, Some(ms(5000)));
        assert_eq!(shown.text(late + ms(1999), T), Text::Shown);
        assert_eq!(shown.text(late + HOLD, T), Text::Faded);
        assert_eq!(shown.text(late + ms(2300), T), Text::Hidden);
        toasts.advance(late + ms(2699), |_| host);
        assert!(toasts.shown.is_some());
        toasts.advance(late + ms(2700), |_| host);
        assert!(toasts.shown.is_none());
    }

    /// NOT-02 (pure supplement; owner decision on #115, 2026-11-17): a
    /// toast dismissed before its title was shown never titles, so never
    /// rings: dismissed while drawing, or once drawn but before the frame
    /// with its title was written, it erases what was drawn, as fast as it
    /// drew it.
    #[test]
    fn a_toast_dismissed_before_its_title_never_titles() {
        // The consumer places the toast.
        let host = true;
        let start = epoch();
        for (dismissed, end) in [(200, 400), (450, 850)] {
            let mut toasts = Toasts::default();
            toasts.announce(
                &id(1),
                News::Final { succeeded: true },
                "Build".to_owned(),
                false,
            );
            toasts.advance(start, |_| host);
            toasts.dismiss(start + ms(dismissed));
            for later in [dismissed, 400.max(dismissed), 600] {
                assert_eq!(toasts.titling(start + ms(later), host), None, "{later}");
            }
            // A frame with its title, drawn before the dismissal, finished
            // writing after it.
            assert!(!toasts.titled(start, start + ms(600)));
            assert_eq!(toasts.shown.as_ref().unwrap().schedule(T).end, ms(end));
        }
        let titled = at_default(Some(ms(400)), Some(ms(450)));
        assert_eq!(titled, fading(ms(450)));
    }

    /// NOT-02 (pure supplement): a dismissal counts from when the toast
    /// began, only the first one counts, and with no toast shown nothing
    /// happens; a dismissed toast ends early, and the next begins then.
    #[test]
    fn a_dismissed_toast_ends_early_and_the_next_begins() {
        let mut toasts = Toasts::default();
        let start = epoch();
        toasts.dismiss(start);
        for episode in 1..=2 {
            toasts.announce(
                &id(1),
                News::Attention(episode),
                format!("E{episode}"),
                false,
            );
        }
        assert!(begins(&mut toasts, start));
        toasts.dismiss(start + ms(100));
        toasts.dismiss(start + ms(150));
        assert!(!begins(&mut toasts, start + ms(199)));
        assert!(begins(&mut toasts, start + ms(200)));
        assert_eq!(toasts.shown.as_ref().unwrap().content.label, "E2");
    }

    /// What a consumer draws: the shown toast, how long ago it began and
    /// its schedule, and nothing while none shows; a toast its consumer
    /// has no room for waits.
    #[test]
    fn the_shown_toast_is_offered_as_it_is_now() {
        let mut toasts = Toasts::default();
        let start = epoch();
        assert!(toasts.shown().is_none());
        assert!(toasts.showing(start).is_none());
        toasts.announce(
            &id(1),
            News::Final { succeeded: true },
            "Build".to_owned(),
            false,
        );
        toasts.advance(start, |_| false);
        assert!(toasts.shown().is_none());
        toasts.advance(start, |toast| toast.label == "Build");
        assert_eq!(
            toasts.shown().map(|toast| toast.label.as_str()),
            Some("Build")
        );
        toasts.dismiss(start + ms(100));
        let showing = toasts.showing(start + ms(150)).unwrap();
        assert_eq!(showing.toast.label, "Build");
        assert_eq!(showing.elapsed, ms(150));
        assert_eq!(showing.schedule, at_default(None, Some(ms(100))));
    }

    /// The kinds of the toasts shown in turn, each title written as soon
    /// as it is drawn, and whether each one's bell rang.
    fn kinds_in_turn(toasts: &mut Toasts, start: Instant) -> Vec<(Kind, bool)> {
        let mut kinds = Vec::new();
        let mut now = start;
        while kinds.len() < SHOWN_AT_MOST && begins(toasts, now) {
            let kind = toasts.shown().unwrap().kind;
            kinds.push((kind, title(toasts, now + DRAW)));
            now += ms(3100);
        }
        kinds
    }

    /// STA-10, CLP-01 (pure supplement, #1474): a remote session's copy and
    /// a link toast name their relay apart from their text, which never
    /// holds it; a link toast merges with one the same, and not with a
    /// notice that says the same of no relay or of another.
    #[test]
    fn a_toast_names_its_relay_apart_from_its_text() {
        let mut toasts = Toasts::default();
        let copy = ("vim: copied 2 B".to_owned(), None);
        toasts.copied(&id(1), Some("laptop".to_owned()), copy);
        toasts.link("laptop".to_owned(), SessionState::LinkLost);
        toasts.link("laptop".to_owned(), SessionState::LinkLost);
        toasts.notice(Kind::Notice, "Link lost".to_owned());
        let queued: Vec<_> = toasts.waiting.iter().map(|q| q.toast.clone()).collect();
        let named = |toast: &Toast| (toast.kind, toast.machine.clone(), toast.label.clone());
        assert_eq!(
            queued.iter().map(named).collect::<Vec<_>>(),
            [
                (
                    Kind::Copy,
                    Some("laptop".to_owned()),
                    "vim: copied 2 B".to_owned()
                ),
                (
                    Kind::Link(SessionState::LinkLost),
                    Some("laptop".to_owned()),
                    "Link lost".to_owned()
                ),
                (Kind::Notice, None, "Link lost".to_owned()),
            ]
        );
        let mut others = Toasts::default();
        others.link("laptop".to_owned(), SessionState::LinkLost);
        others.link("yak".to_owned(), SessionState::LinkLost);
        assert_eq!(others.waiting.len(), 2);
    }

    /// TST-06, TST-07 (Library, #859): every toast carries its kind and
    /// session; attention and final outcomes ring, once each, and copies,
    /// notices, the first-run toast and the overflow toast never do. All
    /// share one queue of three and its overflow toast.
    #[test]
    fn tst_06_every_kind_shares_the_queue_and_only_session_news_rings() {
        let mut toasts = Toasts::default();
        let (alpha, beta) = (id(1), id(2));
        toasts.announce(
            &alpha,
            News::Final { succeeded: false },
            "a".to_owned(),
            false,
        );
        toasts.copied(&beta, None, ("b: copied 2 B".to_owned(), None));
        toasts.notice(Kind::Hint, "Press Ctrl+P for commands".to_owned());
        toasts.notice(Kind::Notice, "Bell off".to_owned());
        toasts.announce(
            &beta,
            News::Final { succeeded: true },
            "b".to_owned(),
            false,
        );
        let shown: Vec<_> = toasts
            .waiting
            .iter()
            .map(|q| q.toast.session.clone())
            .collect();
        assert_eq!(shown, [Some(alpha), Some(beta.clone()), None]);
        let start = epoch();
        assert_eq!(
            kinds_in_turn(&mut toasts, start),
            [
                (Kind::Failed, true),
                (Kind::Copy, false),
                (Kind::Hint, false),
                (Kind::Overflow, false),
            ]
        );
        let mut more = Toasts::default();
        more.announce(&beta, News::Attention(1), "b".to_owned(), false);
        more.announce(
            &beta,
            News::Final { succeeded: true },
            "b".to_owned(),
            false,
        );
        more.notice(Kind::Notice, "Chrome on".to_owned());
        assert_eq!(
            kinds_in_turn(&mut more, start),
            [
                (Kind::Attention, true),
                (Kind::Succeeded, true),
                (Kind::Notice, false),
            ]
        );
    }

    /// LNK-08 (pure supplement; toasts.md, "Link toasts"): a link toast
    /// names its relay apart from its text, which is the label of the state
    /// its link is in and never holds the relay's name. It is for every
    /// view, merges with one the same, and not with a notice that says the
    /// same of no relay, nor with one of another relay or another state.
    #[test]
    fn lnk_08_a_link_toast_names_its_relay_apart_from_its_text() {
        let mut toasts = Toasts::default();
        toasts.link("laptop".to_owned(), SessionState::LinkLost);
        toasts.link("laptop".to_owned(), SessionState::LinkLost);
        toasts.notice(Kind::Notice, "Link lost".to_owned());
        toasts.link("yak".to_owned(), SessionState::LinkLost);
        let queued = toasts.waiting.iter().map(|queued| {
            let Toast {
                kind,
                session,
                machine,
                label,
                detail,
            } = queued.toast.clone();
            assert_eq!((session, detail), (None, None));
            assert_eq!(queued.views, toasts.views, "it is for every view");
            (kind, machine, label)
        });
        let link = |machine: &str, state, label: &str| {
            (
                Kind::Link(state),
                Some(machine.to_owned()),
                label.to_owned(),
            )
        };
        assert_eq!(
            queued.collect::<Vec<_>>(),
            [
                link("laptop", SessionState::LinkLost, "Link lost"),
                (Kind::Notice, None, "Link lost".to_owned()),
                link("yak", SessionState::LinkLost, "Link lost"),
            ]
        );
        let mut states = Toasts::default();
        states.link("yak".to_owned(), SessionState::LinkLost);
        states.link("yak".to_owned(), SessionState::RelayFull);
        let said = states
            .waiting()
            .map(|toast| (toast.kind, toast.label.as_str()));
        assert_eq!(
            said.collect::<Vec<_>>(),
            [
                (Kind::Link(SessionState::LinkLost), "Link lost"),
                (Kind::Link(SessionState::RelayFull), "Relay full"),
            ]
        );
        assert!(!Kind::Link(SessionState::LinkLost).rings());
    }

    /// TST-06 (Library, #859): a notice with the kind and text of one
    /// queued or shown is not queued again; one of another kind, or once
    /// the first has gone, is.
    #[test]
    fn tst_06_an_identical_notice_is_not_queued_twice() {
        let mut toasts = Toasts::default();
        let start = epoch();
        toasts.notice(Kind::Notice, "Bell on".to_owned());
        assert!(begins(&mut toasts, start));
        toasts.notice(Kind::Notice, "Bell on".to_owned());
        toasts.notice(Kind::Notice, "Bell off".to_owned());
        toasts.notice(Kind::Notice, "Bell off".to_owned());
        toasts.notice(Kind::Hint, "Bell off".to_owned());
        title(&mut toasts, start + DRAW);
        let labels: Vec<_> = toasts
            .waiting
            .iter()
            .map(|q| (q.toast.kind, q.toast.label.as_str()))
            .collect();
        assert_eq!(
            labels,
            [(Kind::Notice, "Bell off"), (Kind::Hint, "Bell off")]
        );
        assert!(!toasts.more);
        let labels = shown_in_turn(&mut toasts, start + ms(3100));
        assert_eq!(labels, ["Bell off", "Bell off"]);
        toasts.notice(Kind::Notice, "Bell on".to_owned());
        assert_eq!(toasts.waiting.len(), 1);
    }

    /// TST-04 (Library, #859): a shown toast its consumer's layout no
    /// longer has room for goes back to the front of the queue and shows
    /// again in full later, its bell never ringing twice; one requeued
    /// before its title was written rings once it is. One already
    /// dismissed or fading just goes, and with none shown nothing happens.
    #[test]
    fn tst_04_a_requeued_toast_shows_again_first_without_a_second_bell() {
        let start = epoch();
        let mut toasts = Toasts::default();
        toasts.requeue(start);
        episode(&mut toasts, 1);
        episode(&mut toasts, 2);
        assert!(begins(&mut toasts, start));
        assert!(title(&mut toasts, start + DRAW));
        toasts.requeue(start + ms(1000));
        assert!(toasts.shown().is_none());
        assert!(begins(&mut toasts, start + ms(1000)));
        assert_eq!(toasts.shown().unwrap().label, "E1");
        assert_eq!(toasts.titling(start + ms(1399), true), None);
        assert!(toasts.titling(start + ms(1400), true).is_some());
        assert!(!title(&mut toasts, start + ms(1400)));
        let showing = toasts.showing(start + ms(3399)).unwrap();
        assert_eq!(text(showing.elapsed, &showing.schedule), Text::Shown);
        toasts.requeue(start + ms(3400));
        assert!(begins(&mut toasts, start + ms(3400)));
        assert_eq!(toasts.shown().unwrap().label, "E2");
        toasts.requeue(start + ms(3500));
        assert!(begins(&mut toasts, start + ms(3500)));
        assert!(title(&mut toasts, start + ms(3900)), "E2 never rang before");
        toasts.dismiss(start + ms(4000));
        toasts.requeue(start + ms(4000));
        assert!(!begins(&mut toasts, start + ms(4000)));
    }

    /// #1173: each time a toast's title is shown the log says so, by its
    /// kind and the session it is about, if any, never by its text. A
    /// second report of the same frame, and a toast dismissed before its
    /// title showed, log nothing; a requeued toast logs again as it shows
    /// again.
    #[test]
    fn a_toast_whose_title_shows_is_logged_by_kind_and_session() {
        let start = epoch();
        let mut toasts = Toasts::default();
        toasts.announce(&id(1), News::Attention(1), "SECRET-TITLE".to_owned(), false);
        toasts.notice(Kind::Notice, "Bell on".to_owned());
        assert!(begins(&mut toasts, start));
        let log = crate::tests::logged(|| {
            title(&mut toasts, start + DRAW);
            title(&mut toasts, start + DRAW);
        });
        let line = format!("toast shown kind=Attention session={}", id(1));
        assert_eq!(log.matches(&line).count(), 1, "{log}");
        assert_eq!(log.lines().count(), 1, "{log}");
        assert!(!log.contains("SECRET-TITLE"), "{log}");
        let requeued = crate::tests::logged(|| {
            toasts.requeue(start + ms(1000));
            assert!(begins(&mut toasts, start + ms(1000)));
            title(&mut toasts, start + ms(1400));
        });
        assert!(requeued.contains(&line), "{requeued}");
        let notice = crate::tests::logged(|| {
            assert!(begins(&mut toasts, start + ms(4500)));
            toasts.dismiss(start + ms(4600));
            title(&mut toasts, start + ms(4900));
        });
        assert_eq!(notice, "");
        toasts.notice(Kind::Notice, "Bell off".to_owned());
        assert!(begins(&mut toasts, start + ms(6000)));
        let notice = crate::tests::logged(|| {
            title(&mut toasts, start + ms(6400));
        });
        assert!(notice.ends_with(" toast shown kind=Notice\n"), "{notice:?}");
    }

    /// NOT-02 (Library, #859): the timings come from the consumer, and a
    /// zero step is immediate.
    #[test]
    fn the_timings_are_the_consumers() {
        let timings = Timings {
            border: ms(100),
            hold: ms(500),
            fade: ms(0),
        };
        let mut toasts = Toasts::new(timings);
        let start = epoch();
        episode(&mut toasts, 1);
        assert!(begins(&mut toasts, start));
        assert_eq!(toasts.titling(start + ms(99), true), None);
        assert_eq!(toasts.titling(start + ms(100), true), Some(start));
        title(&mut toasts, start + ms(100));
        let showing = toasts.showing(start + ms(600)).unwrap();
        assert_eq!(showing.timings, timings);
        assert_eq!(
            showing.schedule,
            Schedule {
                drawn: ms(100),
                fade: ms(600),
                erase: ms(600),
                end: ms(700),
            }
        );
        let instant = Timings {
            border: ms(0),
            hold: ms(0),
            fade: ms(0),
        };
        let mut toasts = Toasts::new(instant);
        episode(&mut toasts, 1);
        assert!(begins(&mut toasts, start));
        assert_eq!(toasts.titling(start, true), Some(start));
        title(&mut toasts, start);
        assert!(!begins(&mut toasts, start));
        assert!(toasts.shown().is_none());
    }

    const TIP: Duration = Duration::from_millis(8000);

    /// What shows after a frame at `now`.
    fn showing_at(toasts: &mut Toasts, now: Instant) -> Option<String> {
        toasts.advance(now, |_| true);
        toasts.shown().map(|toast| toast.label.clone())
    }

    /// The default timings with a hold of none, which a tip's own outlasts.
    fn tipping() -> Toasts {
        let mut toasts = Toasts::new(Timings {
            hold: Duration::ZERO,
            ..Timings::default()
        });
        toasts.tip("a tip".to_owned(), TIP);
        toasts
    }

    /// TST-09 (Library, #2082): a tip is a silent hint that holds for its
    /// own time from when its text was written, whatever the timings' hold
    /// is, and shows once; the toast after it holds as they say.
    #[test]
    fn tst_09_a_tip_holds_for_its_own_time_in_silence() {
        let start = epoch();
        let mut toasts = tipping();
        assert!(begins(&mut toasts, start));
        assert_eq!(toasts.shown().unwrap().kind, Kind::Hint);
        assert!(!title(&mut toasts, start + DRAW));
        let showing = toasts.showing(start).unwrap();
        assert_eq!(showing.timings, Timings { hold: TIP, ..T });
        assert_eq!(showing.schedule.fade, DRAW + TIP);
        let end = DRAW + TIP + ms(300) + DRAW;
        let shown = |toasts: &mut Toasts, at| showing_at(toasts, start + at);
        assert_eq!(shown(&mut toasts, end - ms(1)).as_deref(), Some("a tip"));
        assert_eq!(shown(&mut toasts, end), None);
        toasts.notice(Kind::Notice, "Bell on".to_owned());
        assert!(begins(&mut toasts, start + end));
        title(&mut toasts, start + end + DRAW);
        assert_eq!(toasts.showing(start).unwrap().schedule.fade, DRAW);
    }

    /// TST-09 (Library, #2082): a tip shows after every toast that waits,
    /// the overflow toast included, and until it has room.
    #[test]
    fn tst_09_a_tip_shows_after_every_other_toast() {
        let start = epoch();
        let mut toasts = tipping();
        for number in 1..=4 {
            episode(&mut toasts, number);
        }
        let shown = shown_in_turn(&mut toasts, start);
        assert_eq!(shown.len(), 5, "{shown:?}");
        assert_eq!(shown[3..], [MORE, "a tip"]);

        let mut toasts = tipping();
        episode(&mut toasts, 1);
        toasts.advance(start, |toast| toast.label == "a tip");
        assert_eq!(toasts.shown(), None, "the first waits, so the tip does");
        let mut toasts = tipping();
        toasts.advance(start, |_| false);
        assert_eq!(toasts.shown(), None);
        assert!(begins(&mut toasts, start));
    }

    /// TST-09 (Library, #2082): a tip on screen takes no place in the queue,
    /// so three toasts still queue without the overflow toast. It leaves in
    /// the frame that has room for one of them, not before, and never comes
    /// back.
    #[test]
    fn tst_09_a_tip_gives_way_for_good() {
        let start = epoch();
        let mut toasts = tipping();
        assert!(begins(&mut toasts, start));
        for number in 1..=3 {
            episode(&mut toasts, number);
        }
        toasts.advance(start + ms(1), |_| false);
        assert_eq!(toasts.shown().unwrap().label, "a tip");
        let shown = shown_in_turn(&mut toasts, start + ms(2));
        assert_eq!(shown.len(), 3, "{shown:?}");
        let ours = |label: &String| label == "a tip" || label == MORE;
        assert!(!shown.iter().any(ours), "{shown:?}");
    }

    /// TST-04 and TST-09 (Library, #2082): a tip its consumer has no more
    /// room for waits as it did before, behind any other toast, and shows
    /// again in full with its own hold.
    #[test]
    fn tst_09_a_requeued_tip_waits_behind_the_others() {
        let start = epoch();
        let mut toasts = tipping();
        assert!(begins(&mut toasts, start));
        title(&mut toasts, start + DRAW);
        toasts.requeue(start + ms(1000));
        assert_eq!(toasts.shown(), None);
        episode(&mut toasts, 1);
        let shown = shown_in_turn(&mut toasts, start + ms(1000));
        assert_eq!(shown.len(), 2, "{shown:?}");
        assert_eq!(shown[1], "a tip");
        let mut toasts = tipping();
        assert!(begins(&mut toasts, start));
        toasts.requeue(start);
        assert!(begins(&mut toasts, start + ms(1)));
        assert_eq!(toasts.showing(start).unwrap().timings.hold, TIP);
    }
}
