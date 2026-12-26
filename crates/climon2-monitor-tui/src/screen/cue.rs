//! The drawer focus cue (#1477; chrome.md, "The session frame"): while the
//! small sessions drawer has the keys, where they go and the way back, in
//! the session frame's bottom edge, or on the session's last line without
//! one. Pure.
use super::*;
use ratatui::widgets::Clear;

/// What it says.
const CUE: &str = "Keys go to the sessions drawer · Esc returns to the session";

impl Scene<'_> {
    /// Whether the keys go to the small sessions drawer: it has the focus,
    /// and no dialog, confirmation or annotations editor has them.
    pub(super) fn drawer_has_keys(&self) -> bool {
        self.drawer.is_focused() && !self.covered() && self.asking.is_none()
    }
}

impl Screen {
    /// Draws the cue while the small drawer, `left` columns of it showing,
    /// has the keys: in the session frame's bottom edge, in the session's
    /// `colour`, or on the last line of its area, `below`; reversed on both.
    pub(super) fn cue(
        &self,
        scene: &Scene<'_>,
        (left, below): (u16, Rect),
        colour: Option<Color>,
        buffer: &mut Buffer,
    ) {
        if self.left() == 0 || !scene.drawer_has_keys() {
            return;
        }
        let style = colour.filter(|_| self.framed());
        let style = style.map_or(Style::new(), |colour| scene.theme.text(colour));
        said(buffer, self.cue_area(left, below), style.reversed());
    }

    /// The row the cue is centred on: the session frame's bottom edge,
    /// clear of two cells at each end, or the last line of `below`.
    fn cue_area(&self, left: u16, below: Rect) -> Rect {
        if !self.framed() {
            let last = below.rows().next_back();
            return last.unwrap_or_default();
        }
        Rect {
            x: left + FRAME,
            y: self.size.rows.saturating_sub(self.editor_rows() + 1),
            width: self.size.cols.saturating_sub(left + 2 * FRAME),
            height: 1,
        }
    }
}

/// The cue alone in `style`, over whatever the row `area` holds, centred on
/// it, a space either side and cut with `…` where it does not fit.
fn said(buffer: &mut Buffer, area: Rect, style: Style) {
    let cells = usize::from(area.width);
    let text = format!(" {CUE} ");
    let text = truncate(&text, cells);
    let width = crate::dialog::cells(text.width());
    let over = Rect {
        x: area.x + (area.width - width) / 2,
        width,
        ..area
    };
    toast::unwiden(over, buffer);
    Clear.render(over, buffer);
    buffer.set_stringn(over.x, over.y, text, cells, style);
}

#[cfg(test)]
mod tests {
    use super::super::{
        frame::tests::{instant, text},
        tests::{id, keymap, model},
    };
    use super::*;
    use crate::{
        command_palette::{CommandPalette, Look},
        delete::{Asking, Confirmation},
        drawer::{SessionsDrawer, tests::letters},
    };
    use climon2_core::config::tui::Width;
    use climon2_monitor::annotations::{Annotations, Color as Colour};

    /// What has the keys, besides the drawer or the session.
    #[derive(Clone, Copy, PartialEq)]
    enum Over {
        Nothing,
        Palette,
        Confirmation,
    }

    /// The frame of a session in `colour` beside `drawer`, on a host
    /// `cols` by 10, with `chrome`, and with `over` open.
    fn drawn(
        (cols, chrome): (u16, Chrome),
        drawer: &SessionsDrawer,
        colour: Option<Colour>,
        over: Over,
    ) -> Buffer {
        let size = TerminalSize { cols, rows: 10 };
        let mut screen = Screen::new(size, &keymap("t"), false);
        screen.chrome(chrome);
        screen.sessions(drawer.committed());
        let home = tempfile::tempdir().unwrap();
        let layout = climon2_core::layout::HomeLayout::at(home.path()).unwrap();
        let prefix = climon2_core::keys::ControlKey::from_byte(0x1d).unwrap();
        let mut palette = CommandPalette::new(Vec::new(), 64);
        if over == Over::Palette {
            palette.open(climon2_monitor::command::Context::default());
        }
        // Every line of wide characters, underlined, red and bold, on the
        // rows the band, and any session frame, leave.
        let lines = [9, 5][usize::from(chrome.on)];
        let line = "界".repeat(40);
        let shown = format!("\x1b[1;4;31m{}", vec![line.as_str(); lines].join("\r\n"));
        let model = model(80, lines as u16, shown.as_bytes());
        let (id, rows) = (id(), letters(1));
        let confirmation = Confirmation::new(rows[0].id.clone());
        let asking = Asking {
            confirmation: &confirmation,
            row: &rows[0],
            offer: climon2_monitor::Offer::Remove,
        };
        let annotations = Annotations {
            color: colour,
            ..Annotations::default()
        };
        let theme = Theme::new(None);
        let scene = Scene {
            palette: &palette,
            palette_look: Look {
                theme,
                available: &|_, _| Ok(()),
                keys: &|_, _| Vec::new(),
                bell: true,
            },
            bindings: &crate::bindings::tests::closed(&layout),
            links: &crate::links::LinksDialog::new(prefix, &keymap("t"), true),
            relays: &[],
            rows: &rows,
            drawer,
            selected: None,
            strip: None,
            unsupported: false,
            asking: Some(asking).filter(|_| over == Over::Confirmation),
            incomplete: None,
            progress: None,
            late: false,
            notice: None,
            toasts: &Toasts::default(),
            colours: &Colours::new(None),
            now: instant(),
            flash: false,
            selection: None,
            session: Some(Session {
                id: &id,
                label: "vim",
                annotations: &annotations,
                status: "Idle",
                state: climon2_monitor::SessionState::Idle,
                control: "Controlling",
                error: None,
                canvas: Canvas::View(model.view()),
            }),
            theme,
            mode: KeyMode::Direct,
            waiting: false,
            store_notice: false,
            tint: None,
            editing: None,
            freeze: None,
        };
        screen.frame(&scene).buffer
    }

    const ON: Chrome = Chrome {
        on: true,
        hidden: false,
    };
    const OFF: Chrome = Chrome {
        on: false,
        hidden: false,
    };

    /// A drawer 12 cells wide, open, with the focus or without it.
    fn drawer(focused: bool) -> SessionsDrawer {
        let mut drawer = SessionsDrawer::new(!focused, Width::Cells(12));
        if focused {
            drawer.arrive(&letters(1), None);
        }
        drawer
    }

    /// CHR-08 and DRW-02 (pure supplement, #1477; chrome.md, "The session
    /// frame"): while the small drawer has the keys the cue is centred in
    /// the session frame's bottom edge, reversed in the session's colour,
    /// a black one's in bright black, and in the default without one; with
    /// chrome off it is reversed on the session's last line, over its text,
    /// a wide character cut at its left blanked. It is cut with
    /// `…` where it does not fit.
    #[test]
    fn chr_08_the_cue_says_where_the_keys_go() {
        let said = format!(" {CUE} ");
        let edge = |cells: usize| "▀".repeat(cells);
        let cyan = Some(Colour::Cyan);
        let framed = drawn((90, ON), &drawer(true), cyan, Over::Nothing);
        // 78 columns beside the drawer: the cue's 61 leave 8 and 9.
        let line = format!("{:12}{}{said}{}", "", edge(8), edge(9));
        assert_eq!(text(&framed, 9), line);
        let look = |buffer: &Buffer, x: u16| (buffer[(x, 9)].fg, buffer[(x, 9)].modifier);
        let (plain, reversed) = (Modifier::empty(), Modifier::REVERSED);
        assert_eq!(look(&framed, 19), (Color::Cyan, plain));
        assert_eq!(look(&framed, 20), (Color::Cyan, reversed));
        assert_eq!(look(&framed, 80), (Color::Cyan, reversed));
        assert_eq!(look(&framed, 81), (Color::Cyan, plain));
        for (colour, wanted) in [(None, Color::Reset), (Some(Colour::Black), Color::DarkGray)] {
            let framed = drawn((90, ON), &drawer(true), colour, Over::Nothing);
            assert_eq!(look(&framed, 20), (wanted, reversed));
        }
        let bare = drawn((90, OFF), &drawer(true), cyan, Over::Nothing);
        // Over the session's text, whose style it does not take.
        let row: String = (12..90).map(|x| bare[(x, 9)].symbol()).collect();
        let wide = |cells: usize| "界 ".repeat(cells / 2);
        assert_eq!(row, format!("{}{said} {}", wide(8), wide(8)));
        for x in [20, 80] {
            assert_eq!(look(&bare, x), (Color::Reset, reversed), "{x}");
        }
        assert_eq!(bare[(82, 9)].fg, Color::Red);
        let cut = drawn((92, OFF), &drawer(true), cyan, Over::Nothing);
        let row: String = (12..92).map(|x| cut[(x, 9)].symbol()).collect();
        assert_eq!(row, format!("{} {said}{}", wide(8), wide(10)));
        let narrow = drawn((33, ON), &drawer(true), None, Over::Nothing);
        let line = format!("{:5}▀▀ Keys go to the session…▀▀", "");
        assert_eq!(text(&narrow, 9), line);
        // No room at all for it, nor for the frame's edge.
        let least = drawn((14, ON), &drawer(true), None, Over::Nothing);
        assert!(!text(&least, 9).contains('K'), "{}", text(&least, 9));
    }

    /// DRW-02 and DRW-05 (pure supplement, #1477): the cue and the small
    /// drawer's highlight show only while the drawer has the keys: not with
    /// the focus in the session, nor under a dialog or a confirmation, which
    /// take them; and no cue shows for a drawer every drawer's hiding hides.
    #[test]
    fn drw_05_the_cue_and_the_highlight_show_only_while_the_drawer_has_the_keys() {
        let shows = |chrome, focused, over| {
            let buffer = drawn((90, chrome), &drawer(focused), None, over);
            let cue = text(&buffer, 9).contains("Keys go");
            let lit = buffer[(1, 2)].modifier.contains(Modifier::REVERSED);
            (cue, lit)
        };
        assert_eq!(shows(ON, true, Over::Nothing), (true, true));
        assert_eq!(shows(ON, false, Over::Nothing), (false, false));
        assert_eq!(shows(ON, true, Over::Palette), (false, false));
        assert_eq!(shows(ON, true, Over::Confirmation), (false, false));
        let hidden = Chrome { hidden: true, ..ON };
        assert_eq!(shows(hidden, true, Over::Nothing), (false, false));
    }
}
