//! The monitor library as the web views' sessions are asked of it
//! ([`Sessions`]): each web view is a holder that takes nothing from
//! anyone by coming back ([`Returning::Retake`]) and takes control when
//! its user chooses a session (ADR 0019). What a web view reports of
//! itself is what the library is answered for its holder
//! ([`Consumer`]); for a holder that is no web view's, nothing is
//! painted, focused or placed.
use super::{
    View, history, keys,
    library::{
        self, Action, Authority, Canvas, Choice, Consumer, Control, Drive, Event, HolderId, Look,
        Monitor, Returning, SessionAt, Short, System, TakeControlScreen, toast::Toast,
    },
    linking::{Came, Linkings},
    links::Watch,
    opening,
    pulling::{self, Fetched},
    reference,
    saving::Saves,
    toasts::{Numbered, is_announcement},
    viewers::{Heard, Restored, Sessions, Standing, Unrestored, Viewer, Viewers},
};
use crate::{
    annotating::Save,
    asked::{Answer, Code, Refusal},
    deleting::Delete,
    linking::{Asked, Done},
    showing::{How, Kind, Presence, Viewing},
    snapshot::Snapshot,
};
use climon2_core::protocol::TerminalSize;
use climon2_monitor::command::Context;
use climon2_platform::clock;
use std::time::{Duration, Instant};

/// The monitor, and what it said of its sessions that the web views have
/// not heard yet.
pub(super) struct Stepped {
    pub(super) monitor: Monitor,
    heard: Vec<Heard>,
    /// The saves of annotations that wait for the monitor's answer.
    pub(super) saves: Saves<HolderId>,
    /// The time on the web monitor's clock, by which toasts are timed.
    pub(super) now: Instant,
    pub(super) toast: Numbered,
    /// What the relays were at the step before, by which link toasts are
    /// raised.
    pub(super) watch: Watch,
    /// What the web views asked of the relays (`linking`).
    pub(super) linking: Linkings,
    /// The control periods that the web monitor before this one
    /// remembered, each with its session's reference, until that session
    /// is listed (`restarting`).
    pub(super) recalled: Vec<(String, u64)>,
    /// The session whose clipboard copy the monitor fetches for a web view
    /// (`pulling`), until that has ended.
    pub(super) pulling: Option<SessionAt>,
    /// The copy that the monitor handed over, until the web views take it
    /// in the same turn.
    copied: Option<Box<[u8]>>,
}

impl Stepped {
    pub(super) fn new(monitor: Monitor) -> Self {
        Self {
            monitor,
            heard: Vec::new(),
            saves: Saves::default(),
            now: clock::epoch(),
            toast: Numbered::default(),
            watch: Watch::default(),
            linking: Linkings::default(),
            recalled: Vec::new(),
            pulling: None,
            copied: None,
        }
    }

    /// The web monitor's clock reads `now`.
    pub(super) fn reads(&mut self, now: Duration) {
        self.now = clock::epoch() + now;
    }

    /// Keeps what `events` say of a session's bytes, what they answer to a
    /// save of annotations, the clipboard copy that a web view asked for
    /// (`pulling`), and what they say of a pairing or of a change to a
    /// relay (`linking`). A bell is not taken from its event, which names
    /// no web view: each is asked for its own ([`Sessions::bell`]).
    pub(super) fn hears(&mut self, events: Vec<Event>) {
        events.into_iter().for_each(|event| self.hears_one(event));
    }

    /// Keeps what `event` says, each kind where it is read from.
    fn hears_one(&mut self, event: Event) {
        match event {
            Event::Annotations(id, annotated) => self.saves.heard(&id, annotated),
            Event::Clipboard(copy) => self.copied = Some(copy),
            Event::Link(news) => self.linking.heard(news),
            other => self.heard.extend(of_bytes(other)),
        }
    }

    /// The listed session with the session reference `session`.
    pub(super) fn listed(&self, session: &str) -> Option<SessionAt> {
        let mut ids = self.monitor.rows().into_iter().map(|row| row.id);
        ids.find(|id| reference(id) == session)
    }

    /// Asks `action` of the monitor for `holder`.
    pub(super) fn acts(
        &mut self,
        holder: HolderId,
        action: Action,
        views: &Viewers<HolderId>,
    ) -> Vec<Event> {
        self.monitor.act_for(holder, action, self.now, views)
    }
}

impl Stepped {
    /// What the monitor's fetch of a copy came to, if it ended: its copy,
    /// why it handed none over, or that its session is listed no longer,
    /// of which the monitor says nothing more.
    fn fetched(&mut self) -> Option<Fetched> {
        if let Some(copy) = self.copied.take() {
            return Some(Ok(copy));
        }
        if let Some((why, said)) = self.monitor.uncopied() {
            let code = pulling::code(why);
            return Some(Err(Refusal {
                code,
                text: Some(said),
            }));
        }
        let rows = self.monitor.rows();
        let listed = |id: &SessionAt| rows.iter().any(|row| row.id == *id);
        let gone = self.pulling.as_ref().is_some_and(|id| !listed(id));
        gone.then(|| Err(refusal(Code::Gone)))
    }
}

/// What `event` says of a session's bytes or its input, if it is about them.
fn of_bytes(event: Event) -> Option<Heard> {
    match event {
        Event::Presentation(id, bytes) => Some(Heard::Bytes(reference(&id), bytes)),
        Event::Superseded(id) => Some(Heard::Superseded(reference(&id))),
        other => of_input(&other),
    }
}

/// What `event` says of the input of a session, if it is about that.
fn of_input(event: &Event) -> Option<Heard> {
    match event {
        Event::Unsent(id) => Some(Heard::Unsent(reference(id))),
        Event::Unconfirmed(id) => Some(Heard::Unconfirmed(reference(id))),
        _ => None,
    }
}

/// A restoration of the library's, as the web views are given it.
fn restored(
    restoration: Result<library::Restoration, library::Unrestored>,
) -> Result<Restored, Unrestored> {
    match restoration {
        Ok(restoration) => Ok(Restored {
            size: (restoration.cols, restoration.rows),
            bytes: restoration.bytes,
            older_omitted: restoration.older_omitted,
        }),
        Err(library::Unrestored::Nothing) => Err(Unrestored::Nothing),
        Err(library::Unrestored::TooLarge { .. }) => Err(Unrestored::TooLarge),
    }
}

/// What the library is asked to do with input of `kind`: only keys are
/// ever kept for a session.
fn drive(kind: Kind, bytes: Vec<u8>) -> Drive {
    match kind {
        Kind::Keys => Drive::Input(bytes),
        Kind::Pointer => Drive::Pointer(bytes),
    }
}

/// The answer to a paste after which the library said `events`, and what
/// they say besides: it is not available when the library sent nothing of
/// it.
fn pasted(events: Vec<Event>) -> (Answer, Vec<Event>) {
    let mut answer = Ok(());
    let mut others = Vec::new();
    for event in events {
        match event {
            Event::Unsent(_) => answer = Err(refusal(Code::Unavailable)),
            other => others.push(other),
        }
    }
    (answer, others)
}

pub(super) fn refusal(code: Code) -> Refusal {
    Refusal { code, text: None }
}

impl Sessions for Stepped {
    type Holder = HolderId;

    fn reserve(&mut self, bytes: usize) -> Result<(), usize> {
        self.monitor.reserve(bytes).map_err(|Short(bytes)| bytes)
    }

    fn join(&mut self) -> HolderId {
        self.monitor.join(Returning::Retake)
    }

    fn part(&mut self, holder: HolderId) {
        self.monitor.part(holder);
        self.saves.parted(holder);
    }

    fn lapse(&mut self, holder: HolderId) {
        self.monitor.lapse(holder);
        self.saves.parted(holder);
    }

    /// A session that is not listed is gone. Any other is the web view's
    /// from now on: one that another web view shows is taken from it
    /// (`shared`), since the library refuses a choice to no holder that
    /// is there.
    fn select(&mut self, holder: HolderId, session: &str, views: &Viewers<HolderId>) -> Answer {
        let id = self.listed(session).ok_or(refusal(Code::Gone))?;
        let events = self.acts(holder, Action::Choose(Choice::Select(id)), views);
        self.hears(events);
        Ok(())
    }

    fn jump(&mut self, holder: HolderId, views: &Viewers<HolderId>) -> Result<String, Refusal> {
        self.jumps(holder, views)
    }

    /// Nothing is known of a session before the monitor's first look for
    /// sessions is over. One that is not listed then, or has ended, is no
    /// session to go to. Any other is the web view's from now on, and is
    /// taken from another web view and from no other client.
    fn reopen(&mut self, holder: HolderId, session: &str, views: &Viewers<HolderId>) -> bool {
        if self.monitor.starting().is_some() {
            return false;
        }
        if let Some(id) = opening::going(self.monitor.rows(), session) {
            let events = self.acts(holder, Action::Choose(Choice::Reopen(id)), views);
            self.hears(events);
        }
        true
    }

    fn rejoin(&mut self, holder: HolderId) {
        self.monitor.rejoin(holder, Returning::Retake);
    }

    /// Nothing is known of a session before the monitor's first look for
    /// sessions is over. One that is not listed then is no session to come
    /// back to. Any other is selected, one that has ended too, whose
    /// history the page showed or can show.
    fn come_back(&mut self, holder: HolderId, session: &str, views: &Viewers<HolderId>) -> bool {
        if self.monitor.starting().is_some() {
            return false;
        }
        if let Some(id) = self.listed(session) {
            let events = self.acts(holder, Action::Choose(Choice::Return(id)), views);
            self.hears(events);
        }
        true
    }

    fn take(&mut self, holder: HolderId, views: &Viewers<HolderId>) {
        let events = self.acts(holder, Action::Drive(Drive::TakeControl), views);
        self.hears(events);
    }

    fn acknowledge(&mut self, holder: HolderId, views: &Viewers<HolderId>) {
        let events = self.acts(holder, Action::Look(Look::Acknowledge), views);
        self.hears(events);
    }

    fn resize(&mut self, holder: HolderId, views: &Viewers<HolderId>) {
        let events = self.acts(holder, Action::Drive(Drive::Resize), views);
        self.hears(events);
    }

    fn typed(&mut self, holder: HolderId, kind: Kind, bytes: Vec<u8>, views: &Viewers<HolderId>) {
        let events = self.acts(holder, Action::Drive(drive(kind, bytes)), views);
        self.hears(events);
    }

    fn breaks(&mut self, holder: HolderId, views: &Viewers<HolderId>) {
        let events = self.acts(holder, Action::Drive(Drive::Break), views);
        self.hears(events);
    }

    /// The library brackets the paste and gives it to the session as that
    /// takes it. One that comes while the one before still goes is refused.
    fn paste(&mut self, holder: HolderId, bytes: Vec<u8>, views: &Viewers<HolderId>) -> Answer {
        let taking = self.monitor.taking_for(holder, views);
        taking.ok_or(refusal(Code::Unavailable))?;
        let events = self.acts(holder, Action::Drive(Drive::PasteWhole(bytes)), views);
        let (answer, others) = pasted(events);
        self.hears(others);
        answer
    }

    /// A session that is not listed is gone. Any other is asked of the
    /// library, whichever session the web view selected and whoever
    /// controls it: the library answers when it cannot be changed now.
    fn save(&mut self, holder: HolderId, save: Save, views: &Viewers<HolderId>) {
        let Some(id) = self.listed(&save.session) else {
            return self.saves.answers(holder, Err(refusal(Code::Gone)));
        };
        self.saves.awaits(holder, id.clone(), save.change.clone());
        let events = self.acts(holder, Action::Annotate(id, save.change), views);
        self.hears(events);
    }

    fn delete(&mut self, holder: HolderId, delete: Delete, views: &Viewers<HolderId>) -> Answer {
        self.deletes(holder, &delete, views)
    }

    fn saved(&mut self) -> Vec<(HolderId, Answer)> {
        self.saves.take()
    }

    fn link(
        &mut self,
        asker: (Viewing, HolderId),
        asked: Asked,
        views: &Viewers<HolderId>,
    ) -> Option<Answer> {
        self.links_as(asker, asked, views)
    }

    fn linked(&mut self) -> (Vec<Came>, Vec<Done>) {
        Stepped::linked(self)
    }

    /// One step, and the frame after it. A save of a session that is
    /// listed no longer is over. A session that is listed by now is
    /// recalled as the web monitor before this one remembered it
    /// (`restarting`), before any web view comes to it.
    fn step(&mut self, views: &Viewers<HolderId>) {
        let events = self.monitor.step(&System, views);
        self.hears(events);
        self.paired();
        self.recalls();
        self.links(views);
        let monitor = &self.monitor;
        let listed = || monitor.rows().into_iter().map(|row| row.id).collect();
        self.saves.lists(listed);
        self.seen(views);
    }

    /// A frame as the web views present it now: no session takes input or
    /// is viewed before the library heard that its picture is drawn.
    fn seen(&mut self, views: &Viewers<HolderId>) {
        self.monitor.frame(self.now, views);
        let events = self.monitor.painted(views);
        self.hears(events);
    }

    fn heard(&mut self) -> Vec<Heard> {
        std::mem::take(&mut self.heard)
    }

    fn standing(&self, holder: HolderId) -> Standing {
        let rows = self.monitor.rows();
        let Some(session) = self.monitor.session_for(holder, &rows) else {
            return Standing::default();
        };
        let authority = self.monitor.authority_for(holder);
        Shape::of(&session).stands(reference(session.id), authority)
    }

    fn availability(&self, holder: HolderId) -> String {
        keys::availability(self.monitor.availability_for(holder, &Context::default()))
    }

    fn now(&self) -> Duration {
        self.now.duration_since(clock::epoch())
    }

    fn toast(&mut self, holder: HolderId) -> Option<u64> {
        self.shows(holder)
    }

    fn toast_said(&self, holder: HolderId) -> Option<Toast> {
        self.monitor
            .toast_for(holder)
            .map(|(_, toast)| toast.clone())
    }

    fn toast_message(&self, holder: HolderId) -> String {
        self.says_toast(holder)
    }

    fn toasted(&mut self, holder: HolderId, how: How, views: &Viewers<HolderId>) {
        self.does(holder, how, views);
    }

    fn holds(&mut self, holder: HolderId) {
        self.monitor.holds_for(holder);
    }

    fn bell(&mut self, holder: HolderId) -> bool {
        self.monitor.bell_for(holder)
    }

    fn notice(&mut self, holder: HolderId, text: String, views: &Viewers<HolderId>) {
        self.notes(holder, text, views);
    }

    fn doubts(&mut self, holder: HolderId, session: &str, views: &Viewers<HolderId>) {
        self.doubted(holder, session, views);
    }

    fn announce(&mut self, holders: &[HolderId], text: String, views: &Viewers<HolderId>) {
        self.announces(holders, text, views);
    }

    /// The library's copy command, which is for the session that the web
    /// view of `holder` answers with ([`Consumer::highlighted`]).
    fn pull(&mut self, holder: HolderId, session: &str, views: &Viewers<HolderId>) -> Answer {
        let id = self.listed(session).ok_or(refusal(Code::Gone))?;
        self.pulling = Some(id);
        let events = self.acts(holder, Action::Choose(Choice::Copy), views);
        self.hears(events);
        Ok(())
    }

    fn pulled(&mut self) -> Option<Fetched> {
        let fetched = self.fetched();
        if fetched.is_some() {
            self.pulling = None;
        }
        fetched
    }

    fn snapshot(&self, holder: HolderId, limit: usize) -> Result<Snapshot, Refusal> {
        self.copy_of(holder, limit)
    }

    fn restoration(&mut self, holder: HolderId, budget: usize) -> Result<Restored, Unrestored> {
        let id = self.monitor.selected_for(holder).cloned();
        let id = id.ok_or(Unrestored::Nothing)?;
        restored(self.monitor.restoration(&id, budget))
    }
}

/// What a selected session's canvas shows, and the control this web
/// monitor has of it.
#[derive(Debug, Eq, PartialEq)]
pub(super) enum Shape {
    /// The session's own screen, or none yet, under this control.
    Screen(Option<Control>),
    /// Somebody else controls it, or another web view shows it: no
    /// content of it, and whether it was taken from this one.
    Placeholder(TakeControlScreen),
    /// What was kept of a session that is not connected or that ended,
    /// under this banner.
    History(String),
    /// No terminal content, what its row says, and what is done to reach
    /// it again.
    Nothing(String),
}

/// Each control, with the protocol's word for it.
const CONTROLS: [(Control, &str); 5] = [
    (Control::Acquiring, "acquiring"),
    (Control::Restoring, "restoring"),
    (Control::Controlling, "controlling"),
    (Control::NotControlling, "not_controlling"),
    (Control::Ended, "history"),
];

/// What the take control screen says of a session, in the words of the
/// terminal interface's placeholder (owner's decision on #1455, item 6):
/// that it is viewed elsewhere once another client or web view took it
/// from this one, and otherwise only that it is not controlled here.
fn placeholder(says: TakeControlScreen) -> &'static str {
    match says {
        TakeControlScreen::TakenOver => "This session is being viewed elsewhere.",
        TakeControlScreen::NotControlled => "This session is not controlled here.",
    }
}

/// The control that the library labels `label`.
fn labelled(label: &str) -> Option<Control> {
    let mut controls = CONTROLS.iter().map(|(control, _)| *control);
    controls.find(|control| control.label() == label)
}

/// The protocol's word for `control`.
fn word(control: Control) -> Option<&'static str> {
    let found = CONTROLS.iter().find(|(each, _)| *each == control);
    found.map(|(_, word)| *word)
}

impl Shape {
    /// The shape of `session`: its history, or its own screen, live or not
    /// there yet, where nothing is said in its place.
    pub(super) fn of(session: &library::Session<'_>) -> Self {
        if let Some(banner) = history::banner(session) {
            return Self::History(banner);
        }
        match session.canvas {
            Canvas::TakeControlScreen(says) => Self::Placeholder(says),
            Canvas::NoContent(status, recovery) => {
                Self::Nothing(history::stands(session.state, status, recovery))
            }
            _ => Self::Screen(labelled(session.control)),
        }
    }

    /// What the protocol's `selection` says of it: what is drawn in the
    /// session's place, its control state, and what to say there.
    fn says(&self) -> (&'static str, Option<&'static str>, Option<String>) {
        match self {
            Self::Screen(control) => ("live", control.and_then(word), None),
            Self::History(banner) => ("history", Some("history"), Some(banner.clone())),
            Self::Placeholder(says) => {
                let says = placeholder(*says).to_owned();
                ("placeholder", Some("not_controlling"), Some(says))
            }
            Self::Nothing(says) => ("empty", None, Some(says.clone())),
        }
    }

    /// How the session `session` stands, when the web monitor's authority
    /// over it is `authority`. Only a session that it controls with its
    /// restoration ready has a control period to draw in.
    pub(super) fn stands(self, session: String, authority: Option<Authority>) -> Standing {
        let (view, control, message) = self.says();
        let controlling = self == Self::Screen(Some(Control::Controlling));
        let period = authority.filter(|_| controlling);
        Standing {
            session: Some(session),
            view,
            control,
            message,
            period: period.map(|authority| (authority.generation, authority.period)),
            restoring: self == Self::Screen(Some(Control::Restoring)),
        }
    }
}

/// The library's word for how a web view presents its session.
fn presence(presence: Presence) -> library::Presence {
    match presence {
        Presence::Covered => library::Presence::Covered,
        Presence::Undrawn => library::Presence::Undrawn,
        Presence::Glanced => library::Presence::Glanced,
        Presence::Viewed => library::Presence::Viewed,
    }
}

/// One web view answers for its own holder. Where a toast goes is the web
/// view's to say: a toast that it shows is in the way of its session.
impl Consumer for Viewer<HolderId> {
    fn presence(&self) -> library::Presence {
        presence(Viewer::presence(self))
    }

    /// The library asks this for its copy command alone: the session that
    /// the web view's `clipboard_pull` names (`pulling`).
    fn highlighted(&self, rows: &[View]) -> Option<Option<SessionAt>> {
        pulling::highlighted(self.pulling.as_deref(), rows)
    }

    fn focused(&self) -> bool {
        Viewer::focused(self)
    }

    fn size(&self) -> Option<TerminalSize> {
        Viewer::size(self).map(|(cols, rows)| TerminalSize { cols, rows })
    }

    fn fits(&self, toast: &Toast) -> bool {
        self.has_room(is_announcement(toast))
    }

    fn obscures(&self, _: &Toast, _: Option<(u16, u16)>) -> bool {
        self.toast.shown
    }
}

/// The web views answer each for its own holder. For any other holder,
/// the one the monitor starts with among them, nothing is painted,
/// focused or placed: the web monitor shows a session only in a web view.
impl Consumer for Viewers<HolderId> {
    fn view(&self, holder: HolderId) -> Option<&dyn Consumer> {
        let mut viewers = self.views.values();
        let viewer = viewers.find(|viewer| viewer.holder == holder)?;
        Some(viewer)
    }

    fn presence(&self) -> library::Presence {
        library::Presence::Covered
    }

    fn highlighted(&self, _: &[View]) -> Option<Option<SessionAt>> {
        None
    }

    fn focused(&self) -> bool {
        false
    }

    fn size(&self) -> Option<TerminalSize> {
        None
    }

    fn fits(&self, _: &Toast) -> bool {
        false
    }

    fn obscures(&self, _: &Toast, _: Option<(u16, u16)>) -> bool {
        false
    }
}

#[cfg(test)]
pub(super) mod tests {
    // The monitor library as the web views' sessions are asked of it,
    // against a monitor on a home of the test's own. That home lists one
    // session whose daemon cannot be reached, so what needs a session that
    // runs is proved at the Web layer (`climon2-e2e/tests/web_show.rs`).
    // Each expectation is written from ADR 0011, ADR 0019 and the web view
    // protocol's pages for `selection` and `session_select`.
    use super::super::tests::{LOCAL, monitor, uncertain};
    use super::*;
    use crate::showing::{Ask, Exchange, Line, Listed, Request, tests::VIEWED};
    use climon2_test_term::give_up;
    use serde_json::{Value, json};

    /// A monitor that lists its one session, its web views, and where they
    /// ask.
    pub(in crate::library) struct Stood {
        _folder: climon2_test_home::TempHome,
        pub(in crate::library) stepped: Stepped,
        pub(in crate::library) views: Viewers<HolderId>,
        pub(in crate::library) exchange: Exchange,
    }

    impl Stood {
        pub(in crate::library) fn new() -> Self {
            Self::on(uncertain)
        }

        /// One on a home that `prepare` filled, which lists a session.
        pub(in crate::library) fn on(prepare: impl FnOnce(&std::path::Path)) -> Self {
            let (folder, monitor) = monitor(prepare);
            let mut stood = Self {
                _folder: folder,
                stepped: Stepped::new(monitor),
                views: Viewers::new(4096),
                exchange: Exchange::default(),
            };
            give_up::wait_for("the session to be listed", || {
                stood.turn();
                let listed = !stood.stepped.monitor.rows().is_empty();
                (listed && stood.stepped.monitor.starting().is_none()).then_some(())
            });
            stood
        }

        pub(in crate::library) fn turn(&mut self) {
            self.views.turn(&mut self.stepped, &self.exchange);
        }

        /// The home of its monitor.
        pub(in crate::library) fn home(&self) -> &std::path::Path {
            self._folder.path()
        }

        /// What the web view of `holder` answers about `toast`: whether it
        /// has room for it, and whether it is in the way of its session.
        pub(in crate::library) fn covers(&self, holder: HolderId, toast: &Toast) -> (bool, bool) {
            let view = self.views.view(holder).unwrap();
            (view.fits(toast), view.obscures(toast, Some((80, 24))))
        }

        /// What `line` is answered when it chooses `session`.
        fn chooses(&mut self, line: &Line, session: &str) -> Answer {
            line.ask(Ask::Request(Request::Select(session.to_owned())));
            self.turn();
            line.answer().unwrap()
        }
    }

    /// A web view is a holder of the monitor's from its `hello` until it
    /// is gone. It chooses a listed session by its session reference, and
    /// one that is not listed is gone.
    #[test]
    fn wmsg_03_a_session_is_chosen_by_its_reference_by_one_web_view() {
        let mut stood = Stood::new();
        // The monitor's own holder shows nothing, and is no web view's.
        assert_eq!(stood.stepped.monitor.holders(), [HolderId::SOLE]);
        let first = stood.exchange.line(VIEWED);
        stood.turn();
        assert_eq!(stood.stepped.monitor.holders().len(), 2);
        assert_eq!(stood.chooses(&first, "0000"), Err(refusal(Code::Gone)));
        assert_eq!(first.selection(), crate::showing::NO_SELECTION);
        assert_eq!(stood.chooses(&first, LOCAL), Ok(()));
        let told: Value = serde_json::from_str(&first.selection()).unwrap();
        let selection = json!({
            "type": "selection", "session": LOCAL, "view": "empty", "control": null,
            "message": "Unavailable", "older_omitted": false,
        });
        assert_eq!(told, selection);
        assert_eq!(first.next(usize::MAX), None, "nothing of it is drawn");

        // A session that is not connected is nobody's: another web view
        // is told the same of it.
        let second = stood.exchange.line(VIEWED);
        assert_eq!(stood.chooses(&second, LOCAL), Ok(()));
        assert_eq!(second.selection(), first.selection());
        assert_eq!(stood.stepped.monitor.holders().len(), 3);
        drop(first);
        stood.turn();
        assert_eq!(stood.stepped.monitor.holders().len(), 2);
        let holder = stood.stepped.monitor.holders()[1];
        assert!(
            stood.stepped.monitor.selected_for(holder).is_some(),
            "the second stays"
        );
    }

    /// WKEY-06: a web view that chose a session is told what can run for it,
    /// and one beside it that chose none is told as before.
    #[test]
    fn wkey_06_a_web_view_is_told_what_can_run_for_the_session_it_chose() {
        let mut stood = Stood::new();
        let [first, other] = [(); 2].map(|()| stood.exchange.line(VIEWED));
        stood.turn();
        let none = keys::unselected();
        assert_eq!(first.availability(), none);
        assert_eq!(stood.chooses(&first, LOCAL), Ok(()));
        let told: Value = serde_json::from_str(&first.availability()).unwrap();
        let why = |id: &str| {
            let mut commands = told["commands"].as_array().unwrap().iter();
            let command = commands.find(|command| command["id"] == id);
            command.map(|command| command["reason"].as_str().unwrap().to_owned())
        };
        assert_eq!(why("session.delete"), None, "{told}");
        let elsewhere = "Only on the take control screen".to_owned();
        assert_eq!(why("session.take_control"), Some(elsewhere));
        assert_eq!(other.availability(), none);
    }

    /// WLIM-02: what the web views may hold is reserved in the monitor's own
    /// account, which refuses to the byte what it has no room for.
    #[test]
    fn wlim_02_the_monitors_memory_is_what_web_views_reserve() {
        let Stood { mut stepped, .. } = Stood::new();
        let all = usize::try_from(i64::MAX).unwrap();
        let most = all - stepped.reserve(all).unwrap_err();
        assert_eq!(stepped.reserve(most + 1), Err(1));
        assert_eq!(stepped.reserve(most), Ok(()));
        let default = climon2_core::config::Limits::default();
        let total = usize::try_from(default.memory().total_bytes).unwrap();
        assert!(most < total && most > total / 2, "{most} of {total}");
    }

    /// Each web view answers the library for its own holder with what it
    /// reported, undrawn while it has drawn nothing. For a holder that is
    /// no web view's nothing is painted, focused or placed, and no toast
    /// has room. A web view that can be seen has room for one, and has it in
    /// the way once it shows it (`toasts`).
    #[test]
    fn a_web_view_answers_for_its_own_holder_and_nobody_for_any_other() {
        let mut stood = Stood::new();
        let _line = stood.exchange.line(VIEWED);
        stood.turn();
        let holder = stood.stepped.monitor.holders()[1];
        let toast = Toast {
            kind: climon2_monitor::toast::Kind::Notice,
            session: None,
            machine: None,
            label: "A notice".to_owned(),
            detail: None,
        };
        let views = &stood.views;
        assert!(views.view(HolderId::SOLE).is_none());
        let view = views.view(holder).unwrap();
        assert_eq!(view.presence(), library::Presence::Undrawn);
        assert!(view.focused());
        assert_eq!(view.size(), Some(TerminalSize { cols: 80, rows: 24 }));
        let nobody: &dyn Consumer = views;
        assert_eq!(nobody.presence(), library::Presence::Covered);
        assert!(!nobody.focused());
        assert_eq!(nobody.size(), None);
        for consumer in [view, nobody] {
            assert_eq!(consumer.highlighted(&[]), None);
            assert!(!consumer.obscures(&toast, None));
            assert!(!consumer.obscures(&toast, Some((80, 24))));
        }
        assert!(view.fits(&toast));
        assert!(!nobody.fits(&toast), "it has no room for a toast");
        let words = [
            Presence::Covered,
            Presence::Undrawn,
            Presence::Glanced,
            Presence::Viewed,
        ];
        let words = words.map(presence);
        let library = [
            library::Presence::Covered,
            library::Presence::Undrawn,
            library::Presence::Glanced,
            library::Presence::Viewed,
        ];
        assert_eq!(words, library);
    }

    /// A session that is not connected has nothing to restore, as has a
    /// holder that selected nothing. What the monitor says of a session's
    /// bytes is kept in order until it is asked for, by the session's
    /// reference, and nothing else is.
    #[test]
    fn what_the_monitor_says_of_a_sessions_bytes_is_heard_once() {
        let mut stood = Stood::new();
        let line = stood.exchange.line(VIEWED);
        stood.turn();
        let holder = stood.stepped.monitor.holders()[1];
        assert_eq!(
            stood.stepped.restoration(holder, 4096),
            Err(Unrestored::Nothing)
        );
        let nowhere = Standing {
            session: None,
            view: "none",
            control: None,
            message: None,
            period: None,
            restoring: false,
        };
        assert_eq!(stood.stepped.standing(holder), nowhere);
        assert_eq!(stood.chooses(&line, LOCAL), Ok(()));
        assert_eq!(
            stood.stepped.restoration(holder, 4096),
            Err(Unrestored::Nothing)
        );
        let id = stood.stepped.monitor.rows()[0].id.clone();
        stood.stepped.hears(vec![
            Event::Presentation(id.clone(), b"bytes".to_vec()),
            Event::Selected,
            Event::Superseded(id.clone()),
            Event::Unsent(id.clone()),
            Event::Unconfirmed(id),
        ]);
        let heard = [
            Heard::Bytes(LOCAL.to_owned(), b"bytes".to_vec()),
            Heard::Superseded(LOCAL.to_owned()),
            Heard::Unsent(LOCAL.to_owned()),
            Heard::Unconfirmed(LOCAL.to_owned()),
        ];
        assert_eq!(stood.stepped.heard(), heard);
        assert_eq!(stood.stepped.heard(), []);
    }

    /// A paste into a session that takes no input is not available. That
    /// one is typed, bracketed as its program asked, is proved at the Web
    /// layer.
    #[test]
    fn wterm_05_a_session_that_takes_no_input_takes_no_paste() {
        let mut stood = Stood::new();
        let line = stood.exchange.line(VIEWED);
        assert_eq!(stood.chooses(&line, LOCAL), Ok(()));
        let holder = stood.stepped.monitor.holders()[1];
        let pasted = stood.stepped.paste(holder, b"text".to_vec(), &stood.views);
        assert_eq!(pasted, Err(refusal(Code::Unavailable)));
        assert_eq!(stood.stepped.heard(), []);
    }

    /// A paste is refused when the library could not send it, which its
    /// answer says and nothing else does. What else came is still heard.
    #[test]
    fn wterm_06_a_paste_that_the_library_cannot_send_is_refused() {
        let stood = Stood::new();
        let id = stood.stepped.monitor.rows()[0].id.clone();
        let other = || vec![Event::Selected];
        let unsent = [vec![Event::Unsent(id)], other()].concat();
        let refused = Err(refusal(Code::Unavailable));
        assert_eq!(pasted(unsent), (refused, other()));
        assert_eq!(pasted(other()), (Ok(()), other()));
    }

    /// How a session stands for its web view, by what its canvas shows
    /// and the control this web monitor has of it (the protocol's
    /// `selection`). Only a session that this web monitor controls with
    /// its restoration ready has a control period to draw in.
    #[test]
    fn wterm_04_only_a_controlled_session_has_a_period_to_draw_in() {
        let authority = Authority {
            generation: 7,
            period: 3,
            restoration: 9,
        };
        let stands = |shape: Shape| shape.stands("0b7c".to_owned(), Some(authority));
        let said = |shape: Shape| {
            let stands = stands(shape);
            assert_eq!(stands.session.as_deref(), Some("0b7c"));
            (stands.view, stands.control, stands.message)
        };
        let screen = |control| Shape::Screen(Some(control));
        assert_eq!(said(Shape::Screen(None)), ("live", None, None));
        assert_eq!(
            said(screen(Control::Acquiring)),
            ("live", Some("acquiring"), None)
        );
        assert_eq!(
            said(screen(Control::Restoring)),
            ("live", Some("restoring"), None)
        );
        assert_eq!(
            said(screen(Control::Controlling)),
            ("live", Some("controlling"), None)
        );
        let not = Some("not_controlling");
        assert_eq!(said(screen(Control::NotControlling)), ("live", not, None));
        let taken = Shape::Placeholder(TakeControlScreen::TakenOver);
        let elsewhere = Some("This session is being viewed elsewhere.".to_owned());
        assert_eq!(said(taken), ("placeholder", not, elsewhere));
        let unheld = Shape::Placeholder(TakeControlScreen::NotControlled);
        let not_here = Some("This session is not controlled here.".to_owned());
        assert_eq!(said(unheld), ("placeholder", not, not_here));
        let history = Some("history");
        let lost = "Connection lost".to_owned();
        assert_eq!(
            said(Shape::History(lost.clone())),
            ("history", history, Some(lost.clone()))
        );
        assert_eq!(
            said(Shape::Nothing(lost.clone())),
            ("empty", None, Some(lost))
        );

        let controlled = stands(screen(Control::Controlling));
        assert_eq!(controlled.period, Some((7, 3)));
        assert!(!controlled.restoring);
        let unheld = Shape::Screen(Some(Control::Controlling)).stands(String::new(), None);
        assert_eq!(unheld.period, None);
        let restoring = stands(screen(Control::Restoring));
        assert_eq!((restoring.period, restoring.restoring), (None, true));
        for shape in [
            Shape::Screen(None),
            screen(Control::Acquiring),
            screen(Control::NotControlling),
            screen(Control::Ended),
            Shape::Placeholder(TakeControlScreen::TakenOver),
            Shape::Placeholder(TakeControlScreen::NotControlled),
            Shape::History(String::new()),
            Shape::Nothing(String::new()),
        ] {
            let stands = stands(shape);
            assert_eq!(
                (stands.period, stands.restoring),
                (None, false),
                "{stands:?}"
            );
        }
        // Each control is known by the label the library gives it.
        let labels = CONTROLS.map(|(control, _)| control.label());
        let known = [
            "Acquiring",
            "Restoring",
            "Controlling",
            "Not controlling",
            "Ended",
        ];
        assert_eq!(labels, known);
        assert_eq!(
            known.map(labelled),
            CONTROLS.map(|(control, _)| Some(control))
        );
        assert_eq!(labelled("Unknown"), None);
    }

    /// A session's shape is its canvas: its own screen, or none yet,
    /// under the control the library names; the placeholder; or no
    /// content, with what its row says.
    #[test]
    fn a_sessions_shape_is_what_its_canvas_shows() {
        use library::{Recovery, SessionState, annotations::Annotations};
        let id = SessionAt::local(climon2_core::SessionId::from_bytes([1; 16]));
        let annotations = Annotations::default();
        let shape = |control, state, canvas| {
            Shape::of(&library::Session {
                id: &id,
                label: "Alpha",
                status: "Succeeded",
                state,
                control,
                error: None,
                canvas,
                annotations: &annotations,
            })
        };
        let of = |control, canvas| shape(control, SessionState::Starting, canvas);
        let banner = "Succeeded \u{b7} read-only history".to_owned();
        assert_eq!(of("Ended", Canvas::Nothing), Shape::History(banner));
        for says in [
            TakeControlScreen::TakenOver,
            TakeControlScreen::NotControlled,
        ] {
            let placeholder = Canvas::TakeControlScreen(says);
            assert_eq!(of("Not controlling", placeholder), Shape::Placeholder(says));
        }
        let acquiring = Shape::Screen(Some(Control::Acquiring));
        assert_eq!(of("Acquiring", Canvas::Nothing), acquiring);
        assert_eq!(of("", Canvas::Nothing), Shape::Screen(None));
        // WSEL-10 (supplement): what is done to reach it again is said too.
        let retrying = Recovery::Retrying("Connection refused".to_owned());
        let rejected = Recovery::Rejected("Incompatible release".to_owned());
        for (state, status, recovery, says) in [
            (SessionState::Starting, "Starting", None, "Starting"),
            (
                SessionState::Starting,
                "Starting",
                Some(&retrying),
                "Disconnected · Reconnecting...",
            ),
            (
                SessionState::Unavailable,
                "Unavailable",
                Some(&rejected),
                "Unavailable · Not reconnecting: Incompatible release",
            ),
            (
                SessionState::Disconnected,
                "Disconnected",
                Some(&Recovery::Gone),
                "Session no longer exists",
            ),
        ] {
            let nothing = Canvas::NoContent(status, recovery);
            let shape = shape("Not controlling", state, nothing);
            assert_eq!(shape, Shape::Nothing(says.to_owned()));
        }
    }

    /// A save is answered once, whichever session its web view selected:
    /// `gone` for a session that is not listed, and for one whose
    /// annotations cannot be changed now what the library says of it, as
    /// the session's row says it too. A web view that is gone is answered
    /// nothing.
    #[test]
    fn a_save_is_answered_once_whatever_its_web_view_shows() {
        use crate::annotating::Save;
        use library::annotations::{Change, Color};
        let mut stood = Stood::new();
        let line = stood.exchange.line(VIEWED);
        let save = |session: &str| {
            let change = Change::new(None, Some(Some(Color::Red)), None).unwrap();
            let session = session.to_owned();
            Ask::Request(Request::Listed(Listed::Save(Save { session, change })))
        };
        let not_connected = || {
            Err(Refusal {
                code: Code::Unavailable,
                text: Some("Not connected".to_owned()),
            })
        };
        // It selected nothing.
        line.ask(save("0000"));
        stood.turn();
        assert_eq!(line.answer(), Some(Err(refusal(Code::Gone))));
        line.ask(save(LOCAL));
        stood.turn();
        assert_eq!(line.answer(), Some(not_connected()));
        stood.turn();
        assert_eq!(line.answer(), None, "it is answered once");
        // It selected the session.
        assert_eq!(stood.chooses(&line, LOCAL), Ok(()));
        line.ask(save(LOCAL));
        stood.turn();
        assert_eq!(line.answer(), Some(not_connected()));
        // One that is gone before its answer is left none, and the next
        // web view is not answered in its place.
        line.ask(save("0000"));
        drop(line);
        let next = stood.exchange.line(VIEWED);
        stood.turn();
        assert_eq!(next.answer(), None);
        assert_eq!(stood.stepped.saved(), []);
    }

    /// A web view that is away waits for no answer: the one that comes to
    /// its save is given to nobody, and another web view that waits for the
    /// same change has its own.
    #[test]
    fn a_web_view_that_is_away_waits_for_no_save() {
        use library::annotations::{Annotated, Change, Color};
        let mut stood = Stood::new();
        let id = stood.stepped.monitor.rows()[0].id.clone();
        let change = Change::new(None, Some(Some(Color::Red)), None).unwrap();
        let away = stood.stepped.join();
        let stays = stood.stepped.join();
        for holder in [away, stays] {
            let saves = &mut stood.stepped.saves;
            saves.awaits(holder, id.clone(), change.clone());
        }
        stood.stepped.lapse(away);
        let result = Ok(());
        let saved = Event::Annotations(id, Annotated::Saved { change, result });
        stood.stepped.hears(vec![saved]);
        assert_eq!(stood.stepped.saved(), [(stays, Ok(()))]);
    }

    /// A restoration of the library's is handed on with its size, and
    /// why there is none is said as it is. Only keys are asked of the
    /// library as input that it keeps.
    #[test]
    fn what_the_library_answers_is_handed_on_as_it_is() {
        let restoration = library::Restoration {
            cols: 90,
            rows: 20,
            bytes: b"bytes".to_vec(),
            older_omitted: true,
        };
        let handed = Restored {
            size: (90, 20),
            bytes: b"bytes".to_vec(),
            older_omitted: true,
        };
        assert_eq!(restored(Ok(restoration)), Ok(handed));
        let nothing = Err(library::Unrestored::Nothing);
        assert_eq!(restored(nothing), Err(Unrestored::Nothing));
        let large = library::Unrestored::TooLarge {
            needed: 9,
            budget: 8,
        };
        assert_eq!(restored(Err(large)), Err(Unrestored::TooLarge));

        assert_eq!(
            drive(Kind::Keys, b"k".to_vec()),
            Drive::Input(b"k".to_vec())
        );
        assert_eq!(
            drive(Kind::Pointer, b"m".to_vec()),
            Drive::Pointer(b"m".to_vec())
        );
    }
}
