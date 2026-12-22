//! How the small sessions drawer is drawn (sessions-drawer.md, "What a row
//! shows"): each row its name and status, a blank line, and its title and
//! machine, then a rule; the highlighted row reversed but for its status
//! label; the selected row framed in half blocks like a tab; a rule along
//! the top, and the tint or an edge where no session frame sets the drawer
//! apart. Where each row goes is [`super::rows`]'s. Pure.
use super::{
    Edge, Place, SessionsDrawer,
    rows::{Slot, ends},
};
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
        let first = self.first(look.rows, place);
        for (row, slot) in look.rows.iter().skip(first).zip(place.slots()) {
            self.row(look, row, slot, buffer);
        }
    }

    /// One row in `slot`: its first line, a blank line, its third line and
    /// its rule. The highlight reverses its lines inside the margins, but
    /// for the status label; the selected row is framed like a tab, over
    /// the rules above and below it.
    fn row(&self, look: &Look<'_>, row: &View, slot: Slot, buffer: &mut Buffer) {
        if self.highlight.as_ref() == Some(&row.id) {
            buffer.set_style(slot.inside(), Style::new().reversed());
        }
        let selected = look.selected == Some(&row.id);
        texts(look.theme, row, (slot, selected), buffer);
        if let Some(rule) = slot.rule() {
            ruled(look.theme, rule, buffer);
        }
        if selected {
            tab(look.frame(), slot, buffer);
        }
    }
}

/// The first and third lines of a row in `slot`, as far as the list shows
/// them, clear of its frame while `selected`.
fn texts(theme: Theme, row: &View, (slot, selected): (Slot, bool), buffer: &mut Buffer) {
    if let Some(line) = slot.text(0, selected) {
        first(theme, row, line, buffer);
    }
    if let Some(line) = slot.text(2, selected) {
        third(theme, row, (line, selected), buffer);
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
/// machine at the right in bright black. The machine is cut first, to no
/// less than [`LEAST_MACHINE`] cells, then the title.
fn third(theme: Theme, row: &View, (line, selected): (Rect, bool), buffer: &mut Buffer) {
    let named = row.annotations.name.is_some();
    let title = ["", row.label.as_str()][usize::from(named)];
    let machine = row.machine.as_deref().filter(|name| *name != LOCAL);
    let machine = machine.unwrap_or_default();
    let room = usize::from(line.width).saturating_sub(title.width() + usize::from(named));
    let machine = truncate(machine, room.max(LEAST_MACHINE));
    let (left, right) = ends(line, machine.width());
    let style = [Style::new(), theme.selected_title()][usize::from(selected)];
    put(buffer, left, title, style);
    let style = Style::new().fg(theme.colour(BRIGHT_BLACK));
    put(buffer, right, &machine, style);
}

/// `text` on the one-row `area`, cut with `…` where it does not fit.
fn put(buffer: &mut Buffer, area: Rect, text: &str, style: Style) {
    let cells = usize::from(area.width);
    if cells > 0 {
        buffer.set_stringn(area.x, area.y, truncate(text, cells), cells, style);
    }
}

/// The selected row's frame round `slot`, in `line`: `▄` over the rule above
/// it, `▀` over its own, `█` at each side, and `▶ ◀` just inside on its
/// middle line. Beside the session frame it joins that like a tab.
fn tab(line: Style, slot: Slot, buffer: &mut Buffer) {
    let Rect { x, y, width, .. } = slot.lines;
    let across = usize::from(width);
    let last = slot.lines.right() - 1;
    buffer.set_stringn(x, y - 1, "▄".repeat(across), across, line);
    for side in slot.lines.rows() {
        buffer.set_string(x, side.y, "█", line);
        buffer.set_string(last, side.y, "█", line);
    }
    if let Some(middle) = slot.text(1, false).filter(|middle| middle.width > 1) {
        buffer.set_string(middle.x, middle.y, "▶", line);
        buffer.set_string(middle.right() - 1, middle.y, "◀", line);
    }
    if let Some(rule) = slot.rule() {
        buffer.set_stringn(x, rule.y, "▀".repeat(across), across, line);
    }
}

/// A `─` rule across the one-row `area`, `drawer.separator`.
fn ruled(theme: Theme, area: Rect, buffer: &mut Buffer) {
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
        Edge::Ruled { framed } => {
            if !framed {
                set_apart(look, area, line, buffer);
            }
            ruled(look.theme, Rect { height: 1, ..area }, buffer);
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
