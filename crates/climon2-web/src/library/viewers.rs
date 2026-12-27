//! The session each web view shows (ADR 0012, ADR 0019), as the thread
//! that owns the monitor library keeps it: each web view is one holder of
//! the library's, and draws one screen at most.
//!
//! A web view draws nothing it was not sent with a `show`, and every
//! `show` has a higher restoration number than the one before. A `show`
//! is made of a session that this web monitor controls, at exactly the
//! size its web view reported, and its bytes pass the browser filter
//! ([`crate::filter`]) before they are handed on, as do the bytes that
//! follow it.
//!
//! What a user types reaches a session only when it was typed on the
//! picture that the session's screen is:
//!
//! - Input names the `show` it was made on. Input for the current `show`
//!   is taken once the web view has drawn that restoration whole. Until
//!   then the session is undrawn for the library, so it is not viewed
//!   either.
//! - A change of size restores the session again, within one control
//!   period. Keys typed from the picture that was whole before it, until
//!   the new one is drawn, are for that same session and are handed to the
//!   library, which keeps them until the session takes them (owner's
//!   decision on #1339, #1937). Until the new picture is whole the web
//!   view only glances at its session: it is not viewed. A mouse report is
//!   never taken for another picture than the one it was made on, nor
//!   from the moment the web view reports another size than that
//!   picture's.
//! - The daemon restores the session again at the size it has when this web
//!   monitor itself fell behind its output (ADR 0027). Keys are for it as
//!   over a change of size (#2548).
//! - A web view that falls behind is the same: what it shows is past, so
//!   its session is not viewed, and takes no mouse report and no paste.
//!   Keys go to the session at once, so that a user can end a program that
//!   writes faster than their browser draws (owner's decision, 2026-12-24).
//! - Ctrl+Break is taken for the same pictures as keys, so that it stands
//!   among them where its user pressed it, and ends a program that writes
//!   too fast as Ctrl+C does. Unlike keys it is not kept: the library drops
//!   it while the session is restored (#2373).
//! - A paste is taken as a mouse report is, but for that size: it names no
//!   cell. One that is not taken is refused, since it is a request.
//! - Attention is acknowledged by the library once the session is viewed,
//!   after its user chose it, took control of it or came back to it.
//!   Until the picture is drawn that waits, and a panel that opens over
//!   the session meanwhile ends it ([`Presence`]).
//! - Any other new `show`, of another session, of another control period
//!   or of a session that its user chose again, begins anew: input for an
//!   older `show` is dropped and reaches no session.
//!
//! What was kept of a session that is not connected, or that ended, is
//! drawn by the same rules, but for its size and that it takes no input
//! (`history`).
//!
//! One web view at a time shows a session (`shared`). A web view whose
//! session another web view took has no screen from that moment: nothing
//! of the session that waited for it is sent, and nothing it sends reaches
//! a session.
//!
//! The rules are written against [`Sessions`], what this module asks of
//! the monitor library, so that they are tested without a session.
use super::{
    activity::{Stand, Stood},
    history::Of,
    library::toast::Toast,
    linking::Came,
    pulling::{Fetched, Puller},
    resuming::Gone,
    toasts::Toasting,
};
use crate::{
    annotating::Save,
    asked::{Answer, Code, Refusal},
    deleting::Delete,
    filter::Filter,
    linking::Done,
    push::Answered,
    showing::{
        Ask, Asked, Drew, Exchange, How, Kind, Listed, NO_SELECTION, Page, Pasted, Presence,
        Report, Request, Show, Typed, Viewing,
    },
    snapshot::Snapshot,
};
use serde_json::Value;
use std::{collections::BTreeMap, time::Duration};

/// A control period of a session.
pub(super) type Period = (u64, u64);

/// How a holder's session stands.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Standing {
    /// The session reference of the session it selected.
    pub(super) session: Option<String>,
    /// What the web view draws in the session's place, and the session's
    /// control state, as the protocol's `selection` names them.
    pub(super) view: &'static str,
    pub(super) control: Option<&'static str>,
    /// What to say in the session's place.
    pub(super) message: Option<String>,
    /// The control period in which this web monitor controls the session
    /// with its restoration ready; none while it does not.
    pub(super) period: Option<Period>,
    /// It controls the session, which is being restored.
    pub(super) restoring: bool,
}

impl Standing {
    /// Whether a session that its user chose may still come to be taken:
    /// it is not connected yet, so it has no control state.
    fn waits(&self) -> bool {
        self.session.is_some() && self.control.is_none()
    }
}

/// A holder that selected no session.
impl Default for Standing {
    fn default() -> Self {
        Self {
            session: None,
            view: "none",
            control: None,
            message: None,
            period: None,
            restoring: false,
        }
    }
}

/// A restoration of a session.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Restored {
    pub(super) size: (u16, u16),
    pub(super) bytes: Vec<u8>,
    pub(super) older_omitted: bool,
}

/// Why there is no restoration.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Unrestored {
    /// The session shows no terminal content.
    Nothing,
    /// Its screen alone is larger than a `show` may be.
    TooLarge,
}

/// What the library said of a session since it was last asked.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum Heard {
    /// The session with this reference took these bytes after its last
    /// restoration.
    Bytes(String, Vec<u8>),
    /// The last restoration of the session with this reference is one no
    /// more: what followed it follows it no longer.
    Superseded(String),
    /// The session with this reference could not take some of its input,
    /// which is lost.
    Unsent(String),
    /// Keys typed into the session with this reference, or text pasted, may
    /// not have arrived (#2114).
    Unconfirmed(String),
}

/// What this module asks of the monitor library.
pub(super) trait Sessions {
    /// One holder of the library's.
    type Holder: Copy + Eq;

    /// The web views may hold `bytes` of the monitor's memory from now on,
    /// in place of what was reserved for them before. When that is more
    /// than there is, once history has yielded, what was reserved stays,
    /// and the error is by how many bytes it falls short.
    fn reserve(&mut self, bytes: usize) -> Result<(), usize>;

    /// A new holder, which selected nothing.
    fn join(&mut self) -> Self::Holder;

    /// `holder` is gone. The session it held goes back to the holder that
    /// held it before and still has it selected, and with none is shown
    /// no longer.
    fn part(&mut self, holder: Self::Holder);

    /// The web view of `holder` is away (`grace`): it keeps its session,
    /// and what it had under way for it is ended.
    fn lapse(&mut self, holder: Self::Holder);

    /// `holder` chooses the session with the reference `session` and
    /// takes it.
    fn select(
        &mut self,
        holder: Self::Holder,
        session: &str,
        views: &Viewers<Self::Holder>,
    ) -> Answer;

    /// `holder` chooses the newest session that needs attention and takes
    /// it: that session's reference (`jumping`).
    fn jump(
        &mut self,
        holder: Self::Holder,
        views: &Viewers<Self::Holder>,
    ) -> Result<String, Refusal>;

    /// The user of `holder` opened its page, which goes to the session
    /// with the reference `session` (`opening`). False while it is not
    /// known yet whether it can: it is asked again then.
    fn reopen(
        &mut self,
        holder: Self::Holder,
        session: &str,
        views: &Viewers<Self::Holder>,
    ) -> bool;

    /// The page of `holder`, which parted, is there again: it is the same
    /// holder, and has selected nothing.
    fn rejoin(&mut self, holder: Self::Holder);

    /// The page of `holder` connected again by itself, and comes back to
    /// the session with the reference `session` (`resuming`): that is
    /// taken from nobody. False while it is not known yet whether it can:
    /// it is asked again then.
    fn come_back(
        &mut self,
        holder: Self::Holder,
        session: &str,
        views: &Viewers<Self::Holder>,
    ) -> bool;

    /// `holder` takes control of the session it selected, which shows the
    /// placeholder: its user chose the session, and it could not be taken
    /// at that moment, or its user asks for it on the take control screen.
    /// Asked where there is no placeholder, it changes nothing.
    fn take(&mut self, holder: Self::Holder, views: &Viewers<Self::Holder>);

    /// The user of `holder` came back to the session it selected: its
    /// attention is acknowledged once it is viewed.
    fn acknowledge(&mut self, holder: Self::Holder, views: &Viewers<Self::Holder>);

    /// The size that `holder` reports changed, or the session it holds:
    /// the library hears the sizes of the web views anew.
    fn resize(&mut self, holder: Self::Holder, views: &Viewers<Self::Holder>);

    /// The user of `holder` typed `bytes`, or its mouse reported them.
    fn typed(
        &mut self,
        holder: Self::Holder,
        kind: Kind,
        bytes: Vec<u8>,
        views: &Viewers<Self::Holder>,
    );

    /// The user of `holder` pressed Ctrl+Break. It is dropped when the
    /// session takes no input now.
    fn breaks(&mut self, holder: Self::Holder, views: &Viewers<Self::Holder>);

    /// The user of `holder` pasted `bytes`. It is not available when the
    /// session takes no input now.
    fn paste(
        &mut self,
        holder: Self::Holder,
        bytes: Vec<u8>,
        views: &Viewers<Self::Holder>,
    ) -> Answer;

    /// The user of `holder` saves `save`, one field of a session's
    /// annotations. What it came to is said by [`Self::saved`], once.
    fn save(&mut self, holder: Self::Holder, save: Save, views: &Viewers<Self::Holder>);

    /// The user of `holder` confirmed `delete`: it is begun when it is
    /// still what is offered for its session (`deleting`).
    fn delete(
        &mut self,
        holder: Self::Holder,
        delete: Delete,
        views: &Viewers<Self::Holder>,
    ) -> Answer;

    /// What the saves that were answered since the last call came to, each
    /// with the holder that asked.
    fn saved(&mut self) -> Vec<(Self::Holder, Answer)>;

    /// The web view and holder `asker` asks `asked` of the relays
    /// (`linking`). A change has its answer at once, and a pairing has
    /// none: what it came to is said by [`Self::linked`], once.
    fn link(
        &mut self,
        asker: (Viewing, Self::Holder),
        asked: crate::linking::Asked,
        views: &Viewers<Self::Holder>,
    ) -> Option<Answer>;

    /// What the pairings that ended since the last call came to, each for
    /// its web view, and what was done to the relays, for the record.
    fn linked(&mut self) -> (Vec<Came>, Vec<Done>);

    /// One step of the monitor.
    fn step(&mut self, views: &Viewers<Self::Holder>);

    /// A web view shows its session now: it has drawn its picture whole, or
    /// reports that nothing covers it any more. The library hears how the
    /// web views present their sessions now, so that what is typed or
    /// pasted next is for a session that is seen.
    fn seen(&mut self, views: &Viewers<Self::Holder>);

    /// What was said of the sessions since the last call, in order.
    fn heard(&mut self) -> Vec<Heard>;

    /// How the session of `holder` stands now.
    fn standing(&self, holder: Self::Holder) -> Standing;

    /// The `availability` message for `holder` and its session (`keys`).
    fn availability(&self, holder: Self::Holder) -> String;

    /// What the web monitor's clock reads, as the library was last told.
    fn now(&self) -> Duration;

    /// The number of the toast that the web view of `holder` is to show
    /// (`toasts`). None while there is none for it.
    fn toast(&mut self, holder: Self::Holder) -> Option<u64>;

    /// That toast itself.
    fn toast_said(&self, holder: Self::Holder) -> Option<Toast>;

    /// The `toast` message of that toast, as it is now.
    fn toast_message(&self, holder: Self::Holder) -> String;

    /// The web view of `holder` did `how` with that toast.
    fn toasted(&mut self, holder: Self::Holder, how: How, views: &Viewers<Self::Holder>);

    /// The web view of `holder` holds back the toasts that wait for it: the
    /// bell of each rings there now, unless it did.
    fn holds(&mut self, holder: Self::Holder);

    /// Whether a bell is to ring in the web view of `holder` since the last
    /// call.
    fn bell(&mut self, holder: Self::Holder) -> bool;

    /// The web view of `holder`, and no other, is to say `text` in a toast.
    fn notice(&mut self, holder: Self::Holder, text: String, views: &Viewers<Self::Holder>);

    /// The web view of `holder`, and no other, is to say in a toast that
    /// input for the session with the reference `session` may not have
    /// arrived.
    fn doubts(&mut self, holder: Self::Holder, session: &str, views: &Viewers<Self::Holder>);

    /// The web views of `holders` are each to say `text` in an
    /// announcement (`toasts`).
    fn announce(&mut self, holders: &[Self::Holder], text: String, views: &Viewers<Self::Holder>);

    /// The user of `holder` asks for the clipboard copy of the session
    /// with the reference `session` (`pulling`): the library fetches it, in
    /// place of any copy it was fetching, unless the same session's is
    /// being fetched. A session that is not listed is gone.
    fn pull(
        &mut self,
        holder: Self::Holder,
        session: &str,
        views: &Viewers<Self::Holder>,
    ) -> Answer;

    /// What the library's fetch of a copy came to, once, when it has
    /// ended.
    fn pulled(&mut self) -> Option<Fetched>;

    /// The screen and history of the session of `holder` as plain text, of
    /// `limit` bytes at most (`copying`).
    fn snapshot(&self, holder: Self::Holder, limit: usize) -> Result<Snapshot, Refusal>;

    /// A restoration of the session of `holder` in `budget` bytes at
    /// most. What the session takes from now on is [`Heard`] after it.
    fn restoration(&mut self, holder: Self::Holder, budget: usize) -> Result<Restored, Unrestored>;
}

/// What comes after the restoration of a screen.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Course {
    /// What its session writes.
    Followed,
    /// Nothing any more: the web view fell behind.
    Behind,
    /// Nothing any more: the restoration was superseded.
    Superseded,
}

/// What one web view draws: the screen of its latest `show`.
#[derive(Debug)]
pub(super) struct Screen {
    pub(super) session: String,
    pub(super) of: Of,
    /// It is history, and what turns its mouse and cursor off was sent
    /// after it.
    pub(super) rested: bool,
    size: (u16, u16),
    /// The restoration number of its `show`.
    number: u32,
    /// The web view has drawn its restoration whole.
    painted: bool,
    pub(super) course: Course,
    /// The oldest `show` whose picture this one continues, of the same
    /// session in the same control period, when that one was drawn whole.
    since: Option<u32>,
    older_omitted: bool,
    filter: Filter,
}

impl Screen {
    /// The oldest `show` on which keys may have been typed that are for
    /// this screen's session as it is: none while no picture of it was
    /// drawn whole.
    fn keys_from(&self) -> Option<u32> {
        self.since.or(self.painted.then_some(self.number))
    }

    /// Whether the bytes `session` takes follow this screen.
    fn follows(&self, session: &str) -> bool {
        self.session == session && self.course == Course::Followed
    }

    /// Whether what was made on the `show` with the number `restoration`
    /// was made on the session as it is now.
    fn is(&self, restoration: u32) -> bool {
        self.current() && restoration == self.number
    }

    /// Whether the picture is the session as it is now, drawn whole.
    fn current(&self) -> bool {
        self.painted && self.course == Course::Followed
    }

    /// Whether input of `kind` made on the `show` with the number
    /// `restoration` is for this screen.
    fn takes(&self, restoration: u32, kind: Kind) -> bool {
        match kind {
            Kind::Keys => self
                .keys_from()
                .is_some_and(|from| from <= restoration && restoration <= self.number),
            Kind::Pointer => self.is(restoration),
        }
    }
}

/// What a web view says in place of a session whose screen alone is larger
/// than a `show` may be.
const TOO_LARGE: &str = "This session's screen is too large to show here";

/// How many turns a session whose screen was too large is left alone before
/// it is asked for again: its whole screen is read each time, so one that
/// writes without end must not have that done at every turn.
const AGAIN: u32 = 64;

/// A session's screen was too large when it was last asked for.
#[derive(Debug)]
struct TooLarge {
    /// What was asked for.
    of: Of,
    /// The turns since then.
    turns: u32,
    /// The session wrote something since then, so it may fit now.
    wrote: bool,
}

impl TooLarge {
    fn new(of: Of) -> Self {
        Self {
            of,
            turns: 0,
            wrote: false,
        }
    }

    /// One more turn passed. Whether to ask for the session again.
    fn passed(&mut self) -> bool {
        self.turns = self.turns.saturating_add(1);
        self.wrote && self.turns >= AGAIN
    }
}

/// One web view, as a holder of the library's.
#[derive(Debug)]
pub(super) struct Viewer<H> {
    pub(super) holder: H,
    pub(super) report: Report,
    /// The session it selected, as the library last said.
    pub(super) selected: Option<String>,
    /// Nothing was kept of that session and it is not connected, so there is
    /// only how it stands to see.
    pub(super) empty: bool,
    /// The restoration number of its last `show`.
    numbered: u32,
    /// It needs a `show`, once its session can give one.
    due: bool,
    /// The session that its user chose and that this web monitor has not
    /// asked for control of yet. When that one goes, and the selection
    /// falls to another, the choice was not made for the other.
    pub(super) choosing: Option<String>,
    /// The session that its page, which its user opened, is still to go to
    /// (`opening`).
    pub(super) opening: Option<String>,
    /// Which page it is, once its `hello` said so.
    pub(super) page: Option<Page>,
    /// The session that its page, which connected again by itself, is
    /// still to come back to (`resuming`).
    pub(super) returning: Option<String>,
    /// The loop waits to hear how its session stands, now that its page is
    /// back.
    pub(super) coming: bool,
    /// The screen of its session was too large for a `show`.
    too_large: Option<TooLarge>,
    pub(super) screen: Option<Screen>,
    /// More of its session waited for it than may: it is shown nothing
    /// until it draws again.
    behind: bool,
    /// The last `selection` it was told.
    told: String,
    /// Its connection was lost, and its holder is kept for a while
    /// (`grace`).
    pub(super) away: bool,
    /// The toast, as it has it (`toasts`).
    pub(super) toast: Toasting,
    /// The session reference of the session whose clipboard copy it asks
    /// the library for, while it asks (`pulling`).
    pub(super) pulling: Option<String>,
    /// How it stood when it was last told (`activity`).
    pub(super) stands: Stand,
}

impl<H> Viewer<H> {
    pub(super) fn new(holder: H) -> Self {
        Self {
            holder,
            report: Report {
                presence: Presence::Covered,
                focused: false,
                size: None,
                visible: false,
            },
            selected: None,
            numbered: 0,
            // Whatever it begins as: no `show` is made before a size is
            // reported, and the first size makes one due.
            due: bool::default(),
            choosing: None,
            opening: None,
            page: None,
            returning: None,
            // Whatever it begins as: the loop waits only for one that it
            // said is coming.
            coming: bool::default(),
            too_large: None,
            screen: None,
            behind: false,
            // Whatever it begins as: it says something of a selected session
            // alone, and is known from the moment that one is.
            empty: bool::default(),
            told: NO_SELECTION.to_owned(),
            away: false,
            toast: Toasting::default(),
            pulling: None,
            stands: Stand::default(),
        }
    }

    /// How it presents its session to the library. A session whose
    /// picture is not drawn whole is undrawn, or covered when the web view
    /// covers it, so it is not viewed and takes no input: what waits for it
    /// to be viewed goes on waiting only where nothing hides it. While a picture that was whole is made anew in its
    /// control period, or the web view is behind, the session is
    /// seen at most: keys are still for it, and it is not viewed.
    pub(super) fn presence(&self) -> Presence {
        match &self.screen {
            Some(screen) if screen.current() => self.report.presence,
            Some(screen) if screen.keys_from().is_some() => {
                self.report.presence.min(Presence::Glanced)
            }
            _ => self.report.presence.min(Presence::Undrawn),
        }
    }

    /// Whether its session is seen: its picture is whole, and nothing
    /// hides it.
    fn seen(&self) -> bool {
        self.presence() >= Presence::Glanced
    }

    pub(super) fn focused(&self) -> bool {
        self.report.focused
    }

    pub(super) fn size(&self) -> Option<(u16, u16)> {
        self.report.size
    }

    /// It reports `report`. Whether its size changed, for which a `show`
    /// is due.
    fn reports(&mut self, report: Report) -> bool {
        let resized = self.report.size != report.size;
        self.report = report;
        self.toast.reported();
        self.due |= resized;
        resized
    }

    /// It fell behind: what it drew is a picture of what is past.
    pub(super) fn fell_behind(&mut self) {
        self.behind = true;
        let screen = self.screen.as_mut();
        screen
            .into_iter()
            .for_each(|screen| screen.course = Course::Behind);
    }

    /// It fell behind and draws again: it is due one new `show`.
    fn caught_up(&mut self) {
        self.behind = false;
        self.due = true;
    }

    /// Its user chose `session`: what it drew is of no use any more, unless
    /// it is the history of that session. A panel that they chose it in is
    /// no cover of it: it closes with the choice, or the web view reports
    /// that it is covered again.
    fn chose(&mut self, session: &str) {
        self.screen = self.screen.take().filter(|screen| screen.reads(session));
        self.report.presence = self.report.presence.max(Presence::Undrawn);
        self.too_large = None;
        self.due = true;
        self.choosing = Some(session.to_owned());
        self.opening = None;
        self.returning = None;
    }

    /// Whether control of its session is to be taken now, as it `stands`:
    /// its user chose it, and it shows the placeholder because it could
    /// not be taken when it was chosen. That is asked once for a choice.
    /// A session that is being taken, is controlled or has ended needs
    /// nothing more, and one that is not connected yet is waited for.
    fn takes_control(&mut self, standing: &Standing) -> bool {
        self.choosing
            .take_if(|chosen| standing.session.as_ref() != Some(chosen));
        let takes = self.choosing.is_some() && standing.view == "placeholder";
        self.choosing.take_if(|_| !standing.waits());
        takes
    }

    /// Whether input of `kind` made on the `show` with the number
    /// `restoration` is for the session it shows.
    fn takes(&self, restoration: u32, kind: Kind) -> bool {
        self.driven().is_some_and(|screen| {
            // A mouse report names cells of the picture, which is at the
            // size the web view has only until that size changes.
            let placed = kind == Kind::Keys || Some(screen.size) == self.report.size;
            placed && screen.takes(restoration, kind)
        })
    }

    /// Whether `pasted` is for the session it shows.
    fn pastes(&self, pasted: &Pasted) -> bool {
        self.driven()
            .is_some_and(|screen| screen.session == pasted.session && screen.is(pasted.restoration))
    }

    /// It has drawn the whole restoration of the `show` with the number
    /// `restoration`. Whether that is the picture it has.
    fn painted(&mut self, restoration: u32) -> bool {
        let screen = self.screen.as_mut();
        let screen = screen.filter(|screen| screen.number == restoration);
        screen.is_some_and(|screen| {
            screen.painted = true;
            // Keys count from this picture now.
            screen.since = None;
            true
        })
    }

    /// Whether it has a picture of `session`: then it is the web view that
    /// typed into it.
    pub(super) fn pictures(&self, session: &str) -> bool {
        let screen = self.screen.as_ref();
        screen.is_some_and(|screen| screen.session == session)
    }

    /// The library said `heard`. Bytes for the session its screen follows
    /// pass the filter and are returned. A superseded restoration ends
    /// what follows its screen, and a new `show` is due. A session that
    /// was too large and writes may fit now.
    fn hears(&mut self, heard: &Heard) -> Option<Vec<u8>> {
        match heard {
            Heard::Bytes(session, bytes) => {
                let selected = self.selected.as_ref() == Some(session);
                let refused = self.too_large.iter_mut();
                refused.for_each(|refused| refused.wrote |= selected);
                let screen = self.screen.as_mut();
                let screen = screen.filter(|screen| screen.follows(session))?;
                Some(screen.filter.pass(bytes))
            }
            Heard::Superseded(session) => {
                self.superseded(session);
                None
            }
            Heard::Unsent(_) | Heard::Unconfirmed(_) => None,
        }
    }

    /// The last restoration of `session` is one no more: what follows a
    /// screen of that session follows it no longer, and when it is the
    /// session selected, a new `show` is due.
    fn superseded(&mut self, session: &String) {
        self.due |= self.selected.as_ref() == Some(session);
        let screen = self.screen.as_mut();
        let screen = screen.filter(|screen| screen.session == *session);
        screen
            .into_iter()
            .for_each(|screen| screen.course = Course::Superseded);
    }

    /// Lets go of a screen that is no picture of how its session `stands`
    /// now: another session is selected, or this web monitor controls it
    /// no longer, or in another control period. A `show` is due then. A
    /// session that was too large is asked for again then too. The screen
    /// of a session that ended or was lost is its history from then on.
    fn keeps(&mut self, standing: &Standing) {
        self.freezes(standing);
        let kept = |screen: &Screen| {
            let selected = standing.session.as_ref() == Some(&screen.session);
            selected && standing.keeps(screen.of)
        };
        let refused = self.too_large.as_ref();
        if refused.is_some_and(|refused| !standing.keeps(refused.of)) {
            self.too_large = None;
            self.due = true;
        }
        if self.screen.as_ref().is_some_and(|screen| !kept(screen)) {
            self.screen = None;
            self.due = true;
        }
    }

    /// The `show` of `restored`, a restoration `of` the session that
    /// `stands` so: the screen is the web view's from now on. It continues
    /// the one before, if there is one: a screen of another session or
    /// control period ([`Self::keeps`]), or of a session chosen again
    /// ([`Self::chose`]), is there no longer.
    fn shows(&mut self, standing: &Standing, of: Of, restored: Restored) -> Show {
        let session = standing.session.clone().unwrap_or_default();
        let (columns, rows) = restored.size;
        let before = self.screen.as_ref();
        let since = before.and_then(Screen::keys_from);
        // No run reaches the last number: none is ever used twice.
        self.numbered = self.numbered.saturating_add(1);
        let mut filter = Filter::default();
        let restoration = filter.pass(&restored.bytes);
        let message = serde_json::json!({
            "type": "show", "restoration": self.numbered, "session": session,
            "columns": columns, "rows": rows,
        });
        self.too_large = None;
        self.screen = Some(Screen {
            session,
            of,
            rested: false,
            size: restored.size,
            number: self.numbered,
            painted: false,
            course: Course::Followed,
            since,
            older_omitted: restored.older_omitted,
            filter,
        });
        Show {
            message: message.to_string(),
            number: self.numbered,
            restoration,
        }
    }

    /// What its `show` is to be of, when one is due and can be made as its
    /// session `stands`: this web monitor controls the session, or it has
    /// history, and the web view reported a size and is not behind. It is
    /// due no longer. One is due again for a session that was too large,
    /// once it wrote something and was left alone for long enough. History
    /// that the web view has a good picture of is not made again.
    fn owed(&mut self, standing: &Standing) -> Option<Of> {
        self.due |= self.too_large.as_mut().is_some_and(TooLarge::passed);
        let ready = self.due && !self.behind && self.report.size.is_some();
        let of = standing.draws().filter(|_| ready)?;
        self.due = false;
        Some(of).filter(|_| !self.reads_on())
    }

    /// The `show` `of` its session as that `restored`, when that is at the
    /// size it reported or is history, which is shown at the size it has. A
    /// restoration of a live session at another size is not shown: the one
    /// that brings the session to its size supersedes it, and the `show` is
    /// due again then. A screen too large for a `show` leaves it with no
    /// picture.
    fn restored(
        &mut self,
        standing: &Standing,
        of: Of,
        restored: Result<Restored, Unrestored>,
    ) -> Option<Show> {
        match restored {
            Ok(restored) if of.fits(restored.size, self.report.size) => {
                Some(self.shows(standing, of, restored))
            }
            Ok(_) | Err(Unrestored::Nothing) => None,
            Err(Unrestored::TooLarge) => {
                self.screen = None;
                self.too_large = Some(TooLarge::new(of));
                None
            }
        }
    }

    /// The `selection` message for a session that `stands` so, when it is
    /// another than the last it was told.
    fn tells(&mut self, standing: &Standing) -> Option<String> {
        let selection = self.selection(standing);
        let changed = selection != self.told;
        changed.then(|| {
            self.told.clone_from(&selection);
            selection
        })
    }

    /// The `selection` message for a session that `stands` so.
    fn selection(&self, standing: &Standing) -> String {
        let (view, message) = match (standing.view, &self.too_large) {
            ("live" | "history", Some(_)) => ("too_large", Some(TOO_LARGE)),
            (view, _) => (view, standing.message.as_deref()),
        };
        let older = self
            .screen
            .as_ref()
            .is_some_and(|screen| screen.older_omitted);
        let [session, control, message] = [
            Value::from(standing.session.as_deref()),
            Value::from(standing.control),
            Value::from(message),
        ];
        format!(
            "{{\"type\":\"selection\",\"session\":{session},\"view\":{},\"control\":{control},\
             \"message\":{message},\"older_omitted\":{older}}}",
            Value::from(view)
        )
    }
}

/// Every web view that said `hello`, by its number.
#[derive(Debug)]
pub(super) struct Viewers<H> {
    /// The most bytes of one restoration.
    pub(super) budget: usize,
    pub(super) views: BTreeMap<Viewing, Viewer<H>>,
    /// The pages whose web views are gone (`resuming`).
    pub(super) gone: Gone<H>,
    /// What they did in this turn with toasts about a session (`looking`).
    pub(super) answered: Vec<Answered>,
    /// The web view that the library fetches a clipboard copy for
    /// (`pulling`).
    pub(super) puller: Option<Puller>,
    /// How each holder stood at the end of the last turn (`activity`).
    pub(super) stood: Vec<Stood<H>>,
}

impl<H: Copy + Eq> Viewers<H> {
    /// No web view yet. A restoration has `budget` bytes at most.
    pub(super) fn new(budget: usize) -> Self {
        Self {
            budget,
            views: BTreeMap::new(),
            gone: Gone::default(),
            answered: Vec::new(),
            puller: None,
            stood: Vec::new(),
        }
    }

    /// One turn of the library's thread: finds room for the web views that
    /// are new (`reserving`), does what the web views asked on
    /// `exchange`, steps the monitor, and leaves there what each web view
    /// is told and draws. A web view that has no picture of its session
    /// any more lets go of it before anyone hears what the sessions said
    /// ([`Self::releases`]).
    pub(super) fn turn<S: Sessions<Holder = H>>(&mut self, sessions: &mut S, exchange: &Exchange) {
        self.reserves(sessions, exchange);
        self.answered.clear();
        for asked in exchange.asked() {
            self.asked(asked, sessions, exchange);
        }
        self.announces(sessions, exchange);
        self.gives_up(sessions);
        sessions.step(self);
        self.come_back(sessions, exchange);
        let views = self
            .views
            .iter()
            .map(|(view, viewer)| (*view, viewer.holder));
        let views = views.collect::<Vec<_>>();
        for (view, holder) in &views {
            self.goes(*view, *holder, sessions);
            self.honours(*view, *holder, sessions);
        }
        self.releases(sessions, exchange);
        for heard in sessions.heard() {
            self.hears(&heard, exchange);
            self.doubted(&heard, sessions);
        }
        for view in views {
            self.settles(view, sessions, exchange);
        }
        self.saved(sessions, exchange);
        self.linked(sessions, exchange);
        self.fetched(sessions, exchange);
        self.tells_toasts(sessions, exchange);
        self.came(exchange);
        self.notes(exchange);
    }

    /// Each web view lets go of a screen that is no picture of how its
    /// session stands now ([`Viewer::keeps`]), and one with no screen is
    /// sent nothing that still waited for it. This is done whenever a
    /// session may have passed from one web view to another, before
    /// anything else is judged or handed on: what the web view that lost
    /// it typed reaches no session, and it is handed no byte more.
    pub(super) fn releases<S: Sessions<Holder = H>>(&mut self, sessions: &S, exchange: &Exchange) {
        for (view, viewer) in &mut self.views {
            let standing = sessions.standing(viewer.holder);
            viewer.selected.clone_from(&standing.session);
            viewer.empty = standing.view == "empty";
            viewer.keeps(&standing);
            if viewer.screen.is_none() {
                exchange.withdraw(*view);
            }
            exchange.copies_of(*view, standing.copied());
        }
    }

    /// What one web view asked. One that is new joins the library's
    /// holders first, and one that is gone parts from them last. One
    /// whose connection was lost is kept while it holds a session, until
    /// it is gone ([`Self::lingers`]).
    fn asked<S: Sessions<Holder = H>>(
        &mut self,
        asked: Asked,
        sessions: &mut S,
        exchange: &Exchange,
    ) {
        let Asked {
            view,
            asks,
            gone,
            away,
        } = asked;
        let joined = self.views.entry(view);
        let holder = joined
            .or_insert_with(|| Viewer::new(sessions.join()))
            .holder;
        for ask in asks {
            self.asks(view, holder, ask, sessions, exchange);
        }
        if gone || (away && !self.lingers(view, holder, sessions)) {
            self.parts(view, holder, sessions, exchange);
        }
    }

    /// Does `ask` of the web view `view`, the library's `holder`.
    pub(super) fn asks<S: Sessions<Holder = H>>(
        &mut self,
        view: Viewing,
        holder: H,
        ask: Ask,
        sessions: &mut S,
        exchange: &Exchange,
    ) {
        match ask {
            Ask::Report(report) => self.reported(view, holder, report, sessions),
            ask @ (Ask::Page(_) | Ask::Opens(_) | Ask::Returns(_)) => {
                self.connects(view, ask, sessions, exchange);
            }
            Ask::Request(request) => {
                let answer = self.requested(view, holder, request, sessions, exchange);
                self.releases(sessions, exchange);
                answer
                    .into_iter()
                    .for_each(|answer| exchange.answer(view, answer));
            }
            ask => self.drives(view, holder, ask, sessions, exchange),
        }
    }

    /// The page of the web view `view` connected, and `ask` is what its
    /// `hello` says of it: which page it is, or the session that it opens
    /// on or comes back to.
    fn connects<S: Sessions<Holder = H>>(
        &mut self,
        view: Viewing,
        ask: Ask,
        sessions: &mut S,
        exchange: &Exchange,
    ) {
        if let Ask::Page(page) = ask {
            self.is(view, page);
        } else if let Ask::Opens(session) = ask {
            self.opens(view, session);
        } else if let Ask::Returns(session) = ask {
            self.returns(view, session, sessions, exchange);
        }
    }

    /// The web view `view`, the library's `holder`, did `ask` with the
    /// screen it shows: its user typed there, it drew some of it, or a toast
    /// is over it. Or its user tapped a notification, and it goes to that
    /// notification's session.
    fn drives<S: Sessions<Holder = H>>(
        &mut self,
        view: Viewing,
        holder: H,
        ask: Ask,
        sessions: &mut S,
        exchange: &Exchange,
    ) {
        if let Ask::Typed(typed) = ask {
            self.typed(view, holder, typed, sessions);
        } else if let Ask::Break(restoration) = ask {
            self.broken(view, holder, restoration, sessions);
        } else if let Ask::Drew(drew) = ask {
            self.drew(view, drew, sessions);
        } else if let Ask::Taps(session) = ask {
            // A choice that nobody waits for an answer to: a session
            // that is not listed is not gone to.
            drop(self.selected(view, holder, &session, sessions));
            self.releases(sessions, exchange);
        } else {
            self.toasts(view, holder, ask, sessions);
        }
    }

    /// The web view `view`, the library's `holder`, made `request`, which
    /// came to this, if it has its answer already.
    fn requested<S: Sessions<Holder = H>>(
        &mut self,
        view: Viewing,
        holder: H,
        request: Request,
        sessions: &mut S,
        exchange: &Exchange,
    ) -> Option<Answer> {
        match request {
            Request::Listed(listed) => self.listed((view, holder), listed, sessions, exchange),
            Request::Paste(pasted) => Some(self.pasted(view, holder, pasted, sessions)),
            shown => Some(self.steers((view, holder), shown, sessions, exchange)),
        }
    }

    /// The same for a `request` that says which session the web view is to
    /// show, or what becomes of the one it shows. The library picks the
    /// session of any that names none.
    fn steers<S: Sessions<Holder = H>>(
        &mut self,
        (view, holder): (Viewing, H),
        request: Request,
        sessions: &mut S,
        exchange: &Exchange,
    ) -> Answer {
        match request {
            Request::Select(session) => self.selected(view, holder, &session, sessions),
            Request::OfSelected(act, session) => {
                self.acts(view, holder, act, &session, sessions, exchange)
            }
            _ => self.jumps(view, holder, sessions, exchange),
        }
    }

    /// The user of the web view `view`, the library's `holder`, made the
    /// request `listed`. A save has no answer yet: the session's daemon
    /// gives it later (`saving`). Nor has a `clipboard_pull`, whose copy or
    /// whose ending comes later (`pulling`).
    fn listed<S: Sessions<Holder = H>>(
        &mut self,
        (view, holder): (Viewing, H),
        listed: Listed,
        sessions: &mut S,
        exchange: &Exchange,
    ) -> Option<Answer> {
        match listed {
            Listed::Pull { id, session } => {
                self.pulls((view, holder), (id, session), sessions, exchange);
                None
            }
            Listed::Delete(delete) => {
                let answer = sessions.delete(holder, delete.clone(), self);
                Self::asked_delete(view, &delete, &answer, exchange);
                Some(answer)
            }
            Listed::Relay(asked) => sessions.link((view, holder), asked, self),
            Listed::Save(save) => {
                sessions.save(holder, save, self);
                None
            }
        }
    }

    /// The acknowledgements of the web view `view` came to `drew`.
    fn drew<S: Sessions<Holder = H>>(&mut self, view: Viewing, drew: Drew, sessions: &mut S) {
        match drew {
            Drew::Whole(restoration) => self.painted(view, restoration, sessions),
            Drew::Again => {
                let viewer = self.views.get_mut(&view);
                viewer.into_iter().for_each(Viewer::caught_up);
            }
        }
    }

    /// The user of the web view `view`, the library's `holder`, typed
    /// `typed`, or the mouse reported it: it goes to the session when the
    /// web view takes it for that.
    fn typed<S: Sessions<Holder = H>>(
        &mut self,
        view: Viewing,
        holder: H,
        typed: Typed,
        sessions: &mut S,
    ) {
        let Typed {
            restoration,
            kind,
            bytes,
        } = typed;
        if self.change(view, |viewer| viewer.takes(restoration, kind)) {
            sessions.typed(holder, kind, bytes, self);
        }
    }

    /// The user of the web view `view`, the library's `holder`, pressed
    /// Ctrl+Break on the `show` with the number `restoration`: it goes to
    /// the session where a key typed there would.
    fn broken<S: Sessions<Holder = H>>(
        &mut self,
        view: Viewing,
        holder: H,
        restoration: u32,
        sessions: &mut S,
    ) {
        if self.change(view, |viewer| viewer.takes(restoration, Kind::Keys)) {
            sessions.breaks(holder, self);
        }
    }

    /// The user of the web view `view`, the library's `holder`, chose
    /// `session`. When the library has it so, what the web view drew is
    /// of no use any more, and control is taken at once where the session
    /// shows the placeholder.
    fn selected<S: Sessions<Holder = H>>(
        &mut self,
        view: Viewing,
        holder: H,
        session: &str,
        sessions: &mut S,
    ) -> Answer {
        let answer = sessions.select(holder, session, self);
        if answer.is_ok() {
            self.has(view, holder, session, sessions);
        }
        answer
    }

    /// The web view `view`, the library's `holder`, has `session` by its
    /// user's choice.
    pub(super) fn has<S: Sessions<Holder = H>>(
        &mut self,
        view: Viewing,
        holder: H,
        session: &str,
        sessions: &mut S,
    ) {
        let chosen = self.views.get_mut(&view);
        chosen.into_iter().for_each(|viewer| viewer.chose(session));
        self.outranks(view, session);
        // How the choice stands is judged now: once it needs nothing more
        // it is over, whatever becomes of the session later in this turn.
        self.honours(view, holder, sessions);
    }

    /// The user of `view` chose `session`, or asked for control of it.
    /// That is the last word on who shows it: the choice of any other web
    /// view that still waited to take that session is over, and so is the
    /// opening of a page that was still to go to it. So no web view takes a
    /// session back by a choice made before another's.
    pub(super) fn outranks(&mut self, view: Viewing, session: &str) {
        let others = self.views.iter_mut().filter(|(other, _)| **other != view);
        for (_, viewer) in others {
            viewer.choosing.take_if(|chosen| chosen == session);
            viewer.opening.take_if(|opening| opening == session);
        }
    }

    /// The user of the web view `view`, the library's `holder`, pasted
    /// `pasted`. It is not available unless it is for the session as the
    /// web view shows it now, and that session takes it.
    fn pasted<S: Sessions<Holder = H>>(
        &mut self,
        view: Viewing,
        holder: H,
        pasted: Pasted,
        sessions: &mut S,
    ) -> Answer {
        if self.change(view, |viewer| viewer.pastes(&pasted)) {
            return sessions.paste(holder, pasted.bytes, self);
        }
        Err(Refusal {
            code: Code::Unavailable,
            text: None,
        })
    }

    /// The web view `view` drew the restoration of the `show` with the
    /// number `restoration` whole. When that is the picture it has, the
    /// library hears at once that its session is seen.
    fn painted<S: Sessions<Holder = H>>(
        &mut self,
        view: Viewing,
        restoration: u32,
        sessions: &mut S,
    ) {
        if self.change(view, |viewer| viewer.painted(restoration)) {
            sessions.seen(self);
        }
    }

    /// What `change` gives for the web view `view`; false for one that
    /// is not there.
    pub(super) fn change(
        &mut self,
        view: Viewing,
        change: impl FnOnce(&mut Viewer<H>) -> bool,
    ) -> bool {
        self.views.get_mut(&view).is_some_and(change)
    }

    /// The web view `view`, the library's `holder`, reports `report`. A
    /// changed size is the session's from now on. When the session is seen
    /// by it and was not before, the library hears that at once: what a
    /// panel pastes as it closes comes right after it (#1398).
    fn reported<S: Sessions<Holder = H>>(
        &mut self,
        view: Viewing,
        holder: H,
        report: Report,
        sessions: &mut S,
    ) {
        let hidden = self.change(view, |viewer| !viewer.seen());
        if self.change(view, |viewer| viewer.reports(report)) {
            sessions.resize(holder, self);
        }
        if !report.visible {
            sessions.toasted(holder, How::Blocked, self);
        }
        if hidden && self.change(view, |viewer| viewer.seen()) {
            sessions.seen(self);
        }
    }

    /// The library said `heard`: each web view whose screen follows that
    /// session is handed what passes of it. One that falls behind by it
    /// is behind from here on, before any input it sends is judged.
    fn hears(&mut self, heard: &Heard, exchange: &Exchange) {
        self.unsent(heard, exchange);
        for (view, viewer) in &mut self.views {
            let passed = viewer.hears(heard);
            if passed.is_some_and(|passed| exchange.live(*view, &passed)) {
                viewer.fell_behind();
            }
        }
    }

    /// When the library said that a session could not take input, the web
    /// view that shows that session is told so: it has a picture of it. One
    /// that selected the session and lost it to another typed none of it.
    fn unsent(&self, heard: &Heard, exchange: &Exchange) {
        let Heard::Unsent(session) = heard else {
            return;
        };
        for (view, viewer) in &self.views {
            if viewer.pictures(session) {
                exchange.discards(*view);
            }
        }
    }

    /// Takes control for the web view `view`, the library's `holder`,
    /// when its user chose a session that could not be taken then and can
    /// be now.
    fn honours<S: Sessions<Holder = H>>(&mut self, view: Viewing, holder: H, sessions: &mut S) {
        let standing = sessions.standing(holder);
        if self.change(view, |viewer| viewer.takes_control(&standing)) {
            sessions.take(holder, self);
        }
    }

    /// Makes the `show` that `view`, the library's `holder`, is due, when
    /// its session can give one at the size it reported, and tells it its
    /// `selection` when that changed.
    fn settles<S: Sessions<Holder = H>>(
        &mut self,
        (view, holder): (Viewing, H),
        sessions: &mut S,
        exchange: &Exchange,
    ) {
        let standing = sessions.standing(holder);
        let budget = self.budget;
        let Some(viewer) = self.views.get_mut(&view) else {
            return;
        };
        if let Some(of) = viewer.owed(&standing) {
            let restored = sessions.restoration(holder, budget);
            let show = viewer.restored(&standing, of, restored);
            show.into_iter().for_each(|show| exchange.show(view, show));
        }
        viewer.rests(view, exchange);
        viewer.stands = Stand::of(&standing);
        if let Some(selection) = viewer.tells(&standing) {
            exchange.select(view, selection);
            // What can run rests on the session and how it stands alone.
            exchange.avails(view, sessions.availability(holder));
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    // WTERM-04 and WTERM-02 of the web monitor acceptance documents, in the
    // crate: what a web view draws and what of its input reaches a session,
    // against a monitor library that the test plays. Each expectation is
    // written from ADR 0012, ADR 0019, the web view protocol's pages for
    // `show`, `selection` and Terminal bytes, and the owner's decision on
    // #1339 that keys typed over a change of size are kept.
    use super::*;
    use crate::showing::{Line, NO_TOAST, Said, tests::VIEWED};
    use serde_json::json;

    pub(in crate::library) const SESSION: &str = "0b7c";
    pub(in crate::library) const OTHER: &str = "0b7d";
    /// The size of [`VIEWED`].
    pub(in crate::library) const SIZE: (u16, u16) = (80, 24);
    pub(in crate::library) const BUDGET: usize = 4096;

    /// The monitor library, as a test plays it.
    #[derive(Default)]
    pub(in crate::library) struct Played {
        /// What is reserved for the web views, and the most that may be.
        /// None is no bound.
        pub(in crate::library) reserved: usize,
        pub(in crate::library) most: Option<usize>,
        pub(in crate::library) joined: u32,
        /// Everything that was asked of it, in order.
        pub(in crate::library) log: Vec<String>,
        pub(in crate::library) stands: BTreeMap<u32, Standing>,
        pub(in crate::library) restores: BTreeMap<u32, Result<Restored, Unrestored>>,
        pub(in crate::library) heard: Vec<Heard>,
        /// The session that needs attention last, if one does.
        pub(in crate::library) needs: Option<String>,
        /// What the next `select` is refused with.
        pub(in crate::library) refuses: Option<Code>,
        /// How the web views presented their sessions each time the library
        /// was told that one of them shows its session now.
        pub(in crate::library) seen: Vec<String>,
        /// The holders whose sessions were seen when the library last heard
        /// how they are presented: only those take a paste, as in the
        /// library, and only while they are seen still.
        framed: Vec<u32>,
        /// How the web views presented their sessions in the last step.
        pub(in crate::library) stepped: String,
        /// How holders stand from each next choice or take on, in turn:
        /// the sessions that pass between web views by it.
        pub(in crate::library) passes: std::collections::VecDeque<Vec<(u32, Standing)>>,
        /// How these holders stand from the next step of the monitor on.
        pub(in crate::library) steps: Vec<(u32, Standing)>,
        /// What the library answers next to saves, each with its holder.
        pub(in crate::library) saved: Vec<(u32, Answer)>,
        /// What [`Sessions::linked`] gives next.
        pub(in crate::library) linked: (Vec<Came>, Vec<Done>),
        /// Whether the monitor still looks for its sessions: it is not
        /// known yet where a page can go.
        pub(in crate::library) looks: bool,
        /// The number of the toast that is for each holder.
        pub(in crate::library) toasts: BTreeMap<u32, u64>,
        /// The holders in whose web views a bell is to ring.
        pub(in crate::library) bells: Vec<u32>,
        /// What the web monitor's clock reads.
        pub(in crate::library) now: Duration,
        /// That toast itself, for every holder that has one.
        pub(in crate::library) said: Option<Toast>,
        /// The snapshot that any holder is given. None is refused for want
        /// of room.
        pub(in crate::library) snapshot: Option<Snapshot>,
        /// What the fetch of a clipboard copy came to, until it is asked
        /// for.
        pub(in crate::library) pulled: Option<Fetched>,
    }

    impl Played {
        pub(in crate::library) fn asked(&mut self) -> Vec<String> {
            std::mem::take(&mut self.log)
        }

        fn frames(&mut self, views: &Viewers<u32>) {
            let seen = views.views.values().filter(|viewer| viewer.seen());
            self.framed = seen.map(|viewer| viewer.holder).collect();
        }

        /// The sessions pass as the test said they do by this choice.
        fn passed(&mut self) {
            let pass = self.passes.pop_front();
            self.stands.extend(pass.unwrap_or_default());
        }
    }

    /// What `views` answer the library for `holder`, as it is when asked.
    pub(in crate::library) fn answered(views: &Viewers<u32>, holder: u32) -> String {
        let mut viewers = views.views.values();
        let viewer = viewers.find(|viewer| viewer.holder == holder).unwrap();
        format!(
            "{:?} {} {:?}",
            viewer.presence(),
            viewer.focused(),
            viewer.size()
        )
    }

    impl Sessions for Played {
        type Holder = u32;

        fn reserve(&mut self, bytes: usize) -> Result<(), usize> {
            let most = self.most.unwrap_or(usize::MAX).max(self.reserved);
            match bytes.saturating_sub(most) {
                0 => {
                    self.reserved = bytes;
                    Ok(())
                }
                _ => Err(bytes - self.most.unwrap_or_default()),
            }
        }

        fn join(&mut self) -> u32 {
            self.joined += 1;
            self.log.push(format!("join {}", self.joined));
            self.joined
        }

        fn part(&mut self, holder: u32) {
            self.log.push(format!("part {holder}"));
            self.passed();
        }

        fn lapse(&mut self, holder: u32) {
            self.log.push(format!("lapse {holder}"));
        }

        fn select(&mut self, holder: u32, session: &str, _: &Viewers<u32>) -> Answer {
            self.log.push(format!("select {holder} {session}"));
            match self.refuses.take() {
                Some(code) => Err(Refusal { code, text: None }),
                None => {
                    self.passed();
                    Ok(())
                }
            }
        }

        fn jump(&mut self, holder: u32, _: &Viewers<u32>) -> Result<String, Refusal> {
            self.log.push(format!("jump {holder}"));
            let session = self.needs.clone().ok_or_else(|| Refusal {
                code: Code::Unavailable,
                text: Some("No sessions need attention".to_owned()),
            })?;
            self.passed();
            Ok(session)
        }

        fn reopen(&mut self, holder: u32, session: &str, _: &Viewers<u32>) -> bool {
            self.log.push(format!("reopen {holder} {session}"));
            if !self.looks {
                self.passed();
            }
            !self.looks
        }

        fn rejoin(&mut self, holder: u32) {
            self.log.push(format!("rejoin {holder}"));
        }

        fn come_back(&mut self, holder: u32, session: &str, _: &Viewers<u32>) -> bool {
            self.log.push(format!("come back {holder} {session}"));
            if !self.looks {
                self.passed();
            }
            !self.looks
        }

        fn take(&mut self, holder: u32, _: &Viewers<u32>) {
            self.log.push(format!("take {holder}"));
            self.passed();
        }

        fn acknowledge(&mut self, holder: u32, views: &Viewers<u32>) {
            let answered = answered(views, holder);
            self.log.push(format!("acknowledge {holder}: {answered}"));
        }

        fn resize(&mut self, holder: u32, views: &Viewers<u32>) {
            self.log
                .push(format!("resize {holder}: {}", answered(views, holder)));
        }

        fn typed(&mut self, holder: u32, kind: Kind, bytes: Vec<u8>, views: &Viewers<u32>) {
            let bytes = String::from_utf8(bytes).unwrap();
            let answered = answered(views, holder);
            self.log
                .push(format!("{kind:?} {holder} {bytes}: {answered}"));
        }

        fn breaks(&mut self, holder: u32, views: &Viewers<u32>) {
            let answered = answered(views, holder);
            self.log.push(format!("Break {holder}: {answered}"));
        }

        fn paste(&mut self, holder: u32, bytes: Vec<u8>, views: &Viewers<u32>) -> Answer {
            let bytes = String::from_utf8(bytes).unwrap();
            self.log.push(format!("paste {holder} {bytes}"));
            let mut viewers = views.views.values();
            let seen = viewers.any(|viewer| viewer.holder == holder && viewer.seen());
            let takes = seen && self.framed.contains(&holder);
            let refuses = (!takes).then_some(Code::Unavailable);
            match self.refuses.take().or(refuses) {
                Some(code) => Err(Refusal { code, text: None }),
                None => Ok(()),
            }
        }

        fn save(&mut self, holder: u32, save: Save, _: &Viewers<u32>) {
            self.log.push(format!("save {holder} {}", save.session));
        }

        fn delete(&mut self, holder: u32, delete: Delete, _: &Viewers<u32>) -> Answer {
            let Delete { session, offer } = delete;
            self.log
                .push(format!("delete {holder} {session} {offer:?}"));
            let refused = self.refuses.take();
            refused.map_or(Ok(()), |code| Err(Refusal { code, text: None }))
        }

        fn saved(&mut self) -> Vec<(u32, Answer)> {
            std::mem::take(&mut self.saved)
        }

        fn link(
            &mut self,
            (_, holder): (Viewing, u32),
            asked: crate::linking::Asked,
            _: &Viewers<u32>,
        ) -> Option<Answer> {
            let paired = matches!(asked.linking, crate::linking::Linking::Pair { .. });
            self.log.push(format!("link {holder} {:?}", asked.linking));
            (!paired).then_some(Ok(()))
        }

        fn linked(&mut self) -> (Vec<Came>, Vec<Done>) {
            std::mem::take(&mut self.linked)
        }

        fn step(&mut self, views: &Viewers<u32>) {
            let presented: Vec<_> = views.views.values().map(Viewer::presence).collect();
            self.stepped = format!("{presented:?}");
            self.frames(views);
            self.stands.extend(std::mem::take(&mut self.steps));
        }

        fn seen(&mut self, views: &Viewers<u32>) {
            let seen: Vec<_> = views.views.values().map(Viewer::presence).collect();
            self.seen.push(format!("{seen:?}"));
            self.frames(views);
        }

        fn heard(&mut self) -> Vec<Heard> {
            std::mem::take(&mut self.heard)
        }

        fn availability(&self, holder: u32) -> String {
            let stands = self.stands.get(&holder);
            format!("{holder} {}", stands.map_or("none", |stands| stands.view))
        }

        fn standing(&self, holder: u32) -> Standing {
            self.stands.get(&holder).cloned().unwrap_or_default()
        }

        fn now(&self) -> Duration {
            self.now
        }

        fn toast(&mut self, holder: u32) -> Option<u64> {
            self.toasts.get(&holder).copied()
        }

        fn toast_said(&self, holder: u32) -> Option<Toast> {
            self.said
                .clone()
                .filter(|_| self.toasts.contains_key(&holder))
        }

        fn toast_message(&self, holder: u32) -> String {
            let toast = self.toasts.get(&holder);
            toast.map_or(NO_TOAST.to_owned(), |toast| format!("toast {toast}"))
        }

        fn toasted(&mut self, holder: u32, how: How, _: &Viewers<u32>) {
            self.log.push(format!("{how:?} {holder}"));
        }

        fn holds(&mut self, holder: u32) {
            self.log.push(format!("holds {holder}"));
        }

        fn bell(&mut self, holder: u32) -> bool {
            let found = self.bells.iter().position(|bell| *bell == holder);
            found.map(|at| self.bells.remove(at)).is_some()
        }

        fn notice(&mut self, holder: u32, text: String, _: &Viewers<u32>) {
            self.log.push(format!("notice {holder} {text}"));
        }

        fn doubts(&mut self, holder: u32, session: &str, _: &Viewers<u32>) {
            self.log.push(format!("doubts {holder} {session}"));
        }

        fn announce(&mut self, holders: &[u32], text: String, _: &Viewers<u32>) {
            self.log.push(format!("announce {holders:?} {text}"));
        }

        /// Says for which session the web view of `holder` has its copy
        /// command, as the library would ask it.
        fn pull(&mut self, holder: u32, session: &str, views: &Viewers<u32>) -> Answer {
            let mut viewers = views.views.values();
            let viewer = viewers.find(|viewer| viewer.holder == holder).unwrap();
            let pulling = viewer.pulling.as_deref().unwrap_or("none");
            self.log.push(format!("pull {holder} {session}: {pulling}"));
            self.refuses
                .take()
                .map_or(Ok(()), |code| Err(Refusal { code, text: None }))
        }

        fn pulled(&mut self) -> Option<Fetched> {
            self.pulled.take()
        }

        fn snapshot(&self, _: u32, limit: usize) -> Result<Snapshot, Refusal> {
            assert_eq!(limit, BUDGET);
            self.snapshot.clone().ok_or(Refusal {
                code: Code::NoRoom,
                text: None,
            })
        }

        fn restoration(&mut self, holder: u32, budget: usize) -> Result<Restored, Unrestored> {
            self.log.push(format!("restoration {holder} {budget}"));
            self.restores
                .get(&holder)
                .cloned()
                .unwrap_or(Err(Unrestored::Nothing))
        }
    }

    /// A web monitor with one web view, which said `hello` as [`VIEWED`].
    pub(in crate::library) struct Shown {
        pub(in crate::library) played: Played,
        pub(in crate::library) views: Viewers<u32>,
        pub(in crate::library) exchange: Exchange,
        pub(in crate::library) line: Line,
    }

    /// A session that this web monitor controls in `period`.
    pub(in crate::library) fn controlled(session: &str, period: Period) -> Standing {
        Standing {
            session: Some(session.to_owned()),
            view: "live",
            control: Some("controlling"),
            message: None,
            period: Some(period),
            restoring: false,
        }
    }

    pub(in crate::library) fn restored(
        size: (u16, u16),
        bytes: &[u8],
    ) -> Result<Restored, Unrestored> {
        Ok(Restored {
            size,
            bytes: bytes.to_vec(),
            older_omitted: false,
        })
    }

    pub(in crate::library) fn keys(restoration: u32, bytes: &str) -> Ask {
        Ask::Typed(Typed {
            restoration,
            kind: Kind::Keys,
            bytes: bytes.as_bytes().to_vec(),
        })
    }

    pub(in crate::library) fn pointer(restoration: u32, bytes: &str) -> Ask {
        Ask::Typed(Typed {
            restoration,
            kind: Kind::Pointer,
            bytes: bytes.as_bytes().to_vec(),
        })
    }

    impl Shown {
        pub(in crate::library) fn new() -> Self {
            let exchange = Exchange::default();
            let line = exchange.line(VIEWED);
            let mut shown = Self {
                played: Played::default(),
                views: Viewers::new(BUDGET),
                exchange,
                line,
            };
            shown.turn();
            assert_eq!(
                shown.played.asked(),
                ["join 1", "resize 1: Undrawn true Some((80, 24))"]
            );
            shown
        }

        pub(in crate::library) fn turn(&mut self) {
            self.views.turn(&mut self.played, &self.exchange);
        }

        /// The web view asks `asks`, and a turn does them. What was asked of
        /// the library by it.
        pub(in crate::library) fn asks(
            &mut self,
            asks: impl IntoIterator<Item = Ask>,
        ) -> Vec<String> {
            asks.into_iter().for_each(|ask| self.line.ask(ask));
            self.turn();
            self.played.asked()
        }

        /// Everything that waits for the web view of its session: each `show`
        /// as its message, and the bytes after it as text.
        pub(in crate::library) fn said(&self) -> Vec<String> {
            let said = std::iter::from_fn(|| self.line.next(usize::MAX));
            said.map(|said| match said {
                Said::Show { message, .. } => message,
                Said::Bytes(bytes) => String::from_utf8(bytes).unwrap(),
            })
            .collect()
        }

        /// The session `session` is controlled in `period` and restores at
        /// `size` to `bytes`.
        pub(in crate::library) fn stands(
            &mut self,
            session: &str,
            period: Period,
            size: (u16, u16),
            bytes: &str,
        ) {
            self.played.stands.insert(1, controlled(session, period));
            self.played
                .restores
                .insert(1, restored(size, bytes.as_bytes()));
        }

        /// The web view chose [`SESSION`], which is controlled and restored at
        /// its size, and it was sent the `show` with the number 1.
        pub(in crate::library) fn selected() -> Self {
            let mut shown = Self::new();
            assert_eq!(
                shown.asks([Ask::Request(Request::Select(SESSION.to_owned()))]),
                ["select 1 0b7c"]
            );
            assert_eq!(shown.line.answer(), Some(Ok(())));
            shown.stands(SESSION, (1, 1), SIZE, "restored");
            shown.turn();
            assert_eq!(shown.played.asked(), [format!("restoration 1 {BUDGET}")]);
            assert_eq!(
                shown.said(),
                [show(1, SESSION, SIZE), "restored".to_owned()]
            );
            shown
        }

        /// The same, and the web view drew the restoration whole.
        pub(in crate::library) fn painted() -> Self {
            let mut shown = Self::selected();
            assert_eq!(shown.asks([Ask::Drew(Drew::Whole(1))]), [""; 0]);
            // The library heard at once that the session is seen.
            assert_eq!(std::mem::take(&mut shown.played.seen), ["[Viewed]"]);
            shown
        }

        /// The size the web view reports changes to `size`.
        pub(in crate::library) fn resizes(&mut self, size: (u16, u16)) -> Vec<String> {
            let report = Report {
                size: Some(size),
                ..VIEWED
            };
            self.asks([Ask::Report(report)])
        }

        /// The library says that the last restoration of `session` is one no
        /// more, and a turn hears it.
        pub(in crate::library) fn superseded(&mut self, session: &str) -> Vec<String> {
            self.played
                .heard
                .push(Heard::Superseded(session.to_owned()));
            self.turn();
            self.played.asked()
        }

        /// Its session writes a byte more than may wait for the web view.
        pub(in crate::library) fn falls_behind(&mut self) {
            let bytes = vec![b'x'; (1 << 20) + 1];
            self.played
                .heard
                .push(Heard::Bytes(SESSION.to_owned(), bytes));
            self.turn();
        }

        /// It draws again after that.
        pub(in crate::library) fn draws_again(&mut self) {
            self.line.resumes();
            self.turn();
            self.played.asked();
        }

        pub(in crate::library) fn presence(&self) -> Presence {
            self.views.views.values().next().unwrap().presence()
        }
    }

    /// The `show` message of the protocol.
    pub(in crate::library) fn show(
        restoration: u32,
        session: &str,
        (columns, rows): (u16, u16),
    ) -> String {
        let show = json!({
            "type": "show", "restoration": restoration, "session": session,
            "columns": columns, "rows": rows,
        });
        show.to_string()
    }

    pub(in crate::library) fn selection(line: &Line) -> Value {
        serde_json::from_str(&line.selection()).unwrap()
    }

    /// A session that is chosen is shown once this web monitor controls it,
    /// at exactly the size its web view reported: a restoration at another
    /// size is not shown, and the one that supersedes it is. The restoration
    /// is asked for with the budget of a `show`.
    #[test]
    fn wterm_04_a_show_is_at_exactly_the_reported_size() {
        let mut shown = Shown::new();
        assert_eq!(
            shown.asks([Ask::Request(Request::Select(SESSION.to_owned()))]),
            ["select 1 0b7c"]
        );
        // Chosen, and not controlled yet: nothing is restored.
        let mut acquiring = controlled(SESSION, (1, 1));
        (acquiring.control, acquiring.period) = (Some("acquiring"), None);
        shown.played.stands.insert(1, acquiring);
        shown.turn();
        assert_eq!(shown.played.asked(), [""; 0]);
        assert_eq!(selection(&shown.line)["control"], "acquiring");
        // Controlled at the size it had before.
        shown.stands(SESSION, (1, 1), (132, 43), "wide");
        shown.turn();
        assert_eq!(shown.played.asked(), [format!("restoration 1 {BUDGET}")]);
        assert_eq!(shown.said(), [""; 0], "another size than was reported");
        shown.turn();
        assert_eq!(shown.played.asked(), [""; 0], "it is asked for once");
        for near in [(80, 25), (81, 24)] {
            shown.played.restores.insert(1, restored(near, b"near"));
            assert_eq!(shown.superseded(SESSION).len(), 1);
            assert_eq!(shown.said(), [""; 0], "{near:?}");
        }
        shown.played.restores.insert(1, restored(SIZE, b"fits"));
        assert_eq!(shown.superseded(SESSION).len(), 1);
        assert_eq!(shown.said(), [show(1, SESSION, SIZE), "fits".to_owned()]);
        assert_eq!(selection(&shown.line)["control"], "controlling");
        shown.turn();
        assert_eq!(shown.played.asked(), [""; 0], "one show");
        assert_eq!(shown.said(), [""; 0]);
    }

    /// A web view that reported no size is shown nothing.
    #[test]
    fn wterm_04_a_web_view_without_a_size_is_shown_nothing() {
        let mut shown = Shown::selected();
        let hidden = Report {
            size: None,
            ..VIEWED
        };
        assert_eq!(
            shown.asks([Ask::Report(hidden)]).len(),
            1,
            "the library hears of it"
        );
        assert_eq!(shown.superseded(SESSION), [""; 0]);
        assert_eq!(shown.said(), [""; 0]);
        // Once it has one again, it is shown its session.
        assert_eq!(shown.resizes(SIZE).len(), 2);
        assert_eq!(
            shown.said(),
            [show(2, SESSION, SIZE), "restored".to_owned()]
        );
    }

    /// Until a web view has drawn its restoration whole, its session is
    /// undrawn for the library, and nothing it sends reaches the session.
    /// After that its report is what the library is answered, and input for
    /// the `show` it drew is handed on. Input for any other number is dropped.
    #[test]
    fn wterm_04_input_is_dropped_until_the_restoration_is_drawn_whole() {
        let mut shown = Shown::selected();
        assert_eq!(shown.presence(), Presence::Undrawn);
        assert_eq!(shown.asks([keys(1, "early"), pointer(1, "early")]), [""; 0]);
        // A `show` it was never sent is none it drew.
        assert_eq!(
            shown.asks([Ask::Drew(Drew::Whole(2)), keys(1, "a"), keys(2, "a")]),
            [""; 0]
        );
        assert_eq!(shown.presence(), Presence::Undrawn);
        assert_eq!(shown.played.seen, [""; 0], "nothing became whole");
        let asked = shown.asks([Ask::Drew(Drew::Whole(1)), keys(1, "ls"), pointer(1, "M")]);
        let answered = "Viewed true Some((80, 24))";
        assert_eq!(
            asked,
            [
                format!("Keys 1 ls: {answered}"),
                format!("Pointer 1 M: {answered}")
            ]
        );
        assert_eq!(
            shown.asks([keys(0, "a"), pointer(0, "a"), pointer(2, "a")]),
            [""; 0]
        );
        assert_eq!(shown.asks([keys(2, "a")]), [""; 0]);

        // What it reports is what the library is answered from then on.
        let glanced = Report {
            presence: Presence::Glanced,
            focused: false,
            ..VIEWED
        };
        shown.asks([Ask::Report(glanced)]);
        let asked = shown.asks([keys(1, "x")]);
        assert_eq!(asked, ["Keys 1 x: Glanced false Some((80, 24))"]);
    }

    /// A change of size restores the session again within its control period.
    /// Keys typed on the picture before it, or on the new one before it is
    /// drawn, are handed to the library, for which the session is seen and
    /// not viewed until the new picture is whole. A mouse report made on
    /// either is dropped until then. The same holds over a second change.
    #[test]
    fn wterm_04_keys_typed_over_a_change_of_size_are_kept_and_mouse_reports_are_not() {
        let mut shown = Shown::painted();
        let asked = shown.resizes((100, 30));
        assert_eq!(asked[0], "resize 1: Viewed true Some((100, 30))");
        assert_eq!(asked.len(), 2, "and the restoration, still at the old size");
        assert_eq!(shown.said(), [""; 0]);
        // The picture is whole and its size is old: keys are still for it.
        // A mouse report is for no cell of the size the web view has now.
        let asked = shown.asks([keys(1, "a"), pointer(1, "M")]);
        assert_eq!(asked, ["Keys 1 a: Viewed true Some((100, 30))"]);

        shown.stands(SESSION, (1, 1), (100, 30), "resized");
        assert_eq!(shown.superseded(SESSION).len(), 1);
        assert_eq!(
            shown.said(),
            [show(2, SESSION, (100, 30)), "resized".to_owned()]
        );
        assert_eq!(shown.presence(), Presence::Glanced);
        let asked = shown.asks([keys(1, "b"), keys(2, "c"), pointer(1, "M"), pointer(2, "M")]);
        let answered = "Glanced true Some((100, 30))";
        assert_eq!(
            asked,
            [
                format!("Keys 1 b: {answered}"),
                format!("Keys 1 c: {answered}")
            ]
        );
        assert_eq!(shown.asks([keys(0, "z"), keys(3, "z")]), [""; 0]);

        // A second change before the first was drawn.
        shown.resizes((90, 20));
        shown.stands(SESSION, (1, 1), (90, 20), "again");
        shown.superseded(SESSION);
        assert_eq!(
            shown.said(),
            [show(3, SESSION, (90, 20)), "again".to_owned()]
        );
        assert_eq!(shown.presence(), Presence::Glanced);
        let asked = shown.asks([keys(1, "d"), keys(2, "e"), keys(3, "f"), pointer(3, "M")]);
        assert_eq!(asked.len(), 3, "{asked:?}");
        assert_eq!(shown.played.seen, [""; 0]);
        // The one before is drawn too late to count.
        assert_eq!(
            shown.asks([Ask::Drew(Drew::Whole(2)), pointer(2, "M"), pointer(3, "M")]),
            [""; 0]
        );
        assert_eq!(shown.presence(), Presence::Glanced);

        // Drawn whole: viewed again, and what was typed before it is old.
        let asked = shown.asks([
            Ask::Drew(Drew::Whole(3)),
            pointer(3, "M"),
            keys(3, "g"),
            keys(2, "h"),
        ]);
        let answered = "Viewed true Some((90, 20))";
        assert_eq!(
            asked,
            [
                format!("Pointer 1 M: {answered}"),
                format!("Keys 1 g: {answered}")
            ]
        );
    }

    /// WTERM-05: a paste reaches the session that the web view shows, made on
    /// the picture of it as it is now, and its answer is the library's. Any
    /// other is refused and reaches nothing: before the picture is whole, for
    /// another picture or another session, over a change of size, and while
    /// the web view is behind.
    #[test]
    fn wterm_05_a_paste_is_for_the_session_as_it_is_shown_or_is_refused() {
        let paste = |session: &str, restoration| {
            Ask::Request(Request::Paste(Pasted {
                session: session.to_owned(),
                restoration,
                bytes: b"text".to_vec(),
            }))
        };
        let unavailable = || {
            let (code, text) = (Code::Unavailable, None);
            Some(Err(Refusal { code, text }))
        };
        let mut shown = Shown::new();
        assert_eq!(shown.asks([paste(SESSION, 0)]), [""; 0]);
        assert_eq!(shown.line.answer(), unavailable(), "it shows none");
        let mut shown = Shown::selected();
        assert_eq!(shown.asks([paste(SESSION, 1)]), [""; 0]);
        assert_eq!(shown.line.answer(), unavailable(), "not drawn yet");
        let mut shown = Shown::painted();
        assert_eq!(shown.asks([paste(SESSION, 1)]), ["paste 1 text"]);
        assert_eq!(shown.line.answer(), Some(Ok(())));
        shown.played.refuses = Some(Code::Unavailable);
        assert_eq!(shown.asks([paste(SESSION, 1)]), ["paste 1 text"]);
        assert_eq!(shown.line.answer(), unavailable(), "the library's answer");
        for wrong in [paste(SESSION, 0), paste(SESSION, 2), paste(OTHER, 1)] {
            assert_eq!(shown.asks([wrong]), [""; 0]);
            assert_eq!(shown.line.answer(), unavailable());
        }
        // The size alone is reported anew: the picture is still the session's.
        shown.resizes((100, 30));
        assert_eq!(shown.asks([paste(SESSION, 1)])[0], "paste 1 text");
        assert_eq!(shown.line.answer(), Some(Ok(())));
        shown.stands(SESSION, (1, 1), (100, 30), "resized");
        shown.superseded(SESSION);
        for restoration in [1, 2] {
            assert_eq!(shown.asks([paste(SESSION, restoration)]), [""; 0]);
            assert_eq!(shown.line.answer(), unavailable());
        }
        assert_eq!(
            shown.asks([Ask::Drew(Drew::Whole(2)), paste(SESSION, 2)]),
            ["paste 1 text"]
        );
        assert_eq!(shown.line.answer(), Some(Ok(())));
        shown.said();
        shown.falls_behind();
        assert_eq!(shown.asks([paste(SESSION, 2)]), [""; 0]);
        assert_eq!(shown.line.answer(), unavailable(), "it is behind");
    }

    /// The paste of `text` into [`SESSION`], made on the `show` 1.
    fn pasted() -> Ask {
        Ask::Request(Request::Paste(Pasted {
            session: SESSION.to_owned(),
            restoration: 1,
            bytes: b"text".to_vec(),
        }))
    }

    fn presented(presence: Presence) -> Ask {
        Ask::Report(Report { presence, ..VIEWED })
    }

    /// WUI-11 (#1398): what a panel inserts as it closes comes right after
    /// the report that nothing covers the session any more. The library
    /// hears of that report first, so it takes the paste, and a key.
    #[test]
    fn wui_11_a_paste_right_after_a_panel_closed_is_taken() {
        for uncovered in [Presence::Viewed, Presence::Glanced] {
            let mut shown = Shown::painted();
            shown.asks([presented(Presence::Covered)]);
            assert_eq!(shown.played.seen, [""; 0], "it is covered");
            assert_eq!(
                shown.asks([presented(uncovered), pasted(), keys(1, "k")]),
                [
                    "paste 1 text".to_owned(),
                    format!("Keys 1 k: {uncovered:?} true Some((80, 24))")
                ]
            );
            assert_eq!(shown.line.answer(), Some(Ok(())));
            assert_eq!(shown.played.seen, [format!("[{uncovered:?}]")]);
        }
    }

    /// A paste right after a report that covers the session, or while it
    /// stays covered, is refused.
    #[test]
    fn wui_11_a_paste_into_a_session_that_is_covered_is_refused() {
        let mut shown = Shown::painted();
        for _ in 0..2 {
            shown.asks([presented(Presence::Covered), pasted()]);
            let (code, text) = (Code::Unavailable, None);
            assert_eq!(shown.line.answer(), Some(Err(Refusal { code, text })));
        }
        assert_eq!(shown.played.seen, [""; 0]);
    }

    /// The library is told only of a session that comes to be seen by the
    /// report: not of one that was seen before it, nor of one whose picture
    /// is not whole.
    #[test]
    fn wui_11_a_report_that_uncovers_nothing_does_not_say_that_a_session_is_seen() {
        let mut shown = Shown::painted();
        shown.asks([presented(Presence::Viewed)]);
        shown.asks([presented(Presence::Glanced)]);
        shown.asks([presented(Presence::Viewed)]);
        assert_eq!(shown.played.seen, [""; 0], "it was seen before");
        let mut shown = Shown::selected();
        shown.asks([presented(Presence::Covered)]);
        shown.asks([presented(Presence::Viewed)]);
        assert_eq!(shown.played.seen, [""; 0], "it has no whole picture");
    }

    /// A web view that covers its session reports so over a change of size
    /// too: what it is seen as is never more than it reported.
    #[test]
    fn wterm_04_a_change_of_size_never_shows_more_than_was_reported() {
        let mut shown = Shown::painted();
        let covered = Report {
            presence: Presence::Covered,
            size: Some((100, 30)),
            ..VIEWED
        };
        shown.asks([Ask::Report(covered)]);
        shown.stands(SESSION, (1, 1), (100, 30), "resized");
        shown.superseded(SESSION);
        assert_eq!(shown.said().len(), 2);
        assert_eq!(shown.presence(), Presence::Covered);
    }

    /// WSEL-07 (H12, #1137): a session chosen in a panel is not covered by
    /// that panel from the choice on, so what the choice acknowledges waits
    /// for the picture. A panel that covers the session after the choice
    /// covers it, drawn or not.
    #[test]
    fn wsel_07_a_choice_made_in_a_panel_is_not_covered_by_it() {
        let covered = Report {
            presence: Presence::Covered,
            ..VIEWED
        };
        let mut shown = Shown::painted();
        shown.asks([Ask::Report(covered)]);
        assert_eq!(shown.presence(), Presence::Covered);
        shown.played.stands.insert(1, controlled(OTHER, (1, 1)));
        shown.asks([Ask::Request(Request::Select(OTHER.to_owned()))]);
        assert_eq!(shown.presence(), Presence::Undrawn);
        shown.asks([Ask::Report(covered)]);
        assert_eq!(shown.presence(), Presence::Covered, "it covers it again");
        shown.asks([Ask::Report(VIEWED)]);
        assert_eq!(shown.presence(), Presence::Undrawn, "it has no picture");
    }

    /// Keys count from a picture that was drawn whole. Over a change of size
    /// that began before the first picture was drawn, nothing is kept.
    #[test]
    fn wterm_04_nothing_is_kept_over_a_change_of_size_of_a_picture_that_was_never_whole() {
        let mut shown = Shown::selected();
        shown.resizes((100, 30));
        shown.stands(SESSION, (1, 1), (100, 30), "resized");
        shown.superseded(SESSION);
        assert_eq!(shown.said()[0], show(2, SESSION, (100, 30)));
        assert_eq!(shown.presence(), Presence::Undrawn);
        assert_eq!(
            shown.asks([keys(1, "a"), keys(2, "b"), pointer(2, "M")]),
            [""; 0]
        );
        assert_eq!(
            shown.asks([Ask::Drew(Drew::Whole(2)), keys(1, "a")]),
            [""; 0]
        );
        assert_eq!(shown.asks([keys(2, "b")]).len(), 1);
    }

    /// WTERM-09: a web view that had too little room for its session, and has
    /// the room of before again, continues its picture as over any change of
    /// size. Keys typed there from then on reach the session, on the
    /// picture of before and on the new one until it is drawn, and a mouse
    /// report made meanwhile does not.
    #[test]
    fn wterm_09_keys_typed_once_there_is_room_again_are_kept() {
        let mut shown = Shown::painted();
        let none = Report {
            size: None,
            presence: Presence::Covered,
            ..VIEWED
        };
        assert_eq!(shown.asks([Ask::Report(none)]).len(), 1);
        assert_eq!(shown.presence(), Presence::Covered);
        shown.resizes(SIZE);
        assert_eq!(shown.said()[0], show(2, SESSION, SIZE));
        assert_eq!(shown.presence(), Presence::Glanced);
        let asked = shown.asks([keys(1, "a"), keys(2, "b"), pointer(1, "M"), pointer(2, "M")]);
        let answered = "Glanced true Some((80, 24))";
        assert_eq!(
            asked,
            [
                format!("Keys 1 a: {answered}"),
                format!("Keys 1 b: {answered}")
            ]
        );
    }

    /// The daemon restores a session again, at the size it has and in the
    /// control period it is in, when this web monitor fell behind its output
    /// (ADR 0027, #2548). Keys typed on the picture before, or on the new one
    /// until it is drawn, reach the session, also when the web view was behind
    /// too. A mouse report and a paste do not. Once the new picture is drawn,
    /// what was typed on the one before is dropped as ever.
    #[test]
    fn wterm_04_keys_typed_as_the_session_is_restored_at_its_size_are_kept() {
        for behind in [false, true] {
            let mut shown = Shown::painted();
            if behind {
                shown.falls_behind();
            }
            shown.superseded(SESSION);
            shown.draws_again();
            assert_eq!(shown.said()[0], show(2, SESSION, SIZE));
            assert_eq!(shown.presence(), Presence::Glanced);
            let pasted = Ask::Request(Request::Paste(Pasted {
                session: SESSION.to_owned(),
                restoration: 1,
                bytes: b"pasted".to_vec(),
            }));
            let asked = shown.asks([keys(1, "a"), keys(2, "b"), pointer(1, "M"), pointer(2, "M")]);
            let answered = "Glanced true Some((80, 24))";
            assert_eq!(
                asked,
                [
                    format!("Keys 1 a: {answered}"),
                    format!("Keys 1 b: {answered}")
                ],
                "behind: {behind}"
            );
            assert_eq!(shown.asks([pasted]), [""; 0]);
            let drawn = shown.asks([Ask::Drew(Drew::Whole(2)), keys(1, "old")]);
            assert_eq!(drawn, [""; 0]);
            assert_eq!(shown.presence(), Presence::Viewed);
            assert_eq!(shown.asks([keys(2, "c")]).len(), 1);
        }
    }

    /// WTERM-04 (#2373): Ctrl+Break goes where a key pressed at the same
    /// place goes, and stands between the keys around it: on the picture as
    /// it is, over a new `show` of the same control period, and while the
    /// web view is behind. On a picture that was never drawn, of another
    /// session or of no `show` at all, it is dropped, and does not come
    /// once the new picture is drawn.
    #[test]
    fn wterm_04_ctrl_break_goes_where_the_keys_around_it_go() {
        let around = |restoration| {
            let stop = Ask::Break(restoration);
            [keys(restoration, "a"), stop, keys(restoration, "b")]
        };
        let went = |shown: &mut Shown, restoration, why: &str| {
            let asked = shown.asks(around(restoration));
            let begin = asked.iter().map(|asked| asked.split(':').next().unwrap());
            let begin: Vec<_> = begin.collect();
            assert_eq!(begin, ["Keys 1 a", "Break 1", "Keys 1 b"], "{why}");
        };
        let mut shown = Shown::painted();
        went(&mut shown, 1, "as it is shown");
        assert_eq!(shown.asks(around(0)), [""; 0], "no such show");
        shown.falls_behind();
        went(&mut shown, 1, "behind");
        shown.draws_again();
        went(&mut shown, 1, "over a new show");
        went(&mut shown, 2, "on a new show");
        assert_eq!(shown.asks([Ask::Drew(Drew::Whole(2))]), [""; 0]);
        assert_eq!(shown.asks(around(1)), [""; 0], "an older show");
        went(&mut shown, 2, "drawn again");

        let mut shown = Shown::selected();
        assert_eq!(shown.asks(around(1)), [""; 0], "never drawn");
        assert_eq!(shown.asks([Ask::Drew(Drew::Whole(1))]), [""; 0]);

        let mut shown = Shown::painted();
        shown.stands(SESSION, (1, 2), SIZE, "taken again");
        shown.turn();
        shown.played.asked();
        assert_eq!(shown.asks(around(1)), [""; 0], "another period");
        assert_eq!(shown.asks(around(2)), [""; 0], "not drawn yet");
    }

    /// What begins anew: a `show` of another session, or of the same session
    /// in another control period. Its number is higher, and input for any
    /// `show` before it is dropped, before and after the new one is drawn.
    #[test]
    fn wterm_04_input_for_an_older_restoration_reaches_no_session() {
        type Change = fn(&mut Shown);
        let changes: [(&str, &str, Change); 3] = [
            ("a switch", OTHER, |shown| {
                let mut acquiring = controlled(OTHER, (1, 1));
                (acquiring.control, acquiring.period) = (Some("acquiring"), None);
                shown.played.stands.insert(1, acquiring);
                assert_eq!(
                    shown.asks([Ask::Request(Request::Select(OTHER.to_owned()))]),
                    ["select 1 0b7d"]
                );
                assert_eq!(shown.presence(), Presence::Undrawn, "from the choice on");
                assert_eq!(shown.asks([keys(1, "old")]), [""; 0]);
                shown.stands(OTHER, (1, 1), (100, 30), "other");
                shown.resizes((100, 30));
            }),
            ("another control period", SESSION, |shown| {
                shown.resizes((100, 30));
                shown.stands(SESSION, (1, 2), (100, 30), "taken again");
                shown.turn();
            }),
            ("another generation", SESSION, |shown| {
                shown.resizes((100, 30));
                shown.stands(SESSION, (2, 1), (100, 30), "taken again");
                shown.turn();
            }),
        ];
        for (why, session, change) in changes {
            let mut shown = Shown::painted();
            change(&mut shown);
            shown.played.asked();
            let said = shown.said();
            assert_eq!(said[0], show(2, session, (100, 30)), "{why}");
            assert_eq!(shown.presence(), Presence::Undrawn, "{why}");
            assert_eq!(
                shown.asks([keys(1, "old"), pointer(1, "M"), keys(2, "early")]),
                [""; 0]
            );
            let asked = shown.asks([Ask::Drew(Drew::Whole(2)), keys(1, "old"), pointer(1, "M")]);
            assert_eq!(asked, [""; 0], "{why}");
            assert_eq!(shown.asks([keys(2, "new")]).len(), 1, "{why}");
        }
    }

    /// WLIM-07 and WTERM-04 (M18, and the owner's decision of 2026-12-24
    /// that keys reach a session while its web view is behind): when more
    /// waits for a web view than may, what it drew is a picture of the past.
    /// From that turn on the session is not viewed and takes no mouse
    /// report. Keys typed on a picture that was drawn whole reach it at
    /// once, while the web view is behind and until its new `show` is
    /// drawn. It is shown nothing, also when its size or its restoration
    /// changes, until it draws again. Then it has one new `show`, and
    /// nothing of what was dropped.
    #[test]
    fn wlim_07_a_web_view_that_is_behind_still_takes_keys_and_has_one_new_show() {
        let mut shown = Shown::painted();
        let bytes = |bytes: Vec<u8>| Heard::Bytes(SESSION.to_owned(), bytes);
        shown.played.heard.push(bytes(vec![b'a'; 1 << 20]));
        shown.turn();
        assert_eq!(shown.presence(), Presence::Viewed, "1 MiB may wait");
        assert_eq!(shown.asks([keys(1, "a")]).len(), 1);
        shown.played.heard.push(bytes(b"b".to_vec()));
        shown.turn();
        assert_eq!(shown.presence(), Presence::Glanced);
        let told = shown.line.selection();
        let asked = shown.asks([
            keys(1, "x"),
            pointer(1, "M"),
            Ask::Drew(Drew::Whole(1)),
            pointer(1, "M"),
            keys(1, "\u{3}"),
        ]);
        let answered = "Glanced true Some((80, 24))";
        assert_eq!(
            asked,
            [
                format!("Keys 1 x: {answered}"),
                format!("Keys 1 \u{3}: {answered}")
            ]
        );
        shown.played.heard.push(bytes(b"more".to_vec()));
        shown.stands(SESSION, (1, 1), (100, 30), "fresh");
        shown.resizes((100, 30));
        assert_eq!(shown.superseded(SESSION), [""; 0]);
        assert_eq!(shown.said(), [""; 0], "nothing is shown while it is behind");
        assert_eq!(shown.line.selection(), told);

        shown.line.resumes();
        shown.turn();
        assert_eq!(shown.played.asked(), [format!("restoration 1 {BUDGET}")]);
        let fresh = [show(2, SESSION, (100, 30)), "fresh".to_owned()];
        assert_eq!(shown.said(), fresh);
        shown.turn();
        assert_eq!(shown.said(), [""; 0], "one show");
        assert_eq!(shown.presence(), Presence::Glanced);
        let early = shown.asks([keys(1, "x"), pointer(2, "M"), keys(2, "early")]);
        assert_eq!(early.len(), 2, "{early:?}");
        assert_eq!(
            shown.asks([Ask::Drew(Drew::Whole(2)), keys(1, "x")]),
            [""; 0]
        );
        assert_eq!(shown.presence(), Presence::Viewed);
        assert_eq!(shown.asks([keys(2, "new")]).len(), 1);
        shown.played.heard.push(bytes(b"live".to_vec()));
        shown.turn();
        assert_eq!(shown.said(), ["live"], "it follows again");
    }

    /// Falling behind keeps no key of what does not take them: a picture
    /// that was never drawn whole, and a session that was let go meanwhile.
    /// At the size it had, its new `show` is the same session's too.
    #[test]
    fn wlim_07_keys_while_behind_are_for_the_session_that_was_seen() {
        let mut shown = Shown::selected();
        shown.falls_behind();
        assert_eq!(shown.presence(), Presence::Undrawn);
        assert_eq!(shown.asks([keys(1, "x")]), [""; 0], "never drawn whole");
        shown.draws_again();
        assert_eq!(shown.asks([keys(1, "x"), keys(2, "x")]), [""; 0]);

        let mut shown = Shown::painted();
        shown.falls_behind();
        shown.draws_again();
        assert_eq!(shown.said()[0], show(2, SESSION, SIZE));
        assert_eq!(shown.asks([keys(1, "x"), keys(2, "y")]).len(), 2);

        let mut shown = Shown::painted();
        shown.falls_behind();
        shown.stands(SESSION, (1, 2), SIZE, "taken again");
        shown.turn();
        assert_eq!(shown.presence(), Presence::Undrawn);
        assert_eq!(shown.asks([keys(1, "x")]), [""; 0], "another period");
        shown.draws_again();
        assert_eq!(shown.asks([keys(1, "x"), keys(2, "x")]), [""; 0]);
    }

    /// A session that this web monitor controls no longer is drawn no longer:
    /// its input is dropped at once, and when it is controlled again it is
    /// shown anew.
    #[test]
    fn wterm_04_a_session_that_is_not_controlled_takes_nothing() {
        let mut shown = Shown::painted();
        let mut taken = controlled(SESSION, (1, 1));
        (taken.view, taken.control, taken.period) = ("placeholder", Some("not_controlling"), None);
        shown.played.stands.insert(1, taken);
        assert_eq!(shown.asks([]), [""; 0]);
        assert_eq!(shown.presence(), Presence::Undrawn);
        assert_eq!(shown.asks([keys(1, "a"), pointer(1, "M")]), [""; 0]);
        assert_eq!(selection(&shown.line)["view"], "placeholder");
        shown.stands(SESSION, (1, 1), SIZE, "back");
        shown.turn();
        assert_eq!(shown.said(), [show(2, SESSION, SIZE), "back".to_owned()]);

        // While the session it controls is restored again, the picture stays.
        let mut shown = Shown::painted();
        let mut restoring = controlled(SESSION, (1, 1));
        (restoring.control, restoring.period, restoring.restoring) =
            (Some("restoring"), None, true);
        shown.played.stands.insert(1, restoring.clone());
        assert_eq!(shown.asks([keys(1, "a")]).len(), 1);
        assert_eq!(shown.said(), [""; 0]);
        // Another session's restoring keeps nothing of this one.
        restoring.session = Some(OTHER.to_owned());
        shown.played.stands.insert(1, restoring);
        shown.turn();
        assert_eq!(shown.asks([keys(1, "a")]), [""; 0]);
    }

    /// A restoration and the bytes after it pass the browser filter, which
    /// reads them as one stream from the restoration on. A web view gets the
    /// bytes of the session it drew a `show` of, until that restoration is
    /// superseded, and none of another session.
    #[test]
    fn wterm_02_everything_a_web_view_draws_passed_the_filter() {
        let mut shown = Shown::new();
        shown.asks([Ask::Request(Request::Select(SESSION.to_owned()))]);
        // Bytes that come before any `show` are not for the web view.
        shown
            .played
            .heard
            .push(Heard::Bytes(SESSION.to_owned(), b"before".to_vec()));
        shown.stands(SESSION, (1, 1), SIZE, "a\u{1b}]0;title\u{7}b\u{1b}]52;c;");
        shown.turn();
        assert_eq!(shown.said(), [show(1, SESSION, SIZE), "ab".to_owned()]);
        shown.played.asked();
        // The string that the restoration left open goes on.
        let live = |session: &str, bytes: &str| Heard::Bytes(session.to_owned(), bytes.into());
        shown
            .played
            .heard
            .push(live(SESSION, "secret\u{7}c\u{9b}d"));
        shown.played.heard.push(live(OTHER, "other"));
        shown.played.heard.push(live(SESSION, "\u{1b}"));
        shown
            .played
            .heard
            .push(live(SESSION, "]0;t\u{1b}\\e\u{1b}[m"));
        shown.turn();
        assert_eq!(shown.said().concat(), "cde\u{1b}[m");

        // After the restoration was superseded nothing follows it, and the
        // next `show` begins the stream anew.
        shown.played.heard.push(live(SESSION, "\u{1b}]0;open"));
        shown.played.heard.push(Heard::Superseded(OTHER.to_owned()));
        shown.played.heard.push(live(SESSION, "\u{7}f"));
        shown.turn();
        assert_eq!(shown.said(), ["f"]);
        assert_eq!(
            shown.played.asked(),
            [""; 0],
            "another session's is not its own"
        );
        shown
            .played
            .heard
            .push(Heard::Superseded(SESSION.to_owned()));
        shown.played.heard.push(live(SESSION, "late"));
        shown.turn();
        assert_eq!(shown.said(), [show(2, SESSION, SIZE), "ab".to_owned()]);
        shown.played.heard.push(live(SESSION, "g"));
        shown.turn();
        assert_eq!(shown.said(), [""; 0], "the restoration left a string open");
    }

    /// WTERM-06 (M23): the web view of a session that could not take some of
    /// its input is told so, and no other is.
    #[test]
    fn wterm_06_the_web_view_of_the_session_hears_that_input_was_lost() {
        let mut shown = Shown::painted();
        let other = shown.exchange.line(VIEWED);
        shown.played.heard.push(Heard::Unsent(OTHER.to_owned()));
        shown.turn();
        assert_eq!(shown.line.discarded(), None);
        shown.played.heard.push(Heard::Unsent(SESSION.to_owned()));
        shown.turn();
        assert_eq!(shown.line.discarded(), Some(()));
        assert_eq!(shown.line.discarded(), None, "it is said once");
        assert_eq!(other.discarded(), None);
    }

    /// A web view is told its `selection` as the protocol has it whenever it
    /// is another than the last, and what it is shown follows how the session
    /// stands.
    #[test]
    fn wterm_04_a_selection_is_told_as_the_session_stands() {
        let mut shown = Shown::new();
        assert_eq!(shown.line.selection(), NO_SELECTION);
        shown.asks([Ask::Request(Request::Select(SESSION.to_owned()))]);
        let stands = |view, control: Option<&'static str>, message: Option<&str>| Standing {
            session: Some(SESSION.to_owned()),
            view,
            control,
            message: message.map(str::to_owned),
            period: None,
            restoring: false,
        };
        for (standing, view, control, message) in [
            (
                stands("live", Some("acquiring"), None),
                "live",
                json!("acquiring"),
                json!(null),
            ),
            (
                stands("empty", None, Some("Cannot connect")),
                "empty",
                json!(null),
                json!("Cannot connect"),
            ),
            (
                stands("placeholder", Some("not_controlling"), Some("Not here")),
                "placeholder",
                json!("not_controlling"),
                json!("Not here"),
            ),
        ] {
            shown.played.stands.insert(1, standing);
            shown.turn();
            let told = json!({
                "type": "selection", "session": SESSION, "view": view, "control": control,
                "message": message, "older_omitted": false,
            });
            assert_eq!(selection(&shown.line), told);
            assert_eq!(shown.played.asked(), [""; 0], "nothing to restore");
        }
        // It is put on the line when it changes, and not again.
        let view = *shown.views.views.keys().next().unwrap();
        shown.exchange.select(view, "kept".to_owned());
        shown.turn();
        assert_eq!(shown.line.selection(), "kept");

        // A restoration that left older history out says so.
        shown.played.stands.insert(1, controlled(SESSION, (1, 1)));
        let mut omitted = restored(SIZE, b"new").unwrap();
        omitted.older_omitted = true;
        shown.played.restores.insert(1, Ok(omitted));
        shown.turn();
        assert_eq!(selection(&shown.line)["older_omitted"], true);
        assert_eq!(selection(&shown.line)["view"], "live");

        // No session selected any more.
        shown.played.stands.remove(&1);
        shown.turn();
        assert_eq!(shown.line.selection(), NO_SELECTION);
        shown.played.asked();
        assert_eq!(shown.asks([keys(1, "a")]), [""; 0]);
    }

    /// A session whose screen alone is larger than a `show` may be is not
    /// shown, and its web view is told so. It is asked for again when the web
    /// view chooses it again or its restoration is superseded.
    #[test]
    fn wterm_04_a_session_too_large_for_a_show_is_said_to_be() {
        let mut shown = Shown::painted();
        shown.played.restores.insert(1, Err(Unrestored::TooLarge));
        assert_eq!(shown.superseded(SESSION).len(), 1);
        assert_eq!(shown.said(), [""; 0]);
        let told = json!({
            "type": "selection", "session": SESSION, "view": "too_large",
            "control": "controlling",
            "message": "This session's screen is too large to show here",
            "older_omitted": false,
        });
        assert_eq!(selection(&shown.line), told);
        assert_eq!(
            shown.asks([keys(1, "a")]),
            [""; 0],
            "what it drew is no picture any more"
        );
        shown.turn();
        assert_eq!(
            shown.played.asked(),
            [""; 0],
            "it is not asked for at every turn"
        );
        shown.played.restores.insert(1, restored(SIZE, b"small"));
        assert_eq!(
            shown
                .asks([Ask::Request(Request::Select(SESSION.to_owned()))])
                .len(),
            2
        );
        assert_eq!(shown.said(), [show(2, SESSION, SIZE), "small".to_owned()]);
        assert_eq!(selection(&shown.line)["view"], "live");

        // A session with nothing to restore is shown nothing, and is live.
        shown.played.restores.insert(1, Err(Unrestored::Nothing));
        shown.superseded(SESSION);
        assert_eq!(shown.said(), [""; 0]);
        assert_eq!(selection(&shown.line)["view"], "live");
        // What the session writes then follows no picture, so none of it
        // is sent.
        let written = Heard::Bytes(SESSION.to_owned(), b"written".to_vec());
        shown.played.heard.push(written);
        shown.turn();
        assert_eq!(shown.said(), [""; 0]);
        // Only a screen that was too large is said to be.
        let mut shown = Shown::painted();
        shown.played.restores.insert(1, Err(Unrestored::TooLarge));
        shown.superseded(SESSION);
        let mut elsewhere = controlled(SESSION, (1, 1));
        (elsewhere.view, elsewhere.period) = ("placeholder", None);
        shown.played.stands.insert(1, elsewhere);
        shown.turn();
        assert_eq!(selection(&shown.line)["view"], "placeholder");
        assert_eq!(selection(&shown.line)["message"], json!(null));
    }

    /// The turns after which a session that was too large and has written
    /// since is asked for again: about a second and a quarter of the
    /// library's thread.
    const AGAIN: usize = 64;

    /// A session that was too large for a `show` is shown when it fits
    /// again. It is asked for again only after it wrote something, and not
    /// before 64 turns since it was last asked for, however much it
    /// writes: each time the whole screen is read. A new size is asked for
    /// at once.
    #[test]
    fn wlim_06_a_session_that_was_too_large_is_shown_when_it_fits_again() {
        let wrote = |session: &str| Heard::Bytes(session.to_owned(), b"written".to_vec());
        let ask = [format!("restoration 1 {BUDGET}")];
        let mut shown = Shown::painted();
        shown.played.restores.insert(1, Err(Unrestored::TooLarge));
        assert_eq!(shown.superseded(SESSION), ask);

        // It wrote nothing: whatever another session wrote, nothing is asked.
        for _ in 0..2 * AGAIN {
            shown.played.heard.push(wrote(OTHER));
            shown.turn();
        }
        assert_eq!(shown.played.asked(), [""; 0]);
        // It writes at last, and long enough has passed: it is asked for at
        // once, and is still too large.
        shown.played.heard.push(wrote(SESSION));
        shown.turn();
        assert_eq!(shown.played.asked(), ask);

        // It writes at every turn: it is asked for at the 64th and no other.
        for asked in 0..2 {
            for _ in 1..AGAIN {
                shown.played.heard.push(wrote(SESSION));
                shown.turn();
            }
            assert_eq!(shown.played.asked(), [""; 0], "{asked}");
            shown.turn();
            assert_eq!(shown.played.asked(), ask, "{asked}");
        }
        assert_eq!(shown.said(), [""; 0]);
        assert_eq!(selection(&shown.line)["view"], "too_large");

        // It wrote once, and what it wrote made it fit.
        shown.played.heard.push(wrote(SESSION));
        shown.turn();
        shown.played.restores.insert(1, restored(SIZE, b"small"));
        for _ in 2..AGAIN {
            shown.turn();
        }
        assert_eq!(shown.said(), [""; 0]);
        shown.turn();
        assert_eq!(shown.said(), [show(2, SESSION, SIZE), "small".to_owned()]);
        assert_eq!(selection(&shown.line)["view"], "live");
        assert_eq!(selection(&shown.line)["message"], json!(null));
        assert_eq!(shown.played.asked(), ask);

        // Shown again, it is followed and never asked for by what it writes.
        for _ in 0..2 * AGAIN {
            shown.played.heard.push(wrote(SESSION));
            shown.turn();
        }
        assert_eq!(shown.played.asked(), [""; 0]);
        assert_eq!(shown.said().concat(), "written".repeat(2 * AGAIN));

        // A new size, and the screen that then replaces the old one, are
        // asked for at once.
        shown.played.restores.insert(1, Err(Unrestored::TooLarge));
        let resized = shown.resizes((90, 30));
        assert_eq!(resized[1..], ask, "{resized:?}");
        shown.played.restores.insert(1, restored((90, 30), b"fits"));
        assert_eq!(shown.superseded(SESSION), ask);
        assert_eq!(
            shown.said(),
            [show(3, SESSION, (90, 30)), "fits".to_owned()]
        );
    }

    /// What was too large is so for its control period alone: a session that
    /// was lost shows the take control screen, and once it is controlled
    /// again it is asked for at once, though it wrote nothing.
    #[test]
    fn wlim_06_a_session_that_was_too_large_is_asked_for_in_a_new_control_period() {
        let ask = [format!("restoration 1 {BUDGET}")];
        let mut shown = Shown::painted();
        shown.played.restores.insert(1, Err(Unrestored::TooLarge));
        assert_eq!(shown.superseded(SESSION), ask);
        let held = shown.played.stands[&1].clone();
        let period = held.period.unwrap();

        // Restored anew in its period, it is still too large.
        let mut restoring = held.clone();
        (restoring.period, restoring.restoring) = (None, true);
        for standing in [restoring, held.clone()] {
            shown.played.stands.insert(1, standing);
            shown.turn();
            assert_eq!(shown.played.asked(), [""; 0]);
            assert_eq!(selection(&shown.line)["view"], "too_large");
        }

        let mut taken = held.clone();
        (taken.view, taken.control, taken.period) = ("placeholder", Some("not_controlling"), None);
        taken.message = Some("elsewhere".to_owned());
        shown.played.stands.insert(1, taken);
        shown.turn();
        assert_eq!(selection(&shown.line)["view"], "placeholder");
        assert_eq!(selection(&shown.line)["message"], "elsewhere");
        assert_eq!(shown.played.asked(), [""; 0]);

        shown.played.stands.insert(1, held);
        shown.played.restores.insert(1, restored(SIZE, b"small"));
        shown.turn();
        assert_eq!(shown.played.asked(), ask);
        assert_eq!(shown.said(), [show(2, SESSION, SIZE), "small".to_owned()]);
        assert_eq!(selection(&shown.line)["view"], "live");

        // Lost and taken back within one turn, it has another period.
        shown.played.restores.insert(1, Err(Unrestored::TooLarge));
        assert_eq!(shown.superseded(SESSION), ask);
        let again = controlled(SESSION, (period.0, period.1 + 1));
        shown.played.stands.insert(1, again);
        shown.turn();
        assert_eq!(shown.played.asked(), ask);
    }

    /// A web view that has asked for nothing yet is as one that reported
    /// nothing: covered, not focused and without a size. Control is taken
    /// only for a choice, and only a restoration says that a screen is
    /// too large: a web view whose holder is on a session from its first
    /// turn takes nothing and is told how the session stands.
    #[test]
    fn a_new_web_view_chose_nothing_and_drew_nothing() {
        let new = Viewer::new(1);
        assert_eq!(
            (new.presence(), new.focused(), new.size()),
            (Presence::Covered, false, None)
        );
        for view in ["placeholder", "live"] {
            let exchange = Exchange::default();
            let line = exchange.line(VIEWED);
            let mut played = Played::default();
            let stands = Standing {
                view,
                period: None,
                ..controlled(SESSION, (1, 1))
            };
            played.stands.insert(1, stands);
            let mut views = Viewers::new(BUDGET);
            views.turn(&mut played, &exchange);
            let asked = played.asked();
            assert!(!asked.contains(&"take 1".to_owned()), "{asked:?}");
            assert_eq!(selection(&line)["view"], view);
        }
    }

    /// A `session_select` that the library refuses is answered so, and
    /// changes nothing of what the web view draws.
    #[test]
    fn wmsg_03_a_refused_choice_changes_nothing() {
        let mut shown = Shown::painted();
        shown.played.refuses = Some(Code::Gone);
        assert_eq!(
            shown.asks([Ask::Request(Request::Select(OTHER.to_owned()))]),
            ["select 1 0b7d"]
        );
        let refusal = Refusal {
            code: Code::Gone,
            text: None,
        };
        assert_eq!(shown.line.answer(), Some(Err(refusal)));
        assert_eq!(shown.presence(), Presence::Viewed);
        assert_eq!(shown.asks([keys(1, "a")]).len(), 1);
        assert_eq!(shown.said(), [""; 0]);
    }

    /// Each web view is one holder of the library's from its `hello` until
    /// its connection is over, and draws its own session.
    #[test]
    fn wterm_04_each_web_view_is_a_holder_of_its_own() {
        let mut shown = Shown::painted();
        let second = shown.exchange.line(VIEWED);
        shown.turn();
        assert_eq!(
            shown.played.asked(),
            ["join 2", "resize 2: Undrawn true Some((80, 24))"]
        );
        second.ask(Ask::Request(Request::Select(OTHER.to_owned())));
        shown.played.stands.insert(2, controlled(OTHER, (5, 1)));
        shown.played.restores.insert(2, restored(SIZE, b"second"));
        shown.turn();
        assert_eq!(
            shown.played.asked(),
            ["select 2 0b7d", &format!("restoration 2 {BUDGET}")]
        );
        // Its numbers are its own.
        assert_eq!(
            second.next(usize::MAX).unwrap(),
            Said::Show {
                message: show(1, OTHER, SIZE),
                number: 1,
                restoration: 6,
            }
        );
        let live = |session: &str, bytes: &str| Heard::Bytes(session.to_owned(), bytes.into());
        shown
            .played
            .heard
            .extend([live(OTHER, "two"), live(SESSION, "one")]);
        shown.turn();
        assert_eq!(shown.said(), ["one"]);
        second.next(usize::MAX).unwrap();
        assert_eq!(second.next(usize::MAX), Some(Said::Bytes(b"two".to_vec())));
        assert_eq!(shown.asks([keys(1, "mine")]).len(), 1);
        second.ask(keys(1, "early"));
        // What it asked last is done before it parts.
        second.ask(Ask::Drew(Drew::Whole(1)));
        second.ask(keys(1, "last"));
        drop(second);
        shown.turn();
        let asked = shown.played.asked();
        // The web view that is left says its size anew: a session may
        // have gone back to it.
        let viewed = "Viewed true Some((80, 24))";
        let last = format!("Keys 2 last: {viewed}");
        assert_eq!(
            asked,
            [last, "part 2".into(), format!("resize 1: {viewed}")]
        );
        assert_eq!(shown.views.views.len(), 1);
        assert_eq!(
            shown.played.seen,
            ["[Viewed, Viewed]"],
            "before its last keys"
        );
        shown.turn();
        assert_eq!(shown.played.asked(), [""; 0]);
    }

    /// A session that could not be taken when its user chose it, because it
    /// was not connected yet, is taken once it shows the placeholder, and
    /// that is asked once. A session that is already being taken, a choice
    /// that was refused, and a session that this web monitor lost later are
    /// not taken by it.
    #[test]
    fn wterm_04_a_chosen_session_that_was_not_connected_is_taken_once_it_is() {
        let stands = |view: &'static str, control: Option<&'static str>| Standing {
            view,
            control,
            ..controlled(SESSION, (1, 1))
        };
        let unheld = |view, control| Standing {
            period: None,
            ..stands(view, control)
        };
        let placeholder = unheld("placeholder", Some("not_controlling"));
        // Not connected, then connected: taken, once.
        let mut shown = Shown::new();
        shown.played.stands.insert(1, unheld("empty", None));
        assert_eq!(
            shown.asks([Ask::Request(Request::Select(SESSION.to_owned()))]),
            ["select 1 0b7c"]
        );
        shown.turn();
        assert_eq!(shown.played.asked(), [""; 0], "it is waited for");
        shown.played.stands.insert(1, placeholder.clone());
        shown.turn();
        assert_eq!(shown.played.asked(), ["take 1"]);
        shown.turn();
        assert_eq!(shown.played.asked(), [""; 0], "once");

        // The placeholder at the choice itself: taken in that turn.
        let mut shown = Shown::new();
        shown.played.stands.insert(1, placeholder.clone());
        let asked = shown.asks([Ask::Request(Request::Select(SESSION.to_owned()))]);
        assert_eq!(asked, ["select 1 0b7c", "take 1"]);

        // What needs nothing more ends the choice: a later placeholder is
        // another's control, which only the user takes back.
        for settled in [
            unheld("live", Some("acquiring")),
            unheld("live", Some("restoring")),
            stands("live", Some("controlling")),
            unheld("history", Some("history")),
            Standing::default(),
        ] {
            let mut shown = Shown::new();
            shown.played.stands.insert(1, settled.clone());
            shown.asks([Ask::Request(Request::Select(SESSION.to_owned()))]);
            shown.played.stands.insert(1, placeholder.clone());
            shown.turn();
            let asked = shown.played.asked();
            assert!(
                !asked.contains(&"take 1".to_owned()),
                "{settled:?}: {asked:?}"
            );
        }

        // A refused choice takes nothing, and neither does a web view that
        // chose nothing.
        let mut shown = Shown::new();
        shown.played.stands.insert(1, placeholder);
        shown.turn();
        shown.played.refuses = Some(Code::Unavailable);
        assert_eq!(
            shown.asks([Ask::Request(Request::Select(SESSION.to_owned()))]),
            ["select 1 0b7c"]
        );
    }
}
