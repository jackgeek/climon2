//! Each frame's composition: the top row, then the canvas or the body below it,
//! under any modal element.
use super::*;

impl Screen {
    /// The command palette's hint in `mode`, unless key hints are off.
    fn hint(&self, mode: KeyMode) -> Option<&str> {
        let hints = self.palette_hint.as_ref()?;
        Some(hints[usize::from(mode == KeyMode::Prefixed)].as_str())
    }

    /// The status drawer or bar, then the selected session's canvas or the
    /// body below it, under the sessions drawer and the modal elements while
    /// they are open, and any toast over them all. Too small a host shows
    /// only why, in its top row. In Snapshot mode it is the frozen frame
    /// instead ([`Screen::frozen`]).
    pub(super) fn frame(&mut self, scene: &Scene<'_>) -> Frame {
        if let Some(freeze) = &scene.freeze {
            return self.frozen(scene, freeze);
        }
        let area = Rect::new(0, 0, self.size.cols, self.size.rows);
        let mut buffer = Buffer::empty(area);
        let mut underlines = Underlines::new();
        let slid = self.slid(scene.now);
        let cursor = self.upper(scene, (&mut buffer, &mut underlines), slid);
        // The drawer's rule runs beside the frame's top edge, as it slides.
        let band = slid.0.saturating_sub(FRAME * u16::from(self.framed()));
        self.clear = Vec::new();
        // The editor is beside the drawers, so one that slides over it, as
        // the sessions list does when it leaves, is drawn on top.
        let editing = self.editor(scene, &mut buffer);
        let search = self.sessions_drawer(scene, &mut buffer, (band, slid.1));
        let over = self.over(scene, &mut buffer);
        self.toasted = self.toast(scene, &mut buffer);
        let modes = self.followed(scene);
        self.overran &= self.covering.changing();
        Frame {
            buffer,
            cursor: shown_cursor(
                scene,
                cursor.filter(|_| self.desire().is_some()),
                over.or(search).or(editing),
            ),
            keypad: modes.is_some_and(|modes| modes.application_keypad),
            tracking: modes.and_then(|modes| tracking(modes.mouse_reporting)),
            underlines,
        }
    }

    /// The band and what lies below it, before any modal element: why the
    /// host is too small, or the selected session's canvas, or the body
    /// with nothing selected, in the session frame while it shows, as the
    /// drawers show, `slid`. Returns the canvas's cursor, if any, and only
    /// where the canvas shows.
    fn upper(
        &mut self,
        scene: &Scene<'_>,
        (buffer, underlines): (&mut Buffer, &mut Underlines),
        slid: (u16, u16),
    ) -> Option<HostCursor> {
        if self.desire().is_none() {
            top_row(buffer, TOO_SMALL, scene.flash);
            return None;
        }
        let status = self.shown(scene);
        let (line, colour) = (band::line(&status, scene.theme), status.colour);
        let spots = self.status(scene, &status, buffer, slid);
        self.spots = spots;
        let below = self.canvas_area(slid);
        let cursor = match &scene.session {
            Some(session) => {
                let canvas = (&session.canvas, scene.flash);
                let cursor = self.canvas(session.id, canvas, (buffer, underlines), below);
                selected::draw(scene, buffer, below);
                cursor
            }
            None => {
                Self::body(scene, buffer, below);
                None
            }
        };
        if self.top() == Top::Band {
            let bottom = self.size.rows - self.editor_rows();
            band::below(buffer, slid, bottom, line);
        }
        let tab = scene.session.as_ref().and_then(history::tab);
        let area = self.tab_area(slid, below);
        history::draw(tab, buffer, area, (line, scene.flash));
        self.cue(scene, (slid.1, below), colour, buffer);
        // Last, so that the tab and the cue, on the session's own rows
        // with no frame, leave the bar whole.
        self.history_bar(scene, buffer, below);
        let shows = |cursor: &HostCursor| below.contains((cursor.column, cursor.row).into());
        cursor.filter(shows)
    }

    /// The band, with the session frame's top while it shows, or the
    /// status bar or, while the drawers are hidden, nothing, as chrome and
    /// the host's size decide, its bottom `slid` rows on the host's top
    /// rows as it slides (#860); where it drew the parts a click acts on
    /// is kept for the clicks.
    fn status(
        &self,
        scene: &Scene<'_>,
        status: &Status<'_>,
        buffer: &mut Buffer,
        (shown, left): (u16, u16),
    ) -> Vec<(Spot, Rect)> {
        let framed = self.framed();
        let rows = BAND_ROWS + FRAME * u16::from(framed);
        let area = Rect::new(0, 0, self.size.cols, rows);
        let mut drawn = Buffer::empty(area);
        let form = band::Form {
            framed,
            theme: scene.theme,
            tint: scene.tint,
            folded: scene.drawer.is_folded(),
        };
        let row = Rect { height: 1, ..area };
        let spots = band::band(status, &mut drawn, (row, left), form);
        if framed {
            band::top(&mut drawn, left, band::line(status, scene.theme));
        }
        let shown = shown.min(rows);
        let shows = Rect {
            y: rows - shown,
            height: shown,
            ..area
        };
        shifted(&drawn, shows, buffer, (0, 0));
        Some(spots)
            .filter(|_| self.top() != Top::Hidden)
            .unwrap_or_default()
    }

    /// What the band or bar shows of `scene` (chrome.md, "In each monitor
    /// state"): with a session selected, its label, its status, control
    /// and error; otherwise
    /// that none is selected. The key mode and the links always, and the
    /// hint unless the annotations editor is open.
    pub(super) fn shown<'a>(&'a self, scene: &'a Scene<'a>) -> Status<'a> {
        let status = self.selected_status(scene);
        let hint = status.hint.filter(|_| scene.editing.is_none());
        Status { hint, ..status }
    }

    /// What the band shows of the selected session, its label
    /// `name • title` in its colour (#861), with no machine: the links
    /// slot says where it comes from (LNK-09).
    fn selected_status<'a>(&'a self, scene: &'a Scene<'a>) -> Status<'a> {
        let status = Status {
            label: NO_SELECTION.to_owned(),
            mode: mode_name(scene.mode),
            waiting: scene.waiting,
            links: status::LinksSlot::new(
                scene.relays,
                scene.session.as_ref().map(|session| session.id),
                scene.store_notice,
            ),
            hint: self.hint(scene.mode),
            items: self.items.as_deref(),
            ..Status::default()
        };
        let Some(session) = &scene.session else {
            return status;
        };
        let colour = session
            .annotations
            .color
            .map(crate::annotations::draw_colour);
        Status {
            label: named(session.annotations, session.label),
            status: Some((session.status, session.state)),
            control: control_slot(session),
            error: error(scene.notice, session.error, scene.late),
            failed: failed(scene.notice, session.error),
            colour,
            ..status
        }
    }

    /// The modes of the application whose canvas is shown uncovered, which
    /// the host follows: its keypad mode, and its mouse tracking level
    /// (owner decision on #111). Modal UI and every other screen get the
    /// host's own numeric keypad and the monitor's own mouse tracking.
    fn followed(&self, scene: &Scene<'_>) -> Option<Modes> {
        let shown = self.shows_canvas(scene.covered() || scene.drawer.is_focused());
        let view = scene
            .session
            .as_ref()
            .and_then(|session| session.canvas.view());
        view.filter(|_| shown).map(|view| view.modes())
    }

    /// The body with nothing selected, centred: its [`state`], then any
    /// [`incomplete`] discovery under it, so a list is never presented as
    /// complete. A problem with the saved choices is a notice toast (#859).
    fn body(scene: &Scene<'_>, buffer: &mut Buffer, below: Rect) {
        let incomplete = incomplete(scene.incomplete, scene.late);
        let state = state(scene.notice, scene.progress.as_deref(), scene.rows);
        let lines: Vec<_> = std::iter::once(state)
            .chain(incomplete.iter().map(String::as_str))
            .map(Line::from)
            .collect();
        centred(lines, buffer, below);
    }

    /// The selected session's canvas below the top row, what it says
    /// reversed during a dropped key's `flash`; returns the cursor its view
    /// shows, if any.
    fn canvas(
        &mut self,
        id: &SessionAt,
        (canvas, flash): (&Canvas<'_>, bool),
        (buffer, underlines): (&mut Buffer, &mut Underlines),
        below: Rect,
    ) -> Option<HostCursor> {
        match canvas {
            Canvas::View(view) => return self.view(id, view, buffer, underlines, below),
            Canvas::Retained(view, _) => {
                painted(view, (buffer, (below.x, below.y)), underlines);
            }
            text => centred(Self::text(text, flash), buffer, below),
        }
        None
    }

    /// The lines a canvas with no view says, centred: why the take control screen
    /// shows, or no content, the condition and any overlay. A
    /// dropped key's `flash` reverses the whole take control screen, and of
    /// a session with no content only that it has none (#1503).
    fn text<'a>(canvas: &Canvas<'a>, flash: bool) -> Vec<Line<'a>> {
        let why = [Style::new(), Style::new().reversed()][usize::from(flash)];
        match canvas {
            Canvas::TakeControlScreen(screen) => vec![Span::styled(says(*screen), why).into()],
            Canvas::NoContent(condition, recovery) => {
                [Span::styled(NO_CONTENT, why).into(), Line::from(*condition)]
                    .into_iter()
                    .chain(recovery.map(|recovery| overlay(recovery).into()))
                    .collect()
            }
            _ => Vec::new(),
        }
    }
}

impl Screen {
    /// Draws the shown toast where it sits now, if it has room and a clear
    /// spot (toasts.md, "Placement"), and says where; a toast with neither
    /// is left out and noted, to go back to the queue (TST-04).
    fn toast(&mut self, scene: &Scene<'_>, buffer: &mut Buffer) -> Option<Rect> {
        let showing = scene.toasts.showing(scene.now);
        self.unplaced = false;
        let showing = showing?;
        let row = (showing.toast.session.as_ref())
            .and_then(|id| scene.rows.iter().find(|row| row.id == *id));
        let machine = row.and_then(|row| {
            row.machine
                .as_deref()
                .filter(|machine| *machine != climon2_monitor::LOCAL)
        });
        let name = row
            .and_then(|row| row.annotations.name.as_ref())
            .map(|name| name.as_str());
        let colour = row
            .and_then(|row| row.annotations.color)
            .map(crate::annotations::draw_colour);
        let lines = toast::Lines {
            name_colour: colour.and_then(|colour| scene.theme.text(colour).fg),
            ..self.says(showing.toast, (machine, name))
        };
        let rect = self.place(&lines);
        self.unplaced = rect.is_none();
        let colour = toast::border_colour(showing.toast.kind, scene.theme, &self.toast_colours);
        let rect = rect?;
        toast::render((&showing, &lines), rect, (colour, scene.colours), buffer);
        Some(rect)
    }
}

/// The host cursor: the palette query's while it is open, a links dialog
/// form's focused field's while one is open, the search's while the large
/// sessions drawer is open, otherwise the selected session's while the
/// host has room for it; none while the key bindings screen or the Delete
/// confirmation covers them.
/// Whether a modal element that shows its own cursor is open: the large
/// sessions drawer, the palette, the links dialog or the annotations
/// editor while it holds the keys.
fn takes_cursor(scene: &Scene<'_>) -> bool {
    let open = [
        scene.palette.is_open(),
        scene.links.is_open(),
        scene.edits(),
    ];
    scene.drawer.is_large() || open.contains(&true)
}

fn shown_cursor(
    scene: &Scene<'_>,
    session: Option<HostCursor>,
    search: Option<HostCursor>,
) -> Option<HostCursor> {
    let cursor = if takes_cursor(scene) {
        search
    } else {
        session.filter(|_| !scene.drawer.is_focused())
    };
    let modal = scene.bindings.is_open();
    cursor.filter(|_| !modal && scene.asking.is_none())
}

impl Screen {
    /// The session's view below the top row, unless its application's
    /// synchronized update is open: then the canvas last painted for it
    /// at this host size stays, so a half-drawn screen never shows (the
    /// daemon ends an update still open after 150 ms). The top row and
    /// any overlay are drawn as ever.
    fn view(
        &mut self,
        id: &SessionAt,
        view: &vt::View<'_>,
        buffer: &mut Buffer,
        underlines: &mut Underlines,
        below: Rect,
    ) -> Option<HostCursor> {
        let origin = (below.x, below.y);
        let held = self.coherent.as_ref().filter(|held| {
            let at = held.buffer.area == buffer.area && held.origin == origin;
            view.synchronizing() && held.id == *id && at
        });
        if let Some(held) = held {
            let canvas = usize::from(below.y * buffer.area.width)..;
            buffer.content[canvas.clone()].clone_from_slice(&held.buffer.content[canvas]);
            underlines.clone_from(&held.underlines);
            return held.cursor;
        }
        let cursor = painted(view, (buffer, origin), underlines);
        self.coherent = Some(Coherent {
            origin,
            id: id.clone(),
            buffer: buffer.clone(),
            underlines: underlines.clone(),
            cursor,
        });
        cursor
    }
}

/// The body's state with nothing selected: the attention jump's `notice` while it
/// shows (owner decision on #114), otherwise the startup progress while the
/// initial collection lasts, otherwise the empty state until a row exists,
/// then that nothing is selected.
fn state<'a>(notice: Option<&'a str>, progress: Option<&'a str>, rows: &[View]) -> &'a str {
    let idle = [EMPTY, UNSELECTED][usize::from(!rows.is_empty())];
    notice.or(progress).unwrap_or(idle)
}

/// Why discovery is incomplete: the latest pass's reason, then whether the
/// initial collection ended with sessions still starting.
fn incomplete(pass: Option<&str>, late: bool) -> Vec<String> {
    pass.map(|why| format!("Discovery incomplete: {why}"))
        .into_iter()
        .chain(late.then(|| LATE_INCOMPLETE.to_owned()))
        .collect()
}

/// `lines`, each centred, in the middle of `area`.
pub(super) fn centred(lines: Vec<Line<'_>>, buffer: &mut Buffer, area: Rect) {
    let height = Constraint::Length(lines.len() as u16);
    Paragraph::new(lines)
        .centered()
        .render(area.centered_vertically(height), buffer);
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::tests::{below, id, keymap, model};
    use super::*;
    pub(in crate::screen) const EMPTY: climon2_monitor::annotations::Annotations =
        climon2_monitor::annotations::Annotations {
            name: None,
            color: None,
            note: None,
        };
    use climon2_core::config::tui::Width;
    use climon2_core::keys::ControlKey;
    use climon2_monitor::{SessionState, diagnostic};
    use climon2_vt::{Model, Parser};

    /// KEY-06 and CHR-01 (pure supplement): the status drawer's hint
    /// names the command palette's key for the mode, the same key after the
    /// prefix in Prefixed mode; with key hints off there is none.
    #[test]
    fn the_palette_hint_follows_the_key_mode() {
        let size = TerminalSize { cols: 80, rows: 24 };
        let screen = Screen::new(size, &keymap("t"), true);
        assert_eq!(screen.hint(KeyMode::Direct), Some("Ctrl+P: Commands"));
        assert_eq!(
            screen.hint(KeyMode::Prefixed),
            Some("Ctrl+5 then Ctrl+P: Commands")
        );
        let quiet = Screen::new(size, &keymap("t"), false);
        assert_eq!(quiet.hint(KeyMode::Direct), None);
        assert_eq!(mode_name(KeyMode::Prefixed), "Prefixed");
    }

    /// The canvas a screen 50 by 6 paints, as text below its top row: an
    /// odd spare row or column falls before the text.
    fn shown(canvas: &Canvas<'_>) -> Vec<String> {
        let size = TerminalSize { cols: 50, rows: 6 };
        let mut screen = Screen::new(size, &keymap("t"), true);
        let mut buffer = Buffer::empty(Rect::new(0, 0, 50, 6));
        let below = Rect::new(0, 1, 50, 5);
        let canvas_of = (&mut buffer, &mut Underlines::new());
        assert_eq!(
            screen.canvas(&id(), (canvas, false), canvas_of, below),
            None
        );
        (1..6)
            .map(|y| {
                let row: String = (0..50).map(|x| buffer[(x, y)].symbol()).collect();
                row.trim_end().to_owned()
            })
            .collect()
    }

    /// CTL-02 and INP-01 (pure supplement, #110): the take control screen
    /// says the session is viewed elsewhere once another client took
    /// control, and otherwise only that it is not controlled here
    /// (#400), centred alone; a row selected without a connected
    /// client says it has no terminal content and its condition; a blank
    /// canvas shows nothing.
    #[test]
    fn the_take_control_screen_and_the_no_content_state_say_why_nothing_is_painted() {
        let says = [
            (
                TakeControlScreen::TakenOver,
                "      This session is being viewed elsewhere.",
            ),
            (
                TakeControlScreen::NotControlled,
                "       This session is not controlled here.",
            ),
        ];
        for (screen, line) in says {
            let canvas = Canvas::TakeControlScreen(screen);
            assert_eq!(shown(&canvas), ["", "", line, "", ""]);
        }
        assert_eq!(
            shown(&Canvas::NoContent("Starting", None)),
            [
                "",
                "",
                "         No terminal content is available.",
                "                     Starting",
                "",
            ]
        );
        assert_eq!(shown(&Canvas::Nothing), ["", "", "", "", ""]);
    }

    /// CHR-01 and CFG-01 (pure supplement, #2053; keys.md, "Key hints and
    /// the first-run toast"): in either key mode, with key hints on or off,
    /// the empty screen says only that there are no sessions, with any
    /// incomplete discovery under it, and the take control screen only why
    /// the session is not shown: neither names a key.
    #[test]
    fn the_empty_and_take_control_screens_name_no_key() {
        let under = |hints, mode, taken: bool, late| {
            let size = TerminalSize { cols: 60, rows: 6 };
            let mut screen = Screen::new(size, &keymap("t"), hints);
            let id = id();
            let session = Session {
                id: &id,
                label: "Paint",
                annotations: &EMPTY,
                status: "Idle",
                state: SessionState::Idle,
                control: "Not controlling",
                error: None,
                canvas: Canvas::TakeControlScreen(TakeControlScreen::TakenOver),
            };
            let closed = crate::drawer::SessionsDrawer::new(false, Width::Percent(20));
            let frame = staged(
                &mut screen,
                (session, &closed, &[]),
                (instant(), false),
                (&crate::theme::Colours::new(None), None),
                (&Toasts::default(), None),
                Also::default(),
                |screen, mut scene| {
                    scene.session = scene.session.filter(|_| taken);
                    (scene.mode, scene.late) = (mode, late);
                    screen.frame(&scene)
                },
            );
            below(&frame.buffer)
        };
        let empty = "                    No sessions to show.";
        let incomplete = "   Discovery incomplete: some sessions are still starting";
        let taken = "           This session is being viewed elsewhere.";
        for hints in [true, false] {
            for mode in [KeyMode::Direct, KeyMode::Prefixed] {
                assert_eq!(under(hints, mode, false, false), ["", "", empty, "", ""]);
                assert_eq!(
                    under(hints, mode, false, true),
                    ["", "", empty, incomplete, ""]
                );
                assert_eq!(under(hints, mode, true, false), ["", "", taken, "", ""]);
            }
        }
    }

    /// REC-02 (pure supplement; owner decisions on #116): a lost session's
    /// retained history is painted read-only, with no cursor and nothing
    /// over it; with no history, the no-content state says under its
    /// condition exactly `Reconnecting...` while a retry is scheduled or
    /// running, why recovery stopped once rejected, or that the session no
    /// longer exists.
    #[test]
    fn a_lost_session_shows_its_history_or_what_its_recovery_does() {
        let model = model(50, 5, b"one\r\ntwo\r\nthree\r\nfour\r\nfive\r\nsix");
        let retrying = Recovery::Retrying("transport io_error: reset".into());
        let rejected = Recovery::Rejected("unsupported_capability".into());
        assert_eq!(
            shown(&Canvas::Retained(model.view(), Some(&retrying))),
            ["two", "three", "four", "five", "six"]
        );
        let none = |recovery| shown(&Canvas::NoContent("Disconnected", recovery));
        let centred =
            |text: &str| format!("{:>width$}", text, width = (50 + text.len()).div_ceil(2));
        let content = |overlay: &str| {
            vec![
                String::new(),
                "         No terminal content is available.".to_owned(),
                centred("Disconnected"),
                centred(overlay),
                String::new(),
            ]
        };
        assert_eq!(none(Some(&retrying)), content("Reconnecting..."));
        assert_eq!(
            none(Some(&rejected)),
            content("Not reconnecting: unsupported_capability")
        );
        assert_eq!(
            none(Some(&Recovery::Gone)),
            content("Session no longer exists")
        );
        assert_eq!(diagnostic(&retrying), "transport io_error: reset");
        assert_eq!(diagnostic(&rejected), "unsupported_capability");
        assert_eq!(diagnostic(&Recovery::Gone), "Session no longer exists");
    }

    /// DSC-01 (initial-selection case, pure supplement) and the owner's
    /// wording of 2026-11-16: with nothing selected the body reads the
    /// startup progress while collecting, otherwise the empty state until a
    /// row exists and then that nothing is selected; the attention jump's notice
    /// replaces either while it shows (NOT-03, owner decision on #114); an
    /// incomplete pass and
    /// a collection that ended with sessions still starting are each said
    /// as discovery incomplete, the pass first.
    #[test]
    fn the_body_says_the_startup_progress_or_the_state_and_any_incompleteness() {
        let row = View {
            id: id(),
            status: "Idle".into(),
            state: SessionState::Idle,
            machine: None,
            label: "Row".into(),
            since: std::time::SystemTime::UNIX_EPOCH,
            annotations: Default::default(),
        };
        let progress = "Connecting to 2 sessions (1 ready)";
        assert_eq!(state(None, Some(progress), &[]), progress);
        let rows = std::slice::from_ref(&row);
        assert_eq!(state(None, Some(progress), rows), progress);
        assert_eq!(state(None, None, &[]), "No sessions to show.");
        assert_eq!(state(None, None, rows), "No session selected.");
        let notice = "No sessions need attention";
        assert_eq!(state(Some(notice), Some(progress), rows), notice);
        assert_eq!(state(Some(notice), None, &[]), notice);
        assert_eq!(incomplete(None, false), Vec::<String>::new());
        assert_eq!(
            incomplete(Some("the pass deadline passed"), true),
            [
                "Discovery incomplete: the pass deadline passed",
                "Discovery incomplete: some sessions are still starting",
            ]
        );
        assert_eq!(
            incomplete(None, true),
            ["Discovery incomplete: some sessions are still starting"]
        );
    }

    /// What a host `cols` by 4 receives of `model`'s session in one frame:
    /// whether its keypad is in application mode, and the cursor, under the
    /// large sessions drawer, the key bindings screen or the command palette
    /// when they are open.
    fn received(
        cols: u16,
        model: &Model,
        [large, screen_open, palette_open]: [bool; 3],
    ) -> (bool, Option<HostCursor>) {
        let prefix = ControlKey::from_byte(0x1d).unwrap();
        let home = tempfile::tempdir().unwrap();
        let layout = climon2_core::layout::HomeLayout::at(home.path()).unwrap();
        let mut screen = Screen::new(TerminalSize { cols, rows: 4 }, &keymap("t"), false);
        let mut drawer = crate::drawer::SessionsDrawer::new(false, Width::Percent(20));
        if large {
            drawer.enlarge(&[], None);
        }
        screen.sessions(drawer.committed());
        let id = id();
        let toasts = Toasts::default();
        let colours = crate::theme::Colours::new(None);
        let links = crate::links::LinksDialog::new(prefix, &keymap("t"), true);
        let mut bindings = crate::bindings::tests::closed(&layout);
        if screen_open {
            bindings.open();
        }
        let mut palette = crate::command_palette::CommandPalette::new(Vec::new(), 64);
        if palette_open {
            palette.open(climon2_monitor::command::Context::default());
        }
        let scene = Scene {
            palette: &palette,
            palette_look: crate::command_palette::Look {
                theme: Theme::new(None),
                available: &|_, _| Ok(()),
                keys: &|_, _| Vec::new(),
                bell: true,
            },
            bindings: &bindings,
            links: &links,
            relays: &[],
            rows: &[],
            drawer: &drawer,
            selected: None,
            strip: None,
            unsupported: false,
            asking: None,
            incomplete: None,
            progress: None,
            late: false,
            notice: None,
            toasts: &toasts,
            colours: &colours,
            now: instant(),
            flash: false,
            selection: None,
            session: Some(Session {
                id: &id,
                label: "Paint",
                annotations: &EMPTY,
                status: "Idle",
                state: SessionState::Idle,
                control: "Controlling",
                error: None,
                canvas: Canvas::View(model.view()),
            }),
            theme: Theme::new(None),
            mode: KeyMode::Direct,
            waiting: false,
            store_notice: false,
            tint: None,
            editing: None,
            freeze: None,
        };
        let frame = screen.frame(&scene);
        (frame.keypad, frame.cursor)
    }

    /// When the frames below are drawn: no toast shows in them, so any
    /// instant does; a fixed one, read from no running clock.
    pub(in crate::screen) fn instant() -> Instant {
        climon2_platform::clock::epoch()
    }

    /// A frame of a remote session `Paint` on `laptop` showing `model`,
    /// with a relay remembered, on a host 60 by `rows` with `chrome`.
    pub(in crate::screen) fn chromed(rows: u16, chrome: Chrome, model: &Model) -> (Screen, Frame) {
        let closed = crate::drawer::SessionsDrawer::new(false, Width::Percent(20));
        drawered((60, rows), chrome, model, &closed)
    }

    /// [`chromed`], on a host of any size with the small sessions `drawer`.
    pub(in crate::screen) fn drawered(
        (cols, rows): (u16, u16),
        chrome: Chrome,
        model: &Model,
        drawer: &crate::drawer::SessionsDrawer,
    ) -> (Screen, Frame) {
        let mut screen = Screen::new(TerminalSize { cols, rows }, &keymap("t"), true);
        screen.chrome(chrome);
        screen.sessions(drawer.committed());
        let frame = framed(&mut screen, model, drawer, instant());
        (screen, frame)
    }

    /// The frame `screen` draws at `now` of a remote session `Paint` on
    /// `laptop` showing `model`, with a relay remembered and the small
    /// sessions `drawer`.
    pub(in crate::screen) fn framed(
        screen: &mut Screen,
        model: &Model,
        drawer: &crate::drawer::SessionsDrawer,
        now: Instant,
    ) -> Frame {
        let colours = crate::theme::Colours::new(None);
        framed_in(screen, (model, drawer, &[]), now, (&colours, None))
    }

    /// [`framed`], the host's colours known as `colours` say, and any
    /// annotations editor open as `editing`.
    pub(in crate::screen) fn framed_in(
        screen: &mut Screen,
        shown: (&Model, &crate::drawer::SessionsDrawer, &[View]),
        now: Instant,
        look: (&crate::theme::Colours, Option<Editing<'_>>),
    ) -> Frame {
        framed_toasting(screen, shown, now, look, &Toasts::default())
    }

    /// [`framed_in`], `toasts` showing over it.
    fn framed_toasting(
        screen: &mut Screen,
        (model, drawer, rows): (&Model, &crate::drawer::SessionsDrawer, &[View]),
        now: Instant,
        (colours, editing): (&crate::theme::Colours, Option<Editing<'_>>),
        toasts: &Toasts,
    ) -> Frame {
        let session = Session {
            id: &status::links_slot::tests::on(1),
            label: "Paint",
            annotations: &EMPTY,
            status: "Idle",
            state: SessionState::Idle,
            control: "Controlling",
            error: None,
            canvas: Canvas::View(model.view()),
        };
        framed_session(
            screen,
            (session, drawer, rows),
            (now, false),
            (colours, editing),
            (toasts, None),
        )
    }

    /// The frame `screen` draws of `session`, as [`framed_toasting`] does,
    /// with any text selection on it.
    pub(in crate::screen) fn framed_session(
        screen: &mut Screen,
        shown: (Session<'_>, &crate::drawer::SessionsDrawer, &[View]),
        (now, flash): (Instant, bool),
        over: (&crate::theme::Colours, Option<Editing<'_>>),
        marked: (&Toasts, Option<&crate::selection::TextSelection>),
    ) -> Frame {
        let also = Also::default();
        staged(
            screen,
            shown,
            (now, flash),
            over,
            marked,
            also,
            |screen, scene| screen.frame(&scene),
        )
    }

    /// What a staged scene has besides: the monitor's notice, the command
    /// palette open over it, and Snapshot mode.
    #[derive(Clone, Copy, Default)]
    pub(in crate::screen) struct Also<'a> {
        pub(in crate::screen) notice: Option<&'a str>,
        pub(in crate::screen) palette: bool,
        /// Snapshot mode on this frozen frame, with these cells selected.
        pub(in crate::screen) freeze: Option<(&'a Frozen, &'a [Stretch])>,
    }

    /// What `act` makes of `screen` and the scene the frames above are
    /// drawn of, with what it has `also`.
    pub(in crate::screen) fn staged<R>(
        screen: &mut Screen,
        (session, drawer, rows): (Session<'_>, &crate::drawer::SessionsDrawer, &[View]),
        (now, flash): (Instant, bool),
        (colours, editing): (&crate::theme::Colours, Option<Editing<'_>>),
        (toasts, selection): (&Toasts, Option<&crate::selection::TextSelection>),
        also: Also<'_>,
        act: impl FnOnce(&mut Screen, Scene<'_>) -> R,
    ) -> R {
        screen.edits(editing.as_ref().map(Editing::shown), now);
        let prefix = ControlKey::from_byte(0x1d).unwrap();
        let home = tempfile::tempdir().unwrap();
        let layout = climon2_core::layout::HomeLayout::at(home.path()).unwrap();
        let relays = [status::links_slot::tests::relay(1, "laptop", None)];
        let links = crate::links::LinksDialog::new(prefix, &keymap("t"), true);
        let bindings = crate::bindings::tests::closed(&layout);
        let offered = climon2_monitor::command::Command::all().collect();
        let mut palette = crate::command_palette::CommandPalette::new(offered, 64);
        if also.palette {
            palette.open(climon2_monitor::command::Context::default());
        }
        let scene = Scene {
            palette: &palette,
            bindings: &bindings,
            palette_look: crate::command_palette::Look {
                theme: Theme::new(None),
                available: &|_, _| Ok(()),
                keys: &|_, _| Vec::new(),
                bell: true,
            },
            links: &links,
            relays: &relays,
            rows,
            drawer,
            selected: None,
            strip: None,
            unsupported: false,
            asking: None,
            incomplete: None,
            progress: None,
            late: false,
            notice: also.notice,
            toasts,
            colours,
            now,
            flash,
            session: Some(session),
            selection,
            theme: colours.theme(),
            mode: KeyMode::Direct,
            waiting: false,
            store_notice: false,
            tint: None,
            editing,
            freeze: also.freeze.map(|(frozen, marks)| Freeze {
                frozen,
                marks: marks.to_vec(),
            }),
        };
        act(screen, scene)
    }

    /// REC-02 and CHR-01 (pure supplement; chrome.md, "Read-only history"):
    /// over retained history the control slot reads `Read-only` and the tab
    /// sits in the session frame's top edge in its colour, right of the
    /// collapsed drawer, covering none of the history; with chrome off it takes
    /// the history's top row. A live session has neither.
    #[test]
    fn rec_02_retained_history_shows_its_tab_and_reads_read_only() {
        let model = model(44, 7, b"one\r\ntwo");
        let retrying = Recovery::Retrying("link lost".into());
        let on = Chrome {
            on: true,
            hidden: false,
        };
        let off = Chrome { on: false, ..on };
        let drawn = |chrome, canvas| {
            let mut screen = Screen::new(TerminalSize { cols: 53, rows: 10 }, &keymap("t"), true);
            screen.chrome(chrome);
            let drawer = crate::drawer::SessionsDrawer::new(true, Width::Cells(12));
            screen.sessions(drawer.committed());
            let colours = crate::theme::Colours::new(None);
            let session = Session {
                id: &id(),
                label: "",
                annotations: &EMPTY,
                status: "Link lost",
                state: SessionState::LinkLost,
                control: "Not controlling",
                error: None,
                canvas,
            };
            let shown = (session, &drawer, &[][..]);
            let look = (&colours, None);
            framed_session(
                &mut screen,
                shown,
                (instant(), false),
                look,
                (&Toasts::default(), None),
            )
            .buffer
        };
        let retained = || Canvas::Retained(model.view(), Some(&retrying));
        let framed = drawn(on, retained());
        assert!(
            text(&framed, 0).contains(" Read-only "),
            "{}",
            text(&framed, 0)
        );
        let edge = format!(
            "{}▄▄ Link lost · Reconnecting... · read-only hi…▄▄",
            "─".repeat(5)
        );
        assert_eq!(text(&framed, 1), edge);
        let bold = Modifier::BOLD | Modifier::REVERSED;
        let look = |x: u16| (framed[(x, 1)].fg, framed[(x, 1)].modifier);
        assert_eq!(look(7), (Color::DarkGray, bold));
        assert_eq!(look(50), (Color::DarkGray, bold));
        assert_eq!(look(6), (Color::DarkGray, Modifier::empty()));
        assert!(text(&framed, 3).contains("█ one "), "{}", text(&framed, 3));
        let bare = drawn(off, retained());
        let row = text(&bare, 1);
        assert!(
            row.ends_with("─ Link lost · Reconnecting... · read-only histor…"),
            "{row}"
        );
        assert!(text(&bare, 2).contains("two"), "{}", text(&bare, 2));
        let live = drawn(on, Canvas::View(model.view()));
        assert_eq!(
            text(&live, 1),
            format!("{}{}", "─".repeat(5), "▄".repeat(48))
        );
        assert!(!text(&live, 0).contains("Read-only"));
    }

    /// INP-06 and TRM-04 (pure supplement; keys.md, "Dropped keys"): a
    /// flash turns the take control screen's text, that a session has no
    /// content, but neither its condition nor its recovery, reversed, and
    /// what is reversed already, the read-only history tab and the
    /// too-small row, plain. Nothing moves, and a live session's screen
    /// does not change.
    #[test]
    fn inp_06_a_flash_reverses_the_reason_and_moves_nothing() {
        fn drawn(rows: u16, canvas: Canvas<'_>, flash: bool) -> Buffer {
            let mut screen = Screen::new(TerminalSize { cols: 60, rows }, &keymap("t"), true);
            screen.chrome(Chrome {
                on: true,
                hidden: false,
            });
            let drawer = crate::drawer::SessionsDrawer::new(false, Width::Cells(12));
            let session = Session {
                id: &id(),
                label: "",
                annotations: &EMPTY,
                status: "Link lost",
                state: SessionState::LinkLost,
                control: "Not controlling",
                error: None,
                canvas,
            };
            let shown = (session, &drawer, &[][..]);
            let look = (&crate::theme::Colours::new(None), None);
            let at = (instant(), flash);
            framed_session(&mut screen, shown, at, look, (&Toasts::default(), None)).buffer
        }
        let model = model(56, 5, b"one");
        let retrying = Recovery::Retrying("link lost".into());
        // The text whose cells change, and their modifiers before and in
        // the flash.
        let flashed = |rows, [before, during]: [Canvas<'_>; 2]| {
            let (before, during) = (drawn(rows, before, false), drawn(rows, during, true));
            let cells = before.content.iter().zip(&during.content);
            let mut said = String::new();
            let mut looks = Vec::new();
            for (before, during) in cells {
                assert_eq!(before.symbol(), during.symbol(), "nothing moves");
                if before != during {
                    said.push_str(before.symbol());
                    looks.push((before.modifier, during.modifier));
                }
            }
            looks.dedup();
            (said, looks)
        };
        let (plain, reversed) = (Modifier::empty(), Modifier::REVERSED);
        assert_eq!(
            flashed(
                12,
                [(); 2].map(|()| Canvas::TakeControlScreen(TakeControlScreen::NotControlled))
            ),
            (
                "This session is not controlled here.".to_owned(),
                vec![(plain, reversed)]
            )
        );
        assert_eq!(
            flashed(
                12,
                [(); 2].map(|()| Canvas::NoContent("Starting", Some(&retrying)))
            ),
            (NO_CONTENT.to_owned(), vec![(plain, reversed)])
        );
        assert_eq!(
            flashed(
                12,
                [(); 2].map(|()| Canvas::Retained(model.view(), Some(&retrying)))
            ),
            (
                " Link lost · Reconnecting... · read-only history ".to_owned(),
                vec![(Modifier::BOLD | reversed, plain)]
            )
        );
        let small = flashed(3, [(); 2].map(|()| Canvas::View(model.view())));
        assert_eq!(small, (format!("{TOO_SMALL:<60}"), vec![(reversed, plain)]));
        let live = flashed(12, [(); 2].map(|()| Canvas::View(model.view())));
        assert_eq!(live, (String::new(), vec![]));
    }

    /// TST-05 (pure supplement, #1474): a session's toast starts with its
    /// row's machine as a chip while that is remote, and names no machine
    /// while it is this one.
    #[test]
    fn tst_05_a_toast_names_a_remote_rows_machine_only() {
        let toasted = |machine: &str| {
            let timings = climon2_monitor::toast::Timings {
                border: std::time::Duration::ZERO,
                hold: std::time::Duration::from_secs(5),
                fade: std::time::Duration::ZERO,
            };
            let mut toasts = Toasts::new(timings);
            let news = climon2_monitor::News::Final { succeeded: false };
            toasts.announce(&id(), news, "web".to_owned(), false);
            let now = instant();
            toasts.advance(now, |_| true);
            let row = View {
                id: id(),
                status: "Failed".into(),
                state: SessionState::Idle,
                machine: Some(machine.to_owned()),
                label: "web".into(),
                since: std::time::SystemTime::UNIX_EPOCH,
                annotations: Default::default(),
            };
            let mut screen = Screen::new(TerminalSize { cols: 60, rows: 10 }, &keymap("t"), true);
            let closed = crate::drawer::SessionsDrawer::new(false, Width::Percent(20));
            let colours = crate::theme::Colours::new(None);
            let shown = (&model(60, 7, b""), &closed, std::slice::from_ref(&row));
            let frame = framed_toasting(&mut screen, shown, now, (&colours, None), &toasts);
            (0..10).map(|y| text(&frame.buffer, y)).collect::<String>()
        };
        let remote = toasted("pi");
        assert!(remote.contains("│  pi  web"), "{remote}");
        let local = toasted(climon2_monitor::LOCAL);
        assert!(local.contains("│ web"), "{local}");
    }

    /// TST-05 (pure supplement, #1492): a session's toast draws its name in
    /// its row's colour, a black one bright black to be read, and in no
    /// colour in monochrome; the border stays in the toast's.
    #[test]
    fn tst_05_a_toasts_name_takes_its_rows_colour() {
        use climon2_monitor::annotations::{Color as Session, Name};
        let drawn = |colour, no_color: Option<&str>| {
            let mut toasts = Toasts::new(climon2_monitor::toast::Timings {
                border: std::time::Duration::ZERO,
                hold: std::time::Duration::from_secs(5),
                fade: std::time::Duration::ZERO,
            });
            let news = climon2_monitor::News::Final { succeeded: false };
            toasts.announce(&id(), news, "vim".to_owned(), false);
            let now = instant();
            toasts.advance(now, |_| true);
            let row = View {
                id: id(),
                status: "Failed".into(),
                state: SessionState::FailedExit,
                machine: None,
                label: "vim".into(),
                since: std::time::SystemTime::UNIX_EPOCH,
                annotations: climon2_monitor::annotations::Annotations {
                    name: Name::new("web".to_owned()),
                    color: Some(colour),
                    ..Default::default()
                },
            };
            let mut screen = Screen::new(TerminalSize { cols: 60, rows: 10 }, &keymap("t"), true);
            let closed = crate::drawer::SessionsDrawer::new(false, Width::Percent(20));
            let colours = crate::theme::Colours::new(no_color.map(std::ffi::OsStr::new));
            let shown = (&model(60, 7, b""), &closed, std::slice::from_ref(&row));
            let frame = framed_toasting(&mut screen, shown, now, (&colours, None), &toasts);
            let line = text(&frame.buffer, 7);
            let start = line.find("│ web • vim │").expect("the toast");
            let start = line[..start].chars().count() as u16;
            [0, 2, 4, 8].map(|at| frame.buffer[(start + at, 7)].fg)
        };
        let (red, green) = (ratatui::style::Color::Red, ratatui::style::Color::Green);
        assert_eq!(drawn(Session::Green, None), [red, green, green, red]);
        let gray = ratatui::style::Color::DarkGray;
        assert_eq!(drawn(Session::Black, None), [red, gray, gray, red]);
        let none = ratatui::style::Color::Reset;
        assert_eq!(drawn(Session::Green, Some("1")), [none; 4]);
    }

    /// TST-04 (pure supplement): a frame too narrow for the shown toast
    /// hands it back to the queue; a frame with no toast hands nothing back.
    #[test]
    fn tst_04_only_a_toast_with_no_room_goes_back_to_the_queue() {
        let mut toasts = Toasts::new(climon2_monitor::toast::Timings {
            border: std::time::Duration::ZERO,
            hold: std::time::Duration::from_secs(5),
            fade: std::time::Duration::ZERO,
        });
        let news = climon2_monitor::News::Final { succeeded: false };
        toasts.announce(&id(), news, "web".to_owned(), false);
        let now = instant();
        toasts.advance(now, |_| true);
        let mut screen = Screen::new(TerminalSize { cols: 8, rows: 12 }, &keymap("t"), true);
        let closed = crate::drawer::SessionsDrawer::new(false, Width::Percent(20));
        let colours = crate::theme::Colours::new(None);
        let shown = (&model(8, 9, b""), &closed, &[][..]);
        framed_toasting(&mut screen, shown, now, (&colours, None), &toasts);
        assert!(screen.unplaced());
        framed_in(&mut screen, shown, now, (&colours, None));
        assert!(!screen.unplaced());
    }

    pub(in crate::screen) fn text(buffer: &Buffer, row: u16) -> String {
        (0..buffer.area.width)
            .map(|x| buffer[(x, row)].symbol())
            .collect()
    }

    /// INP-02 and TRM-01 (pure supplement): the session's application
    /// keypad mode and its cursor reach the host only while its canvas
    /// shows. Either modal alone over it gives the host its own numeric
    /// keypad and no session cursor, and so does a host too small for a
    /// session.
    #[test]
    fn a_modal_or_a_small_host_keeps_the_sessions_keypad_mode_and_cursor() {
        let session = model(10, 3, b"\x1b=\x1b[2;3H");
        let cursor = Some(HostCursor {
            column: 2,
            row: 2,
            style: 0,
        });
        assert_eq!(received(10, &session, [false; 3]), (true, cursor));
        // The sessions list and the palette have cursors of their own.
        let search = Some(HostCursor {
            column: 3,
            row: 2,
            style: 0,
        });
        assert_eq!(
            received(10, &session, [true, false, false]),
            (false, search)
        );
        assert_eq!(received(10, &session, [false, true, false]), (false, None));
        assert_eq!(received(4, &session, [false; 3]), (false, None));
        assert!(!received(10, &session, [false, false, true]).0);
    }

    /// TRM-01 (pure supplement): synchronized updates. While the session's
    /// update is open the canvas painted before it stays, cursor and
    /// underline styles included, and once it ends the whole update shows.
    /// A canvas held for one session or host size is never shown for
    /// another.
    #[test]
    fn an_open_synchronized_update_keeps_the_last_coherent_canvas() {
        let mut screen = Screen::new(TerminalSize { cols: 6, rows: 3 }, &keymap("t"), true);
        let mut model = model(6, 2, b"\x1b[4:3mold\x1b[0m");
        let mut parser = Parser::new();
        let calls = std::cell::Cell::new(0);
        let view = |screen: &mut Screen, model: &Model, id: &SessionAt, cols| {
            let mut buffer = Buffer::empty(Rect::new(0, 0, cols, 3));
            // Each frame's top row is its own.
            calls.set(calls.get() + 1);
            let top = format!("top{}", calls.get());
            buffer.set_string(0, 0, &top, Style::new());
            let mut underlines = Underlines::new();
            let canvas = Rect::new(0, 1, cols, 2);
            let cursor = screen.view(id, &model.view(), &mut buffer, &mut underlines, canvas);
            let drawn: String = (0..cols).map(|x| buffer[(x, 0)].symbol()).collect();
            assert_eq!(drawn.trim_end(), top, "the top row stays");
            (
                below(&buffer),
                underlines,
                cursor.map(|cursor| cursor.column),
            )
        };
        let old = (
            vec!["old".to_owned(), String::new()],
            [((0, 1), 3), ((1, 1), 3), ((2, 1), 3)]
                .into_iter()
                .collect(),
            Some(3),
        );
        assert_eq!(view(&mut screen, &model, &id(), 6), old);
        model
            .feed(&mut parser, b"\x1b[?2026h\x1b[2J\x1b[Hne")
            .unwrap();
        assert_eq!(view(&mut screen, &model, &id(), 6), old);
        // The host shrinks while the update is open.
        assert_eq!(view(&mut screen, &model, &id(), 5).0, ["ne", ""]);
        let other = SessionAt::local("00000000-0000-4000-8000-000000000002".parse().unwrap());
        let half = (
            vec!["ne".to_owned(), String::new()],
            Underlines::new(),
            Some(2),
        );
        assert_eq!(view(&mut screen, &model, &other, 6), half);
        assert_eq!(view(&mut screen, &model, &id(), 5).0, half.0);
        model.feed(&mut parser, b"w\x1b[?2026l").unwrap();
        let new = (
            vec!["new".to_owned(), String::new()],
            Underlines::new(),
            Some(3),
        );
        assert_eq!(view(&mut screen, &model, &id(), 6), new);
    }
}
