//! One session's terminal as the monitor keeps it (spec #73, "Terminal
//! models"; #108): its allocation-bounded `climon2-vt` model, kept across
//! generations, and the control the monitor holds over the session. Pure:
//! the client's presentation records are its inputs, and the requests the
//! monitor must submit (Ready after each applied restoration, Resize for the
//! selected controller) are its outputs. The model never answers queries
//! and nothing here writes to the host.
use climon2_core::protocol::TerminalSize;
pub(crate) use climon2_embed::instance::Declined;
pub use climon2_embed::request::Authority;
pub(crate) use climon2_embed::request::{Paste, Request};
use climon2_vt::{Geometry, Limits, Model, Parser, Rejected, view::View};

mod acquiring;
mod answers;
mod held;
mod presenting;
mod report;
use acquiring::Acquiring;
use held::{Held, Phase, Readiness};
pub(crate) use presenting::Live;
use presenting::Presenting;
pub use presenting::{Restoration, Unrestored};
use report::Report;

/// Why the daemon revoked this monitor's control.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Revocation {
    /// Another client took control.
    Takeover,
    /// The session is ending: its command's final result follows.
    Ending,
    /// A reason this monitor does not know: it says nothing of who
    /// controls the session.
    Unknown,
}

/// What the session's client reported about control and display. The
/// client library checks that every record names the authority the role
/// holds, so only grants and beginnings carry theirs.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Presentation {
    Granted(Authority, Geometry),
    Revoked(Revocation),
    Begin(Authority, Geometry),
    Display(Vec<u8>),
    Complete,
    /// The effective session geometry changed.
    Geometry(Geometry),
    /// The command's final result is known: the view freezes here.
    Final,
    /// A request was answered: accepted, or why not.
    Answered(Request, Result<(), Declined>),
    /// The client opened with application focus (`focus-v1`) selected.
    Focusable,
    /// The client opened with `status-v1` selected: viewing and
    /// acknowledgement can be reported (#114).
    Viewable,
    /// The client's connection ended.
    Ended,
}

/// The control the monitor holds, as the top row names it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Control {
    /// Acquire is submitted and not yet answered or granted.
    Acquiring,
    /// Control is held, but its restoration is not yet applied and ready.
    Restoring,
    /// Control is held with its restoration applied and Ready accepted,
    /// whether or not the canvas shows now; input additionally needs a
    /// painted frame ([`Terminal::input`]).
    Controlling,
    NotControlling,
    /// The command ended: its view is frozen.
    Ended,
}

impl Control {
    /// What the top row says of it.
    pub fn label(self) -> &'static str {
        LABELS[self as usize]
    }
}

/// Each [`Control`]'s label, in declaration order.
const LABELS: [&str; 5] = [
    "Acquiring",
    "Restoring",
    "Controlling",
    "Not controlling",
    "Ended",
];

/// One session's terminal: kept per session ID for the monitor's whole run.
pub(crate) struct Terminal {
    limits: Limits,
    model: Option<Model>,
    held: Option<Held>,
    acquiring: Acquiring,
    /// Once the command ended (the model changes no more): whether its
    /// frozen view shows, which it does only if the control period held then
    /// had applied a restoration.
    finished: Option<bool>,
    /// A request was refused for want of room, and none was answered since:
    /// until one is, no Ready waiting, Resize, Focus or Set viewing goes
    /// (#1266). The supervisor says so only while an answer is to come.
    full: bool,
    /// The latest failure to show, until the next applied restoration.
    error: Option<String>,
    /// The client opened with `focus-v1`, until it ends.
    focusable: bool,
    /// The application focus reported.
    focused: Report,
    /// The client opened with `status-v1`, until it ends.
    viewable: bool,
    /// The viewing reported.
    viewed: Report,
    /// An Acknowledge was refused because a newer restoration of its
    /// control period superseded it: it is owed again.
    unacknowledged: bool,
    /// A bracketed paste cut short under this authority: its application is
    /// owed the end marker.
    cut: Option<Authority>,
    /// A restoration was ever applied: the model holds terminal content,
    /// kept as a read-only cache once control or the connection ends.
    cached: bool,
    /// Why the model refused an update since the monitor last asked: the
    /// session's client is dropped, its cache kept read-only (#119).
    rejection: Option<String>,
    /// This connection's client was dropped for a refusal: what it still
    /// delivers before its end is refused too, and drops nothing more.
    dropped: bool,
    /// Another client took the control this monitor last held on this
    /// connection: it was revoked, and not granted again since (#400).
    taken: bool,
    /// A consumer's copy of the model, made from a restoration it asked
    /// for, and what that copy is to hear next (#1317).
    presenting: Presenting,
}

impl Terminal {
    pub(crate) fn new(limits: Limits) -> Self {
        Self {
            limits,
            model: None,
            held: None,
            acquiring: Acquiring::No,
            finished: None,
            full: false,
            error: None,
            focusable: false,
            focused: Report::default(),
            viewable: false,
            viewed: Report::default(),
            unacknowledged: false,
            cut: None,
            cached: false,
            rejection: None,
            dropped: false,
            taken: false,
            presenting: Presenting::default(),
        }
    }

    /// Explicit selection asks for control.
    pub(crate) fn acquire(&mut self) -> Request {
        self.acquiring = Acquiring::Awaited;
        self.error = None;
        Request::Acquire
    }

    /// Applies one report, feeding Display through the monitor's one shared
    /// `parser` (#166); returns Ready once a restoration is applied, and
    /// again if it was refused for want of room and an answer frees some.
    pub(crate) fn present(
        &mut self,
        parser: &mut Parser,
        presentation: Presentation,
    ) -> Option<Request> {
        match presentation {
            Presentation::Complete => return self.complete(),
            Presentation::Answered(request, answer) => return self.answered(request, answer),
            Presentation::Display(bytes) => self.display(parser, &bytes),
            other => self.reported(other),
        }
        None
    }

    /// `focus-v1` or `status-v1` support, or a change of control.
    fn reported(&mut self, presentation: Presentation) {
        match presentation {
            Presentation::Focusable => self.focusable = true,
            Presentation::Viewable => self.viewable = true,
            other => self.control_changed(other),
        }
    }

    /// A grant, a beginning, a new effective geometry or the end of control.
    fn control_changed(&mut self, presentation: Presentation) {
        match presentation {
            Presentation::Granted(authority, geometry) => self.granted(authority, geometry),
            Presentation::Begin(authority, geometry) => self.begin(authority, geometry),
            Presentation::Geometry(geometry) => self.reshaped(geometry),
            other => self.ended(&other),
        }
    }

    fn granted(&mut self, authority: Authority, effective: Geometry) {
        self.taken = false;
        self.held = Some(Held {
            authority,
            effective,
            phase: Phase::Granted,
            live: false,
            resized: None,
        });
    }

    /// Stages the restoration in a separate model; a newer beginning
    /// supersedes a staged one, which never becomes current.
    fn begin(&mut self, authority: Authority, geometry: Geometry) {
        let Some(held) = self.held.as_mut().filter(|_| self.finished.is_none()) else {
            return;
        };
        held.authority = authority;
        held.effective = geometry;
        held.phase = Phase::Restoring;
        let staged = self.model(geometry).and_then(|model| model.stage(geometry));
        self.rejected(staged);
    }

    /// The session's model, created blank at `geometry` the first time.
    fn model(&mut self, geometry: Geometry) -> Result<&mut Model, Rejected> {
        if self.model.is_none() {
            self.model = Some(Model::new(geometry, self.limits)?);
        }
        Ok(self.model.as_mut().expect("the model was just created"))
    }

    fn display(&mut self, parser: &mut Parser, bytes: &[u8]) {
        let Some(held) = self.held.as_mut().filter(|_| self.finished.is_none()) else {
            return;
        };
        let Some(model) = self.model.as_mut() else {
            return;
        };
        if held.phase != Phase::Restoring && model.geometry() != held.effective {
            held.phase = Phase::Stale;
        }
        if held.phase != Phase::Stale {
            // Only a staged restoration takes bytes the current model does
            // not.
            let current = held.phase != Phase::Restoring;
            let fed = model.feed(parser, bytes);
            if current {
                self.presenting.fed(bytes, fed.is_ok());
            }
            self.rejected(fed);
        }
    }

    /// The staged restoration replaces the model whole: a consumer's copy
    /// of the model it replaced is superseded.
    fn complete(&mut self) -> Option<Request> {
        let held = self.held.as_mut().filter(|_| self.finished.is_none())?;
        let model = self.model.as_mut()?;
        let applied = held.phase == Phase::Restoring && model.apply();
        applied.then(|| {
            held.phase = Phase::Applied {
                ready: Readiness::Submitted,
                painted: false,
            };
            held.live = true;
            self.cached = true;
            self.error = None;
            self.presenting.superseded();
            Request::Ready(held.authority)
        })
    }

    fn reshaped(&mut self, geometry: Geometry) {
        if let Some(held) = self.held.as_mut() {
            held.effective = geometry;
        }
    }

    /// Revocation, the end of the connection or the command's final result:
    /// control, if held, is over, and a staged restoration is abandoned. The
    /// first final result freezes the live model's view, if there is one.
    /// The end of the connection also ends its errors: work refused as it
    /// closed is the loss's symptom, and the row's diagnostic says why
    /// (#116, #119), as is the refusal of an Acquire it gave up, answered
    /// after it (#511). Only a takeover's revocation says another client took
    /// control: one for the session's end does not, and a new connection
    /// knows nothing of who controls the session (#400).
    fn ended(&mut self, presentation: &Presentation) {
        if *presentation == Presentation::Final {
            let live = self.held.is_some_and(|held| held.live);
            self.finished.get_or_insert(live);
        } else {
            let open = *presentation != Presentation::Ended;
            self.acquiring = self.acquiring.ended(open);
            self.held = None;
            self.taken = *presentation == Presentation::Revoked(Revocation::Takeover);
            self.focusable &= open;
            self.viewable &= open;
            self.error = self.error.take().filter(|_| open);
            self.dropped &= open;
            // An ended client's answers never come.
            self.full &= open;
            self.focused.unanswered &= open;
            self.viewed.unanswered &= open;
        }
        if let Some(model) = self.model.as_mut() {
            model.discard();
        }
    }

    /// An update the model refused is shown as the error, and the
    /// session's client is to be dropped for it.
    fn rejected(&mut self, fed: Result<(), Rejected>) {
        if let Err(rejected) = fed {
            let why = format!(
                "terminal model over its limit: {} bytes needed, {} allowed",
                rejected.needed, rejected.limit
            );
            if !self.dropped {
                self.rejection = Some(why.clone());
            }
            self.dropped = true;
            self.error = Some(why);
        }
    }

    /// Why the model refused an update since the last call, if it did: the
    /// monitor drops the session's client, which is retried passively, and
    /// keeps the model's last safe content read-only (#119).
    pub(crate) fn take_rejection(&mut self) -> Option<String> {
        self.rejection.take()
    }

    /// Whether the frame now painted on the host shows this terminal's
    /// applied restoration: selected, uncovered and with room. Any other
    /// frame closes input until one shows it again.
    pub(crate) fn painted(&mut self, shown: bool) {
        if let Some(held) = self.held.as_mut()
            && let Phase::Applied { ready, .. } = held.phase
        {
            held.phase = Phase::Applied {
                ready,
                painted: shown,
            };
        }
    }

    /// The Resize to submit for `desire`, while this is the selected
    /// controller and the host has room: once per period and desire, so a
    /// grant (a new period) always gets one. One refused for want of room
    /// goes again, as the desire is then, once an answer frees some.
    pub(crate) fn resize(&mut self, desire: TerminalSize) -> Option<Request> {
        let open = !self.full && self.finished.is_none();
        let held = self.held.as_mut().filter(|_| open)?;
        (held.resized != Some(desire)).then(|| {
            held.resized = Some(desire);
            Request::Resize(held.authority, desire)
        })
    }

    /// The authority input may use: control held, its restoration applied,
    /// Ready accepted and painted, and the model current.
    pub(crate) fn input(&self) -> Option<Authority> {
        let held = self.held.filter(|_| self.finished.is_none())?;
        let ready = Phase::Applied {
            ready: Readiness::Accepted,
            painted: true,
        };
        (held.phase == ready).then_some(held.authority)
    }

    /// The Focus to submit so the application's focus is `desired`: only
    /// with `focus-v1`, under the authority of a ready restoration, once per
    /// authority and desire, and while no Focus is unanswered ([`Report`]).
    /// A newly ready restoration so submits the current desire once, never
    /// an earlier one.
    pub(crate) fn focus(&mut self, desired: bool) -> Option<Request> {
        let held = self
            .held
            .filter(|_| self.focusable && self.finished.is_none())?;
        let wanted = (held.authority, desired);
        let ready = held.control() == Control::Controlling;
        let due = ready && !self.full && self.focused.sent != Some(wanted);
        self.focused
            .submit(due, wanted)
            .then_some(Request::Focus(held.authority, desired))
    }

    /// The Set viewing to submit so the daemon's viewing for this control
    /// period is `desired` (spec #73, "Viewing"): only with `status-v1`,
    /// under the current authority, on each change, while no Set viewing is
    /// unanswered ([`Report`]). A control period starts not viewing, as the
    /// daemon's does; a new restoration in it keeps the value reported.
    pub(crate) fn viewing(&mut self, desired: bool) -> Option<Request> {
        let held = self
            .held
            .filter(|_| self.viewable && self.finished.is_none())?;
        let due = !self.full && self.viewed_in(held) != desired;
        self.viewed
            .submit(due, (held.authority, desired))
            .then_some(Request::Viewing(held.authority, desired))
    }

    /// The viewing last submitted in `held`'s control period: false until
    /// one was, as the daemon's starts.
    fn viewed_in(&self, held: Held) -> bool {
        self.viewed
            .sent
            .is_some_and(|(authority, viewing)| viewing && authority.same_period(held.authority))
    }

    /// Whether an Acknowledge may follow (STA-08: it needs the latest
    /// viewing true): Set viewing true was the last submitted in the held
    /// control period, answered or not, since the daemon serves requests in
    /// order. A client without `status-v1` reports no viewing, so nothing
    /// holds its Acknowledge back.
    pub(crate) fn viewing_reported(&self) -> bool {
        !self.viewable || self.held.is_some_and(|held| self.viewed_in(held))
    }

    /// Whether an Acknowledge is owed again since the last call
    /// ([`Terminal::superseded`]).
    pub(crate) fn take_unacknowledged(&mut self) -> bool {
        std::mem::take(&mut self.unacknowledged)
    }

    /// A bracketed paste sent under `authority` was cut short by a target
    /// change: its application is owed the end marker (owner decision on
    /// #111).
    pub(crate) fn cut_paste(&mut self, authority: Authority) {
        self.cut = Some(authority);
    }

    /// The end marker a cut paste owes, submitted once under the current
    /// authority as soon as its restoration is ready, while the control
    /// period that received the paste lasts. Once that period ends nothing
    /// is owed: the daemon ends an open paste when admission ends.
    pub(crate) fn paste_end(&mut self) -> Option<Request> {
        let cut = self.cut?;
        let held = self.held.filter(|held| held.authority.same_period(cut));
        self.cut = held.and(self.cut);
        let held = held.filter(|held| held.control() == Control::Controlling)?;
        self.cut = None;
        Some(Request::Paste(held.authority, Paste::end()))
    }

    /// The authority of the control period and restoration held, if any:
    /// it changes with every grant, restoration, revocation and end.
    pub(crate) fn authority(&self) -> Option<Authority> {
        self.held.map(|held| held.authority)
    }

    /// Scrolls the model's normal-screen view `rows` back into its history,
    /// forward when negative (#112).
    pub(crate) fn scroll(&mut self, rows: isize) {
        if let Some(model) = self.model.as_mut() {
            model.scroll(rows);
        }
    }

    /// Returns the model's view to the live screen: application input
    /// went to the session (#112).
    pub(crate) fn return_live(&mut self) {
        if let Some(model) = self.model.as_mut() {
            model.return_live();
        }
    }

    /// The model's geometry, once it has one.
    pub(crate) fn geometry(&self) -> Option<Geometry> {
        self.model.as_ref().map(Model::geometry)
    }

    pub(crate) fn control(&self) -> Control {
        if self.finished.is_some() {
            return Control::Ended;
        }
        match self.held {
            Some(held) => held.control(),
            None if self.acquiring == Acquiring::Awaited => Control::Acquiring,
            None => Control::NotControlling,
        }
    }

    /// Whether another client took control from this monitor (#400): only
    /// then does its placeholder say the session is viewed elsewhere.
    pub(crate) fn taken_over(&self) -> bool {
        self.taken
    }

    pub(crate) fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// What to paint: the live model while control is held and a restoration
    /// was applied in this period (the last coherent frame while a newer one
    /// is staged), or the view frozen at the command's end if it was live
    /// then. A cache from an earlier period is never shown.
    pub(crate) fn view(&self) -> Option<View<'_>> {
        let live = self.held.is_some_and(|held| held.live);
        let shown = self.finished.unwrap_or(live);
        self.model.as_ref().filter(|_| shown).map(Model::view)
    }

    /// The allocation the model holds, any staged restoration included
    /// (#119).
    pub(crate) fn footprint(&self) -> usize {
        self.model.as_ref().map_or(0, Model::footprint)
    }

    /// What the model holds beyond its current model's mandatory allocation:
    /// its history, with any staged restoration and cell extras, which the
    /// history budgets bound (#119).
    pub(crate) fn history_bytes(&self) -> usize {
        self.model.as_ref().map_or(0, |model| {
            let rows = self.limits.history_rows;
            let base = Model::mandatory(model.geometry(), rows).current_model;
            model.footprint().saturating_sub(base)
        })
    }

    /// Gives up the model's oldest history chunk, never the one holding its
    /// newest page: false once nothing more can go (#119).
    pub(crate) fn shorten(&mut self) -> bool {
        self.model.as_mut().is_some_and(Model::shorten_history)
    }

    /// The retained cache, for read-only inspection once the session is no
    /// longer connected (#116): what the last applied restoration and the
    /// output after it left, from any generation; none before one applied.
    pub(crate) fn retained(&self) -> Option<View<'_>> {
        self.model.as_ref().filter(|_| self.cached).map(Model::view)
    }
}

#[cfg(test)]
mod tests;
