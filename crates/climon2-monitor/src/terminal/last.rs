//! The last screen (#1913): a session that ends while this monitor has
//! yielded it sends its final screen and history once, before its final
//! result. It comes with no control: nothing is asked under it, no Ready
//! answers it, and it is shown only once the command's end is known, as
//! the frozen view of any session that ended. One that does not fit the
//! model's limit is dropped, and the session shows its outcome alone.
use super::Terminal;
use climon2_vt::{Geometry, Parser};

/// How far the last screen is.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) enum Last {
    #[default]
    None,
    /// Begun, and staged beside the model.
    Staged,
    /// Complete: it is the model.
    Applied,
}

impl Last {
    /// A last screen that is not complete is given up: control was
    /// revoked, or the connection ended.
    pub(super) fn abandon(&mut self) {
        if *self == Self::Staged {
            *self = Self::None;
        }
    }
}

impl Terminal {
    /// The last screen begins: it is staged at `geometry`, only while this
    /// monitor holds no control of the session and its end is not known.
    pub(super) fn last_begins(&mut self, geometry: Geometry) {
        if self.held.is_some() || self.finished.is_some() {
            return;
        }
        let staged = self.model(geometry).and_then(|model| model.stage(geometry));
        self.last = if staged.is_ok() {
            Last::Staged
        } else {
            Last::None
        };
    }

    /// Display while no control is held: bytes of the last screen begun,
    /// and nothing otherwise. Bytes the model refuses drop the last screen.
    pub(super) fn last_fed(&mut self, parser: &mut Parser, bytes: &[u8]) {
        let model = self.model.as_mut().filter(|_| self.last == Last::Staged);
        if let Some(model) = model
            && model.feed(parser, bytes).is_err()
        {
            model.discard();
            self.last = Last::None;
        }
    }

    /// The last screen begun is complete: it replaces the model whole, and
    /// supersedes a consumer's copy of the model it replaced. No Ready
    /// answers it.
    pub(super) fn last_completes(&mut self) -> Option<super::Request> {
        let model = self.model.as_mut().filter(|_| self.last == Last::Staged)?;
        if model.apply() {
            self.last = Last::Applied;
            self.cached = true;
            self.presenting.superseded();
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::super::{tests::*, *};

    fn says(terminal: &mut Terminal, presentation: Presentation) -> Option<Request> {
        terminal.present(&mut Parser::new(), presentation)
    }

    fn display(terminal: &mut Terminal, bytes: &[u8]) {
        says(terminal, Presentation::Display(bytes.to_vec()));
    }

    /// What the terminal paints, as text.
    fn painted(terminal: &Terminal) -> Option<String> {
        screen(terminal).map(|rows| rows.join("\n").trim_end().to_owned())
    }

    /// Whether a restoration of the terminal's model holds `text`.
    fn holds(terminal: &mut Terminal, text: &[u8]) -> bool {
        let restored = terminal.restoration(usize::MAX).unwrap();
        restored
            .bytes
            .windows(text.len())
            .any(|bytes| bytes == text)
    }

    /// A terminal that controlled the session, showed `live`, and yielded
    /// it: its Yield is answered.
    fn yielded() -> Terminal {
        let mut terminal = Terminal::new(LIMITS);
        let held = authority(2, 3);
        says(&mut terminal, Presentation::Yielding);
        says(&mut terminal, Presentation::Granted(held, geometry(10, 3)));
        says(&mut terminal, Presentation::Begin(held, geometry(10, 3)));
        display(&mut terminal, b"live");
        says(&mut terminal, Presentation::Complete);
        assert_eq!(terminal.leave(), Some(Request::Yield));
        says(
            &mut terminal,
            Presentation::Answered(Request::Yield, Ok(())),
        );
        terminal
    }

    /// The whole last screen, saying `bytes`.
    fn last(terminal: &mut Terminal, bytes: &[u8]) -> Option<Request> {
        says(terminal, Presentation::Last(geometry(10, 3)));
        display(terminal, bytes);
        says(terminal, Presentation::Complete)
    }

    /// CTL-09 (pure supplement): a yielded session's last screen is shown
    /// once its command's end is known, as the frozen view of any session
    /// that ended, and not before. It brings no control: no Ready answers
    /// it, nothing takes input and the session is not controlled.
    #[test]
    fn a_last_screen_is_shown_once_the_end_is_known_and_brings_no_control() {
        let mut terminal = yielded();
        assert_eq!(last(&mut terminal, b"final"), None, "no Ready");
        assert_eq!(painted(&terminal), None, "the end is not known yet");
        assert_eq!(terminal.control(), Control::NotControlling);
        assert_eq!(terminal.authority(), None);
        assert_eq!(terminal.input(), None);
        says(&mut terminal, Presentation::Final);
        assert_eq!(painted(&terminal).as_deref(), Some("final"));
        assert_eq!(terminal.control(), Control::Ended);
        assert_eq!(terminal.input(), None);
    }

    /// A last screen is the session's retained content from then on, also
    /// where the monitor never applied a restoration of the session, as
    /// after a promotion it yielded at once.
    #[test]
    fn a_last_screen_is_retained_where_no_restoration_was_applied() {
        let mut terminal = Terminal::new(LIMITS);
        says(&mut terminal, Presentation::Yielding);
        let granted = Presentation::Granted(authority(2, 3), geometry(10, 3));
        says(&mut terminal, granted);
        assert_eq!(terminal.leave(), Some(Request::Yield));
        says(
            &mut terminal,
            Presentation::Answered(Request::Yield, Ok(())),
        );
        assert!(terminal.retained().is_none());
        last(&mut terminal, b"final");
        assert!(terminal.retained().is_some());
    }

    /// CTL-09 (pure supplement): with no last screen, or one that is not
    /// complete when the end is known, the session shows no content.
    /// Display that no last screen began is not content either.
    #[test]
    fn without_a_complete_last_screen_an_ended_session_shows_no_content() {
        let mut none = yielded();
        display(&mut none, b"stray");
        says(&mut none, Presentation::Complete);
        says(&mut none, Presentation::Final);
        assert_eq!(painted(&none), None);

        let mut partial = yielded();
        says(&mut partial, Presentation::Last(geometry(10, 3)));
        display(&mut partial, b"half");
        says(&mut partial, Presentation::Final);
        assert_eq!(painted(&partial), None);
        says(&mut partial, Presentation::Complete);
        assert_eq!(painted(&partial), None, "nothing follows the end");
    }

    /// #1913: a last screen is taken only while no control is held and the
    /// end is not known. A terminal in control keeps its live view, and
    /// one whose command ended keeps its frozen one.
    #[test]
    fn a_last_screen_is_taken_only_without_control_and_before_the_end() {
        let mut controlling = Terminal::new(LIMITS);
        let held = authority(2, 3);
        says(
            &mut controlling,
            Presentation::Granted(held, geometry(10, 3)),
        );
        says(&mut controlling, Presentation::Begin(held, geometry(10, 3)));
        display(&mut controlling, b"live");
        says(&mut controlling, Presentation::Complete);
        says(&mut controlling, Presentation::Last(geometry(10, 3)));
        display(&mut controlling, b"\r\nmore");
        assert_eq!(painted(&controlling).as_deref(), Some("live\nmore"));

        says(&mut controlling, Presentation::Final);
        assert_eq!(last(&mut controlling, b"\x1b[2Jlate"), None);
        assert_eq!(painted(&controlling).as_deref(), Some("live\nmore"));
    }

    /// #1913: a last screen cut short by the end of the connection is
    /// abandoned: its bytes never become the model, a complete that
    /// follows applies nothing, and Display that follows is not content.
    #[test]
    fn a_last_screen_cut_short_is_abandoned() {
        let mut ended = yielded();
        says(&mut ended, Presentation::Last(geometry(10, 3)));
        display(&mut ended, b"half");
        says(&mut ended, Presentation::Ended);
        display(&mut ended, b"stray");
        says(&mut ended, Presentation::Complete);
        says(&mut ended, Presentation::Final);
        assert_eq!(painted(&ended), None);
        assert!(holds(&mut ended, b"live"), "the model is as it was");
        assert!(!holds(&mut ended, b"half"));
        assert!(!holds(&mut ended, b"stray"));
    }

    /// #1913 and LIM-03 (pure supplement): a last screen over the model's
    /// limit is dropped. The session shows its outcome alone, no error is
    /// shown and its client is not dropped for it.
    #[test]
    fn a_last_screen_over_the_models_limit_is_dropped_without_an_error() {
        let tight = Limits {
            bytes: 1,
            history_rows: 1000,
            history_bytes: usize::MAX,
        };
        let mut terminal = Terminal::new(tight);
        assert_eq!(last(&mut terminal, b"final"), None);
        says(&mut terminal, Presentation::Final);
        assert_eq!(painted(&terminal), None);
        assert_eq!(terminal.error(), None);
        assert_eq!(terminal.take_rejection(), None);
    }

    /// #1913 and #1317: a complete last screen replaces the model, so a
    /// consumer's copy of the model it replaced is superseded, once; the
    /// next restoration is of the last screen.
    #[test]
    fn a_last_screen_supersedes_a_consumers_copy() {
        let mut terminal = yielded();
        terminal.restoration(usize::MAX).unwrap();
        says(&mut terminal, Presentation::Last(geometry(10, 3)));
        display(&mut terminal, b"final");
        assert_eq!(terminal.take_live(), None, "its bytes are not offered");
        says(&mut terminal, Presentation::Complete);
        assert_eq!(terminal.take_live(), Some(Live::Superseded));
        says(&mut terminal, Presentation::Final);
        assert_eq!(terminal.take_live(), None);
        assert!(holds(&mut terminal, b"final"));
    }
}
