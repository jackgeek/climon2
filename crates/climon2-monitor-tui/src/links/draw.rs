//! How the links dialog looks (links-dialog.md, "The look"; #863): a
//! [dialog](crate::dialog) titled `links`, at most 92 cells wide and as
//! tall as its content up to the host's height minus 4. Inside: the table
//! of relays (name, state, release, address and when each last linked)
//! under bold headings, the highlighted row [highlighted](crate::highlight);
//! after a rule the detail strip and any message; after another the
//! [buttons](super::bar) (#1487), always. With no relays, what a relay is and how to get a
//! PIN. A form replaces all but the frame, its focused field showing the
//! terminal's cursor, and ends in its buttons; the forget confirmation is a
//! box of its own over the dialog. Every text is cut with `…` to the room it has, and every
//! relay's text arrives from the monitor library already shown literally.
use super::{
    Act, Bar, Chooser, LinksDialog,
    answering::Asked,
    field::Field,
    forms::{Editing, Forgetting, Form, Naming, Pairing, With},
};
use crate::{
    annotations::wrap,
    buttons::{Button, Foot},
    dialog::{self, Inside, cells},
    highlight::lit,
    paint::HostCursor,
    scroll_bar::Scrolled,
    theme::Theme,
};
use climon2_core::keys::ControlKey;
use climon2_monitor::{RelayView, command::ConsumerCommand, truncate};
use ratatui::{
    buffer::Buffer,
    layout::{Margin, Rect},
    style::Style,
    text::{Line, Span},
};
use std::cell::Ref;
use unicode_width::UnicodeWidthStr;

const TITLE: &str = "links";
/// The dialog's most cells across.
pub(super) const WIDEST: u16 = 92;
/// The host's rows the dialog leaves free.
const SPARE: u16 = 4;

/// The table's headings.
const HEADINGS: [&str; 5] = ["NAME", "STATE", "VERSION", "ADDRESS", "LAST LINKED"];
/// The cells of the columns of a set width: STATE holds `Disconnected`
/// padded one space each side, LAST LINKED a date; VERSION is cut beyond
/// 14.
const STATE: usize = 14;
const VERSION: usize = 14;
const LAST: usize = 11;
/// The most cells NAME takes: the rest go to ADDRESS.
const NAME: usize = 20;
/// The cells between two columns.
const GAP: usize = 2;
/// The cells of a form's label column: `Transport` and two spaces.
const LABEL: u16 = 11;

/// What the dialog is drawn with.
#[derive(Clone, Copy)]
pub(crate) struct Look<'a> {
    pub(crate) relays: &'a [RelayView],
    pub(crate) theme: Theme,
    /// How every dialog is drawn.
    pub(crate) dialog: dialog::Look,
}

/// What a drawn dialog tells the frame: where it is, or the forget
/// confirmation or a transport plugin's prompt over it; where that is,
/// which a toast keeps clear of (#859), and where the terminal's cursor
/// shows, in a form's focused field.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Drawn {
    pub(crate) area: Option<Rect>,
    pub(crate) confirmation: Option<Rect>,
    pub(crate) cursor: Option<HostCursor>,
}

/// One line of the dialog's content.
enum Part<'a> {
    Text(Line<'static>),
    /// A rule across the dialog, joined to its line.
    Rule,
    /// A table row, `highlighted` or not, its state label's cells drawn in
    /// its state's style alone, if it has one.
    Row {
        line: Line<'static>,
        highlighted: bool,
        state: Option<Style>,
    },
    /// A form's field: its label, its placeholder if it has one, what it
    /// shows and whether it has the focus.
    Field {
        label: &'static str,
        placeholder: Option<&'static str>,
        field: Field,
        focused: bool,
    },
    /// A form's transport chooser, and whether it has the focus.
    Choice {
        chooser: &'a Chooser,
        focused: bool,
    },
    /// What a form says, on as many rows as it takes.
    Message(String),
    /// The line that says a pairing waits on what its plugin asks.
    Asked(String, &'a Asked),
    /// The buttons the dialog or a form ends in, and the focus.
    Buttons(Vec<Button>, &'a Foot),
}

impl Part<'_> {
    /// Whether it has the focus, and so is kept in view.
    fn is_focused(&self) -> bool {
        match self {
            Self::Field { focused, .. } | Self::Choice { focused, .. } => *focused,
            Self::Buttons(_, foot) => foot.button().is_some(),
            _ => false,
        }
    }
}

impl LinksDialog {
    /// Draws the dialog in `under`, the host below the band, while it is
    /// open; then any forget confirmation over it.
    pub(crate) fn render(&self, look: Look<'_>, under: Rect, buffer: &mut Buffer) -> Drawn {
        self.table.set(None);
        self.bar.borrow().foot().hide();
        if let Some(form) = &self.form {
            form.hide();
        }
        if !self.open {
            return Drawn::default();
        }
        let space = Space::new(under, look.dialog.lined);
        let bar = self.bar_for(look.relays);
        let (parts, listed) = self.parts(look, space, &bar);
        let area = space.area(parts.len());
        let content = look.dialog.draw(area, TITLE, buffer);
        let above = scrolled(&parts, content.text.height);
        self.table
            .set(listed.map(|(count, first)| (rows(content.across, count, above == 0), first)));
        let parts = parts.into_iter().skip(above);
        let cursor = draw_parts(parts, (area, &content), (look.dialog, look.theme), buffer);
        if let Some(listed) = listed {
            scroll_bar(look, listed, (content.across, above), buffer);
        }
        let form = self.form.as_ref();
        let confirmation = form.and_then(|form| boxed(form, look, under, buffer));
        let prompt = self.answering.as_ref();
        let prompt = prompt.map(|open| open.draw(look.dialog, under, buffer));
        let confirmation = confirmation.or(prompt);
        Drawn {
            area: confirmation.or(Some(area)),
            confirmation,
            // Under the box of a prompt a form's field shows none.
            cursor: cursor.filter(|_| self.answering.is_none()),
        }
    }

    /// What the dialog's box holds: the open form, or the table under no
    /// form or the forget confirmation, which draws its own box; and with
    /// the table, what it lists.
    fn parts<'a>(&'a self, look: Look<'_>, space: Space, bar: &'a Bar) -> (Parts<'a>, Listed) {
        let (title, body) = match &self.form {
            Some(Form::Pair(pairing)) => (pairing.title(), self.pairing_parts(pairing)),
            Some(Form::Naming(naming)) => ("Name the relay", naming.parts()),
            Some(Form::Edit(editing)) => ("Edit the relay", editing.parts()),
            _ => return self.table_parts(look, space, bar),
        };
        let buttons = self
            .form
            .iter()
            .map(|form| Part::Buttons(form.buttons(), form.foot()));
        let parts = form_parts(title, body, space.room());
        (parts.into_iter().chain(buttons).collect(), None)
    }

    /// The pairing form's lines and fields, and while it waits on what its
    /// plugin asks, a line that says so.
    fn pairing_parts<'a>(&'a self, pairing: &'a Pairing) -> Parts<'a> {
        let asked = self.asked.as_ref().filter(|_| pairing.pairing);
        let asked = asked.map(|asked| {
            let key = self.key_shown(Act::Run(ConsumerCommand::Answer));
            Part::Asked(asked.line(&asking(true, key)), asked)
        });
        pairing.parts().into_iter().chain(asked).collect()
    }

    /// The buttons, as this frame shows them for the highlighted one of
    /// `relays`; a form covers them, and leaves them as they were.
    fn bar_for(&self, relays: &[RelayView]) -> Ref<'_, Bar> {
        if !self.typing() {
            self.bar.borrow_mut().shown(self.highlighted(relays));
        }
        self.bar.borrow()
    }

    /// The table, the detail strip, the message and the buttons of `bar`, as
    /// many relays' rows as `space` has room for, the highlighted one in
    /// view. A dialog too short for all of it leaves out what is between
    /// the table and the buttons, from the top.
    fn table_parts<'a>(&self, look: Look<'_>, space: Space, bar: &'a Bar) -> (Parts<'a>, Listed) {
        let room = space.room();
        let highlighted = self.highlighted(look.relays);
        let mut after = self.after(highlighted, room);
        // The buttons, and the least of the table: its headings and a row,
        // or a line of text.
        let least = 2 + usize::from(!look.relays.is_empty());
        let most = space.lines().saturating_sub(least);
        after.drain(..after.len().saturating_sub(most));
        let visible = space.lines().saturating_sub(after.len() + least - 1).max(1);
        let mut parts = Vec::new();
        let mut listed = None;
        if look.relays.is_empty() {
            parts.extend(empty(room).into_iter().take(visible));
        } else {
            let widths = widths(room);
            let heading = Line::from(row(&HEADINGS.map(str::to_owned), widths));
            parts.push(Part::Text(fit(heading, room).style(Style::new().bold())));
            let at = self.index(look.relays);
            let first = (at + 1).saturating_sub(visible);
            let shown = look.relays.iter().enumerate().skip(first).take(visible);
            parts.extend(
                shown.map(|(index, relay)| {
                    table_row(relay, (look.theme, widths, room), index == at)
                }),
            );
            listed = Some((visible, first));
        }
        parts.extend(after);
        let again = highlighted.is_some_and(|relay| relay.offers.pair_again);
        let buttons = bar.buttons(again, |act| self.key_shown(act));
        parts.push(Part::Buttons(buttons, bar.foot()));
        (parts, listed)
    }

    /// What is between the table and the buttons: the detail strip and any
    /// message after a rule, then another.
    fn after(&self, highlighted: Option<&RelayView>, room: usize) -> Parts<'static> {
        let mut after = Vec::new();
        let key = self.key_shown(Act::Run(ConsumerCommand::Answer));
        let detail = highlighted.map_or_else(Vec::new, |relay| detail(relay, key, room));
        let messages = [self.said.as_deref(), self.notice.as_deref()];
        let messages = messages.into_iter().flatten();
        let messages: Vec<_> = messages
            .map(|said| Part::Text(clipped(said, room)))
            .collect();
        if !detail.is_empty() || !messages.is_empty() {
            after.push(Part::Rule);
        }
        after.extend(detail);
        after.extend(messages);
        after.push(Part::Rule);
        after
    }

    /// The key the button that does `act` shows, while key hints are on.
    fn key_shown(&self, act: Act) -> Option<String> {
        let key = match act {
            Act::Run(command) => self.key_of(command).map(str::to_owned),
            Act::Close => Some(cancel_key(self.prefix)),
        };
        key.filter(|_| self.hints)
    }

    /// The first key of the relay command `command`, if it has one.
    fn key_of(&self, command: ConsumerCommand) -> Option<&str> {
        let key = self.keys.iter().find(|(each, _)| *each == command);
        key.map(|(_, key)| key.as_str())
    }
}

/// The open form, within `room` cells, but for its buttons: its heading,
/// its lines and fields, and the empty line before the buttons.
fn form_parts<'a>(title: &'static str, body: Parts<'a>, room: usize) -> Parts<'a> {
    let heading = Line::from(title).style(Style::new().bold());
    let body = body.into_iter().flat_map(|part| match part {
        Part::Text(line) => vec![Part::Text(fit(line, room))],
        Part::Message(said) => wrapped(&said, room),
        part => vec![part],
    });
    let parts = [Part::Text(fit(heading, room))].into_iter().chain(body);
    parts.chain([Part::Text(Line::default())]).collect()
}

/// `said` on rows of `room` cells.
fn wrapped<'a>(said: &str, room: usize) -> Parts<'a> {
    let rows = wrap::rows(said, room).into_iter();
    rows.map(|row| Part::Text(clipped(said[row].trim_end(), room)))
        .collect()
}

/// How many of `parts` are above the first of the `height` rows the dialog
/// has for them, for the focused one to be in view.
fn scrolled(parts: &[Part<'_>], height: u16) -> usize {
    let focused = parts.iter().position(Part::is_focused);
    let above = |at: usize| (at + 1).checked_sub(height.into());
    focused.and_then(above).unwrap_or_default()
}

/// Draws the table's scroll bar beside the rows of the relays `listed`,
/// those of them in view `across` the dialog, whose first `above` parts
/// are out of view: the headings, then the rows.
fn scroll_bar(
    look: Look<'_>,
    (count, first): (usize, usize),
    (across, above): (Rect, usize),
    buffer: &mut Buffer,
) {
    let total = look.relays.len();
    // A dialog that short lists one relay, so past the headings it is gone.
    let shown = [count.min(total), 0][usize::from(above > 1)];
    let rows = rows(across, shown, above == 0);
    let scrolled = Scrolled {
        total,
        shown: rows.height.into(),
        above: first,
    };
    let text = rows.inner(Margin::new(1, 0));
    look.dialog.scroll_bar(text, scrolled, buffer);
}

/// Draws `parts`, one to a row of the `content` of the dialog in `area`, as
/// many as it holds; returns where the focused field's cursor is.
fn draw_parts<'a>(
    parts: impl Iterator<Item = Part<'a>>,
    (area, content): (Rect, &Inside),
    (look, theme): (dialog::Look, Theme),
    buffer: &mut Buffer,
) -> Option<HostCursor> {
    let rows = content.text.rows().zip(content.across.rows());
    let cursors = rows
        .zip(parts)
        .map(|((row, across), part)| draw_part(part, (row, across, area), (look, theme), buffer));
    cursors.fold(None, Option::or)
}

/// Draws `part` on `row`, `across` being its row across the inside of the
/// dialog in `area`; returns where the cursor is if it is the focused
/// field.
fn draw_part(
    part: Part<'_>,
    (row, across, area): (Rect, Rect, Rect),
    (look, theme): (dialog::Look, Theme),
    buffer: &mut Buffer,
) -> Option<HostCursor> {
    match part {
        Part::Field {
            label,
            placeholder,
            field,
            focused,
        } => {
            let style = crate::field::bracket(theme, focused);
            let field = (label, placeholder, &field);
            return draw_field(field, (row, style), buffer).filter(|_| focused);
        }
        Part::Choice { chooser, focused } => {
            if let Some((area, _)) = labelled("Transport", row, buffer) {
                chooser.draw(focused, theme, area, buffer);
            }
        }
        Part::Row {
            line,
            highlighted,
            state,
        } => {
            let highlight = highlighted.then(|| theme.drawer_highlight());
            lit(highlight, across, buffer, |buffer| {
                draw_row((&line, state), row, buffer);
            });
        }
        Part::Rule => look.rule(area, row.y, buffer),
        Part::Asked(line, asked) => asked.draw(&line, row, buffer),
        part => draw_plain(&part, row, theme, buffer),
    }
    None
}

/// Draws a line of text or the buttons on `row`.
fn draw_plain(part: &Part<'_>, row: Rect, theme: Theme, buffer: &mut Buffer) {
    if let Part::Text(line) = part {
        buffer.set_line(row.x, row.y, line, row.width);
    }
    if let Part::Buttons(buttons, foot) = part {
        foot.draw(buttons, theme, row, buffer);
    }
}

/// Draws a table row: its line, then its state label's cells in its
/// state's style alone.
fn draw_row((line, state): (&Line<'static>, Option<Style>), row: Rect, buffer: &mut Buffer) {
    buffer.set_line(row.x, row.y, line, row.width);
    // A row with a state is a table row: its cells before the label, then
    // the label ([`table_row`]).
    let (Some(style), [before, label, ..]) = (state, line.spans.as_slice()) else {
        return;
    };
    let x = row.x.saturating_add(cells(before.width()));
    let area = Rect::new(x, row.y, cells(label.width()), 1).intersection(row);
    crate::theme::restyle(buffer, area, style);
}

/// Draws a field's label in its column, then the field, its brackets in
/// `style`, and while it is empty its placeholder; returns where its cursor
/// is, kept on a row with no room for the field.
fn draw_field(
    (label, placeholder, field): (&str, Option<&str>, &Field),
    (row, style): (Rect, Style),
    buffer: &mut Buffer,
) -> Option<HostCursor> {
    let (area, last) = labelled(label, row, buffer)?;
    let room = crate::field::room(area);
    let shown = field.shown();
    let shown = truncate(&shown, room);
    let before = field.cursor().min(room.saturating_sub(1));
    let placeholder = placeholder.filter(|_| field.text().is_empty());
    let cursor = crate::field::draw((&shown, before), placeholder, (area, style), buffer);
    cursor.or(Some(HostCursor {
        column: row.x + last,
        row: row.y,
        style: 0,
    }))
}

/// Draws `label` in the label column of `row`; returns the rest of the row,
/// its last cell at least, and that cell's column in the row, unless the row
/// has none.
fn labelled(label: &str, row: Rect, buffer: &mut Buffer) -> Option<(Rect, u16)> {
    let last = row.width.checked_sub(1)?;
    let line = clipped(label, row.width.into());
    buffer.set_line(row.x, row.y, &line, row.width);
    let label = LABEL.min(last);
    let area = Rect {
        x: row.x + label,
        width: row.width - label,
        ..row
    };
    Some((area, last))
}

/// The relays a table lists: how many rows, and the first's index.
type Listed = Option<(usize, usize)>;

/// The room the dialog has in `under`, the host below the band: its most
/// cells across and rows, and whether chrome draws its line.
#[derive(Clone, Copy)]
struct Space {
    under: Rect,
    width: u16,
    tallest: u16,
    lined: bool,
}

impl Space {
    fn new(under: Rect, lined: bool) -> Self {
        let most = under.bottom().saturating_sub(SPARE);
        Self {
            under,
            width: dialog::across(under.width, WIDEST),
            tallest: dialog::tallest(under, most),
            lined,
        }
    }

    /// The dialog's inside at its tallest, wherever it is.
    fn inside(self) -> Inside {
        let whole = Rect {
            width: self.width,
            height: self.tallest,
            ..Rect::ZERO
        };
        dialog::inside(whole, true, self.lined)
    }

    /// The lines inside at their most.
    fn lines(self) -> usize {
        self.inside().across.height.into()
    }

    /// The cells each line has.
    fn room(self) -> usize {
        self.inside().text.width.into()
    }

    /// The dialog as tall as `count` lines need.
    fn area(self, count: usize) -> Rect {
        let frame = dialog::frame_rows(true, self.lined);
        let height = cells(count).saturating_add(frame).min(self.tallest);
        dialog::centred(self.under, (self.width, height))
    }
}

/// The table's `count` rows, from the first row `across` the dialog, or
/// under the headings while those are in view.
fn rows(across: Rect, count: usize, headed: bool) -> Rect {
    let rows = Rect {
        y: across.y.saturating_add(headed.into()),
        height: cells(count),
        ..across
    };
    rows.intersection(across)
}

/// With no relays, what the table's place says (links-dialog.md, "The
/// look").
const NO_RELAYS: &str = "A relay is a program on another machine that offers that machine's \
     sessions to this monitor. Run c2 relay on the other machine and press p there to get a PIN.";

/// [`NO_RELAYS`] wrapped to `room` cells.
fn empty<'a>(room: usize) -> Parts<'a> {
    wrapped(NO_RELAYS, room)
}

/// The columns' widths in `room` cells: NAME half the rest, up to 20,
/// and ADDRESS what remains, beside the columns of a set width.
fn widths(room: usize) -> [usize; 5] {
    let rest = room.saturating_sub(STATE + VERSION + LAST + 4 * GAP);
    let name = (rest / 2).min(NAME);
    [name, STATE, VERSION, rest - name, LAST]
}

/// A relay's table row, `highlighted` or not, in `room` cells: its
/// state's cells styled alone and padded one space each side, as every
/// state label (#848, #1473); `Linked`, which has no state style, is plain.
fn table_row(
    relay: &RelayView,
    (theme, widths, room): (Theme, [usize; 5], usize),
    highlighted: bool,
) -> Part<'static> {
    let state = relay.value.map(|state| theme.status(state));
    let label = [relay.state.to_owned(), crate::theme::padded(relay.state)];
    let cells = [
        relay.name.clone(),
        label[usize::from(state.is_some())].clone(),
        relay.release.clone().unwrap_or_else(|| "-".to_owned()),
        relay.address.clone(),
        relay.last_linked.clone(),
    ];
    let whole = row(&cells, widths);
    let before = format!("{}{}", cell(&cells[0], widths[0]), " ".repeat(GAP));
    let label = truncate(&cells[1], widths[1]).into_owned();
    let after = whole.get(before.len() + label.len()..).unwrap_or_default();
    let line = Line::from(vec![
        Span::raw(before),
        Span::raw(label),
        Span::raw(after.to_owned()),
    ]);
    Part::Row {
        line: fit(line, room),
        highlighted,
        state,
    }
}

/// One row of the table: each cell cut and padded to its column.
fn row(cells: &[String; 5], widths: [usize; 5]) -> String {
    let padded = cells
        .iter()
        .zip(widths)
        .map(|(text, most)| cell(text, most));
    let gap = " ".repeat(GAP);
    padded.collect::<Vec<_>>().join(&gap).trim_end().to_owned()
}

/// `text` cut and padded to `most` cells.
fn cell(text: &str, most: usize) -> String {
    let text = truncate(text, most);
    let pad = most.saturating_sub(text.width());
    format!("{text}{}", " ".repeat(pad))
}

/// The detail strip for `relay`: its key fingerprint and pairing date, its
/// transport plugin when its record names one (#2404), with the `key` that
/// opens what it asks while it asks something, and while its link is down,
/// why and what happens next.
fn detail(relay: &RelayView, key: Option<String>, room: usize) -> Parts<'static> {
    let print = format!(
        "Fingerprint {} · paired {}",
        relay.fingerprint, relay.paired
    );
    let mut lines = vec![Part::Text(clipped(&print, room))];
    let transport = relay.transport.as_ref();
    let asks = asking(relay.offers.answer, key);
    let left = room.saturating_sub(asks.width());
    let transport = transport.map(|transport| format!("{}{asks}", transport.within(left)));
    lines.extend(transport.map(|transport| Part::Text(clipped(&transport, room))));
    let down = relay.down.as_deref();
    lines.extend(down.map(|down| Part::Text(clipped(down, room))));
    lines
}

/// What the transport line ends in while the plugin `asks` something: the
/// `key` that opens it, if it shows one (#938, item 22).
fn asking(asks: bool, key: Option<String>) -> String {
    let answers = key.map(|key| format!(" · {key} answers its question"));
    let answers = answers.unwrap_or_else(|| " · it asks a question".to_owned());
    answers.repeat(usize::from(asks))
}

/// A form's lines and fields.
type Parts<'a> = Vec<Part<'a>>;

/// What an empty address and an empty PIN show after the cursor (chrome.md,
/// "Placeholders"); a name's field has no placeholder.
const ADDRESS: Option<&str> = Some("host:port");
const PIN: Option<&str> = Some("8 digits");

fn field(
    (label, placeholder): (&'static str, Option<&'static str>),
    field: &Field,
    focused: bool,
) -> Part<'static> {
    Part::Field {
        label,
        placeholder,
        field: field.clone(),
        focused,
    }
}

fn text(text: impl Into<String>) -> Part<'static> {
    Part::Text(Line::from(text.into()))
}

impl Pairing {
    /// The heading the pairing form starts with.
    fn title(&self) -> &'static str {
        match self.with {
            With::New { .. } => "Pair with a relay",
            With::Again { .. } => "Pair again",
        }
    }

    fn parts(&self) -> Parts<'_> {
        let at = self.foot.field();
        let mut parts = self.with.parts(at);
        // The PIN is the last field, or the only one.
        let last = at == Some([0, 2][usize::from(self.with.chooser().is_some())]);
        parts.push(field(("PIN", PIN), &self.pin, last));
        let pairing = format!("Pairing with the relay at {}...", self.with.address());
        let said = self.error.clone().or(self.pairing.then_some(pairing));
        let said = said.map(Part::Message);
        parts.extend(said.or(self.with.chooser().and_then(unread)));
        parts
    }
}

impl With {
    /// The fields that ask for the relay, the one `at` its place focused, or
    /// what is known of it.
    fn parts(&self, at: Option<usize>) -> Parts<'_> {
        match self {
            Self::New { address, transport } => vec![
                field(("Address", ADDRESS), address, at == Some(0)),
                Part::Choice {
                    chooser: transport,
                    focused: at == Some(1),
                },
            ],
            Self::Again { name, address, .. } => {
                vec![text(format!("Pair again with {name} at {address}"))]
            }
        }
    }
}

/// Why `chooser` has no plugin to offer, if they could not be read.
fn unread(chooser: &Chooser) -> Option<Part<'static>> {
    chooser.unread().map(|why| Part::Message(why.to_owned()))
}

impl Naming {
    fn parts(&self) -> Parts<'_> {
        let paired = &self.paired;
        let mut parts = vec![
            text(format!("Paired. Suggested name: {}.", paired.suggested)),
            text(format!("Its key fingerprint is {}:", paired.fingerprint)),
            text("compare it with the relay's screen."),
            field(("Name", None), &self.name, self.foot.field().is_some()),
        ];
        parts.extend(self.error.clone().map(Part::Message));
        parts
    }
}

impl Editing {
    fn parts(&self) -> Parts<'_> {
        let mut parts = vec![
            field(("Name", None), &self.name, self.foot.field() == Some(0)),
            field(
                ("Address", ADDRESS),
                &self.address,
                self.foot.field() == Some(1),
            ),
            Part::Choice {
                chooser: &self.transport,
                focused: self.foot.field() == Some(2),
            },
        ];
        let said = self.error.clone().map(Part::Message);
        parts.extend(said.or(unread(&self.transport)));
        parts
    }
}

impl Forgetting {
    fn lines(&self) -> Vec<Line<'static>> {
        vec![
            Line::from(format!("Forget {}?", self.name)),
            Line::from("Its link closes now if one is up, its sessions leave the list,"),
            Line::from("and linking with it again needs a new PIN."),
        ]
    }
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

/// Draws the forget confirmation, if `form` is that, centred over whatever `buffer` holds, as
/// tall and wide as it needs and `under`, the host below the band, allows;
/// returns where.
fn boxed(form: &Form, look: Look<'_>, under: Rect, buffer: &mut Buffer) -> Option<Rect> {
    let Form::Forget(forgetting) = form else {
        return None;
    };
    let room = look.dialog.room(under);
    let lines = forgetting.lines();
    let lines = lines.into_iter().map(|line| fit(line, room)).collect();
    let asked = (form.foot(), &form.buttons()[..], look.theme);
    let said = ("Forget the relay", lines);
    Some(look.dialog.confirm(said, asked, under, buffer))
}

#[cfg(test)]
mod tests {
    use super::super::{LinksDialog, tests::*};
    use crate::{
        mouse::Mouse,
        router::{Key, Routed},
    };
    use climon2_monitor::{Condition, RelayView, Through, TransportView};
    use ratatui::style::{Color, Modifier};
    use unicode_width::UnicodeWidthStr;

    /// LNK-02 (pure supplement): a dialog too short for any relay's row
    /// beside its heading, detail strip and buttons still shows the
    /// highlighted relay's row, down to one with room for that row alone
    /// under the heading.
    #[test]
    fn lnk_02_a_dialog_too_short_for_the_table_shows_the_highlighted_row() {
        let (mut dialog, relays) = (opened(), relays());
        inputs(&mut dialog, &[Routed::Key(Key::Cursor(b'B'))], &relays);
        for rows in 4..10 {
            let (lines, reversed) = rendered(&dialog, &relays, 100, rows);
            assert!(reversed.contains("yak"), "{rows} rows: {lines:#?}");
        }
    }

    /// TLK-07 and WIRE-09 (pure supplement, #2404; #938, item 22): the
    /// highlighted relay's transport is the detail strip's second line, on
    /// one row in the default colours, cut in the plugin's own words; a
    /// relay whose record names none has no such line.
    #[test]
    fn tlk_07_the_transport_line_is_the_detail_strips_second_line() {
        let mut listed = relays();
        let mut dialog = opened();
        let strip = |dialog: &LinksDialog, listed: &[RelayView]| {
            let (buffer, _) = painted(dialog, listed, 100, 30);
            let lines = drawn(&buffer).0;
            let at = lines.iter().position(|line| line.contains("Fingerprint"));
            let at = at.unwrap_or_else(|| panic!("{lines:#?}"));
            let cells = (6..94).map(|x| &buffer[(x, u16::try_from(at + 1).unwrap())]);
            let coloured = cells.filter(|cell| cell.fg != Color::Reset).count();
            (inside(&lines), coloured)
        };
        let why = format!("the plugin failed; the plugin says \"{}\"", "x".repeat(500));
        listed[1].transport = Some(TransportView {
            name: "foo".to_owned(),
            state: Some(Condition::Failed),
            why: Some(why),
            linked_through: Some(Through::Stored),
            dials_stored: false,
        });
        assert!(!strip(&dialog, &listed).0.concat().contains("Transport"));
        inputs(&mut dialog, &[Routed::Key(Key::Cursor(b'B'))], &listed);
        let (lines, coloured) = strip(&dialog, &listed);
        let line = lines
            .iter()
            .position(|line| line.starts_with("Fingerprint"));
        let line = &lines[line.unwrap() + 1];
        let cut = "Transport foo · Failed: the plugin failed; the plug…";
        assert_eq!(line, &format!("{cut} · linked through the stored address"));
        assert_eq!(coloured, 0);
    }

    /// LNK-02 (pure supplement, #1497; chrome.md, "Scroll bars"): the
    /// table's scroll bar is beside the relays' rows alone, wherever a short
    /// dialog shows them: under the headings, on the first line once the
    /// focused buttons have taken the headings' place, and nowhere in a
    /// dialog with a line for the headings or the buttons alone.
    #[test]
    fn lnk_02_the_tables_scroll_bar_is_beside_the_relays_rows_alone() {
        let (mut dialog, relays) = (opened(), relays());
        let barred = |dialog: &LinksDialog, rows: u16| {
            let (buffer, _) = painted(dialog, &relays, 100, rows);
            let track = |y: &u16| buffer[(94, *y)].bg == Color::DarkGray;
            let on_track: Vec<u16> = (0..rows).filter(track).collect();
            let thumb = |y: &u16| buffer[(94, *y)].symbol() == "█";
            assert!(on_track.iter().all(thumb), "one of three relays");
            on_track
        };
        let beside = |dialog: &LinksDialog| [3, 4, 5, 7].map(|rows| barred(dialog, rows));
        assert_eq!(beside(&dialog), [vec![], vec![2], vec![2], vec![2]]);
        dialog.input(&key(b"\t"), &relays);
        assert_eq!(beside(&dialog), [vec![], vec![1], vec![2], vec![2]]);
    }

    /// STA-09 (pure supplement, #848): in a dialog whose NAME column is
    /// narrower than a state, the state is shown whole, every cell of it in
    /// its state's colour, `Pair again` white (#1473).
    #[test]
    fn sta_09_a_narrow_name_column_leaves_the_state_whole() {
        let listed = relays();
        let (buffer, _) = painted(&opened(), &listed, 70, 20);
        let (lines, _) = drawn(&buffer);
        let y = lines.iter().position(|line| line.contains("pi ")).unwrap();
        let x = lines[y]
            .find("Pair again")
            .unwrap_or_else(|| panic!("{lines:#?}"));
        let x = u16::try_from(lines[y][..x].width()).unwrap();
        let y = u16::try_from(y).unwrap();
        let colours: Vec<_> = (x..x + 10).map(|x| buffer[(x, y)].fg).collect();
        assert_eq!(colours, [Color::Gray; 10]);
    }

    /// LNK-04 (pure supplement, #1489): in the Pair and Edit forms an empty
    /// address and an empty PIN show their placeholders, with key hints off
    /// too, gone at the first character; a name's field has none. The
    /// brackets of the focused field alone are bold, and a text too long is
    /// cut inside them with the cursor.
    #[test]
    fn lnk_04_an_empty_field_shows_its_placeholder() {
        let listed = relays();
        let mut dialog = LinksDialog::new(prefix(), &keymap(), false);
        dialog.open();
        // The fields' lines in the form `heading`, the italic text, the
        // bold brackets' rows and the cursor.
        let shown = |dialog: &LinksDialog, heading: &str| {
            let (buffer, told) = painted(dialog, &listed, 60, 30);
            let (lines, _) = drawn(&buffer);
            let cells = buffer.content.iter();
            let italic = cells.filter(|cell| cell.modifier == Modifier::ITALIC);
            let italic: String = italic.map(|cell| cell.symbol()).collect();
            let opened = |y: &u16| buffer[(14, *y)].symbol() == "[";
            let bold = |y: &u16| buffer[(14, *y)].modifier == Modifier::BOLD;
            // The buttons under them have a bracket there too.
            let rows = (0..30).filter(opened).take(2);
            let focus: Vec<_> = rows.map(|y| bold(&y)).collect();
            let fields = in_form(&lines, heading)[..3].to_vec();
            (fields, italic, focus, told.cursor.map(|at| at.column))
        };
        let field = |label: &str, text: &str| format!("{label:11}[ {text:39} ]");
        let (address, pin) = (field("Address", " host:port"), field("PIN", " 8 digits"));
        dialog.pair(None);
        let new = "Pair with a relay";
        assert_eq!(
            shown(&dialog, new),
            (
                vec![address.clone(), NONE.to_owned(), pin.clone()],
                "host:port8 digits".into(),
                vec![true, false],
                Some(16)
            )
        );
        let long = "x".repeat(50);
        inputs(&mut dialog, &super::super::tests::typed(&long), &listed);
        let cut = field("Address", &format!("{}…", "x".repeat(38)));
        assert_eq!(
            shown(&dialog, new),
            (
                vec![cut, NONE.to_owned(), pin],
                "8 digits".into(),
                vec![true, false],
                Some(54)
            )
        );
        inputs(&mut dialog, &[tab(), tab(), key(b"1")], &listed);
        let (fields, italic, focus, at) = shown(&dialog, new);
        assert_eq!(fields[2], field("PIN", "•"));
        assert_eq!(
            (italic.as_str(), focus, at),
            ("", vec![false, true], Some(17))
        );

        dialog.edit(&listed[1]);
        let gone = vec![key(b"\x7f"); 20];
        let keys = [&gone[..], &[tab()], &gone].concat();
        inputs(&mut dialog, &keys, &listed);
        let (fields, italic, _, _) = shown(&dialog, "Edit the relay");
        assert_eq!(fields, [field("Name", ""), address, NONE.to_owned()]);
        assert_eq!(italic, "host:port");
    }

    /// The chooser's line with no plugin chosen.
    const NONE: &str = "Transport  ‹ none ›";

    fn tab() -> Routed {
        key(b"\t")
    }

    /// LNK-04 (pure supplement): a form's field in a dialog with one cell
    /// of room still takes the terminal's cursor there, and one with none
    /// draws without it.
    #[test]
    fn lnk_04_a_field_one_cell_wide_still_takes_the_cursor() {
        let mut dialog = opened();
        dialog.pair(None);
        let (buffer, drawn) = painted(&dialog, &[], 5, 20);
        let cursor = drawn.cursor.unwrap_or_else(|| panic!("{buffer:?}"));
        assert_eq!(
            (cursor.column, cursor.style),
            (2, 0),
            "the one cell of room"
        );
        let (_, drawn) = painted(&dialog, &[], 4, 20);
        assert!(drawn.cursor.is_none());
    }

    /// LNK-04 (pure supplement, #1486): on a host too short for a form the
    /// field or button with the focus stays in view, and a button that is
    /// not shown is not under a click. The buttons show with key hints off
    /// too.
    #[test]
    fn lnk_04_a_short_form_keeps_the_focus_in_view() {
        let mut dialog = LinksDialog::new(prefix(), &keymap(), false);
        dialog.open();
        dialog.pair(None);
        // Four rows of host leave the form two of its six lines.
        let shown = |dialog: &LinksDialog, rows: u16| {
            let (buffer, _) = painted(dialog, &[], 60, rows);
            inside(&drawn(&buffer).0)
        };
        let whole = [
            "Pair with a relay",
            "Address    [  host:port                              ]",
            NONE,
            "PIN        [  8 digits                               ]",
            "",
            "[ Cancel ] [ Pair ]",
        ];
        assert_eq!(shown(&dialog, 30), whole);
        let rows = 4;
        let click = |dialog: &mut LinksDialog| {
            // The first cell of the last line of the form.
            let (lines, _) = rendered(dialog, &[], 60, rows);
            let row = lines.iter().rposition(|line| line.contains('╰')).unwrap();
            let mouse = Mouse {
                code: 0,
                column: 4,
                row: u16::try_from(row).unwrap(),
                released: false,
            };
            dialog.input(&Routed::Mouse(mouse), &[]);
            dialog.form.is_some()
        };
        for lines in [&whole[..2], &whole[1..3], &whole[2..4], &whole[4..]] {
            assert_eq!(shown(&dialog, rows), lines);
            rendered(&dialog, &[], 60, 30);
            assert_eq!(click(&mut dialog), lines != &whole[4..], "{lines:?}");
            dialog.input(&tab(), &[]);
        }
    }
}
