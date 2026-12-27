//! Host input for the terminal interface: keys, pastes and mouse reports,
//! routed to the application, the commands they run ([`super::commands`])
//! or the modal elements they reach ([`super::modals`]).
use super::*;
use screen::Spot;

/// How long a lone Escape that no session gets at once waits for the rest
/// of a sequence it may begin.
const ESCAPE_WAIT: std::time::Duration = std::time::Duration::from_millis(20);

/// What gathered application bytes are: keys, which are kept while a resize
/// restores the session again, or mouse reports, which are not (#1919).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Kind {
    #[default]
    Keys,
    Reports,
}

/// The application bytes of one host read not yet submitted, all of one
/// kind: a click's press and release read together go as one request.
#[derive(Default)]
pub(super) struct Gathered {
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
    pub(super) fn take(&mut self) -> Option<Drive> {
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
    /// Routes one host read, then a lone Escape that ends it
    /// ([`Interface::release`]). A resize the read caused goes after
    /// everything typed (#929).
    pub(super) fn input(&mut self, bytes: &[u8]) -> io::Result<Option<Ending>> {
        self.read = self.clock.now();
        let routed = self.router.read(bytes);
        let ending = self.route(routed)?;
        if ending.is_none() {
            self.release()?;
        }
        self.routed_all();
        Ok(ending)
    }

    /// No input waits: a lone Escape that ended the last read is the Escape
    /// key once the rest of a sequence has had [`ESCAPE_WAIT`] to come
    /// (owner decision on #2385).
    pub(super) fn lone_escape(&mut self) -> io::Result<Option<Ending>> {
        if self.clock.now().saturating_duration_since(self.read) < ESCAPE_WAIT {
            return Ok(None);
        }
        let Some(escape) = self.router.lone() else {
            return Ok(None);
        };
        let ending = self.route(vec![escape])?;
        self.routed_all();
        Ok(ending)
    }

    /// Everything read so far is routed.
    fn routed_all(&mut self) {
        self.read_resized();
        self.context = self.context();
    }

    /// A lone Escape that ends a read goes at once to a session taking
    /// input; anywhere else it waits ([`Interface::lone_escape`]).
    fn release(&mut self) -> io::Result<()> {
        if self.accepting().is_none() {
            return Ok(());
        }
        let released = self.router.release();
        self.route(released.into_iter().collect()).map(drop)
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

    /// Acts on one routed input, unless something before the interface's
    /// elements and commands [took it](Interface::untaken). Pastes, mouse
    /// reports and Ctrl+Break bypass keys.
    pub(super) fn routed(
        &mut self,
        routed: Routed,
        typed: &mut Gathered,
    ) -> io::Result<Option<Ending>> {
        let Some(routed) = self.untaken(routed) else {
            return Ok(None);
        };
        match routed {
            Routed::Paste(pasted) => self.paste(pasted, typed),
            Routed::Mouse(mouse) => self.mouse(mouse, typed),
            Routed::Break => self.broken(typed),
            keyed => self.keyed(keyed, typed),
        }
    }

    /// Gives back `routed` unless it is taken here. Host focus reports and
    /// the answers to the monitor's own queries are; a colour answer after
    /// the wait for them is dropped, as any late answer is (#854). In
    /// Snapshot mode a mouse report is the frozen picture's and goes no
    /// further (#1508). The paste a host makes of a right-click that copied
    /// is dropped before anything hears of it (#2048).
    fn untaken(&mut self, routed: Routed) -> Option<Routed> {
        if self.router.click_paste.drops(&routed) {
            return None;
        }
        let routed = self.unanswered(routed)?;
        let routed = self.device.reported(routed)?;
        self.pictured(routed)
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
        // The kitty push and the mode set are each given once a run, so
        // answers queue two short writes at most (#1905).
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

    /// Ctrl+Break goes to the session taking input, after what was typed
    /// before it, and nowhere else: no element and no command has it.
    fn broken(&mut self, typed: &mut Gathered) -> io::Result<Option<Ending>> {
        self.submit(typed);
        if self.taking().is_some() {
            self.selecting.end();
            self.ask(library::Action::Drive(Drive::Break));
        }
        Ok(None)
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
        self.typing(true);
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
            self.pasted();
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
    /// its alternate screen is a cursor key with alternate scroll on (#112),
    /// and a press and its drag select text ([`super::selecting`], #1505).
    /// Any left press, wherever it goes, first ends the text selection
    /// (#1506). In Snapshot mode every report is the frozen picture's
    /// instead, and none gets this far (#1508).
    fn mouse(&mut self, mouse: Mouse, typed: &mut Gathered) -> io::Result<Option<Ending>> {
        self.selecting.pressing(mouse);
        let taking = self.taking();
        let toasted = self.toasted(mouse);
        let session = self.device.screen.session_area();
        let target = taking.as_ref().map(|taking| {
            // Chrome round the session's area keeps its cells (CHR-06).
            let area = Area {
                cols: taking.cols.min(session.width),
                rows: taking.rows.min(session.height),
                top: session.y,
                left: session.x,
            };
            (&taking.target, area)
        });
        let within = !self.gestures.idle();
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
            None => self.pointed((mouse, cell), (&taking.modes, within), typed),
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
    /// own, never selecting, acquiring or acknowledging; the text selection
    /// and the small sessions drawer keep theirs
    /// ([`Interface::aside`]); with no modal open,
    /// one on the status drawer or bar is its own (CHR-06), one on the
    /// annotations editor open without the keys the editor's, and any other
    /// scrolls a selected read-only history (#116); otherwise it goes to the
    /// open modal.
    fn local(&mut self, mouse: Mouse, toasted: bool) -> io::Result<Option<Ending>> {
        if toasted || self.aside(mouse) {
            return Ok(None);
        }
        let status = self.device.screen.on_status(mouse.host_cell());
        if let Some(spot) = status.filter(|_| !self.device.covered()) {
            return Ok(self.status_click(mouse, spot));
        }
        if self.editor_mouse(mouse) {
            return Ok(None);
        }
        self.inspect(mouse);
        self.modal(&Routed::Mouse(mouse))
    }

    /// A report on the status drawer or bar (chrome.md, "Mouse"): a click on
    /// the label opens the annotations editor, on the links slot the links
    /// dialog, on the hint the command palette and on `⌕` the sessions list,
    /// and on `≪` or `≫` runs Toggle collapsed sessions drawer; anything else does nothing and never reaches the session.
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

    /// A key goes to the session taking input, or else to what holds the
    /// keys, a command it runs, or nowhere. A character begun in an element
    /// that no longer holds them goes whole to what does (#1495).
    fn keyed(&mut self, routed: Routed, typed: &mut Gathered) -> io::Result<Option<Ending>> {
        let Some(routed) = self.characters.resumed(routed) else {
            return Ok(None);
        };
        self.typing(snapshot::typed(&routed));
        match self.application(&routed) {
            Some(modes) => {
                // A key that reaches the session ends the text selection,
                // and still goes (#1506).
                self.selecting.end();
                routed.encode(&modes, self.gather(typed, Kind::Keys));
                Ok(None)
            }
            None => {
                self.submit(typed);
                let routed = self.claimed(routed);
                self.unencoded(routed)
            }
        }
    }

    /// `routed` where no session takes it: a key shared with an element is
    /// the command of the one that holds the keys, else its own, and a key
    /// sent on is a key as any other.
    pub(super) fn claimed(&self, routed: Routed) -> Routed {
        match routed {
            Routed::Shared(command, key) => {
                let local = self.local_command(&Routed::Key(key));
                Routed::Command(local.unwrap_or(command))
            }
            Routed::Sent(key) => Routed::Key(key),
            routed => routed,
        }
    }

    /// Runs `command` as its key asks, and draws at once the frame it
    /// asked Snapshot mode to freeze, if it did (#1508).
    fn commanded(&mut self, command: Command) -> io::Result<Option<Ending>> {
        let ending = self.command(command);
        self.freeze()?;
        Ok(ending)
    }

    /// Runs a command, or gives other input to the open modal element;
    /// keys nothing claims flash why they went nowhere, or, after the
    /// prefix, say so ([`super::dropped`]).
    pub(super) fn unencoded(&mut self, routed: Routed) -> io::Result<Option<Ending>> {
        match routed {
            Routed::Command(command) => self.commanded(command),
            Routed::Unknown(_, key, named) => {
                self.unbound(&key, named);
                Ok(None)
            }
            Routed::Rest(_) => Ok(None),
            input => self.modal(&input),
        }
    }

    /// The modes `routed` is encoded in for the selected session, while
    /// keys are typed for it, also as a resize restores it again (#1919),
    /// and `routed` is for it.
    fn application(&self, routed: &Routed) -> Option<Modes> {
        let modes = self.monitor.typing(&self.device)?;
        for_session(routed, self.device.drawer.is_focused()).then_some(modes)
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
    pub(super) fn taking(&self) -> Option<library::Taking> {
        let taking = self.monitor.taking(&self.device);
        taking.filter(|_| !self.device.drawer.is_focused())
    }

    /// The session gets the area this read's commands left it, once the
    /// read's keys and pastes are submitted: the restoration a resize
    /// brings would refuse keys sent after it (#929). Every command that
    /// changes the session's area sets [`Interface::resize`] instead of
    /// resizing at once, and the annotations editor is placed as the read
    /// left it.
    fn read_resized(&mut self) {
        let placed = self.placed();
        if mem::take(&mut self.resize) || placed {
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
    pub(super) fn gather<'a>(&mut self, typed: &'a mut Gathered, kind: Kind) -> &'a mut Vec<u8> {
        if let Some(drive) = typed.turn(kind) {
            self.ask(library::Action::Drive(drive));
        }
        &mut typed.bytes
    }
}

/// Whether `routed` is for a session taking input: a command never is, a
/// key sent on to it always, and any other key unless the small sessions
/// drawer is `focused` (KEY-05).
fn for_session(routed: &Routed, focused: bool) -> bool {
    match routed {
        Routed::Command(_) | Routed::Shared(..) => false,
        Routed::Sent(_) => true,
        _ => !focused,
    }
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

#[cfg(test)]
mod tests {
    use super::super::tests::{Runtime, Still, Stopping, started, started_with};
    use super::super::{Ending, Event, Interface};
    use super::{Drive, Gathered, Kind, Mouse, for_session, inspected};
    use crate::router::{Key, Routed};
    use climon2_monitor::command::{Command, ConsumerCommand};

    /// Runs `test` on an interface on an empty home, and with `idle`, which
    /// lets so many milliseconds pass and then finds no input waiting.
    fn on_a_still_clock(
        test: impl FnOnce(&mut Interface, &dyn Fn(&mut Interface, u64) -> Option<Ending>),
    ) {
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(started(&home), runtime);
        let clock = std::sync::Arc::new(Still::at(climon2_platform::clock::epoch()));
        stopping.0.clock = clock.clone();
        test(&mut stopping.0, &|interface, ms| {
            clock.moved(std::time::Duration::from_millis(ms));
            interface.handle(Event::Idle).unwrap()
        });
    }

    /// INP-02 (Monitor supplement, #2385): a lone Escape closes the large
    /// sessions drawer, the palette, the links dialog and the key bindings
    /// screen by itself, 20 ms after its read and no sooner, and only the
    /// topmost of two. Two Escapes close two, whether or not the second
    /// comes with the first.
    #[test]
    fn inp_02_a_lone_escape_closes_the_topmost_modal_after_20_ms() {
        on_a_still_clock(|interface, idle| {
            let modal = |interface: &Interface| interface.device.context().modal;
            for open in [&b"\x07"[..], b"\x10", b"\x0c", b"\x02"] {
                interface.input(open).unwrap();
                let opened = modal(interface);
                assert!(opened.is_some(), "{open:x?}");
                interface.input(b"\x1b").unwrap();
                idle(interface, 19);
                assert_eq!(modal(interface), opened, "{open:x?}: 19 ms");
                idle(interface, 1);
                assert_eq!(modal(interface), None, "{open:x?}: 20 ms");
            }
            interface.input(b"\x02").unwrap();
            let under = modal(interface);
            interface.input(b"\x10").unwrap();
            interface.input(b"\x1b").unwrap();
            idle(interface, 20);
            assert_eq!(modal(interface), under, "one level");
            idle(interface, 1000);
            assert_eq!(modal(interface), under, "once");
            for reads in [&[&b"\x1b\x1b"[..]][..], &[b"\x1b", b"\x1b"]] {
                interface.input(b"\x10").unwrap();
                for read in reads {
                    interface.input(read).unwrap();
                }
                assert_eq!(modal(interface), under, "the first, at the second");
                idle(interface, 20);
                assert_eq!(modal(interface), None, "the second, alone");
                interface.input(b"\x02").unwrap();
            }
        });
    }

    /// INP-02 (Monitor supplement, #2385): the rest of a cursor key or of a
    /// mouse report that comes within 20 ms of its Escape completes it: the
    /// palette stays open with its search as typed, however long nothing
    /// comes after. Later than that the Escape has closed the palette.
    #[test]
    fn inp_02_a_sequence_whose_rest_comes_in_time_closes_nothing() {
        on_a_still_clock(|interface, idle| {
            let open = |interface: &Interface| interface.device.palette.is_open();
            interface.input(b"\x10links").unwrap();
            for rest in [&b"[C"[..], b"OC", b"[<35;30;6M"] {
                interface.input(b"\x1b").unwrap();
                idle(interface, 19);
                interface.input(rest).unwrap();
                idle(interface, 1000);
                assert!(open(interface), "{rest:x?}");
            }
            interface.input(b"\r").unwrap();
            assert!(interface.device.links.is_open(), "the entry searched for");
            interface.input(b"\x1b").unwrap();
            idle(interface, 20);
            interface.input(b"\x10links").unwrap();
            interface.input(b"\x1b").unwrap();
            idle(interface, 20);
            assert!(!open(interface));
            interface.input(b"[C").unwrap();
            assert!(!open(interface), "keys of their own, for no one here");
        });
    }

    /// INP-02 (Monitor supplement, #2385): a key read with an Escape, as
    /// Alt and that key are, or before its 20 ms are up, still is Escape
    /// and then that key; a resize or Ctrl+Break meanwhile neither acts for
    /// the Escape nor loses it.
    #[test]
    fn inp_02_an_escape_waits_through_a_resize_and_a_key_ends_its_wait() {
        on_a_still_clock(|interface, idle| {
            let large = |interface: &Interface| interface.device.drawer.is_large();
            for reads in [&[&b"\x1b\x10"[..]][..], &[b"\x1b", b"\x10"]] {
                interface.input(b"\x07").unwrap();
                for read in reads {
                    interface.input(read).unwrap();
                }
                assert!(!large(interface));
                assert!(interface.device.palette.is_open());
                interface.input(b"\x1b").unwrap();
                idle(interface, 20);
            }
            let size = climon2_core::protocol::TerminalSize { cols: 90, rows: 30 };
            for event in [Event::Resize(size), Event::Break] {
                interface.input(b"\x07\x1b").unwrap();
                idle(interface, 19);
                interface.handle(event).unwrap();
                assert!(large(interface), "19 ms");
                idle(interface, 1);
                assert!(!large(interface), "20 ms");
            }
        });
    }

    /// KEY-05 (pure supplement): with the small drawer focused, a session
    /// taking input gets only the keys the user sent on to it; without, any
    /// key but a command's.
    #[test]
    fn key_05_a_key_sent_on_reaches_the_session_past_the_focused_drawer() {
        let key = Key::Bytes(b"\x0c".to_vec());
        let reach = |routed: Routed| [false, true].map(|focused| for_session(&routed, focused));
        let exit = Command::Consumer(ConsumerCommand::Exit);
        assert_eq!(reach(Routed::Sent(key.clone())), [true, true]);
        assert_eq!(reach(Routed::Key(key.clone())), [true, false]);
        assert_eq!(reach(Routed::Unknown(0x1d, key, None)), [true, false]);
        assert_eq!(reach(Routed::Command(exit)), [false, false]);
        let shared = Routed::Shared(exit, Key::Escape);
        assert_eq!(reach(shared), [false, false]);
    }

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

    /// INP-01 (Monitor supplement): with Enter as the prefix, the prefix
    /// twice is Enter in a dialog, here running the palette's first entry.
    #[test]
    fn inp_01_a_doubled_prefix_is_its_key_in_a_dialog() {
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let config = b"client.escape_prefix = \"Ctrl+M\"\n";
        let mut stopping = Stopping(started_with(&home, config), runtime);
        let interface = &mut stopping.0;
        interface.input(b"\x10links\r").unwrap();
        assert!(interface.device.palette.is_open());
        interface.input(b"\r").unwrap();
        assert!(!interface.device.palette.is_open());
        assert!(interface.device.links.is_open());
        interface.collected();
        interface.show().unwrap();
    }

    /// CHR-06 (Monitor supplement, #855): a click on the band's palette
    /// hint opens the command palette; a wheel notch there, or a click on
    /// the session frame, does nothing.
    #[test]
    fn chr_06_a_click_on_the_drawers_hint_opens_the_palette() {
        use crate::screen::Spot;
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(started(&home), runtime);
        let interface = &mut stopping.0;
        // The host has taken what start-up queued, so a frame is drawn.
        interface.output = crate::host::Output::default();
        // Wide enough for the band's hint.
        let wide = climon2_core::protocol::TerminalSize {
            cols: 120,
            rows: 12,
        };
        interface.handle(super::super::Event::Resize(wide)).unwrap();
        interface.show().unwrap();
        let screen = &interface.device.screen;
        let cols = screen.overlay().width;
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
                    history_bytes: usize::MAX,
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
