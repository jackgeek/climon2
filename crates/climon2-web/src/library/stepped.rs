//! The monitor library as the web views' sessions are asked of it
//! ([`Sessions`]): each web view is a holder that takes nothing from
//! anyone by coming back ([`Returning::Retake`]) and takes control when
//! its user chooses a session (ADR 0019). What a web view reports of
//! itself is what the library is answered for its holder
//! ([`Consumer`]); for a holder that is no web view's, nothing is
//! painted, focused or placed.
use super::{
    View,
    library::{
        self, Action, Authority, Canvas, Choice, Clock, Consumer, Control, Drive, Event, HolderId,
        Monitor, Returning, Session, SessionAt, System, toast::Toast,
    },
    reference,
    viewers::{Heard, Restored, Sessions, Standing, Unrestored, Viewer, Viewers},
};
use crate::{
    asked::{Answer, Code, Refusal},
    showing::{Kind, Presence},
};
use climon2_core::protocol::TerminalSize;

/// The monitor, and what it said of its sessions that the web views have
/// not heard yet.
pub(super) struct Stepped {
    pub(super) monitor: Monitor,
    heard: Vec<Heard>,
}

impl Stepped {
    pub(super) fn new(monitor: Monitor) -> Self {
        Self {
            monitor,
            heard: Vec::new(),
        }
    }

    /// Keeps what `events` say of a session's bytes. The other events are
    /// about what no web view has yet: a toast, a bell, a copy.
    fn hears(&mut self, events: Vec<Event>) {
        let heard = events.into_iter().filter_map(|event| match event {
            Event::Presentation(id, bytes) => Some(Heard::Bytes(reference(&id), bytes)),
            Event::Superseded(id) => Some(Heard::Superseded(reference(&id))),
            _ => None,
        });
        self.heard.extend(heard);
    }

    /// The listed session with the session reference `session`.
    fn listed(&self, session: &str) -> Option<SessionAt> {
        let mut ids = self.monitor.rows().into_iter().map(|row| row.id);
        ids.find(|id| reference(id) == session)
    }

    /// Asks `action` of the monitor for `holder`.
    fn acts(&mut self, holder: HolderId, action: Action, views: &Viewers<HolderId>) -> Vec<Event> {
        self.monitor.act_for(holder, action, System.now(), views)
    }
}

fn refusal(code: Code) -> Refusal {
    Refusal { code, text: None }
}

impl Sessions for Stepped {
    type Holder = HolderId;

    fn join(&mut self) -> HolderId {
        self.monitor.join(Returning::Retake)
    }

    fn part(&mut self, holder: HolderId) {
        self.monitor.part(holder);
    }

    /// A session that is not listed is gone. One that another web view
    /// shows is refused until web views share a session
    /// ([#1368](https://github.com/jackgeek/climon2/issues/1368)).
    fn select(&mut self, holder: HolderId, session: &str, views: &Viewers<HolderId>) -> Answer {
        let id = self.listed(session).ok_or(refusal(Code::Gone))?;
        let events = self.acts(holder, Action::Choose(Choice::Select(id)), views);
        let refused = |event: &Event| match event {
            Event::Refused { holder: whom, .. } => *whom == holder,
            _ => false,
        };
        let refused = events.iter().any(refused);
        self.hears(events);
        if refused {
            return Err(refusal(Code::Unavailable));
        }
        Ok(())
    }

    fn take(&mut self, holder: HolderId, views: &Viewers<HolderId>) {
        let events = self.acts(holder, Action::Drive(Drive::TakeControl), views);
        self.hears(events);
    }

    fn resize(&mut self, holder: HolderId, views: &Viewers<HolderId>) {
        let events = self.acts(holder, Action::Drive(Drive::Resize), views);
        self.hears(events);
    }

    fn typed(&mut self, holder: HolderId, kind: Kind, bytes: Vec<u8>, views: &Viewers<HolderId>) {
        let drive = match kind {
            Kind::Keys => Drive::Input(bytes),
            Kind::Pointer => Drive::Pointer(bytes),
        };
        let events = self.acts(holder, Action::Drive(drive), views);
        self.hears(events);
    }

    /// One step, and the frame after it.
    fn step(&mut self, views: &Viewers<HolderId>) {
        let events = self.monitor.step(&System, views);
        self.hears(events);
        self.seen(views);
    }

    /// A frame as the web views present it now: no session takes input or
    /// is viewed before the library heard that its picture is drawn.
    fn seen(&mut self, views: &Viewers<HolderId>) {
        self.monitor.frame(System.now(), views);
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
        let shape = Shape::of(&session);
        let authority = self.monitor.authority_for(holder);
        shape.stands(reference(session.id), authority)
    }

    fn restoration(&mut self, holder: HolderId, budget: usize) -> Result<Restored, Unrestored> {
        let id = self.monitor.selected_for(holder).cloned();
        let id = id.ok_or(Unrestored::Nothing)?;
        let restoration = self.monitor.restoration(&id, budget);
        let restoration = restoration.map_err(|unrestored| match unrestored {
            library::Unrestored::Nothing => Unrestored::Nothing,
            library::Unrestored::TooLarge { .. } => Unrestored::TooLarge,
        })?;
        Ok(Restored {
            size: (restoration.cols, restoration.rows),
            bytes: restoration.bytes,
            older_omitted: restoration.older_omitted,
        })
    }
}

/// What a selected session's canvas shows, and the control this web
/// monitor has of it.
#[derive(Debug, Eq, PartialEq)]
pub(super) enum Shape {
    /// The session's own screen, or none yet, under this control.
    Screen(Option<Control>),
    /// Somebody else controls it: no content of it.
    Placeholder,
    /// What was kept of a session that is not connected, and what its
    /// recovery says.
    Kept(Option<String>),
    /// No terminal content, and what its row says.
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

impl Shape {
    fn of(session: &Session<'_>) -> Self {
        let mut controls = CONTROLS.iter().map(|(control, _)| *control);
        let control = controls.find(|control| control.label() == session.control);
        match &session.canvas {
            Canvas::View(_) | Canvas::Nothing => Self::Screen(control),
            Canvas::Placeholder(_) => Self::Placeholder,
            Canvas::Retained(_, recovery) => {
                Self::Kept(recovery.map(|recovery| library::diagnostic(recovery).to_owned()))
            }
            Canvas::NoContent(status, _) => Self::Nothing((*status).to_owned()),
        }
    }

    /// How the session `session` stands, when the web monitor's authority
    /// over it is `authority`. A screen is live while its command runs,
    /// and history once it ended, as is what was kept of a session that is
    /// not connected. Showing history comes with a later ticket: so far it
    /// is only said.
    pub(super) fn stands(self, session: String, authority: Option<Authority>) -> Standing {
        let word = |control: Control| CONTROLS.iter().find(|(each, _)| *each == control);
        let (view, control, message) = match &self {
            Self::Screen(Some(Control::Ended)) | Self::Kept(None) => {
                ("history", Some("history"), None)
            }
            Self::Kept(Some(says)) => ("history", Some("history"), Some(says.clone())),
            Self::Screen(control) => {
                let word = control.and_then(word).map(|(_, word)| *word);
                ("live", word, None)
            }
            Self::Placeholder => ("placeholder", Some("not_controlling"), None),
            Self::Nothing(says) => ("empty", None, Some(says.clone())),
        };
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
        Presence::Glanced => library::Presence::Glanced,
        Presence::Viewed => library::Presence::Viewed,
    }
}

/// One web view answers for its own holder. It shows no toast yet, so
/// none has room and none covers its session.
impl Consumer for Viewer<HolderId> {
    fn presence(&self) -> library::Presence {
        presence(Viewer::presence(self))
    }

    fn highlighted(&self, _: &[View]) -> Option<Option<SessionAt>> {
        None
    }

    fn focused(&self) -> bool {
        Viewer::focused(self)
    }

    fn size(&self) -> Option<TerminalSize> {
        Viewer::size(self).map(|(cols, rows)| TerminalSize { cols, rows })
    }

    fn fits(&self, _: &Toast) -> bool {
        false
    }

    fn obscures(&self, _: &Toast, _: Option<(u16, u16)>) -> bool {
        false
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
mod tests {
    // The monitor library as the web views' sessions are asked of it,
    // against a monitor on a home of the test's own. That home lists one
    // session whose daemon cannot be reached, so what needs a session that
    // runs is proved at the Web layer (`climon2-e2e/tests/web_show.rs`).
    // Each expectation is written from ADR 0011, ADR 0019 and the web view
    // protocol's pages for `selection` and `session_select`.
    use super::super::tests::{LOCAL, monitor, uncertain};
    use super::*;
    use crate::showing::{Ask, Exchange, Line, tests::VIEWED};
    use climon2_test_term::give_up;
    use serde_json::{Value, json};

    /// A monitor that lists its one session, its web views, and where they
    /// ask.
    struct Stood {
        _folder: tempfile::TempDir,
        stepped: Stepped,
        views: Viewers<HolderId>,
        exchange: Exchange,
    }

    impl Stood {
        fn new() -> Self {
            let (folder, monitor) = monitor(uncertain);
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

        fn turn(&mut self) {
            self.views.turn(&mut self.stepped, &self.exchange);
        }

        /// What `line` is answered when it chooses `session`.
        fn chooses(&mut self, line: &Line, session: &str) -> Answer {
            line.ask(Ask::Select(session.to_owned()));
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
        assert_eq!(first.next(), None, "nothing of it is drawn");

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

    /// Each web view answers the library for its own holder with what it
    /// reported, covered while it has drawn nothing. For a holder that is
    /// no web view's nothing is painted, focused or placed, and no toast
    /// has room anywhere.
    #[test]
    fn a_web_view_answers_for_its_own_holder_and_nobody_for_any_other() {
        let mut stood = Stood::new();
        let _line = stood.exchange.line(VIEWED);
        stood.turn();
        let holder = stood.stepped.monitor.holders()[1];
        let toast = Toast {
            kind: climon2_monitor::toast::Kind::Notice,
            session: None,
            label: "A notice".to_owned(),
            detail: None,
        };
        let views = &stood.views;
        assert!(views.view(HolderId::SOLE).is_none());
        let view = views.view(holder).unwrap();
        assert_eq!(view.presence(), library::Presence::Covered);
        assert!(view.focused());
        assert_eq!(view.size(), Some(TerminalSize { cols: 80, rows: 24 }));
        let nobody: &dyn Consumer = views;
        assert_eq!(nobody.presence(), library::Presence::Covered);
        assert!(!nobody.focused());
        assert_eq!(nobody.size(), None);
        for consumer in [view, nobody] {
            assert_eq!(consumer.highlighted(&[]), None);
            assert!(!consumer.fits(&toast), "it has no room for a toast");
            assert!(!consumer.obscures(&toast, None));
            assert!(!consumer.obscures(&toast, Some((80, 24))));
        }
        let words = [Presence::Covered, Presence::Glanced, Presence::Viewed].map(presence);
        let library = [
            library::Presence::Covered,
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
        assert_eq!(stood.stepped.standing(holder), Standing::default());
        assert_eq!(stood.chooses(&line, LOCAL), Ok(()));
        assert_eq!(
            stood.stepped.restoration(holder, 4096),
            Err(Unrestored::Nothing)
        );
        let id = stood.stepped.monitor.rows()[0].id.clone();
        stood.stepped.hears(vec![
            Event::Presentation(id.clone(), b"bytes".to_vec()),
            Event::Selected,
            Event::Superseded(id),
        ]);
        let heard = [
            Heard::Bytes(LOCAL.to_owned(), b"bytes".to_vec()),
            Heard::Superseded(LOCAL.to_owned()),
        ];
        assert_eq!(stood.stepped.heard(), heard);
        assert_eq!(stood.stepped.heard(), []);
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
        assert_eq!(said(Shape::Placeholder), ("placeholder", not, None));
        let history = Some("history");
        assert_eq!(said(screen(Control::Ended)), ("history", history, None));
        assert_eq!(said(Shape::Kept(None)), ("history", history, None));
        let lost = "Connection lost".to_owned();
        assert_eq!(
            said(Shape::Kept(Some(lost.clone()))),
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
            Shape::Placeholder,
            Shape::Kept(None),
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
    }
}
