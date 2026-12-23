//! How the small sessions drawer is drawn (sessions-drawer.md, "What a row
//! shows"): each row its name and status, a blank line, and its title and
//! machine, then a rule, or on a short host its name and status alone; the
//! highlighted row [highlighted](crate::highlight)
//! while the drawer has the keys; the selected row framed in half blocks like a tab; a rule along
//! the top, and the tint or an edge where no session frame sets the drawer
//! apart. Where each row goes is [`super::rows`]'s. Pure.
use super::{
    Edge, Place, SessionsDrawer, Shape,
    blocks::block,
    out_of_sight::cues,
    rows::{Slot, ends},
};
use crate::{
    backdrop::Backdrop,
    dialog,
    highlight::{Highlight, lit},
    paint::HostCursor,
    theme::{self, Theme},
};
use climon2_monitor::{LOCAL, SessionAt, View, truncate};
use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Color, Modifier, Style},
    widgets::{Clear, Widget},
};
use unicode_width::UnicodeWidthStr;

/// Bright black, palette index 8 (SGR 90).
const BRIGHT_BLACK: Color = Color::DarkGray;
/// The least cells a row's machine is cut to before its title is cut too.
const LEAST_MACHINE: usize = 4;

/// What the drawer draws with: the rows, the theme, the chrome-off tint
/// and the selected session.
pub(crate) struct Look<'a> {
    pub(crate) rows: &'a [View],
    pub(crate) theme: Theme,
    pub(crate) tint: Option<Color>,
    /// The line of every dialog, the large drawer's included.
    pub(crate) line: Color,
    /// The track of the sessions list's scroll bar.
    pub(crate) track: Color,
    pub(crate) selected: Option<&'a SessionAt>,
    /// Whether the keys go to the small drawer, which only then shows its
    /// highlight.
    pub(crate) keys: bool,
    /// A hub monitor's status strip for the large drawer's highlight.
    pub(crate) strip: Option<&'a str>,
    /// Whether the highlighted session's daemon cannot store annotations,
    /// which the large drawer's pane then says.
    pub(crate) unsupported: bool,
}

impl Look<'_> {
    /// The selected session's colour, as drawn (#861).
    pub(crate) fn colour(&self) -> Option<Color> {
        let selected = self.selected?;
        let row = self.rows.iter().find(|row| row.id == *selected)?;
        row.annotations.color.map(crate::annotations::draw_colour)
    }

    /// The line of the selected session's marks: its colour, or that of
    /// `tui.theme.drawer.selected` without one.
    pub(super) fn frame(&self) -> Style {
        self.theme.frame(self.colour())
    }

    /// How the large drawer is drawn as a dialog, `lined` or not.
    pub(super) fn dialog(&self, lined: bool) -> dialog::Look {
        dialog::Look {
            lined,
            line: self.line,
            title: self.theme.drawer_title(),
            tint: self.tint,
            // The screen darkens what lies behind this one, which slides
            // and is drawn on its own.
            backdrop: Backdrop::NONE,
            track: self.track,
        }
    }
}

impl SessionsDrawer {
    /// Draws the open drawer in `place`, small or large; returns the large
    /// drawer's search cursor.
    pub(crate) fn render(
        &self,
        look: &Look<'_>,
        place: Place,
        buffer: &mut Buffer,
    ) -> Option<HostCursor> {
        if let Some(large) = &self.large {
            return large.render(look, place, buffer);
        }
        if self.open {
            self.drawn(look, place, buffer);
        }
        None
    }

    /// Draws the small drawer in `place`, open or not: a closed drawer is
    /// drawn as it slides out (#860).
    pub(crate) fn drawn(&self, look: &Look<'_>, place: Place, buffer: &mut Buffer) {
        let area = place.area;
        if area.is_empty() {
            return;
        }
        Clear.render(area, buffer);
        frame(look, place, buffer);
        let first = self.first(look.rows, place);
        let rows = &look.rows[first..];
        for (row, slot) in rows.iter().zip(place.clear(rows.len()).slots()) {
            self.row(look, row, slot, buffer);
        }
        cues(look, (first, place), buffer);
    }

    /// One row in `slot`, as its shape says: its lines and its rule, or its
    /// block. The highlight fills its
    /// lines inside the margins, or the block's whole line, while the drawer
    /// has the keys; the selected row is framed like a tab, over the rules
    /// above and below it, or its block marked.
    fn row(&self, look: &Look<'_>, row: &View, slot: Slot, buffer: &mut Buffer) {
        let highlighted = look.keys && self.highlight.as_ref() == Some(&row.id);
        let highlight = highlighted.then(|| look.theme.drawer_highlight());
        let selected = look.selected == Some(&row.id);
        let reversed = highlight.is_some_and(Highlight::reverses);
        lit(highlight, slot.inside(), buffer, |buffer| {
            match slot.shape {
                Shape::Blocks => block(look, row, (slot, selected), buffer),
                Shape::Lines | Shape::OneLine => {
                    lines((look, reversed), row, (slot, selected), buffer)
                }
            };
        });
    }
}

/// The small drawer's row: its texts, its rule and, while `selected`, its
/// frame, on a highlighted row drawn `reversed` or not.
fn lines(
    (look, reversed): (&Look<'_>, bool),
    row: &View,
    (slot, selected): (Slot, bool),
    buffer: &mut Buffer,
) {
    texts((look.theme, reversed), row, (slot, selected), buffer);
    if let Some(rule) = slot.rule() {
        ruled(look.theme, rule, buffer);
    }
    if selected {
        tab(look.frame(), slot, buffer);
    }
}

/// The first and third lines of a row in `slot`, as far as the list shows
/// them, clear of its frame while `selected`, on a highlighted row drawn
/// `reversed` or not.
fn texts(
    (theme, reversed): (Theme, bool),
    row: &View,
    (slot, selected): (Slot, bool),
    buffer: &mut Buffer,
) {
    if let Some(line) = slot.text(0, selected) {
        first(theme, row, line, buffer);
    }
    if let Some(line) = slot.text(2, selected) {
        third((theme, reversed), row, (line, selected), buffer);
    }
}

/// A row's first line: its name bold in the session's colour, or an unnamed
/// session's title bold, and its status label at the right, which takes its
/// state's style alone. The label is cut only where it does not fit alone.
fn first(theme: Theme, row: &View, line: Rect, buffer: &mut Buffer) {
    let status = truncate(&row.status, usize::from(line.width).saturating_sub(2));
    let label = theme::padded(&status);
    let (left, right) = ends(line, label.width());
    let name = row.annotations.name.as_ref();
    let shown = name.map_or(row.label.as_str(), |name| name.as_str());
    let style = name.map_or(Style::new(), |_| coloured(theme, &row.annotations));
    put(buffer, left, shown, style.add_modifier(Modifier::BOLD));
    put(buffer, right, &label, Style::new());
    theme::restyle(buffer, right, theme.status(row.state));
}

/// A row's third line: a named session's title at the left, in the style of
/// `tui.theme.drawer.selected` while `selected`, and a remote session's
/// machine at the right as plain bright black text, never a chip
/// (chrome.md, "The machine chip"), and on a row drawn `reversed` in the
/// row's own style, so that it is no run apart there either. The machine is
/// cut first, to no less than [`LEAST_MACHINE`] cells, then the title.
fn third(
    (theme, reversed): (Theme, bool),
    row: &View,
    (line, selected): (Rect, bool),
    buffer: &mut Buffer,
) {
    let named = row.annotations.name.is_some();
    let title = ["", row.label.as_str()][usize::from(named)];
    let machine = row.machine.as_deref().filter(|name| *name != LOCAL);
    let machine = machine.unwrap_or_default();
    let room = usize::from(line.width).saturating_sub(title.width() + usize::from(named));
    let machine = truncate(machine, room.max(LEAST_MACHINE));
    let (left, right) = ends(line, machine.width());
    let style = [Style::new(), theme.selected_title()][usize::from(selected)];
    put(buffer, left, title, style);
    let quiet = [theme.machine_text(), Style::new()][usize::from(reversed)];
    put(buffer, right, &machine, quiet);
}

/// `text` on the one-row `area`, cut with `…` where it does not fit.
fn put(buffer: &mut Buffer, area: Rect, text: &str, style: Style) {
    let cells = usize::from(area.width);
    buffer.set_stringn(area.x, area.y, truncate(text, cells), cells, style);
}

/// The selected row's frame round `slot`, in `line`: `▄` over the rule above
/// it, `▀` over its own, `█` at each side, and `▶ ◀` just inside on its
/// middle line, which a row of one line has not. Beside the session frame it
/// joins that like a tab.
fn tab(line: Style, slot: Slot, buffer: &mut Buffer) {
    let Rect { x, y, width, .. } = slot.lines;
    // It lies over the rules, of whose style nothing shows through: the
    // drawer's background is that of the cell at the row's edge.
    let bare = Style::reset().bg(buffer[(x, y)].bg);
    let rules = [
        Some(Rect {
            y: y - 1,
            height: 1,
            ..slot.lines
        }),
        slot.rule(),
    ];
    for rule in rules.into_iter().flatten() {
        buffer.set_style(rule, bare);
    }
    let across = usize::from(width);
    let last = slot.lines.right() - 1;
    buffer.set_stringn(x, y - 1, "▄".repeat(across), across, line);
    for side in slot.lines.rows() {
        buffer.set_string(x, side.y, "█", line);
        buffer.set_string(last, side.y, "█", line);
    }
    if let Some(middle) = slot.text(1, false) {
        buffer.set_string(middle.x, middle.y, "▶", line);
        buffer.set_string(middle.right() - 1, middle.y, "◀", line);
    }
    if let Some(rule) = slot.rule() {
        buffer.set_stringn(x, rule.y, "▀".repeat(across), across, line);
    }
}

/// A `─` rule across the top row of `area`, `drawer.separator`.
pub(super) fn ruled(theme: Theme, area: Rect, buffer: &mut Buffer) {
    let width = usize::from(area.width);
    let rule = "─".repeat(width);
    buffer.set_stringn(area.x, area.y, rule, width, theme.separator());
}

/// The style of a session's name: text in its colour, or the default
/// without one (#861).
pub(super) fn coloured(
    theme: Theme,
    annotations: &climon2_monitor::annotations::Annotations,
) -> Style {
    let colour = annotations.color.map(crate::annotations::draw_colour);
    colour.map_or(Style::new(), |colour| theme.text(colour))
}

/// The drawer's frame alone in `place`, with nothing in it: the drawer
/// as it moves between small and large (#911).
pub(crate) fn empty(look: &Look<'_>, place: Place, buffer: &mut Buffer) {
    Clear.render(place.area, buffer);
    frame(look, place, buffer);
}

/// The drawer's frame in `place`: the large drawer's is a dialog's, titled
/// `sessions`; the small drawer has a bright black `─` rule along its top
/// under the band's heading, and with chrome off, or under 8 rows, the
/// tint as well, or a bright black `│` edge against the session where there
/// is none.
pub(super) fn frame(look: &Look<'_>, place: Place, buffer: &mut Buffer) {
    let area = place.area;
    let line = Style::new().fg(look.theme.colour(BRIGHT_BLACK));
    match place.edge {
        Edge::Dialog { lined } => {
            look.dialog(lined).draw(area, "sessions", buffer);
        }
        Edge::Ruled { framed, .. } => {
            if !framed {
                set_apart(look, area, line, buffer);
            }
            ruled(look.theme, area, buffer);
        }
    }
}

/// The tint over `area`, or a `│` edge in `line` down its right where
/// there is none: chrome off.
fn set_apart(look: &Look<'_>, area: Rect, line: Style, buffer: &mut Buffer) {
    match look.tint {
        Some(tint) => buffer.set_style(area, Style::new().bg(tint)),
        None => {
            let x = area.right() - 1;
            for y in area.y..area.bottom() {
                buffer.set_string(x, y, "│", line);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{id, letters};
    use super::*;
    use crate::theme::tests::{BRIGHT, BRIGHT_RUNNING, Host, bright, themed};
    use climon2_core::config::tui::Width;

    /// The focused drawer 20 wide, with chrome off, on the tint `tint`: two
    /// `Running` rows, the second highlighted and the `selected`th framed;
    /// it has the `keys` or not.
    fn drawn(selected: usize, tint: Option<Color>, keys: bool) -> Buffer {
        let rows = letters(2);
        let mut drawer = SessionsDrawer::new(false, Width::Cells(20));
        drawer.step(&rows, Some(&id(1)));
        let look = Look {
            rows: &rows,
            theme: bright(),
            tint,
            line: Color::DarkGray,
            track: Color::DarkGray,
            selected: Some(&id(selected)),
            keys,
            strip: None,
            unsupported: false,
        };
        let place = Place {
            area: Rect::new(0, 0, 20, 9),
            edge: Edge::Ruled {
                framed: false,
                shape: Shape::Lines,
            },
        };
        let mut buffer = Buffer::empty(place.area);
        drawer.render(&look, place, &mut buffer);
        buffer
    }

    /// DRW-02 (pure supplement, #1477): where the host allows, the
    /// highlighted row's three lines are brightened inside the margins,
    /// `▶ ◀` on the selected row too, never a rule, the frame or another
    /// row; every character keeps its colour and `Running`'s fill brightens
    /// with the row, on a tint as well.
    #[test]
    fn drw_02_the_highlighted_row_brightens_inside_its_margins() {
        for tint in [None, Some(Color::Rgb(16, 16, 16))] {
            for selected in [0, 1] {
                let buffer = drawn(selected, tint, true);
                let plain = drawn(selected, tint, false);
                // The label ends a cell sooner inside the frame.
                let label = 9 - selected as u16..18 - selected as u16;
                for (y, x) in (0..9).flat_map(|y| (0..20).map(move |x| (y, x))) {
                    let (now, was) = (&buffer[(x, y)], &plain[(x, y)]);
                    let inside = (5..8).contains(&y) && (1..18).contains(&x);
                    let fill = [BRIGHT, BRIGHT_RUNNING];
                    let fill = fill[usize::from(y == 5 && label.contains(&x))];
                    let wanted = [was.bg, fill][usize::from(inside)];
                    assert_eq!(now.bg, wanted, "{x},{y} {selected} {tint:?}");
                    let kept = (now.symbol(), now.fg, now.modifier);
                    assert_eq!(kept, (was.symbol(), was.fg, was.modifier), "{x},{y}");
                }
            }
        }
    }

    /// DRW-02 (pure supplement, #1489): with no sessions the drawer, small
    /// or collapsed, is blank under its rule, with the keys too.
    #[test]
    fn drw_02_with_no_sessions_the_drawer_is_blank() {
        for shape in [Shape::Lines, Shape::Blocks] {
            let look = Look {
                rows: &[],
                theme: bright(),
                tint: None,
                line: Color::DarkGray,
                track: Color::DarkGray,
                selected: None,
                keys: true,
                strip: None,
                unsupported: false,
            };
            let place = Place {
                area: Rect::new(0, 0, 5, 6),
                edge: Edge::Ruled {
                    framed: true,
                    shape,
                },
            };
            let mut buffer = Buffer::empty(place.area);
            SessionsDrawer::new(true, Width::Cells(20)).render(&look, place, &mut buffer);
            let rule = Buffer::with_lines(["─────", "", "", "", "", ""]);
            for (cell, wanted) in buffer.content.iter().zip(&rule.content) {
                assert_eq!((cell.symbol(), cell.bg), (wanted.symbol(), Color::Reset));
            }
        }
    }

    /// STA-10 and DRW-02 (pure supplement, #1474, #1477): on a brightened
    /// row a remote session's machine is plain bright black text on the
    /// row's own background, so it is no run apart there either.
    #[test]
    fn sta_10_the_machine_on_a_brightened_row_is_plain_text() {
        let mut rows = letters(1);
        rows[0].machine = Some("laptop".to_owned());
        let mut drawer = SessionsDrawer::new(false, Width::Cells(20));
        drawer.step(&rows, Some(&id(0)));
        let look = Look {
            rows: &rows,
            theme: bright(),
            tint: None,
            line: Color::DarkGray,
            track: Color::DarkGray,
            selected: None,
            keys: true,
            strip: None,
            unsupported: false,
        };
        let place = Place {
            area: Rect::new(0, 0, 20, 5),
            edge: Edge::Ruled {
                framed: true,
                shape: Shape::Lines,
            },
        };
        let mut buffer = Buffer::empty(place.area);
        drawer.render(&look, place, &mut buffer);
        let cells: Vec<_> = (13..19).map(|x| &buffer[(x, 3)]).collect();
        let text: String = cells.iter().map(|cell| cell.symbol()).collect();
        assert_eq!(text, "laptop");
        for cell in cells {
            let shown = (cell.fg, cell.bg, cell.modifier);
            assert_eq!(shown, (Color::DarkGray, BRIGHT, Modifier::empty()));
        }
    }

    /// DRW-02 (pure supplement, #1477): without the keys the drawer shows
    /// no highlight, though it remembers the row.
    #[test]
    fn drw_02_no_highlight_shows_without_the_keys() {
        let buffer = drawn(0, None, false);
        assert!(buffer.content.iter().all(|cell| cell.bg != BRIGHT));
        let resting = |x| buffer[(x, 5)].bg;
        assert_eq!(
            (resting(1), resting(10)),
            (Color::Reset, Color::Rgb(0, 60, 30))
        );
    }

    /// DRW-02 and SET-01 (pure supplement, #2054): `drawer.separator`
    /// styles the rule along the drawer's top and the one after each row,
    /// on the tint or without one, and nothing else: the selected row's
    /// frame lies over the rules in its own style, on the drawer's own
    /// background.
    #[test]
    fn drw_02_the_separator_setting_styles_every_rule_and_not_the_frame() {
        let config = "[tui.theme.drawer]\n\
             separator = { color = \"green\", bold = true, italic = true, fill = true }\n\
             title = { color = \"red\" }\n";
        let rows = letters(3);
        let drawer = SessionsDrawer::new(true, Width::Cells(20));
        for tint in [None, Some(Color::Rgb(16, 16, 16))] {
            let look = Look {
                rows: &rows,
                theme: themed(config, Host::Bright),
                tint,
                line: Color::DarkGray,
                track: Color::DarkGray,
                selected: Some(&id(1)),
                keys: false,
                strip: None,
                unsupported: false,
            };
            let place = Place {
                area: Rect::new(0, 0, 20, 13),
                edge: Edge::Ruled {
                    framed: tint.is_none(),
                    shape: Shape::Lines,
                },
            };
            let mut buffer = Buffer::empty(place.area);
            drawer.render(&look, place, &mut buffer);
            let shown = |y| {
                let cell = &buffer[(5, y)];
                (cell.symbol(), cell.fg, cell.bg, cell.modifier)
            };
            let bold = Modifier::BOLD | Modifier::ITALIC;
            let rule = ("─", Color::Green, Color::Rgb(0, 60, 30), bold);
            assert_eq!([shown(0), shown(12)], [rule; 2]);
            let resting = tint.unwrap_or_default();
            let edge = |symbol| (symbol, Color::DarkGray, resting, Modifier::empty());
            assert_eq!([shown(4), shown(8)], [edge("▄"), edge("▀")]);
            let green = buffer.content.iter().filter(|cell| cell.symbol() != "─");
            assert!(green.clone().all(|cell| cell.modifier & bold != bold));
            assert!(green.clone().all(|cell| cell.fg != Color::Red));
        }
    }

    /// CHR-11 and SET-01 (pure supplement, #2054): `drawer.title` styles
    /// the sessions list's title, in the dialog's line or without one; its
    /// line and rules stay the dialog's.
    #[test]
    fn chr_11_the_title_setting_styles_the_sessions_lists_title() {
        let config = "[tui.theme.drawer]\nseparator = { color = \"red\" }\n\
             title = { color = \"green\", bold = false, inverted = true }\n";
        for (lined, plain) in [(true, "─"), (false, " ")] {
            let look = Look {
                rows: &[],
                theme: themed(config, Host::Silent),
                tint: None,
                line: Color::DarkGray,
                track: Color::DarkGray,
                selected: None,
                keys: true,
                strip: None,
                unsupported: false,
            };
            let place = Place {
                area: Rect::new(0, 0, 30, 9),
                edge: Edge::Dialog { lined },
            };
            let mut buffer = Buffer::empty(place.area);
            empty(&look, place, &mut buffer);
            let row = (0..30).map(|x| &buffer[(x, 0)]);
            let titled = |cell: &&&ratatui::buffer::Cell| {
                (cell.fg, cell.modifier) == (Color::Green, Modifier::REVERSED)
            };
            let row: Vec<_> = row.collect();
            let title: String = row
                .iter()
                .filter(titled)
                .map(|cell| cell.symbol())
                .collect();
            assert_eq!(title.trim(), "sessions");
            assert_eq!(row[20].symbol(), plain);
            assert_eq!(row[20].modifier, Modifier::empty());
            assert!(buffer.content.iter().all(|cell| cell.fg != Color::Red));
        }
    }
}
