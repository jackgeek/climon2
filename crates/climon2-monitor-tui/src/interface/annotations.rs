//! The annotations editor's part of the interface (#861): the commands
//! that open it, the keys and clicks it takes, the saves it asks the
//! library for, what the library says of them, and a host that shrinks
//! under it.
use super::*;
use crate::annotations::{self, Editor, Part, Step};
use library::annotations::{Annotated, Annotations};

/// The notice raised when a host too small closes the editor.
const HOST_TOO_SMALL: &str = "Host too small";
/// The least host the editor opens on (annotations.md, "Opening").
pub(crate) const EDITOR_HOST_ROWS: u16 = 5;

impl Interface {
    /// Edit annotations, Rename, Colour or Note: opens the editor on
    /// `part`, on the highlighted row while the sessions drawer has the
    /// focus, otherwise on the selected session (KEY-05), bringing back
    /// hidden drawers first.
    pub(super) fn annotate(&mut self, part: Part, context: &Context) {
        let target = if context.drawer_focused {
            context.highlighted.clone()
        } else {
            self.monitor.selected().cloned()
        };
        let Some(id) = target else { return };
        self.unhide();
        let values = self.values(&id);
        self.device.editor = Some(Editor::open(id, part, &values));
    }

    /// `id`'s annotations as its row has them now.
    pub(super) fn values(&self, id: &library::SessionAt) -> Annotations {
        let rows = self.monitor.rows();
        let row = rows.into_iter().find(|row| row.id == *id);
        row.map(|row| row.annotations).unwrap_or_default()
    }

    /// The open editor's session's annotations, and whether they can be
    /// saved now.
    fn editing(&self) -> Option<(Annotations, bool)> {
        let id = self.device.editor.as_ref()?.id();
        Some((self.values(id), self.monitor.annotatable(id).is_ok()))
    }

    /// Input for the open editor: Revert field's key reverts, a click
    /// focuses a field or chooses a swatch, and keys and pastes edit.
    pub(super) fn editor_input(&mut self, input: &Routed) {
        if let Some(command) = self.editor_command(input) {
            self.command(command);
            return;
        }
        let step = (self.editing())
            .and_then(|(values, writable)| self.editor_step(input, &values, writable));
        self.stepped(step.unwrap_or_default());
    }

    /// What the open editor makes of `input`, with its session's `values`:
    /// a click focuses a field or chooses a swatch, and keys and pastes
    /// edit.
    fn editor_step(
        &mut self,
        input: &Routed,
        values: &Annotations,
        writable: bool,
    ) -> Option<Step> {
        if let Routed::Mouse(mouse) = input {
            return self.editor_click(*mouse, values, writable);
        }
        let press = annotations::press(input)?;
        let editor = self.device.editor.as_mut()?;
        Some(editor.key(press, values, writable))
    }

    /// The editor's own command whose key `input` is: Revert field.
    fn editor_command(&self, input: &Routed) -> Option<Command> {
        let Routed::Key(key) = input else {
            return None;
        };
        let key = keys::decode(key)?;
        self.keymap.local(Scope::AnnotationsEditor, key)
    }

    /// A click on a field focuses it, and on a swatch chooses it; a click
    /// anywhere else does nothing.
    fn editor_click(&mut self, mouse: Mouse, values: &Annotations, writable: bool) -> Option<Step> {
        let click = mouse.gesture() == mouse::Gesture::Click;
        let (part, swatch) = self
            .device
            .screen
            .on_editor(mouse.host_cell())
            .filter(|_| click)?;
        let editor = self.device.editor.as_mut()?;
        Some(match swatch {
            Some(swatch) => editor.swatch(swatch, values, writable),
            None => editor.clicked(part, values, writable),
        })
    }

    /// Revert field: the focused field's value from when it was focused.
    pub(super) fn revert_field(&mut self) {
        let step = self.editing().and_then(|(values, writable)| {
            let editor = self.device.editor.as_mut()?;
            Some(editor.revert(&values, writable))
        });
        self.stepped(step.unwrap_or_default());
    }

    /// Does what the editor asked: saves its changes, and closes.
    fn stepped(&mut self, step: Step) {
        for change in step.saves {
            self.save(change);
        }
        if step.close {
            self.close_editor();
        }
    }

    /// Asks the library to save `change` of the open editor's session.
    fn save(&mut self, change: library::annotations::Change) {
        if let Some(editor) = &self.device.editor {
            let id = editor.id().clone();
            self.ask(library::Action::Annotate(id, change));
        }
    }

    /// The editor closes: the status drawer or bar is back to its usual
    /// size, and an acknowledgement the session waited for happens once it
    /// is viewed, as when the large sessions drawer closes.
    fn close_editor(&mut self) {
        if self.device.editor.take().is_some() {
            self.ask(library::Action::Look(Look::Acknowledge));
        }
    }

    /// Exit, the attention jump and a host too small close the open editor,
    /// saving what it has left first.
    pub(super) fn finish_editor(&mut self) {
        let saves = self.editing().and_then(|(values, writable)| {
            let editor = self.device.editor.as_mut()?;
            Some(editor.finish(&values, writable))
        });
        self.stepped(Step {
            saves: saves.unwrap_or_default(),
            close: true,
        });
    }

    /// What the library said of `id`'s annotations, while the editor is
    /// open on it: a save's answer, which may bring the next save or close
    /// it, or another monitor's change.
    pub(super) fn annotated(&mut self, id: &library::SessionAt, annotated: Annotated) {
        let values = self.values(id);
        let Some(editor) = self
            .device
            .editor
            .as_mut()
            .filter(|editor| editor.id() == id)
        else {
            return;
        };
        match annotated {
            Annotated::Saved { change, result } => {
                let step = editor.saved(&change, result, &values);
                self.stepped(step);
                self.shrunk();
            }
            Annotated::Elsewhere(fields) => editor.elsewhere(fields, &values),
        }
    }

    /// The host under 5 rows closes the open editor as Escape does, saving
    /// its focused field, with a `Host too small` notice toast; not while
    /// a failed save's draft is pending, which only the user discards.
    pub(super) fn shrunk(&mut self) {
        let small = self.device.screen.rows() < EDITOR_HOST_ROWS;
        let pending = self.device.editor.as_ref().map(Editor::failed);
        if small && pending == Some(false) {
            self.finish_editor();
            let notice =
                library::Toasting::Notice(library::toast::Kind::Notice, HOST_TOO_SMALL.to_owned());
            self.ask(library::Action::Look(Look::Toast(notice)));
        }
    }

    /// The editor's session's row went: the editor closes, its draft
    /// discarded.
    pub(super) fn unlisted(&mut self) {
        let Some(editor) = &self.device.editor else {
            return;
        };
        if !self.monitor.rows().iter().any(|row| row.id == *editor.id()) {
            self.device.editor = None;
        }
    }

    /// What a frame shows of the open editor's session among `rows`: its
    /// annotations, the message line and its label.
    pub(super) fn edited(&self, rows: &[View]) -> Option<(Annotations, Option<String>, String)> {
        let editor = self.device.editor.as_ref()?;
        let row = rows.iter().find(|row| row.id == *editor.id())?;
        let message = self.editor_message(&row.annotations);
        let machine = row
            .machine
            .as_deref()
            .filter(|machine| *machine != library::LOCAL);
        let label = screen::labelled(machine, &screen::named(&row.annotations, &row.label));
        Some((row.annotations.clone(), message, label))
    }

    /// The message line's text for the open editor: its own message, else
    /// why its session's annotations cannot be set, a draft that the lost
    /// connection keeps from being saved saying so.
    pub(super) fn editor_message(&self, values: &Annotations) -> Option<String> {
        let editor = self.device.editor.as_ref()?;
        if let Some(message) = editor.message() {
            return Some(message.to_owned());
        }
        let why = self.monitor.annotatable(editor.id()).err()?;
        Some(read_only(why, editor.edited(values)))
    }
}

/// Why the editor cannot save: the read-only reason, or, with an `edited`
/// draft when the connection is lost, that it will not be saved.
fn read_only(why: library::annotations::ReadOnly, edited: bool) -> String {
    let lost = why == library::annotations::ReadOnly::NotConnected && edited;
    if lost {
        annotations::UNSAVED.to_owned()
    } else {
        why.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::read_only;
    use climon2_monitor::annotations::ReadOnly;

    /// ANN-08 (pure supplement): a lost connection with a draft says it
    /// will not be saved; otherwise the reason says why.
    #[test]
    fn ann_08_a_draft_lost_with_the_connection_says_so() {
        assert_eq!(
            read_only(ReadOnly::NotConnected, true),
            "Not connected: changes not saved"
        );
        assert_eq!(read_only(ReadOnly::NotConnected, false), "Not connected");
        assert_eq!(read_only(ReadOnly::Ended, true), "The session has ended");
    }
}
