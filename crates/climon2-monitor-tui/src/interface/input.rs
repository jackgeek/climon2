//! Host input for the terminal interface: keys, pastes and mouse reports,
//! the commands they run and the modal elements they reach.
use super::*;
use crate::annotations::Part;
use screen::Spot;

/// What gathered application bytes are: keys, which are kept while a resize
/// restores the session again, or mouse reports, which are not (#1919).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Kind {
    #[default]
    Keys,
    Reports,
}

/// The application bytes of one host read not yet submitted, all of one
/// kind: a click's press and release read together go as one request.
#[derive(Default)]
struct Gathered {
    kind: Kind,
    bytes: Vec<u8>,
}

impl Gathered {
    /// Gathers `kind` from here on; gives what was gathered of another.
    fn turn(&mut self, kind: Kind) -> Option<Drive> {
        let before = (self.kind != kind).then(|| self.take()).flatten();
        self.kind = kind;
        before
    }

    /// Everything gathered, as the request that submits it.
    fn take(&mut self) -> Option<Drive> {
        if self.bytes.is_empty() {
            return None;
        }
        let bytes = mem::take(&mut self.bytes);
        Some(match self.kind {
            Kind::Keys => Drive::Input(bytes),
            Kind::Reports => Drive::Pointer(bytes),
        })
    }
}

impl Interface {
    /// Routes one host read; a lone Escape that ends it then goes at once
    /// to a session taking input, while a modal waits for the next byte.
    /// A resize the read caused goes after everything typed (#929).
    pub(super) fn input(&mut self, bytes: &[u8]) -> io::Result<Option<Ending>> {
        let routed = self.router.read(bytes);
        let ending = self.route(routed)?;
        if ending.is_none() && self.accepting().is_some() {
            let released = self.router.release();
            self.route(released.into_iter().collect())?;
        }
        self.read_resized();
        self.context = self.context();
        Ok(ending)
    }

    /// Acts on each routed input in turn until one ends the monitor, each
    /// against the state the ones before it left. Application bytes are
    /// gathered and submitted together, before anything else acts, so
    /// nothing typed after an action can reach the target before it, and
    /// nothing after prefix+x reaches any.
    fn route(&mut self, routed: Vec<Routed>) -> io::Result<Option<Ending>> {
        let mut typed = Gathered::default();
        let mut ending = None;
        for routed in routed {
            ending = self.routed(routed, &mut typed)?;
            if ending.is_some() {
                break;
            }
        }
        self.submit(&mut typed);
        Ok(ending)
    }

    /// Pastes, mouse reports, host focus reports and the answers to the
    /// monitor's own queries bypass keys. A colour answer after the wait
    /// for them is dropped, as any late answer is (#854).
    fn routed(&mut self, routed: Routed, typed: &mut Gathered) -> io::Result<Option<Ending>> {
        let routed = self.unanswered(routed);
        let Some(routed) = routed.and_then(|routed| self.device.reported(routed)) else {
            return Ok(None);
        };
        match routed {
            Routed::Paste(pasted) => self.paste(pasted, typed),
            Routed::Mouse(mouse) => self.mouse(mouse, typed),
            keyed => self.keyed(keyed, typed),
        }
    }

    /// Takes an answer to the monitor's own queries, and drops a colour
    /// answer after the wait; gives back anything else.
    fn unanswered(&mut self, routed: Routed) -> Option<Routed> {
        match routed {
            Routed::Answer(answer) => {
                self.answered(answer);
                None
            }
            Routed::Colour(_) if !self.queries.waiting() => None,
            routed => Some(routed),
        }
    }

    /// Turns on what `answer` reports during the wait, and logs the wait's
    /// end: the kitty flag's push, the router reading kitty keys after it
    /// and the key bindings screen saying so, or Alt-sends-Escape.
    fn answered(&mut self, answer: queries::Answer) {
        let waiting = self.queries.waiting();
        self.output.queue(self.queries.heard(answer));
        let enhanced = self.queries.enhanced();
        self.device.bindings.enhance(enhanced);
        if enhanced {
            self.router.enhance();
        }
        if waiting && !self.queries.waiting() {
            self.queries_ended("host queries answered");
        }
    }

    /// Ends the wait for the answers once it has lasted 1 second.
    pub(super) fn expire(&mut self) {
        let waited = self.query_clock.now().saturating_duration_since(self.asked);
        if self.queries.expire(waited) {
            self.queries_ended("host queries unanswered after 1 s");
        }
    }

    /// Logs what the answers turned on for the rest of the run.
    fn queries_ended(&self, why: &str) {
        let (kitty, alt) = (self.queries.enhanced(), self.queries.alt_sends_escape());
        tracing::info!(kitty, alt_sends_escape = alt, "{why}");
    }

    /// A paste is data for the target that took input when it began, which
    /// the library sends with that target's markers while it still takes
    /// input (spec #73, "Paste rules", "Target changes"). A modal owns a
    /// paste: the large sessions drawer's search takes it (#113), the key introduction
    /// discards it; a paste a modal covers part-way is cut, and the search
    /// ignores the rest of it, which it never saw begin. A prefix the paste
    /// discarded reaches its target as one literal prefix first.
    fn paste(&mut self, pasted: Pasted, typed: &mut Gathered) -> io::Result<Option<Ending>> {
        let starts = pasted.begin != Begin::Continued;
        if self.device.covered() {
            let part = library::Paste {
                starts,
                bytes: pasted.bytes.clone(),
                ends: pasted.ends,
            };
            self.ask(library::Action::Drive(Drive::Paste(part)));
            return self.modal(&Routed::Paste(pasted));
        }
        // The small sessions drawer ignores a paste while it has the
        // focus: none reaches the session (#857).
        if self.device.drawer.is_focused() {
            return Ok(None);
        }
        if starts {
            self.gather(typed, Kind::Keys).extend(pasted.begin.prefix());
        }
        self.submit(typed);
        let part = library::Paste {
            starts,
            bytes: pasted.bytes,
            ends: pasted.ends,
        };
        self.ask(library::Action::Drive(Drive::Paste(part)));
        Ok(None)
    }

    /// A mouse report goes to its gesture's owner (`mouse.rs`): to the
    /// target taking input, at its cell below the top row, as its modes ask,
    /// or nowhere; chrome and overlays keep theirs, and an open modal
    /// takes them (#113); with none open, a wheel notch scrolls a selected
    /// read-only session's history (#116). Over an application that does
    /// not report the mouse, a wheel notch scrolls its history a row, or on
    /// its alternate screen is a cursor key with alternate scroll on (#112).
    fn mouse(&mut self, mouse: Mouse, typed: &mut Gathered) -> io::Result<Option<Ending>> {
        let taking = self.taking();
        let toasted = self.toasted(mouse);
        let target = taking.as_ref().map(|taking| {
            let area = Area {
                cols: taking.cols,
                rows: taking.rows,
                top: self.device.screen.origin(),
                left: self.device.screen.left(),
            };
            (&taking.target, area)
        });
        let cell = self.gestures.route(mouse, target.filter(|_| !toasted));
        let Some((cell, taking)) = cell.zip(taking) else {
            return self.local(mouse, toasted);
        };
        match mouse::wheel(mouse, &taking.modes, taking.alternate) {
            Some(Wheel::History(rows)) => self.ask(library::Action::Look(Look::Scroll(rows))),
            Some(Wheel::Key(key)) => {
                Key::Cursor(key).encode(&taking.modes, self.gather(typed, Kind::Keys))
            }
            Some(Wheel::Nothing) => {}
            None => {
                let reports = self.gather(typed, Kind::Reports);
                mouse::encode(mouse, cell, &taking.modes, reports);
            }
        }
        Ok(None)
    }

    /// Whether the shown toast takes `mouse`, outside any gesture; a click
    /// it takes dismisses it.
    fn toasted(&mut self, mouse: Mouse) -> bool {
        let idle = self.gestures.idle();
        let shown = self.monitor.toasts().shown().is_some();
        let drawn = self.device.screen.toasted().filter(|_| shown);
        let taken = toast::take(drawn, mouse, idle);
        if let Some(look) = taken.asks() {
            self.ask(library::Action::Look(look));
        }
        taken.taken()
    }

    /// A mouse report the interface keeps: one the shown toast took is its
    /// own, never selecting, acquiring or acknowledging; with no modal open,
    /// one on the status drawer or bar is its own (CHR-06), and any other
    /// scrolls a selected read-only history (#116); otherwise it goes to the
    /// open modal.
    fn local(&mut self, mouse: Mouse, toasted: bool) -> io::Result<Option<Ending>> {
        if toasted || self.drawer_mouse(mouse) {
            return Ok(None);
        }
        let status = self.device.screen.on_status(mouse.host_cell());
        if let Some(spot) = status.filter(|_| !self.device.covered()) {
            return Ok(self.status_click(mouse, spot));
        }
        self.inspect(mouse);
        self.modal(&Routed::Mouse(mouse))
    }

    /// A report on the status drawer or bar (chrome.md, "Mouse"): a click on
    /// the label opens the annotations editor, on the links slot the links
    /// dialog and on the hint the command palette; anything else does
    /// nothing and never reaches the session.
    fn status_click(&mut self, mouse: Mouse, spot: Option<Spot>) -> Option<Ending> {
        let spot = spot.filter(|_| mouse.gesture() == mouse::Gesture::Click)?;
        self.command(spot.command())
    }

    /// A vertical wheel notch, with no modal open, scrolls the selected
    /// session's read-only history a row (#116), as it does a live one.
    fn inspect(&mut self, mouse: Mouse) {
        let history = self.monitor.history(&self.device);
        if let Some(rows) = history.and_then(|view| inspected(mouse, &view)) {
            self.ask(library::Action::Look(Look::Scroll(rows)));
        }
    }

    fn keyed(&mut self, routed: Routed, typed: &mut Gathered) -> io::Result<Option<Ending>> {
        match self.application(&routed) {
            Some(modes) => {
                routed.encode(&modes, self.gather(typed, Kind::Keys));
                Ok(None)
            }
            None => {
                self.submit(typed);
                self.unencoded(routed)
            }
        }
    }

    /// Runs a command, or gives other input to the open modal element;
    /// keys nothing claims do nothing.
    fn unencoded(&mut self, routed: Routed) -> io::Result<Option<Ending>> {
        match routed {
            Routed::Command(command) => Ok(self.command(command)),
            Routed::Unknown(..) | Routed::Rest(_) => Ok(None),
            input => self.modal(&input),
        }
    }

    /// The modes `routed` is encoded in for the selected session, while it
    /// accepts application input and `routed` runs no command.
    fn application(&self, routed: &Routed) -> Option<Modes> {
        let command = matches!(routed, Routed::Command(_));
        self.accepting().filter(|_| !command)
    }

    /// The selected session's terminal modes while keys are typed for it:
    /// no modal is open, the host has room for it, the small sessions
    /// drawer has no focus, and its control period took input. A resize
    /// that restores it again does not send them elsewhere (#1919).
    fn accepting(&self) -> Option<Modes> {
        let modes = self.monitor.typing(&self.device);
        modes.filter(|_| !self.device.drawer.is_focused())
    }

    /// The target taking application input, as the library says, unless
    /// the small sessions drawer has the focus: then keys, pastes and the
    /// mouse reach no session (#857).
    fn taking(&self) -> Option<library::Taking> {
        let taking = self.monitor.taking(&self.device);
        taking.filter(|_| !self.device.drawer.is_focused())
    }

    /// The session gets the area this read's commands left it, once the
    /// read's keys and pastes are submitted: the restoration a resize
    /// brings would refuse keys sent after it (#929). Every command that
    /// changes the session's area sets [`Interface::resize`] instead of
    /// resizing at once.
    fn read_resized(&mut self) {
        if mem::take(&mut self.resize) {
            self.ask(library::Action::Drive(Drive::Resize));
        }
    }

    /// Submits the application bytes gathered so far to the target they
    /// were encoded for, under its current authority.
    fn submit(&mut self, typed: &mut Gathered) {
        if let Some(drive) = typed.take() {
            self.ask(library::Action::Drive(drive));
        }
    }

    /// Where more bytes of `kind` go: what was gathered of the other kind
    /// is submitted first, so everything arrives in the order it was made.
    fn gather<'a>(&mut self, typed: &'a mut Gathered, kind: Kind) -> &'a mut Vec<u8> {
        if let Some(drive) = typed.turn(kind) {
            self.ask(library::Action::Drive(drive));
        }
        &mut typed.bytes
    }

    /// A command a key ran (#851): nothing, its key used up, unless the
    /// library says it can run now; then its library action, or what this
    /// interface does for it.
    pub(super) fn command(&mut self, command: Command) -> Option<Ending> {
        let context = self.now();
        self.run(command, &context)
    }

    /// What the library is told of this interface now: the device's
    /// context, and the links dialog's highlighted relay.
    pub(super) fn now(&self) -> Context {
        let relay = self.device.links.relay(&self.monitor.relays());
        Context {
            relay,
            ..self.device.context()
        }
    }

    /// Runs `command` in `context`, the interface's now or what the palette
    /// was opened over (KEY-05), if it can run there.
    fn run(&mut self, command: Command, context: &Context) -> Option<Ending> {
        if !self.runnable(command, context) {
            return None;
        }
        match command {
            Command::Library(command) => {
                self.library_command(command, context);
                None
            }
            Command::Consumer(command) => self.consumer_command(command, context),
        }
    }

    /// Whether `command` runs now: this interface offers it and the library
    /// says it is available in `context`.
    fn runnable(&self, command: Command, context: &Context) -> bool {
        keys::offered(command) && self.monitor.available(command, context).is_ok()
    }

    /// A library command asks the library for its action; the attention
    /// jump closes every modal element first (KEY-04).
    fn library_command(&mut self, command: LibraryCommand, context: &Context) {
        if command == LibraryCommand::Jump {
            self.finish_editor();
            self.device.close_modals();
        }
        if let Some(action) = self.monitor.command(command, context) {
            self.ask(action);
        }
    }

    /// The consumer command `command` as this interface carries it out, by
    /// [`HANDLERS`]; one it does not offer yet ([`keys::offered`], which
    /// names every consumer command, so one the library adds fails this
    /// build until it is placed) does nothing.
    fn consumer_command(&mut self, command: ConsumerCommand, context: &Context) -> Option<Ending> {
        let (_, handler) = HANDLERS.iter().find(|(each, _)| *each == command)?;
        handler(self, context)
    }

    /// Switches the key mode at once and saves it (KEY-06); the mode in
    /// use already does nothing.
    fn switch(&mut self, mode: KeyMode) {
        if mode == self.mode {
            return;
        }
        self.mode = mode;
        self.router.switch(mode);
        self.choose(preferences::Choice::KeyMode(mode));
    }

    /// Turns chrome or hidden drawers on or off, saves it, and resizes the
    /// selected session to the area that leaves it after the read's keys
    /// (CHR-03, CHR-04, #929);
    /// chrome toggled while the drawers are hidden says so (#859).
    fn toggle(&mut self, switch: preferences::Switch) {
        let chrome = self.device.chrome();
        let on = match switch {
            preferences::Switch::Chrome => !chrome.on,
            _ => !chrome.hidden,
        };
        self.choose(preferences::Choice::Switch(switch, on));
        let chrome = self.device.chrome();
        self.device.screen.chrome_at(chrome, self.clock.now());
        self.resize = true;
        if switch == preferences::Switch::Chrome {
            self.chrome_toggled();
        }
    }

    /// A command that opens a drawer first brings back every hidden one
    /// (CHR-04).
    pub(super) fn unhide(&mut self) {
        if self.device.chrome().hidden {
            self.toggle(preferences::Switch::DrawersHidden);
        }
    }

    /// Opens the sessions drawer large over the state it is in, bringing
    /// back any hidden drawer first; from hidden the session is narrowed
    /// to the small width first, once (DRW-01).
    pub(super) fn session_list(&mut self) {
        self.unhide();
        let rows = self.monitor.rows();
        let selected = self.monitor.selected().cloned();
        self.device.drawer.enlarge(&rows, selected.as_ref());
        self.reveal();
    }

    /// Sends one prefix to the selected session.
    fn send_prefix(&mut self) {
        let prefix = vec![self.prefix];
        self.ask(library::Action::Drive(Drive::Input(prefix)));
    }

    /// Input no application takes goes to [`Interface::modal_input`]. When
    /// it closes the last modal, the uncovered session is painted at once,
    /// so the rest of the same read meets the screen now in force and a key
    /// typed straight after Escape reaches the session (owner decision on
    /// #109). That frame's state is in force at once; on a backed-up host
    /// its draw waits until the host has room (owner decision on #420,
    /// option A). Nothing is kept beyond the read.
    fn modal(&mut self, input: &Routed) -> io::Result<Option<Ending>> {
        let covered = self.device.covered();
        let ending = self.modal_input(input);
        if revealed(covered, self.device.covered()) {
            self.show()?;
        }
        Ok(ending)
    }

    /// Input no application takes goes to the command palette while it is
    /// open, over whatever else is; otherwise to what lies under it.
    fn modal_input(&mut self, input: &Routed) -> Option<Ending> {
        if self.device.palette.is_open() {
            return self.palette_input(input);
        }
        self.under_palette(input)
    }

    /// Input for the open palette: a command it runs, runs on what it was
    /// opened over (KEY-05).
    fn palette_input(&mut self, input: &Routed) -> Option<Ending> {
        let area = self.device.screen.overlay();
        let monitor = &self.monitor;
        let available = |command, context: &Context| monitor.available(command, context);
        let ran = self.device.palette.input(input, area, &available)?;
        self.run(ran.command, &ran.over)
    }

    /// Input no application takes goes to the open key bindings screen,
    /// links dialog or large sessions drawer; outside them the take-control
    /// key takes control, and anything else is discarded, never kept for
    /// later. Inside a modal the take-control key does nothing.
    fn under_palette(&mut self, input: &Routed) -> Option<Ending> {
        if self.device.bindings.is_open() {
            self.bindings_input(input);
            return None;
        }
        self.below_bindings(input)
    }

    /// Input for what is open below the key bindings screen, if anything.
    fn below_bindings(&mut self, input: &Routed) -> Option<Ending> {
        if self.device.editor.is_some() {
            self.editor_input(input);
        } else if self.device.links.is_open() {
            return self.links_input(input);
        } else if self.device.drawer.is_large() {
            self.large_input(input);
        } else {
            return self.below_dialogs(input);
        }
        None
    }

    /// Input with no dialog open: for the confirmation, the focused
    /// sessions drawer, or the placeholder's command.
    fn below_dialogs(&mut self, input: &Routed) -> Option<Ending> {
        if self.device.deleting.is_some() {
            self.confirmation_input(input);
        } else if self.device.drawer.is_focused() {
            self.drawer_key(input);
        } else if let Some(command) = self.placeholder_command(input) {
            return self.command(command);
        }
        None
    }

    /// The command a key runs on the placeholder: the take-control key's.
    fn placeholder_command(&self, input: &Routed) -> Option<Command> {
        let Routed::Key(key) = input else {
            return None;
        };
        let key = keys::decode(key)?;
        self.keymap.local(Scope::Placeholder, key)
    }

    /// Input for the key bindings screen (#853): changed keys take effect
    /// at once everywhere, and while it captures, the router hands it
    /// every key as the host sent it.
    fn bindings_input(&mut self, input: &Routed) {
        if self.device.bindings.input(input) {
            self.rebound();
        }
        self.router.capture(self.device.bindings.capturing());
    }

    /// Every user of the keys takes the key bindings screen's.
    fn rebound(&mut self) {
        let keymap = self.device.bindings.keymap().clone();
        self.router.rebind(keymap.clone());
        self.device.screen.rehint(&keymap);
        self.device.links.rehint(&keymap);
        self.keymap = keymap;
    }

    /// Opens the Delete confirmation on `target`, unless a Delete of it is
    /// already under way: repeating it sends nothing.
    pub(super) fn confirm_delete(&mut self, target: Option<library::SessionAt>) {
        let offered = target.filter(|id| self.monitor.offer(id).is_some());
        self.device.deleting = offered.map(Confirmation::new);
    }

    /// Input for the open confirmation. Either decision returns to the
    /// sessions drawer or session it was opened over; cancelling sends nothing and never acknowledges attention
    /// (Confirmed 2026-11-08), and confirming asks the library to Delete
    /// the row.
    pub(super) fn confirmation_input(&mut self, input: &Routed) {
        let deleting = self.device.deleting.as_mut();
        let decision = deleting.and_then(|asked| asked.input(input));
        if let Some(decision) = decision {
            self.device.deleting = None;
            if let Decision::Confirm(id) = decision {
                self.ask(library::Action::Choose(Choice::Delete(id)));
            }
        }
    }
}

/// The open Delete confirmation, its row as `rows` show it now and what
/// `monitor` offers for it now.
pub(super) fn asking<'a>(
    confirmation: Option<&'a Confirmation>,
    monitor: &Monitor,
    rows: &'a [View],
) -> Option<Asking<'a>> {
    let confirmation = confirmation?;
    let row = rows.iter().find(|row| &row.id == confirmation.target())?;
    let offer = monitor.offer(&row.id)?;
    Some(Asking {
        confirmation,
        row,
        offer,
    })
}

/// Whether a key uncovered the canvas: a modal was open before it and none
/// is after it.
fn revealed(covered_before: bool, covered_after: bool) -> bool {
    covered_before && !covered_after
}

/// The rows a mouse report scrolls read-only history `view` by: a vertical
/// wheel notch over its normal screen, as over a live one whose
/// application does not report the mouse; nothing on its alternate screen,
/// as nothing reaches the application.
fn inspected(mouse: Mouse, view: &vt::View<'_>) -> Option<isize> {
    let modes = Modes {
        mouse_reporting: MouseReporting::Off,
        ..view.modes()
    };
    let alternate = matches!(view.screen(), vt::Screen::Alternate { .. });
    match mouse::wheel(mouse, &modes, alternate)? {
        Wheel::History(rows) => Some(rows),
        Wheel::Key(_) | Wheel::Nothing => None,
    }
}

/// What this interface does for a consumer command.
type Handler = fn(&mut Interface, &Context) -> Option<Ending>;

/// Each consumer command this interface offers ([`keys::offered`]), and
/// what it does for it.
const HANDLERS: [(ConsumerCommand, Handler); 24] = [
    (ConsumerCommand::Exit, |interface, _| {
        interface.finish_editor();
        Some(Ending::Exit)
    }),
    (ConsumerCommand::Palette, |interface, _| {
        let over = interface.now();
        interface.device.palette.open(over);
        None
    }),
    (ConsumerCommand::SendKey, |interface, _| {
        interface.router.send_next();
        None
    }),
    (ConsumerCommand::DirectMode, |interface, _| {
        interface.switch(KeyMode::Direct);
        None
    }),
    (ConsumerCommand::PrefixedMode, |interface, _| {
        interface.switch(KeyMode::Prefixed);
        None
    }),
    (ConsumerCommand::SessionsList, |interface, _| {
        interface.session_list();
        None
    }),
    (ConsumerCommand::SessionsDrawer, |interface, _| {
        interface.sessions_drawer();
        None
    }),
    (ConsumerCommand::Delete, |interface, _| {
        interface.delete_command();
        None
    }),
    (ConsumerCommand::KeyBindings, |interface, _| {
        interface.device.bindings.open();
        None
    }),
    (ConsumerCommand::Links, |interface, _| {
        interface.device.links.open();
        None
    }),
    (ConsumerCommand::SendPrefix, |interface, _| {
        interface.send_prefix();
        None
    }),
    (ConsumerCommand::Chrome, |interface, _| {
        interface.toggle(preferences::Switch::Chrome);
        None
    }),
    (ConsumerCommand::HideDrawers, |interface, _| {
        interface.toggle(preferences::Switch::DrawersHidden);
        None
    }),
    (ConsumerCommand::Bell, |interface, _| {
        interface.toggle_bell();
        None
    }),
    (ConsumerCommand::Pair, |interface, context| {
        interface.relay(ConsumerCommand::Pair, context);
        None
    }),
    (ConsumerCommand::Edit, |interface, context| {
        interface.relay(ConsumerCommand::Edit, context);
        None
    }),
    (ConsumerCommand::Disconnect, |interface, context| {
        interface.relay(ConsumerCommand::Disconnect, context);
        None
    }),
    (ConsumerCommand::Reconnect, |interface, context| {
        interface.relay(ConsumerCommand::Reconnect, context);
        None
    }),
    (ConsumerCommand::Forget, |interface, context| {
        interface.relay(ConsumerCommand::Forget, context);
        None
    }),
    (ConsumerCommand::Annotations, |interface, context| {
        interface.annotate(Part::Name, context);
        None
    }),
    (ConsumerCommand::Rename, |interface, context| {
        interface.annotate(Part::Name, context);
        None
    }),
    (ConsumerCommand::Colour, |interface, context| {
        interface.annotate(Part::Colour, context);
        None
    }),
    (ConsumerCommand::Note, |interface, context| {
        interface.annotate(Part::Note, context);
        None
    }),
    (ConsumerCommand::RevertField, |interface, _| {
        interface.revert_field();
        None
    }),
];

#[cfg(test)]
mod tests {
    use super::super::tests::{Runtime, Stopping, started};
    use super::{Command, ConsumerCommand, Drive, Gathered, Kind, Mouse, inspected, revealed};

    /// Bytes of one kind go together; those of the other kind go first,
    /// and nothing goes for none.
    #[test]
    fn reports_read_together_are_one_request_between_the_keys_around_them() {
        let mut gathered = Gathered::default();
        assert_eq!(gathered.turn(Kind::Keys), None);
        gathered.bytes.extend(b"a");
        assert_eq!(
            gathered.turn(Kind::Reports),
            Some(Drive::Input(b"a".to_vec()))
        );
        gathered.bytes.extend(b"press");
        assert_eq!(gathered.turn(Kind::Reports), None);
        gathered.bytes.extend(b"release");
        assert_eq!(
            gathered.turn(Kind::Keys),
            Some(Drive::Pointer(b"pressrelease".to_vec()))
        );
        assert_eq!(gathered.turn(Kind::Reports), None);
        gathered.bytes.extend(b"press");
        assert_eq!(gathered.take(), Some(Drive::Pointer(b"press".to_vec())));
        assert_eq!(gathered.take(), None);
    }

    /// KEY-06 and the consumer commands (#851): prefix+2 and prefix+1
    /// switch the key mode at once and save it, the same mode again
    /// changing nothing; prefix+g, prefix+? and prefix+l open what they
    /// name; Send prefix sends one prefix; exit ends; a consumer command
    /// whose element a later ticket builds does nothing. Every consumer
    /// command this interface offers has a handler, and only those.
    #[test]
    fn consumer_commands_switch_modes_and_open_what_they_name() {
        use super::{HANDLERS, KeyMode, keys};
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(started(&home), runtime);
        let interface = &mut stopping.0;
        let saved = |interface: &super::Interface| interface.device.preferences.choices().key_mode;
        for (typed, mode) in [
            (&b"\x1d2"[..], KeyMode::Prefixed),
            (b"\x1d2", KeyMode::Prefixed),
            (b"\x1d1", KeyMode::Direct),
        ] {
            interface.input(typed).unwrap();
            assert_eq!((interface.mode, saved(interface)), (mode, Some(mode)));
        }
        interface.input(b"\x1dg").unwrap();
        assert!(interface.device.drawer.is_large());
        interface.input(b"\x1b\x1b[I\x1d?").unwrap();
        assert!(!interface.device.drawer.is_large());
        assert!(interface.device.bindings.is_open());
        interface.input(b"\x1b\x1b[I\x1dl").unwrap();
        assert!(interface.device.links.is_open());
        interface.input(b"\x1b\x1b[I").unwrap();
        assert!(!interface.device.links.is_open());
        let send = Command::Consumer(ConsumerCommand::SendPrefix);
        assert_eq!(interface.command(send), None);
        let chrome = Command::Consumer(ConsumerCommand::Chrome);
        assert_eq!(interface.command(chrome), None);
        assert_eq!(interface.device.context().modal, None);
        let exit = Command::Consumer(ConsumerCommand::Exit);
        assert_eq!(interface.command(exit), Some(super::Ending::Exit));
        for command in Command::all() {
            let Command::Consumer(consumer) = command else {
                continue;
            };
            let handled = HANDLERS.iter().any(|(each, _)| *each == consumer);
            assert_eq!(handled, keys::offered(command), "{command:?}");
        }
        interface.collected();
        interface.show().unwrap();
    }

    /// CHR-06 (Monitor supplement, #855): a click on the status drawer's
    /// palette hint opens the command palette; a wheel notch there, or a
    /// click on the drawer's border, does nothing.
    #[test]
    fn chr_06_a_click_on_the_drawers_hint_opens_the_palette() {
        use crate::screen::Spot;
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(started(&home), runtime);
        let interface = &mut stopping.0;
        interface.show().unwrap();
        let screen = &interface.device.screen;
        let cols = screen.desire().unwrap().cols;
        let hint = (0..cols)
            .find(|&column| screen.on_status((column, 0)) == Some(Some(Spot::Hint)))
            .unwrap();
        let report = |code: u8, column: u16, row: u16| {
            format!("\x1b[<{code};{};{}M", column + 1, row + 1).into_bytes()
        };
        assert_eq!(interface.input(&report(64, hint, 0)).unwrap(), None);
        assert_eq!(interface.input(&report(0, 0, 2)).unwrap(), None);
        assert!(!interface.device.palette.is_open());
        assert_eq!(interface.input(&report(0, hint, 0)).unwrap(), None);
        assert!(interface.device.palette.is_open());
        interface.collected();
        interface.show().unwrap();
    }

    /// CHR-03 and CHR-04 (#855): Toggle chrome switches between the status
    /// drawer and the status bar, and Hide all drawers gives the session
    /// the whole host, each saved at once; Toggle chrome while hidden saves
    /// the choice and leaves the drawers hidden; a second hide, or opening
    /// the sessions list, brings them back as they were. Hiding is
    /// unavailable while a modal element is open.
    #[test]
    fn chr_04_toggle_chrome_and_hide_all_drawers_are_saved() {
        use crate::screen::Top;
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(started(&home), runtime);
        let interface = &mut stopping.0;
        let chrome = Command::Consumer(ConsumerCommand::Chrome);
        let hide = Command::Consumer(ConsumerCommand::HideDrawers);
        let state = |interface: &super::Interface| {
            let choices = interface.device.preferences.choices();
            let screen = &interface.device.screen;
            let rows = screen.desire().map(|size| size.rows);
            (screen.top(), rows, choices.chrome, choices.drawers_hidden)
        };
        assert_eq!(state(interface), (Top::Drawer, Some(9), true, false));
        interface.command(chrome);
        assert_eq!(state(interface), (Top::Bar, Some(11), false, false));
        interface.command(chrome);
        assert_eq!(state(interface), (Top::Drawer, Some(9), true, false));
        interface.command(hide);
        assert_eq!(state(interface), (Top::Hidden, Some(12), true, true));
        interface.command(chrome);
        assert_eq!(state(interface), (Top::Hidden, Some(12), false, true));
        interface.command(hide);
        assert_eq!(state(interface), (Top::Bar, Some(11), false, false));
        interface.command(hide);
        interface.input(b"\x1dg").unwrap();
        assert!(interface.device.drawer.is_large());
        assert_eq!(state(interface), (Top::Bar, Some(11), false, false));
        interface.command(hide);
        assert_eq!(state(interface).0, Top::Bar, "unavailable under a modal");
        let saved = crate::preferences::Preferences::read(
            &climon2_core::layout::HomeLayout::at(&home).unwrap(),
            &mut climon2_platform::patience::Patience::default(),
        );
        assert!(!saved.choices().chrome);
        interface.collected();
        interface.show().unwrap();
    }

    /// KEY-08 (Monitor supplement, #853): prefix+? opens the key bindings
    /// screen; a key captured there for exit takes effect at once, is shown
    /// in the hints and is saved; while capturing, a command's key is
    /// captured, not run.
    #[test]
    fn a_key_captured_on_the_key_bindings_screen_acts_at_once() {
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(started(&home), runtime);
        let interface = &mut stopping.0;
        interface.input(b"\x1d?").unwrap();
        assert!(interface.device.bindings.is_open());
        assert_eq!(
            interface.device.context().modal,
            Some(super::Modal::KeyBindings)
        );
        // Exit is the ninth command; Enter captures, and Ctrl+P, the
        // palette's key, is captured for it.
        interface.input(&b"\x1b[B".repeat(8)).unwrap();
        interface.input(b"\r").unwrap();
        assert!(interface.device.bindings.capturing());
        assert_eq!(interface.input(b"\x0f").unwrap(), None);
        assert!(!interface.device.bindings.capturing());
        let saved = std::fs::read_to_string(home.join("keybindings.toml")).unwrap();
        assert_eq!(
            saved,
            "version = 1\n\n[bindings]\nexit = [\"X\", \"Ctrl+O\"]\n"
        );
        interface.input(b"\x1b\x1b[I").unwrap();
        assert!(!interface.device.bindings.is_open());
        interface.collected();
        interface.show().unwrap();
        assert_eq!(interface.input(b"\x0f").unwrap(), Some(super::Ending::Exit));
    }

    /// KEY-07 and KEY-04 (Monitor supplement, #852): Ctrl+P opens the
    /// palette, which covers the session and takes every key: a command's
    /// key does nothing under it, and Escape closes it. A command run from
    /// it runs as its key does, on what it was opened over: Monitor links
    /// opens the links dialog, over which the palette opens again and its
    /// commands are those of the dialog; Exit the monitor ends it. Over the
    /// large sessions drawer the palette does not open.
    #[test]
    fn the_palette_runs_a_command_as_its_key_does() {
        use climon2_monitor::command::Modal;
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(started(&home), runtime);
        let interface = &mut stopping.0;
        let modal = |interface: &super::Interface| interface.device.context().modal;
        interface.input(b"\x10").unwrap();
        assert_eq!(modal(interface), Some(Modal::Palette));
        assert_eq!(
            super::Consumer::presence(&interface.device),
            super::Presence::Covered
        );
        interface.input(b"\x1dl\x07").unwrap();
        assert_eq!(modal(interface), Some(Modal::Palette), "covered keys");
        interface.input(b"links\r").unwrap();
        assert_eq!(modal(interface), Some(Modal::LinksDialog));
        interface.input(b"\x10").unwrap();
        assert_eq!(modal(interface), Some(Modal::Palette), "over the dialog");
        interface.input(b"\x1b\x1b[I").unwrap();
        assert_eq!(modal(interface), Some(Modal::LinksDialog));
        interface.input(b"\x1b\x1b[I\x1dg\x10").unwrap();
        assert_eq!(modal(interface), Some(Modal::SessionsList), "not over it");
        interface.input(b"\x1b\x1b[I\x10exit").unwrap();
        interface.show().unwrap();
        assert_eq!(interface.input(b"\r").unwrap(), Some(super::Ending::Exit));
        interface.collected();
    }

    /// INP-05 (pure supplement, #851): on the placeholder only the
    /// take-control key is a command, and only as a key; with no session
    /// selected it does nothing.
    #[test]
    fn only_the_take_control_key_is_a_placeholder_command() {
        use crate::router::Key;
        use climon2_monitor::command::LibraryCommand;
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(started(&home), runtime);
        let interface = &mut stopping.0;
        let take = super::Routed::Key(Key::Bytes(b"t".to_vec()));
        let other = super::Routed::Key(Key::Bytes(b"u".to_vec()));
        let focus = super::Routed::Focus(true);
        let taking = Command::Library(LibraryCommand::TakeControl);
        assert_eq!(interface.placeholder_command(&take), Some(taking));
        assert_eq!(interface.placeholder_command(&other), None);
        assert_eq!(interface.placeholder_command(&focus), None);
        interface.modal_input(&other);
        interface.modal_input(&take);
        assert_eq!(interface.device.context().modal, None);
        interface.collected();
        interface.show().unwrap();
    }

    /// DLG-01 (#474, item 1) and KEY-04 (#851): prefix+l opens the links
    /// dialog, which owns what is typed while it is open: prefix+g opens no
    /// large sessions drawer under it and prefix+? no help over it, and Escape closes
    /// what is on top. A selection closes it, the library's link news
    /// reaches it, and inside a Delete confirmation prefix+l does nothing.
    #[test]
    fn prefix_l_opens_the_links_dialog_over_what_is_shown() {
        use climon2_monitor::{Event, LinkNews};
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(started(&home), runtime);
        let interface = &mut stopping.0;
        let escape = b"\x1b\x1b[I";
        interface.input(b"\x1dl").unwrap();
        assert!(interface.device.links.is_open());
        assert_eq!(
            super::Consumer::presence(&interface.device),
            super::Presence::Covered
        );
        interface.input(b"\x1dg").unwrap();
        assert!(!interface.device.drawer.is_large(), "the dialog owns keys");
        interface.input(b"\x1d?").unwrap();
        assert!(
            !interface.device.bindings.is_open(),
            "no key bindings over it"
        );
        interface.input(b"p").unwrap();
        interface.input(escape).unwrap();
        assert!(interface.device.links.is_open(), "Escape left the form");
        interface.input(escape).unwrap();
        assert!(!interface.device.links.is_open());
        assert_eq!(
            super::Consumer::presence(&interface.device),
            super::Presence::Viewed
        );

        interface.input(b"\x1dl").unwrap();
        let refused = LinkNews::Refused("refused".to_owned());
        interface.deliver(vec![Event::Link(refused), Event::Bell]);
        assert!(interface.output.pending().ends_with(super::BEL));
        interface.device.delivered(Event::Bell);
        assert!(interface.device.links.is_open());
        interface.deliver(vec![Event::Selected]);
        assert!(!interface.device.links.is_open(), "a selection closes it");

        let id = climon2_monitor::SessionAt::local(
            "00000000-0000-4000-8000-0000000000d1".parse().unwrap(),
        );
        interface.device.deleting = Some(super::Confirmation::new(id.clone()));
        let links = Command::Consumer(ConsumerCommand::Links);
        assert_eq!(interface.command(links), None);
        assert!(!interface.device.links.is_open());
        interface.device.deleting = None;
        // A removed row moves only the sessions drawer's highlight.
        interface.input(b"\x1dg").unwrap();
        let (before, after) = (Vec::new(), Vec::new());
        interface.deliver(vec![Event::Removed { id, before, after }]);
        assert!(interface.device.drawer.is_large());
        interface.collected();
        interface.show().unwrap();
    }

    /// Owner decision on #109 (pure supplement): only a key that closes the
    /// last modal uncovers the canvas and paints before the rest of the read;
    /// one that opens a modal, or leaves the canvas as it was, does not.
    #[test]
    fn only_closing_the_last_modal_reveals_the_canvas() {
        assert!(revealed(true, false));
        assert!(!revealed(true, true));
        assert!(!revealed(false, true));
        assert!(!revealed(false, false));
    }

    /// REC-02 and TRM-05 (pure supplement, #116): a vertical wheel notch
    /// scrolls read-only history a row, up going back, on its normal screen
    /// whatever mouse reporting its application left on; nothing on its
    /// alternate screen, even with alternate scroll; any other report
    /// nothing.
    #[test]
    fn the_wheel_scrolls_read_only_history_only_on_its_normal_screen() {
        let model = |bytes: &[u8]| {
            let mut model = climon2_vt::Model::new(
                climon2_vt::Geometry::for_host(10, 3).unwrap(),
                climon2_vt::Limits {
                    bytes: 64 << 20,
                    history_rows: 200,
                },
            )
            .unwrap();
            model.feed(&mut climon2_vt::Parser::new(), bytes).unwrap();
            model
        };
        let report = |code| Mouse {
            code,
            column: 1,
            row: 2,
            released: false,
        };
        let reporting = model(b"\x1b[?1000h");
        assert_eq!(inspected(report(64), &reporting.view()), Some(1));
        assert_eq!(inspected(report(65), &reporting.view()), Some(-1));
        assert_eq!(inspected(report(0), &reporting.view()), None);
        let alternate = model(b"\x1b[?1049h\x1b[?1007h");
        assert_eq!(inspected(report(64), &alternate.view()), None);
        let alternate = model(b"\x1b[?1049h");
        assert_eq!(inspected(report(64), &alternate.view()), None);
    }
}
