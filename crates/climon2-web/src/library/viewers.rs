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
//!   then the web view covers its session for the library, so the session
//!   is not viewed either.
//! - A change of size restores the session again, within one control
//!   period. Keys typed from the picture that was whole before it, until
//!   the new one is drawn, are for that same session and are handed to the
//!   library, which keeps them until the session takes them (owner's
//!   decision on #1339, #1937). Until the new picture is whole the web
//!   view only glances at its session: it is not viewed. A mouse report is
//!   never taken for another picture than the one it was made on, nor
//!   from the moment the web view reports another size than that
//!   picture's.
//! - Any other new `show`, of another session, of another control period,
//!   of the same size again or after the web view fell behind, begins
//!   anew: input for an older `show` is dropped and reaches no session.
//!
//! The rules are written against [`Sessions`], what this module asks of
//! the monitor library, so that they are tested without a session.
use crate::{
    asked::Answer,
    filter::Filter,
    showing::{Ask, Asked, Exchange, Kind, NO_SELECTION, Presence, Report, Show, Viewing},
};
use serde_json::Value;
use std::collections::BTreeMap;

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
    /// it is not connected yet, so nobody was asked for control of it.
    fn waits(&self) -> bool {
        let unasked = self.view == "empty" || self.control.is_none();
        self.session.is_some() && self.view != "placeholder" && unasked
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
}

/// What this module asks of the monitor library.
pub(super) trait Sessions {
    /// One holder of the library's.
    type Holder: Copy + Eq;

    /// A new holder, which selected nothing.
    fn join(&mut self) -> Self::Holder;

    /// `holder` is gone, and what it showed is shown no longer.
    fn part(&mut self, holder: Self::Holder);

    /// `holder` chooses the session with the reference `session` and
    /// takes it.
    fn select(
        &mut self,
        holder: Self::Holder,
        session: &str,
        views: &Viewers<Self::Holder>,
    ) -> Answer;

    /// `holder` takes control of the session it selected, which shows the
    /// placeholder: its user chose the session, and it could not be taken
    /// at that moment.
    fn take(&mut self, holder: Self::Holder, views: &Viewers<Self::Holder>);

    /// The size that `holder` reports changed.
    fn resize(&mut self, holder: Self::Holder, views: &Viewers<Self::Holder>);

    /// The user of `holder` typed `bytes`, or its mouse reported them.
    fn typed(
        &mut self,
        holder: Self::Holder,
        kind: Kind,
        bytes: Vec<u8>,
        views: &Viewers<Self::Holder>,
    );

    /// One step of the monitor.
    fn step(&mut self, views: &Viewers<Self::Holder>);

    /// A web view has drawn its picture whole: the library hears how the
    /// web views present their sessions now, so that what is typed next
    /// is typed on a session that is seen.
    fn seen(&mut self, views: &Viewers<Self::Holder>);

    /// What was said of the sessions since the last call, in order.
    fn heard(&mut self) -> Vec<Heard>;

    /// How the session of `holder` stands now.
    fn standing(&self, holder: Self::Holder) -> Standing;

    /// A restoration of the session of `holder` in `budget` bytes at
    /// most. What the session takes from now on is [`Heard`] after it.
    fn restoration(&mut self, holder: Self::Holder, budget: usize) -> Result<Restored, Unrestored>;
}

/// What one web view draws: the screen of its latest `show`.
#[derive(Debug)]
struct Screen {
    session: String,
    period: Period,
    size: (u16, u16),
    /// The restoration number of its `show`.
    number: u32,
    /// The web view has drawn its restoration whole.
    painted: bool,
    /// Its restoration was superseded: nothing follows it any more.
    stale: bool,
    /// The oldest `show` whose picture this one continues by changes of
    /// size alone, when that one was drawn whole.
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
        self.session == session && !self.stale
    }

    /// Whether the picture is the session as it is now, drawn whole.
    fn current(&self) -> bool {
        self.painted && !self.stale
    }

    /// Whether input of `kind` made on the `show` with the number
    /// `restoration` is for this screen.
    fn takes(&self, restoration: u32, kind: Kind) -> bool {
        match kind {
            Kind::Keys => self
                .keys_from()
                .is_some_and(|from| from <= restoration && restoration <= self.number),
            Kind::Pointer => self.current() && restoration == self.number,
        }
    }

    /// What a `show` of `session` in `period` at `size` continues of this
    /// screen: the `show` its keys count from, when it is this session in
    /// this control period at another size. Anything else begins anew.
    fn continued(&self, session: &str, period: Period, size: (u16, u16)) -> Option<u32> {
        let resized = self.session == session && self.period == period && self.size != size;
        self.keys_from().filter(|_| resized)
    }
}

/// One web view, as a holder of the library's.
#[derive(Debug)]
pub(super) struct Viewer<H> {
    pub(super) holder: H,
    report: Report,
    /// The session it selected, as the library last said.
    selected: Option<String>,
    /// The restoration number of its last `show`.
    numbered: u32,
    /// It needs a `show`, once its session can give one.
    due: bool,
    /// Its user chose its session, which this web monitor has not asked
    /// for control of yet.
    choosing: bool,
    /// The screen of its session was too large for a `show`.
    too_large: bool,
    screen: Option<Screen>,
    /// The last `selection` it was told.
    told: String,
}

impl<H> Viewer<H> {
    pub(super) fn new(holder: H) -> Self {
        Self {
            holder,
            report: Report {
                presence: Presence::Covered,
                focused: false,
                size: None,
            },
            selected: None,
            numbered: 0,
            due: false,
            choosing: false,
            too_large: false,
            screen: None,
            told: NO_SELECTION.to_owned(),
        }
    }

    /// How it presents its session to the library. A session whose
    /// picture is not drawn whole is covered, so it is not viewed and
    /// takes no input. While a change of size restores a picture that was
    /// whole, the session is seen at most: keys are still for it, and it
    /// is not viewed.
    pub(super) fn presence(&self) -> Presence {
        match &self.screen {
            Some(screen) if screen.current() => self.report.presence,
            Some(screen) if screen.keys_from().is_some() => {
                self.report.presence.min(Presence::Glanced)
            }
            _ => Presence::Covered,
        }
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
        self.due |= resized;
        resized
    }

    /// It fell behind: what it drew is no picture of its session any
    /// more.
    fn behind(&mut self) -> bool {
        self.screen = None;
        self.due = true;
        true
    }

    /// Its user chose a session: what it drew is of no use any more.
    fn chose(&mut self) {
        self.screen = None;
        self.too_large = false;
        self.due = true;
        self.choosing = true;
    }

    /// Whether control of its session is to be taken now, as it `stands`:
    /// its user chose it, and it shows the placeholder because it could
    /// not be taken when it was chosen. That is asked once for a choice.
    /// A session that is being taken, is controlled or has ended needs
    /// nothing more, and one that is not connected yet is waited for.
    fn takes_control(&mut self, standing: &Standing) -> bool {
        let takes = self.choosing && standing.view == "placeholder";
        self.choosing = self.choosing && standing.waits();
        takes
    }

    /// Whether input of `kind` made on the `show` with the number
    /// `restoration` is for the session it shows.
    fn takes(&self, restoration: u32, kind: Kind) -> bool {
        let screen = self.screen.as_ref();
        screen.is_some_and(|screen| {
            // A mouse report names cells of the picture, which is at the
            // size the web view has only until that size changes.
            let placed = kind == Kind::Keys || Some(screen.size) == self.report.size;
            placed && screen.takes(restoration, kind)
        })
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

    /// The library said `heard`. Bytes for the session its screen follows
    /// pass the filter and are returned. A superseded restoration ends
    /// what follows its screen, and a new `show` is due.
    fn hears(&mut self, heard: &Heard) -> Option<Vec<u8>> {
        match heard {
            Heard::Bytes(session, bytes) => {
                let screen = self.screen.as_mut();
                let screen = screen.filter(|screen| screen.follows(session))?;
                Some(screen.filter.pass(bytes))
            }
            Heard::Superseded(session) => {
                self.superseded(session);
                None
            }
        }
    }

    /// The last restoration of `session` is one no more: what follows a
    /// screen of that session follows it no longer, and when it is the
    /// session selected, a new `show` is due.
    fn superseded(&mut self, session: &String) {
        self.due |= self.selected.as_ref() == Some(session);
        let screen = self.screen.as_mut();
        let screen = screen.filter(|screen| screen.session == *session);
        screen.into_iter().for_each(|screen| screen.stale = true);
    }

    /// Lets go of a screen that is no picture of how its session `stands`
    /// now: another session is selected, or this web monitor controls it
    /// no longer, or in another control period. A `show` is due then.
    fn keeps(&mut self, standing: &Standing) {
        let kept = |screen: &Screen| {
            let selected = standing.session.as_ref() == Some(&screen.session);
            selected && (standing.restoring || standing.period == Some(screen.period))
        };
        if self.screen.as_ref().is_some_and(|screen| !kept(screen)) {
            self.screen = None;
            self.due = true;
        }
    }

    /// The `show` of `restored`, a restoration of the session that
    /// `stands` so in `period`: the screen is the web view's from now on.
    fn shows(&mut self, standing: &Standing, period: Period, restored: Restored) -> Show {
        let session = standing.session.clone().unwrap_or_default();
        let (columns, rows) = restored.size;
        let before = self.screen.as_ref();
        let since = before.and_then(|screen| screen.continued(&session, period, restored.size));
        // No run reaches the last number: none is ever used twice.
        self.numbered = self.numbered.saturating_add(1);
        let mut filter = Filter::default();
        let restoration = filter.pass(&restored.bytes);
        let message = serde_json::json!({
            "type": "show", "restoration": self.numbered, "session": session,
            "columns": columns, "rows": rows,
        });
        self.too_large = false;
        self.screen = Some(Screen {
            session,
            period,
            size: restored.size,
            number: self.numbered,
            painted: false,
            stale: false,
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

    /// The control period to make its `show` in, when one is due and can
    /// be made as its session `stands`: this web monitor controls the
    /// session, and the web view reported a size. It is due no longer.
    fn owed(&mut self, standing: &Standing) -> Option<Period> {
        let sized = self.due && self.report.size.is_some();
        let period = standing.period.filter(|_| sized)?;
        self.due = false;
        Some(period)
    }

    /// The `show` of what its session `restored` to in `period`, when
    /// that is at the size it reported. A restoration at another size is
    /// not shown: the one that brings the session to its size supersedes
    /// it, and the `show` is due again then. A screen too large for a
    /// `show` leaves it with no picture.
    fn restored(
        &mut self,
        standing: &Standing,
        period: Period,
        restored: Result<Restored, Unrestored>,
    ) -> Option<Show> {
        match restored {
            Ok(restored) if Some(restored.size) == self.report.size => {
                Some(self.shows(standing, period, restored))
            }
            Ok(_) | Err(Unrestored::Nothing) => None,
            Err(Unrestored::TooLarge) => {
                self.screen = None;
                self.too_large = true;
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
        let view = match (standing.view, self.too_large) {
            ("live", true) => "too_large",
            (view, _) => view,
        };
        let older = self
            .screen
            .as_ref()
            .is_some_and(|screen| screen.older_omitted);
        let [session, control, message] = [
            Value::from(standing.session.as_deref()),
            Value::from(standing.control),
            Value::from(standing.message.as_deref()),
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
    budget: usize,
    pub(super) views: BTreeMap<Viewing, Viewer<H>>,
}

impl<H: Copy + Eq> Viewers<H> {
    /// No web view yet. A restoration has `budget` bytes at most.
    pub(super) fn new(budget: usize) -> Self {
        Self {
            budget,
            views: BTreeMap::new(),
        }
    }

    /// One turn of the library's thread: does what the web views asked on
    /// `exchange`, steps the monitor, and leaves there what each web view
    /// is told and draws.
    pub(super) fn turn<S: Sessions<Holder = H>>(&mut self, sessions: &mut S, exchange: &Exchange) {
        for asked in exchange.asked() {
            self.asked(asked, sessions, exchange);
        }
        sessions.step(self);
        for heard in sessions.heard() {
            self.hears(&heard, exchange);
        }
        let views = self
            .views
            .iter()
            .map(|(view, viewer)| (*view, viewer.holder));
        for view in views.collect::<Vec<_>>() {
            self.settles(view, sessions, exchange);
        }
    }

    /// What one web view asked. One that is new joins the library's
    /// holders first, and one that is gone parts from them last.
    fn asked<S: Sessions<Holder = H>>(
        &mut self,
        asked: Asked,
        sessions: &mut S,
        exchange: &Exchange,
    ) {
        let Asked { view, asks, gone } = asked;
        let joined = self.views.entry(view);
        let holder = joined
            .or_insert_with(|| Viewer::new(sessions.join()))
            .holder;
        for ask in asks {
            self.asks(view, holder, ask, sessions, exchange);
        }
        if gone {
            self.views.remove(&view);
            sessions.part(holder);
        }
    }

    /// Does `ask` of the web view `view`, the library's `holder`.
    fn asks<S: Sessions<Holder = H>>(
        &mut self,
        view: Viewing,
        holder: H,
        ask: Ask,
        sessions: &mut S,
        exchange: &Exchange,
    ) {
        match ask {
            Ask::Report(report) => self.reported(view, holder, report, sessions),
            Ask::Select(session) => {
                let answer = self.selected(view, holder, &session, sessions);
                exchange.answer(view, answer);
            }
            drawn => self.drew(view, holder, drawn, sessions),
        }
    }

    /// Does `ask` of the web view `view`, the library's `holder`, when
    /// it is about what the web view drew: that it drew a restoration
    /// whole, what was typed on one, and that it fell behind.
    fn drew<S: Sessions<Holder = H>>(
        &mut self,
        view: Viewing,
        holder: H,
        ask: Ask,
        sessions: &mut S,
    ) {
        match ask {
            Ask::Painted(restoration) => self.painted(view, restoration, sessions),
            Ask::Typed {
                restoration,
                kind,
                bytes,
            } => {
                let taken = self.change(view, |viewer| viewer.takes(restoration, kind));
                let typed = Some((kind, bytes)).filter(|_| taken);
                typed
                    .into_iter()
                    .for_each(|(kind, bytes)| sessions.typed(holder, kind, bytes, self));
            }
            Ask::CaughtUp => {
                self.change(view, Viewer::behind);
            }
            // Done before this.
            Ask::Report(_) | Ask::Select(_) => {}
        }
    }

    /// The user of the web view `view`, the library's `holder`, chose
    /// `session`. When the library has it so, what the web view drew is
    /// of no use any more.
    fn selected<S: Sessions<Holder = H>>(
        &mut self,
        view: Viewing,
        holder: H,
        session: &str,
        sessions: &mut S,
    ) -> Answer {
        let answer = sessions.select(holder, session, self);
        let chosen = self.views.get_mut(&view).filter(|_| answer.is_ok());
        chosen.into_iter().for_each(Viewer::chose);
        answer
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
    fn change(&mut self, view: Viewing, change: impl FnOnce(&mut Viewer<H>) -> bool) -> bool {
        self.views.get_mut(&view).is_some_and(change)
    }

    /// The web view `view`, the library's `holder`, reports `report`. A
    /// changed size is the session's from now on.
    fn reported<S: Sessions<Holder = H>>(
        &mut self,
        view: Viewing,
        holder: H,
        report: Report,
        sessions: &mut S,
    ) {
        if self.change(view, |viewer| viewer.reports(report)) {
            sessions.resize(holder, self);
        }
    }

    /// The library said `heard`: each web view whose screen follows that
    /// session is handed what passes of it.
    fn hears(&mut self, heard: &Heard, exchange: &Exchange) {
        for (view, viewer) in &mut self.views {
            if let Some(passed) = viewer.hears(heard) {
                exchange.live(*view, &passed);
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
        self.honours(view, holder, sessions);
        let standing = sessions.standing(holder);
        let budget = self.budget;
        let Some(viewer) = self.views.get_mut(&view) else {
            return;
        };
        viewer.selected.clone_from(&standing.session);
        viewer.keeps(&standing);
        if let Some(period) = viewer.owed(&standing) {
            let restored = sessions.restoration(holder, budget);
            let show = viewer.restored(&standing, period, restored);
            show.into_iter().for_each(|show| exchange.show(view, show));
        }
        let selection = viewer.tells(&standing);
        selection
            .into_iter()
            .for_each(|selection| exchange.select(view, selection));
    }
}

#[cfg(test)]
mod tests;
