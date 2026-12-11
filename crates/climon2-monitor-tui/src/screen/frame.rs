//! Each frame's composition: the top row, then the canvas or the body below it,
//! under any modal element.
use super::*;

impl Screen {
    /// The top row's key hint in `mode`, unless key hints are off.
    fn top_hint(&self, mode: KeyMode) -> Option<&str> {
        let hints = self.top_hint.as_ref()?;
        Some(hints[usize::from(mode == KeyMode::Prefixed)].as_str())
    }

    /// The permanent top row, and below it the selected session's canvas or
    /// the body, under the selector and then the key introduction while they
    /// are open, and any toast over them all. Too small a host shows only
    /// why, in the top row.
    pub(super) fn frame(&mut self, scene: &Scene<'_>) -> Frame {
        let area = Rect::new(0, 0, self.size.cols, self.size.rows);
        let mut buffer = Buffer::empty(area);
        let mut underlines = Underlines::new();
        let below = self.overlay();
        let top = Rect {
            height: below.y,
            ..area
        };
        let cursor = self.upper(scene, (&mut buffer, &mut underlines), (top, below));
        let strip = scene.strip.as_deref();
        let theme = scene.theme;
        let search = scene
            .selector
            .render((scene.rows, theme), strip, self.menu(), &mut buffer);
        if let Some(asking) = &scene.asking {
            asking.render(below, theme, &mut buffer);
        }
        scene
            .links
            .render((scene.relays, theme), below, &mut buffer);
        scene.bindings.render(below, &mut buffer);
        scene.introduction.render(below, &mut buffer, scene.mode);
        let query = scene
            .palette
            .render(&scene.palette_look, below, &mut buffer);
        toast::render((scene.toasts, theme), scene.now, below, &mut buffer);
        let modes = self.followed(scene);
        Frame {
            buffer,
            cursor: shown_cursor(
                scene,
                cursor.filter(|_| self.desire().is_some()),
                query.or(search),
            ),
            keypad: modes.is_some_and(|modes| modes.application_keypad),
            tracking: modes.and_then(|modes| tracking(modes.mouse_reporting)),
            underlines,
        }
    }

    /// The top row and what lies below it, before any modal element: why
    /// the host is too small, or the selected session's row and canvas, or
    /// the body with nothing selected. Returns the canvas's cursor, if any.
    fn upper(
        &mut self,
        scene: &Scene<'_>,
        (buffer, underlines): (&mut Buffer, &mut Underlines),
        (top, below): (Rect, Rect),
    ) -> Option<HostCursor> {
        match (self.desire(), &scene.session) {
            (None, _) => {
                top_row(buffer, top, TOO_SMALL);
                None
            }
            (Some(_), Some(session)) => {
                let slots = Slots {
                    error: error(scene.notice, session.error, scene.late),
                    mode: mode_name(scene.mode),
                    hint: self.top_hint(scene.mode),
                };
                session_row(buffer, top, (session, scene.theme), slots);
                self.canvas(session.id, &session.canvas, (buffer, underlines), below)
            }
            (Some(_), None) => {
                top_row(buffer, top, NO_SELECTION);
                self.body(scene, buffer, below);
                None
            }
        }
    }

    /// The modes of the application whose canvas is shown uncovered, which
    /// the host follows: its keypad mode, and its mouse tracking level
    /// (owner decision on #111). Modal UI and every other screen get the
    /// host's own numeric keypad and the monitor's own mouse tracking.
    fn followed(&self, scene: &Scene<'_>) -> Option<Modes> {
        let shown = self.shows_canvas(scene.covered());
        let view = scene
            .session
            .as_ref()
            .and_then(|session| session.canvas.view());
        view.filter(|_| shown).map(|view| view.modes())
    }

    /// The body with nothing selected, centred: its [`state`], then any
    /// [`incomplete`] discovery under it, so a list is never presented as
    /// complete. With key hints off, it names any problem with the saved
    /// choice where its hint would be: a diagnostic, not a hint.
    fn body(&self, scene: &Scene<'_>, buffer: &mut Buffer, below: Rect) {
        let note = self.hint.as_deref().or(scene.introduction.problem());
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
            Canvas::View(view) => return self.view(id, view, buffer, underlines),
            Canvas::Retained(view, recovery) => {
                painted(view, buffer, underlines);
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

    /// The lines a canvas with no view says, centred: the placeholder with
    /// any takeover hint, or no content, the condition and any overlay.
    fn text(&self, canvas: &Canvas<'_>) -> Vec<String> {
        match canvas {
            Canvas::Placeholder(placeholder) => std::iter::once(says(*placeholder))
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

/// The host cursor: the palette query's while it is open, the search's
/// while the selector is open, otherwise the selected session's while the
/// host has room for it; none while the key introduction or the Delete
/// confirmation covers them.
fn shown_cursor(
    scene: &Scene<'_>,
    session: Option<HostCursor>,
    search: Option<HostCursor>,
) -> Option<HostCursor> {
    let cursor = if scene.selector.is_open() || scene.palette.is_open() {
        search
    } else {
        session
    };
    let modal = scene.introduction.is_open() || scene.bindings.is_open();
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
    ) -> Option<HostCursor> {
        let held = self.coherent.as_ref().filter(|held| {
            view.synchronizing() && held.id == *id && held.buffer.area == buffer.area
        });
        if let Some(held) = held {
            let canvas = usize::from(TOP_ROW * buffer.area.width)..;
            buffer.content[canvas.clone()].clone_from_slice(&held.buffer.content[canvas]);
            underlines.clone_from(&held.underlines);
            return held.cursor;
        }
        let cursor = painted(view, buffer, underlines);
        self.coherent = Some(Coherent {
            id: id.clone(),
            buffer: buffer.clone(),
            underlines: underlines.clone(),
            cursor,
        });
        cursor
    }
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
mod tests {
    use super::super::tests::{below, id, keymap, model};
    use super::*;
    use climon2_core::keys::ControlKey;
    use climon2_monitor::{SessionState, diagnostic};
    use climon2_vt::{Model, Parser};

    /// KEY-06 (pure supplement, #851): the top row's hint names the
    /// session list's key for the mode, a plain key after the prefix in
    /// Prefixed mode; with key hints off there is none.
    #[test]
    fn the_top_rows_hint_follows_the_key_mode() {
        let size = TerminalSize { cols: 80, rows: 24 };
        let screen = Screen::new(size, &keymap("t"), true);
        assert_eq!(screen.top_hint(KeyMode::Direct), Some("Ctrl+G: sessions"));
        assert_eq!(
            screen.top_hint(KeyMode::Prefixed),
            Some("Ctrl+5 then G: sessions")
        );
        let quiet = Screen::new(size, &keymap("t"), false);
        assert_eq!(quiet.top_hint(KeyMode::Direct), None);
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

    /// CTL-02 and INP-01 (pure supplement, #110): the non-controller
    /// placeholder says the session is viewed elsewhere once another client
    /// took control, and otherwise only that it is not controlled here
    /// (#400), centred, with the take-control key's hint only while one is
    /// bound and key hints are on; a row selected without a connected
    /// client says it has no terminal content and its condition; a blank
    /// canvas shows nothing.
    #[test]
    fn the_placeholder_and_the_no_content_state_say_why_nothing_is_painted() {
        let says = [
            (
                Placeholder::TakenOver,
                "      This session is being viewed elsewhere.",
            ),
            (
                Placeholder::NotControlled,
                "       This session is not controlled here.",
            ),
        ];
        for (placeholder, line) in says {
            let canvas = Canvas::Placeholder(placeholder);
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
    /// overlay under its condition. The top row's error slot gets the
    /// diagnostic, and the control slot says `History` once scrolled back.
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
            status: "Disconnected",
            state: SessionState::Disconnected,
            control: "Not controlling",
            error: Some(diagnostic(&retrying)),
            canvas: Canvas::Retained(model.view(), Some(&retrying)),
        };
        let area = Rect::new(0, 0, 90, 1);
        let mut buffer = Buffer::empty(area);
        let slots = Slots {
            error: session.error,
            mode: "Direct",
            hint: None,
        };
        session_row(&mut buffer, area, (&session, Theme::new(None)), slots);
        let top: String = (0..90).map(|x| buffer[(x, 0)].symbol()).collect();
        let label = "Lost | transport io_error: reset";
        let slots = format!("{:<18} | {:<15} | Direct  ", "Disconnected", "History");
        let expected = format!("{label:<40} | {slots}");
        assert_eq!(top, expected);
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
    /// selector or the key introduction when they are open.
    fn received(
        cols: u16,
        model: &Model,
        selector: bool,
        introduction: bool,
    ) -> (bool, Option<HostCursor>) {
        let prefix = ControlKey::from_byte(0x1d).unwrap();
        let home = tempfile::tempdir().unwrap();
        let layout = climon2_core::layout::HomeLayout::at(home.path()).unwrap();
        let preference = crate::preferences::Preferences::read(&layout);
        let mut key_introduction = KeyIntroduction::new(prefix, keymap("t"), preference, false);
        if introduction {
            key_introduction.open();
        }
        let mut screen = Screen::new(TerminalSize { cols, rows: 4 }, &keymap("t"), false);
        let mut list = Selector::new(prefix, false, 4096);
        if selector {
            list.open(&[], None, screen.overlay());
        }
        let id = id();
        let toasts = Toasts::new();
        let links = crate::links::LinksDialog::new(prefix);
        let bindings = crate::bindings::tests::closed(&layout);
        let palette = crate::command_palette::CommandPalette::new(Vec::new(), 64);
        let scene = Scene {
            palette: &palette,
            palette_look: crate::command_palette::Look {
                theme: Theme::new(None),
                available: &|_, _| Ok(()),
                keys: &|_| Vec::new(),
            },
            introduction: &key_introduction,
            bindings: &bindings,
            links: &links,
            relays: &[],
            rows: &[],
            selector: &list,
            strip: None,
            asking: None,
            incomplete: None,
            progress: None,
            late: false,
            notice: None,
            toasts: &toasts,
            now: Instant::now(),
            session: Some(Session {
                id: &id,
                label: "Paint",
                status: "Idle",
                state: SessionState::Idle,
                control: "Controlling",
                error: None,
                canvas: Canvas::View(model.view()),
            }),
            theme: Theme::new(None),
            mode: KeyMode::Direct,
        };
        let frame = screen.frame(&scene);
        (frame.keypad, frame.cursor)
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
        assert_eq!(received(10, &session, false, false), (true, cursor));
        assert_eq!(received(10, &session, true, false), (false, None));
        assert_eq!(received(10, &session, false, true), (false, None));
        assert_eq!(received(4, &session, false, false), (false, None));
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
            let cursor = screen.view(id, &model.view(), &mut buffer, &mut underlines);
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
