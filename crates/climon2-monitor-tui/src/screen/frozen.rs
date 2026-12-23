//! Snapshot mode's frames (#1508; text-selection.md, "Snapshot mode"): the
//! frame the mode froze, drawn again as it was for as long as the mode is
//! on, whatever the sessions do meanwhile. Over it come only the monitor's
//! own: the control slot's `Snapshot` or its notice, the text selection the
//! user marks, the command palette, and, where the frozen frame shows no
//! band to say the mode in, the marker (#2030).
use super::*;
use climon2_monitor::SessionState;

/// The control slot in Snapshot mode (chrome.md, "The header").
const SNAPSHOT: &str = "Snapshot";

/// What the band said in the frozen frame, kept to say it again with the
/// control slot's `Snapshot` or a notice of the monitor's own.
#[derive(Clone, Debug, PartialEq)]
struct Held {
    label: String,
    status: Option<(String, SessionState)>,
    control: String,
    mode: String,
    waiting: bool,
    /// The error slot without any notice: the session's own error, and
    /// whether discovery was incomplete. None with no session selected,
    /// when the slot is not shown.
    error: Option<(Option<String>, bool)>,
    links: Option<status::LinksSlot>,
    hint: Option<String>,
    colour: Option<Color>,
}

impl Held {
    /// What `status`, the band of `scene`, said.
    fn of(status: &Status<'_>, scene: &Scene<'_>) -> Self {
        let session = scene.session.as_ref();
        Self {
            label: status.label.clone(),
            status: status.status.map(|(text, state)| (text.to_owned(), state)),
            control: status.control.to_owned(),
            mode: status.mode.to_owned(),
            waiting: status.waiting,
            error: session.map(|session| (session.error.map(str::to_owned), scene.late)),
            links: status.links.clone(),
            hint: status.hint.map(str::to_owned),
            colour: status.colour,
        }
    }

    /// What the band says now: what it said, with `control` in its slot if
    /// given, and in the error slot `notice`, the monitor's own, while it
    /// shows, as over a live session.
    fn status<'a>(
        &'a self,
        items: Option<&'a [climon2_core::config::tui::StatusItem]>,
        (control, notice): (Option<&'a str>, Option<&'a str>),
    ) -> Status<'a> {
        let slot = self.error.as_ref();
        Status {
            label: self.label.clone(),
            status: (self.status.as_ref()).map(|(text, state)| (text.as_str(), *state)),
            control: control.unwrap_or(&self.control),
            mode: &self.mode,
            waiting: self.waiting,
            error: slot.and_then(|(own, late)| error(notice, own.as_deref(), *late)),
            links: self.links.clone(),
            hint: self.hint.as_deref(),
            items,
            colour: self.colour,
        }
    }
}

/// The frame Snapshot mode froze, and how its band was drawn.
pub(crate) struct Frozen {
    frame: Frame,
    held: Held,
    /// What showed round the session.
    top: Top,
    /// Whether the band showed whole, and the columns of the drawer's
    /// heading beside the header.
    band: Option<u16>,
    /// Whether the user had collapsed the drawer under its heading.
    folded: bool,
}

impl Frozen {
    /// The frozen frame's cells.
    pub(crate) fn buffer(&self) -> &Buffer {
        &self.frame.buffer
    }

    /// Whether the frozen frame has a control slot to say `Snapshot` in:
    /// it shows the band with the session frame (chrome.md, "The header").
    /// Where it does not, the mode says so in a notice.
    fn says(&self) -> bool {
        self.top == Top::Band
    }

    /// Whether the frozen frame shows the status bar: Snapshot mode's
    /// notice goes where its other notices go.
    pub(crate) fn notices(&self) -> bool {
        self.top == Top::Bar
    }
}

/// Draws Snapshot mode's marker over `buffer`, a frame of `frozen`, where
/// the frozen frame shows no band whole to say the mode in (#2030;
/// text-selection.md, "The cue"): ` Snapshot `, bold and reversed, at the
/// right end of the host's first row, cut where the host is narrower. It
/// is drawn on the frame and never on the frozen one, which is all a copy
/// reads.
fn marker(frozen: &Frozen, buffer: &mut Buffer) {
    if frozen.band.is_some() {
        return;
    }
    let area = buffer.area;
    let text = format!(" {SNAPSHOT} ");
    let width = area.width.min(text.width().try_into().unwrap_or(u16::MAX));
    let place = Rect {
        x: area.right() - width,
        width,
        height: area.height.min(1),
        ..area
    };
    Span::styled(text, Style::new().bold().reversed()).render(place, buffer);
}

/// A run of cells on one host row: the row, from 0, and its first and last
/// column.
pub(crate) type Stretch = (u16, u16, u16);

/// What a frame draws of Snapshot mode.
pub(crate) struct Freeze<'a> {
    pub(crate) frozen: &'a Frozen,
    /// The cells of the text selection on it.
    pub(crate) marks: Vec<Stretch>,
}

/// What a frame was a frame of, which Snapshot mode does not outlive: the
/// selected session, and whether it showed its live view.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Subject {
    session: Option<SessionAt>,
    live: bool,
}

impl Subject {
    pub(crate) fn of(session: Option<&Session<'_>>) -> Self {
        let live = |session: &&Session<'_>| {
            matches!(session.canvas, Canvas::View(_)) && !history::read_only(session)
        };
        Self {
            session: session.map(|session| session.id.clone()),
            live: session.filter(live).is_some(),
        }
    }
}

impl Screen {
    /// Freezes `scene`, drawn now: the frame Snapshot mode shows from here
    /// on.
    pub(crate) fn freeze(&mut self, scene: &Scene<'_>) -> Frozen {
        let frame = self.frame(scene);
        let (shown, left) = self.slid(scene.now);
        let top = self.top();
        let rows = BAND_ROWS + FRAME * u16::from(top == Top::Band);
        // The band is redrawn only where it showed whole: not sliding, not
        // hidden, and not on a host too small to show anything.
        let whole = shown >= rows && top != Top::Hidden && self.desire().is_some();
        Frozen {
            frame,
            held: Held::of(&self.shown(scene), scene),
            top,
            band: whole.then_some(left),
            folded: scene.drawer.is_folded(),
        }
    }

    /// A frame of Snapshot mode: the frozen frame's cells as they were,
    /// with the band's header saying the mode or the monitor's notice, the
    /// text selection marked, and the palette over them while it is open.
    /// Where the frozen frame shows no band, the marker is drawn last,
    /// over them all. No cursor shows but the palette's, the host's keypad
    /// is its own, and its mouse tracking the monitor's.
    pub(super) fn frozen(&mut self, scene: &Scene<'_>, freeze: &Freeze<'_>) -> Frame {
        let frozen = freeze.frozen;
        let mut buffer = frozen.frame.buffer.clone();
        self.header(scene, frozen, &mut buffer);
        let highlight = scene.theme.drawer_highlight();
        for (row, from, to) in &freeze.marks {
            let area = Rect::new(*from, *row, to - from + 1, 1);
            highlight.select(area, &mut buffer);
        }
        self.clear = Vec::new();
        let cursor = self.over(scene, &mut buffer);
        marker(frozen, &mut buffer);
        self.toasted = None;
        self.unplaced = false;
        Frame {
            buffer,
            cursor,
            underlines: frozen.frame.underlines.clone(),
            ..Frame::default()
        }
    }

    /// The band's header over the frozen one, where the band showed whole:
    /// as it was, but for the control slot, which says `Snapshot` where the
    /// session frame shows, and the error slot, which says the monitor's
    /// notice while there is one. The drawer's heading stays as it was.
    fn header(&self, scene: &Scene<'_>, frozen: &Frozen, buffer: &mut Buffer) {
        let Some(left) = frozen.band else {
            return;
        };
        let control = frozen.says().then_some(SNAPSHOT);
        let status = frozen
            .held
            .status(self.items.as_deref(), (control, scene.notice));
        let row = Rect {
            height: BAND_ROWS,
            ..buffer.area
        };
        let mut drawn = Buffer::empty(row);
        let form = band::Form {
            framed: frozen.says(),
            theme: scene.theme,
            tint: scene.tint,
            folded: frozen.folded,
        };
        band::band(&status, &mut drawn, (row, left), form);
        let header = Rect {
            x: left.min(row.width),
            width: row.width.saturating_sub(left),
            ..row
        };
        shifted(&drawn, header, buffer, (header.x, 0));
    }
}

#[cfg(test)]
mod tests {
    use super::super::frame::tests::{Also, instant, staged, text};
    use super::super::tests::keymap;
    use super::*;
    use crate::selection::tests::model;
    use climon2_core::config::tui::Width;
    use climon2_monitor::Control;
    use climon2_monitor::annotations::Annotations;

    static EMPTY: Annotations = Annotations {
        name: None,
        color: None,
        note: None,
    };

    fn id(last: u8) -> SessionAt {
        let id = format!("00000000-0000-4000-8000-00000000000{last}");
        SessionAt::local(id.parse().unwrap())
    }

    fn session<'a>(id: &'a SessionAt, canvas: Canvas<'a>) -> Session<'a> {
        Session {
            id,
            label: "Text",
            annotations: &EMPTY,
            status: "Running",
            state: SessionState::Running,
            control: "Controlling",
            error: None,
            canvas,
        }
    }

    const ON: Chrome = Chrome {
        on: true,
        hidden: false,
    };
    const OFF: Chrome = Chrome { on: false, ..ON };
    const HIDDEN: Chrome = Chrome { hidden: true, ..ON };
    /// Wide enough for the band to show a notice.
    const COLS: u16 = 120;

    /// A screen of [`COLS`] columns by 10 rows with `chrome`, and what it does
    /// with a scene of a session showing `bytes`, with what it has `also`.
    fn with<R>(
        screen: &mut Screen,
        bytes: &[u8],
        also: Also<'_>,
        act: impl FnOnce(&mut Screen, Scene<'_>) -> R,
    ) -> R {
        showing(screen, (44, bytes), also, act)
    }

    /// As [`with`], of a session `cols` columns wide.
    fn showing<R>(
        screen: &mut Screen,
        (cols, bytes): (u16, &[u8]),
        also: Also<'_>,
        act: impl FnOnce(&mut Screen, Scene<'_>) -> R,
    ) -> R {
        let model = model(cols, 7, bytes);
        let drawer = crate::drawer::SessionsDrawer::new(true, Width::Cells(12));
        screen.sessions(drawer.committed());
        let colours = crate::theme::Colours::new(None);
        let id = id(1);
        let shown = (session(&id, Canvas::View(model.view())), &drawer, &[][..]);
        let (said, over) = ((instant(), false), (&colours, None));
        let marked = (&Toasts::default(), None);
        staged(screen, shown, said, over, marked, also, act)
    }

    fn screen(chrome: Chrome) -> Screen {
        let mut screen = Screen::new(
            TerminalSize {
                cols: COLS,
                rows: 10,
            },
            &keymap("t"),
            true,
        );
        screen.chrome(chrome);
        screen
    }

    /// The frame `screen` draws in Snapshot mode on `frozen`, with `marks`
    /// selected, of a session that has printed more since.
    fn later(screen: &mut Screen, frozen: &Frozen, marks: &[Stretch], also: Also<'_>) -> Frame {
        let also = Also {
            freeze: Some((frozen, marks)),
            ..also
        };
        with(
            screen,
            b"changed\r\nsince\r\nthen",
            also,
            |screen, scene| screen.frame(&scene),
        )
    }

    fn rows(buffer: &Buffer) -> Vec<String> {
        (0..buffer.area.height)
            .map(|row| text(buffer, row))
            .collect()
    }

    /// CLP-05 and CHR-01 (pure supplement): with chrome on, the frame of
    /// Snapshot mode is the frozen frame cell for cell below the header,
    /// whatever the session has printed since, with no cursor, the host's
    /// own keypad and the monitor's own mouse tracking; the control slot
    /// reads `Snapshot` where it read `Controlling`, and the picture kept
    /// for copying does not have the cue.
    #[test]
    fn clp_05_the_frozen_frame_shows_as_it_was_and_the_control_slot_says_snapshot() {
        let mut screen = screen(ON);
        let taking = b"one\r\ntwo\x1b[?1000h\x1b=";
        let live = with(&mut screen, taking, Also::default(), |screen, scene| {
            screen.frame(&scene)
        });
        assert!(live.cursor.is_some() && live.keypad);
        assert_eq!(live.tracking, Some(1000));
        let frozen = with(&mut screen, taking, Also::default(), |screen, scene| {
            screen.freeze(&scene)
        });
        assert_eq!(*frozen.buffer(), live.buffer);
        assert!(frozen.says() && !frozen.notices());
        let top = text(frozen.buffer(), 0);
        assert!(top.contains(" Controlling "), "{top}");

        let frame = later(&mut screen, &frozen, &[], Also::default());
        assert_eq!(
            (frame.cursor, frame.keypad, frame.tracking),
            (None, false, None)
        );
        assert_eq!(frame.underlines, live.underlines);
        assert_eq!(rows(&frame.buffer)[1..], rows(&live.buffer)[1..]);
        for y in 1..10 {
            for x in 0..COLS {
                assert_eq!(frame.buffer[(x, y)], live.buffer[(x, y)], "{x},{y}");
            }
        }
        let cue = text(&frame.buffer, 0);
        assert!(cue.contains(" Snapshot "), "{cue}");
        assert_eq!(cue, top.replace("Controlling", "Snapshot   "));
        assert!(!text(frozen.buffer(), 0).contains("Snapshot"));
        assert_eq!(screen.toasted(), None);
        assert!(!screen.unplaced());
    }

    /// CLP-05 with TRM-05 and DRW-12 (pure supplement, #1508 with #1497 and
    /// #1479): the frozen frame keeps the history scroll bar where it was
    /// and the collapsed drawer under its `≫`, whatever the session prints
    /// and however its view scrolls afterwards: a frame of the session as
    /// it is by then shows no bar, and the frame of Snapshot mode shows
    /// the frozen one cell for cell below the header.
    #[test]
    fn clp_05_the_frozen_frame_keeps_its_scroll_bar_and_the_collapsed_drawer() {
        let mut screen = screen(ON);
        let printed: String = (0..40).map(|line| format!("line {line}\r\n")).collect();
        let mut model = model(44, 7, printed.as_bytes());
        model.scroll(9);
        let drawer = crate::drawer::SessionsDrawer::new(true, Width::Cells(12)).folded(true);
        screen.sessions(drawer.committed());
        let colours = crate::theme::Colours::new(None);
        let id = id(1);
        let frozen = staged(
            &mut screen,
            (session(&id, Canvas::View(model.view())), &drawer, &[][..]),
            (instant(), false),
            (&colours, None),
            (&Toasts::default(), None),
            Also::default(),
            |screen, scene| screen.freeze(&scene),
        );
        // The bar is in the padding inside the session frame's right side.
        let bar = |buffer: &Buffer| crate::scroll_bar::drawn(buffer, COLS - 2, 2..9);
        let held = bar(frozen.buffer());
        assert_ne!(held.trim(), "", "a thumb shows: {held:?}");
        let top = text(frozen.buffer(), 0);
        assert!(top.contains('≫') && top.contains(" History "), "{top}");

        let live = with(&mut screen, b"changed", Also::default(), |screen, scene| {
            screen.frame(&scene)
        });
        assert_eq!(bar(&live.buffer).trim(), "", "live, nothing is scrolled");
        let frame = later(&mut screen, &frozen, &[], Also::default());
        assert_eq!(bar(&frame.buffer), held);
        for y in 1..10 {
            for x in 0..COLS {
                assert_eq!(frame.buffer[(x, y)], frozen.buffer()[(x, y)], "{x},{y}");
            }
        }
        let cue = text(&frame.buffer, 0);
        assert_eq!(cue, top.replace("History ", "Snapshot"));
    }

    /// CLP-05 (pure supplement): the monitor's notice shows in the frozen
    /// header while there is one; the cells of the text selection are
    /// highlighted and no others change; and the palette draws over the
    /// picture with its cursor.
    #[test]
    fn clp_05_a_notice_the_text_selection_and_the_palette_show_over_the_picture() {
        let mut screen = screen(ON);
        let frozen = with(
            &mut screen,
            b"one\r\ntwo",
            Also::default(),
            |screen, scene| screen.freeze(&scene),
        );
        let plain = later(&mut screen, &frozen, &[], Also::default());
        let notice = Also {
            notice: Some("Sent to your terminal's clipboard"),
            ..Also::default()
        };
        let noticed = later(&mut screen, &frozen, &[], notice);
        let top = text(&noticed.buffer, 0);
        assert!(top.contains("Sent to your terminal's clipboard"), "{top}");
        assert!(top.contains(" Snapshot "), "{top}");
        assert_eq!(rows(&noticed.buffer)[1..], rows(&plain.buffer)[1..]);

        let marks = [(0, 2, 5), (3, 0, COLS - 1), (9, COLS - 2, COLS - 1)];
        let marked = later(&mut screen, &frozen, &marks, Also::default());
        assert_eq!(rows(&marked.buffer), rows(&plain.buffer));
        for y in 0..10 {
            for x in 0..COLS {
                let within = marks
                    .iter()
                    .any(|(row, from, to)| *row == y && (*from..=*to).contains(&x));
                let changed = marked.buffer[(x, y)] != plain.buffer[(x, y)];
                assert_eq!(changed, within, "{x},{y}");
            }
        }

        let open = Also {
            palette: true,
            ..Also::default()
        };
        let under = later(&mut screen, &frozen, &[], open);
        assert!(under.cursor.is_some(), "the palette's query");
        let drawn = rows(&under.buffer).join("\n");
        assert!(drawn.contains("Type a command"), "{drawn}");
        assert!(drawn.contains("two"), "{drawn}");
        assert!(!drawn.contains("changed"), "{drawn}");
    }

    /// CLP-05 (pure supplement): with chrome off the status bar has no
    /// control slot to say the mode in, so nothing of the frozen frame
    /// changes until a notice shows in the bar.
    #[test]
    fn clp_05_with_chrome_off_only_a_notice_shows_over_the_picture() {
        let cue = Also {
            notice: Some(crate::snapshot::CUE),
            ..Also::default()
        };
        let mut bar = screen(OFF);
        let frozen = with(&mut bar, b"one\r\ntwo", Also::default(), |screen, scene| {
            screen.freeze(&scene)
        });
        assert!(frozen.notices() && !frozen.says());
        let plain = later(&mut bar, &frozen, &[], Also::default());
        assert_eq!(plain.buffer, *frozen.buffer());
        let noticed = later(&mut bar, &frozen, &[], cue);
        let top = text(&noticed.buffer, 0);
        let said = "Snapshot: select and right-click to copy";
        assert!(top.contains(said), "as much as the bar has room for: {top}");
        assert!(top.contains(" Controlling "), "{top}");
        assert_eq!(rows(&noticed.buffer)[1..], rows(frozen.buffer())[1..]);
        assert!(!text(frozen.buffer(), 0).contains("Snapshot"));
    }

    /// The columns of `buffer`'s first row drawn bold and reversed.
    fn marked(buffer: &Buffer) -> Vec<u16> {
        let marker = Modifier::BOLD | Modifier::REVERSED;
        let drawn = |x: &u16| buffer[(*x, 0)].modifier.contains(marker);
        (0..buffer.area.width).filter(drawn).collect()
    }

    /// Asserts that `frame`, a frame of Snapshot mode on `frozen`, is the
    /// frozen frame cell for cell but for the marker: the last `cells`
    /// cells of its first row, bold and reversed, reading `said`.
    fn marks(frame: &Frame, frozen: &Frozen, (cells, said): (u16, &str)) {
        let cols = frame.buffer.area.width;
        let top = text(&frame.buffer, 0);
        assert!(top.ends_with(said), "{top:?}");
        assert_eq!(
            marked(&frame.buffer),
            (cols - cells..cols).collect::<Vec<_>>()
        );
        for y in 0..frame.buffer.area.height {
            for x in 0..cols - u16::from(y == 0) * cells {
                assert_eq!(frame.buffer[(x, y)], frozen.buffer()[(x, y)], "{x},{y}");
            }
        }
        assert_eq!(
            marked(frozen.buffer()),
            Vec::<u16>::new(),
            "the picture has no marker"
        );
        let picture = rows(frozen.buffer()).join("\n");
        assert!(!picture.contains("Snapshot"), "{picture}");
    }

    /// CLP-05 (pure supplement, #2030): where the frozen frame shows no
    /// band, each frame of Snapshot mode has the marker over the picture:
    /// ` Snapshot `, bold and reversed, at the right end of the first row,
    /// over whatever the session showed there, whatever notice the monitor
    /// has and over the open palette. Nothing else of the frozen frame
    /// changes, and the frozen frame, which a copy reads, has no marker.
    /// It shows with the drawers hidden, chrome on or off, and while they
    /// slide back in, when the band does not show whole.
    #[test]
    fn clp_05_the_marker_shows_over_the_picture_where_no_band_does() {
        let cue = Also {
            notice: Some(crate::snapshot::CUE),
            ..Also::default()
        };
        // The session's own text fills the first row, to its last cell.
        let filled = "x".repeat(usize::from(COLS)).into_bytes();
        for chrome in [
            HIDDEN,
            Chrome {
                on: false,
                ..HIDDEN
            },
        ] {
            let mut hidden = screen(chrome);
            let wide = (COLS, &filled[..]);
            let frozen = showing(&mut hidden, wide, Also::default(), |screen, scene| {
                screen.freeze(&scene)
            });
            assert!(!frozen.notices() && !frozen.says());
            assert_eq!(text(frozen.buffer(), 0), "x".repeat(usize::from(COLS)));
            for also in [Also::default(), cue] {
                let frame = later(&mut hidden, &frozen, &[], also);
                marks(&frame, &frozen, (10, "x Snapshot "));
            }
            let selected = later(&mut hidden, &frozen, &[(0, 0, COLS - 1)], cue);
            assert_eq!(
                marked(&selected.buffer),
                (COLS - 10..COLS).collect::<Vec<_>>()
            );
            assert!(text(&selected.buffer, 0).ends_with("x Snapshot "));
        }

        // Frozen as the drawers begin to slide back in, the band does not
        // show whole yet: the marker says the mode.
        let mut hidden = screen(HIDDEN);
        with(&mut hidden, b"one", Also::default(), |screen, scene| {
            screen.frame(&scene)
        });
        hidden.slide_time(std::time::Duration::from_millis(150));
        hidden.rechrome(ON, Some(instant()));
        let frozen = with(
            &mut hidden,
            b"one\r\ntwo",
            Also::default(),
            |screen, scene| screen.freeze(&scene),
        );
        let sliding = later(&mut hidden, &frozen, &[], Also::default());
        marks(&sliding, &frozen, (10, " Snapshot "));
    }

    /// A screen of `cols` by `rows` with the drawers hidden, frozen, and a
    /// frame of Snapshot mode on it, with the palette open or not.
    fn sized(cols: u16, rows: u16, palette: bool) -> (Frozen, Frame) {
        let mut screen = Screen::new(TerminalSize { cols, rows }, &keymap("t"), true);
        screen.chrome(HIDDEN);
        let frozen = with(&mut screen, b"one", Also::default(), |screen, scene| {
            screen.freeze(&scene)
        });
        let also = Also {
            palette,
            ..Also::default()
        };
        let frame = later(&mut screen, &frozen, &[], also);
        (frozen, frame)
    }

    /// CLP-05 (pure supplement, #2030): the marker shows on every host
    /// size. A host narrower than it shows as much as fits, from its
    /// first cell; one too small to show a session shows the marker over
    /// the too-small screen; and the open palette, which on a small host
    /// reaches the first row, is under it. Where the band shows, with
    /// chrome on or off, there is no marker.
    #[test]
    fn clp_05_the_marker_shows_on_every_host_size_and_never_beside_the_band() {
        let (frozen, frame) = sized(40, 10, false);
        marks(&frame, &frozen, (10, " Snapshot "));
        let (frozen, frame) = sized(6, 10, false);
        marks(&frame, &frozen, (6, " Snaps"));
        let (frozen, frame) = sized(10, 3, false);
        marks(&frame, &frozen, (10, " Snapshot "));
        let (frozen, frame) = sized(3, 1, false);
        marks(&frame, &frozen, (3, " Sn"));
        for (cols, rows) in [(40, 10), (20, 4)] {
            let (_, under) = sized(cols, rows, true);
            assert_eq!(marked(&under.buffer), (cols - 10..cols).collect::<Vec<_>>());
            assert!(text(&under.buffer, 0).ends_with(" Snapshot "));
        }
        for chrome in [ON, OFF] {
            let mut band = screen(chrome);
            let frozen = with(&mut band, b"one", Also::default(), |screen, scene| {
                screen.freeze(&scene)
            });
            let frame = later(&mut band, &frozen, &[], Also::default());
            assert_eq!(marked(&frame.buffer), Vec::<u16>::new(), "{chrome:?}");
        }
    }

    /// CLP-05 (pure supplement): Snapshot mode is of one session showing
    /// its live view, or of none: another session, none, and the same one
    /// on its take control screen, its read-only history or with nothing
    /// to show are each something else.
    #[test]
    fn clp_05_the_picture_is_of_one_session_showing_its_live_view() {
        let model = model(8, 3, b"one");
        let (first, second) = (id(1), id(2));
        let live = Subject::of(Some(&session(&first, Canvas::View(model.view()))));
        let again = Subject::of(Some(&session(&first, Canvas::View(model.view()))));
        assert_eq!(live, again);
        let other = Subject::of(Some(&session(&second, Canvas::View(model.view()))));
        assert_ne!(live, other);
        let none = Subject::of(None);
        assert_ne!(live, none);
        assert_eq!(none, Subject::of(None));
        let retrying = Recovery::Retrying("link lost".into());
        let canvases = [
            Canvas::Retained(model.view(), Some(&retrying)),
            Canvas::Retained(model.view(), None),
            Canvas::TakeControlScreen(TakeControlScreen::TakenOver),
            Canvas::NoContent("No content", None),
            Canvas::Nothing,
        ];
        let stopped = canvases.map(|canvas| Subject::of(Some(&session(&first, canvas))));
        for subject in &stopped {
            assert_ne!(live, *subject);
            assert_eq!(stopped[0], *subject, "not live, whatever it shows");
        }
        let ended = Session {
            control: Control::Ended.label(),
            ..session(&first, Canvas::View(model.view()))
        };
        assert_eq!(Subject::of(Some(&ended)), stopped[0], "its view froze");
    }
}
