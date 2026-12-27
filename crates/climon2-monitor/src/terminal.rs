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
use climon2_vt::{Geometry, Limits, Model, Parser, Rejected};

mod acquiring;
mod answers;
mod content;
mod failure;
mod held;
mod kept;
mod last;
mod opening;
mod pasting;
mod presenting;
mod report;
mod yielding;
use acquiring::Acquiring;
use failure::Failure;
use held::{Held, Phase, Readiness};
use kept::Kept;
use last::Last;
use opening::Opening;
use pasting::Pasting;
pub(crate) use presenting::Live;
use presenting::Presenting;
pub use presenting::{Restoration, Unrestored};
use report::Report;
use yielding::Yielding;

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
    /// The last screen of a session that is ending begins (#1913): it
    /// comes with no control, to a client that yielded the session.
    Last(Geometry),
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
    /// The client opened with `yield-v1` selected: a session no longer
    /// shown is yielded (ADR 0019).
    Yielding,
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
    /// The latest failure to show.
    error: Option<Failure>,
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
    /// Keys typed around a resize, until its restoration takes them.
    kept: Option<Kept>,
    /// The whole paste under way, until its last part is answered.
    pasting: Option<Pasting>,
    /// Input was refused, or a paste cut short, since the monitor last
    /// asked.
    unsent: bool,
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
    /// Whether control is taken as the session's client opens (#1963).
    opening: Opening,
    /// What the monitor remembers of the session once it stops showing it
    /// (ADR 0019).
    yielding: Yielding,
    /// A consumer's copy of the model, made from a restoration it asked
    /// for, and what that copy is to hear next (#1317).
    presenting: Presenting,
    /// The session's last screen, received without control (#1913).
    last: Last,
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
            kept: None,
            pasting: None,
            unsent: false,
            cached: false,
            rejection: None,
            dropped: false,
            taken: false,
            opening: Opening::default(),
            yielding: Yielding::default(),
            presenting: Presenting::default(),
            last: Last::default(),
        }
    }

    /// The session is shown, and control of it is asked for: what goes now
    /// ([`Terminal::ask`]).
    pub(crate) fn acquire(&mut self) -> Option<Request> {
        self.ask(Request::Acquire)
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
            Presentation::Complete => return self.complete().or_else(|| self.last_completes()),
            Presentation::Answered(request, answer) => return self.answered(request, answer),
            Presentation::Display(bytes) => self.display(parser, &bytes),
            other => self.reported(other),
        }
        None
    }

    /// `focus-v1` or `status-v1` support, the last screen's beginning, or
    /// a change of control.
    fn reported(&mut self, presentation: Presentation) {
        match presentation {
            Presentation::Focusable => self.focusable = true,
            Presentation::Viewable => self.viewable = true,
            Presentation::Yielding => self.yielding.offered(),
            other => self.shown(other),
        }
    }

    /// The last screen's beginning, or a change of control.
    fn shown(&mut self, presentation: Presentation) {
        match presentation {
            Presentation::Last(geometry) => self.last_begins(geometry),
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

    /// A grant is held, unless a Yield not yet answered ends it
    /// ([`Yielding::granted`]).
    fn granted(&mut self, authority: Authority, effective: Geometry) {
        if !self.yielding.granted() {
            return;
        }
        self.taken = false;
        if !self.dropped {
            self.opening = Opening::Free;
        }
        self.held = Some(Held {
            authority,
            effective,
            phase: Phase::Granted,
            live: false,
            resized: None,
            reached: false,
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
        let held = self.held.as_mut().filter(|_| self.finished.is_none());
        let (Some(held), Some(model)) = (held, self.model.as_mut()) else {
            return self.last_fed(parser, bytes);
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
            // Nothing that failed before matters now, but lost input.
            let period = Some(held.authority);
            self.error.take_if(|failure| !failure.lost_in(period));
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
            self.finished
                .get_or_insert(live || self.last == Last::Applied);
        } else {
            let open = *presentation != Presentation::Ended;
            self.last.abandon();
            self.acquiring = self.acquiring.ended(open);
            self.held = None;
            self.taken = *presentation == Presentation::Revoked(Revocation::Takeover);
            self.opening = self.opening.ended(self.taken, open);
            self.focusable &= open;
            self.viewable &= open;
            if !open {
                self.yielding.ended();
            }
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
            held.reach();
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
        held.takes_input().then_some(held.authority)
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

    pub(crate) fn control(&self) -> Control {
        if self.finished.is_some() {
            return Control::Ended;
        }
        match self.held {
            Some(held) => held.control(),
            None if self.awaits() => Control::Acquiring,
            None => Control::NotControlling,
        }
    }

    /// Whether another client took control from this monitor (#400): only
    /// then does its take control screen say the session is viewed elsewhere.
    pub(crate) fn taken_over(&self) -> bool {
        self.taken
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use climon2_vt::view::View;

    pub(super) const LIMITS: Limits = Limits {
        bytes: 64 << 20,
        history_rows: 1000,
        history_bytes: usize::MAX,
    };

    pub(super) fn authority(period: u64, restoration: u64) -> Authority {
        Authority {
            generation: 1,
            period,
            restoration,
        }
    }

    pub(super) fn geometry(cols: u16, rows: u16) -> Geometry {
        Geometry::for_host(cols, rows).unwrap()
    }

    pub(super) fn screen(terminal: &Terminal) -> Option<Vec<String>> {
        terminal.view().map(|view| {
            let climon2_vt::view::Screen::Normal { rows, .. } = view.screen() else {
                panic!("the normal screen");
            };
            rows.iter()
                .map(|row| {
                    let text: String = row
                        .cells()
                        .map(|cell| match cell.content {
                            climon2_vt::view::Content::Narrow(glyph)
                            | climon2_vt::view::Content::Wide(glyph) => glyph.character,
                            climon2_vt::view::Content::Spacer => ' ',
                        })
                        .collect();
                    text.trim_end().to_owned()
                })
                .collect()
        })
    }

    /// A terminal granted period 2 at 10x3 that applied restoration 3
    /// holding `text`; Ready for it has been returned.
    pub(super) fn restored(text: &[u8]) -> Terminal {
        let mut parser = Parser::new();
        let mut terminal = Terminal::new(LIMITS);
        let held = authority(2, 3);
        assert_eq!(terminal.acquire(), Some(Request::Acquire));
        terminal.present(&mut parser, Presentation::Granted(held, geometry(10, 3)));
        terminal.present(&mut parser, Presentation::Begin(held, geometry(10, 3)));
        terminal.present(&mut parser, Presentation::Display(text.to_vec()));
        assert_eq!(
            terminal.present(&mut parser, Presentation::Complete),
            Some(Request::Ready(held))
        );
        terminal
    }

    /// The text of `view`'s normal-screen row `index`, narrow characters
    /// only, trailing blanks trimmed.
    pub(super) fn row_text(view: &View<'_>, index: usize) -> String {
        let climon2_vt::view::Screen::Normal { rows, .. } = view.screen() else {
            panic!("the normal screen");
        };
        let text: String = rows
            .get(index)
            .unwrap()
            .cells()
            .filter_map(|cell| match cell.content {
                climon2_vt::view::Content::Narrow(glyph) => Some(glyph.character),
                _ => None,
            })
            .collect();
        text.trim_end().to_owned()
    }

    /// CTL-05 and COM-05 (pure supplement): Ready follows only the applied
    /// restoration; input additionally needs Ready accepted and a painted
    /// frame, in either order, and each of the three alone is not enough.
    #[test]
    fn ready_applied_and_painted_stay_distinct_and_input_needs_all_three() {
        let mut parser = Parser::new();
        let mut terminal = Terminal::new(LIMITS);
        let held = authority(2, 3);
        terminal.acquire();
        assert_eq!(terminal.control(), Control::Acquiring);
        terminal.present(&mut parser, Presentation::Granted(held, geometry(10, 3)));
        assert_eq!(terminal.control(), Control::Restoring);
        terminal.present(&mut parser, Presentation::Begin(held, geometry(10, 3)));
        terminal.present(&mut parser, Presentation::Display(b"hi".to_vec()));
        terminal.painted(true);
        assert_eq!(terminal.input(), None);
        assert_eq!(
            terminal.present(&mut parser, Presentation::Complete),
            Some(Request::Ready(held))
        );
        assert_eq!(terminal.input(), None, "applied alone");
        let ready = Presentation::Answered(Request::Ready(held), Ok(()));
        terminal.present(&mut parser, ready.clone());
        assert_eq!(terminal.input(), None, "applied and ready, not painted");
        terminal.painted(true);
        assert_eq!(terminal.input(), Some(held));
        assert_eq!(terminal.control(), Control::Controlling);

        let mut painted_first = restored(b"hi");
        painted_first.painted(true);
        assert_eq!(
            painted_first.input(),
            None,
            "applied and painted, not ready"
        );
        painted_first.present(&mut parser, ready);
        assert_eq!(painted_first.input(), Some(held));
    }

    /// CTL-05 (pure supplement): a Ready refused, or accepted for another
    /// restoration, never opens input, and Complete without a beginning
    /// sends no Ready.
    #[test]
    fn only_ready_accepted_for_the_applied_restoration_opens_input() {
        let mut parser = Parser::new();
        let held = authority(2, 3);
        let mut refused = restored(b"x");
        refused.painted(true);
        refused.present(
            &mut parser,
            Presentation::Answered(Request::Ready(held), Err("stale".into())),
        );
        assert_eq!(refused.input(), None);
        assert_eq!(refused.error(), Some("stale"));
        let mut other = restored(b"x");
        other.painted(true);
        other.present(
            &mut parser,
            Presentation::Answered(Request::Ready(authority(2, 4)), Ok(())),
        );
        assert_eq!(other.input(), None);
        let mut granted = Terminal::new(LIMITS);
        granted.present(&mut parser, Presentation::Granted(held, geometry(10, 3)));
        assert_eq!(granted.present(&mut parser, Presentation::Complete), None);
        let mut idle = Terminal::new(LIMITS);
        idle.present(
            &mut parser,
            Presentation::Answered(Request::Ready(held), Ok(())),
        );
        assert_eq!(idle.input(), None);
    }

    /// TRM-04 and COM-05 (pure supplement): a staged restoration never shows
    /// while it builds; the last coherent frame does, and the new one
    /// replaces it whole once applied. A superseded restoration never becomes
    /// current, and a new beginning closes input until its own Ready.
    #[test]
    fn a_restoration_replaces_the_model_whole_only_once_applied() {
        let mut parser = Parser::new();
        let mut terminal = restored(b"old\r\nrows");
        let ready = authority(2, 3);
        terminal.present(
            &mut parser,
            Presentation::Answered(Request::Ready(ready), Ok(())),
        );
        terminal.painted(true);
        let newer = authority(2, 4);
        terminal.present(&mut parser, Presentation::Begin(newer, geometry(10, 3)));
        assert_eq!(terminal.input(), None);
        terminal.present(&mut parser, Presentation::Display(b"superseded".to_vec()));
        assert_eq!(screen(&terminal).unwrap(), ["old", "rows", ""]);
        let newest = authority(2, 5);
        terminal.present(&mut parser, Presentation::Begin(newest, geometry(10, 3)));
        terminal.present(&mut parser, Presentation::Display(b"new".to_vec()));
        assert_eq!(screen(&terminal).unwrap(), ["old", "rows", ""]);
        assert_eq!(
            terminal.present(&mut parser, Presentation::Complete),
            Some(Request::Ready(newest))
        );
        assert_eq!(screen(&terminal).unwrap(), ["new", "", ""]);
    }

    /// Carried from #76 (owner decision, 2026-11-13): a Display at a
    /// geometry the model does not have marks the model stale instead of
    /// reflowing it; it keeps its frame, closes input and takes no more
    /// bytes until the next restoration replaces it. At the model's own
    /// geometry, live bytes apply.
    #[test]
    fn a_display_at_a_geometry_the_model_lacks_marks_it_stale_until_restored() {
        let mut parser = Parser::new();
        let held = authority(2, 3);
        let mut terminal = restored(b"kept");
        terminal.present(
            &mut parser,
            Presentation::Answered(Request::Ready(held), Ok(())),
        );
        terminal.painted(true);
        terminal.present(&mut parser, Presentation::Geometry(geometry(10, 3)));
        terminal.present(&mut parser, Presentation::Display(b"!".to_vec()));
        assert_eq!(screen(&terminal).unwrap(), ["kept!", "", ""]);
        assert_eq!(terminal.input(), Some(held));
        terminal.present(&mut parser, Presentation::Geometry(geometry(12, 3)));
        terminal.present(&mut parser, Presentation::Display(b"lost".to_vec()));
        terminal.present(&mut parser, Presentation::Geometry(geometry(10, 3)));
        terminal.present(&mut parser, Presentation::Display(b"also".to_vec()));
        assert_eq!(screen(&terminal).unwrap(), ["kept!", "", ""]);
        assert_eq!(terminal.input(), None);
        assert_eq!(terminal.control(), Control::Restoring);
        terminal.present(&mut parser, Presentation::Complete);
        assert_eq!(screen(&terminal).unwrap(), ["kept!", "", ""]);
        let next = authority(2, 4);
        terminal.present(&mut parser, Presentation::Begin(next, geometry(12, 3)));
        terminal.present(&mut parser, Presentation::Display(b"fresh".to_vec()));
        assert_eq!(
            terminal.present(&mut parser, Presentation::Complete),
            Some(Request::Ready(next))
        );
        assert_eq!(screen(&terminal).unwrap(), ["fresh", "", ""]);
    }

    /// Enter "never exposing cached output": once control is revoked or the
    /// connection ends, the model is a cache and is not shown, and a new
    /// grant shows nothing until its own restoration is applied.
    #[test]
    fn a_cache_from_an_earlier_period_is_never_shown() {
        let mut parser = Parser::new();
        for end in [
            Presentation::Revoked(Revocation::Takeover),
            Presentation::Ended,
        ] {
            let mut terminal = restored(b"cached");
            assert!(terminal.view().is_some());
            terminal.present(&mut parser, end);
            assert!(terminal.view().is_none());
            assert_eq!(terminal.control(), Control::NotControlling);
            terminal.present(&mut parser, Presentation::Display(b"x".to_vec()));
            assert_eq!(terminal.present(&mut parser, Presentation::Complete), None);
            terminal.acquire();
            let again = authority(5, 6);
            terminal.present(&mut parser, Presentation::Granted(again, geometry(10, 3)));
            terminal.present(&mut parser, Presentation::Begin(again, geometry(10, 3)));
            assert!(terminal.view().is_none());
            terminal.present(&mut parser, Presentation::Display(b"live".to_vec()));
            assert_eq!(
                terminal.present(&mut parser, Presentation::Complete),
                Some(Request::Ready(again))
            );
            assert_eq!(screen(&terminal).unwrap(), ["live", "", ""]);
        }
    }

    /// #400: only a takeover's revocation says another client took control;
    /// a session never controlled, one whose connection ended, one revoked
    /// because it is ending or for an unknown reason, one granted again on
    /// request, and one handed back when the client that took it left was
    /// not taken over, and the command's end changes nothing.
    #[test]
    fn only_a_takeover_takes_control_over() {
        let mut parser = Parser::new();
        let mut terminal = Terminal::new(LIMITS);
        assert!(!terminal.taken_over());
        terminal.present(&mut parser, Presentation::Ended);
        assert!(!terminal.taken_over());
        for why in [Revocation::Ending, Revocation::Unknown] {
            let mut revoked = restored(b"held");
            revoked.present(&mut parser, Presentation::Revoked(why));
            assert_eq!(revoked.control(), Control::NotControlling, "{why:?}");
            assert!(!revoked.taken_over(), "{why:?}");
        }
        let mut terminal = restored(b"held");
        assert!(!terminal.taken_over());
        terminal.present(&mut parser, Presentation::Revoked(Revocation::Takeover));
        assert!(terminal.taken_over());
        terminal.present(&mut parser, Presentation::Final);
        assert!(terminal.taken_over());
        let mut terminal = restored(b"held");
        terminal.present(&mut parser, Presentation::Revoked(Revocation::Takeover));
        terminal.acquire();
        assert!(terminal.taken_over());
        let again = authority(5, 6);
        terminal.present(&mut parser, Presentation::Granted(again, geometry(10, 3)));
        assert!(!terminal.taken_over());
        terminal.present(&mut parser, Presentation::Revoked(Revocation::Takeover));
        assert!(terminal.taken_over());
        // The daemon hands control back, unasked, once the client that took
        // it leaves and this monitor controlled most recently.
        let handed = authority(6, 7);
        terminal.present(&mut parser, Presentation::Granted(handed, geometry(10, 3)));
        assert!(!terminal.taken_over());
        terminal.present(&mut parser, Presentation::Revoked(Revocation::Takeover));
        terminal.present(&mut parser, Presentation::Ended);
        assert!(!terminal.taken_over());
    }

    /// REC-02 (pure supplement, #116): a terminal keeps its last applied
    /// restoration, and the output after it, as a read-only cache once its
    /// control or connection ends, from one generation to the next; a
    /// terminal that never applied one, staged or not, has no cache.
    #[test]
    fn the_last_applied_content_is_retained_read_only() {
        let mut parser = Parser::new();
        let retained = |terminal: &Terminal| {
            let view = terminal.retained()?;
            let climon2_vt::view::Screen::Normal { rows, .. } = view.screen() else {
                panic!("the normal screen");
            };
            let first = rows.iter().next()?;
            let text: String = first
                .cells()
                .filter_map(|cell| match cell.content {
                    climon2_vt::view::Content::Narrow(glyph) => Some(glyph.character),
                    _ => None,
                })
                .collect();
            Some(text.trim_end().to_owned())
        };
        let mut never = Terminal::new(LIMITS);
        assert_eq!(retained(&never), None);
        let held = authority(2, 3);
        never.present(&mut parser, Presentation::Granted(held, geometry(10, 3)));
        never.present(&mut parser, Presentation::Begin(held, geometry(10, 3)));
        never.present(&mut parser, Presentation::Display(b"staged".to_vec()));
        never.present(&mut parser, Presentation::Ended);
        assert_eq!(retained(&never), None);
        let mut terminal = restored(b"cache");
        terminal.present(&mut parser, Presentation::Display(b" more".to_vec()));
        terminal.present(&mut parser, Presentation::Ended);
        assert!(terminal.view().is_none());
        assert_eq!(retained(&terminal).as_deref(), Some("cache more"));
        let fresh = Authority {
            generation: 2,
            period: 1,
            restoration: 1,
        };
        terminal.present(&mut parser, Presentation::Granted(fresh, geometry(10, 3)));
        terminal.present(&mut parser, Presentation::Begin(fresh, geometry(10, 3)));
        terminal.present(&mut parser, Presentation::Display(b"next".to_vec()));
        assert_eq!(retained(&terminal).as_deref(), Some("cache more"));
        terminal.present(&mut parser, Presentation::Complete);
        terminal.present(&mut parser, Presentation::Revoked(Revocation::Takeover));
        assert_eq!(retained(&terminal).as_deref(), Some("next"));
    }

    /// #94 and the #89 notes: a finished session's view freezes at its
    /// Command final: the last output and the release that follow change
    /// nothing, a staged restoration is abandoned, input closes, and the
    /// frozen view still shows after revocation.
    #[test]
    fn the_view_freezes_at_the_command_final() {
        let mut parser = Parser::new();
        let held = authority(2, 3);
        let mut terminal = restored(b"done");
        terminal.present(
            &mut parser,
            Presentation::Answered(Request::Ready(held), Ok(())),
        );
        terminal.painted(true);
        terminal.present(&mut parser, Presentation::Final);
        assert_eq!(terminal.input(), None);
        assert_eq!(terminal.control(), Control::Ended);
        terminal.present(
            &mut parser,
            Presentation::Display(b"\x1b[2Jreleased".to_vec()),
        );
        terminal.present(
            &mut parser,
            Presentation::Begin(authority(2, 4), geometry(10, 3)),
        );
        assert_eq!(terminal.present(&mut parser, Presentation::Complete), None);
        terminal.present(&mut parser, Presentation::Revoked(Revocation::Takeover));
        terminal.present(&mut parser, Presentation::Final);
        assert_eq!(screen(&terminal).unwrap(), ["done", "", ""]);
        assert_eq!(terminal.control(), Control::Ended);

        let mut staged = restored(b"seen");
        staged.present(
            &mut parser,
            Presentation::Begin(authority(2, 4), geometry(10, 3)),
        );
        staged.present(&mut parser, Presentation::Display(b"unseen".to_vec()));
        staged.present(&mut parser, Presentation::Final);
        assert_eq!(staged.present(&mut parser, Presentation::Complete), None);
        assert_eq!(screen(&staged).unwrap(), ["seen", "", ""]);
    }

    /// The owner's final-view rule (2026-11-14) with terminal-integration.md
    /// ("a model from an earlier control period is never shown"): a Command
    /// final after revocation, or while the period's first restoration is
    /// still staged, freezes no view: neither the earlier period's cache nor
    /// a blank model made up for the staging is shown.
    #[test]
    fn a_command_final_without_a_live_model_shows_no_view() {
        let mut parser = Parser::new();
        let mut revoked = restored(b"cached");
        revoked.present(&mut parser, Presentation::Revoked(Revocation::Takeover));
        revoked.present(&mut parser, Presentation::Final);
        assert!(revoked.view().is_none());
        assert_eq!(revoked.control(), Control::Ended);

        let mut first = Terminal::new(LIMITS);
        let held = authority(2, 3);
        first.acquire();
        first.present(&mut parser, Presentation::Granted(held, geometry(10, 3)));
        first.present(&mut parser, Presentation::Begin(held, geometry(10, 3)));
        first.present(&mut parser, Presentation::Display(b"partial".to_vec()));
        first.present(&mut parser, Presentation::Final);
        assert_eq!(first.present(&mut parser, Presentation::Complete), None);
        assert!(first.view().is_none());

        let mut again = restored(b"cached");
        again.present(&mut parser, Presentation::Revoked(Revocation::Takeover));
        again.acquire();
        let next = authority(4, 5);
        again.present(&mut parser, Presentation::Granted(next, geometry(10, 3)));
        again.present(&mut parser, Presentation::Begin(next, geometry(10, 3)));
        again.present(&mut parser, Presentation::Display(b"partial".to_vec()));
        again.present(&mut parser, Presentation::Final);
        again.present(&mut parser, Presentation::Revoked(Revocation::Takeover));
        assert!(again.view().is_none());
    }

    /// Review of 8582801 (painted is not sticky): input needs the frame on
    /// the host to show the applied restoration now. A frame that does not
    /// (covered, too small, or another session selected) closes input until
    /// a frame shows it again.
    #[test]
    fn a_frame_that_stops_showing_the_restoration_closes_input() {
        let mut parser = Parser::new();
        let held = authority(2, 3);
        let mut terminal = restored(b"x");
        terminal.present(
            &mut parser,
            Presentation::Answered(Request::Ready(held), Ok(())),
        );
        terminal.painted(true);
        assert_eq!(terminal.input(), Some(held));
        terminal.painted(false);
        assert_eq!(terminal.input(), None);
        terminal.painted(true);
        assert_eq!(terminal.input(), Some(held));
    }

    /// Owner decision (2026-11-14, follow-up): the control label follows
    /// control and restoration only, never visibility. Controlling once the
    /// period's restoration is applied and its Ready accepted, painted or
    /// not; Restoring before that, whatever the frame shows.
    #[test]
    fn the_control_label_ignores_whether_the_canvas_shows() {
        let mut parser = Parser::new();
        let held = authority(2, 3);
        let mut terminal = restored(b"x");
        terminal.painted(true);
        assert_eq!(terminal.control(), Control::Restoring, "Ready unanswered");
        terminal.present(
            &mut parser,
            Presentation::Answered(Request::Ready(held), Ok(())),
        );
        for shown in [false, true, false] {
            terminal.painted(shown);
            assert_eq!(terminal.control(), Control::Controlling, "shown {shown}");
        }
        terminal.present(
            &mut parser,
            Presentation::Begin(authority(2, 4), geometry(10, 3)),
        );
        assert_eq!(terminal.control(), Control::Restoring);
    }

    /// CTL-05 (pure supplement): a finished session is sent no Resize.
    #[test]
    fn a_finished_session_is_sent_no_resize() {
        let mut parser = Parser::new();
        let mut terminal = restored(b"x");
        terminal.present(&mut parser, Presentation::Final);
        assert_eq!(terminal.resize(TerminalSize { cols: 80, rows: 23 }), None);
    }

    /// CTL-05 (pure supplement): Resize goes once per grant and desire,
    /// under the held authority, and never without control.
    #[test]
    fn resize_follows_every_grant_and_each_new_desire_only_while_controlling() {
        let mut parser = Parser::new();
        let desire = TerminalSize { cols: 80, rows: 23 };
        let mut terminal = Terminal::new(LIMITS);
        assert_eq!(terminal.resize(desire), None);
        let first = authority(2, 3);
        terminal.present(&mut parser, Presentation::Granted(first, geometry(10, 3)));
        assert_eq!(
            terminal.resize(desire),
            Some(Request::Resize(first, desire))
        );
        assert_eq!(terminal.resize(desire), None);
        let wider = TerminalSize { cols: 81, rows: 23 };
        assert_eq!(terminal.resize(wider), Some(Request::Resize(first, wider)));
        let second = authority(4, 5);
        terminal.present(&mut parser, Presentation::Granted(second, geometry(10, 3)));
        assert_eq!(terminal.resize(wider), Some(Request::Resize(second, wider)));
        terminal.present(&mut parser, Presentation::Revoked(Revocation::Takeover));
        assert_eq!(terminal.resize(desire), None);
    }
}
