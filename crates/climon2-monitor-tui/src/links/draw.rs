//! How the links dialog looks (#474, items 2 to 5 and 8 to 13): a box
//! titled `Links` holding the table of relays (name, state, release,
//! address and when each last linked) with the highlighted row reversed,
//! the detail strip under it, and the key bar; with no relays, what a
//! relay is and how to get a PIN. An open form is a box of its own over
//! it. Every text is clipped to the room it has, and every relay's text
//! arrives from the monitor library already shown literally.
use super::{
    LinksDialog,
    forms::{Editing, Forgetting, Form, Naming, Pairing},
};
use crate::{
    selector::{DELETE_KEY, select_key},
    theme::Theme,
};
use climon2_core::keys::ControlKey;
use climon2_monitor::{RelayView, truncate};
use ratatui::{
    buffer::Buffer,
    layout::{Constraint, Rect},
    style::Style,
    text::{Line, Span},
    widgets::{Block, Clear, Padding, Paragraph, Widget},
};
use unicode_width::UnicodeWidthStr;

/// With no relays (#474, item 5).
const EMPTY: [&str; 4] = [
    "No relays are remembered.",
    "A relay serves another machine's sessions to this monitor.",
    "To pair with one, run c2 relay on that machine and press p there",
    "for a PIN, then press p here and type the relay's address and PIN.",
];

/// The table's columns: each heading and the most cells it takes.
const COLUMNS: [(&str, usize); 5] = [
    ("NAME", 20),
    ("STATE", 12),
    ("VERSION", 16),
    ("ADDRESS", 28),
    ("LAST LINKED", 11),
];

/// The widest the dialog grows: its table's widest row.
const WIDEST: u16 = 100;

impl LinksDialog {
    /// Draws the dialog over `area` of `buffer`, `relays` listed, while it
    /// is open; then its open form over it. Returns where it drew the
    /// Forget confirmation, which a toast keeps clear of (#859).
    pub(crate) fn render(
        &self,
        (relays, theme): (&[RelayView], Theme),
        area: Rect,
        buffer: &mut Buffer,
    ) -> Option<Rect> {
        if !self.open {
            return None;
        }
        let room = usize::from(area.width.min(WIDEST).saturating_sub(4));
        let lines = self.lines((relays, theme), room);
        boxed(" Links ", lines, area, buffer);
        let form = self.form.as_ref()?;
        let drawn = boxed(form.title(), form.lines(self.prefix, room), area, buffer);
        matches!(form, Form::Forget(_)).then_some(drawn)
    }

    fn lines(&self, (relays, theme): (&[RelayView], Theme), room: usize) -> Vec<Line<'static>> {
        let highlighted = self.highlighted(relays);
        let mut lines = if relays.is_empty() {
            EMPTY.map(|line| clipped(line, room)).to_vec()
        } else {
            table((relays, theme), highlighted, room)
        };
        lines.push(Line::default());
        lines.extend(self.notice.as_deref().map(|notice| clipped(notice, room)));
        lines.extend(highlighted.map_or_else(Vec::new, |relay| detail(relay, room)));
        lines.extend(self.said.as_deref().map(|said| clipped(said, room)));
        lines.push(Line::default());
        lines.push(clipped(&self.keys(highlighted), room));
        lines
    }

    /// The key bar: the actions that apply to the highlighted relay.
    fn keys(&self, highlighted: Option<&RelayView>) -> String {
        let offers = highlighted.map(|relay| relay.offers).unwrap_or_default();
        let pair = ["p Pair", "p Pair again"][usize::from(offers.pair_again)];
        let listed = [
            (true, pair.to_owned()),
            (offers.disconnect, "d Disconnect".to_owned()),
            (offers.reconnect, "r Reconnect".to_owned()),
            (highlighted.is_some(), "e Edit".to_owned()),
            (highlighted.is_some(), format!("{DELETE_KEY} Forget")),
            (true, format!("{} Close", cancel_key(self.prefix))),
        ];
        let shown = listed.into_iter().filter(|(shown, _)| *shown);
        shown.map(|(_, key)| key).collect::<Vec<_>>().join("  ")
    }
}

/// The heading and one row per relay, `highlighted` reversed but for its
/// state, which, as every state label, takes only its state's style
/// (#848).
fn table(
    (relays, theme): (&[RelayView], Theme),
    highlighted: Option<&RelayView>,
    room: usize,
) -> Vec<Line<'static>> {
    let headings = COLUMNS.map(|(heading, _)| heading.to_owned());
    let mut lines = vec![clipped(&row(&headings), room)];
    for relay in relays {
        let style =
            [Style::new(), Style::new().reversed()][usize::from(Some(relay) == highlighted)];
        let cells = [
            relay.name.clone(),
            relay.state.to_owned(),
            relay.release.clone().unwrap_or_else(|| "-".to_owned()),
            relay.address.clone(),
            relay.last_linked.clone(),
        ];
        let line = relay.value.map_or_else(
            || clipped(&row(&cells), room),
            |state| fit(stated(&cells, theme.status(state)), room),
        );
        lines.push(line.style(style));
    }
    lines
}

/// A relay's row, its state's own cells in `style` alone.
fn stated(cells: &[String; 5], style: Style) -> Line<'static> {
    let whole = row(cells);
    let before = format!("{}  ", cell(&cells[0], COLUMNS[0].1));
    let label = truncate(&cells[1], COLUMNS[1].1).into_owned();
    let after = whole[before.len() + label.len()..].to_owned();
    let only = Style::reset().patch(style);
    Line::from(vec![
        Span::raw(before),
        Span::styled(label, only),
        Span::raw(after),
    ])
}

/// One row of the table: each cell clipped and padded to its column.
fn row(cells: &[String; 5]) -> String {
    let padded = cells
        .iter()
        .zip(COLUMNS)
        .map(|(text, (_, most))| cell(text, most));
    padded.collect::<Vec<_>>().join("  ").trim_end().to_owned()
}

/// `text` clipped and padded to `most` cells.
fn cell(text: &str, most: usize) -> String {
    let text = truncate(text, most);
    let pad = most.saturating_sub(text.width());
    format!("{text}{}", " ".repeat(pad))
}

/// The detail strip for `relay` (#474, item 3): its key fingerprint and
/// pairing date, and while its link is down, why and what happens next.
fn detail(relay: &RelayView, room: usize) -> Vec<Line<'static>> {
    let mut lines = vec![clipped(
        &format!(
            "Key fingerprint {}  Paired {}",
            relay.fingerprint, relay.paired
        ),
        room,
    )];
    lines.extend(relay.down.as_deref().map(|down| clipped(down, room)));
    lines
}

impl Form {
    fn title(&self) -> &'static str {
        match self {
            Self::Pair(pairing) => {
                [" Pair with a relay ", " Pair again "][usize::from(pairing.again.is_some())]
            }
            Self::Naming(_) => " Name the relay ",
            Self::Edit(_) => " Edit the relay ",
            Self::Forget(_) => " Forget the relay ",
        }
    }

    fn lines(&self, prefix: ControlKey, room: usize) -> Vec<Line<'static>> {
        let lines = match self {
            Self::Pair(pairing) => pairing.lines(prefix),
            Self::Naming(naming) => naming.lines(prefix),
            Self::Edit(editing) => editing.lines(prefix),
            Self::Forget(forgetting) => forgetting.lines(),
        };
        lines.into_iter().map(|line| fit(line, room)).collect()
    }
}

impl Pairing {
    fn lines(&self, prefix: ControlKey) -> Vec<Line<'static>> {
        let mut lines = match &self.again {
            Some(name) => vec![Line::from(format!(
                "Pair again with {name} at {}",
                self.address.text()
            ))],
            None => vec![field("Address  ", &self.address.shown(), !self.on_pin)],
        };
        lines.push(field("PIN      ", &self.pin.shown(), self.on_pin));
        let pairing = format!("Pairing with the relay at {}...", self.address.text());
        let said = self.error.clone().or(self.pairing.then_some(pairing));
        lines.extend(said.map(Line::from));
        lines.push(Line::default());
        let tab = ["  Tab Next field", ""][usize::from(self.again.is_some())];
        lines.push(Line::from(format!(
            "{} Pair{tab}  {} Cancel",
            select_key(prefix),
            cancel_key(prefix)
        )));
        lines
    }
}

impl Naming {
    fn lines(&self, prefix: ControlKey) -> Vec<Line<'static>> {
        let paired = &self.paired;
        let mut lines = vec![
            Line::from(format!(
                "Paired. The relay suggests the name {}.",
                paired.suggested
            )),
            Line::from(format!("Its key fingerprint is {}:", paired.fingerprint)),
            Line::from("compare it with the relay's screen."),
            Line::default(),
            field("Name  ", &self.name.shown(), true),
        ];
        lines.extend(self.error.clone().map(Line::from));
        lines.push(Line::default());
        lines.push(Line::from(format!(
            "{} Keep this name  {} Keep {}",
            select_key(prefix),
            cancel_key(prefix),
            paired.name
        )));
        lines
    }
}

impl Editing {
    fn lines(&self, prefix: ControlKey) -> Vec<Line<'static>> {
        let mut lines = vec![
            field("Name     ", &self.name.shown(), !self.on_address),
            field("Address  ", &self.address.shown(), self.on_address),
        ];
        lines.extend(self.error.clone().map(Line::from));
        lines.push(Line::default());
        lines.push(Line::from(format!(
            "{} Save  Tab Next field  {} Cancel",
            select_key(prefix),
            cancel_key(prefix)
        )));
        lines
    }
}

impl Forgetting {
    fn lines(&self) -> Vec<Line<'static>> {
        let styles = [Style::new(), Style::new().reversed()];
        let focused = |focused: bool| styles[usize::from(focused)];
        vec![
            Line::from(format!("Forget {}?", self.name)),
            Line::from("Its link closes now if one is up, its sessions leave the list,"),
            Line::from("and linking with it again needs a new PIN."),
            Line::default(),
            Line::from(vec![
                Span::styled("[ Cancel ]", focused(!self.confirming)),
                Span::raw("  "),
                Span::styled("[ Forget ]", focused(self.confirming)),
            ]),
        ]
    }
}

/// A labelled field showing `shown`, with a reversed cell after it while
/// it has the focus.
fn field(label: &str, shown: &str, focused: bool) -> Line<'static> {
    let mut spans = vec![Span::raw(format!("{label}{shown}"))];
    spans.extend(focused.then(|| Span::styled(" ", Style::new().reversed())));
    Line::from(spans)
}

/// The dialog's keys as the key introduction lists them, under their own
/// heading: the key bar's actions in two lines, as they apply to a relay.
pub(crate) fn help(prefix: ControlKey) -> Vec<String> {
    vec![
        "In the links dialog:".to_owned(),
        "p Pair  d Disconnect  r Reconnect".to_owned(),
        format!("e Edit  {DELETE_KEY} Forget  {} Close", cancel_key(prefix)),
    ]
}

/// The key that cancels: Escape, or with Escape as the prefix, the prefix
/// twice.
fn cancel_key(prefix: ControlKey) -> String {
    if prefix.byte() == 0x1b {
        format!("{prefix} then {prefix}")
    } else {
        "Esc".to_owned()
    }
}

/// `text` as a line within `room` cells.
fn clipped(text: &str, room: usize) -> Line<'static> {
    Line::from(truncate(text, room).into_owned())
}

/// `line` within `room` cells: its spans' text clipped in turn.
fn fit(line: Line<'static>, room: usize) -> Line<'static> {
    let mut left = room;
    let spans = line.spans.into_iter().map(|span| {
        let text = truncate(&span.content, left).into_owned();
        left = left.saturating_sub(text.width());
        Span::styled(text, span.style)
    });
    Line::from(spans.collect::<Vec<_>>()).style(line.style)
}

/// Draws `lines` in a bordered box titled `title`, centred in `area` over
/// whatever `buffer` holds there, as tall and wide as they need and `area`
/// allows.
fn boxed(title: &str, lines: Vec<Line<'static>>, area: Rect, buffer: &mut Buffer) -> Rect {
    // Each side has a border and a column of space.
    let width = lines.iter().map(Line::width).max().unwrap_or_default() + 4;
    let width = width.max(title.width() + 2);
    let dialog = area.centered(length(width), length(lines.len() + 2));
    Clear.render(dialog, buffer);
    Paragraph::new(lines)
        .block(
            Block::bordered()
                .title(title.to_owned())
                .padding(Padding::horizontal(1)),
        )
        .render(dialog, buffer);
    dialog
}

fn length(cells: usize) -> Constraint {
    Constraint::Length(u16::try_from(cells).unwrap_or(u16::MAX))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each row `boxed` draws in a 40 by 10 area, with `lines` under
    /// `title`, without the spaces around the box.
    fn drawn(title: &str, lines: Vec<Line<'static>>) -> Vec<String> {
        let area = Rect::new(0, 0, 40, 10);
        let mut buffer = Buffer::empty(area);
        boxed(title, lines, area, &mut buffer);
        let row = |y| {
            (0..area.width)
                .map(|x| buffer[(x, y)].symbol())
                .collect::<String>()
        };
        (0..area.height).map(|y| row(y).trim().to_owned()).collect()
    }

    /// A box is never narrower than its title, which shows whole over
    /// lines narrower than it, and each line keeps a column of space from
    /// the border.
    #[test]
    fn a_box_shows_its_whole_title_and_pads_its_lines() {
        let rows = drawn(" A longer title ", vec![Line::from("x")]);
        assert!(rows.contains(&"┌ A longer title ┐".to_owned()), "{rows:#?}");
        assert!(rows.iter().any(|row| row.starts_with("│ x ")), "{rows:#?}");
    }
}
