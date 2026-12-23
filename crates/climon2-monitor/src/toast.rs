//! The toast queue (spec #73, "Presentation (Toasts)" and "Toast
//! eligibility"; #115; #859): pure, but for a log line as each toast's
//! title shows. A toast announces an attention episode
//! or a final outcome once per run, never while this monitor views the
//! session it is about: the ledger, keyed per session by episode or the one
//! final outcome, lasts the whole run. Copies and notices, which are about
//! no session, join the same queue. The queue holds three toasts, the one
//! shown among them (owner decision on #115, 2026-11-16), then one more
//! toast stands for everything after them.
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

/// The toast that follows a full queue (owner decision on #115).
pub const MORE: &str = "More events occurred. Check sessions list";
/// How many toasts the queue holds, the one shown among them.
const QUEUED: usize = 3;

/// How long a toast's border takes to draw, and to erase, how long its text
/// holds and how long it fades (`tui.animation_ms`, #859). A zero step is
/// immediate.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Timings {
    pub border: Duration,
    pub hold: Duration,
    pub fade: Duration,
}

impl Default for Timings {
    /// The accepted timings (selector document, "Toasts and bell").
    fn default() -> Self {
        Self {
            border: Duration::from_millis(400),
            hold: Duration::from_millis(2000),
            fade: Duration::from_millis(300),
        }
    }
}

/// What raised a toast, which its consumer shows by its border's colour
/// (toasts.md, "Border colour").
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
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

/// A toast waiting to show, and whether its bell already rang: one handed
/// back by its consumer's layout never rings twice.
struct Queued {
    toast: Toast,
    rang: bool,
    /// How long it holds, for a tip alone: every other toast holds as the
    /// timings say.
    tip: Option<Duration>,
}

impl Queued {
    /// It begins drawing at `now`.
    fn begun(self, now: Instant) -> Shown {
        Shown {
            content: self.toast,
            rang: self.rang,
            tip: self.tip,
            began: now,
            titled: None,
            dismissed: None,
        }
    }

    /// `toast`, newly queued: its bell has not rung.
    fn new(toast: Toast) -> Self {
        Self {
            toast,
            rang: false,
            tip: None,
        }
    }
}

/// The toast on screen.
struct Shown {
    content: Toast,
    rang: bool,
    /// How long it holds, for a tip alone.
    tip: Option<Duration>,
    began: Instant,
    /// How long after it began the frame showing its full title finished
    /// writing to the host: its hold starts then.
    titled: Option<Duration>,
    /// How long after it began it was dismissed.
    dismissed: Option<Duration>,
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
    /// The tip waiting for a moment when nothing else does.
    tip: Option<Queued>,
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
    /// No toasts yet, each to show at `timings`.
    pub fn new(timings: Timings) -> Self {
        Self {
            timings,
            ledger: BTreeSet::new(),
            waiting: VecDeque::new(),
            more: false,
            tip: None,
            shown: None,
        }
    }

    /// `id`, labelled `label`, announced `news` while this monitor `viewed`
    /// it or not. Each is toasted at most once per run. A final outcome
    /// learned while viewed is never toasted; an episode first seen while
    /// viewed stays eligible, to be announced again unviewed once a menu
    /// opens.
    pub fn announce(&mut self, id: &SessionAt, news: News, label: String, viewed: bool) {
        let kind = Kind::of(news);
        let quiet = viewed && kind == Kind::Attention;
        if quiet || !self.ledger.insert((id.clone(), news)) {
            return;
        }
        if !viewed {
            self.queue(Toast {
                kind,
                session: Some(id.clone()),
                machine: None,
                label,
                detail: None,
            });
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
    /// toasts"): merged as any notice is.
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
            ..Queued::new(toast)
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
        let shown = self.shown.iter().map(|shown| &shown.content);
        let mut queued = shown.chain(self.waiting.iter().map(|queued| &queued.toast));
        if !queued.any(|other| *other == toast) {
            self.queue(toast);
        }
    }

    /// A toast queues behind at most two others, the shown one included
    /// unless it is a tip,
    /// so however frames batch arrivals the same toasts show; past them,
    /// and until it shows, the [`MORE`] toast stands for every later one.
    fn queue(&mut self, toast: Toast) {
        let shown = self.shown.as_ref().filter(|shown| shown.tip.is_none());
        let queued = self.waiting.len() + usize::from(shown.is_some());
        if self.more || queued == QUEUED {
            self.more = true;
        } else {
            self.waiting.push_back(Queued::new(toast));
        }
    }

    /// Advances to `now`: a toast that has disappeared goes, a tip goes when
    /// the next toast has room, and the next one begins drawing if none
    /// shows and its consumer says it `fits`.
    pub fn advance(&mut self, now: Instant, fits: impl Fn(&Toast) -> bool) {
        let timings = self.timings;
        self.shown = self.shown.take().filter(|shown| !shown.ended(now, timings));
        if self.shown.as_ref().is_some_and(|shown| shown.tip.is_none()) {
            return;
        }
        if let Some(next) = self.next(&fits) {
            self.shown = Some(next.begun(now));
        } else if self.shown.is_none() {
            self.shown = self.tipped(&fits).map(|tip| tip.begun(now));
        }
    }

    /// The queue's next toast, taken from it, if it `fits`.
    fn next(&mut self, fits: impl Fn(&Toast) -> bool) -> Option<Queued> {
        if let Some(next) = self.waiting.front() {
            return fits(&next.toast).then(|| self.waiting.pop_front())?;
        }
        let more = Some(more()).filter(|more| self.more && fits(more))?;
        self.more = false;
        Some(Queued::new(more))
    }

    /// The waiting tip, taken, if nothing waits in the queue and it `fits`.
    fn tipped(&mut self, fits: impl Fn(&Toast) -> bool) -> Option<Queued> {
        let idle = self.waiting.is_empty() && !self.more;
        self.tip.take_if(|tip| idle && fits(&tip.toast))
    }

    /// Its consumer's layout no longer has room for the shown toast at
    /// `now` (TST-04): erased at once, it goes back to the front of the
    /// queue to show again in full later, never ringing twice; a tip waits as
    /// it did before it showed. One already disappearing, dismissed or
    /// fading, just goes.
    pub fn requeue(&mut self, now: Instant) {
        let Some(shown) = self.shown.take() else {
            return;
        };
        let schedule = shown.schedule(self.timings);
        if shown.dismissed.is_none() && shown.elapsed(now) < schedule.fade {
            let back = Queued {
                toast: shown.content,
                rang: shown.rang,
                tip: shown.tip,
            };
            match back.tip {
                Some(_) => self.tip = Some(back),
                None => self.waiting.push_front(back),
            }
        }
    }

    /// The shown toast, by when it began, while the frame drawn at `now`
    /// shows its full title for the first time, which only a frame it is
    /// `placed` in can: once that frame has been written to the host, the
    /// hold starts and any bell rings ([`Toasts::titled`]).
    pub fn titling(&self, now: Instant, placed: bool) -> Option<Instant> {
        let shown = self.shown.as_ref().filter(|_| placed);
        let titling = shown
            .filter(|shown| shown.titled.is_none() && shown.text(now, self.timings) == Text::Shown);
        titling.map(|shown| shown.began)
    }

    /// A frame showing the full title of the toast that began at `toast`
    /// finished writing to the host at `at`: its hold starts then, once,
    /// unless it was dismissed first. Whether its bell rings: only for an
    /// attention or final outcome toast whose bell has not rung before.
    /// The monitor's log records each time a toast's title is shown, by its
    /// kind and the session it is about, never by its text (#1173): a toast
    /// is on screen for under three seconds, its record lasts.
    pub fn titled(&mut self, toast: Instant, at: Instant) -> bool {
        let shown = self.shown.as_mut().filter(|shown| shown.began == toast);
        let Some(shown) = shown.filter(|shown| shown.titled.is_none() && shown.dismissed.is_none())
        else {
            return false;
        };
        shown.titled = Some(at.saturating_duration_since(shown.began));
        let content = &shown.content;
        let session = content.session.as_ref().map(tracing::field::display);
        tracing::info!(kind = ?content.kind, session, "toast shown");
        let rings = shown.content.kind.rings() && !shown.rang;
        shown.rang |= rings;
        rings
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

    /// Dismisses the shown toast at `now`: its text fades, or, before its
    /// title has been shown, what was drawn is erased at once.
    pub fn dismiss(&mut self, now: Instant) {
        if let Some(shown) = &mut self.shown {
            let at = now.saturating_duration_since(shown.began);
            shown.dismissed.get_or_insert(at);
        }
    }
}

impl Shown {
    fn elapsed(&self, now: Instant) -> Duration {
        now.saturating_duration_since(self.began)
    }

    /// `timings`, with a tip's own hold.
    fn timings(&self, timings: Timings) -> Timings {
        let hold = self.tip.unwrap_or(timings.hold);
        Timings { hold, ..timings }
    }

    fn schedule(&self, timings: Timings) -> Schedule {
        schedule(self.timings(timings), self.titled, self.dismissed)
    }

    fn ended(&self, now: Instant, timings: Timings) -> bool {
        self.elapsed(now) >= self.schedule(timings).end
    }

    /// How its text shows at `now`.
    fn text(&self, now: Instant, timings: Timings) -> Text {
        text(self.elapsed(now), &self.schedule(timings))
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

/// When a toast's border is drawn, its text fades, its border starts
/// erasing, and it has gone, after it began.
#[derive(Debug, Eq, PartialEq)]
pub struct Schedule {
    pub drawn: Duration,
    pub fade: Duration,
    pub erase: Duration,
    pub end: Duration,
}

/// The schedule at `timings` of a toast whose full title was shown when
/// `titled` says and that was dismissed when `dismissed` says: drawn, its
/// title shown until it has been, held from then, faded and erased in
/// turn. Dismissed before its title was shown, it erases what was drawn at
/// once, as fast as it drew it; dismissed while held, its text fades at
/// once. Dismissed later, it was already disappearing.
pub fn schedule(
    timings: Timings,
    titled: Option<Duration>,
    dismissed: Option<Duration>,
) -> Schedule {
    let drawn = timings.border;
    match (titled, dismissed) {
        (Some(titled), dismissed) => {
            let fade = dismissed
                .unwrap_or(Duration::MAX)
                .min(titled + timings.hold);
            Schedule {
                drawn,
                fade,
                erase: fade + timings.fade,
                end: fade + timings.fade + timings.border,
            }
        }
        (None, Some(at)) => Schedule {
            drawn,
            fade: at,
            erase: at,
            end: at + at.min(drawn),
        },
        (None, None) => Schedule {
            drawn,
            fade: Duration::MAX,
            erase: Duration::MAX,
            end: Duration::MAX,
        },
    }
}

/// How a toast's text shows.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Text {
    Hidden,
    Shown,
    Faded,
}

/// How a toast's text shows `elapsed` after it began, by `schedule`: from
/// when its border is drawn until it fades, then faded until its border
/// starts erasing.
pub fn text(elapsed: Duration, schedule: &Schedule) -> Text {
    if !(schedule.drawn..schedule.erase).contains(&elapsed) {
        Text::Hidden
    } else if elapsed < schedule.fade {
        Text::Shown
    } else {
        Text::Faded
    }
}

#[cfg(test)]
mod tests {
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

    fn ms(millis: u64) -> Duration {
        Duration::from_millis(millis)
    }

    const DRAW: Duration = Duration::from_millis(400);
    const HOLD: Duration = Duration::from_millis(2000);
    const T: Timings = Timings {
        border: DRAW,
        hold: HOLD,
        fade: Duration::from_millis(300),
    };

    /// The default schedule of a toast titled and dismissed as given.
    fn at_default(titled: Option<Duration>, dismissed: Option<Duration>) -> Schedule {
        schedule(Timings::default(), titled, dismissed)
    }

    /// The schedule of a toast titled as it was drawn whose text fades at
    /// `fade`.
    fn fading(fade: Duration) -> Schedule {
        Schedule {
            drawn: DRAW,
            fade,
            erase: fade + ms(300),
            end: fade + ms(700),
        }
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

    /// NOT-02 (pure supplement): the accepted timings, at each boundary and
    /// one before it, for a title written as soon as it is drawn: no text
    /// while the border draws for 400 ms, the text then holds for 2,000 ms,
    /// fades for 300 ms, and is hidden while the border erases for 400 ms.
    #[test]
    fn a_toast_shows_holds_and_fades_its_text_on_time() {
        let at = |millis| text(ms(millis), &at_default(Some(DRAW), None));
        assert_eq!(at(0), Text::Hidden);
        assert_eq!(at(399), Text::Hidden);
        assert_eq!(at(400), Text::Shown);
        assert_eq!(at(2399), Text::Shown);
        assert_eq!(at(2400), Text::Faded);
        assert_eq!(at(2699), Text::Faded);
        assert_eq!(at(2700), Text::Hidden);
        assert_eq!(
            at_default(Some(DRAW), None),
            Schedule {
                drawn: ms(400),
                fade: ms(2400),
                erase: ms(2700),
                end: ms(3100),
            }
        );
    }

    /// NOT-02 (pure supplement): an early dismissal while the border draws
    /// erases only what was drawn, from then, as fast as it drew; one while
    /// the text holds fades it at once, then erases; one while it fades or
    /// erases changes nothing.
    #[test]
    fn an_early_dismissal_ends_a_toast_early() {
        let drawing = at_default(None, Some(ms(200)));
        assert_eq!(
            drawing,
            Schedule {
                drawn: ms(400),
                fade: ms(200),
                erase: ms(200),
                end: ms(400),
            }
        );
        let titled = |dismissed| at_default(Some(DRAW), Some(ms(dismissed)));
        assert_eq!(at_default(None, Some(ms(399))).end, ms(798));
        assert_eq!(titled(400), fading(ms(400)));
        assert_eq!(titled(1000).end, ms(1700));
        let held = |millis| text(ms(millis), &titled(1000));
        assert_eq!(held(999), Text::Shown);
        assert_eq!(held(1000), Text::Faded);
        assert_eq!(held(1300), Text::Hidden);
        assert_eq!(titled(2399).end, ms(3099));
        for late in [2400, 2900, 5000] {
            assert_eq!(titled(late), at_default(Some(DRAW), None));
        }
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
