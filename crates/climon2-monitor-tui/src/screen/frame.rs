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
    /// only why, in its top row.
    pub(super) fn frame(&mut self, scene: &Scene<'_>) -> Frame {
        let area = Rect::new(0, 0, self.size.cols, self.size.rows);
        let mut buffer = Buffer::empty(area);
        let mut underlines = Underlines::new();
        let below = self.overlay();
        let slid = self.slid(scene.now);
        let session = self.canvas_area(slid);
        let cursor = self.upper(scene, (&mut buffer, &mut underlines), slid);
        let tinted = scene.tint.is_some();
        let edited =
            (scene.editing.as_ref()).and_then(|editing| self.editor_layout(editing, tinted));
        // The drawer's rule runs beside the frame's top edge, as it slides.
        let band = slid.0.saturating_sub(FRAME * u16::from(self.framed()));
        let below_editor = band.max(self.grow(scene.now, edited.as_ref()));
        let search = self.sessions_drawer(scene, &mut buffer, (below_editor, slid.1));
        self.clear = Vec::new();
        let editing = self.editor(scene, edited, (session, &mut buffer));
        let theme = scene.theme;
        let mut clear = std::mem::take(&mut self.clear);
        if let Some(asking) = &scene.asking {
            clear.push(asking.render(below, theme, &mut buffer));
        }
        let look = crate::links::Look {
            relays: scene.relays,
            theme,
            chrome: self.chrome.on,
            tint: scene.tint,
            border: scene.palette_look.border,
        };
        let links = scene.links.render(look, below, &mut buffer);
        clear.extend(links.confirmation);
        clear.extend(scene.bindings.render(below, &mut buffer));
        let query = scene
            .palette
            .render(&scene.palette_look, below, &mut buffer);
        clear.extend(scene.palette.query_line(below));
        self.clear = clear;
        self.toasted = self.toast(scene, &mut buffer);
        let modes = self.followed(scene);
        self.overran &= self.covering.changing() || self.growing.changing();
        Frame {
            buffer,
            cursor: shown_cursor(
                scene,
                cursor.filter(|_| self.desire().is_some()),
                query.or(links.cursor).or(search).or(editing),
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
            top_row(buffer, TOO_SMALL);
            return None;
        }
        let status = self.shown(scene);
        let line = frame_line(&status, scene.theme);
        let spots = self.status(scene, &status, buffer, slid);
        self.spots = spots;
        let below = self.canvas_area(slid);
        let cursor = match &scene.session {
            Some(session) => self.canvas(session.id, &session.canvas, (buffer, underlines), below),
            None => {
                self.body(scene, buffer, below);
                None
            }
        };
        if self.top() == Top::Band {
            band::below(buffer, slid, line);
        }
        let shows = |cursor: &HostCursor| below.contains((cursor.column, cursor.row).into());
        cursor.filter(shows)
    }

    /// The band, with the session frame's top while it shows, or the
    /// status bar or, while the drawers are hidden, nothing, as chrome and
    /// the host's size decide, its bottom `slid` rows on the host's top
    /// rows as it slides (#860); where it drew the parts a click acts on
    /// is kept for the clicks. While the annotations editor is open with
    /// chrome on, it grows from the status drawer instead, until #1493
    /// moves it under the session.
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
        let spots = if framed && scene.editing.is_some() {
            status.drawer(&mut drawn, area, scene.theme)
        } else {
            let form = band::Form {
                framed,
                theme: scene.theme,
                tint: scene.tint,
            };
            let row = Rect { height: 1, ..area };
            let spots = band::band(status, &mut drawn, (row, left), form);
            if framed {
                band::top(&mut drawn, left, frame_line(status, scene.theme));
            }
            spots
        };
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
    /// that none is selected. The key mode, the links and the hint always.
    fn shown<'a>(&'a self, scene: &'a Scene<'a>) -> Status<'a> {
        let status = self.selected_status(scene);
        match &scene.editing {
            Some(editing) => self.edited_status(editing, status),
            None => status,
        }
    }

    /// What the band shows of the selected session, its label
    /// `name • title` in its colour (#861), with no machine: the links
    /// slot says where it comes from (LNK-09).
    fn selected_status<'a>(&'a self, scene: &'a Scene<'a>) -> Status<'a> {
        let status = Status {
            label: NO_SELECTION.to_owned(),
            mode: mode_name(scene.mode),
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
    fn body(&self, scene: &Scene<'_>, buffer: &mut Buffer, below: Rect) {
        let note = self.hint.as_deref();
        let incomplete = incomplete(scene.incomplete, scene.late);
        let state = state(scene.notice, scene.progress.as_deref(), scene.rows);
        let lines: Vec<_> = std::iter::once(state)
            .chain(note)
            .chain(incomplete.iter().map(String::as_str))
            .collect();
        centred(&lines, buffer, below);
    }

    /// The selected session's canvas below the top row; returns the
    /// cursor its view shows, if any.
    fn canvas(
        &mut self,
        id: &SessionAt,
        canvas: &Canvas<'_>,
        (buffer, underlines): (&mut Buffer, &mut Underlines),
        below: Rect,
    ) -> Option<HostCursor> {
        match canvas {
            Canvas::View(view) => return self.view(id, view, buffer, underlines, below),
            Canvas::Retained(view, recovery) => {
                painted(view, (buffer, (below.x, below.y)), underlines);
                if let Some(recovery) = recovery {
                    banner(&overlay(recovery), buffer, below);
                }
            }
            text => {
                let lines = self.text(text);
                let lines: Vec<_> = lines.iter().map(String::as_str).collect();
                centred(&lines, buffer, below);
            }
        }
        None
    }

    /// The lines a canvas with no view says, centred: the take control screen with
    /// any takeover hint, or no content, the condition and any overlay.
    fn text(&self, canvas: &Canvas<'_>) -> Vec<String> {
        match canvas {
            Canvas::TakeControlScreen(screen) => std::iter::once(says(*screen))
                .chain(self.takeover.as_deref())
                .map(str::to_owned)
                .collect(),
            Canvas::NoContent(condition, recovery) => [NO_CONTENT, condition]
                .map(str::to_owned)
                .into_iter()
                .chain(recovery.map(overlay))
                .collect(),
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
        let lines = toast::lines(showing.toast, (machine, name));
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
/// editor.
fn takes_cursor(scene: &Scene<'_>) -> bool {
    let open = [
        scene.palette.is_open(),
        scene.links.is_open(),
        scene.editing.is_some(),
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

/// The session frame's line: the selected session's colour, bright black
/// without one (chrome.md, "The session frame").
fn frame_line(status: &Status<'_>, theme: Theme) -> Style {
    Style::new().fg(theme.colour(status.colour.unwrap_or(Color::DarkGray)))
}

/// The body's state with nothing selected: prefix+j's `notice` while it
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
pub(super) fn centred(lines: &[&str], buffer: &mut Buffer, area: Rect) {
    let height = Constraint::Length(lines.len() as u16);
    let lines: Vec<_> = lines.iter().copied().map(Line::from).collect();
    Paragraph::new(lines)
        .centered()
        .render(area.centered_vertically(height), buffer);
}

/// `text` reversed, with a space either side, on the middle row of `area`
/// and centred across it: an overlay that leaves the rest in view.
fn banner(text: &str, buffer: &mut Buffer, area: Rect) {
    let text = format!(" {text} ");
    let width = (text.width() as u16).min(area.width);
    let x = area.x + (area.width - width) / 2;
    let y = area.y + area.height / 2;
    buffer.set_stringn(x, y, text, width.into(), Style::new().reversed());
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::tests::{below, id, keymap, model};
    use super::*;
    const EMPTY: climon2_monitor::annotations::Annotations =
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
    /// names the command palette's key for the mode, a plain key after the
    /// prefix in Prefixed mode; with key hints off there is none.
    #[test]
    fn the_palette_hint_follows_the_key_mode() {
        let size = TerminalSize { cols: 80, rows: 24 };
        let screen = Screen::new(size, &keymap("t"), true);
        assert_eq!(screen.hint(KeyMode::Direct), Some("Ctrl+P: Commands"));
        assert_eq!(
            screen.hint(KeyMode::Prefixed),
            Some("Ctrl+5 then P: Commands")
        );
        let quiet = Screen::new(size, &keymap("t"), false);
        assert_eq!(quiet.hint(KeyMode::Direct), None);
        assert_eq!(mode_name(KeyMode::Prefixed), "Prefixed");
    }

    /// The canvas a `takeover` screen 50 by 6 paints, as text below its top
    /// row: an odd spare row or column falls before the text.
    fn shown(takeover: &str, hints: bool, canvas: &Canvas<'_>) -> Vec<String> {
        let size = TerminalSize { cols: 50, rows: 6 };
        let screen = Screen::new(size, &keymap(takeover), hints);
        let mut screen = screen;
        let mut buffer = Buffer::empty(Rect::new(0, 0, 50, 6));
        let below = Rect::new(0, 1, 50, 5);
        let canvas_of = (&mut buffer, &mut Underlines::new());
        assert_eq!(screen.canvas(&id(), canvas, canvas_of, below), None);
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
    /// (#400), centred, with the take-control key's hint only while one is
    /// bound and key hints are on; a row selected without a connected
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
            assert_eq!(
                shown("Ctrl+T", true, &canvas),
                ["", "", line, "           Press Ctrl+T to take control", ""]
            );
            assert_eq!(
                shown("t", true, &canvas),
                ["", "", line, "              Press T to take control", ""]
            );
            let alone = ["", "", line, "", ""];
            assert_eq!(shown("Ctrl+T", false, &canvas), alone);
        }
        assert_eq!(
            shown("Ctrl+T", true, &Canvas::NoContent("Starting", None)),
            [
                "",
                "",
                "         No terminal content is available.",
                "                     Starting",
                "",
            ]
        );
        assert_eq!(
            shown("Ctrl+T", true, &Canvas::Nothing),
            ["", "", "", "", ""]
        );
    }

    /// REC-02 (pure supplement; owner decisions on #116): a lost session's
    /// retained history is painted read-only, with no cursor, under exactly
    /// `Reconnecting...` while a retry is scheduled or running, why
    /// recovery stopped once rejected, or that the session no longer
    /// exists; with no history, the no-content state carries the same
    /// overlay under its condition. The control slot says `History` once
    /// scrolled back.
    #[test]
    fn a_lost_session_shows_its_history_read_only_under_its_overlay() {
        let mut model = model(50, 5, b"one\r\ntwo\r\nthree\r\nfour\r\nfive\r\nsix");
        let retrying = Recovery::Retrying("transport io_error: reset".into());
        let rejected = Recovery::Rejected("unsupported_capability".into());
        let history = |recovery| shown("t", true, &Canvas::Retained(model.view(), recovery));
        assert_eq!(
            history(Some(&retrying)),
            [
                "two",
                "three",
                &format!("{:<17}Reconnecting...", "four"),
                "five",
                "six"
            ]
        );
        assert_eq!(history(None), ["two", "three", "four", "five", "six"]);
        let long = Recovery::Rejected("x".repeat(60));
        let clipped = format!(" Not reconnecting: {}", "x".repeat(31));
        assert_eq!(history(Some(&long))[2], clipped, "clipped to the canvas");
        assert_eq!(
            history(Some(&Recovery::Gone))[2],
            format!("{:<13}Session no longer exists", "four")
        );
        let none = |recovery| shown("t", true, &Canvas::NoContent("Disconnected", recovery));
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
        model.scroll(1);
        let session = Session {
            id: &id(),
            label: "Lost",
            annotations: &EMPTY,
            status: "Disconnected",
            state: SessionState::Disconnected,
            control: "Not controlling",
            error: Some(diagnostic(&retrying)),
            canvas: Canvas::Retained(model.view(), Some(&retrying)),
        };
        assert_eq!(control_slot(&session), HISTORY);
    }

    /// DSC-01 (initial-selection case, pure supplement) and the owner's
    /// wording of 2026-11-16: with nothing selected the body reads the
    /// startup progress while collecting, otherwise the empty state until a
    /// row exists and then that nothing is selected; prefix+j's notice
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
                keys: &|_| Vec::new(),
                bell: true,
                border: None,
            },
            bindings: &bindings,
            links: &links,
            relays: &[],
            rows: &[],
            drawer: &drawer,
            selected: None,
            strip: None,
            asking: None,
            incomplete: None,
            progress: None,
            late: false,
            notice: None,
            toasts: &toasts,
            colours: &colours,
            now: instant(),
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
            store_notice: false,
            tint: None,
            editing: None,
        };
        let frame = screen.frame(&scene);
        (frame.keypad, frame.cursor)
    }

    /// When the frames below are drawn: no toast shows in them, so any
    /// instant does.
    pub(in crate::screen) fn instant() -> Instant {
        Instant::now()
    }

    /// A frame of a remote session `Paint` on `laptop` showing `model`,
    /// with a relay remembered, on a host 60 by `rows` with `chrome`.
    fn chromed(rows: u16, chrome: Chrome, model: &Model) -> (Screen, Frame) {
        let closed = crate::drawer::SessionsDrawer::new(false, Width::Percent(20));
        drawered(rows, chrome, model, &closed)
    }

    /// [`chromed`], with the small sessions `drawer`.
    fn drawered(
        rows: u16,
        chrome: Chrome,
        model: &Model,
        drawer: &crate::drawer::SessionsDrawer,
    ) -> (Screen, Frame) {
        let mut screen = Screen::new(TerminalSize { cols: 60, rows }, &keymap("t"), true);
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
        let prefix = ControlKey::from_byte(0x1d).unwrap();
        let home = tempfile::tempdir().unwrap();
        let layout = climon2_core::layout::HomeLayout::at(home.path()).unwrap();
        let id = status::links_slot::tests::on(1);
        let relays = [status::links_slot::tests::relay(1, "laptop", None)];
        let links = crate::links::LinksDialog::new(prefix, &keymap("t"), true);
        let bindings = crate::bindings::tests::closed(&layout);
        let palette = crate::command_palette::CommandPalette::new(Vec::new(), 64);
        let scene = Scene {
            palette: &palette,
            bindings: &bindings,
            palette_look: crate::command_palette::Look {
                theme: Theme::new(None),
                available: &|_, _| Ok(()),
                keys: &|_| Vec::new(),
                bell: true,
                border: None,
            },
            links: &links,
            relays: &relays,
            rows,
            drawer,
            selected: None,
            strip: None,
            asking: None,
            incomplete: None,
            progress: None,
            late: false,
            notice: None,
            toasts,
            colours,
            now,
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
            store_notice: false,
            tint: None,
            editing,
        };
        screen.frame(&scene)
    }

    /// TST-05 (pure supplement): a session's toast names its row's machine
    /// while that is remote, and no machine while it is this one.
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
        assert!(remote.contains("pi: web"), "{remote}");
        let local = toasted(climon2_monitor::LOCAL);
        assert!(local.contains("web"), "{local}");
        assert!(!local.contains(": web"), "{local}");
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

    /// CHR-01, CHR-03, CHR-06, LNK-09 and TRM-03 (pure supplement;
    /// chrome.md, "The band" and "The session frame"): with chrome on the
    /// band takes the top row, the remote session's label without its
    /// machine, and half blocks frame the session below it in bright black,
    /// as it has no colour, one cell of padding inside them, so the canvas
    /// and its cursor start two rows and two columns in; under 8 rows, or
    /// with chrome off, the status bar takes one row and there is no frame;
    /// hidden, the canvas starts at the top. A click finds the label where
    /// it was drawn, and any other cell of the band or the frame is
    /// chrome's.
    #[test]
    fn the_canvas_starts_inside_the_session_frame_below_the_band() {
        let on = Chrome {
            on: true,
            hidden: false,
        };
        let session = model(60, 7, b"top\r\nnext");
        let (screen, frame) = chromed(10, on, &session);
        let row = |y| text(&frame.buffer, y);
        assert_eq!(
            row(0).trim_end(),
            " Paint    Idle                Controlling       Direct"
        );
        assert_eq!(row(1), "▄".repeat(60));
        assert_eq!(row(2), format!("█{:58}█", ""));
        assert_eq!(row(3), format!("█ {:56} █", "top"));
        assert_eq!(row(8), format!("█{:58}█", ""), "the padding");
        assert_eq!(row(9), "▀".repeat(60));
        for (x, y) in [(0, 1), (0, 5), (59, 5), (30, 9)] {
            assert_eq!(frame.buffer[(x, y)].fg, Color::DarkGray, "{x}, {y}");
        }
        assert_eq!(frame.buffer[(2, 3)].fg, Color::Reset);
        let cursor = frame.cursor.map(|cursor| (cursor.column, cursor.row));
        assert_eq!(cursor, Some((6, 4)));
        assert_eq!(screen.on_status((3, 0)), Some(Some(Spot::Label)));
        assert_eq!(screen.on_status((50, 0)), Some(None));
        for chrome in [
            (20, 1),
            (20, 2),
            (0, 5),
            (1, 5),
            (58, 5),
            (59, 5),
            (30, 8),
            (30, 9),
        ] {
            assert_eq!(screen.on_status(chrome), Some(None), "{chrome:?}");
        }
        for session in [(2, 3), (57, 7)] {
            assert_eq!(screen.on_status(session), None, "{session:?}");
        }
        let short = model(60, 6, b"top");
        let (screen, frame) = chromed(7, on, &short);
        assert!(text(&frame.buffer, 0).starts_with("Paint"));
        assert_eq!(text(&frame.buffer, 1).trim_end(), "top");
        assert_eq!(screen.on_status((3, 1)), None);
        let off = Chrome { on: false, ..on };
        let (_, frame) = chromed(10, off, &session);
        assert_eq!(text(&frame.buffer, 1).trim_end(), "top");
        let hidden = Chrome { hidden: true, ..on };
        let (screen, frame) = chromed(10, hidden, &session);
        assert_eq!(text(&frame.buffer, 0).trim_end(), "top");
        assert_eq!(frame.cursor.map(|cursor| cursor.row), Some(1));
        assert_eq!(screen.on_status((3, 0)), None);
    }

    /// CHR-02 and CHR-10 (pure supplement; chrome.md, "Colour"): the
    /// session frame takes the session's colour, black too, and bright
    /// black without one; in monochrome it has no colour.
    #[test]
    fn chr_02_the_session_frame_takes_the_sessions_colour() {
        let line = |colour, theme| {
            let status = Status {
                colour,
                ..Status::default()
            };
            frame_line(&status, theme).fg
        };
        let plain = Theme::new(None);
        assert_eq!(line(Some(Color::Green), plain), Some(Color::Green));
        assert_eq!(line(Some(Color::Black), plain), Some(Color::Black));
        assert_eq!(line(None, plain), Some(Color::DarkGray));
        let mono = Theme::new(Some(std::ffi::OsStr::new("1")));
        assert_eq!(line(Some(Color::Green), mono), Some(Color::Reset));
    }

    /// TRM-01 (pure supplement): a canvas wider and taller than the
    /// session's area, as before a resize reaches it, is drawn inside the
    /// frame's padding, and a cursor outside the area is not shown.
    #[test]
    fn trm_01_the_canvas_and_its_cursor_stay_inside_the_frame() {
        let on = Chrome {
            on: true,
            hidden: false,
        };
        let wide = format!("{}\r\n{}", "x".repeat(60), "y".repeat(59));
        let session = model(60, 7, wide.as_bytes());
        let (_, frame) = chromed(10, on, &session);
        assert_eq!(text(&frame.buffer, 3), format!("█ {} █", "x".repeat(56)));
        assert_eq!(frame.cursor, None);
    }

    /// DRW-01, CHR-02 and TRM-03 (pure supplement, #857): the open small
    /// sessions drawer runs from below the band to the bottom, its heading
    /// on the band and its bright black rule under it, beside the session
    /// frame with chrome on and edged with it off, and the canvas and its
    /// cursor start inside the frame right of it. A click on `⌕` opens the
    /// sessions list.
    #[test]
    fn the_canvas_starts_right_of_the_small_sessions_drawer() {
        let on = Chrome {
            on: true,
            hidden: false,
        };
        let drawer = crate::drawer::SessionsDrawer::new(true, Width::Cells(12));
        let session = model(44, 7, b"top\r\nnext");
        let (screen, frame) = drawered(10, on, &session, &drawer);
        assert_eq!(screen.desire().map(|size| size.cols), Some(44));
        let row = |y| text(&frame.buffer, y);
        assert!(row(0).starts_with(" c2     ⌕ ≪  Paint"), "{}", row(0));
        assert_eq!(row(1), format!("{}{}", "─".repeat(12), "▄".repeat(48)));
        assert_eq!(frame.buffer[(5, 1)].fg, Color::DarkGray, "the rule");
        assert_eq!(row(3), format!("{:12}█ {:44} █", "", "top"));
        let cursor = frame.cursor.map(|cursor| (cursor.column, cursor.row));
        assert_eq!(cursor, Some((18, 4)));
        assert_eq!(screen.on_status((8, 0)), Some(Some(Spot::Search)));
        assert_eq!(screen.on_status((10, 0)), Some(None));
        let off = Chrome { on: false, ..on };
        let (_, frame) = drawered(10, off, &session, &drawer);
        assert_eq!(text(&frame.buffer, 1).trim_end(), "────────────top");
        assert_eq!(text(&frame.buffer, 2).trim_end(), "           │next");
        let hidden = Chrome { hidden: true, ..on };
        let (screen, frame) = drawered(10, hidden, &session, &drawer);
        assert_eq!(screen.desire().map(|size| size.cols), Some(60));
        assert_eq!(text(&frame.buffer, 0).trim_end(), "top");
        // DRW-04: the session's mouse tracking and cursor reach the host
        // only while the drawer does not have the focus.
        let clicks = model(48, 7, b"\x1b[?1000h");
        let (_, frame) = drawered(10, on, &clicks, &drawer);
        assert_eq!(frame.tracking, Some(1000));
        let mut focused = crate::drawer::SessionsDrawer::new(true, Width::Cells(12));
        focused.step(&[], None);
        let (_, frame) = drawered(10, on, &clicks, &focused);
        assert_eq!((frame.tracking, frame.cursor), (None, None));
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
        assert_eq!(received(10, &session, [true, false, false]), (false, None));
        assert_eq!(received(10, &session, [false, true, false]), (false, None));
        assert_eq!(received(4, &session, [false; 3]), (false, None));
        // The palette has a cursor of its own.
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
