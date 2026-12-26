//! What ties a text selection to its lines (#1506; text-selection.md, "What
//! ends a text selection"). A view of a session's lines does not say which
//! line is which once output has moved them, so a text selection keeps a
//! print of what each of its lines showed selected, and how far its top
//! line was from the newest line. Output that only scrolls moves every line
//! further from the newest by as much, so the text selection is found again
//! at the nearest such place whose lines show what it was tied to; where
//! there is none, because a selected cell was rewritten or its lines left
//! history, it ends. A copy is therefore always of text that was shown
//! selected. The prints are keyed by a secret of this run, so a session's
//! program cannot aim for two texts with one print.
use super::{Lines, Point, Shape, TextSelection};
use std::hash::{BuildHasher, RandomState};

/// The most lines one search for a text selection reads. Past it the text
/// selection ends: a session's output can then never hold the monitor up
/// for longer than reading that many lines takes.
pub(super) const REACH: usize = 100_000;

/// What a text selection was tied to when it was made or last found.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(super) struct Tie {
    /// The screen's columns and rows: a resize ends the text selection.
    size: (usize, usize),
    /// How many lines there were from its top line to the newest, both
    /// counted.
    depth: usize,
    /// A print of what each of its lines showed selected, top first.
    prints: Vec<u64>,
}

impl TextSelection {
    /// The text selection of `shape` between `ends` of `lines`, tied to
    /// what they show; none where a line of it shows no cell.
    pub(super) fn tied(
        shape: Shape,
        (anchor, head): (Point, Point),
        lines: &Lines<'_>,
        hasher: &RandomState,
    ) -> Option<Self> {
        let mut selection = Self {
            shape,
            anchor,
            head,
            alternate: lines.alternate(),
            tie: Tie::default(),
        };
        let prints = selection
            .rows()
            .map(|line| selection.print(lines, line, line, hasher));
        selection.tie = Tie {
            prints: prints.collect::<Option<_>>()?,
            size: lines.size(),
            depth: lines.total() - selection.rows().start(),
        };
        Some(selection)
    }

    /// A print of what the line at `at` shows in the cells selected on
    /// `line`: their text as a copy would hold it, and whether the line
    /// carries on to the next.
    fn print(
        &self,
        lines: &Lines<'_>,
        line: usize,
        at: usize,
        hasher: &RandomState,
    ) -> Option<u64> {
        let span = self.span_at(lines, line, at)?;
        Some(hasher.hash_one((span.text(), span.wraps)))
    }

    /// The text selection where `lines` hold it now, reading `reach` lines
    /// at most to find it. None once it means nothing: the screen's size
    /// changed, a selected cell shows something else, or its lines left
    /// history. While the other screen than its own shows, it waits as it
    /// is.
    pub(super) fn kept(
        self,
        lines: &Lines<'_>,
        hasher: &RandomState,
        reach: usize,
    ) -> Option<Self> {
        if self.tie.size != lines.size() {
            return None;
        }
        if self.alternate != lines.alternate() {
            return Some(self);
        }
        let nearest = lines.total().checked_sub(self.tie.depth)?;
        let mut reach = reach;
        let top = (0..=nearest)
            .rev()
            .find(|top| self.shows(*top, lines, hasher, &mut reach))?;
        Some(self.moved(top, lines.total()))
    }

    /// Whether the lines from `top` down show what it was tied to, while
    /// `reach` lines are left to read; each line read takes one.
    fn shows(
        &self,
        top: usize,
        lines: &Lines<'_>,
        hasher: &RandomState,
        reach: &mut usize,
    ) -> bool {
        let mut rows = self.rows().zip(top..).zip(&self.tie.prints);
        rows.all(|((line, at), print)| {
            let left = std::mem::replace(reach, reach.saturating_sub(1));
            left > 0 && self.print(lines, line, at, hasher) == Some(*print)
        })
    }

    /// The same text selection with its top line at `top` of `total` lines.
    fn moved(mut self, top: usize, total: usize) -> Self {
        let was = *self.rows().start();
        self.anchor.line = self.anchor.line - was + top;
        self.head.line = self.head.line - was + top;
        self.tie.depth = total - top;
        self
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{PRESS, cell, dragged, model, text};
    use super::*;
    use climon2_vt::Parser;

    /// CLP-04 (pure supplement, #1506): a search for a text selection
    /// reads no more lines than it is given. Two lines that scrolled three
    /// rows take five reads to find, one for each nearer place and two
    /// where they are; with four it ends. Where it has not moved, it takes
    /// a read a line.
    #[test]
    fn clp_04_a_search_for_a_text_selection_reads_a_bounded_number_of_lines() {
        let hasher = RandomState::new();
        let mut model = model(8, 3, b"zero\r\none\r\ntwo");
        let hasher = &hasher;
        let held = |model: &climon2_vt::Model, reach| {
            let view = model.view();
            let lines = Lines::of(&view);
            let ends = (Point { line: 1, column: 0 }, Point { line: 2, column: 2 });
            let selection = TextSelection::tied(Shape::Run, ends, &lines, hasher).unwrap();
            move |after: &climon2_vt::Model| {
                let view = after.view();
                let lines = Lines::of(&view);
                let kept = selection.clone().kept(&lines, hasher, reach)?;
                kept.copy(&lines)
            }
        };
        let (two, one, none) = (held(&model, 2), held(&model, 1), held(&model, 0));
        let (five, four) = (held(&model, 5), held(&model, 4));
        assert_eq!(two(&model), text("one\ntwo"));
        assert_eq!(one(&model), None);
        assert_eq!(none(&model), None);
        model
            .feed(&mut Parser::new(), b"\r\nthree\r\nfour\r\nfive")
            .unwrap();
        assert_eq!(five(&model), text("one\ntwo"));
        assert_eq!(four(&model), None);
    }

    /// CLP-04 (pure supplement, #1506): what a text selection is tied to
    /// is its lines' selected text and whether each carries on to the
    /// next: a line that comes to wrap ends it, though its own cells are as
    /// they were. Nothing is tied where a line shows no cell.
    #[test]
    fn clp_04_a_line_that_comes_to_wrap_ends_a_text_selection() {
        let hasher = RandomState::new();
        let mut model = model(4, 3, b"abcd");
        let selection = dragged(&model, PRESS, (cell(1, 1), cell(4, 1)));
        let kept = |model: &climon2_vt::Model| {
            let view = model.view();
            let lines = Lines::of(&view);
            let again = TextSelection::tied(
                Shape::Run,
                (selection.anchor, selection.head),
                &lines,
                &hasher,
            );
            again.and_then(|again| {
                let view = model.view();
                Some(again.kept(&Lines::of(&view), &hasher, 9)?.tie.prints.len())
            })
        };
        assert_eq!(kept(&model), Some(1));
        let before = {
            let view = model.view();
            let lines = Lines::of(&view);
            selection.print(&lines, 0, 0, &hasher)
        };
        model.feed(&mut Parser::new(), b"e").unwrap();
        let view = model.view();
        let lines = Lines::of(&view);
        assert_eq!(selection.copy(&lines), text("abcd"));
        assert_ne!(selection.print(&lines, 0, 0, &hasher), before);
        assert_eq!(selection.clone().kept(&lines, &RandomState::new(), 9), None);
        // No line 9: nothing to tie to.
        let off = (Point { line: 0, column: 0 }, Point { line: 9, column: 0 });
        assert_eq!(TextSelection::tied(Shape::Run, off, &lines, &hasher), None);
    }
}
