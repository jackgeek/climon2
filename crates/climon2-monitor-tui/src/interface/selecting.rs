//! Text selection in the session (#1505; text-selection.md): a press and
//! its drag select, and a right-click copies. A program that takes mouse
//! reports keeps every press; nothing here is sent to a session, and the
//! host's clipboard is written only for a right-click on a text selection.
use super::*;
use selection::Copy;

impl Interface {
    /// A report in the area of the session `taking` input that is no wheel
    /// notch: the text selection's when it owns it, `within` a gesture or
    /// not, and otherwise the session's program's, as its modes ask.
    pub(super) fn pointed(
        &mut self,
        (mouse, cell): (Mouse, mouse::Cell),
        (taking, within): (&library::Taking, bool),
        typed: &mut Vec<u8>,
    ) {
        let off = taking.modes.mouse_reporting == MouseReporting::Off;
        if self.selecting.owns(mouse, within, off) {
            let copy = self.stroke(mouse, cell);
            self.finish(copy);
        } else {
            mouse::encode(mouse, cell, &taking.modes, typed);
        }
    }

    /// Gives the text selection its report at `cell` of the selected
    /// session's view, and returns the copy it asks for, if any.
    fn stroke(&mut self, mouse: Mouse, cell: mouse::Cell) -> Option<Copy> {
        let rows = self.monitor.rows();
        let home = self.monitor.selected()?;
        let session = self.monitor.session(&rows)?;
        let lines = selection::Lines::of(session.canvas.view()?);
        self.selecting.report(mouse, cell, (home, &lines))
    }

    /// Writes a copy the user's right-click asked for to the host, as one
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

#[cfg(test)]
mod tests {
    use super::super::tests::{Runtime, STILL, Still, Stopping, started_with};
    use super::Copy;
    use climon2_monitor::Clock;
    use std::time::Duration;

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
