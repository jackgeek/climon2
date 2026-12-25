//! The annotations editor on the screen (#861, #1493): what of it the
//! screen makes room for under the session, and where a click on it lands.
//! Pure.
use super::*;
use crate::annotations::{self, Editor, Layout, Shown, Spot};
use climon2_monitor::annotations::Annotations;

/// The open annotations editor, as one frame shows it.
pub(crate) struct Editing<'a> {
    pub(crate) editor: &'a Editor,
    /// The edited session's stored annotations.
    pub(crate) values: &'a Annotations,
    /// The message row's text, if any.
    pub(crate) message: Option<&'a str>,
    /// The edited session's label.
    pub(crate) label: String,
    /// Whether the Revert cue shows.
    pub(crate) reverts: bool,
}

impl Scene<'_> {
    /// Whether the annotations editor holds the keys.
    pub(super) fn edits(&self) -> bool {
        let editor = self.editing.as_ref().map(|editing| editing.editor);
        editor.is_some_and(|editor| editor.focused().is_some())
    }
}

impl Screen {
    /// The next frames make room for what the open editor shows, `shown`,
    /// none while it is closed; says whether that changed the session's
    /// size. A canvas held for the old size is dropped, as for a drawer.
    pub(crate) fn edits(&mut self, shown: Option<Shown>, now: Instant) -> bool {
        let before = self.desire();
        self.editing = shown;
        self.retarget(Some(now), false);
        let resized = self.desire() != before;
        self.coherent = self.coherent.take().filter(|_| !resized);
        resized
    }

    /// Where the open editor goes: nowhere while it is closed or the host
    /// is too small to show anything.
    pub(super) fn editor_layout(&self) -> Option<Layout> {
        let shown = self.editing.filter(|_| self.fits())?;
        let size = (self.size.cols, self.size.rows);
        Some(Layout::new(size, self.left(), self.framed(), shown))
    }

    /// The rows the open editor takes from the session, any edge included.
    pub(super) fn editor_rows(&self) -> u16 {
        self.editor_layout().map_or(0, |layout| layout.area.height)
    }

    /// The rows the open editor takes from under the small sessions drawer:
    /// none while it sits beside it.
    pub(super) fn under_drawer(&self) -> u16 {
        let under = |layout: &Layout| layout.area.x < self.left();
        let layout = self.editor_layout().filter(under);
        layout.map_or(0, |layout| layout.area.height)
    }

    /// The field, the swatch or the Revert cue that the last frame drew at
    /// host cell `(column, row)`, if the editor was drawn there; none
    /// for a cell outside it.
    pub(crate) fn on_editor(&self, cell: (u16, u16)) -> Option<Spot> {
        self.edited.as_ref()?.at(cell)
    }

    /// Whether the last frame drew the open editor at host cell `cell`.
    pub(crate) fn over_editor(&self, cell: (u16, u16)) -> bool {
        let edited = self.edited.as_ref();
        edited.is_some_and(|layout| layout.area.contains(cell.into()))
    }

    /// The host's rows.
    pub(crate) fn rows(&self) -> u16 {
        self.size.rows
    }

    /// Draws the open editor in its rows, keeping toasts clear of its
    /// focused field, if one is; returns its cursor.
    pub(super) fn editor(&mut self, scene: &Scene<'_>, buffer: &mut Buffer) -> Option<HostCursor> {
        let editing = scene.editing.as_ref();
        let cue = editing.filter(|editing| editing.reverts);
        let cells = cue.map(|_| self.revert_cue.width() as u16);
        let layout = self.editor_layout().filter(|_| editing.is_some());
        self.edited = layout.map(|layout| cells.map_or(layout, |cells| layout.cued(cells)));
        let (editing, layout) = editing.zip(self.edited)?;
        let focused = editing.editor.focused();
        self.clear
            .extend(focused.and_then(|part| layout.field(part)));
        let look = annotations::Look {
            values: editing.values,
            label: &editing.label,
            message: editing.message,
            cue: &self.revert_cue,
            theme: scene.theme,
            tint: self.editor_tint(scene.tint),
            track: scene.colours.track(),
        };
        editing.editor.render(&look, &layout, buffer)
    }

    /// The tint the editor sits on: the drawers' `tint`, but none under the
    /// session frame, which already sets it apart.
    fn editor_tint(&self, tint: Option<Color>) -> Option<Color> {
        tint.filter(|_| !self.framed())
    }
}

#[cfg(test)]
impl Editing<'_> {
    /// What the interface tells the screen of it, with no tint.
    pub(super) fn shown(&self) -> Shown {
        Shown {
            message: self.message.is_some(),
            focus: self.editor.focus(),
            tint: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{
        frame::tests::{framed_in, instant, text},
        tests::{id, keymap, model},
    };
    use super::*;
    use crate::annotations::Part;
    use crate::{drawer::SessionsDrawer, theme::Colours};
    use climon2_core::keys::{ControlKey, TakeControlKey};
    use climon2_core::{config::tui::Width, protocol::TerminalSize};
    use climon2_monitor::annotations::Color as Colour;
    use climon2_monitor::command::{Command, ConsumerCommand, Keymap};
    use std::time::Duration;

    const ON: Chrome = Chrome {
        on: true,
        hidden: false,
    };

    /// A host `cols` by `rows` with chrome `on`, its slides taking time and
    /// a small sessions drawer of `left` columns open.
    fn host((cols, rows): (u16, u16), on: bool, left: u16) -> (Screen, SessionsDrawer) {
        let mut screen = Screen::new(TerminalSize { cols, rows }, &keymap("t"), true);
        let drawer = SessionsDrawer::new(left > 0, Width::Cells(left.max(8)));
        screen.chrome(Chrome { on, hidden: false });
        screen.sessions(drawer.committed());
        screen.slide_time(Duration::from_millis(150));
        (screen, drawer)
    }

    /// The frame of `screen` with the editor open on `values`, or closed,
    /// and `message` showing, the session's cursor under rows out of sight.
    fn frame(
        host: &mut (Screen, SessionsDrawer),
        editing: Option<(&Editor, &Annotations)>,
        message: Option<&str>,
    ) -> Frame {
        frame_over(&b"x\r\n".repeat(60), host, editing, message)
    }

    /// [`frame`], the session having written `output`.
    fn frame_over(
        output: &[u8],
        (screen, drawer): &mut (Screen, SessionsDrawer),
        editing: Option<(&Editor, &Annotations)>,
        message: Option<&str>,
    ) -> Frame {
        let session = model(80, 40, output);
        let editing = editing.map(|(editor, values)| Editing {
            editor,
            values,
            message,
            label: "Paint".to_owned(),
            reverts: false,
        });
        let parts = (&session, &*drawer, &[][..]);
        framed_in(screen, parts, instant(), (&Colours::new(None), editing))
    }

    fn shown(message: bool, tint: bool) -> Option<Shown> {
        Some(Shown {
            message,
            focus: Part::Name,
            tint,
        })
    }

    /// The session's rows, and whether the session frame shows round them.
    fn session(screen: &Screen) -> (u16, bool) {
        (screen.desire().unwrap().rows, screen.top() == Top::Band)
    }

    /// ANN-02 and ANN-04 (pure supplement, #1496): the Revert cue is drawn,
    /// and found by a click, only on a frame that has something to revert;
    /// it names the command's key as it is bound now, and with key hints
    /// off, or with no key, only the command.
    #[test]
    fn ann_02_the_revert_cue_names_the_commands_key() {
        let revert = Command::Consumer(ConsumerCommand::RevertField);
        let values = Annotations::default();
        let editor = Editor::open(id(), Part::Name, &values);
        let session = model(80, 40, b"x");
        let prefix = ControlKey::from_byte(0x1d).unwrap();
        let take = TakeControlKey::from_name("t").unwrap();
        let unbound = Keymap::with_saved(prefix, take, &[(revert, vec![])]);
        for (keys, hints, cue) in [
            (keymap("t"), true, "Ctrl+R: Revert field"),
            (keymap("t"), false, "Revert field"),
            (unbound, true, "Revert field"),
        ] {
            let size = TerminalSize { cols: 80, rows: 30 };
            let mut screen = Screen::new(size, &keymap("t"), hints);
            screen.rehint(&keys);
            screen.chrome(ON);
            screen.edits(shown(false, false), instant());
            let drawer = SessionsDrawer::new(false, Width::Cells(8));
            for reverts in [true, false] {
                let editing = Editing {
                    editor: &editor,
                    values: &values,
                    message: None,
                    label: "Paint".to_owned(),
                    reverts,
                };
                let parts = (&session, &drawer, &[][..]);
                let editing = (&Colours::new(None), Some(editing));
                let frame = framed_in(&mut screen, parts, instant(), editing);
                let heading = text(&frame.buffer, 24);
                let shown = ["", cue][usize::from(reverts)];
                let gap = " ".repeat(79 - 20 - shown.len());
                assert_eq!(heading, format!("  Annotations  Paint{gap}{shown} "));
                let first = 79 - cue.len() as u16;
                let spots = [first - 1, first, 78, 79].map(|x| screen.on_editor((x, 24)));
                let on = reverts.then_some(Spot::Revert);
                assert_eq!(spots, [None, on, on, None]);
            }
        }
    }

    /// ANN-01 and CHR-12 (pure supplement, #1493): opening the editor takes
    /// its rows from the session at once, with no slide, its message a
    /// row more, and closing gives them back; each is one change of the
    /// session's size, and saying the same again none.
    #[test]
    fn ann_01_the_editor_resizes_the_session_once_a_change() {
        let (mut screen, _) = host((80, 30), true, 0);
        let mut edits = |shown| (screen.edits(shown, instant()), session(&screen).0);
        assert_eq!(edits(None), (false, 25));
        assert_eq!(edits(shown(false, false)), (true, 19));
        assert_eq!(edits(shown(false, false)), (false, 19));
        assert_eq!(edits(shown(true, false)), (true, 18));
        assert_eq!(edits(shown(false, false)), (true, 19));
        assert_eq!(edits(None), (true, 25));
        assert!(!screen.settle(instant() + Duration::from_secs(1)));
    }

    /// ANN-02 (pure supplement, #1493): the session keeps a row wherever
    /// the fields leave one. The session frame shows above the editor only
    /// while it leaves the session a row, from 10 rows, or 11 with a
    /// message; the session, with none to show in, keeps a size of one.
    #[test]
    fn ann_02_the_session_frame_gives_way_to_the_editor() {
        for (rows, message, left) in [
            (16, false, (5, true)),
            (16, true, (4, true)),
            (11, true, (1, true)),
            (10, true, (4, false)),
            (10, false, (1, true)),
            (9, false, (4, false)),
            (6, false, (1, false)),
            (5, true, (1, false)),
        ] {
            let (mut screen, _) = host((80, rows), true, 0);
            screen.edits(shown(message, true), instant());
            assert_eq!(session(&screen), left, "{rows} rows, message {message}");
        }
        let (mut screen, _) = host((80, 7), false, 0);
        screen.edits(shown(false, false), instant());
        assert_eq!(session(&screen), (1, false), "the edge has a row");
        let blue = Some(Color::Blue);
        assert_eq!(screen.editor_tint(blue), blue);
        assert_eq!(host((80, 16), true, 0).0.editor_tint(blue), None);
        screen.resize(TerminalSize { cols: 80, rows: 3 });
        assert_eq!((screen.desire(), screen.editor_rows()), (None, 0));
    }

    /// ANN-02 and CHR-01 (pure supplement, #1493): the editor sits under
    /// the session frame's bottom edge and beside the small drawer, which
    /// still runs to the bottom of the host. The band keeps its label and
    /// hides its hint, and the session's area is what the frame encloses.
    #[test]
    fn ann_02_the_editor_sits_under_the_frame_beside_the_drawer() {
        let values = Annotations::default();
        let editor = Editor::open(id(), Part::Name, &values);
        let mut host = host((100, 20), true, 12);
        let hinted = |frame: &Frame| text(&frame.buffer, 0).contains("Commands");
        assert!(hinted(&frame(&mut host, None, None)));
        let open = frame(&mut host, Some((&editor, &values)), Some("Why"));
        let beside = |y| text(&open.buffer, y).chars().skip(12).collect::<String>();
        assert!(!hinted(&open));
        assert!(text(&open.buffer, 0).contains("Paint"));
        assert_eq!(beside(12), "▀".repeat(88));
        assert!(beside(11).starts_with("█    "), "{}", beside(11));
        assert!(beside(10).starts_with("█ x  "), "{}", beside(10));
        assert!(beside(13).starts_with("  Annotations  Paint  "));
        assert!(beside(19).starts_with("  Why  "));
        assert_eq!(host.0.session_area(), Rect::new(14, 3, 84, 8));
        let toasts = Rect::new(0, 3, 100, 17);
        assert_eq!(host.0.overlay(), toasts, "a toast may cover the editor");
        assert_eq!(open.cursor.map(|at| (at.column, at.row)), Some((16, 15)));
        assert_eq!(host.0.on_status((12, 12)), Some(None), "the frame");
        assert_eq!(host.0.on_status((12, 13)), None, "the editor");
        let name = host.0.on_editor((14, 15));
        assert_eq!(name, Some(Spot::Field(Part::Name)));
        assert!(host.0.clear.contains(&Rect::new(14, 15, 24, 1)));
        frame(&mut host, None, None);
        assert_eq!(host.0.on_editor((14, 15)), None);
        // The canvas last painted is kept for a session holding its frame
        // back, but not at another size.
        host.0.edits(None, instant());
        assert!(host.0.coherent.is_some());
        host.0.edits(shown(false, false), instant());
        assert!(host.0.coherent.is_none());
    }

    /// ANN-02 (pure supplement, #1494): with under 40 cells beside the
    /// collapsed drawer the editor takes the host's whole width, and the drawer
    /// ends above it, with the session's frame; clicks land where each was
    /// drawn. With 40 cells the drawer runs to the bottom of the host.
    #[test]
    fn ann_02_the_drawer_ends_above_an_editor_of_the_whole_width() {
        let values = Annotations::default();
        let editor = Editor::open(id(), Part::Name, &values);
        let mut host = host((44, 20), true, 12);
        let closed = frame(&mut host, None, None);
        assert_eq!(host.0.drawer(&host.1).unwrap().area.height, 19);
        assert!(text(&closed.buffer, 15).starts_with("   "), "the drawer");
        let open = frame(&mut host, Some((&editor, &values)), Some("Why"));
        let row = |y| text(&open.buffer, y);
        assert_eq!(
            &row(14).chars().skip(5).collect::<String>(),
            &"▀".repeat(39)
        );
        assert!(row(15).starts_with("  Name   [ "), "{}", row(15));
        assert!(row(16).starts_with("  Colour[∅]█ █"), "{}", row(16));
        assert!(row(18).starts_with("  Note   [ "), "{}", row(18));
        assert!(row(19).starts_with("  Why"), "{}", row(19));
        let drawer = host.0.drawer(&host.1).unwrap().area;
        assert_eq!(drawer, Rect::new(0, 1, 5, 14));
        assert_eq!(host.0.session_area(), Rect::new(7, 3, 35, 10));
        assert_eq!(host.0.on_editor((9, 15)), Some(Spot::Field(Part::Name)));
        host.0.resize(TerminalSize { cols: 45, rows: 20 });
        frame(&mut host, Some((&editor, &values)), Some("Why"));
        let drawer = host.0.drawer(&host.1).unwrap().area;
        assert_eq!(drawer, Rect::new(0, 1, 5, 19));
        assert_eq!(host.0.on_editor((9, 15)), None);
    }

    /// ANN-02 and DRW-11 (pure supplement, #1494): on a 5-row host an
    /// editor of the whole width leaves the collapsed drawer no row, as the
    /// drawer comes back from large and at rest.
    #[test]
    fn ann_02_an_editor_may_leave_the_drawer_no_row() {
        let values = Annotations::default();
        let editor = Editor::open(id(), Part::Name, &values);
        let mut host = host((44, 5), true, 12);
        frame(&mut host, None, None);
        host.1.enlarge(&[], None);
        frame(&mut host, None, None);
        host.0.covering.rest();
        frame(&mut host, None, None);
        host.1.close_large();
        for elapsed in [0, 75, 149, 150] {
            host.0.edits(shown(false, false), instant());
            let (session, colours) = (model(80, 40, b"x"), Colours::new(None));
            let editing = Editing {
                editor: &editor,
                values: &values,
                message: None,
                label: "Paint".to_owned(),
                reverts: false,
            };
            let parts = (&session, &host.1, &[][..]);
            let now = instant() + Duration::from_millis(elapsed);
            let open = framed_in(&mut host.0, parts, now, (&colours, Some(editing)));
            assert_eq!(host.0.drawer(&host.1).unwrap().area.height, 0);
            if elapsed == 150 {
                assert!(text(&open.buffer, 1).starts_with("  Name   [ "));
            }
        }
    }

    /// ANN-02 (pure supplement, #1493): with chrome off the editor is under
    /// the session, whose rows below its area are never seen, as they are
    /// while the session has yet to take its new size.
    #[test]
    fn ann_02_with_chrome_off_the_editor_is_under_the_session() {
        let values = Annotations::default();
        let editor = Editor::open(id(), Part::Name, &values);
        let mut host = host((80, 20), false, 0);
        let open = frame(&mut host, Some((&editor, &values)), None);
        assert!(text(&open.buffer, 12).starts_with("x "));
        assert_eq!(text(&open.buffer, 13), "─".repeat(80));
        assert!(text(&open.buffer, 14).starts_with("  Annotations  Paint"));
        assert!(!text(&open.buffer, 19).contains('x'));
    }

    /// ANN-02 and CHR-10 (pure supplement, #1210): on a black session the
    /// editor's heading names it in bright black, to be read.
    #[test]
    fn chr_10_a_black_sessions_heading_is_readable() {
        let values = Annotations {
            color: Some(Colour::Black),
            ..Annotations::default()
        };
        let editor = Editor::open(id(), Part::Name, &values);
        let open = frame(&mut host((80, 20), true, 0), Some((&editor, &values)), None);
        assert_eq!(open.buffer[(15, 14)].symbol(), "P");
        assert_eq!(open.buffer[(15, 14)].fg, Color::DarkGray);
    }

    /// CHR-11 and CHR-12 (pure supplement, #1484, #1493): the sessions list
    /// is centred as every dialog is, over the rows the editor takes, so
    /// while its text fades out it stays whole over an editor just opened.
    #[test]
    fn chr_12_the_sessions_list_leaves_over_the_editor() {
        let values = Annotations::default();
        let editor = Editor::open(id(), Part::Name, &values);
        let (mut screen, mut drawer) = host((80, 30), true, 0);
        screen.text_fades((Duration::from_millis(100), Duration::ZERO));
        let colours = crate::screen::covering::tests::replied();
        let session = model(80, 40, b"x");
        let mut shown = |drawer: &SessionsDrawer, at: u64| {
            let editing = Editing {
                editor: &editor,
                values: &values,
                message: None,
                label: "Paint".to_owned(),
                reverts: false,
            };
            let parts = (&session, drawer, &[][..]);
            let now = instant() + Duration::from_millis(at);
            framed_in(&mut screen, parts, now, (&colours, Some(editing))).buffer
        };
        drawer.enlarge(&[], None);
        shown(&drawer, 0);
        drawer.close_large();
        let leaving = shown(&drawer, 0);
        assert!(text(&leaving, 28).contains('╯'), "{}", text(&leaving, 28));
        assert!(!text(&leaving, 24).contains("Annotations"));
        let gone = shown(&drawer, 100);
        assert!(text(&gone, 24).starts_with("  Annotations  Paint"));
    }

    /// CHR-04 (pure supplement, #1493): the editor opened as the hidden
    /// drawers come back leaves the band its slide, and takes its rows at
    /// once.
    #[test]
    fn chr_04_opening_the_editor_leaves_the_bands_slide() {
        let (mut screen, _) = host((80, 30), true, 0);
        screen.chrome(Chrome { hidden: true, ..ON });
        screen.chrome_at(ON, instant());
        assert!(screen.edits(shown(false, false), instant()));
        assert_eq!(session(&screen).0, 24, "the band has yet to stop");
        assert!(screen.settle(instant() + Duration::from_millis(150)));
        assert_eq!(session(&screen).0, 19);
    }

    /// ANN-04 (pure supplement, #1495): the whole of the editor drawn, its
    /// rows and nothing beside or above them, is where a click gives it the
    /// keys; nowhere is while it is closed. The host's cursor is the
    /// session's while the editor does not hold the keys, and only while it
    /// does is its field kept clear of toasts.
    #[test]
    fn ann_04_the_cursor_is_the_sessions_without_the_keys() {
        let values = Annotations::default();
        let mut editor = Editor::open(id(), Part::Name, &values);
        let mut host = host((100, 30), true, 30);
        frame_over(b"x", &mut host, None, None);
        assert!(!host.0.over_editor((60, 26)));
        let held = frame_over(b"x", &mut host, Some((&editor, &values)), None);
        assert_eq!(held.cursor.unwrap().row, 26);
        assert_eq!(host.0.clear.len(), 1);
        editor.release(annotations::Leave::Session, &values, true);
        let released = frame_over(b"x", &mut host, Some((&editor, &values)), None);
        let session = host.0.session_area();
        let cursor = released.cursor.map(|cursor| (cursor.column, cursor.row));
        assert_eq!(cursor, Some((session.x + 1, session.y)));
        assert!(host.0.clear.is_empty());
        let over = [(30, 24), (99, 29), (29, 24), (60, 23)];
        let over = over.map(|cell| host.0.over_editor(cell));
        assert_eq!(over, [true, true, false, false]);
    }

    /// KEY-04 and DRW-02 (pure supplement, #1495): the small drawer with the
    /// keys has its cue in the session frame's bottom edge, over an editor
    /// open without them; none while the editor has them.
    #[test]
    fn key_04_the_drawers_cue_is_above_an_editor_without_the_keys() {
        let values = Annotations::default();
        let mut editor = Editor::open(id(), Part::Name, &values);
        let mut host = host((100, 30), true, 30);
        host.1.arrive(&crate::drawer::tests::letters(1), None);
        let mut cued = |editor: &Editor| {
            let buffer = frame(&mut host, Some((editor, &values)), None).buffer;
            let cued = |row: &u16| text(&buffer, *row).contains("Keys go to");
            Vec::from_iter((0..30_u16).filter(cued))
        };
        assert_eq!(cued(&editor), [0_u16; 0]);
        editor.release(annotations::Leave::Session, &values, true);
        assert_eq!(cued(&editor), [23]);
    }
}
