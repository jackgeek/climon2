//! The annotations editor's part of the interface (#861): the commands
//! that open it, the keys and clicks it takes, the saves it asks the
//! library for, what the library says of them, and a host that shrinks
//! under it.
use super::*;
use crate::annotations::{self, Editor, Leave, Part, Spot, Step};
use library::annotations::{Annotated, Annotations, ReadOnly};

/// The notice raised when a host too small closes the editor.
const HOST_TOO_SMALL: &str = "Host too small";
/// The least host the editor opens on (annotations.md, "Opening").
pub(crate) const EDITOR_HOST_ROWS: u16 = 5;

impl Interface {
    /// Edit annotations, Rename, Colour or Note: opens the editor on
    /// `part`, on the highlighted row while the sessions drawer has the
    /// focus, otherwise on the selected session (KEY-05), bringing back
    /// hidden drawers first. An editor open without the keys has them back.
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
    pub(super) fn editing(&self) -> Option<(Annotations, bool)> {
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
    /// a click may move the keys, the wheel may scroll the note, any other
    /// mouse report does nothing, and keys and pastes edit.
    fn editor_step(
        &mut self,
        input: &Routed,
        values: &Annotations,
        writable: bool,
    ) -> Option<Step> {
        if let Routed::Mouse(mouse) = input {
            self.editor_wheel(*mouse, values);
            let click = mouse.gesture() == mouse::Gesture::Click;
            return click.then(|| self.editor_click(*mouse, values, writable))?;
        }
        self.editor_key(annotations::press(input)?, values, writable)
    }

    /// A key or paste for the open editor: past its last or first field on
    /// to a drawer that shows, otherwise the editor's own.
    fn editor_key(
        &mut self,
        press: annotations::Press<'_>,
        values: &Annotations,
        writable: bool,
    ) -> Option<Step> {
        let shows = self.drawer_shows();
        let editor = self.device.editor.as_mut()?;
        if shows && editor.ends(press) {
            return Some(editor.moves_on(Leave::Drawer, values, writable));
        }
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

    /// A wheel notch over the note scrolls it a row, whether or not the
    /// editor holds the keys; elsewhere it does nothing.
    fn editor_wheel(&mut self, mouse: Mouse, values: &Annotations) {
        let at = self.device.screen.on_editor(mouse.host_cell());
        let over = at == Some(Spot::Field(Part::Note));
        let rows = mouse.notch().filter(|_| over);
        if let Some((editor, rows)) = self.device.editor.as_mut().zip(rows) {
            editor.wheel(rows, values);
        }
    }

    /// A click on the editor is its own ([`Editor::pressed`]); one in the
    /// session or on a row of the small sessions drawer gives the keys
    /// back; one anywhere else does nothing.
    fn editor_click(&mut self, mouse: Mouse, values: &Annotations, writable: bool) -> Option<Step> {
        let screen = &self.device.screen;
        let cell = mouse.host_cell();
        if screen.over_editor(cell) {
            let at = screen.on_editor(cell);
            let editor = self.device.editor.as_mut()?;
            return Some(editor.pressed(at, values, writable));
        }
        let leave = self.leaving_to(mouse)?;
        let editor = self.device.editor.as_mut()?;
        Some(editor.release(leave, values, writable))
    }

    /// Where a click outside the editor has the keys go: to the session it
    /// is in, or to the one whose row in the small sessions drawer it is on.
    fn leaving_to(&self, mouse: Mouse) -> Option<Leave> {
        if self.in_session(mouse) {
            return Some(Leave::Session);
        }
        let rows = self.monitor.rows();
        let place = self.drawer_place()?;
        let row = self.device.drawer.row_at(mouse, &rows, place);
        row.map(Leave::Row)
    }

    /// A mouse report on the editor while it is open without the keys, and
    /// nothing covers it: a click gives it the keys, and any other report
    /// goes no further. Says whether it took it.
    pub(super) fn editor_mouse(&mut self, mouse: Mouse) -> bool {
        let screen = &self.device.screen;
        let taken = !self.device.covered() && screen.over_editor(mouse.host_cell());
        if taken {
            self.editor_input(&Routed::Mouse(mouse));
        }
        taken
    }

    /// Revert field: the focused field's value from when it was focused. A
    /// failed save's draft it ends no longer keeps the editor open on a host
    /// too small.
    pub(super) fn revert_field(&mut self) {
        let step = self.editing().and_then(|(values, writable)| {
            let editor = self.device.editor.as_mut()?;
            Some(editor.revert(&values, writable))
        });
        self.stepped(step.unwrap_or_default());
        self.shrunk();
    }

    /// A focus command has the keys go from the editor to `leave`.
    pub(super) fn editor_left(&mut self, leave: Leave) {
        let step = self.editing().and_then(|(values, writable)| {
            let editor = self.device.editor.as_mut()?;
            Some(editor.moves_on(leave, &values, writable))
        });
        self.stepped(step.unwrap_or_default());
    }

    /// The keys have left the editor for `leave`.
    fn left_for(&mut self, leave: Leave) {
        match leave {
            Leave::Closed => self.close_editor(),
            Leave::Session => self.keys_to_session(),
            Leave::Row(id) => self.keys_to_row(id),
            Leave::Drawer => self.keys_to_drawer(),
        }
    }

    /// Does what the editor asked: saves its changes, and has the keys
    /// leave it.
    fn stepped(&mut self, step: Step) {
        for change in step.saves {
            self.save(change);
        }
        if let Some(leave) = step.leave {
            self.left_for(leave);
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
            leave: Some(Leave::Closed),
        });
    }

    /// The attention jump closes an editor that holds the keys, saving its
    /// field first; one without them stays, and follows the jump.
    pub(super) fn jumping(&mut self) {
        if self.device.editing() {
            self.finish_editor();
        }
    }

    /// An editor without the keys is on the session selected now, whatever
    /// selected it.
    pub(super) fn follow_selected(&mut self) {
        let selected = self.monitor.selected();
        if let Some((editor, id)) = self.device.editor.as_mut().zip(selected) {
            editor.follow(id);
        }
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
            }
            Annotated::Elsewhere(fields) => editor.elsewhere(fields, &values),
        }
        self.shrunk();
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

    /// The rows as a frame shows them: while the open editor's picker has
    /// the keys, its session in the colour being picked (annotations.md,
    /// "The colour picker").
    pub(super) fn previewed(&self) -> Vec<View> {
        let mut rows = self.monitor.rows();
        let editor = self.device.editor.as_ref();
        let edited = editor.and_then(|editor| {
            let row = rows.iter_mut().find(|row| row.id == *editor.id())?;
            Some((editor.preview(&row.annotations)?, row))
        });
        if let Some((colour, row)) = edited {
            row.annotations.color = colour;
        }
        rows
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
pub(super) mod tests {
    use super::super::tests::{Runtime, STILL, Stopping, started, started_on, started_with};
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

    /// An interface on a 100x30 host with the small drawer open and two
    /// sessions listed, whose daemons live but answer nothing: the ids of
    /// its rows, in order, the first selected.
    pub(in crate::interface) fn listing(
        home: &std::path::Path,
    ) -> (super::Interface, [SessionAt; 2]) {
        let sessions = home.join("sessions");
        std::fs::create_dir_all(&sessions).unwrap();
        // This process runs, and no daemon answers at the socket.
        let pid = std::process::id();
        let start = climon2_platform::process::start_time(pid).unwrap();
        let start = start.unwrap();
        let place = home.to_str().unwrap().replace('\\', "\\\\");
        for last in [1, 2] {
            let id = format!("00000000-0000-4000-8000-00000000000{last}");
            let metadata = format!(
                r#"{{"format_version":1,"session_id":"{id}","socket_path":"{place}",
                "daemon_pid":{pid},"daemon_start_time":{start},"command":"vim","args":[],
                "cwd":"{place}","depth":1,"created_at":"2026-11-28T10:00:00.000Z",
                "climon2_version":"0.1.0"}}"#
            );
            std::fs::write(sessions.join(format!("{id}.pty")), metadata).unwrap();
        }
        let size = TerminalSize {
            cols: 100,
            rows: 30,
        };
        let mut interface = started_on(home, STILL, size);
        crate::give_up::wait_for("both sessions listed", || {
            let events = interface.monitor.step(&super::System, &interface.device);
            interface.deliver(events);
            (interface.monitor.rows().len() == 2).then_some(())
        });
        interface.sessions_drawer();
        interface.device.drawer.unfocus();
        let rows = interface.monitor.rows();
        let ids = [0, 1].map(|row: usize| rows[row].id.clone());
        let first = super::Choice::Select(ids[0].clone());
        interface.ask(super::library::Action::Choose(first));
        painted(&mut interface);
        (interface, ids)
    }

    /// Places the editor and draws a frame, the host having taken all that
    /// came before.
    pub(in crate::interface) fn painted(interface: &mut super::Interface) {
        interface.placed();
        interface.output = crate::host::Output::default();
        interface.show().unwrap();
    }

    /// The field with the keys, and whether the session is covered.
    pub(in crate::interface) fn keys(interface: &super::Interface) -> (Option<Part>, bool) {
        let editor = interface.device.editor.as_ref().expect("open");
        let covered = super::Consumer::presence(&interface.device) == super::Presence::Covered;
        (editor.focused(), covered)
    }

    /// The mouse report `code` at host cell `(column, row)`, from 0.
    fn report(interface: &mut super::Interface, code: u8, (column, row): (u16, u16)) {
        let report = format!("\x1b[<{code};{};{}M", column + 1, row + 1);
        interface.input(report.as_bytes()).unwrap();
        painted(interface);
    }

    const NOTE: (u16, u16) = (70, 27);
    const HEADING: (u16, u16) = (35, 24);
    const SESSION: (u16, u16) = (60, 10);
    /// Between the session's area and the editor: the session frame.
    const FRAME: (u16, u16) = (60, 23);

    /// ANN-04 (Monitor supplement, #1495): a click in the session, not one
    /// on its frame nor the wheel, gives it the keys, from a drawer focused
    /// under the editor too; the editor stays, the session no longer
    /// covered. On the editor a click takes them, on the field clicked or
    /// the one that last had them, and the wheel does not; a click on a
    /// drawer row switches, the editor following; under a dialog the editor
    /// gets nothing.
    #[test]
    fn ann_04_clicks_move_the_keys_and_the_editor_follows_the_selection() {
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let (interface, [first, second]) = listing(&home);
        let mut stopping = Stopping(interface, runtime);
        let interface = &mut stopping.0;
        let on =
            |interface: &super::Interface| interface.device.editor.as_ref().unwrap().id().clone();
        // Opened from the drawer, on the row it highlights.
        interface.input(b"\x13\x1b[B\x12").unwrap();
        painted(interface);
        assert_eq!(
            (on(interface), keys(interface)),
            (second.clone(), (Some(Part::Name), true))
        );
        for (code, cell) in [(0, FRAME), (64, SESSION), (0, HEADING)] {
            report(interface, code, cell);
            assert_eq!(keys(interface), (Some(Part::Name), true), "{code} {cell:?}");
        }
        report(interface, 0, SESSION);
        assert_eq!(
            (on(interface), keys(interface)),
            (first.clone(), (None, false))
        );
        assert!(!interface.device.drawer.is_focused());

        let over = |code| super::Mouse {
            code,
            column: NOTE.0 + 1,
            row: NOTE.1 + 1,
            released: false,
        };
        assert!(
            interface.editor_mouse(over(65)),
            "the wheel goes no further"
        );
        assert_eq!(keys(interface), (None, false));
        interface.input(b"\x10").unwrap();
        assert!(!interface.editor_mouse(over(0)), "under the palette");
        interface.input(b"\x1b\x1b[I").unwrap();
        for (cell, part) in [(NOTE, Part::Note), (HEADING, Part::Note)] {
            report(interface, 0, cell);
            assert_eq!(keys(interface), (Some(part), true));
            report(interface, 0, SESSION);
            assert_eq!(keys(interface), (None, false));
        }

        report(interface, 0, NOTE);
        let rows = interface.monitor.rows();
        let place = interface.drawer_place().unwrap();
        let row = (0..30).find(|&row| {
            let mouse = super::Mouse {
                code: 0,
                column: 4,
                row: row + 1,
                released: false,
            };
            interface.device.drawer.row_at(mouse, &rows, place) == Some(second.clone())
        });
        report(interface, 0, (3, row.unwrap()));
        assert_eq!(interface.monitor.selected(), Some(&second));
        assert_eq!(interface.device.drawer.highlight(), Some(&second));
        assert_eq!((on(interface), keys(interface)), (second, (None, false)));
    }

    /// ANN-04 (Monitor supplement, #1496): a notch of the wheel over the
    /// note scrolls it a row and moves no keys; over the rest of the editor,
    /// its heading, its name and the note's scroll bar, over the session, or
    /// sideways, it does nothing.
    #[test]
    fn ann_04_the_wheel_scrolls_only_over_the_note() {
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let (interface, _) = listing(&home);
        let mut stopping = Stopping(interface, runtime);
        let interface = &mut stopping.0;
        interface.input(b"\x1dn").unwrap();
        painted(interface);
        // Its daemon answers nothing, so nothing can be typed: the lines go
        // in as they would with one that does.
        let editor = interface.device.editor.as_mut().unwrap();
        for _ in 0..5 {
            editor.key(Press::Enter, &Annotations::default(), true);
        }
        painted(interface);
        let (up, down, sideways) = (64, 65, 66);
        let top = |interface: &super::Interface| interface.device.editor.as_ref().unwrap().top();
        assert_eq!(top(interface), 2);
        // Nor can it be reverted: the heading, over the read-only reason's
        // row, has no cue.
        let spots = (0..100).map(|x| interface.device.screen.on_editor((x, 23)));
        assert_eq!(spots.flatten().next(), None);
        let (name, bar) = ((35, 25), (99, 27));
        for (code, cell, rows) in [
            (up, NOTE, 1),
            (up, NOTE, 0),
            (down, HEADING, 0),
            (down, name, 0),
            (down, bar, 0),
            (down, SESSION, 0),
            (sideways, NOTE, 0),
            (down, NOTE, 1),
        ] {
            report(interface, code, cell);
            assert_eq!(top(interface), rows, "{code} {cell:?}");
            assert_eq!(keys(interface), (Some(Part::Note), true));
        }
    }

    /// ANN-03 (Monitor supplement, #1496): while the picker has the keys the
    /// edited session's row, and no other, is in the colour it is on, and
    /// the frame shows it; with the note focused it is the stored one again.
    #[test]
    fn ann_03_the_colour_picked_previews_on_the_sessions_row() {
        use climon2_monitor::annotations::Color;
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let (interface, _) = listing(&home);
        let mut stopping = Stopping(interface, runtime);
        let interface = &mut stopping.0;
        // Whatever `NO_COLOR` the test's own runner has.
        interface.device.colours = crate::theme::Colours::new(None);
        let colours = |interface: &super::Interface| -> Vec<_> {
            let rows = interface.previewed().into_iter();
            rows.map(|row| row.annotations.color).collect()
        };
        // Whether the frame painted now has anything in yellow, which
        // nothing else on it is: a swatch is before and after.
        let yellow = |interface: &mut super::Interface| {
            interface.device.screen.resize(TerminalSize {
                cols: 100,
                rows: 30,
            });
            painted(interface);
            let drawn = interface.device.screen.commit().unwrap_or_default();
            String::from_utf8_lossy(&drawn).matches("33;").count()
        };
        assert_eq!(colours(interface), [None, None]);
        interface.input(b"\x15").unwrap();
        let before = yellow(interface);
        let editor = interface.device.editor.as_mut().unwrap();
        for _ in 0..4 {
            editor.key(Press::Right, &Annotations::default(), true);
        }
        assert_eq!(colours(interface), [Some(Color::Yellow), None]);
        assert!(yellow(interface) > before, "the frame shows it");
        let editor = interface.device.editor.as_mut().unwrap();
        editor.key(Press::Tab, &Annotations::default(), true);
        assert_eq!(colours(interface), [None, None]);
        assert_eq!(yellow(interface), before);
    }

    /// ANN-07, ANN-10 and ANN-04 (Monitor supplement, #1496): on a 4-row
    /// host another monitor's change to the name drops a failed save's
    /// draft, and Revert field one that is pending no longer: the editor
    /// then closes with its toast, as nothing keeps it open. Revert field
    /// clears the message.
    #[test]
    fn ann_10_a_draft_dropped_on_a_small_host_closes_the_editor() {
        use climon2_monitor::annotations::Fields;
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(started(&home), runtime);
        let interface = &mut stopping.0;
        let id = SessionAt::local("00000000-0000-4000-8000-000000000001".parse().unwrap());
        let values = Annotations::default();
        let failed = |interface: &mut super::Interface| {
            let mut editor = Editor::open(id.clone(), Part::Name, &values);
            editor.key(Press::Typed(b"api"), &values, true);
            let change = editor.key(Press::Tab, &values, true).saves.remove(0);
            editor.saved(&change, Err("lost".to_owned()), &values);
            interface.device.editor = Some(editor);
        };
        failed(interface);
        let small = TerminalSize { cols: 60, rows: 4 };
        interface.device.screen.resize(small);
        let changed = |name, note| {
            let color = false;
            Annotated::Elsewhere(Fields { name, color, note })
        };
        interface.annotated(&id, changed(false, true));
        let editor = interface.device.editor.as_ref().expect("still pending");
        assert_eq!(editor.message(), Some("Name not saved: lost"));
        interface.annotated(&id, changed(true, false));
        assert!(interface.device.editor.is_none());

        // Its session cannot be saved to, so Revert field restores nothing.
        failed(interface);
        interface.revert_field();
        let editor = interface.device.editor.as_ref().expect("still pending");
        assert_eq!(editor.message(), None);
        let unfailed = Editor::open(id.clone(), Part::Name, &values);
        interface.device.editor = Some(unfailed);
        interface.revert_field();
        assert!(interface.device.editor.is_none());
    }

    /// ANN-08, KEY-04 and KEY-14 (Monitor supplement, #1495): without the
    /// keys the editor stays through the attention jump and lets the focus
    /// commands act, and `Ctrl+R` is Rename, which gives it the keys; with
    /// them the jump closes it.
    #[test]
    fn ann_08_commands_act_past_an_editor_without_the_keys() {
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let (interface, _) = listing(&home);
        let mut stopping = Stopping(interface, runtime);
        let interface = &mut stopping.0;
        interface.input(b"\x1dn").unwrap();
        painted(interface);
        assert_eq!(keys(interface), (Some(Part::Note), true));
        report(interface, 0, SESSION);
        interface.input(b"\x06").unwrap();
        assert_eq!(keys(interface), (None, false), "the jump leaves it");
        interface.input(b"\x1d\t").unwrap();
        assert!(interface.device.drawer.is_focused());
        interface.input(b"\x1b\x1b[I").unwrap();
        assert!(!interface.device.drawer.is_focused());
        let key = Routed::Key(crate::router::Key::Bytes(b"\x12".to_vec()));
        assert_eq!(interface.local_command(&key), None);
        interface.input(b"\x12").unwrap();
        assert_eq!(keys(interface), (Some(Part::Name), true));
        assert!(interface.local_command(&key).is_some());

        // The links dialog opened over it takes its own keys.
        report(interface, 0, SESSION);
        interface.input(b"\x0c").unwrap();
        assert!(interface.device.links.is_open());
        interface.input(b"\x1b\x1b[I").unwrap();
        assert!(!interface.device.links.is_open());
        report(interface, 0, NOTE);
        assert_eq!(keys(interface), (Some(Part::Note), true));
        interface.input(b"\x06").unwrap();
        assert!(interface.device.editor.is_none(), "the jump closes it");
    }

    /// INP-02 and ANN-10 (Monitor supplement, #2385): a key cut after its
    /// Escape whose rest comes too late is an Escape to the editor, which
    /// drops no draft at the first: a name that cannot be saved is kept,
    /// with the warning. In time, the key moves within the field.
    #[test]
    fn inp_02_one_key_cut_too_long_drops_no_draft() {
        use crate::interface::tests::Still;
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let (interface, [id, _]) = listing(&home);
        let mut stopping = Stopping(interface, runtime);
        let interface = &mut stopping.0;
        let clock = std::sync::Arc::new(Still::at(climon2_platform::clock::epoch()));
        interface.clock = clock.clone();
        let values = Annotations::default();
        let mut editor = Editor::open(id, Part::Name, &values);
        editor.key(Press::Typed(b"api"), &values, true);
        let change = editor.key(Press::Tab, &values, true).saves.remove(0);
        editor.saved(&change, Err("lost".to_owned()), &values);
        interface.device.editor = Some(editor);
        painted(interface);
        let message = |interface: &super::Interface| {
            let editor = interface.device.editor.as_ref().expect("open");
            editor.message().map(str::to_owned)
        };
        let failed = "Name not saved: lost";
        let warned = "Not saved. Esc again discards it";
        for (ms, said) in [(19, failed), (20, warned)] {
            interface.input(b"\x1b").unwrap();
            clock.moved(std::time::Duration::from_millis(ms));
            interface.handle(Event::Idle).unwrap();
            assert_eq!(message(interface).as_deref(), Some(said), "{ms} ms");
            if ms < 20 {
                interface.input(b"[D").unwrap();
            }
        }
    }
}
