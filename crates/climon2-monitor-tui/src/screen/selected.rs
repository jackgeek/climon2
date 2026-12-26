//! The text selection drawn on the session's canvas (#1505;
//! text-selection.md, "Drawing").
use super::*;

/// Marks the selected cells that the canvas at `below` shows with the
/// highlight's fill; nothing unless the scene's session shows its view,
/// live or read-only history.
pub(super) fn draw(scene: &Scene<'_>, buffer: &mut Buffer, below: Rect) {
    let session = scene.session.as_ref();
    let view = session.and_then(|session| session.canvas.painted());
    let Some((selection, view)) = scene.selection.zip(view) else {
        return;
    };
    let highlight = scene.theme.drawer_highlight();
    for (row, from, to) in selection.marks(&crate::selection::Lines::of(view)) {
        let (x, y) = (below.x.saturating_add(from), below.y.saturating_add(row));
        let area = Rect::new(x, y, to - from + 1, 1);
        highlight.select(area.intersection(below), buffer);
    }
}

#[cfg(test)]
mod tests {
    use super::super::frame::tests::{EMPTY, framed_session, instant};
    use super::*;
    use crate::selection::{TextSelection, tests::dragged};
    use climon2_core::config::tui::Width;
    use climon2_vt::{Model, Parser};
    use ratatui::style::Modifier;

    /// The cells of a 20 by 5 host with chrome off that a frame of
    /// `canvas` draws differently with `selection`: each one's column, row
    /// and character, and whether all of them, and no others, are reversed.
    fn marked(canvas: Canvas<'_>, selection: &TextSelection) -> (Vec<(u16, u16, String)>, bool) {
        let frame = |selection| {
            let size = TerminalSize { cols: 20, rows: 5 };
            let mut screen = Screen::new(size, &super::super::tests::keymap("t"), true);
            let drawer = crate::drawer::SessionsDrawer::new(false, Width::Percent(20));
            let session = Session {
                id: &status::links_slot::tests::on(1),
                label: "Paint",
                annotations: &EMPTY,
                status: "Idle",
                state: climon2_monitor::SessionState::Idle,
                control: "Controlling",
                error: None,
                canvas: match &canvas {
                    Canvas::View(view) => Canvas::View(*view),
                    Canvas::Retained(view, recovery) => Canvas::Retained(*view, *recovery),
                    _ => Canvas::Nothing,
                },
            };
            let colours = crate::theme::Colours::new(None);
            framed_session(
                &mut screen,
                (session, &drawer, &[]),
                (instant(), false),
                (&colours, None),
                (&Toasts::default(), selection),
            )
            .buffer
        };
        let (plain, selected) = (frame(None), frame(Some(selection)));
        let reversed = |cell: &ratatui::buffer::Cell| cell.modifier.contains(Modifier::REVERSED);
        let mut only = true;
        let mut marked = Vec::new();
        for (x, y) in plain.area.positions().map(|at| (at.x, at.y)) {
            let (was, now) = (&plain[(x, y)], &selected[(x, y)]);
            if was != now {
                only &= reversed(now) && !reversed(was);
                marked.push((x, y, now.symbol().to_owned()));
            }
        }
        (marked, only)
    }

    /// CLP-04 (pure supplement, #1505): a frame marks the selected cells of
    /// the session's canvas, below the status bar, and no other cell; it
    /// marks the same lines where a scrolled canvas shows them, but for the
    /// cell under its scroll bar, on read-only history too (#1506), and
    /// nothing on the other screen.
    #[test]
    fn clp_04_a_frame_marks_the_selected_cells_of_the_canvas() {
        use crate::mouse::Cell;
        let mut model: Model =
            crate::selection::tests::model(20, 4, b"h0\r\none two\r\nthree\r\nfour\r\nfive");
        let ends = (Cell { column: 5, row: 1 }, Cell { column: 2, row: 2 });
        let selection = dragged(&model, 0, ends);
        let cells = |cells: &[(u16, u16, &str)]| {
            let cells = cells
                .iter()
                .map(|(x, y, symbol)| (*x, *y, (*symbol).to_owned()));
            (cells.collect::<Vec<_>>(), true)
        };
        let row = |y: u16, from: u16, text: &str| {
            let cells = text
                .chars()
                .zip(from..)
                .map(|(symbol, x)| (x, y, symbol.to_string()));
            cells.collect::<Vec<_>>()
        };
        let two = [
            row(1, 4, "two"),
            row(1, 7, &" ".repeat(13)),
            row(2, 0, "th"),
        ]
        .concat();
        assert_eq!(marked(Canvas::View(model.view()), &selection), (two, true));
        // A text selection inside one row marks its cells and none after.
        let inside = (Cell { column: 5, row: 1 }, Cell { column: 7, row: 1 });
        let inside = dragged(&model, 0, inside);
        assert_eq!(
            marked(Canvas::View(model.view()), &inside),
            (row(1, 4, "two"), true)
        );
        model.scroll(1);
        // The last column is the scroll bar's while the canvas is scrolled.
        let lower = [
            row(2, 4, "two"),
            row(2, 7, &" ".repeat(12)),
            row(3, 0, "th"),
        ]
        .concat();
        assert_eq!(
            marked(Canvas::View(model.view()), &selection),
            (lower.clone(), true)
        );
        assert_eq!(
            marked(Canvas::Retained(model.view(), None), &selection),
            (lower, true),
            "read-only history"
        );
        model.feed(&mut Parser::new(), b"\x1b[?1049h").unwrap();
        assert_eq!(marked(Canvas::View(model.view()), &selection), cells(&[]));
    }

    /// CLP-04 with TRM-05 (pure supplement, #1505 with #1497): with chrome
    /// off the history scroll bar covers the session's last column while
    /// the session is scrolled back. A text selection across that column
    /// is marked up to the bar, and its copy still holds the session's own
    /// character there, not the bar.
    #[test]
    fn clp_04_a_copy_holds_the_cell_under_the_history_scroll_bar() {
        use crate::mouse::Cell;
        use crate::selection::tests::{copied, text};
        let full = "abcdefghijklmnopqrsT";
        let printed = format!("{full}\r\none\r\ntwo\r\nthree\r\nfour\r\nfive");
        let mut model: Model = crate::selection::tests::model(20, 4, printed.as_bytes());
        model.scroll(2);
        let ends = (Cell { column: 1, row: 1 }, Cell { column: 20, row: 1 });
        let selection = dragged(&model, 0, ends);
        let (cells, only) = marked(Canvas::View(model.view()), &selection);
        let shown: String = cells.iter().map(|(_, _, symbol)| symbol.as_str()).collect();
        assert_eq!((shown.as_str(), only), (&full[..19], true));
        assert!(
            cells.iter().all(|(x, y, _)| *x < 19 && *y == 1),
            "{cells:?}"
        );
        assert_eq!(copied(&model, 0, ends), text(full));
    }
}
