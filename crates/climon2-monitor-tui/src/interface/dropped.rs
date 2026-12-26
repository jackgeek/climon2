//! What a key that goes nowhere shows (#1503;
//! docs/for-humans/behaviour/monitor/keys.md, "Dropped keys"): a key meant
//! for the session flashes the reason already on screen for one beat, and
//! the prefix then a key bound to nothing is a notice. Neither keeps the
//! key.
use super::*;
use climon2_monitor::command::Key as Named;
use library::toast::Kind;

/// The flash of a dropped key: one beat at a time.
#[derive(Debug)]
pub(super) struct Flash {
    /// `tui.animation_ms.key_dropped`; none turns the flash off.
    beat: Duration,
    /// When the flash on screen began, until a frame is drawn without it.
    began: Option<Instant>,
}

impl Flash {
    pub(super) fn new(beat: Duration) -> Self {
        Self { beat, began: None }
    }

    /// A key was dropped at `now`: a flash begins, unless one is on screen
    /// still, which the key neither restarts nor lengthens. One whose beat
    /// is over is on screen until a frame shows without it, so a held key
    /// blinks.
    fn dropped(&mut self, now: Instant) {
        self.began.get_or_insert(now);
    }

    /// Whether the frame drawn at `now` shows the flash; once the beat is
    /// over, it has gone.
    pub(super) fn shows(&mut self, now: Instant) -> bool {
        let beat = self.beat;
        self.began = self
            .began
            .filter(|began| now.saturating_duration_since(*began) < beat);
        self.began.is_some()
    }
}

/// Keys the registry has no name for, or names by the control key that
/// sends the same byte.
const PLAIN: [(&[u8], &str); 3] = [(b"\r", "Enter"), (b" ", "Space"), (b"\x7f", "Backspace")];

/// What a notice calls `key`: `named`, the registry's name, unless the key
/// has a plainer one; a key with neither is never shown as it was sent.
fn spelled(key: &Key, named: Option<Named>) -> String {
    let plain = match key {
        Key::Escape => Some("Esc"),
        Key::Bytes(bytes) => (PLAIN.iter())
            .find(|(sent, _)| sent == bytes)
            .map(|(_, name)| *name),
        _ => None,
    };
    let plain = plain.map(str::to_owned);
    plain
        .or_else(|| named.map(|named| named.to_string()))
        .unwrap_or_else(|| "that key".to_owned())
}

/// Whether `input`, with nothing open over a session that takes none, is a
/// key that goes nowhere: one that runs no `command`.
fn drops(input: &Routed, command: Option<Command>) -> bool {
    matches!(input, Routed::Key(_)) && command.is_none()
}

impl Interface {
    /// A key with nothing open over the session, which takes no input: the
    /// take-control key takes control where it can act; any other goes
    /// nowhere, and flashes why.
    pub(super) fn session_key(&mut self, input: &Routed) -> Option<Ending> {
        let context = self.now();
        let command = self.take_control_command(input);
        let command = command.filter(|command| self.runnable(*command, &context));
        if drops(input, command) {
            self.flash.dropped(self.clock.now());
        }
        self.run(command?, &context)
    }

    /// A paste that begins with nothing open over the session flashes as
    /// one key does, unless the session takes it: then it ends the text
    /// selection, as a key that reaches the session does (#1506).
    pub(super) fn pasted(&mut self) {
        if self.taking().is_none() {
            self.flash.dropped(self.clock.now());
        } else {
            self.selecting.end();
        }
    }

    /// The prefix, then `key`, which is bound to nothing and `named` so,
    /// while no session takes them: a notice, in place of the flash.
    pub(super) fn unbound(&mut self, key: &Key, named: Option<Named>) {
        let (prefix, key) = (self.keymap.prefix(), spelled(key, named));
        self.notice(Kind::Notice, format!("No command on {prefix} then {key}"));
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{Runtime, Still, Stopping, started_with};
    use super::*;

    const fn ms(ms: u64) -> Duration {
        Duration::from_millis(ms)
    }

    /// INP-06 (pure supplement): a flash lasts its beat, 350 ms by default,
    /// and one shows at a time: a key during it neither restarts nor
    /// lengthens it, and one pressed as it ends begins the next only once a
    /// frame has shown without it.
    #[test]
    fn inp_06_a_dropped_key_flashes_for_one_beat_at_a_time() {
        let start = climon2_platform::clock::epoch();
        let mut flash = Flash::new(ms(350));
        assert!(!flash.shows(start));
        flash.dropped(start);
        assert!(flash.shows(start));
        flash.dropped(start + ms(200));
        assert!(flash.shows(start + ms(349)));
        flash.dropped(start + ms(350));
        assert!(
            !flash.shows(start + ms(350)),
            "neither restarted nor longer"
        );
        assert!(!flash.shows(start + ms(351)));
        flash.dropped(start + ms(360));
        assert!(flash.shows(start + ms(709)));
        assert!(!flash.shows(start + ms(710)));
        let mut off = Flash::new(Duration::ZERO);
        off.dropped(start);
        assert!(!off.shows(start), "0 turns it off");
    }

    /// INP-06 (pure supplement): the notice names a key as the registry
    /// does, a key kitty told apart included, or by its plainer name; one
    /// with no name is never shown as it was sent.
    #[test]
    fn inp_06_the_notice_names_the_key() {
        let legacy = |bytes: &[u8]| {
            let key = Key::Bytes(bytes.to_vec());
            spelled(&key, keys::decode(&key))
        };
        assert_eq!(legacy(b"x"), "X");
        assert_eq!(legacy(b"J"), "Shift+J");
        assert_eq!(legacy(b"\x02"), "Ctrl+B");
        assert_eq!(legacy(b"\r"), "Enter");
        assert_eq!(legacy(b"\t"), "Tab");
        assert_eq!(legacy(b" "), "Space");
        assert_eq!(legacy(b"\x7f"), "Backspace");
        assert_eq!(legacy(b"\x1b[15~"), "that key");
        assert_eq!(spelled(&Key::Keypad(b'p'), None), "that key");
        assert_eq!(spelled(&Key::Escape, keys::decode(&Key::Escape)), "Esc");
        let kitty = Named::parse("Ctrl+Shift+B").ok();
        let sent = Key::Bytes(vec![2]);
        assert_eq!(spelled(&sent, kitty), "Ctrl+Shift+B");
    }

    /// An interface at `rows` rows on an empty home with the settings
    /// `config` and no key hints, so no toast waits, its clock still, and
    /// what stops it.
    fn quiet(config: &str, rows: u16) -> (tempfile::TempDir, Stopping, std::sync::Arc<Still>) {
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let config = format!("[tui]\nshow_key_hints = false\nanimations = false\n{config}");
        let mut stopping = Stopping(started_with(&home, config.as_bytes()), runtime);
        let interface = &mut stopping.0;
        let clock = std::sync::Arc::new(Still::at(climon2_platform::clock::epoch()));
        interface.clock = clock.clone();
        let size = TerminalSize { cols: 60, rows };
        interface.handle(Event::Resize(size)).unwrap();
        (directory, stopping, clock)
    }

    /// Whether `interface`'s next frame shows a flash.
    fn flashes(interface: &mut Interface) -> bool {
        interface.flash.shows(interface.clock.now())
    }

    /// What the toasts waiting to show say.
    fn said(interface: &Interface) -> Vec<(Kind, String)> {
        let toasts = interface.monitor.toasts().waiting();
        toasts
            .map(|toast| (toast.kind, toast.label.clone()))
            .collect()
    }

    /// INP-06, TRM-04 and SET-01 (Monitor supplement): with nothing open
    /// and no session taking input, a key, a paste and the take-control
    /// key, which can act on nothing here, each flash for
    /// `tui.animation_ms.key_dropped`, animations off included, with no
    /// notice and no bell; a paste is one key however many reads bring it,
    /// and a mouse report is none; 0 turns the flash off.
    #[test]
    fn inp_06_a_key_or_a_paste_no_session_takes_flashes() {
        let (_home, mut stopping, clock) = quiet("", 3);
        let interface = &mut stopping.0;
        interface.input(b"\x1b[<0;1;1M").unwrap();
        assert!(!flashes(interface), "a mouse report");
        for (key, read) in [("u", &b"u"[..]), ("t", b"t"), ("paste", b"\x1b[200~one")] {
            interface.output = Output::default();
            interface.input(read).unwrap();
            assert!(flashes(interface), "{key}");
            clock.moved(ms(349));
            assert!(flashes(interface), "{key} for 350 ms");
            clock.moved(ms(1));
            assert!(!flashes(interface), "{key} no longer");
            assert_eq!(interface.output.pending(), b"", "{key} rings no bell");
        }
        interface.input(b"two\x1b[201~").unwrap();
        assert!(!flashes(interface), "the rest of the paste");
        assert_eq!(said(interface), []);
        drop(stopping);
        let (_home, mut stopping, _) = quiet("[tui.animation_ms]\nkey_dropped = 0\n", 3);
        stopping.0.input(b"u").unwrap();
        assert!(!flashes(&mut stopping.0), "off");
    }

    /// INP-07 (Monitor supplement, #2295): with no session taking input,
    /// Ctrl+Break, from the console's event or a kitty host's key, does
    /// nothing: no flash, notice or bell, and the monitor goes on.
    #[test]
    fn inp_07_ctrl_break_no_session_takes_does_nothing() {
        let (_home, mut stopping, _) = quiet("", 12);
        let interface = &mut stopping.0;
        interface.router.enhance();
        interface.output = Output::default();
        for event in [Event::Break, Event::Input(b"\x1b[3;5u")] {
            assert_eq!(interface.handle(event).unwrap(), None);
            assert!(!flashes(interface));
            assert_eq!(said(interface), []);
            assert_eq!(interface.output.pending(), b"");
        }
    }

    /// INP-06 and INP-01 (Monitor supplement): the prefix then an unbound
    /// key, with no session to take them, is one notice however often it
    /// is pressed, in place of the flash, with nothing open, on a kitty
    /// host, and while the drawer or a dialog has the keys, whose own keys
    /// and pastes never flash.
    #[test]
    fn inp_06_the_prefix_then_an_unbound_key_says_so_without_a_flash() {
        let notice = |key: &str| (Kind::Notice, format!("No command on Ctrl+5 then {key}"));
        let (_home, mut stopping, _) = quiet("", 12);
        let interface = &mut stopping.0;
        interface.input(b"\x1dv\x1dv").unwrap();
        assert_eq!(said(interface), [notice("V")]);
        // The rest of a key whose Escape a session took before it stopped
        // taking input.
        let rest = Routed::Rest(Key::Cursor(b'A'));
        assert_eq!(interface.unencoded(rest).unwrap(), None);
        assert!(!flashes(interface));
        interface.input(b"\x10ab\x1dv\x1dW").unwrap();
        assert!(interface.device.palette.is_open());
        assert_eq!(said(interface), [notice("V"), notice("Shift+W")]);
        assert!(!flashes(interface));
        drop(stopping);
        let (_home, mut stopping, _) = quiet("", 12);
        let interface = &mut stopping.0;
        interface.input(b"\x13").unwrap();
        assert!(interface.device.drawer.is_focused());
        interface.input(b"u\x1b[200~one\x1b[201~\x1dv").unwrap();
        assert_eq!(said(interface), [notice("V")]);
        assert!(!flashes(interface));
        interface.router.enhance();
        interface.input(b"\x1b[93;5u\x1b[98;6u").unwrap();
        assert_eq!(said(interface)[1..], [notice("Ctrl+Shift+B")]);
    }

    /// INP-06 (pure supplement): a key flashes unless it takes control;
    /// anything but a key never does.
    #[test]
    fn inp_06_a_key_that_takes_control_does_not_flash() {
        let key = Routed::Key(Key::Escape);
        let take = Command::Library(LibraryCommand::TakeControl);
        assert!(drops(&key, None));
        assert!(!drops(&key, Some(take)));
        assert!(!drops(&Routed::Focus(true), None));
    }
}
