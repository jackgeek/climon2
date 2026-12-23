//! The annotations editor's part of the interface (#861): the commands
//! that open it, the keys and clicks it takes, the saves it asks the
//! library for, what the library says of them, and a host that shrinks
//! under it.
use super::*;
use crate::annotations::{self, Editor, Part, Step};
use library::annotations::{Annotated, Annotations, ReadOnly};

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
    pub(super) fn editor_command(&self, input: &Routed) -> Option<Command> {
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

    /// The editor closes: the session has its rows back ([`Interface::placed`]),
    /// and an acknowledgement the session waited for happens once it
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

    /// The screen makes room under the session for the open editor as it is
    /// now, or takes its rows back; says whether that changed the session's
    /// size. The caller resizes the session, once for all that changed.
    pub(super) fn placed(&mut self) -> bool {
        let rows = self.monitor.rows();
        self.placed_among(&rows)
    }

    /// [`Interface::placed`], the editor's session being among `rows`.
    fn placed_among(&mut self, rows: &[View]) -> bool {
        let focus = self.device.editor.as_ref().map(Editor::focus);
        let tint = self.device.colours.tint(self.device.background).is_some();
        let shown = focus
            .zip(self.edited(rows))
            .map(|(focus, (_, message, _))| annotations::Shown {
                message: message.is_some(),
                focus,
                tint,
            });
        self.device.screen.edits(shown, self.clock.now())
    }

    /// What a frame shows of the open editor's session among `rows`: its
    /// annotations, the message row and its label.
    pub(super) fn edited(&self, rows: &[View]) -> Option<(Annotations, Option<String>, String)> {
        let editor = self.device.editor.as_ref()?;
        let row = rows.iter().find(|row| row.id == *editor.id())?;
        let message = self.editor_message(&row.annotations);
        let label = screen::named(&row.annotations, &row.label);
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

/// Whether a session whose annotations are `annotatable` or not has a
/// daemon that cannot store them, rather than having ended or lost its
/// connection, when the last ones reported still show (#1491).
pub(super) fn unsupported(annotatable: Result<(), ReadOnly>) -> bool {
    annotatable == Err(ReadOnly::Unsupported)
}

/// Why the editor cannot save: the read-only reason, or, with an `edited`
/// draft when the connection is lost, that it will not be saved.
fn read_only(why: ReadOnly, edited: bool) -> String {
    let lost = why == ReadOnly::NotConnected && edited;
    if lost {
        annotations::UNSAVED.to_owned()
    } else {
        why.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{Runtime, Stopping, started, started_with};
    use super::{HOST_TOO_SMALL, read_only, unsupported};
    use crate::router::Routed;
    use crate::{
        annotations::{Editor, Part, Press},
        host::Event,
    };
    use climon2_core::protocol::TerminalSize;
    use climon2_monitor::command::{Command, ConsumerCommand};
    use climon2_monitor::{
        SessionAt, SessionState, View,
        annotations::{Annotated, Annotations, ReadOnly},
    };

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

    /// DRW-02 (pure supplement, the annotations pane, #1491): only a daemon
    /// without `annotations-v1` has the pane say so.
    #[test]
    fn drw_02_only_a_daemon_without_annotations_cannot_store_them() {
        assert!(unsupported(Err(ReadOnly::Unsupported)));
        let others = [Ok(()), Err(ReadOnly::Ended), Err(ReadOnly::NotConnected)];
        assert_eq!(others.map(unsupported), [false; 3]);
    }

    /// ANN-01, ANN-02 and ANN-09 (Monitor supplement, #1493) on a 60x12
    /// host: the open editor, with the message its session's lost
    /// connection brings, takes 5 rows from the session and gives them back
    /// when it closes, each once; a host that shrinks under 5 rows closes
    /// it, and the session has what is left at once.
    #[test]
    fn ann_01_the_open_editor_takes_its_rows_from_the_session() {
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(started(&home), runtime);
        let interface = &mut stopping.0;
        let row = View {
            id: SessionAt::local("00000000-0000-4000-8000-000000000001".parse().unwrap()),
            status: "Idle".to_owned(),
            state: SessionState::Idle,
            machine: None,
            label: "vim".to_owned(),
            since: std::time::SystemTime::UNIX_EPOCH,
            annotations: Default::default(),
        };
        let open = Editor::open(row.id.clone(), Part::Name, &row.annotations);
        interface.device.editor = Some(open);
        let rows = [row];
        let desired = |interface: &super::Interface| interface.device.screen.desire().unwrap().rows;
        assert!(interface.placed_among(&rows));
        assert_eq!(desired(interface), 12 - 5 - 5);
        assert!(!interface.placed_among(&rows), "once");
        let shrunk = Event::Resize(TerminalSize { cols: 60, rows: 4 });
        interface.handle(shrunk).unwrap();
        assert!(interface.device.editor.is_none());
        assert_eq!(desired(interface), 3);
        assert!(!interface.placed());
        for event in [Event::Idle, Event::Input(b"")] {
            assert!(interface.handle(event).unwrap().is_none());
        }
    }

    /// ANN-04 (Monitor supplement, #1498): Ctrl+R is Revert field while the
    /// open editor holds the keys, not under the palette or the key bindings
    /// screen, and is no element's own with the editor closed.
    #[test]
    fn ann_04_ctrl_r_is_revert_field_only_while_the_editor_holds_the_keys() {
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(started(&home), runtime);
        let interface = &mut stopping.0;
        let key = crate::router::Key::Bytes(b"\x12".to_vec());
        let runs = |interface: &super::Interface| {
            let shared = Routed::Shared(Command::Consumer(ConsumerCommand::Rename), key.clone());
            interface.claimed(shared)
        };
        let rename = Routed::Command(Command::Consumer(ConsumerCommand::Rename));
        assert_eq!(runs(interface), rename);
        let id = SessionAt::local("00000000-0000-4000-8000-000000000001".parse().unwrap());
        let open = Editor::open(id, Part::Name, &Default::default());
        interface.device.editor = Some(open);
        let revert = Routed::Command(Command::Consumer(ConsumerCommand::RevertField));
        assert_eq!(runs(interface), revert);
        let sent = interface.claimed(Routed::Sent(key.clone()));
        assert_eq!(sent, Routed::Key(key.clone()));
        interface.device.palette.open(Default::default());
        assert_eq!(runs(interface), rename);
    }

    /// KEY-04 (Monitor supplement, #1499): until #1500 moves the keys on
    /// from the open editor, the focus commands use up their key there: the
    /// editor keeps its focused field, and neither the drawer nor the
    /// session gets the keys.
    #[test]
    fn key_04_the_open_editor_keeps_the_keys_from_the_focus_commands() {
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(started(&home), runtime);
        let interface = &mut stopping.0;
        let id = SessionAt::local("00000000-0000-4000-8000-000000000001".parse().unwrap());
        let open = || Editor::open(id.clone(), Part::Colour, &Default::default());
        for drawer_first in [false, true] {
            if drawer_first {
                interface.focus_area();
            }
            interface.device.editor = Some(open());
            for command in [ConsumerCommand::FocusNext, ConsumerCommand::FocusPrevious] {
                assert_eq!(interface.command(Command::Consumer(command)), None);
                let focus = interface.device.editor.as_ref().map(Editor::focus);
                assert_eq!(focus, Some(open().focus()));
                assert_eq!(interface.device.drawer.is_focused(), drawer_first);
            }
            interface.device.editor = None;
        }
    }

    /// INP-01 (Monitor supplement, #1498): a key the links dialog shares is
    /// its own only while its table shows and the palette is not over it.
    #[test]
    fn inp_01_a_shared_key_is_the_links_dialogs_only_on_its_table() {
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(started(&home), runtime);
        let interface = &mut stopping.0;
        let key = Routed::Key(crate::router::Key::Bytes(b"p".to_vec()));
        assert_eq!(interface.local_command(&key), None);
        interface.input(b"\x0c").unwrap();
        let pair = Some(Command::Consumer(ConsumerCommand::Pair));
        assert_eq!(interface.local_command(&key), pair);
        interface.input(b"\x10").unwrap();
        assert_eq!(interface.local_command(&key), None);
        interface.collected();
    }

    /// ANN-10 (Monitor supplement, #1494): a host that shrinks under 5 rows
    /// neither closes the editor nor raises a toast while a failed save's
    /// draft is pending; once it is saved the editor closes with the toast.
    #[test]
    fn ann_10_a_failed_draft_holds_the_toast_back() {
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(started(&home), runtime);
        let interface = &mut stopping.0;
        let id = SessionAt::local("00000000-0000-4000-8000-000000000001".parse().unwrap());
        let values = Annotations::default();
        interface.device.editor = Some(Editor::open(id.clone(), Part::Name, &values));
        let toasts = |interface: &super::Interface| {
            let toasts = interface.monitor.toasts();
            let all = toasts.shown().into_iter().chain(toasts.waiting());
            // The first-run hint's toast may be there too.
            all.filter(|toast| toast.label == HOST_TOO_SMALL).count()
        };
        // The name typed, then left for the picker: the change it saves.
        let left = |interface: &mut super::Interface, press| {
            let editor = interface.device.editor.as_mut().unwrap();
            editor.key(press, &values, true);
            editor.key(Press::Tab, &values, true).saves.remove(0)
        };
        let change = left(interface, Press::Typed(b"api"));
        let result = Err("lost".to_owned());
        interface.annotated(&id, Annotated::Saved { change, result });
        for rows in [4, 3, 4] {
            interface
                .device
                .screen
                .resize(TerminalSize { cols: 60, rows });
            interface.shrunk();
            assert!(interface.device.editor.is_some());
            assert_eq!(toasts(interface), 0, "{rows} rows");
        }
        let change = left(interface, Press::Typed(b"2"));
        interface.annotated(
            &id,
            Annotated::Saved {
                change,
                result: Ok(()),
            },
        );
        assert!(interface.device.editor.is_none());
        assert_eq!(toasts(interface), 1);
    }

    /// ANN-01 and DRW-11 (Monitor supplement, #1493): a small drawer that
    /// stops sliding still has the session resized, once, with no editor
    /// open.
    #[test]
    fn ann_01_a_drawer_that_stops_resizes_the_session_with_no_editor() {
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(started_with(&home, b""), runtime);
        let interface = &mut stopping.0;
        let now = interface.clock.now();
        interface.device.screen.arrive(now);
        interface.input(b"\x13").unwrap();
        let later = now + std::time::Duration::from_secs(3600);
        assert!(interface.settled(later));
        assert!(!interface.settled(later), "once");
    }
}
