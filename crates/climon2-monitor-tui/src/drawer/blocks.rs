//! How the collapsed sessions drawer draws a session (#1478;
//! sessions-drawer.md, "The collapsed drawer"): a block of three cells in
//! the session's colour holding its status letter, and `▶ ◀` either side of
//! the selected one. Pure.
use super::{draw::Look, rows::Slot};
use crate::theme;
use climon2_monitor::View;
use ratatui::{
    buffer::Buffer,
    style::{Color, Style},
};

/// The session `row` as a block in `slot`, marked while it is `selected`.
pub(super) fn block(
    look: &Look<'_>,
    row: &View,
    (slot, selected): (Slot, bool),
    buffer: &mut Buffer,
) {
    let Some(block) = slot.text(0, false) else {
        return;
    };
    let letter = row.state.letter().map(String::from).unwrap_or_default();
    let colour = row.annotations.color.map(crate::annotations::draw_colour);
    let cells = usize::from(block.width);
    let text = format!("{:^cells$}", letter);
    buffer.set_stringn(block.x, block.y, text, cells, Style::new());
    let fill = colour.unwrap_or(Color::DarkGray);
    theme::restyle(buffer, block, look.theme.block(row.state, fill));
    if selected {
        let line = look.frame();
        buffer.set_string(slot.lines.x, block.y, "▶", line);
        buffer.set_string(slot.lines.right() - 1, block.y, "◀", line);
    }
}

#[cfg(test)]
mod tests {
    use super::super::{
        Asked, Edge, Place, SessionsDrawer, Shape, Stepped,
        tests::{bytes, click, highlighted, host, id, letters, lines, report},
    };
    use super::*;
    use crate::{
        router::Key,
        theme::{
            Theme,
            tests::{BRIGHT, bright},
        },
    };
    use climon2_core::config::tui::Width;
    use climon2_monitor::{SessionState, annotations::Color as Colour};
    use ratatui::{layout::Rect, style::Modifier};

    /// The collapsed drawer under the band, `rows` host rows tall.
    fn place(framed: bool, rows: u16) -> Place {
        Place {
            area: Rect::new(0, 1, 5, rows),
            edge: Edge::Ruled {
                framed,
                shape: Shape::Blocks,
            },
        }
    }

    /// The collapsed drawer, the focus in it on the row `at`.
    fn focused(rows: &[View], at: usize) -> SessionsDrawer {
        let mut drawer = SessionsDrawer::new(false, Width::Cells(20)).folded(true);
        assert_eq!(drawer.step(rows, Some(&id(at))), Stepped::Opened);
        drawer
    }

    /// `drawer` in `place`, session `b` selected, with the keys or not.
    fn drawn(
        (drawer, rows): (&SessionsDrawer, &[View]),
        place: Place,
        (theme, tint, keys): (Theme, Option<Color>, bool),
    ) -> Buffer {
        let look = Look {
            rows,
            theme,
            tint,
            line: Color::DarkGray,
            track: Color::DarkGray,
            selected: Some(&id(1)),
            keys,
            strip: None,
            unsupported: false,
        };
        let mut buffer = Buffer::empty(place.area);
        drawer.render(&look, place, &mut buffer);
        buffer
    }

    /// Three sessions: one that needs attention without a colour, a running
    /// cyan one and a failed black one, remote and named.
    fn sessions() -> Vec<View> {
        let mut rows = letters(3);
        rows[0].state = SessionState::NeedsAttention;
        rows[1].annotations.color = Some(Colour::Cyan);
        rows[2].state = SessionState::FailedExit;
        rows[2].annotations.color = Some(Colour::Black);
        rows[2].machine = Some("laptop".to_owned());
        rows
    }

    /// DRW-12 and STA-09 (pure supplement, #1478): each session is a block
    /// of three cells in its colour, bright black without one, holding its
    /// status letter in black or white, a blank line after it; `▶ ◀` mark
    /// the selected one in its frame's colour; no name, status or machine
    /// shows. With chrome off the tint, or the `│` edge under the marks,
    /// sets the drawer apart.
    #[test]
    fn drw_12_each_session_is_a_block_with_its_status_letter() {
        let rows = sessions();
        let drawer = SessionsDrawer::new(true, Width::Cells(20)).folded(true);
        let shown = |framed, tint| {
            let look = (Theme::new(None), tint, false);
            drawn((&drawer, &rows), place(framed, 6), look)
        };
        let buffer = shown(true, None);
        let expected = ["─────", "  N  ", "     ", "▶ R ◀", "     ", "  F  "];
        assert_eq!(lines(&buffer), expected);
        let (black, white) = (Color::Black, Color::White);
        for (y, fill, ink) in [
            (2, Color::DarkGray, white),
            (4, Color::Cyan, black),
            (6, black, white),
        ] {
            for x in 1..4 {
                let cell = &buffer[(x, y)];
                assert_eq!((cell.bg, cell.fg), (fill, ink), "{x},{y}");
                assert_eq!(cell.modifier, Modifier::empty(), "{x},{y}");
            }
            assert_eq!([0, 4].map(|x| buffer[(x, y)].bg), [Color::Reset; 2]);
        }
        assert_eq!([0, 4].map(|x| buffer[(x, 4)].fg), [Color::Cyan; 2]);
        let edged = shown(false, None);
        let expected = ["─────", "  N │", "    │", "▶ R ◀", "    │", "  F │"];
        assert_eq!(lines(&edged), expected);
        let tint = Color::Rgb(9, 9, 9);
        let tinted = shown(false, Some(tint));
        let behind = [(0, 2), (4, 4), (2, 3)].map(|at| tinted[at].bg);
        assert_eq!(behind, [tint; 3]);
        assert_eq!(tinted[(2, 4)].bg, Color::Cyan);
    }

    /// DRW-12 (pure supplement, #1478): the focused block takes the
    /// highlight's fill, only while the drawer has the keys: its line is
    /// brightened, the block and what is beside it, its letter as it was;
    /// or, where the host allows no such fill, reversed beside the block,
    /// which keeps its colours.
    #[test]
    fn drw_12_the_focused_block_takes_the_highlights_fill() {
        let mut rows = sessions();
        rows[1].annotations.color = Some(Colour::Green);
        let drawer = focused(&rows, 1);
        let shown = |theme, keys| {
            let look = (theme, None, keys);
            drawn((&drawer, &rows), place(true, 6), look)
        };
        let (plain, lit) = (shown(bright(), false), shown(bright(), true));
        // `#00c864`, 22% of the way to 200.
        let green = Color::Rgb(44, 200, 122);
        let fills: Vec<_> = (0..5).map(|x| lit[(x, 4)].bg).collect();
        assert_eq!(fills, [BRIGHT, green, green, green, BRIGHT]);
        for y in 1..7 {
            for x in 0..5 {
                let (now, was) = (&lit[(x, y)], &plain[(x, y)]);
                assert_eq!((now.symbol(), now.fg), (was.symbol(), was.fg));
                assert!(y == 4 || now.bg == was.bg, "{x},{y}");
            }
        }
        let reversed = shown(Theme::new(None), true);
        let on = |y| (0..5).map(move |x| (x, y));
        let is = |at: (u16, u16)| reversed[at].modifier.contains(Modifier::REVERSED);
        let marked: Vec<_> = on(4).map(is).collect();
        assert_eq!(marked, [true, false, false, false, true]);
        assert!(!on(2).chain(on(3)).any(is));
        assert_eq!(reversed[(2, 4)].bg, Color::Green);
    }

    /// STA-09 and CHR-10 (pure supplement, #1478): in monochrome there is
    /// no block: a letter has its status label's style, so only `Needs
    /// attention` stands out.
    #[test]
    fn sta_09_in_monochrome_only_needs_attention_stands_out() {
        let rows = sessions();
        let drawer = SessionsDrawer::new(true, Width::Cells(20)).folded(true);
        let mono = Theme::new(Some(std::ffi::OsStr::new("1")));
        let buffer = drawn((&drawer, &rows), place(true, 6), (mono, None, false));
        for y in 1..7 {
            for x in 0..5 {
                let cell = &buffer[(x, y)];
                assert_eq!((cell.fg, cell.bg), (Color::Reset, Color::Reset));
                let solid = cell.modifier.contains(Modifier::REVERSED);
                assert_eq!(solid, y == 2 && (1..4).contains(&x), "{x},{y}");
            }
        }
        assert_eq!(lines(&buffer)[3], "▶ R ◀");
    }

    /// DRW-03 (pure supplement, #1478): the collapsed drawer's keys are the
    /// small one's, a page being the blocks in view over a `▼`, but `+` and `-` do
    /// nothing and leave the small width alone.
    #[test]
    fn drw_03_the_keys_act_on_blocks_and_plus_and_minus_do_nothing() {
        let rows = letters(9);
        let mut drawer = focused(&rows, 0);
        let place = place(true, 6);
        for (pressed, at) in [
            (Key::Cursor(b'B'), 1),
            (bytes(b"\x1b[6~"), 3),
            (Key::Cursor(b'A'), 2),
            (Key::Cursor(b'F'), 8),
            (bytes(b"\x1b[5~"), 6),
            (Key::Cursor(b'H'), 0),
            (bytes(b"+"), 0),
            (bytes(b"-"), 0),
            (bytes(b"x"), 0),
        ] {
            assert_eq!(drawer.key(&pressed, &rows, place, 120), Asked::Nothing);
            assert_eq!(highlighted(&drawer), Some(id(at)), "{pressed:?}");
        }
        let mut ask = |typed: &[u8]| drawer.key(&bytes(typed), &rows, place, 120);
        assert_eq!(ask(b"/"), Asked::Large);
        assert_eq!(ask(b"\x1b[3~"), Asked::Delete);
        assert_eq!(ask(b"\r"), Asked::Switch(id(0)));
        assert!(!drawer.fold());
        assert_eq!(drawer.cells(120), 20, "the small width");
    }

    /// DRW-04 (pure supplement, #1478): a click anywhere on a block's line
    /// switches to it, on its last column too, where the small drawer has
    /// its border to drag; one between two blocks does nothing. A notch of
    /// the wheel scrolls one session and leaves the highlight.
    #[test]
    fn drw_04_a_click_on_a_block_switches_and_the_wheel_scrolls_one() {
        let rows = letters(4);
        let mut drawer = focused(&rows, 0);
        let mut mouse = |mouse| drawer.mouse(mouse, &rows, place(true, 5), 120);
        assert_eq!(mouse(report(65, 2, 2, false)), Asked::Nothing);
        for column in [0, 2, 4] {
            assert_eq!(mouse(click(column, 2)), Asked::Switch(id(1)), "{column}");
        }
        assert_eq!(mouse(click(2, 3)), Asked::Nothing, "between two");
        assert_eq!(mouse(click(2, 4)), Asked::Switch(id(2)));
        // Two show whole, so the list ends with the last of them.
        for _ in 0..3 {
            mouse(report(65, 2, 2, false));
        }
        assert_eq!(mouse(click(2, 4)), Asked::Switch(id(3)));
        assert!(!drawer.is_dragging());
    }

    /// DRW-01 (pure supplement, #1478): the drawer collapses and is
    /// restored where the focus and the highlight are, a drag of its border
    /// given up; hidden it stays collapsed and opens so; large over it, it
    /// keeps its five cells and closes back to it.
    #[test]
    fn drw_01_the_collapse_is_kept_while_hidden_and_under_the_large_drawer() {
        let rows = letters(3);
        let small = Place {
            area: Rect::new(0, 1, 20, 9),
            edge: Edge::Ruled {
                framed: true,
                shape: Shape::Lines,
            },
        };
        let mut drawer = SessionsDrawer::new(false, Width::Cells(20));
        drawer.step(&rows, Some(&id(2)));
        drawer.mouse(click(19, 4), &rows, small, 120);
        assert!(drawer.is_dragging());
        assert!(drawer.fold());
        assert!(!drawer.is_dragging() && drawer.is_focused());
        assert_eq!(highlighted(&drawer), Some(id(2)));
        assert_eq!((drawer.cells(120), drawer.shown(120)), (5, 5));
        assert_eq!(drawer.step(&rows, None), Stepped::Closed);
        assert_eq!(
            (drawer.cells(120), drawer.shape(host(120))),
            (0, Shape::Blocks)
        );
        assert_eq!(drawer.committed(), None);
        assert_eq!(drawer.step(&rows, None), Stepped::Opened);
        assert_eq!(drawer.cells(120), 5);
        drawer.enlarge(&rows, None);
        assert_eq!((drawer.cells(120), drawer.shown(120)), (5, 96));
        drawer.close_large();
        assert_eq!(
            (drawer.cells(120), drawer.shape(host(120))),
            (5, Shape::Blocks)
        );
        assert!(!drawer.fold());
        assert_eq!(
            (drawer.cells(120), drawer.shape(host(120))),
            (20, Shape::Lines)
        );
    }

    /// DRW-12 (pure supplement, #1479): Toggle collapsed sessions drawer
    /// swaps small and collapsed, the focus and the highlight where they
    /// are; it opens a closed drawer collapsed, without the focus; and it
    /// closes a large one to collapsed, over whatever it was opened, the
    /// focus moving onto the selected session's block. It says so when the
    /// drawer was closed.
    #[test]
    fn drw_12_the_toggle_ends_collapsed_from_every_state_but_collapsed() {
        let rows = letters(3);
        let is = |drawer: &SessionsDrawer| {
            let state = (drawer.is_open(), drawer.is_folded(), drawer.is_large());
            (state, drawer.is_focused())
        };
        let (small, collapsed) = ((true, false, false), (true, true, false));
        for folded in [false, true] {
            let new = |open| SessionsDrawer::new(open, Width::Cells(20)).folded(folded);
            let mut closed = new(false);
            assert!(closed.toggle(&rows, Some(&id(1))), "it was closed");
            assert_eq!(is(&closed), (collapsed, false), "{folded}");
            assert_eq!(highlighted(&closed), None);

            for open in [false, true] {
                let mut large = new(open);
                large.enlarge(&rows, None);
                assert_eq!(large.toggle(&rows, Some(&id(1))), !open);
                assert_eq!(is(&large), (collapsed, true), "{folded} {open}");
                assert_eq!(highlighted(&large), Some(id(1)));
            }

            let mut beside = new(true);
            let swapped = [collapsed, small][usize::from(folded)];
            assert!(!beside.toggle(&rows, None));
            assert_eq!(is(&beside), (swapped, false));
            beside.step(&rows, Some(&id(2)));
            assert!(!beside.toggle(&rows, None));
            assert_eq!(is(&beside), ((true, folded, false), true));
            assert_eq!(highlighted(&beside), Some(id(2)));
        }
        let mut dragged = SessionsDrawer::new(true, Width::Cells(20));
        let place = super::super::tests::listing(Shape::Lines, 20, 8);
        dragged.mouse(click(19, 4), &rows, place, 120);
        assert!(dragged.is_dragging());
        dragged.toggle(&rows, None);
        assert!(!dragged.is_dragging());
    }
}
