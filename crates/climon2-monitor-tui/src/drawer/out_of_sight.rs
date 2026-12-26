//! The out-of-sight cue (#1481; sessions-drawer.md, "The out-of-sight
//! cue"): `▲` on the rule over the drawer's first row while sessions lie
//! above it, and `▼` on the list's last line while sessions lie below, with
//! how many where that fits; red and bold while one of them needs attention.
//! A cue is always within a rule or the selected row's frame, from the
//! drawer's edge on, which a session's text never touches, so none can look
//! like one. Pure.
use super::{
    Place,
    draw::{Look, ruled},
};
use crate::theme;
use climon2_monitor::{SessionState, View};
use ratatui::{buffer::Buffer, layout::Rect, style::Style};
use unicode_width::UnicodeWidthStr;

/// The cells of a line a cue leaves at its ends, for the selected row's
/// frame.
const ENDS: usize = 2;

/// Draws the cues of a list in `place` whose first row in view is `first`.
/// On a list too short for a line of its own `▼` is drawn over the rule, as
/// `▲` is: one of sessions that need attention then wins.
pub(super) fn cues(look: &Look<'_>, (first, place): (usize, Place), buffer: &mut Buffer) {
    let (above, rest) = look.rows.split_at(first);
    let below = &rest[place.in_sight(rest.len())..];
    let mut cues = [
        ("▼", below, place.last_line()),
        ("▲", above, place.first_line()),
    ];
    cues.sort_by_key(|(_, hidden, _)| asks(hidden));
    for (arrow, hidden, line) in cues {
        if !hidden.is_empty() {
            bounded(look, line, buffer);
            cue(look, (arrow, hidden), line, buffer);
        }
    }
}

/// Draws a rule along `line` where neither one nor a frame is: in a row's
/// place, or after the last block.
fn bounded(look: &Look<'_>, line: Rect, buffer: &mut Buffer) {
    if buffer[line.as_position()].symbol() == " " {
        ruled(look.theme, line, buffer);
    }
}

/// Whether one of `hidden` needs attention.
fn asks(hidden: &[View]) -> bool {
    let mut states = hidden.iter().map(|row| row.state);
    states.any(|state| state == SessionState::NeedsAttention)
}

/// `arrow` in the middle of `line` for the sessions `hidden`, with how many
/// they are where that fits, a blank cell either side.
fn cue(look: &Look<'_>, (arrow, hidden): (&str, &[View]), line: Rect, buffer: &mut Buffer) {
    let cells = usize::from(line.width);
    let counted = format!(" {arrow} {} more ", hidden.len());
    let fits = counted.width() + ENDS <= cells;
    let text = [format!(" {arrow} "), counted][usize::from(fits)].clone();
    let before = cells.saturating_sub(text.width()) / 2;
    let x = line.x + before as u16;
    let (end, _) = buffer.set_stringn(x, line.y, text, cells, Style::new());
    let drawn = Rect::new(x, line.y, end - x, 1);
    // In its own style alone, whatever `drawer.separator` gives the rule.
    theme::restyle(buffer, drawn, look.theme.cue(asks(hidden)));
}

#[cfg(test)]
mod tests {
    use super::super::{
        Edge, SessionsDrawer, Shape,
        tests::{id, letters, lines, listing},
    };
    use super::*;
    use crate::theme::{
        Theme,
        tests::{Host, themed},
    };
    use climon2_core::config::tui::Width;
    use climon2_monitor::annotations::Name;
    use ratatui::style::{Color, Modifier};
    use std::ffi::OsStr;

    /// `rows` in `place` scrolled to `first`, session b selected.
    fn drawn(theme: Theme, rows: &[View], (first, place): (usize, Place)) -> Buffer {
        let mut drawer = SessionsDrawer::new(true, Width::Cells(20));
        drawer.top = first;
        let look = Look {
            rows,
            theme,
            tint: None,
            line: Color::DarkGray,
            track: Color::DarkGray,
            selected: Some(&id(1)),
            keys: false,
            strip: None,
            unsupported: false,
        };
        let mut buffer = Buffer::empty(place.area);
        drawer.render(&look, place, &mut buffer);
        buffer
    }

    /// `count` rows in `place` scrolled to `first`, as text.
    fn shown(count: u8, first: usize, place: Place) -> Vec<String> {
        lines(&drawn(Theme::new(None), &letters(count), (first, place)))
    }

    /// DRW-13 and DRW-09 (pure supplement, #1481): on a short host each row
    /// is one line between rules, the selected one framed like a tab with no
    /// marks inside; `▲` is on the rule over the first row and `▼` on the
    /// last line, over a rule or the frame, each with how many are out of
    /// sight that way.
    #[test]
    fn drw_13_one_line_rows_say_how_many_are_out_of_sight() {
        let place = listing(Shape::OneLine, 20, 4);
        assert_eq!(
            shown(6, 0, place),
            [
                "────────────────────",
                " a         Running  ",
                "▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄",
                "█ b       Running  █",
                "▀▀▀▀▀ ▼ 4 more ▀▀▀▀▀",
            ]
        );
        assert_eq!(
            shown(6, 1, place),
            [
                "▄▄▄▄▄ ▲ 1 more ▄▄▄▄▄",
                "█ b       Running  █",
                "▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀",
                " c         Running  ",
                "───── ▼ 3 more ─────",
            ]
        );
        let end = shown(6, 4, place);
        assert_eq!(end[0], "───── ▲ 4 more ─────");
        assert_eq!(end[4], "────────────────────", "none below");
        // A row whose only line is the last gives it to the cue, and is
        // among those out of sight.
        let odd = shown(6, 0, listing(Shape::OneLine, 20, 5));
        assert_eq!(
            odd[4..],
            ["▀".repeat(20), "───── ▼ 4 more ─────".to_owned()]
        );
        assert_eq!(
            shown(3, 0, listing(Shape::OneLine, 20, 5))[5],
            " c         Running  "
        );
    }

    /// DRW-13 (pure supplement, #1481): in the three-line form a row whose
    /// first line shows is in sight, and the cue has the last line alone: no
    /// title or machine is beside it.
    #[test]
    fn drw_13_three_line_rows_give_the_cue_a_line_of_its_own() {
        let mut rows = letters(4);
        for row in &mut rows {
            row.annotations.name = Name::new("api".to_owned());
            row.machine = Some("laptop".to_owned());
        }
        let shown = |list, first| {
            let place = listing(Shape::Lines, 20, list);
            lines(&drawn(Theme::new(None), &rows, (first, place)))
        };
        let cut = shown(7, 1);
        assert_eq!(cut[0], "▄▄▄▄▄ ▲ 1 more ▄▄▄▄▄");
        assert_eq!(
            cut[5..],
            [
                " api       Running  ",
                "                    ",
                "───── ▼ 1 more ─────"
            ]
        );
        assert_eq!(shown(7, 2)[7], " d           laptop ", "none below");
        assert_eq!(shown(5, 0)[5], "───── ▼ 3 more ─────");
        assert_eq!(shown(8, 0)[8], "▀▀▀▀▀ ▼ 2 more ▀▀▀▀▀");
    }

    /// DRW-13 (pure supplement, #1481): the arrow is alone where the count
    /// does not fit clear of the frame's sides, as in the collapsed drawer;
    /// with chrome off it is centred clear of the drawer's edge.
    #[test]
    fn drw_13_the_arrow_is_alone_where_the_count_does_not_fit() {
        let last = |width, count| {
            let shown = shown(count, 0, listing(Shape::OneLine, width, 2));
            shown[2].clone()
        };
        assert_eq!(last(12, 9), "─ ▼ 8 more ─");
        assert_eq!(last(11, 9), "──── ▼ ────");
        assert_eq!(last(12, 11), "──── ▼ ─────", "two digits");
        let blocks = shown(9, 2, listing(Shape::Blocks, 5, 5));
        assert_eq!(
            blocks,
            ["─ ▲ ─", "  R  ", "     ", "  R  ", "     ", "─ ▼ ─"]
        );
        let even = shown(9, 0, listing(Shape::Blocks, 5, 4));
        assert_eq!(even[3..], ["▶ R ◀", "─ ▼ ─"]);
        let edged = Place {
            area: Rect::new(0, 1, 13, 4),
            edge: Edge::Ruled {
                framed: false,
                shape: Shape::OneLine,
            },
        };
        assert_eq!(shown(9, 0, edged)[3], "─ ▼ 8 more ─│");
    }

    /// DRW-13 (pure supplement, #1481): a drawer with one line for its rows,
    /// or none, has `▼` on the rule, where of two cues one that needs
    /// attention wins, or else `▲`.
    #[test]
    fn drw_13_a_drawer_of_one_line_shows_one_cue_on_its_rule() {
        let rule = |attention: Option<usize>, first, list| {
            let mut rows = letters(5);
            if let Some(at) = attention {
                rows[at].state = SessionState::NeedsAttention;
            }
            let place = listing(Shape::OneLine, 20, list);
            let shown = lines(&drawn(Theme::new(None), &rows, (first, place)));
            assert_eq!(shown.len(), usize::from(1 + list));
            shown[0].clone()
        };
        assert_eq!(rule(None, 0, 1), "───── ▼ 4 more ─────");
        assert_eq!(rule(None, 0, 0), "───── ▼ 5 more ─────");
        assert_eq!(rule(None, 2, 1), "───── ▲ 2 more ─────");
        assert_eq!(rule(Some(0), 2, 1), "───── ▲ 2 more ─────");
        assert_eq!(rule(Some(4), 2, 1), "───── ▼ 2 more ─────");
    }

    /// DRW-13 (pure supplement, #1481): a cue is bright black, or red and
    /// bold while a session it stands for needs attention, the one whose
    /// line it took included, whatever one in sight or the other way needs;
    /// in monochrome it is bold.
    #[test]
    fn drw_13_the_cue_is_red_and_bold_while_a_session_it_stands_for_needs_attention() {
        let bright = (Color::DarkGray, Modifier::empty());
        let red = (Color::Red, Modifier::BOLD);
        // Rows b and c are in sight, d's only line is the cue's.
        let place = listing(Shape::OneLine, 20, 5);
        let styles = |theme, attention: usize| {
            let mut rows = letters(6);
            rows[attention].state = SessionState::NeedsAttention;
            let buffer = drawn(theme, &rows, (1, place));
            [1, 6].map(|y| {
                let cell = |x| (buffer[(x, y)].fg, buffer[(x, y)].modifier);
                assert_eq!(cell(6), cell(13), "the arrow as the count");
                assert_eq!(buffer[(6, y)].bg, Color::Reset);
                cell(6)
            })
        };
        let ansi = Theme::new(None);
        assert_eq!(styles(ansi, 0), [red, bright]);
        assert_eq!([1, 2].map(|at| styles(ansi, at)), [[bright; 2]; 2]);
        assert_eq!([3, 5].map(|at| styles(ansi, at)), [[bright, red]; 2]);
        let mono = Theme::new(Some(OsStr::new("1")));
        let plain = (Color::Reset, Modifier::empty());
        assert_eq!(styles(mono, 0), [(Color::Reset, Modifier::BOLD), plain]);
    }

    /// DRW-13 (pure supplement, #1481): a session's own text never looks
    /// like a cue, whatever the drawer's size: a line with a cue starts and
    /// ends with a rule or a frame, and one with a name, a title or a
    /// machine never does.
    #[test]
    fn drw_13_no_session_text_looks_like_the_cue() {
        let fake = "─ ▼ 5 more ─";
        let mut rows = letters(3);
        for row in &mut rows {
            row.label = fake.to_owned();
            row.machine = Some(fake.to_owned());
        }
        rows[1].annotations.name = Name::new(fake.to_owned());
        let edged =
            |line: &str| line.starts_with(['─', '▄', '▀']) && line.ends_with(['─', '▄', '▀']);
        for (shape, width, list) in [Shape::Lines, Shape::OneLine]
            .into_iter()
            .flat_map(|shape| (8..40).map(move |width| (shape, width)))
            .flat_map(|(shape, width)| (1..13).map(move |list| (shape, width, list)))
        {
            let place = listing(shape, width, list);
            let shown = lines(&drawn(Theme::new(None), &rows, (0, place)));
            let last = usize::from(place.last_line().y - 1);
            for (at, line) in shown.iter().enumerate() {
                let cue = at == last && place.in_sight(3) < 3;
                let arrow = line.contains('▼');
                assert_eq!(
                    edged(line) && arrow,
                    cue,
                    "{shape:?} {width} {list} {at}: {line}"
                );
            }
        }
    }

    /// DRW-13 and SET-01 (pure supplement, #2054): a cue keeps its own
    /// style on a rule `drawer.separator` styles, so one that stands for a
    /// session needing attention is still told from one that does not; the
    /// rule either side is as set, where it takes a row's place too.
    #[test]
    fn drw_13_the_cue_keeps_its_style_on_a_styled_rule() {
        let config = "[tui.theme.drawer]\n\
             separator = { color = \"green\", bold = true, inverted = true }\n";
        let mut rows = letters(6);
        rows[0].state = SessionState::NeedsAttention;
        let place = listing(Shape::OneLine, 20, 5);
        for (host, rule, gray, red) in [
            (Host::Silent, Color::Green, Color::DarkGray, Color::Red),
            (Host::Monochrome, Color::Reset, Color::Reset, Color::Reset),
        ] {
            let buffer = drawn(themed(config, host), &rows, (2, place));
            let shown = |x, y| (buffer[(x, y)].fg, buffer[(x, y)].modifier);
            let styled = (rule, Modifier::BOLD | Modifier::REVERSED);
            for y in [1, 6] {
                assert_eq!([shown(0, y), shown(19, y)], [styled; 2], "{host:?} {y}");
            }
            let above = (red, Modifier::BOLD);
            assert_eq!([shown(6, 1), shown(13, 1)], [above; 2], "{host:?}");
            let below = (gray, Modifier::empty());
            assert_eq!([shown(6, 6), shown(13, 6)], [below; 2], "{host:?}");
        }
    }
}
