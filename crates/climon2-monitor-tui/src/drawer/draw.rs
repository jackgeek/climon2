//! How the small sessions drawer is drawn (sessions-drawer.md, "What a row
//! shows"): each row a status line, its title and a separator; the
//! highlighted row reversed but for its status label; a `▌` marking the
//! selected session; a rule along its top, and the tint or an edge where
//! no session frame sets it apart. Pure.
use super::{Edge, Place, SessionsDrawer, lines};
use crate::{
    dialog,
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
/// The selected session's marker.
const MARKER: &str = "▌";
/// The marker's colour while sessions have no colour of their own.
const MARKER_COLOUR: Color = Color::Magenta;

/// What the drawer draws with: the rows, the theme, the chrome-off tint
/// and the selected session.
pub(crate) struct Look<'a> {
    pub(crate) rows: &'a [View],
    pub(crate) theme: Theme,
    pub(crate) tint: Option<Color>,
    /// The line of every dialog, the large drawer's included.
    pub(crate) line: Color,
    pub(crate) selected: Option<&'a SessionAt>,
    /// A hub monitor's status strip for the large drawer's highlight.
    pub(crate) strip: Option<&'a str>,
}

impl Look<'_> {
    /// The selected session's colour, as drawn (#861).
    pub(crate) fn colour(&self) -> Option<Color> {
        let selected = self.selected?;
        let row = self.rows.iter().find(|row| row.id == *selected)?;
        row.annotations.color.map(crate::annotations::draw_colour)
    }

    /// How the large drawer is drawn as a dialog, `lined` or not.
    pub(super) fn dialog(&self, lined: bool) -> dialog::Look {
        dialog::Look {
            lined,
            line: self.line,
            tint: self.tint,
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
        let list = place.list();
        let first = self.first(look.rows, place);
        let mut y = list.y;
        for row in look.rows.iter().skip(first) {
            if y >= list.bottom() {
                break;
            }
            let lines = Rect {
                y,
                height: lines(row).min(list.bottom() - y),
                ..list
            };
            self.row(look, row, lines, buffer);
            y += lines.height;
        }
    }

    /// One row in `lines`: status, any name in the session's colour, title
    /// and separator, reversed while highlighted but for the status label,
    /// marked while selected.
    fn row(&self, look: &Look<'_>, row: &View, lines: Rect, buffer: &mut Buffer) {
        let highlighted = self.highlight.as_ref() == Some(&row.id);
        let selected = look.selected == Some(&row.id);
        if highlighted {
            buffer.set_style(lines, Style::new().reversed());
        }
        let text = Rect {
            x: lines.x + 1,
            width: lines.width.saturating_sub(1),
            height: 1,
            ..lines
        };
        status((look.theme, highlighted), row, text, buffer);
        let title =
            Style::new().add_modifier([Modifier::empty(), Modifier::BOLD][usize::from(selected)]);
        let cells = usize::from(text.width);
        let name = row.annotations.name.as_ref().map(|name| {
            let style = coloured(look.theme, &row.annotations);
            (truncate(name.as_str(), cells).into_owned(), style)
        });
        let separator = look.theme.separator();
        let below = [
            name,
            Some((truncate(&row.label, cells).into_owned(), title)),
            Some(("─".repeat(cells), separator)),
        ];
        let rows = (text.y + 1..lines.bottom()).zip(below.into_iter().flatten());
        for (y, (shown, style)) in rows {
            buffer.set_stringn(text.x, y, shown, cells, style);
        }
        if selected {
            marker(look, lines, buffer);
        }
    }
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

/// The selected session's `▌` on each of its lines, in the drawer's first
/// inner column, never reversed: in the session's colour, magenta without
/// one (#861).
pub(super) fn marker(look: &Look<'_>, lines: Rect, buffer: &mut Buffer) {
    let colour = look.colour().unwrap_or(MARKER_COLOUR);
    let style = Style::new().fg(look.theme.colour(colour));
    for y in lines.y..lines.bottom() {
        let column = Rect::new(lines.x, y, 1, 1);
        theme::restyle(buffer, column, style);
        buffer.set_string(lines.x, y, MARKER, style);
    }
}

/// The status line in `area`: the label on the left in its state's style
/// alone, padded one space each side, and for a remote session its machine
/// on the right with one space after it, at least one space between. The
/// machine is cut first, then the label, each with `…`. The machine is
/// plain bright black text, never a chip (chrome.md, "The machine chip"),
/// and on the `highlighted` row plain text in the row's own style.
fn status((theme, highlighted): (Theme, bool), row: &View, area: Rect, buffer: &mut Buffer) {
    let style = theme.status(row.state);
    let cells = usize::from(area.width);
    let label = row.status.width() + 2;
    let machine = row
        .machine
        .as_deref()
        .filter(|machine| *machine != LOCAL)
        .map(|machine| (machine, cells.saturating_sub(label + 2)))
        .filter(|(_, room)| *room != 0);
    if let Some((machine, room)) = machine {
        let shown = truncate(machine, room);
        let x = area.right() - 1 - shown.width() as u16;
        let quiet = [theme.machine_text(), Style::new()][usize::from(highlighted)];
        buffer.set_stringn(x, area.y, shown, room, quiet);
    }
    let text = truncate(&row.status, cells.saturating_sub(2));
    let padded = theme::padded(&text);
    let width = padded.width().min(cells) as u16;
    buffer.set_stringn(area.x, area.y, padded, cells, Style::new());
    theme::restyle(buffer, Rect { width, ..area }, style);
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
        Edge::Ruled { framed } => {
            if !framed {
                set_apart(look, area, line, buffer);
            }
            let width = usize::from(area.width);
            let rule = look.theme.separator();
            buffer.set_stringn(area.x, area.y, "─".repeat(width), width, rule);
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
