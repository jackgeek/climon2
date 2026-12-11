//! How the large sessions drawer is drawn (sessions-drawer.md, "Large
//! layout"): the search on the first line inside, a bright black line
//! under it, one line per matching row with the status column, the machine
//! column while a relay is remembered and the title; the highlighted row
//! reversed but for its status label, a `▌` marking the selected session;
//! the highlighted row's annotations in the right half, split off by a
//! bright black `│` while there are 60 cells inside; and a hub monitor's
//! status strip, or why the search refused an edit, on the last line.
//! Pure.
use super::{Large, Parts};
use crate::{
    drawer::{BRIGHT_BLACK, Look, Place, frame, marker},
    paint::HostCursor,
    theme,
};
use climon2_monitor::{View, truncate};
use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Modifier, Style},
    widgets::{Clear, Widget},
};
use unicode_width::UnicodeWidthStr;

impl Large {
    /// Draws the drawer in `place`; returns the search's cursor, unless
    /// there is no room for it.
    pub(crate) fn render(
        &self,
        look: &Look<'_>,
        place: Place,
        buffer: &mut Buffer,
    ) -> Option<HostCursor> {
        if place.area.is_empty() {
            return None;
        }
        Clear.render(place.area, buffer);
        frame(look, place, buffer);
        let parts = self.parts(place);
        let line = Style::new().fg(look.theme.colour(BRIGHT_BLACK));
        let edged = place.bordered || look.tint.is_none();
        separator((place, edged), parts, line, buffer);
        self.list(look, parts.list, place, buffer);
        if let Some(pane) = parts.pane {
            divider(pane, line, buffer);
            self.pane(look, pane, buffer);
        }
        let bottom = self.bottom(look.strip);
        text_at(buffer, parts.bottom, &bottom, Style::new());
        self.search_line(parts.search, buffer)
    }

    /// What the last line says: why the latest search edit was refused,
    /// otherwise the strip.
    fn bottom(&self, strip: Option<&str>) -> String {
        if self.refused {
            return format!("Search is limited to {} bytes", self.search.limit());
        }
        strip.unwrap_or_default().to_owned()
    }

    /// The matching rows in view, each after the marker's column: a status
    /// column as wide as the widest status label, an inverted one padded
    /// with a space each side, then a space, a machine column as wide as
    /// the widest machine and a space while there is one, then the title.
    fn list(&self, look: &Look<'_>, list: Rect, place: Place, buffer: &mut Buffer) {
        let rows = look.rows;
        let labels: Vec<String> = rows.iter().map(|row| label(look, row)).collect();
        let status = widest(labels.iter().map(String::as_str));
        let machine = widest(rows.iter().filter_map(|row| row.machine.as_deref()));
        let matching = self.matching(rows);
        let first = self.first(matching.len(), place);
        for (line, row) in list.rows().zip(matching.into_iter().skip(first)) {
            let label = label(look, row);
            let machine = row.machine.as_deref().map(|name| padded(name, machine));
            let text = format!(
                "{}{}{}",
                padded(&label, status),
                machine.unwrap_or_default(),
                row.label
            );
            self.row(look, row, (line, &text, label.width()), buffer);
        }
    }

    /// One row's `text` on `line`: reversed while highlighted but for its
    /// status label, its first `label` cells, which take its state's style
    /// alone; marked and its title bold while selected.
    fn row(
        &self,
        look: &Look<'_>,
        row: &View,
        (line, text, label): (Rect, &str, usize),
        buffer: &mut Buffer,
    ) {
        let highlighted = self.highlight.as_ref() == Some(&row.id);
        let selected = look.selected == Some(&row.id);
        let style = [Style::new(), Style::new().reversed()][usize::from(highlighted)];
        let bold = [Modifier::empty(), Modifier::BOLD][usize::from(selected)];
        buffer.set_style(line, style);
        let after = Rect {
            x: line.x + 1,
            width: line.width.saturating_sub(1),
            ..line
        };
        text_at(buffer, after, text, style.add_modifier(bold));
        let width = u16::try_from(label).unwrap_or(u16::MAX);
        let label = Rect {
            width: width.min(after.width),
            ..after
        };
        theme::restyle(buffer, label, look.theme.status(row.state));
        if selected {
            marker(look.theme, line, buffer);
        }
    }

    /// The highlighted row's annotations, read-only, one cell in from the
    /// divider: its name, or `Unnamed`, then its note, or `No note`.
    /// Sessions have neither until annotations are built (#861).
    fn pane(&self, look: &Look<'_>, pane: Rect, buffer: &mut Buffer) {
        if self.highlighted(look.rows).is_none() {
            return;
        }
        let inside = Rect {
            x: pane.x + 1,
            width: pane.width.saturating_sub(1),
            ..pane
        };
        let italic = Style::new().add_modifier(Modifier::ITALIC);
        for (line, text) in inside.rows().zip(["Unnamed", "No note"]) {
            text_at(buffer, line, text, italic);
        }
    }

    /// The search text after the marker's column, scrolled to keep its
    /// cursor in view; returns the cursor, unless the line has no room.
    fn search_line(&self, area: Rect, buffer: &mut Buffer) -> Option<HostCursor> {
        let area = Rect {
            x: area.x + 1,
            width: area.width.saturating_sub(1),
            ..area
        };
        if area.is_empty() {
            return None;
        }
        let (shown, cursor) = self.search.shown(usize::from(area.width));
        buffer.set_stringn(area.x, area.y, shown, usize::from(area.width), Style::new());
        Some(HostCursor {
            column: area.x + cursor as u16,
            row: area.y,
            style: 0,
        })
    }
}

/// The bright black line under the search, joined to the drawer's edge
/// with `┤` while it has one (a border, or with chrome off the edge
/// against the session), to a border with `├`, and to the divider with
/// `┬`.
fn separator((place, edged): (Place, bool), parts: Parts, line: Style, buffer: &mut Buffer) {
    let area = parts.separator;
    if area.is_empty() {
        return;
    }
    let cells = usize::from(area.width);
    buffer.set_stringn(area.x, area.y, "─".repeat(cells), cells, line);
    if place.bordered {
        buffer.set_string(place.area.x, area.y, "├", line);
    }
    if edged {
        buffer.set_string(place.area.right() - 1, area.y, "┤", line);
    }
    if let Some(pane) = parts.pane {
        buffer.set_string(pane.x - 1, area.y, "┬", line);
    }
}

/// The bright black `│` left of `pane`, down the list.
fn divider(pane: Rect, line: Style, buffer: &mut Buffer) {
    for y in pane.y..pane.bottom() {
        buffer.set_string(pane.x - 1, y, "│", line);
    }
}

/// `row`'s status label as the list shows it: an inverted one with a space
/// each side.
fn label(look: &Look<'_>, row: &View) -> String {
    let style = look.theme.status(row.state);
    if style.add_modifier.contains(Modifier::REVERSED) {
        format!(" {} ", row.status)
    } else {
        row.status.clone()
    }
}

/// The display cells of the widest of `texts`.
fn widest<'a>(texts: impl Iterator<Item = &'a str>) -> usize {
    texts.map(UnicodeWidthStr::width).max().unwrap_or_default()
}

/// `text` padded with spaces to `cells` display cells, then a space.
fn padded(text: &str, cells: usize) -> String {
    let pad = cells.saturating_sub(text.width());
    format!("{text}{} ", " ".repeat(pad))
}

/// `text` on the one-row `area`, ending in `…` when it does not fit, never
/// splitting a wide character.
fn text_at(buffer: &mut Buffer, area: Rect, text: &str, style: Style) {
    if area.is_empty() {
        return;
    }
    let cells = usize::from(area.width);
    buffer.set_stringn(area.x, area.y, truncate(text, cells), cells, style);
}
