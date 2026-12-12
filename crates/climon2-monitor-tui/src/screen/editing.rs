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
        let border = editor
            .border(editing.values)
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
    /// colour being chosen.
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
        let colour = editing.editor.border(editing.values);
        Status {
            label: format!("annotations: {}", editing.label),
            colour: colour.map(annotations::draw_colour),
            ..status
        }
    }
}

/// Bright black, palette index 8, for lines.
const BRIGHT_BLACK: Color = Color::DarkGray;
