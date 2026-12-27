//! The toasts of the web views (#1399; resolutions #1137, "Toasts and the
//! bell", and #1141). The monitor library has the one queue, its ledger and
//! the time each toast has (`climon2_monitor`, `toast.rs`). This module
//! holds no queue and adds no rule about what is a toast: it hands each web
//! view the toast that the library has for it, and tells the library what
//! the web view did with it.
//!
//! - The text of a toast shows at once, for [`TIMINGS`]' hold from the
//!   first web view that said it shows it in full, on the web monitor's
//!   clock. Then every web view is told that there is none.
//! - A toast has a number, which no other has, so what a web view says of
//!   one that is over by then is dropped.
//! - Where there is room is the web view's to say. One that cannot be seen,
//!   or that said it has no clear spot, has no room until it reports
//!   itself again, and keeps the toast from no other. Without any that has
//!   room a toast waits, however long that is. An announcement is sent also
//!   to one that had no spot for another toast ([`Blocked`]).
//! - A toast waits [`ANSWER_MOST`] in all for a web view that is to show
//!   it and says nothing of it. Then that web view has passed it up, as
//!   if it had dismissed it, and has no room until it says what it did
//!   with the toast it was told of last. So no web view keeps a toast, or
//!   the ones after it, from the others by what it leaves unsaid: each
//!   time it has its time again a toast is over for it.
//! - A web view that shows a toast has it in the way of its session: the
//!   session is not viewed meanwhile.
//! - A web view that is away is no view of the queue's (`grace`): it is
//!   shown nothing that was raised before it was back.
//! - The bell of a toast is the library's to ring, in each web view once.
//!   One whose Snapshot mode is on holds its toasts back, and each that
//!   waits for it rings there at once. The page alone knows whether it has
//!   the user's focus and whether they turned the bell on, so every bell is
//!   sent and most make no sound (`bell`).
//! - An announcement is the web monitor's own toast, of a change to who
//!   can get in ([`crate::access`]). It is for every web view that there
//!   is when it is raised. The library shows it ahead of every other
//!   toast and of a full queue, and keeps it until each of those web
//!   views has shown it, whoever dismisses it meanwhile. Its words are
//!   the web monitor's; a name in them is in quotes that it cannot end.
//!
//! The machine a toast names is the relay that the library names with it,
//! as in one of a link and in one of a copy that a relay's session made,
//! or else that of its session's row, as this web monitor remembers the
//! relay. It is never taken from a toast's text ([`beside`]). A link toast
//! is about a relay and no session, and says the state of the link by its
//! word ([`linked`]).
use super::{
    View,
    library::{
        Action, HolderId, Look, Machine, SessionState, Toasting as Does,
        toast::{Kind, Timings, Toast, unconfirmed},
    },
    links::NAME_MOST,
    reference,
    stepped::Stepped,
    viewers::{Heard, Sessions, Viewer, Viewers},
};
use crate::{
    board::{fitted, undirected, within},
    showing::{Ask, Exchange, How, NO_TOAST, Toasted, Viewing},
};
use climon2_core::wire::Name;
use serde_json::json;
use std::time::{Duration, Instant};

/// How long a toast shows, without the terminal interface's drawing and
/// fading.
pub(super) const TIMINGS: Timings = Timings {
    border: Duration::ZERO,
    hold: Duration::from_secs(3),
    fade: Duration::ZERO,
};

/// How long a toast waits, in all, for a web view that is to show it and
/// says nothing of it, on the web monitor's clock. It is the time a toast
/// shows: a web view that says nothing keeps no other waiting any longer
/// than one that shows the toast does.
pub(super) const ANSWER_MOST: Duration = Duration::from_secs(3);

/// What a web view said it has no clear spot for, and reported nothing of
/// itself since. An announcement goes where another toast does not: a web
/// view whose Snapshot mode is on holds back every toast but that (#1986).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum Blocked {
    #[default]
    Nothing,
    /// For a toast that is no announcement.
    Toasts,
    /// The same, as its Snapshot mode holds back every such toast.
    Held,
    /// For an announcement, and so for no toast.
    Everything,
}

impl Blocked {
    /// What a web view has no spot for once it did `how` with a toast that
    /// is an `announcement` or is not.
    fn by(how: How, announcement: bool) -> Self {
        match (how, announcement) {
            (How::Blocked | How::Held, true) => Self::Everything,
            (How::Blocked, false) => Self::Toasts,
            (How::Held, false) => Self::Held,
            (How::Shown | How::Dismissed, _) => Self::Nothing,
        }
    }

    /// Whether there may be a spot for a toast that is an `announcement`,
    /// or for one that is not.
    fn leaves_room(self, announcement: bool) -> bool {
        match self {
            Self::Nothing => true,
            Self::Toasts | Self::Held => announcement,
            Self::Everything => false,
        }
    }
}

/// The toast as one web view has it.
#[derive(Debug, Default)]
pub(super) struct Toasting {
    /// The number of the one it was told of last, none once it was told
    /// that there is none.
    told: Option<u64>,
    /// It shows that one in full.
    pub(super) shown: bool,
    blocked: Blocked,
    /// Since when, on the web monitor's clock, it is to show a toast and
    /// has not said that it does.
    owes: Option<Duration>,
    /// For how long it was so before that, since a toast was last over
    /// for it.
    waited: Duration,
    /// It passed a toast up by saying nothing: it has no room until it
    /// says what it did with the toast it was told of last.
    silent: bool,
}

impl Toasting {
    /// Its web view reported itself, so it may have a clear spot again. A
    /// report is no answer to a toast, and gives it no time back.
    pub(super) fn reported(&mut self) {
        self.blocked = Blocked::Nothing;
    }

    /// Its web view did `how` at `now` with the toast it is to show, which
    /// is an `announcement` or is not. Only a toast that is over for it gives it its time again: one that it
    /// dismissed here, and one that it shows once that is told another.
    fn does(&mut self, how: How, announcement: bool, now: Duration) {
        self.shown = how == How::Shown;
        self.blocked = Blocked::by(how, announcement);
        self.owing(false, now);
        if how == How::Dismissed {
            self.waited = Duration::ZERO;
        }
    }

    /// Its web view said what it did with the toast `toast`. When that is
    /// the one it was told of last, one that was silent is so no more.
    fn answers(&mut self, toast: u64) {
        self.silent &= self.told != Some(toast);
    }

    /// Its web view is to show the toast with the number `toast`, or
    /// none. Whether it is still to be told so. A toast that it showed is
    /// over for it by then.
    fn tells(&mut self, toast: Option<u64>) -> bool {
        let new = self.told != toast;
        if new {
            if self.shown {
                self.waited = Duration::ZERO;
            }
            (self.told, self.shown) = (toast, false);
        }
        new
    }

    /// Whether its web view is, at `now`, `offered` a toast that it did not
    /// say it has no spot for. While it has not said either that it shows
    /// it, that time counts.
    fn owing(&mut self, offered: bool, now: Duration) {
        if offered && !(self.shown || self.silent) {
            self.owes.get_or_insert(now);
        } else {
            self.waited = self.unanswered(now);
            self.owes = None;
        }
    }

    /// For how long, at `now`, it was to show a toast and said nothing.
    fn unanswered(&self, now: Duration) -> Duration {
        let owed = self.owes.map(|since| now.saturating_sub(since));
        self.waited + owed.unwrap_or_default()
    }

    /// Whether the toast it is to show has, at `now`, waited for it as
    /// long as one may: it passes that one up, has its time again for
    /// the next, and is silent from now on.
    fn passes_up(&mut self, now: Duration) -> bool {
        let passes = self.owes.is_some() && self.unanswered(now) >= ANSWER_MOST;
        if passes {
            (self.owes, self.waited, self.silent) = (None, Duration::ZERO, true);
        }
        passes
    }
}

/// Whether `toast` is an announcement.
pub(super) fn is_announcement(toast: &Toast) -> bool {
    toast.kind == Kind::Announcement
}

impl<H> Viewer<H> {
    /// Whether its page can be seen, whatever covers its session.
    pub(super) fn visible(&self) -> bool {
        self.report.visible && !self.away
    }

    /// Whether it may show the next toast, an `announcement` or another.
    pub(super) fn has_room(&self, announcement: bool) -> bool {
        self.visible() && self.toast.blocked.leaves_room(announcement) && !self.toast.silent
    }
}

impl<H: Copy + Eq> Viewers<H> {
    /// Does `ask` of the web view `view`, the library's `holder`: what it
    /// did with a toast, or a notice for it alone.
    pub(super) fn toasts<S: Sessions<Holder = H>>(
        &mut self,
        view: Viewing,
        holder: H,
        ask: Ask,
        sessions: &mut S,
    ) {
        if let Ask::Toast(toasted) = ask {
            self.toasted(view, holder, toasted, sessions);
        } else if let Ask::Notice(text) = ask {
            sessions.notice(holder, text, self);
        }
    }

    /// The web view `view`, the library's `holder`, did `toasted`. Nothing
    /// comes of it for a toast that is not the one it is to show now, but
    /// that a web view which was silent has answered.
    fn toasted<S: Sessions<Holder = H>>(
        &mut self,
        view: Viewing,
        holder: H,
        toasted: Toasted,
        sessions: &mut S,
    ) {
        let Toasted { toast, how } = toasted;
        let Some(viewer) = self.views.get_mut(&view) else {
            return;
        };
        viewer.toast.answers(toast);
        if sessions.toast(holder) == Some(toast) {
            let said = sessions.toast_said(holder);
            let announcement = said.as_ref().is_some_and(is_announcement);
            viewer.toast.does(how, announcement, sessions.now());
            self.answers(view, how, said);
            sessions.toasted(holder, how, self);
        }
    }

    /// When the library said that input for a session may not have arrived,
    /// the web view that shows that session says so in a toast (#2114).
    pub(super) fn doubted<S: Sessions<Holder = H>>(&self, heard: &Heard, sessions: &mut S) {
        let Heard::Unconfirmed(session) = heard else {
            return;
        };
        let typed = self.views.values().filter(|view| view.pictures(session));
        typed.for_each(|view| sessions.doubts(view.holder, session, self));
    }

    /// Has each announcement that the loop left on `exchange` said, in the
    /// order they were left, by every web view that was connected when it
    /// was left and still is. With none it is dropped.
    pub(super) fn announces<S: Sessions<Holder = H>>(
        &mut self,
        sessions: &mut S,
        exchange: &Exchange,
    ) {
        for announced in exchange.announcements() {
            let views = self.views.iter();
            let there = views.filter(|(view, _)| announced.is_for(**view));
            let holders: Vec<H> = there.map(|(_, viewer)| viewer.holder).collect();
            if !holders.is_empty() {
                sessions.announce(&holders, announced.text, self);
            }
        }
    }

    /// A toast that waited [`ANSWER_MOST`] in all for a web view that
    /// said nothing of it is over for that one, as if it had dismissed
    /// it, and keeps no other waiting. The web view has no room from now
    /// on, and is told nothing more of toasts, until it says what it did
    /// with the one it was told of last.
    pub(super) fn gives_up<S: Sessions<Holder = H>>(&mut self, sessions: &mut S) {
        let now = sessions.now();
        let passes = |viewer: &mut Viewer<H>| viewer.toast.passes_up(now).then_some(viewer.holder);
        let passed: Vec<H> = self.views.values_mut().filter_map(passes).collect();
        for holder in passed {
            sessions.toasted(holder, How::Dismissed, self);
        }
    }

    /// Leaves for each web view the toast that it is to show now, when it
    /// is another than it was told last: none for one that cannot be seen.
    /// One that is silent is left with the toast it has yet to answer. The
    /// bell that is to ring there is left after its toast.
    pub(super) fn tells_toasts<S: Sessions<Holder = H>>(
        &mut self,
        sessions: &mut S,
        exchange: &Exchange,
    ) {
        let now = sessions.now();
        for (view, viewer) in &mut self.views {
            let toast = sessions.toast(viewer.holder).filter(|_| viewer.visible());
            if !viewer.toast.silent && viewer.toast.tells(toast) {
                let message = toast.map(|_| sessions.toast_message(viewer.holder));
                exchange.toast(*view, message.unwrap_or_else(|| NO_TOAST.to_owned()));
            }
            let said = sessions.toast_said(viewer.holder);
            let announcement = said.as_ref().is_some_and(is_announcement);
            let offered = toast.is_some() && viewer.toast.blocked.leaves_room(announcement);
            viewer.toast.owing(offered, now);
            viewer.rings(sessions, |toast| exchange.bell(*view, toast));
        }
    }
}

impl<H: Copy> Viewer<H> {
    /// Has `bell` ring for the toast its web view was told of, if a bell is
    /// to ring there now. One that holds its toasts back has it ring for
    /// each that waits.
    fn rings<S: Sessions<Holder = H>>(&self, sessions: &mut S, bell: impl FnOnce(Option<u64>)) {
        if self.toast.blocked == Blocked::Held {
            sessions.holds(self.holder);
        }
        if sessions.bell(self.holder) {
            bell(self.toast.told);
        }
    }
}

/// The number of the toast that shows. The library tells one from another
/// by when it began and by what it says.
#[derive(Debug, Default)]
pub(super) struct Numbered {
    number: u64,
    of: Option<(Instant, Toast)>,
}

impl Numbered {
    /// The number of `toast`, which began at `began`: the next one unless
    /// that is the toast that was asked for last.
    fn of(&mut self, began: Instant, toast: &Toast) -> u64 {
        let known = self.of.as_ref();
        if known.is_none_or(|(at, known)| (*at, known) != (began, toast)) {
            self.number += 1;
            self.of = Some((began, toast.clone()));
        }
        self.number
    }
}

impl Stepped {
    /// The number of the toast that `holder`'s web view is to show.
    pub(super) fn shows(&mut self, holder: HolderId) -> Option<u64> {
        let (began, toast) = self.monitor.toast_for(holder)?;
        Some(self.toast.of(began, toast))
    }

    /// The `toast` message of the toast that `holder`'s web view is to show.
    pub(super) fn says_toast(&self, holder: HolderId) -> String {
        let Some((_, toast)) = self.monitor.toast_for(holder) else {
            return NO_TOAST.to_owned();
        };
        let rows = self.monitor.rows();
        message(self.toast.number, toast, &rows, self.remaining())
    }

    /// How long the toast that shows still has: all of it while no web view
    /// said that it shows it.
    fn remaining(&self) -> Duration {
        let showing = self.monitor.toasts().showing(self.now);
        let left = showing.map(|toast| toast.schedule.end.saturating_sub(toast.elapsed));
        left.unwrap_or_default().min(TIMINGS.hold)
    }

    /// `holder`'s web view did `how` with the toast that shows. The first
    /// that shows it in full starts its time, and its bell rings
    /// ([`Sessions::bell`]).
    pub(super) fn does(&mut self, holder: HolderId, how: How, views: &Viewers<HolderId>) {
        let events = match how {
            How::Shown => {
                let began = self.monitor.toast_for(holder).map(|(began, _)| began);
                let now = self.now;
                let titled = began.map(|began| self.monitor.titled_for(holder, began, now));
                titled.unwrap_or_default()
            }
            How::Blocked | How::Held => self.acts(holder, toasting(Does::Requeue), views),
            How::Dismissed => self.acts(holder, toasting(Does::Dismiss), views),
        };
        self.hears(events);
    }

    /// `holder`'s web view, and no other, is to say `text` in a toast.
    pub(super) fn notes(&mut self, holder: HolderId, text: String, views: &Viewers<HolderId>) {
        let events = self.acts(holder, toasting(Does::Notice(Kind::Notice, text)), views);
        self.hears(events);
    }

    /// `holder`'s web view, and no other, is to say that input for `session`
    /// may not have arrived. A session that is listed no longer has nothing
    /// said of it.
    pub(super) fn doubted(&mut self, holder: HolderId, session: &str, views: &Viewers<HolderId>) {
        if let Some(id) = self.listed(session) {
            let events = self.acts(holder, toasting(Does::Unconfirmed(id)), views);
            self.hears(events);
        }
    }

    /// The web views of `holders` are each to say `text` in an
    /// announcement: the library has it interrupt any other toast, and
    /// keeps it until each of them that is still there has shown it.
    pub(super) fn announces(
        &mut self,
        holders: &[HolderId],
        text: String,
        views: &Viewers<HolderId>,
    ) {
        let Some(first) = holders.first() else {
            return;
        };
        let announce = toasting(Does::Announce(holders.to_vec(), text));
        let events = self.acts(*first, announce, views);
        self.hears(events);
    }
}

fn toasting(does: Does) -> Action {
    Action::Look(Look::Toast(does))
}

/// The protocol's word for each kind of toast but a link toast's, which
/// is `link`. A kind that is not here is a `notice`.
const WORDS: [(Kind, &str); 8] = [
    (Kind::Announcement, "announcement"),
    (Kind::Attention, "attention"),
    (Kind::Failed, "failed"),
    (Kind::Succeeded, "succeeded"),
    (Kind::Copy, "copy"),
    (Kind::Overflow, "overflow"),
    (Kind::Hint, "hint"),
    (Kind::Unconfirmed, "unconfirmed"),
];

fn word(kind: Kind) -> &'static str {
    if linked(kind).is_some() {
        return "link";
    }
    let known = WORDS.iter().find(|(known, _)| *known == kind);
    known.map_or("notice", |(_, word)| word)
}

/// The state of the link that a toast of `kind` is about, if it is a link
/// toast.
fn linked(kind: Kind) -> Option<SessionState> {
    match kind {
        Kind::Link(state) => Some(state),
        _ => None,
    }
}

/// Whether a toast of `kind` says something of its session, so that its
/// text names the session and its machine is said beside it.
fn news(kind: Kind) -> bool {
    let told = [Kind::Attention, Kind::Failed, Kind::Succeeded];
    told.contains(&kind) || kind == Kind::Unconfirmed
}

/// What `toast` says, whose session is called `name` if it is news of one
/// that has a name: the name before the session's title, or that input for
/// the session may not have arrived. Inside that sentence no page can keep
/// the name's direction to itself, so it is written undirected.
fn words(toast: &Toast, name: Option<&str>) -> String {
    if toast.kind == Kind::Unconfirmed {
        return unconfirmed(&undirected(name.unwrap_or(&toast.label)));
    }
    name.map_or_else(
        || toast.label.clone(),
        |name| format!("{name} \u{2022} {}", toast.label),
    )
}

/// The machine to say beside a toast about the session of `row`: the name
/// that this web monitor remembers its relay by. None for this machine's.
fn machine(row: &View) -> Option<&str> {
    match row.id.machine {
        Machine::Relay(_) => row.machine.as_deref(),
        Machine::Local => None,
    }
}

/// The machine to say beside `toast`, whose session's row is `row` if it
/// is news of a listed session: the relay that the toast names itself, as
/// one of a link and one of a copy do, or else that row's. It is cut as in
/// `relays`.
fn beside(toast: &Toast, row: Option<&View>) -> Option<String> {
    let named = toast.machine.as_deref();
    let name = named.or_else(|| row.and_then(machine))?;
    Some(within(name, NAME_MOST))
}

/// The `toast` message of `toast` with the number `number`, which has
/// `remaining` left. News of a session names it as its row of `rows` does,
/// `name • title`, while it is listed.
fn message(number: u64, toast: &Toast, rows: &[View], remaining: Duration) -> String {
    let session = toast.session.as_ref().filter(|_| news(toast.kind));
    let row = rows.iter().find(|row| session == Some(&row.id));
    let name = row.and_then(|row| row.annotations.name.as_ref());
    let text = words(toast, name.map(Name::as_str));
    let message = json!({
        "type": "toast",
        "toast": {
            "id": number,
            "kind": word(toast.kind),
            "state": linked(toast.kind).map(super::word),
            "session": toast.session.as_ref().map(reference),
            "machine": beside(toast, row),
            "text": fitted(&text),
            "detail": toast.detail.as_deref().map(fitted),
            "remaining_ms": remaining.as_millis() as u64,
        },
    });
    message.to_string()
}

#[cfg(test)]
mod tests {
    // WTOAST-01, WTOAST-02 and WPREF-03 of the web monitor acceptance
    // documents, in the crate: what each web view is told of the toasts and
    // what the library hears of them, against a monitor library that the
    // test plays and against a monitor of a home of the test's own, on a
    // clock the tests move. That sessions raise them is proved at the Web
    // layer. Each expectation is written from resolutions #1137 and #1141
    // and from the web view protocol's `toast`.
    use super::super::{
        stepped::tests::Stood,
        viewers::tests::{BUDGET, Played, SESSION, Shown},
    };
    use super::*;
    use crate::showing::{Line, Presence, Report, Request, coming_tests::page, tests::VIEWED};
    use climon2_monitor::{PublicKey, SessionAt, annotations::Annotations};
    use serde_json::Value;
    use std::time::UNIX_EPOCH;

    /// A web view that cannot be seen.
    const HIDDEN: Report = Report {
        presence: Presence::Covered,
        visible: false,
        ..VIEWED
    };

    fn did(toast: u64, how: How) -> Ask {
        Ask::Toast(Toasted { toast, how })
    }

    fn says(text: &str) -> Ask {
        Ask::Notice(text.to_owned())
    }

    /// WTOAST-02: a web view is told its toast once, and that there is none
    /// any more. While it cannot be seen it is to show none, and the
    /// library hears that it has no room.
    #[test]
    fn wtoast_02_a_web_view_is_told_the_toast_it_is_to_show_while_it_is_seen() {
        let mut shown = Shown::new();
        assert_eq!(shown.line.toast(), "", "there was none yet");
        shown.played.toasts.insert(1, 7);
        shown.turn();
        assert_eq!(shown.line.toast(), "toast 7");
        assert_eq!(shown.asks([Ask::Report(HIDDEN)]), ["Blocked 1"]);
        assert_eq!(shown.line.toast(), NO_TOAST);
        assert_eq!(shown.asks([Ask::Report(VIEWED)]), [""; 0]);
        assert_eq!(shown.line.toast(), "toast 7");
        shown.played.toasts.insert(1, 8);
        shown.turn();
        assert_eq!(shown.line.toast(), "toast 8");
        shown.played.toasts.clear();
        shown.turn();
        assert_eq!(shown.line.toast(), NO_TOAST);
        assert_eq!(shown.asks([says("text")]), ["notice 1 text"]);
    }

    /// WTOAST-01, WTOAST-02: the library hears what a web view did with the
    /// toast it is to show now, and nothing about any other. A toast that it
    /// shows is in the way of its session; one it dismissed, one it has no
    /// clear spot for and the next one are not. After a `toast_blocked` it
    /// has no room until it reports itself again, or shows the toast.
    #[test]
    fn wtoast_02_the_library_hears_only_of_the_toast_that_shows() {
        let mut shown = Shown::new();
        let stands = |shown: &Shown| {
            let viewer = shown.views.views.values().next().unwrap();
            (viewer.has_room(false), viewer.toast.shown)
        };
        assert_eq!(shown.asks([did(7, How::Shown)]), [""; 0]);
        shown.played.toasts.insert(1, 7);
        shown.turn();
        assert_eq!(stands(&shown), (true, false));
        for how in [How::Shown, How::Blocked, How::Dismissed] {
            assert_eq!(shown.asks([did(6, how)]), [""; 0]);
            assert_eq!(stands(&shown), (true, false), "{how:?}");
        }
        assert_eq!(shown.asks([did(7, How::Shown)]), ["Shown 1"]);
        assert_eq!(stands(&shown), (true, true));
        assert_eq!(shown.asks([did(7, How::Blocked)]), ["Blocked 1"]);
        assert_eq!(stands(&shown), (false, false));
        shown.turn();
        assert_eq!(stands(&shown), (false, false));
        shown.asks([Ask::Report(VIEWED)]);
        assert_eq!(stands(&shown), (true, false));
        shown.asks([did(7, How::Blocked), did(7, How::Shown)]);
        assert_eq!(stands(&shown), (true, true));
        assert_eq!(shown.asks([did(7, How::Dismissed)]), ["Dismissed 1"]);
        assert_eq!(stands(&shown), (true, false));
        shown.asks([did(7, How::Shown)]);
        shown.played.toasts.insert(1, 8);
        shown.turn();
        assert_eq!(stands(&shown), (true, false), "the next is not shown yet");
    }

    /// WTOAST-04: a web view is told of the bell that is to ring there with
    /// the number of the toast that it is told of, once, and no other web
    /// view is.
    #[test]
    fn wtoast_04_a_web_view_is_told_of_its_bell_with_its_toast() {
        let mut shown = Shown::new();
        let other = shown.exchange.line(VIEWED);
        shown.turn();
        shown.played.toasts.insert(1, 7);
        shown.played.bells.push(1);
        shown.turn();
        assert_eq!(shown.line.toast(), "toast 7");
        let bell = |line: &Line| line.bell().map(|bell| serde_json::from_str(&bell).unwrap());
        assert_eq!(
            bell(&shown.line),
            Some(json!({ "type": "bell", "toast": 7 }))
        );
        assert_eq!(bell(&other), None);
        shown.turn();
        assert_eq!(bell(&shown.line), None);
    }

    /// TST-07, WTERM-10: while a web view holds its toasts back the library
    /// hears in every turn that the bell of each that waits is to ring
    /// there. That lasts until it reports itself, or shows a toast. A web
    /// view that has no spot for another reason holds none, and neither does
    /// one with no spot for an announcement.
    #[test]
    fn tst_07_a_web_view_that_holds_its_toasts_back_has_each_bell_ring() {
        let mut shown = Shown::new();
        shown.played.toasts.insert(1, 7);
        shown.turn();
        assert_eq!(shown.asks([did(7, How::Blocked)]), ["Blocked 1"]);
        assert_eq!(shown.asks([did(7, How::Held)]), ["Held 1", "holds 1"]);
        let room = |shown: &Shown| {
            let viewer = shown.views.views.values().next().unwrap();
            [false, true].map(|announcement| viewer.has_room(announcement))
        };
        assert_eq!(room(&shown), [false, true]);
        // The library took the toast back, and another waits by now.
        shown.played.toasts.clear();
        shown.played.bells.push(1);
        shown.turn();
        assert_eq!(shown.played.asked(), ["holds 1"]);
        let bell: Value = serde_json::from_str(&shown.line.bell().unwrap()).unwrap();
        assert_eq!(bell, json!({ "type": "bell", "toast": null }));
        assert_eq!(shown.asks([Ask::Report(VIEWED)]), [""; 0]);

        shown.played.toasts.insert(1, 8);
        shown.turn();
        shown.asks([did(8, How::Held)]);
        assert_eq!(shown.asks([did(8, How::Shown)]), ["Shown 1"]);
        shown.played.said = Some(Toast {
            kind: Kind::Announcement,
            session: None,
            machine: None,
            label: "Paired".to_owned(),
            detail: None,
        });
        assert_eq!(shown.asks([did(8, How::Held)]), ["Held 1"]);
        assert_eq!(room(&shown), [false, false]);
    }

    /// TST-07, WTERM-10, with the monitor library itself: a toast that a
    /// web view holds back rings there once, as it comes to wait, and not
    /// again as it shows. One that shows at once rings as it does.
    #[test]
    fn tst_07_the_library_rings_once_for_a_toast_that_a_web_view_holds_back() {
        let mut stood = Stood::new();
        let line = stood.exchange.line(VIEWED);
        stood.turn();
        let holder = stood.stepped.monitor.holders()[1];
        let mut rings = |how: Option<How>, raised: Option<&str>| {
            if let Some(text) = raised {
                let toast = toasting(Does::Notice(Kind::Attention, text.to_owned()));
                stood.stepped.acts(holder, toast, &stood.views);
                stood.turn();
            }
            let toast: Value = serde_json::from_str(&line.toast()).unwrap();
            if let Some(how) = how {
                let toast = toast["toast"]["id"].as_u64().unwrap();
                line.ask(Ask::Toast(Toasted { toast, how }));
            }
            stood.turn();
            line.bell().is_some()
        };
        assert!(!rings(None, Some("one")), "nobody has shown it yet");
        assert!(rings(Some(How::Shown), None));
        assert!(!rings(Some(How::Dismissed), None));
        assert!(rings(Some(How::Held), Some("two")));
        assert!(!rings(None, None), "once");
        assert!(rings(None, Some("three")), "another waits behind it");
        line.ask(Ask::Report(VIEWED));
        assert!(!rings(None, None));
        assert!(!rings(Some(How::Shown), None), "it rang before");
    }

    /// WTOAST-02: a web view that is away has no room, and its page is
    /// there again for toasts once it is back.
    #[test]
    fn wtoast_02_a_page_that_is_back_is_there_again_for_toasts() {
        let mut shown = Shown::selected();
        shown.asks([Ask::Page(page("a"))]);
        shown.line.lingers();
        shown.turn();
        let viewer = shown.views.views.values().next().unwrap();
        assert!(!viewer.has_room(false));
        shown.played.asked();
        let back = shown.exchange.line(VIEWED);
        back.ask(Ask::Page(page("a")));
        back.returns(SESSION);
        shown.turn();
        let asked = shown.played.asked();
        let at = |what: &str| asked.iter().position(|asked| asked == what);
        assert!(at("rejoin 1").is_some(), "{asked:?}");
        assert!(at("rejoin 1") < at("part 2"), "{asked:?}");
    }

    /// The toast that `line` is told, as JSON.
    fn toast(line: &Line) -> Value {
        let message: Value = serde_json::from_str(&line.toast()).unwrap();
        assert_eq!(message["type"], "toast");
        message["toast"].clone()
    }

    impl Stood {
        /// The web monitor's clock reads `millis`, and a turn passes.
        fn at(&mut self, millis: u64) {
            self.stepped.reads(Duration::from_millis(millis));
            self.turn();
        }

        /// `line` does `how` with the toast that it is told.
        fn does(&mut self, line: &Line, how: How) {
            let id = toast(line)["id"].as_u64().unwrap();
            line.ask(did(id, how));
            self.turn();
        }
    }

    /// WTOAST-02, WPREF-03: with the monitor library itself, a notice is for
    /// the web view that it is about alone, and has its three seconds from
    /// when that one shows it, to the millisecond. The next one follows it,
    /// with a number of its own, also when it says the same at the same
    /// time.
    #[test]
    fn wtoast_02_a_toast_has_three_seconds_from_its_first_full_display() {
        let mut stood = Stood::new();
        let (line, other) = (stood.exchange.line(VIEWED), stood.exchange.line(VIEWED));
        line.ask(says("first"));
        line.ask(says("second"));
        stood.at(1_000);
        let first = json!({
            "id": 1, "kind": "notice", "state": null, "session": null, "machine": null,
            "text": "first", "detail": null, "remaining_ms": 3_000,
        });
        assert_eq!(toast(&line), first);
        let said = [1, 2].map(|at| {
            let holder = stood.stepped.monitor.holders()[at];
            stood.stepped.toast_said(holder).map(|toast| toast.label)
        });
        assert_eq!(said, [Some("first".to_owned()), None]);
        stood.at(3_999);
        assert_eq!(toast(&line), first, "nobody has shown it yet");
        assert_eq!(other.toast(), "", "it is not for another web view");
        stood.does(&line, How::Shown);
        stood.at(6_998);
        assert_eq!(toast(&line), first);
        stood.at(6_999);
        assert_eq!(toast(&line)["id"], 2);
        assert_eq!(toast(&line)["text"], "second");
        stood.does(&line, How::Dismissed);
        assert_eq!(line.toast(), NO_TOAST);
    }

    /// WSIGN-09, D20: an announcement is for every web view that there is
    /// when the loop leaves it, one that cannot be seen among them: the
    /// library keeps it until that one has room. One that is away and holds
    /// no session is there no more. It is asked for once. With no web view
    /// it is dropped, and one that connects later hears nothing of it.
    #[test]
    fn wsign_09_an_announcement_is_for_every_web_view_there_is_and_is_not_kept() {
        let mut shown = Shown::new();
        let hidden = shown.exchange.line(HIDDEN);
        let away = shown.exchange.line(VIEWED);
        shown.turn();
        away.lingers();
        shown.turn();
        shown.played.asked();
        assert!(shown.exchange.announces("Paired".to_owned()));
        assert!(shown.exchange.announces("Revoked".to_owned()));
        shown.turn();
        assert_eq!(
            shown.played.asked(),
            ["announce [1, 2] Paired", "announce [1, 2] Revoked"]
        );
        shown.turn();
        assert_eq!(shown.played.asked(), [""; 0], "once");
        drop(hidden);

        let (mut played, exchange) = (Played::default(), Exchange::default());
        let mut views = Viewers::new(BUDGET);
        assert!(exchange.announces("Paired".to_owned()));
        views.turn(&mut played, &exchange);
        assert_eq!(played.asked(), [""; 0], "there is nobody to tell");
        let _later = exchange.line(VIEWED);
        views.turn(&mut played, &exchange);
        let asked = played.asked();
        assert_eq!(asked[0], "join 1");
        assert!(!asked.iter().any(|asked| asked.starts_with("announce")));

        // It is no other when the library's thread sees both in one turn:
        // who connected after the change hears nothing of it.
        assert!(exchange.announces("Revoked".to_owned()));
        let _last = exchange.line(VIEWED);
        views.turn(&mut played, &exchange);
        let asked = played.asked();
        assert!(asked.contains(&"join 2".to_owned()), "{asked:?}");
        let announced = asked.iter().filter(|asked| asked.starts_with("announce"));
        assert_eq!(announced.collect::<Vec<_>>(), ["announce [1] Revoked"]);
    }

    /// WTOAST-03, WSIGN-09 (BH, D18), with the monitor library itself: an
    /// announcement shows at once in every web view, ahead of a queue
    /// that is full, and takes the place of the toast that shows. A web
    /// view that dismisses it takes it from no other that has yet to show
    /// it. Its three seconds begin when the first shows it, and the toast
    /// it interrupted then comes back for all of its three seconds. A web
    /// view that comes later is shown none of it.
    #[test]
    fn wtoast_03_an_announcement_interrupts_and_no_web_view_dismisses_it_for_another() {
        let mut stood = Stood::new();
        let (line, other) = (stood.exchange.line(VIEWED), stood.exchange.line(VIEWED));
        for text in ["first", "second", "third"] {
            line.ask(says(text));
        }
        stood.at(1_000);
        stood.does(&line, How::Shown);
        stood.at(2_000);
        assert_eq!(toast(&line)["text"], "first");
        assert_eq!(other.toast(), "");

        assert!(stood.exchange.announces("Paired \"Phone\"".to_owned()));
        stood.at(2_500);
        let announced = json!({
            "id": 2, "kind": "announcement", "state": null, "session": null, "machine": null,
            "text": "Paired \"Phone\"", "detail": null, "remaining_ms": 3_000,
        });
        assert_eq!(
            (toast(&line), toast(&other)),
            (announced.clone(), announced)
        );
        // Dismissed where it was not even shown yet: it stays in the other.
        stood.does(&line, How::Dismissed);
        stood.at(5_000);
        assert_eq!(toast(&other)["id"], 2, "it waits to be shown");
        assert_ne!(toast(&line)["id"], 2);
        let later = stood.exchange.line(VIEWED);
        stood.does(&other, How::Shown);
        stood.at(7_999);
        assert_eq!(toast(&other)["text"], "Paired \"Phone\"");
        assert_eq!(later.toast(), "", "it was raised before this one came");
        stood.at(8_000);
        assert_eq!(other.toast(), NO_TOAST);
        // The toast that it interrupted has its whole time again.
        let back = toast(&line);
        assert_eq!(
            (&back["text"], &back["remaining_ms"]),
            (&json!("first"), &json!(3_000))
        );
        stood.does(&line, How::Shown);
        stood.at(10_999);
        assert_eq!(toast(&line)["text"], "first");
        stood.at(11_000);
        assert_eq!(toast(&line)["text"], "second");
    }

    /// WTOAST-03, evidence for THR-05, with the monitor library itself: a
    /// web view that is told of an announcement and says nothing of it
    /// keeps it, and the ones after it, from no other. The second
    /// announcement shows in the other web view as soon as the first is
    /// over there, and the third at once. Reporting itself gives the
    /// silent one nothing back. The one it said nothing of is over for it.
    /// Once it says what it did with that one, it is shown the others.
    #[test]
    fn wtoast_03_a_web_view_that_says_nothing_keeps_an_announcement_from_no_other() {
        let mut stood = Stood::new();
        let (line, silent) = (stood.exchange.line(VIEWED), stood.exchange.line(VIEWED));
        stood.at(500);
        assert!(stood.exchange.announces("Paired".to_owned()));
        stood.at(1_000);
        let told = toast(&silent);
        assert_eq!((&toast(&line), &told["text"]), (&told, &json!("Paired")));
        stood.does(&line, How::Shown);
        assert!(stood.exchange.announces("Revoked".to_owned()));
        stood.at(3_999);
        assert_eq!(toast(&line)["text"], "Paired", "one at a time");
        stood.at(4_000);
        assert_eq!(toast(&line)["text"], "Revoked", "it waited for nobody");
        assert_eq!(toast(&line)["remaining_ms"], 3_000);
        // A report is no answer: the silent one has no room still.
        silent.ask(Ask::Report(VIEWED));
        stood.does(&line, How::Shown);
        assert!(stood.exchange.announces("Expired".to_owned()));
        stood.at(6_999);
        assert_eq!(toast(&line)["text"], "Revoked");
        stood.at(7_000);
        assert_eq!(toast(&line)["text"], "Expired", "and no later one waits");
        stood.does(&line, How::Shown);
        stood.at(10_000);
        assert_eq!(line.toast(), NO_TOAST);
        assert_eq!(toast(&silent), told, "it is told nothing more meanwhile");

        // It answers at last, and takes part again: it is shown each one
        // that it was not told of, and the other is shown none again.
        stood.does(&silent, How::Shown);
        let mut seen = Vec::new();
        for turn in 1..=2 {
            stood.turn();
            let next = toast(&silent);
            assert_ne!(next["id"], told["id"]);
            seen.push(next["text"].as_str().unwrap().to_owned());
            stood.does(&silent, How::Shown);
            assert_eq!(line.toast(), NO_TOAST, "{seen:?}");
            stood.at(10_000 + turn * 3_000);
        }
        seen.sort();
        assert_eq!(seen, ["Expired", "Revoked"], "each one, once");
        assert_eq!(silent.toast(), NO_TOAST);
    }

    /// WTOAST-03, evidence for THR-05, with the monitor library itself: a
    /// web view wins no time back by saying that it has no spot and
    /// reporting itself, whenever it does so. An announcement waits three
    /// seconds in all for it and is then over for it, and the next shows
    /// in the other web view.
    #[test]
    fn wtoast_03_no_spot_and_a_report_give_a_web_view_no_time_back() {
        let mut stood = Stood::new();
        let (line, stalls) = (stood.exchange.line(VIEWED), stood.exchange.line(VIEWED));
        stood.at(500);
        assert!(stood.exchange.announces("Paired".to_owned()));
        stood.at(1_000);
        stood.does(&line, How::Shown);
        assert!(stood.exchange.announces("Revoked".to_owned()));
        let stall = |stood: &mut Stood, millis: u64, text: &str| {
            let told = toast(&stalls)["id"].as_u64().unwrap();
            stalls.ask(did(told, How::Blocked));
            stalls.ask(Ask::Report(VIEWED));
            stood.at(millis);
            assert_eq!(toast(&stalls)["text"], text, "it is to show it still");
        };
        stall(&mut stood, 3_900, "Paired");
        stood.at(3_999);
        assert_eq!(toast(&line)["text"], "Paired");
        stood.at(4_000);
        assert_eq!(toast(&line)["text"], "Revoked", "its time is spent");
        stood.does(&line, How::Shown);
        assert!(stood.exchange.announces("Expired".to_owned()));
        // The next announcement waits three seconds in all for it too.
        stall(&mut stood, 4_100, "Revoked");
        stall(&mut stood, 6_998, "Revoked");
        stood.at(7_099);
        assert_ne!(toast(&line)["text"], "Expired");
        stood.at(7_100);
        assert_eq!(toast(&line)["text"], "Expired", "2.898 seconds and 0.102");
        // It has yet to answer, so the last one waits for it at no time.
        stood.does(&line, How::Shown);
        stood.at(10_100);
        assert_eq!(line.toast(), NO_TOAST);
        assert_eq!(toast(&stalls)["text"], "Revoked", "it is told no other");
    }

    /// WTOAST-02, WTOAST-03, with the monitor library itself: a web view
    /// that is only slow takes part again once it answers. The toast it
    /// answered late is over for it, also when its answer is that it had
    /// no spot. It is shown each one that it was not told of, and each
    /// one that is raised from then on.
    #[test]
    fn wtoast_03_a_web_view_that_answers_late_takes_part_again() {
        let mut stood = Stood::new();
        let (line, slow) = (stood.exchange.line(VIEWED), stood.exchange.line(VIEWED));
        stood.at(500);
        assert!(stood.exchange.announces("Paired".to_owned()));
        stood.at(1_000);
        let told = toast(&slow)["id"].as_u64().unwrap();
        stood.does(&line, How::Shown);
        assert!(stood.exchange.announces("Revoked".to_owned()));
        stood.at(4_000);
        assert_eq!(toast(&line)["text"], "Revoked");
        stood.does(&line, How::Shown);
        stood.at(7_000);
        assert_eq!(line.toast(), NO_TOAST);
        // Its answer for the first is here at last.
        slow.ask(did(told, How::Shown));
        stood.at(8_000);
        let next = toast(&slow);
        assert_eq!(
            (&next["text"], &next["remaining_ms"]),
            (&json!("Revoked"), &json!(3_000))
        );
        stood.does(&slow, How::Shown);
        stood.at(10_999);
        assert_eq!(toast(&slow), next);
        stood.at(11_000);
        assert_eq!(slow.toast(), NO_TOAST, "the first is not shown it again");
        assert_eq!(line.toast(), NO_TOAST, "the other is shown none again");
        // It is late again, and had no spot this time.
        assert!(stood.exchange.announces("Expired".to_owned()));
        stood.at(11_500);
        let expired = toast(&slow)["id"].as_u64().unwrap();
        stood.does(&line, How::Shown);
        stood.at(14_500);
        slow.ask(did(expired, How::Blocked));
        slow.ask(Ask::Report(VIEWED));
        stood.at(15_000);
        assert_eq!(slow.toast(), NO_TOAST, "it passed that one up");
        assert!(stood.exchange.announces("Again".to_owned()));
        stood.at(15_500);
        assert_eq!(toast(&slow)["text"], "Again");
        assert_eq!(toast(&line)["text"], "Again");
    }

    /// WTOAST-02, WTOAST-03: a toast waits three seconds in all for a web
    /// view that says nothing of it, and not a millisecond more. The time
    /// that web view cannot be seen or has no spot does not count, and
    /// neither a report nor another toast gives any of that time back.
    /// Then the toast is over for it, the library hears so once, and it
    /// has no room and is told of no other toast. Only what it says of
    /// the toast it was told of last gives it room again. It has its
    /// three seconds again once a toast is over for it.
    #[test]
    fn wtoast_03_a_toast_waits_three_seconds_in_all_for_a_web_view() {
        let mut shown = Shown::new();
        let room = |shown: &Shown| shown.views.views.values().next().unwrap().has_room(false);
        let at = |shown: &mut Shown, millis: u64| {
            shown.played.now = Duration::from_millis(millis);
            shown.turn();
            shown.played.asked()
        };
        shown.played.toasts.insert(1, 7);
        at(&mut shown, 1_000);
        assert_eq!(shown.line.toast(), "toast 7");
        // It is hidden after 2 seconds, for a long time, and seen again.
        shown.line.ask(Ask::Report(HIDDEN));
        assert_eq!(at(&mut shown, 3_000), ["Blocked 1"]);
        shown.line.ask(Ask::Report(VIEWED));
        assert_eq!(at(&mut shown, 60_000), [""; 0]);
        assert!(room(&shown), "the time it was hidden is not counted");
        // Another toast is another number, and no new time.
        shown.played.toasts.insert(1, 8);
        shown.line.ask(Ask::Report(VIEWED));
        assert_eq!(at(&mut shown, 60_999), [""; 0]);
        assert_eq!(shown.line.toast(), "toast 8");
        assert!(room(&shown), "a millisecond before");
        assert_eq!(at(&mut shown, 61_000), ["Dismissed 1"]);
        assert!(!room(&shown));
        // Nothing but an answer to its toast gives it room again.
        shown.played.toasts.insert(1, 9);
        shown.line.ask(Ask::Report(VIEWED));
        shown.line.ask(did(7, How::Shown));
        assert_eq!(at(&mut shown, 120_000), [""; 0], "it is passed up once");
        assert!(!room(&shown));
        assert_eq!(shown.line.toast(), "toast 8", "and told of no other");
        // Its answer is for a toast that is over: the library hears
        // nothing of it, and the web view has room and its time again.
        shown.line.ask(did(8, How::Blocked));
        assert_eq!(at(&mut shown, 120_001), [""; 0]);
        assert!(room(&shown));
        assert_eq!(shown.line.toast(), "toast 9");
        // No spot after 2 seconds: that time is not given back.
        shown.line.ask(did(9, How::Blocked));
        assert_eq!(at(&mut shown, 122_001), ["Blocked 1"]);
        assert_eq!(at(&mut shown, 180_000), [""; 0], "no spot, no count");
        shown.line.ask(Ask::Report(VIEWED));
        assert_eq!(at(&mut shown, 180_001), [""; 0]);
        assert_eq!(shown.line.toast(), "toast 9");
        assert_eq!(at(&mut shown, 181_000), [""; 0]);
        assert!(room(&shown), "a millisecond before");
        assert_eq!(at(&mut shown, 181_001), ["Dismissed 1"]);
        assert!(!room(&shown));
        // It shows the next one after 2 seconds, and has all of its time
        // again once that one is over for it.
        shown.played.toasts.insert(1, 10);
        shown.line.ask(did(9, How::Dismissed));
        assert_eq!(at(&mut shown, 190_000), [""; 0]);
        assert_eq!(shown.line.toast(), "toast 10");
        shown.line.ask(did(10, How::Shown));
        assert_eq!(at(&mut shown, 192_000), ["Shown 1"]);
        assert_eq!(at(&mut shown, 250_000), [""; 0], "it shows it");
        shown.played.toasts.insert(1, 11);
        assert_eq!(at(&mut shown, 250_001), [""; 0]);
        assert_eq!(at(&mut shown, 253_000), [""; 0]);
        assert!(room(&shown), "a millisecond before");
        assert_eq!(at(&mut shown, 253_001), ["Dismissed 1"]);
    }

    /// WTOAST-03: a toast that a web view dismissed is over for it, so the
    /// next one waits for it three seconds anew, from when it is to show
    /// that one.
    #[test]
    fn wtoast_03_a_web_view_that_dismissed_a_toast_has_its_time_again() {
        let mut shown = Shown::new();
        let at = |shown: &mut Shown, millis: u64| {
            shown.played.now = Duration::from_millis(millis);
            shown.turn();
            shown.played.asked()
        };
        shown.played.toasts.insert(1, 7);
        at(&mut shown, 1_000);
        shown.line.ask(did(7, How::Dismissed));
        assert_eq!(at(&mut shown, 3_000), ["Dismissed 1"]);
        assert_eq!(at(&mut shown, 5_999), [""; 0], "a millisecond before");
        assert_eq!(at(&mut shown, 6_000), ["Dismissed 1"]);
    }

    /// WTOAST-03 and WPUSH-04 (N17): a toast that is over for a web view
    /// because that one said nothing of it was dismissed by nobody, so the
    /// other browsers are still notified. One that its user dismissed is.
    #[test]
    fn wpush_04_a_toast_that_was_passed_up_was_not_dismissed_by_its_user() {
        for (dismisses, said) in [(true, vec![How::Dismissed]), (false, vec![])] {
            let mut shown = Shown::new();
            shown.played.toasts.insert(1, 7);
            shown.played.said = Some(Toast {
                kind: Kind::Attention,
                session: Some(SessionAt::local(
                    "0d5c0000-0000-4000-8000-000000000001".parse().unwrap(),
                )),
                machine: None,
                label: "label".to_owned(),
                detail: None,
            });
            shown.turn();
            if dismisses {
                shown.line.ask(did(7, How::Dismissed));
            }
            shown.played.now = ANSWER_MOST;
            shown.turn();
            assert_eq!(shown.played.asked(), ["Dismissed 1"]);
            let answered = shown.views.looking().answered;
            let how: Vec<_> = answered.iter().map(|answered| answered.how).collect();
            assert_eq!(how, said, "dismissed: {dismisses}");
        }
    }

    /// WTOAST-02: a web view with no clear spot is offered nothing until it
    /// reports itself again, and then the toast has its whole time. What is
    /// left of its time is told to a web view that was hidden.
    #[test]
    fn wtoast_02_a_toast_waits_for_a_web_view_that_has_room() {
        let mut stood = Stood::new();
        let line = stood.exchange.line(VIEWED);
        line.ask(says("first"));
        stood.at(0);
        stood.does(&line, How::Blocked);
        assert_eq!(line.toast(), NO_TOAST);
        stood.at(60_000);
        assert_eq!(line.toast(), NO_TOAST);
        line.ask(Ask::Report(VIEWED));
        stood.turn();
        assert_eq!(toast(&line)["remaining_ms"], 3_000);
        stood.does(&line, How::Shown);
        let holder = stood.stepped.monitor.holders()[1];
        stood.stepped.reads(Duration::from_millis(61_250));
        let told: Value = serde_json::from_str(&stood.stepped.says_toast(holder)).unwrap();
        assert_eq!(told["toast"]["remaining_ms"], 1_750);
        stood.at(63_000);
        assert_eq!(line.toast(), NO_TOAST);
        assert_eq!(stood.stepped.says_toast(holder), NO_TOAST);
    }

    /// WTERM-10, WTOAST-03, with the monitor library itself: a web view that
    /// has no spot for a toast, as while its Snapshot mode is on, is sent an
    /// announcement all the same, without a report first. It is asked for
    /// that one's answer as any web view is. When it has no spot for the
    /// announcement either, it is sent nothing more until it reports itself.
    #[test]
    fn wterm_10_an_announcement_is_sent_to_a_web_view_with_no_spot_for_a_toast() {
        let mut stood = Stood::new();
        let line = stood.exchange.line(VIEWED);
        line.ask(says("waits"));
        stood.at(0);
        stood.does(&line, How::Blocked);
        stood.at(10_000);
        assert_eq!(line.toast(), NO_TOAST);
        assert!(stood.exchange.announces("Paired".to_owned()));
        stood.at(10_500);
        assert_eq!(toast(&line)["text"], "Paired");
        stood.does(&line, How::Blocked);
        assert_eq!(line.toast(), NO_TOAST);
        assert!(stood.exchange.announces("Revoked".to_owned()));
        stood.at(20_000);
        assert_eq!(line.toast(), NO_TOAST, "it has no spot for one either");
        line.ask(Ask::Report(VIEWED));
        stood.turn();
        assert_eq!(toast(&line)["text"], "Paired");
        stood.does(&line, How::Shown);
        stood.at(23_000);
        assert_eq!(toast(&line)["text"], "Revoked");
        stood.does(&line, How::Dismissed);
        assert_eq!(toast(&line)["text"], "waits", "and then what waited");
    }

    /// WTOAST-03, evidence for THR-05: that it had no spot for a toast is no
    /// answer to the announcement after it. That waits three seconds for the
    /// web view, and no more.
    #[test]
    fn wtoast_03_no_spot_for_a_toast_is_no_answer_to_an_announcement() {
        let announcement = |told: &str| Toast {
            kind: Kind::Announcement,
            session: None,
            machine: None,
            label: told.to_owned(),
            detail: None,
        };
        let mut shown = Shown::new();
        shown.played.toasts.insert(1, 7);
        shown.turn();
        shown.asks([did(7, How::Blocked)]);
        shown.played.now = Duration::from_secs(60);
        shown.turn();
        assert_eq!(shown.played.asked(), [""; 0], "it answered for that one");
        shown.played.toasts.insert(1, 8);
        shown.played.said = Some(announcement("Paired"));
        shown.turn();
        shown.played.now = Duration::from_millis(62_999);
        shown.turn();
        assert_eq!(shown.played.asked(), [""; 0]);
        shown.played.now = Duration::from_secs(63);
        shown.turn();
        assert_eq!(shown.played.asked(), ["Dismissed 1"]);
    }

    /// WTOAST-02: a web view that said nothing of itself yet has no room.
    #[test]
    fn wtoast_02_a_web_view_has_room_once_it_says_that_it_is_seen() {
        let mut viewer = Viewer::new(1);
        assert!(!viewer.has_room(false));
        viewer.report.visible = true;
        assert!(viewer.has_room(false));
    }

    /// A toast is told from another by when it began and by what it says.
    #[test]
    fn a_toast_keeps_its_number_and_no_other_has_it() {
        let toast = |label: &str| Toast {
            kind: Kind::Notice,
            session: None,
            machine: None,
            label: label.to_owned(),
            detail: None,
        };
        let began = climon2_platform::clock::epoch();
        let later = began + Duration::from_nanos(1);
        let mut numbered = Numbered::default();
        let numbers = [
            (began, "a"),
            (began, "a"),
            (began, "b"),
            (later, "b"),
            (later, "b"),
        ];
        let numbers = numbers.map(|(at, label)| numbered.of(at, &toast(label)));
        assert_eq!(numbers, [1, 1, 2, 3, 3]);
    }

    const ID: &str = "0d5c0000-0000-4000-8000-000000000001";
    const OTHER: &str = "0d5c0000-0000-4000-8000-000000000002";

    fn row(id: SessionAt, machine: &str, name: Option<&str>) -> View {
        View {
            id,
            status: "Needs attention".to_owned(),
            state: SessionState::NeedsAttention,
            machine: Some(machine.to_owned()),
            label: "changed since".to_owned(),
            since: UNIX_EPOCH,
            annotations: Annotations {
                name: name.map(|name| Name::new(name.to_owned()).unwrap()),
                ..Annotations::default()
            },
        }
    }

    /// The machine and the text of a toast of `kind` about `id`, whose row
    /// is `shown`, below that of another session.
    fn told(kind: Kind, id: &SessionAt, shown: Option<&View>) -> (Value, String) {
        let toast = Toast {
            kind,
            session: Some(id.clone()),
            machine: None,
            label: "laptop: build".to_owned(),
            detail: Some("too large".to_owned()),
        };
        let other = SessionAt::local(OTHER.parse().unwrap());
        let rows = [Some(&row(other, "other", Some("other"))), shown]
            .into_iter()
            .flatten()
            .cloned()
            .collect::<Vec<_>>();
        let told = message(3, &toast, &rows, Duration::from_millis(3_000));
        let mut told: Value = serde_json::from_str(&told).unwrap();
        let told = told["toast"].take();
        assert_eq!(told["session"], reference(id));
        assert_eq!(told["detail"], "too large");
        assert_eq!(
            (&told["id"], &told["kind"]),
            (&json!(3), &json!(word(kind)))
        );
        (
            told["machine"].clone(),
            told["text"].as_str().unwrap().to_owned(),
        )
    }

    /// WTOAST-01, WLINK-02: news of a session names it as its row does and,
    /// for a relay's, the machine that this web monitor remembers, never one
    /// that its text seems to name. Any other toast says its own text alone,
    /// and so does news of a session that is listed no longer.
    #[test]
    fn wtoast_01_news_names_its_session_and_the_machine_that_is_remembered() {
        let local = SessionAt::local(ID.parse().unwrap());
        let relayed = SessionAt {
            machine: Machine::Relay(PublicKey::from_bytes([7; 32])),
            ..local.clone()
        };
        let own = "laptop: build".to_owned();
        let named = format!("api \u{2022} {own}");
        for kind in [Kind::Attention, Kind::Failed, Kind::Succeeded] {
            let far = row(relayed.clone(), "desk", Some("api"));
            assert_eq!(
                told(kind, &relayed, Some(&far)),
                (json!("desk"), named.clone())
            );
            let near = row(local.clone(), climon2_monitor::LOCAL, None);
            assert_eq!(told(kind, &local, Some(&near)), (Value::Null, own.clone()));
            assert_eq!(told(kind, &relayed, None), (Value::Null, own.clone()));
        }
        for kind in [
            Kind::Announcement,
            Kind::Copy,
            Kind::Overflow,
            Kind::Notice,
            Kind::Hint,
        ] {
            let far = row(relayed.clone(), "desk", Some("api"));
            assert_eq!(told(kind, &relayed, Some(&far)), (Value::Null, own.clone()));
        }
    }

    /// #2114: the toast about input that may not have arrived
    /// names the session, by its title where it has no name, and the machine
    /// that is remembered.
    #[test]
    fn input_that_may_not_have_arrived_is_said_with_the_sessions_name() {
        let local = SessionAt::local(ID.parse().unwrap());
        let relayed = SessionAt {
            machine: Machine::Relay(PublicKey::from_bytes([7; 32])),
            ..local.clone()
        };
        let says = |name: &str| {
            format!("Some keys may not have reached {name}. Check before typing them again.")
        };
        let named = row(relayed.clone(), "desk", Some("api"));
        let told = |id, shown: Option<&View>| told(Kind::Unconfirmed, id, shown);
        assert_eq!(told(&relayed, Some(&named)), (json!("desk"), says("api")));
        let bare = row(local.clone(), climon2_monitor::LOCAL, None);
        let title = says("laptop: build");
        assert_eq!(told(&local, Some(&bare)), (Value::Null, title.clone()));
        assert_eq!(told(&local, None), (Value::Null, title));
    }

    /// WTERM-03: a name stands inside that sentence, which is the web
    /// monitor's own, so it is written there without the characters that
    /// change the direction of writing. Before a title it stands alone,
    /// and is told as it is.
    #[test]
    fn wterm_03_a_name_inside_a_sentence_cannot_change_its_direction() {
        let local = SessionAt::local(ID.parse().unwrap());
        let named = row(local.clone(), "desk", Some("a\u{202e}p\u{2067}i\u{200f}"));
        let (_, said) = told(Kind::Unconfirmed, &local, Some(&named));
        assert_eq!(
            said,
            "Some keys may not have reached api. Check before typing them again."
        );
        let (_, news) = told(Kind::Attention, &local, Some(&named));
        assert_eq!(news, "a\u{202e}p\u{2067}i\u{200f} \u{2022} laptop: build");
    }

    /// #2114: the web view that is asked says it of a session in
    /// the list, and nothing is said of one that is not.
    #[test]
    fn the_library_is_asked_for_a_session_that_is_listed() {
        let mut stood = Stood::new();
        let _line = stood.exchange.line(VIEWED);
        stood.turn();
        let holder = stood.stepped.monitor.holders()[1];
        let said = |stood: &Stood| stood.stepped.toast_said(holder).map(|toast| toast.kind);
        stood.stepped.doubted(holder, OTHER, &stood.views);
        stood.turn();
        assert_eq!(said(&stood), None);
        stood.stepped.doubted(holder, ID, &stood.views);
        stood.turn();
        assert_eq!(said(&stood), Some(Kind::Unconfirmed));
    }

    /// WLINK-02: a link toast names its relay as the library gives it, apart
    /// from its text, which is the label of the state alone, and says that
    /// state by its word, in which the page draws it. No other toast has a
    /// state. Its relay is cut as in `relays`. Any other toast that names a
    /// relay, as a copy of a session behind one does, says it there too.
    #[test]
    fn wlink_02_a_link_toast_says_its_relay_and_the_state_of_its_link() {
        let link = |state: SessionState, machine: &str| Toast {
            kind: Kind::Link(state),
            session: None,
            machine: Some(machine.to_owned()),
            label: "Relay full".to_owned(),
            detail: None,
        };
        let said = |toast: &Toast| {
            let told = message(4, toast, &[], Duration::from_millis(2_000));
            serde_json::from_str::<Value>(&told).unwrap()["toast"].take()
        };
        assert_eq!(
            said(&link(SessionState::RelayFull, "desk: api")),
            json!({
                "id": 4, "kind": "link", "state": "relay_full", "session": null,
                "machine": "desk: api", "text": "Relay full", "detail": null,
                "remaining_ms": 2_000,
            })
        );
        let lost = said(&link(SessionState::LinkLost, &"m".repeat(300)));
        assert_eq!(lost["state"], "link_lost");
        assert_eq!(lost["machine"], format!("{}…", "m".repeat(253)));
        let plain = Toast {
            kind: Kind::Notice,
            ..link(SessionState::LinkLost, "desk")
        };
        assert_eq!(said(&plain)["state"], Value::Null);
        assert_eq!(said(&plain)["machine"], "desk", "it is not lost");
    }

    /// Each kind has the protocol's word for it.
    #[test]
    fn each_kind_of_toast_has_its_word() {
        let kinds = [
            Kind::Announcement,
            Kind::Attention,
            Kind::Failed,
            Kind::Succeeded,
            Kind::Copy,
            Kind::Overflow,
            Kind::Notice,
            Kind::Hint,
            Kind::Link(SessionState::LinkLost),
            Kind::Link(SessionState::PairAgain),
            Kind::Unconfirmed,
        ];
        let words = [
            "announcement",
            "attention",
            "failed",
            "succeeded",
            "copy",
            "overflow",
            "notice",
            "hint",
            "link",
            "link",
            "unconfirmed",
        ];
        assert_eq!(kinds.map(word), words);
    }

    /// A toast of any text is one message.
    #[test]
    fn a_toast_always_fits_a_message() {
        let long = "\u{1}".repeat(100_000);
        let toast = Toast {
            kind: Kind::Copy,
            session: None,
            machine: None,
            label: long.clone(),
            detail: Some(long),
        };
        let told = message(u64::MAX, &toast, &[], TIMINGS.hold);
        assert!(told.len() <= crate::socket::MESSAGE_MOST, "{}", told.len());
        assert!(told.contains("…"));
    }

    /// WTOAST-01, WSEL-07: choosing a session dismisses the toast that is in
    /// its way, in every web view, and no toast that is not shown there.
    #[test]
    fn a_web_view_that_shows_a_toast_has_it_in_the_way() {
        let mut stood = Stood::new();
        let line = stood.exchange.line(VIEWED);
        line.ask(says("first"));
        stood.at(0);
        let holder = stood.stepped.monitor.holders()[1];
        let covers = |stood: &Stood| {
            let (_, toast) = stood.stepped.monitor.toast_for(holder).unwrap();
            stood.covers(holder, toast)
        };
        assert_eq!(covers(&stood), (true, false));
        stood.does(&line, How::Shown);
        assert_eq!(covers(&stood), (true, true));
        line.ask(Ask::Request(Request::Select("0000".to_owned())));
        stood.turn();
        assert_eq!(covers(&stood), (true, true), "nothing was chosen");
    }
}
