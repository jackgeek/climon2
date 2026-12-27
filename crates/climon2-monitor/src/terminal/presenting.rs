//! A restoration on demand, then the live presentation from that point
//! (#1317, ADR 0012): a consumer asks for a restoration of a session's
//! model and keeps its own copy of the model by feeding it the canonical
//! presentation bytes the model takes after it. Nothing is lost or repeated
//! at the join, and nothing of the bytes is kept once delivered.
use super::Terminal;

/// Bytes that redraw a session's model in a fresh terminal of exactly
/// `cols` by `rows`: its screen, both cursors and every mode, then as much
/// of its history as the budget leaves room for, newest row first.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Restoration {
    pub cols: u16,
    pub rows: u16,
    pub bytes: Vec<u8>,
    /// Older history than the bytes hold exists, or existed: the budget
    /// left it out, or the model had already given it up.
    pub older_omitted: bool,
}

/// Why no restoration was made.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Unrestored {
    /// The session's canvas shows no terminal content.
    Nothing,
    /// The screen alone, with its cursors and modes, needs `needed` bytes,
    /// more than the `budget` asked for.
    TooLarge { needed: usize, budget: usize },
}

/// What a consumer's copy of the model is to hear.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Live {
    /// Bytes the model took, to be fed to the copy in order.
    Bytes(Vec<u8>),
    /// The model changed other than by taking bytes: the copy can no
    /// longer follow it, and needs a new restoration.
    Superseded,
}

/// Whether a consumer follows the model, with a copy of it or to hear when
/// one can be made, and what it is to hear next.
#[derive(Debug, Default)]
pub(super) struct Presenting {
    /// A restoration was made, or refused as too large, and nothing has
    /// superseded it since.
    copied: bool,
    live: Option<Live>,
}

impl Presenting {
    /// The current model was given `bytes`, and took them whole if `taken`.
    /// Bytes refused part-way may have changed it, so they supersede the
    /// copy.
    pub(super) fn fed(&mut self, bytes: &[u8], taken: bool) {
        if !taken {
            self.superseded();
        } else if self.copied {
            self.live = Some(Live::Bytes(bytes.to_vec()));
        }
    }

    /// The current model changed other than by taking bytes.
    pub(super) fn superseded(&mut self) {
        if std::mem::take(&mut self.copied) {
            self.live = Some(Live::Superseded);
        }
    }
}

impl Terminal {
    /// A restoration of the model within `budget` bytes, after which the
    /// bytes the model takes are offered ([`Terminal::take_live`]) until a
    /// change of another kind supersedes it. They are offered after one
    /// that is too large too: by them, or by what supersedes it, the
    /// consumer knows when another may be made.
    pub(crate) fn restoration(&mut self, budget: usize) -> Result<Restoration, Unrestored> {
        let model = self.model.as_mut().ok_or(Unrestored::Nothing)?;
        self.presenting.copied = true;
        let redraw = model
            .restoration(budget)
            .map_err(|too| Unrestored::TooLarge {
                needed: too.needed,
                budget: too.budget,
            })?;
        let geometry = model.geometry();
        Ok(Restoration {
            cols: geometry.cols(),
            rows: geometry.rows(),
            bytes: redraw.bytes,
            older_omitted: redraw.older_omitted,
        })
    }

    /// What a consumer's copy of the model is to hear since the last call:
    /// each report brings at most one thing.
    pub(crate) fn take_live(&mut self) -> Option<Live> {
        self.presenting.live.take()
    }
}

#[cfg(test)]
mod tests {
    use super::super::{tests::*, *};
    use climon2_vt::view::{Rows, Screen, View};

    /// Everything a monitor paints from: which screen, its cells, the history
    /// beneath a normal screen, the cursor and the modes.
    fn painted(view: &View<'_>) -> String {
        let screen = match view.screen() {
            Screen::Normal { rows, history } => {
                format!(
                    "normal {:?}\nhistory {:?}",
                    cells(rows),
                    cells(history.rows)
                )
            }
            Screen::Alternate { rows } => format!("alternate {:?}", cells(rows)),
        };
        format!("{screen}\n{:?}\n{:?}", view.cursor(), view.modes())
    }

    /// Each row's cells, top row first.
    fn cells(rows: Rows<'_>) -> Vec<Vec<climon2_vt::view::Cell<'_>>> {
        rows.iter().map(|row| row.cells().collect()).collect()
    }

    /// A consumer's copy of a model: a fresh model of the restoration's size,
    /// fed it.
    fn copied(restoration: &Restoration) -> Model {
        let size = geometry(restoration.cols, restoration.rows);
        let mut copy = Model::new(size, LIMITS).unwrap();
        copy.feed(&mut Parser::new(), &restoration.bytes).unwrap();
        copy
    }

    /// What `terminal`'s model paints.
    fn shown(terminal: &Terminal) -> String {
        painted(&terminal.retained().expect("a model"))
    }

    /// Presents `bytes` to `terminal`, and gives what its copy is to hear.
    fn displayed(terminal: &mut Terminal, bytes: &[u8]) -> Option<Live> {
        let display = Presentation::Display(bytes.to_vec());
        terminal.present(&mut Parser::new(), display);
        terminal.take_live()
    }

    /// The restoration is the model's, at its size, and the bytes the model
    /// takes after it are offered once each, exactly as given: a copy fed
    /// both paints what the model paints after every one.
    #[test]
    fn a_copy_fed_the_restoration_and_then_the_live_bytes_stays_equal_to_the_model() {
        let mut terminal = restored(b"\x1b[31mred\x1b[0m\r\nline");
        assert_eq!(displayed(&mut terminal, b" before"), None, "no copy yet");
        let restoration = terminal.restoration(usize::MAX).unwrap();
        assert_eq!((restoration.cols, restoration.rows), (10, 3));
        assert!(!restoration.older_omitted);
        let mut copy = copied(&restoration);
        assert_eq!(painted(&copy.view()), shown(&terminal));
        assert_eq!(terminal.take_live(), None, "a restoration is no news");
        let chunks: [&[u8]; 4] = [
            b"\r\n\x1b[1;32mgreen",
            b"\x1b[?25l",
            b"\r\n\r\n\r\nup",
            b"\x1b[2;3H!",
        ];
        for chunk in chunks {
            let live = displayed(&mut terminal, chunk);
            assert_eq!(live, Some(Live::Bytes(chunk.to_vec())));
            assert_eq!(terminal.take_live(), None, "offered once");
            copy.feed(&mut Parser::new(), chunk).unwrap();
            assert_eq!(painted(&copy.view()), shown(&terminal), "after {chunk:?}");
        }
    }

    /// A Display can end inside a sequence or a character: a restoration asked
    /// for there, after any byte, still joins the Display after it.
    #[test]
    fn a_restoration_taken_inside_a_sequence_joins_the_rest_of_it() {
        let output = "\x1b[1;32mg\u{4e00}\x1b[2;3H\x1b[0;44mb".as_bytes();
        for at in 1..output.len() {
            let (before, after) = output.split_at(at);
            let mut terminal = restored(b"text");
            assert_eq!(displayed(&mut terminal, before), None);
            let mut copy = copied(&terminal.restoration(usize::MAX).unwrap());
            assert_eq!(painted(&copy.view()), shown(&terminal), "cut at {at}");
            let live = displayed(&mut terminal, after);
            assert_eq!(live, Some(Live::Bytes(after.to_vec())));
            copy.feed(&mut Parser::new(), after).unwrap();
            assert_eq!(painted(&copy.view()), shown(&terminal), "cut at {at}");
        }
    }

    /// At the budget's limit the copy joins as well: one byte under the whole
    /// restoration its oldest row is left out, and from then on it has every
    /// row the model has but that one.
    #[test]
    fn a_copy_cut_at_the_budget_joins_with_only_its_oldest_row_missing() {
        let mut terminal = restored(b"1\r\n2\r\n3\r\n4\r\n5");
        let whole = terminal.restoration(usize::MAX).unwrap().bytes.len();
        let exact = terminal.restoration(whole).unwrap();
        assert!(!exact.older_omitted);
        let cut = terminal.restoration(whole - 1).unwrap();
        assert!(cut.older_omitted);
        let (mut exact, mut cut) = (copied(&exact), copied(&cut));
        let after = b"\r\n6\r\n\x1b[35m7";
        displayed(&mut terminal, after);
        for copy in [&mut exact, &mut cut] {
            copy.feed(&mut Parser::new(), after).unwrap();
        }
        assert_eq!(painted(&exact.view()), shown(&terminal));
        assert_eq!(exact.history(), ["1", "2", "3", "4"]);
        assert_eq!(cut.history(), ["2", "3", "4"]);
        assert_eq!(cut.screen(), exact.screen());
        assert_eq!(cut.view().cursor(), exact.view().cursor());
        assert_eq!(cut.view().modes(), exact.view().modes());
    }

    /// A resize between: a restoration asked for while the one at the new size
    /// is staged is still the model's at the old size, what the staged one
    /// takes is not offered, and once it is applied the copy is superseded. The
    /// next restoration has the new size and joins what follows.
    #[test]
    fn a_resize_between_supersedes_the_copy_and_the_next_one_has_the_new_size() {
        let mut parser = Parser::new();
        let mut terminal = restored(b"old size");
        let next = authority(2, 4);
        terminal.present(&mut parser, Presentation::Geometry(geometry(12, 4)));
        terminal.present(&mut parser, Presentation::Begin(next, geometry(12, 4)));
        assert_eq!(displayed(&mut terminal, b"new "), None);
        let during = terminal.restoration(usize::MAX).unwrap();
        assert_eq!((during.cols, during.rows), (10, 3));
        assert_eq!(painted(&copied(&during).view()), shown(&terminal));
        assert_eq!(displayed(&mut terminal, b"size"), None, "still staged");
        terminal.present(&mut parser, Presentation::Complete);
        assert_eq!(terminal.take_live(), Some(Live::Superseded));

        let resized = terminal.restoration(usize::MAX).unwrap();
        assert_eq!((resized.cols, resized.rows), (12, 4));
        let mut copy = copied(&resized);
        assert_eq!(copy.screen()[0], "new size");
        let live = displayed(&mut terminal, b"\r\nafter");
        assert_eq!(live, Some(Live::Bytes(b"\r\nafter".to_vec())));
        copy.feed(&mut parser, b"\r\nafter").unwrap();
        assert_eq!(painted(&copy.view()), shown(&terminal));
    }

    /// A restoration says when the budget left history out.
    #[test]
    fn a_restoration_says_when_older_history_was_left_out() {
        let mut terminal = restored(b"1\r\n2\r\n3\r\n4\r\n5");
        let whole = terminal.restoration(usize::MAX).unwrap();
        assert!(!whole.older_omitted);
        let mut screen_only = whole.bytes.len();
        while terminal
            .restoration(screen_only)
            .is_ok_and(|cut| !cut.older_omitted)
        {
            screen_only -= 1;
        }
        let cut = terminal.restoration(screen_only).unwrap();
        assert!(cut.older_omitted);
        assert!(cut.bytes.len() < whole.bytes.len());
    }

    /// A screen over the budget makes no restoration and says what it needs.
    /// The model is followed from then on as after one that was made, so
    /// that the consumer hears when to ask again: the bytes that may have
    /// changed the screen's size are offered.
    #[test]
    fn a_screen_over_the_budget_is_not_restored_and_is_followed_all_the_same() {
        let mut terminal = restored(b"text");
        let needed = terminal.restoration(usize::MAX).unwrap().bytes.len();
        let mut terminal = restored(b"text");
        let refused = Err(Unrestored::TooLarge {
            needed,
            budget: needed - 1,
        });
        assert_eq!(terminal.restoration(needed - 1), refused);
        assert_eq!(terminal.take_live(), None, "a refusal is no news");
        let live = displayed(&mut terminal, b"\x1b[2J");
        assert_eq!(live, Some(Live::Bytes(b"\x1b[2J".to_vec())));
        assert!(terminal.restoration(needed - 1).is_ok(), "it fits again");
        let mut terminal = restored(b"text");
        assert!(terminal.restoration(needed).is_ok(), "exactly the budget");
    }

    /// A screen that was too large while the session took a new size is
    /// heard of once it has that size, as is one of a new control period.
    #[test]
    fn a_refused_restoration_is_superseded_by_the_screen_that_replaces_it() {
        let mut parser = Parser::new();
        let mut terminal = restored(b"old size");
        let next = authority(2, 4);
        terminal.present(&mut parser, Presentation::Geometry(geometry(12, 4)));
        assert!(terminal.restoration(1).is_err());
        terminal.present(&mut parser, Presentation::Begin(next, geometry(12, 4)));
        assert_eq!(displayed(&mut terminal, b"new"), None, "staged");
        terminal.present(&mut parser, Presentation::Complete);
        assert_eq!(terminal.take_live(), Some(Live::Superseded));
        assert_eq!(displayed(&mut terminal, b"x"), None, "superseded once");
    }

    /// A terminal with no model has nothing to restore.
    #[test]
    fn a_terminal_without_a_model_has_nothing_to_restore() {
        let mut terminal = Terminal::new(LIMITS);
        assert_eq!(terminal.restoration(usize::MAX), Err(Unrestored::Nothing));
    }

    /// A restoration from the daemon replaces the model whole: the bytes it is
    /// built from are never offered, its completion supersedes the copy once,
    /// and nothing is offered after it until a new restoration is asked for.
    #[test]
    fn a_restoration_from_the_daemon_supersedes_the_copy_once() {
        let mut parser = Parser::new();
        let mut terminal = restored(b"old");
        terminal.restoration(usize::MAX).unwrap();
        let next = authority(2, 4);
        terminal.present(&mut parser, Presentation::Begin(next, geometry(10, 3)));
        assert_eq!(
            displayed(&mut terminal, b"new"),
            None,
            "staged, not current"
        );
        terminal.present(&mut parser, Presentation::Complete);
        assert_eq!(terminal.take_live(), Some(Live::Superseded));
        assert_eq!(displayed(&mut terminal, b" after"), None);
        let again = terminal.restoration(usize::MAX).unwrap();
        assert_eq!(
            displayed(&mut terminal, b"!"),
            Some(Live::Bytes(b"!".to_vec()))
        );
        let mut copy = copied(&again);
        copy.feed(&mut parser, b"!").unwrap();
        assert_eq!(painted(&copy.view()), shown(&terminal));
    }

    /// Output the model refuses part-way may have changed it: it supersedes
    /// the copy.
    #[test]
    fn refused_output_supersedes_the_copy() {
        let mandatory = Model::mandatory(geometry(10, 3), 1000);
        let limits = Limits {
            bytes: 2 * mandatory.current_model + 40_000,
            history_rows: 1000,
            history_bytes: usize::MAX,
        };
        let mut parser = Parser::new();
        let held = authority(2, 3);
        let mut terminal = Terminal::new(limits);
        terminal.present(&mut parser, Presentation::Granted(held, geometry(10, 3)));
        terminal.present(&mut parser, Presentation::Begin(held, geometry(10, 3)));
        terminal.present(&mut parser, Presentation::Complete);
        terminal.restoration(usize::MAX).unwrap();
        let marks = format!("e{}", "\u{301}".repeat(10_000));
        assert_eq!(
            displayed(&mut terminal, marks.as_bytes()),
            Some(Live::Superseded)
        );
        assert_eq!(displayed(&mut terminal, b"x"), None, "superseded once");
    }

    /// Output the model does not take, at a geometry it lacks or after the
    /// command's end, leaves it as the copy has it: nothing is offered, and
    /// the copy is not superseded.
    #[test]
    fn output_the_model_does_not_take_is_neither_offered_nor_superseding() {
        let mut parser = Parser::new();
        let mut terminal = restored(b"kept");
        terminal.restoration(usize::MAX).unwrap();
        terminal.present(&mut parser, Presentation::Geometry(geometry(12, 3)));
        assert_eq!(displayed(&mut terminal, b"lost"), None);
        let mut terminal = restored(b"kept");
        terminal.restoration(usize::MAX).unwrap();
        terminal.present(&mut parser, Presentation::Final);
        assert_eq!(displayed(&mut terminal, b"late"), None);
        assert!(terminal.restoration(usize::MAX).is_ok(), "the frozen view");
    }
}
