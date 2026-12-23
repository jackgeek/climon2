//! Text selection in the session (#1505, #1507; text-selection.md): a
//! press and its drag select, and a right-click or the Copy selection
//! command copies. A program that takes mouse reports keeps every press;
//! nothing here is sent to a session, and the host's clipboard is written
//! only when the user asks for a text selection's copy, by either.
use super::*;
use selection::{Copy, Lines, Selecting};

impl Interface {
    /// A report in the area of the session taking input, in `modes`, that
    /// is no wheel notch: the text selection's when it owns it, `within` a
    /// gesture or not, and otherwise the session's program's, as its modes
    /// ask.
    pub(super) fn pointed(
        &mut self,
        (mouse, cell): (Mouse, mouse::Cell),
        (modes, within): (&Modes, bool),
        typed: &mut Vec<u8>,
    ) {
        let off = modes.mouse_reporting == MouseReporting::Off;
        if self.selecting.owns(mouse, within, off) {
            let copy = self.stroke(mouse, cell);
            self.finish(copy);
        } else {
            mouse::encode(mouse, cell, modes, typed);
        }
    }

    /// Gives the text selection its report at `cell` of the selected
    /// session's view, and returns the copy it asks for, if any.
    fn stroke(&mut self, mouse: Mouse, cell: mouse::Cell) -> Option<Copy> {
        self.selected(|selecting, on| selecting.report(mouse, cell, on))
    }

    /// What `act` asks of the text selection, on the selected session and
    /// the lines its view shows now; nothing while no session shows one.
    fn selected(
        &mut self,
        act: impl FnOnce(&mut Selection, On<'_>) -> Option<Copy>,
    ) -> Option<Copy> {
        let rows = self.monitor.rows();
        let session = self.monitor.session(&rows)?;
        let lines = Lines::of(session.canvas.view()?);
        act(&mut self.selecting, (session.id, &lines))
    }

    /// Whether the selected session has a text selection, which is when
    /// Copy selection can run. Snapshot mode (#1508) is to make the command
    /// available with none: the library's `copyable` rule and its
    /// `Context` are where that goes.
    pub(super) fn text_selected(&self) -> bool {
        self.selecting.shown(self.monitor.selected()).is_some()
    }

    /// The Copy selection command (#1507): what a right-click on the text
    /// selection does, by the same path. The text selection ends, and its
    /// copy, as the selected session shows it now, is written or refused
    /// with the same notice. It asks the library for no action and sends the
    /// session nothing. In Snapshot mode (#1508) the command is to copy
    /// the whole screen while nothing is selected; that copy starts here.
    pub(super) fn copy_selection(&mut self) {
        let copy = self.selected(|selecting, (home, lines)| selecting.copy(home, lines));
        self.finish(copy);
    }

    /// Writes a copy the user asked for, by a right-click or by the Copy
    /// selection command, to the host, as one
    /// clipboard write, and the notice says it was sent; one too large is
    /// not written, and the notice says that. The write is queued whole,
    /// and never dropped for a host that has yet to take its output.
    pub(super) fn finish(&mut self, copy: Option<Copy>) {
        let now = self.clock.now();
        match copy {
            Some(Copy::Text(text)) => {
                self.output.queue(&crate::clipboard::write(text.as_bytes()));
                self.monitor.notify(now, crate::clipboard::SENT);
            }
            Some(Copy::TooLarge) => self.monitor.notify(now, selection::TOO_LARGE),
            None => {}
        }
    }
}

/// The text selection, each session's by its place.
type Selection = Selecting<library::SessionAt>;
/// The session a report or a copy is on, and the lines it shows.
type On<'a> = (&'a library::SessionAt, &'a Lines<'a>);

#[cfg(test)]
mod tests {
    use super::super::tests::{Runtime, STILL, Still, Stopping, started_with};
    use super::{Copy, Mouse};
    use crate::mouse::Cell;
    use climon2_monitor::Clock;
    use std::time::Duration;

    /// INP-05 (Monitor supplement, #1505): a press in the session's area
    /// goes to a program that takes mouse reports, at its cell and with
    /// what was held, and to none that does not; what follows the press goes
    /// the same way.
    #[test]
    fn inp_05_a_press_reaches_only_a_program_that_takes_mouse_reports() {
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(started_with(&home, STILL), runtime);
        let interface = &mut stopping.0;
        let modes = |bytes: &[u8]| crate::selection::tests::model(9, 2, bytes).view().modes();
        let (taking, plain) = (modes(b"\x1b[?1002h\x1b[?1006h"), modes(b""));
        let cell = Cell { column: 3, row: 2 };
        let report = |code, released| Mouse {
            code,
            column: 9,
            row: 9,
            released,
        };
        let mut sent = |code, released, modes| {
            let mut typed = Vec::new();
            interface.pointed((report(code, released), cell), (modes, true), &mut typed);
            String::from_utf8(typed).unwrap()
        };
        for held in [0, 12] {
            let said = |code: u16, last: char| format!("\x1b[<{code};3;2{last}");
            assert_eq!(sent(held, false, &taking), said(held, 'M'));
            assert_eq!(sent(held + 32, false, &taking), said(held + 32, 'M'));
            assert_eq!(sent(held, true, &taking), said(held, 'm'));
            assert_eq!(sent(held + 2, false, &taking), said(held + 2, 'M'));
            assert_eq!(sent(held, false, &plain), "");
            assert_eq!(sent(held + 32, false, &plain), "");
            assert_eq!(sent(held, true, &plain), "");
            assert_eq!(sent(held + 2, false, &plain), "");
        }
    }

    /// CLP-04 (Monitor supplement, #1507): this interface offers Copy
    /// selection, and without a text selection on the selected session the
    /// command is unavailable with `No text selected`: its key writes
    /// nothing to the host and says nothing. A
    /// text selection left on a session that is not the selected one does
    /// not make it available, and a run told there is one, as from a
    /// palette opened before it ended, still writes and says nothing.
    #[test]
    fn clp_04_copy_selection_does_nothing_without_a_text_selection() {
        use climon2_monitor::command::{Command, ConsumerCommand, Context, Unavailable};
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(started_with(&home, STILL), runtime);
        let interface = &mut stopping.0;
        let clock = std::sync::Arc::new(Still::at(climon2_platform::clock::epoch()));
        interface.clock = clock.clone();
        let copy = Command::Consumer(ConsumerCommand::CopySelection);
        assert!(crate::keys::offered(copy));
        let before = interface.output.pending().to_vec();
        let unavailable = |interface: &mut super::Interface| {
            let now = interface.now();
            assert!(!now.text_selected);
            let refused = interface.monitor.available(copy, &now);
            assert_eq!(refused, Err(Unavailable::NoTextSelected));
            assert_eq!(interface.command(copy), None);
            let told = Context {
                text_selected: true,
                ..now
            };
            assert_eq!(interface.run(copy, &told), None);
            assert_eq!(interface.output.pending(), before);
            assert_eq!(interface.monitor.notice(clock.now()), None);
        };
        unavailable(interface);

        let elsewhere = climon2_monitor::SessionAt::local(
            "00000000-0000-4000-8000-000000000001".parse().unwrap(),
        );
        let model = crate::selection::tests::model(9, 2, b"one two");
        let view = model.view();
        let on = (&elsewhere, &super::Lines::of(&view));
        let report = |code, released| Mouse {
            code,
            column: 1,
            row: 1,
            released,
        };
        let cell = |column| Cell { column, row: 1 };
        let selecting = &mut interface.selecting;
        selecting.report(report(0, false), cell(1), on);
        selecting.report(report(32, false), cell(3), on);
        selecting.report(report(0, true), cell(3), on);
        assert!(selecting.shown(Some(&elsewhere)).is_some());
        unavailable(interface);
        let kept = interface.selecting.shown(Some(&elsewhere));
        assert!(kept.is_some(), "no session shows it, so nothing ended it");
    }

    /// CLP-04 (Monitor supplement, #1505): a copy is one OSC 52 write of
    /// its text, ended by BEL, after what the host already waits for, and
    /// the notice says it was sent for 3 seconds; a copy too large writes
    /// nothing and the notice says why; no copy writes and says nothing.
    #[test]
    fn clp_04_a_copy_is_one_clipboard_write_and_a_notice() {
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(started_with(&home, STILL), runtime);
        let interface = &mut stopping.0;
        let clock = std::sync::Arc::new(Still::at(climon2_platform::clock::epoch()));
        interface.clock = clock.clone();
        let before = interface.output.pending().to_vec();
        assert!(!before.is_empty(), "the host has yet to take its output");
        interface.finish(None);
        assert_eq!(interface.output.pending(), before);
        assert_eq!(interface.monitor.notice(clock.now()), None);
        interface.finish(Some(Copy::TooLarge));
        assert_eq!(interface.output.pending(), before);
        let too_large = Some("Selection too large to copy (over 64 KiB)");
        assert_eq!(interface.monitor.notice(clock.now()), too_large);
        interface.finish(Some(Copy::Text("h\u{e9}llo\n".to_owned())));
        let written = [&before[..], b"\x1b]52;c;aMOpbGxvCg==\x07"].concat();
        assert_eq!(interface.output.pending(), written);
        let sent = Some("Sent to your terminal's clipboard");
        assert_eq!(interface.monitor.notice(clock.now()), sent);
        clock.moved(Duration::from_millis(2_999));
        assert_eq!(interface.monitor.notice(clock.now()), sent);
        clock.moved(Duration::from_millis(1));
        assert_eq!(interface.monitor.notice(clock.now()), None);
        assert_eq!(interface.output.pending(), written);
    }
}
