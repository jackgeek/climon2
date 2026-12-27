//! Text selection in the session (#1505, #1506, #1507; text-selection.md):
//! a press and its drag select, and a right-click or the Copy selection
//! command copies. A program that takes mouse reports keeps every press;
//! nothing here is sent to a session, and the host's clipboard is written
//! only when the user asks for a text selection's copy, by either. The
//! session showing is asked afresh for each report, each copy and before
//! each frame, so a text selection never outlasts what it showed.
use super::input::{Gathered, Kind};
use super::*;
use library::{Canvas, Session, SessionAt};
use ratatui::layout::Rect;
use selection::{Copy, Lines, Selecting};

/// What `session`, the one showing, shows to select in: its view, live or
/// read-only history.
fn shown<'a>(session: Option<&'a Session<'a>>) -> Option<(&'a SessionAt, Lines<'a>)> {
    let session = session?;
    Some((session.id, Lines::of(session.canvas.painted()?)))
}

/// Whether a press on `session`'s canvas is the text selection's when no
/// session takes it: its program takes no mouse reports, or it shows
/// read-only history, which no program reads.
fn free(session: Option<&Session<'_>>) -> bool {
    match session.map(|session| &session.canvas) {
        Some(Canvas::View(view)) => view.modes().mouse_reporting == MouseReporting::Off,
        Some(Canvas::Retained(..)) => true,
        _ => false,
    }
}

/// Whether `mouse`, a report no session takes, is a press for the text
/// selection: nothing is `covered` by a dialog, a list or the palette, and
/// it lands on the part of `area`, the session's area, that shows
/// `session`'s canvas, free for the text selection.
fn takes(session: Option<&Session<'_>>, (mouse, area): (Mouse, Rect), covered: bool) -> bool {
    let on = |(_, lines): (_, Lines<'_>)| mouse.inside(lines.area(area)).is_some();
    let open = mouse.pressed() && !covered;
    open && free(session) && shown(session).is_some_and(on)
}

/// Gives `selecting` its report `mouse`, at `now`, at the nearest cell of
/// what `session` shows in `area`, the session's area on the host, and says
/// whether a drag is held at the top or bottom edge: past the area, or,
/// where it is `bare` of the session frame, on its first or last row
/// (#2029). Returns the copy asked for, if any; a session that shows
/// nothing takes nothing.
fn stroke(
    selecting: &mut Selecting<SessionAt>,
    session: Option<&Session<'_>>,
    (mouse, area, bare): (Mouse, Rect, bool),
    now: Instant,
) -> Option<Copy> {
    let (home, lines) = shown(session)?;
    let area = lines.area(area);
    let copy = selecting.report(mouse, mouse.clamped(area), (home, &lines), now);
    selecting.strayed(mouse.reach(area, bare));
    copy
}

/// Keeps `selecting`'s text selection only while `session`, the one
/// showing, still shows what was selected.
fn keep(selecting: &mut Selecting<SessionAt>, session: Option<&Session<'_>>) {
    let shown = shown(session);
    selecting.keep(shown.as_ref().map(|(home, lines)| (*home, lines)));
}

/// The drag `selecting` holds reaches again, over what `session` shows
/// now.
fn reach(selecting: &mut Selecting<SessionAt>, session: Option<&Session<'_>>) {
    if let Some((home, lines)) = shown(session) {
        selecting.reach(home, &lines);
    }
}

impl Interface {
    /// A report in the area of the session taking input, in `modes`, that
    /// is no wheel notch: the text selection's when it owns it, `within` a
    /// gesture or not, and otherwise the session's program's, as its modes
    /// ask.
    pub(super) fn pointed(
        &mut self,
        (mouse, cell): (Mouse, mouse::Cell),
        (modes, within): (&Modes, bool),
        typed: &mut Gathered,
    ) {
        let off = modes.mouse_reporting == MouseReporting::Off;
        if self.selecting.owns(mouse, within, off) {
            self.selected(mouse);
        } else {
            let reports = self.gather(typed, Kind::Reports);
            mouse::encode(mouse, cell, modes, reports);
        }
    }

    /// Runs `with` on the text selection and the session showing.
    fn selecting<R>(
        &mut self,
        with: impl FnOnce(&mut Selecting<SessionAt>, Option<&Session<'_>>) -> R,
    ) -> R {
        let rows = self.monitor.rows();
        let session = self.monitor.session(&rows);
        with(&mut self.selecting, session.as_ref())
    }

    /// The text selection takes `mouse`, at the time its read arrived: the
    /// copy it asks for is written, and a drag that came to an edge
    /// scrolls at once.
    fn selected(&mut self, mouse: Mouse) {
        let now = self.read;
        let screen = &self.device.screen;
        let at = (mouse, screen.session_area(), screen.bare());
        self.stroked(|selecting, session| stroke(selecting, session, at, now));
    }

    /// Gives the text selection the report `stroke` takes, over the session
    /// showing, and does what it asks for.
    fn stroked(
        &mut self,
        stroke: impl FnOnce(&mut Selecting<SessionAt>, Option<&Session<'_>>) -> Option<Copy>,
    ) {
        let copy = self.selecting(stroke);
        self.clicked(copy);
        self.creep();
    }

    /// A report no session takes that the text selection or the small
    /// sessions drawer keeps: the drag and the release of a gesture the
    /// text selection began, whatever they pass over; what the drawer
    /// takes; and a press on a canvas that is free for the text selection,
    /// as read-only history is. Says whether one kept it.
    pub(super) fn aside(&mut self, mouse: Mouse) -> bool {
        self.follow_drag(mouse) || self.drawer_mouse(mouse) || self.press_aside(mouse)
    }

    /// Gives the text selection the drag or the release of its gesture.
    fn follow_drag(&mut self, mouse: Mouse) -> bool {
        let follows = self.selecting.follows(mouse);
        if follows {
            self.selected(mouse);
        }
        follows
    }

    /// Gives the text selection a press no session takes, when nothing
    /// covers the session and it lands on a canvas free for it; says
    /// whether it did.
    pub(super) fn press_aside(&mut self, mouse: Mouse) -> bool {
        let area = self.device.screen.session_area();
        let covered = self.device.covered();
        let taken = self.selecting(|_, session| takes(session, (mouse, area), covered));
        if taken {
            self.selected(mouse);
        }
        taken
    }

    /// Before a frame, and before a command is asked for: the text
    /// selection ends unless the session showing still shows what was
    /// selected, and the open palette learns whether one is left, so it
    /// never offers Copy selection for one that has ended.
    pub(super) fn upkeep(&mut self) {
        self.selecting(keep);
        let (selected, frozen) = (self.text_selected(), self.frozen());
        self.device.palette.told(selected, frozen);
    }

    /// Each turn: a drag held past the top or bottom edge scrolls history
    /// a row when one is due on the interface's clock, and then reaches
    /// over the rows that came into view. The alternate screen has no
    /// history, so there the drag stays at the edge.
    pub(super) fn creep(&mut self) {
        if let Some(rows) = self.selecting.creep(self.clock.now()) {
            self.ask(library::Action::Look(Look::Scroll(rows)));
            self.selecting(reach);
        }
    }

    /// Whether there is a text selection, the selected session's or, in
    /// Snapshot mode, the frozen picture's: with one, Copy selection can
    /// run, and in Snapshot mode it can without.
    pub(super) fn text_selected(&self) -> bool {
        let picture = self.device.snapshot.as_ref();
        let marked = picture.is_some_and(|snapshot| snapshot.picture.selected());
        marked || self.selecting.shown(self.monitor.selected()).is_some()
    }

    /// The Copy selection command (#1507): what a right-click on the text
    /// selection does, by the same path. The text selection ends, and its
    /// copy, as the selected session shows it now, is written or refused
    /// with the same notice. It asks the library for no action and sends the
    /// session nothing. In Snapshot mode (#1508) the copy is the frozen
    /// picture's: of its text selection, or with none of the whole screen.
    pub(super) fn copy_selection(&mut self) {
        let copy = match &mut self.device.snapshot {
            Some(snapshot) => snapshot.picture.copy(),
            None => self.selecting(|selecting, session| {
                let (home, lines) = shown(session)?;
                selecting.copy(home, &lines)
            }),
        };
        self.finish(copy);
    }

    /// Finishes the copy a mouse report asked for, if it did: only a
    /// right button's press does, and the paste a host makes of that click
    /// is dropped, though the copy was too large to write (#2048).
    pub(super) fn clicked(&mut self, copy: Option<Copy>) {
        self.router.click_paste.clicked(copy.is_some());
        self.finish(copy);
    }

    /// Writes a copy the user asked for, by a right-click or by the Copy
    /// selection command, to the host, as one
    /// clipboard write, and the notice says it was sent; one too large is
    /// not written, and the notice says that. The write is queued whole,
    /// and never dropped for a host that has yet to take its output.
    pub(super) fn finish(&mut self, copy: Option<Copy>) {
        let now = self.clock.now();
        match copy {
            Some(Copy::Text(text)) => {
                self.output.queue(&crate::clipboard::write(text.as_bytes()));
                self.monitor.notify(now, crate::clipboard::SENT);
            }
            Some(Copy::TooLarge) => self.monitor.notify(now, selection::TOO_LARGE),
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::Drive;
    use super::super::tests::{Runtime, STILL, Still, Stopping, started_with};
    use super::Gathered;
    use super::{Canvas, Copy, Lines, Mouse, Rect, Selecting, Session, SessionAt};
    use crate::mouse::Cell;
    use climon2_monitor::{Clock, TakeControlScreen};
    use climon2_vt::Model;
    use std::time::Duration;

    static EMPTY: climon2_monitor::annotations::Annotations =
        climon2_monitor::annotations::Annotations {
            name: None,
            color: None,
            note: None,
        };

    fn id(last: u8) -> SessionAt {
        let id = format!("00000000-0000-4000-8000-00000000000{last}");
        SessionAt::local(id.parse().unwrap())
    }

    /// The session `id` showing `canvas`.
    fn session<'a>(id: &'a SessionAt, canvas: Canvas<'a>) -> Session<'a> {
        Session {
            id,
            label: "Text",
            annotations: &EMPTY,
            status: "Idle",
            state: climon2_monitor::SessionState::Idle,
            control: "Controlling",
            error: None,
            canvas,
        }
    }

    fn model(bytes: &[u8]) -> Model {
        crate::selection::tests::model(8, 3, bytes)
    }

    /// A report with button code `code` at host cell `column`, `row`, from
    /// 1.
    fn at(code: u16, column: u16, row: u16) -> Mouse {
        Mouse {
            code,
            column,
            row,
            released: false,
        }
    }

    /// The session's area: 8 columns by 3 rows, from the host's fifth
    /// column and third row.
    const AREA: Rect = Rect {
        x: 4,
        y: 2,
        width: 8,
        height: 3,
    };

    /// CLP-04 (pure supplement, #1506): there is something to select in
    /// only while a session shows its view, live or read-only history; and
    /// a press no session takes is the text selection's on read-only
    /// history, on a live view whose program takes no mouse reports and
    /// nowhere else, only on the cells that show it.
    #[test]
    fn clp_04_read_only_history_is_free_for_the_text_selection() {
        let (plain, taking) = (model(b"one"), model(b"one\x1b[?1000h"));
        let home = id(1);
        let live = session(&home, Canvas::View(plain.view()));
        let reporting = session(&home, Canvas::View(taking.view()));
        let history = session(&home, Canvas::Retained(taking.view(), None));
        let taken = session(
            &home,
            Canvas::TakeControlScreen(TakeControlScreen::TakenOver),
        );
        let nothing = session(&home, Canvas::Nothing);
        let all = [&live, &reporting, &history, &taken, &nothing];
        let shows = all.map(|session| super::shown(Some(session)).is_some());
        assert_eq!(shows, [true, true, true, false, false]);
        assert!(super::shown(None).is_none());
        let shown = super::shown(Some(&history)).unwrap();
        assert_eq!(shown.0, &home);
        assert_eq!(
            all.map(|session| super::free(Some(session))),
            [true, false, true, false, false]
        );
        assert!(!super::free(None));
        // Host cells from 1: the area's are columns 5 to 12, rows 3 to 5.
        let over = |session, column, row| super::takes(session, (at(0, column, row), AREA), false);
        for (column, row) in [(5, 3), (12, 5), (8, 4)] {
            assert!(over(Some(&live), column, row), "{column} {row}");
            assert!(over(Some(&history), column, row), "{column} {row}");
            assert!(!over(Some(&reporting), column, row), "{column} {row}");
            assert!(!over(Some(&nothing), column, row), "{column} {row}");
            assert!(!over(None, column, row), "{column} {row}");
        }
        for (column, row) in [(4, 3), (13, 5), (8, 2), (8, 6)] {
            assert!(!over(Some(&live), column, row), "{column} {row}");
            assert!(!over(Some(&history), column, row), "{column} {row}");
        }
        // A session shorter than its area is free only where it shows.
        let tall = Rect { height: 9, ..AREA };
        assert!(super::takes(Some(&live), (at(0, 8, 5), tall), false));
        assert!(!super::takes(Some(&live), (at(0, 8, 6), tall), false));
        // Only a press, the right button's too, and only while nothing
        // covers the session.
        let takes = |code, covered| super::takes(Some(&history), (at(code, 8, 4), AREA), covered);
        assert_eq!(
            [0, 2, 8, 32, 35, 64, 65].map(|code| takes(code, false)),
            [true, true, true, false, false, false, false]
        );
        assert!(!takes(0, true));
        let release = Mouse {
            released: true,
            ..at(0, 8, 4)
        };
        assert!(!super::takes(Some(&history), (release, AREA), false));
    }

    /// CLP-04, TRM-05 and DRW-04 (pure supplement, #1506): a report is
    /// given to the text selection at the cell of the session's area it is
    /// on, or the nearest; a drag past the top or bottom edge asks for a
    /// row of history; the right button's press returns the copy; and what
    /// the session shows is asked afresh, so a rewritten cell ends the text
    /// selection and a scrolled view is reached over. Read-only history
    /// selects as a live view does, and a session that shows nothing takes
    /// nothing.
    #[test]
    fn clp_04_a_report_selects_at_its_cell_of_what_the_session_shows() {
        let now = climon2_platform::clock::epoch();
        let home = id(1);
        let mut model = model(b"zero\r\none two\r\nthree\r\nfour");
        let text = |text: &str| Some(Copy::Text(text.to_owned()));
        let canvases: [fn(&Model) -> Canvas<'_>; 2] = [
            |model| Canvas::View(model.view()),
            |model| Canvas::Retained(model.view(), None),
        ];
        for canvas in canvases {
            let mut selecting = Selecting::default();
            let shown = session(&home, canvas(&model));
            let stroke = |selecting: &mut Selecting<SessionAt>, mouse| {
                super::stroke(selecting, Some(&shown), (mouse, AREA, false), now)
            };
            // `two` is at columns 5 to 7 of the view's first row.
            assert_eq!(stroke(&mut selecting, at(0, 9, 3)), None);
            assert_eq!(stroke(&mut selecting, at(32, 11, 3)), None);
            assert_eq!(stroke(&mut selecting, at(2, 5, 3)), text("two"));
            // A second press at once is a double click, on `two`. Its drag
            // off the area's side and below it reaches the nearest cell,
            // and is past the bottom edge.
            assert_eq!(stroke(&mut selecting, at(0, 9, 3)), None);
            assert_eq!(stroke(&mut selecting, at(32, 40, 4)), None);
            assert_eq!(selecting.creep(now), None, "beside the area");
            assert_eq!(stroke(&mut selecting, at(32, 1, 9)), None);
            assert_eq!(selecting.creep(now), Some(-1));
            assert_eq!(stroke(&mut selecting, at(32, 1, 1)), None);
            assert_eq!(selecting.creep(now), Some(1), "past the top edge");
            // History scrolls a row: the drag reaches the word `zero`, now
            // at the top.
            model.scroll(1);
            let shown = session(&home, canvas(&model));
            super::reach(&mut selecting, Some(&shown));
            super::reach(&mut selecting, None);
            let lines = Lines::of(shown.canvas.painted().unwrap());
            assert_eq!(selecting.copy(&home, &lines), text("zero\none two"));
            model.scroll(-1);
        }
        // What shows is asked afresh before a frame.
        let mut selecting = Selecting::default();
        let shown = session(&home, Canvas::View(model.view()));
        let press = (at(0, 9, 3), AREA, false);
        assert_eq!(
            super::stroke(&mut selecting, Some(&shown), press, now),
            None
        );
        let drag = (at(32, 11, 3), AREA, false);
        assert_eq!(super::stroke(&mut selecting, Some(&shown), drag, now), None);
        super::keep(&mut selecting, Some(&shown));
        assert!(selecting.shown(Some(&home)).is_some());
        let other = id(2);
        let elsewhere = session(&other, Canvas::View(model.view()));
        let mut switched = Selecting::default();
        super::stroke(&mut switched, Some(&shown), press, now);
        super::stroke(&mut switched, Some(&shown), drag, now);
        super::keep(&mut switched, Some(&elsewhere));
        assert!(switched.shown(Some(&home)).is_none(), "another session");
        let taken = session(
            &home,
            Canvas::TakeControlScreen(TakeControlScreen::TakenOver),
        );
        let right = (at(2, 9, 3), AREA, false);
        assert_eq!(
            super::stroke(&mut selecting, Some(&taken), right, now),
            None
        );
        assert_eq!(super::stroke(&mut selecting, None, right, now), None);
        assert!(selecting.shown(Some(&home)).is_some(), "nothing was taken");
        super::keep(&mut selecting, Some(&taken));
        assert!(selecting.shown(Some(&home)).is_none(), "its view is gone");
    }

    /// CLP-04 and DRW-04 (Monitor supplement, #1506): with no session
    /// showing, the text selection keeps no report, a press selects
    /// nothing, and a frame, a turn and a resize pass with none.
    #[test]
    fn clp_04_with_no_session_the_text_selection_takes_nothing() {
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(started_with(&home, STILL), runtime);
        let interface = &mut stopping.0;
        for code in [0, 2, 32] {
            assert!(!interface.press_aside(at(code, 20, 5)), "{code}");
            assert!(!interface.follow_drag(at(code, 20, 5)), "{code}");
            assert!(!interface.aside(at(code, 20, 5)), "{code}");
        }
        // The small sessions drawer keeps a press on it, and a click on the
        // session while it has the keys.
        interface.sessions_drawer();
        assert!(interface.device.drawer.is_focused());
        assert!(interface.aside(at(0, 40, 6)), "the click moves the keys");
        assert!(!interface.device.drawer.is_focused());
        assert!(!interface.aside(at(0, 40, 6)), "beside it, with the keys");
        assert!(interface.aside(at(0, 3, 6)), "on the drawer");
        let before = interface.output.pending().to_vec();
        interface.selected(at(2, 20, 5));
        interface.upkeep();
        interface.creep();
        assert_eq!(interface.output.pending(), before);
        assert!(interface.selecting.shown(None).is_none());
    }

    /// CLP-04 and TRM-05 (pure supplement, #2029): where no session frame
    /// shows round the session's area, a drag that reaches its first row
    /// asks for a row of history back and one that reaches its last row
    /// for a row forward, as a drag past either does; with the frame
    /// neither row asks for any. A press on such a row, and its drag along
    /// the row, ask for none.
    #[test]
    fn clp_04_a_drag_to_the_first_or_last_row_of_a_bare_area_scrolls() {
        let now = climon2_platform::clock::epoch();
        let home = id(1);
        let model = model(b"zero\r\none two\r\nthree\r\nfour");
        let shown = session(&home, Canvas::View(model.view()));
        // The area's rows are the host's 3 to 5, from 1.
        let crept = |bare: bool, rows: &[u16]| {
            let mut selecting = Selecting::default();
            let mut all = Vec::new();
            for (index, row) in rows.iter().enumerate() {
                let code = [0, 32][usize::from(index > 0)];
                let at = (at(code, 6, *row), AREA, bare);
                assert_eq!(super::stroke(&mut selecting, Some(&shown), at, now), None);
                all.push(selecting.creep(now));
            }
            all
        };
        assert_eq!(crept(true, &[4, 3]), [None, Some(1)]);
        assert_eq!(crept(true, &[4, 5]), [None, Some(-1)]);
        assert_eq!(crept(false, &[4, 3, 5]), [None; 3]);
        assert_eq!(crept(true, &[3, 3, 4, 3]), [None, None, None, Some(1)]);
        assert_eq!(crept(true, &[5, 5, 6, 5]), [None, None, Some(-1), None]);
    }

    /// INP-05 (Monitor supplement, #1505): a press in the session's area
    /// goes to a program that takes mouse reports, at its cell and with
    /// what was held, and to none that does not; what follows the press goes
    /// the same way.
    #[test]
    fn inp_05_a_press_reaches_only_a_program_that_takes_mouse_reports() {
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(started_with(&home, STILL), runtime);
        let interface = &mut stopping.0;
        let modes = |bytes: &[u8]| crate::selection::tests::model(9, 2, bytes).view().modes();
        let (taking, plain) = (modes(b"\x1b[?1002h\x1b[?1006h"), modes(b""));
        let cell = Cell { column: 3, row: 2 };
        let report = |code, released| Mouse {
            code,
            column: 9,
            row: 9,
            released,
        };
        let mut sent = |code, released, modes| {
            let mut typed = Gathered::default();
            interface.pointed((report(code, released), cell), (modes, true), &mut typed);
            match typed.take() {
                None => String::new(),
                Some(Drive::Pointer(sent)) => String::from_utf8(sent).unwrap(),
                Some(other) => panic!("mouse reports sent as {other:?}"),
            }
        };
        for held in [0, 12] {
            let said = |code: u16, last: char| format!("\x1b[<{code};3;2{last}");
            assert_eq!(sent(held, false, &taking), said(held, 'M'));
            assert_eq!(sent(held + 32, false, &taking), said(held + 32, 'M'));
            assert_eq!(sent(held, true, &taking), said(held, 'm'));
            assert_eq!(sent(held + 2, false, &taking), said(held + 2, 'M'));
            assert_eq!(sent(held, false, &plain), "");
            assert_eq!(sent(held + 32, false, &plain), "");
            assert_eq!(sent(held, true, &plain), "");
            assert_eq!(sent(held + 2, false, &plain), "");
        }
    }

    /// CLP-04 (Monitor supplement, #1507): this interface offers Copy
    /// selection, and without a text selection on the selected session the
    /// command is unavailable with `No text selected`: its key writes
    /// nothing to the host and says nothing. A
    /// text selection left on a session that is not the selected one does
    /// not make it available and has ended by the time the command is
    /// asked for (#1508), and a run told there is one still writes and
    /// says nothing.
    #[test]
    fn clp_04_copy_selection_does_nothing_without_a_text_selection() {
        use climon2_monitor::command::{Command, ConsumerCommand, Context, Unavailable};
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(started_with(&home, STILL), runtime);
        let interface = &mut stopping.0;
        let clock = std::sync::Arc::new(Still::at(climon2_platform::clock::epoch()));
        interface.clock = clock.clone();
        let copy = Command::Consumer(ConsumerCommand::CopySelection);
        assert!(crate::keys::offered(copy));
        let before = interface.output.pending().to_vec();
        let unavailable = |interface: &mut super::Interface| {
            let now = interface.now();
            assert!(!now.text_selected);
            let refused = interface.monitor.available(copy, &now);
            assert_eq!(refused, Err(Unavailable::NoTextSelected));
            assert_eq!(interface.command(copy), None);
            let told = Context {
                text_selected: true,
                ..now
            };
            assert_eq!(interface.run(copy, &told), None);
            assert_eq!(interface.output.pending(), before);
            assert_eq!(interface.monitor.notice(clock.now()), None);
        };
        unavailable(interface);

        let elsewhere = climon2_monitor::SessionAt::local(
            "00000000-0000-4000-8000-000000000001".parse().unwrap(),
        );
        let model = crate::selection::tests::model(9, 2, b"one two");
        let view = model.view();
        let on = (&elsewhere, &super::Lines::of(&view));
        let report = |code, released| Mouse {
            code,
            column: 1,
            row: 1,
            released,
        };
        let cell = |column| Cell { column, row: 1 };
        let selecting = &mut interface.selecting;
        selecting.report(report(0, false), cell(1), on, clock.now());
        selecting.report(report(32, false), cell(3), on, clock.now());
        selecting.report(report(0, true), cell(3), on, clock.now());
        assert!(selecting.shown(Some(&elsewhere)).is_some());
        unavailable(interface);
        let kept = interface.selecting.shown(Some(&elsewhere));
        assert!(kept.is_none(), "no session shows it, so it has ended");
    }

    /// CLP-04 (Monitor supplement, #1508): a palette opened while a text
    /// selection was held learns before it acts that it has ended: Enter
    /// on Copy selection then runs nothing and the palette stays open.
    /// Told there still is one, it runs the command and closes.
    #[test]
    fn clp_04_the_palette_never_offers_a_text_selection_that_ended() {
        use climon2_monitor::command::Context;
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(started_with(&home, STILL), runtime);
        let interface = &mut stopping.0;
        let held = Context {
            text_selected: true,
            ..interface.now()
        };
        interface.device.palette.open(held);
        interface.input(b"copy selection").unwrap();
        assert!(interface.device.palette.is_open());
        interface.input(b"\r").unwrap();
        assert!(interface.device.palette.is_open(), "nothing ran");
        let under = interface.device.screen.dialogs();
        let enter = crate::Routed::Key(crate::Key::Bytes(b"\r".to_vec()));
        let ran = interface
            .device
            .palette
            .input(&enter, under, &|_, _| Ok(()));
        assert!(ran.is_some(), "the entry was highlighted all along");
    }

    /// CLP-04 (Monitor supplement, #2048): over a session's live view and
    /// its read-only history, a right button's press that copies has the
    /// paste before its release dropped, and holds an Escape that ends a
    /// read, which may begin that paste; the release ends both. A press
    /// with no text selection does neither.
    #[test]
    fn clp_04_a_right_click_that_copies_awaits_the_paste_a_host_makes_of_it() {
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(started_with(&home, STILL), runtime);
        let interface = &mut stopping.0;
        let now = climon2_platform::clock::epoch();
        let id = id(1);
        let model = model(b"one two");
        let canvases = [
            Canvas::View(model.view()),
            Canvas::Retained(model.view(), None),
        ];
        // Whether an Escape that ends a read goes to a session at once.
        let escapes = |interface: &mut super::Interface| {
            interface.input(b"\x1b").unwrap();
            let released = interface.router.release().is_some();
            interface.input(b"[<2;9;3m").unwrap();
            released
        };
        for canvas in canvases {
            let shown = session(&id, canvas);
            let told = |interface: &mut super::Interface, mouse| {
                interface.stroked(|selecting, _| {
                    super::stroke(selecting, Some(&shown), (mouse, AREA, false), now)
                });
            };
            told(interface, at(2, 9, 3));
            assert!(escapes(interface), "nothing was selected to copy");
            told(interface, at(0, 9, 3));
            told(interface, at(32, 11, 3));
            told(interface, at(2, 9, 3));
            assert!(!escapes(interface), "it may begin the paste");
            assert!(escapes(interface), "the release ended the wait");
        }
    }

    /// CLP-04 (Monitor supplement, #2048): the text selection's report is
    /// acted on as a whole, by the same path as a right-click: with a drag
    /// held past an edge, the row of history due is taken with the report
    /// and none is left due.
    #[test]
    fn clp_04_a_report_the_text_selection_takes_is_acted_on_at_once() {
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(started_with(&home, STILL), runtime);
        let interface = &mut stopping.0;
        let now = climon2_platform::clock::epoch();
        interface.clock = std::sync::Arc::new(Still::at(now));
        let id = id(1);
        let model = model(b"one two");
        let shown = session(&id, Canvas::View(model.view()));
        for (reported, due) in [(false, Some(-1)), (true, None)] {
            let selecting = &mut interface.selecting;
            for mouse in [at(0, 9, 3), at(32, 9, 9)] {
                super::stroke(selecting, Some(&shown), (mouse, AREA, false), now);
            }
            if reported {
                interface.selected(at(32, 9, 9));
            }
            assert_eq!(interface.selecting.creep(now), due, "{reported}");
        }
    }

    /// CLP-04 (Monitor supplement, #1505): a copy is one OSC 52 write of
    /// its text, ended by BEL, after what the host already waits for, and
    /// the notice says it was sent for 3 seconds; a copy too large writes
    /// nothing and the notice says why; no copy writes and says nothing.
    #[test]
    fn clp_04_a_copy_is_one_clipboard_write_and_a_notice() {
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(started_with(&home, STILL), runtime);
        let interface = &mut stopping.0;
        let clock = std::sync::Arc::new(Still::at(climon2_platform::clock::epoch()));
        interface.clock = clock.clone();
        let before = interface.output.pending().to_vec();
        assert!(!before.is_empty(), "the host has yet to take its output");
        interface.finish(None);
        assert_eq!(interface.output.pending(), before);
        assert_eq!(interface.monitor.notice(clock.now()), None);
        interface.finish(Some(Copy::TooLarge));
        assert_eq!(interface.output.pending(), before);
        let too_large = Some("Selection too large to copy (over 64 KiB)");
        assert_eq!(interface.monitor.notice(clock.now()), too_large);
        interface.finish(Some(Copy::Text("h\u{e9}llo\n".to_owned())));
        let written = [&before[..], b"\x1b]52;c;aMOpbGxvCg==\x07"].concat();
        assert_eq!(interface.output.pending(), written);
        let sent = Some("Sent to your terminal's clipboard");
        assert_eq!(interface.monitor.notice(clock.now()), sent);
        clock.moved(Duration::from_millis(2_999));
        assert_eq!(interface.monitor.notice(clock.now()), sent);
        clock.moved(Duration::from_millis(1));
        assert_eq!(interface.monitor.notice(clock.now()), None);
        assert_eq!(interface.output.pending(), written);
    }
}
