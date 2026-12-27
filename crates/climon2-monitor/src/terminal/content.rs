//! What a session terminal's model holds: its views, its history and the
//! memory they take.
use super::{Control, Opening, Terminal};
use climon2_vt::{Geometry, Model, Rejected, view::View};

impl Terminal {
    /// Scrolls the model's normal-screen view `rows` back into its history,
    /// forward when negative (#112).
    pub(crate) fn scroll(&mut self, rows: isize) {
        if let Some(model) = self.model.as_mut() {
            model.scroll(rows);
        }
    }

    /// Returns the model's view to the live screen: application input
    /// went to the session (#112).
    pub(crate) fn return_live(&mut self) {
        if let Some(model) = self.model.as_mut() {
            model.return_live();
        }
    }

    /// The model's geometry, once it has one.
    pub(crate) fn geometry(&self) -> Option<Geometry> {
        self.model.as_ref().map(Model::geometry)
    }

    /// What to paint: the live model while control is held and a restoration
    /// was applied in this period (the last coherent frame while a newer one
    /// is staged), or the view frozen at the command's end if it was live
    /// then. A cache from an earlier period is never shown.
    pub(crate) fn view(&self) -> Option<View<'_>> {
        let live = self.held.is_some_and(|held| held.live);
        let shown = self.finished.unwrap_or(live);
        self.model.as_ref().filter(|_| shown).map(Model::view)
    }

    /// The allocation the model holds, any staged restoration included
    /// (#119).
    pub(crate) fn footprint(&self) -> usize {
        self.model.as_ref().map_or(0, Model::footprint)
    }

    /// What the model holds beyond its current model's mandatory allocation:
    /// its history, with any staged restoration and cell extras, which the
    /// history budgets bound (#119).
    pub(crate) fn history_bytes(&self) -> usize {
        self.model.as_ref().map_or(0, |model| {
            let rows = self.limits.history_rows;
            let base = Model::mandatory(model.geometry(), rows).current_model;
            model.footprint().saturating_sub(base)
        })
    }

    /// Whether the monitor holds control on this connection that it would
    /// take back on the next one: control held or being restored, unless
    /// the monitor dropped this connection's client itself, for an update
    /// the model refused (#119).
    pub(crate) fn takes_back(&self) -> bool {
        !self.dropped && matches!(self.control(), Control::Restoring | Control::Controlling)
    }

    /// Gives up the model's oldest history chunk, never the one holding its
    /// newest page: false once nothing more can go (#119).
    pub(crate) fn shorten(&mut self) -> bool {
        self.model.as_mut().is_some_and(Model::shorten_history)
    }

    /// An update the model refused is shown as the error, and the
    /// session's client is to be dropped for it.
    pub(super) fn rejected(&mut self, fed: Result<(), Rejected>) {
        if let Err(rejected) = fed {
            let why = format!(
                "terminal model over its limit: {} bytes needed, {} allowed",
                rejected.needed, rejected.limit
            );
            if !self.dropped {
                self.rejection = Some(why.clone());
            }
            self.dropped = true;
            self.opening = Opening::Withheld;
            self.error = Some(why.into());
        }
    }

    /// Why the model refused an update since the last call, if it did: the
    /// monitor drops the session's client, which is retried passively, and
    /// keeps the model's last safe content read-only (#119).
    pub(crate) fn take_rejection(&mut self) -> Option<String> {
        self.rejection.take()
    }

    /// The retained cache, for read-only inspection once the session is no
    /// longer connected (#116): what the last applied restoration and the
    /// output after it left, from any generation; none before one applied.
    pub(crate) fn retained(&self) -> Option<View<'_>> {
        self.model.as_ref().filter(|_| self.cached).map(Model::view)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{tests::*, *};

    /// LIM-03 (pure supplement): a restoration the model's limit refuses
    /// is shown as an error and sends no Ready; neither does output the
    /// limit refuses.
    #[test]
    fn a_restoration_over_the_model_limit_is_an_error_without_ready() {
        let mut parser = Parser::new();
        let tight = Limits {
            bytes: 1,
            history_rows: 1000,
            history_bytes: usize::MAX,
        };
        let held = authority(2, 3);
        let mut terminal = Terminal::new(tight);
        terminal.present(&mut parser, Presentation::Granted(held, geometry(10, 3)));
        terminal.present(&mut parser, Presentation::Begin(held, geometry(10, 3)));
        assert!(
            terminal
                .error()
                .unwrap()
                .starts_with("terminal model over its limit")
        );
        assert_eq!(terminal.present(&mut parser, Presentation::Complete), None);
        assert!(terminal.view().is_none());
        assert_eq!(
            terminal.take_rejection().as_deref(),
            terminal.error(),
            "the refused restoration drops the client"
        );
        assert_eq!(terminal.take_rejection(), None);
    }

    /// LIM-03 (pure supplement, rejected updates): output the model's limit
    /// refuses drops the session's client once, with the error it shows, and
    /// keeps the last safe content as the read-only cache once control ends;
    /// nothing after the refusal reaches it. Output within the limit drops
    /// nothing.
    #[test]
    fn refused_output_drops_the_client_once_and_keeps_the_last_safe_cache() {
        let mut parser = Parser::new();
        let mandatory = Model::mandatory(geometry(10, 3), 1000);
        // Room for the blank model and the restoration staged beside it,
        // and 40,000 bytes more; once applied, the restored model alone
        // leaves under 80,000 bytes free: one combining mark fits, 10,000
        // (16 bytes each kept, and 72 at most while each is added) do not.
        let limits = Limits {
            bytes: 2 * mandatory.current_model + 40_000,
            history_rows: 1000,
            history_bytes: usize::MAX,
        };
        let held = authority(2, 3);
        let mut terminal = Terminal::new(limits);
        terminal.present(&mut parser, Presentation::Granted(held, geometry(10, 3)));
        terminal.present(&mut parser, Presentation::Begin(held, geometry(10, 3)));
        terminal.present(&mut parser, Presentation::Display(b"safe".to_vec()));
        terminal.present(&mut parser, Presentation::Complete);
        terminal.present(&mut parser, Presentation::Display("e\u{301}".into()));
        assert_eq!(terminal.take_rejection(), None);
        assert_eq!(terminal.error(), None);
        let marks = "\u{301}".repeat(10_000);
        terminal.present(&mut parser, Presentation::Display(marks.into()));
        let why = terminal.take_rejection().expect("the client is dropped");
        assert!(!terminal.takes_back(), "a dropped client is not taken back");
        assert!(why.starts_with("terminal model over its limit: "), "{why}");
        assert_eq!(terminal.error(), Some(why.as_str()));
        assert_eq!(terminal.take_rejection(), None);
        // What the dropped connection still delivers is refused, and drops
        // its session's next client no more.
        terminal.present(&mut parser, Presentation::Display(b"\r\nlater".to_vec()));
        assert_eq!(terminal.take_rejection(), None);
        terminal.present(&mut parser, Presentation::Ended);
        let cached = terminal.retained().expect("the cache is retained");
        assert_eq!(row_text(&cached, 0), "safee");
        assert_eq!(row_text(&cached, 1), "", "nothing after the refusal");
        // The next connection's refusal, here of its restoration beside the
        // full cache, drops its client again.
        let held = authority(3, 4);
        terminal.present(&mut parser, Presentation::Granted(held, geometry(10, 3)));
        terminal.present(&mut parser, Presentation::Begin(held, geometry(10, 3)));
        terminal.present(&mut parser, Presentation::Complete);
        let marks = "\u{301}".repeat(10_000);
        terminal.present(
            &mut parser,
            Presentation::Display(format!("e{marks}").into()),
        );
        assert!(terminal.take_rejection().is_some());
    }

    /// LIM-03 (pure supplement, bounded history): a terminal's footprint is
    /// its model's, and its history bytes what the model holds beyond its
    /// current model; shortening gives up history a chunk at a time, oldest
    /// first, never the chunk holding the newest page, and the view shows
    /// the truncation. A terminal without a model holds nothing and has
    /// nothing to give up.
    #[test]
    fn history_is_shortened_a_chunk_at_a_time_down_to_its_newest_page() {
        let mut blank = Terminal::new(LIMITS);
        assert_eq!((blank.footprint(), blank.history_bytes()), (0, 0));
        assert!(!blank.shorten());
        let lines: String = (1..=2500).map(|line| format!("{line}\r\n")).collect();
        let mut parser = Parser::new();
        let mut terminal = Terminal::new(Limits {
            bytes: 64 << 20,
            history_rows: 3000,
            history_bytes: usize::MAX,
        });
        let held = authority(2, 3);
        terminal.present(&mut parser, Presentation::Granted(held, geometry(10, 3)));
        terminal.present(&mut parser, Presentation::Begin(held, geometry(10, 3)));
        terminal.present(&mut parser, Presentation::Display(lines.into()));
        terminal.present(&mut parser, Presentation::Complete);
        let mandatory = Model::mandatory(geometry(10, 3), 3000);
        let full = terminal.history_bytes();
        assert_eq!(full, terminal.footprint() - mandatory.current_model);
        assert!(full > 2 * mandatory.recent_page, "{full}");
        assert!(terminal.shorten());
        assert!(terminal.history_bytes() < full);
        while terminal.shorten() {}
        assert!(terminal.history_bytes() >= mandatory.recent_page);
        let view = terminal.view().unwrap();
        assert_eq!(row_text(&view, 1), "2500");
    }

    /// TRM-05 (pure supplement): the wheel scrolls the model's history and
    /// application input returns it live; a terminal with no model yet has
    /// nothing to scroll.
    #[test]
    fn the_view_scrolls_into_history_and_input_returns_it_live() {
        let mut terminal = restored(b"a\r\nb\r\nc\r\nd\r\ne");
        let scrolled = |terminal: &Terminal| terminal.view().map(|view| view.scrolled());
        assert_eq!(scrolled(&terminal), Some(0));
        terminal.scroll(2);
        assert_eq!(scrolled(&terminal), Some(2));
        terminal.scroll(-1);
        assert_eq!(scrolled(&terminal), Some(1));
        terminal.return_live();
        assert_eq!(scrolled(&terminal), Some(0));

        let mut blank = Terminal::new(LIMITS);
        blank.scroll(1);
        blank.return_live();
        assert_eq!(blank.geometry(), None);
    }
}
