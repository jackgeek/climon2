//! The annotations editor on the screen (#861): where it goes for the
//! host's size and chrome, what the status drawer or bar shows while it is
//! open, and where a click on it lands. Pure.
use super::*;
use crate::annotations::{self, Editor, Layout, Part};
use climon2_monitor::annotations::Annotations;

/// The open annotations editor, as one frame shows it.
pub(crate) struct Editing<'a> {
    pub(crate) editor: &'a Editor,
    /// The edited session's stored annotations.
    pub(crate) values: &'a Annotations,
    /// The message line's text, if any.
    pub(crate) message: Option<&'a str>,
    /// The edited session's label, with any machine.
    pub(crate) label: String,
}

impl Screen {
    /// Where the open editor's rows go now: nowhere while the host is too
    /// small to show anything.
    pub(super) fn editor_layout(&self, editing: &Editing<'_>, tint: bool) -> Option<Layout> {
        self.desire()?;
        let shown = (
            editing.message.is_some(),
            editing.editor.note_lines(editing.values),
            editing.editor.focus(),
        );
        let size = (self.size.cols, self.size.rows);
        Some(Layout::new(size, self.chrome.on, tint, shown))
    }

    /// The field, and for the picker the swatch, that the last frame drew
    /// at host cell `(column, row)`, if the editor was drawn there; none
    /// for a cell outside it.
    pub(crate) fn on_editor(&self, cell: (u16, u16)) -> Option<(Part, Option<usize>)> {
        self.edited.as_ref()?.at(cell)
    }

    /// The host's rows.
    pub(crate) fn rows(&self) -> u16 {
        self.size.rows
    }

    /// Draws the editor over what is drawn, open or sliding (#911), keeping
    /// toasts clear of its focused field; returns its cursor once it is at
    /// rest. The session's cells in `session` fade as it slides over them.
    pub(super) fn editor(
        &mut self,
        scene: &Scene<'_>,
        layout: Option<Layout>,
        (session, buffer): (Rect, &mut Buffer),
    ) -> Option<HostCursor> {
        self.edited = layout;
        let open = scene.editing.as_ref().zip(layout);
        let drawn = open.map(|(editing, layout)| self.drawn_editor(scene, editing, layout));
        let (drawn, cursor) = drawn.unzip();
        self.grown(scene, drawn, (session, buffer));
        cursor.flatten().filter(|_| !self.growing.changing())
    }

    /// The open editor drawn whole on its own rows, whether inside the
    /// status drawer's border, and its cursor.
    fn drawn_editor(
        &mut self,
        scene: &Scene<'_>,
        editing: &Editing<'_>,
        layout: Layout,
    ) -> ((Buffer, bool), Option<HostCursor>) {
        let editor = editing.editor;
        let border = editing
            .values
            .color
            .map_or(BRIGHT_BLACK, annotations::draw_colour);
        let look = annotations::Look {
            values: editing.values,
            message: editing.message,
            theme: scene.theme,
            tint: scene.tint,
            border,
        };
        self.clear.extend(layout.focused(editor.focus()));
        let mut drawn = Buffer::empty(Rect::new(0, 0, self.size.cols, layout.rows));
        let cursor = editor.render(&look, &layout, &mut drawn);
        ((drawn, layout.bordered), cursor)
    }

    /// What the status drawer shows while the editor is open: no palette
    /// hint, and with chrome on its title ` annotations: <label> ` in the
    /// edited session's colour.
    pub(super) fn edited_status<'a>(
        &self,
        editing: &Editing<'_>,
        status: Status<'a>,
    ) -> Status<'a> {
        let status = Status {
            hint: None,
            ..status
        };
        if self.form().0 != Top::Drawer {
            return status;
        }
        Status {
            label: format!("annotations: {}", editing.label),
            colour: editing.values.color.map(annotations::draw_colour),
            ..status
        }
    }
}

/// Bright black, palette index 8, for lines.
const BRIGHT_BLACK: Color = Color::DarkGray;

#[cfg(test)]
mod tests {
    use super::super::{
        frame::tests::{framed_in, instant},
        tests::{id, keymap, model},
    };
    use super::*;
    use crate::{annotations::Press, drawer::SessionsDrawer, theme::Colours};
    use climon2_core::{config::tui::Width, protocol::TerminalSize};
    use climon2_monitor::annotations::Color as Colour;

    /// `editor` at rest on a session with `values`, on an 80x12 host with
    /// chrome on.
    fn at_rest(editor: &Editor, values: &Annotations) -> Frame {
        let mut screen = Screen::new(TerminalSize { cols: 80, rows: 12 }, &keymap("t"), true);
        screen.chrome(Chrome {
            on: true,
            hidden: false,
        });
        let editing = Editing {
            editor,
            values,
            message: None,
            label: "Paint".to_owned(),
        };
        let session = model(80, 9, b"");
        let drawer = SessionsDrawer::new(false, Width::Cells(12));
        let parts = (&session, &drawer, &[][..]);
        let colours = Colours::new(None);
        framed_in(&mut screen, parts, instant(), (&colours, Some(editing)))
    }

    /// ANN-03 (pure supplement, #1203): the editor's border is in the
    /// colour stored, top and side, while the picker's mark is already on
    /// the colour just chosen.
    #[test]
    fn ann_03_the_border_shows_the_colour_stored_and_never_previews() {
        let values = Annotations {
            color: Some(Colour::Red),
            ..Annotations::default()
        };
        let mut editor = Editor::open(id(), Part::Colour, &values);
        editor.key(Press::Right, &values, true);
        let frame = at_rest(&editor, &values);
        let cell = |x, y| (frame.buffer[(x, y)].symbol(), frame.buffer[(x, y)].fg);
        assert_eq!(cell(0, 0), ("╭", Color::Red));
        assert_eq!(cell(0, 3), ("│", Color::Red));
        let picker: String = (0..80).map(|x| cell(x, 3).0).collect();
        assert!(picker.trim_end_matches(['│', ' ']).ends_with(" green"));
    }

    /// ANN-02 and CHR-10 (pure supplement, #1210): on a black session the
    /// editor's title, its label included, is bright black, to be read, in a
    /// black border all the way round.
    #[test]
    fn chr_10_a_black_sessions_editor_has_a_readable_title_in_a_black_border() {
        let values = Annotations {
            color: Some(Colour::Black),
            ..Annotations::default()
        };
        let editor = Editor::open(id(), Part::Name, &values);
        let frame = at_rest(&editor, &values);
        let cell = |x, y| (frame.buffer[(x, y)].symbol(), frame.buffer[(x, y)].fg);
        let top: String = (0..80).map(|x| cell(x, 0).0).collect();
        assert!(top.starts_with("╭─ annotations: Paint ─"), "{top}");
        for x in (3..14).chain(16..21) {
            assert_eq!(cell(x, 0).1, Color::DarkGray, "the title at {x}");
        }
        for (x, y, symbol) in [
            (0, 0, "╭"),
            (40, 0, "─"),
            (0, 3, "│"),
            (79, 3, "│"),
            (0, 7, "╰"),
        ] {
            assert_eq!(cell(x, y), (symbol, Color::Black), "{x}, {y}");
        }
    }

    /// ANN-04 (pure supplement): at rest the host's cursor is in the name
    /// being edited.
    #[test]
    fn ann_04_the_cursor_is_in_the_focused_name() {
        let values = Annotations::default();
        let editor = Editor::open(id(), Part::Name, &values);
        let cursor = at_rest(&editor, &values).cursor.unwrap();
        assert_eq!((cursor.column, cursor.row), (2 + 7, 2));
    }
}
