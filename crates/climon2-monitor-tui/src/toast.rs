//! Where and how the terminal interface shows the monitor library's toasts
//! (docs/for-humans/behaviour/monitor/toasts.md; #859): pure. One toast
//! shows at a time, at one of nine spots in the session's viewport kept a
//! margin from its edges and clear of the elements no toast covers, its
//! border in its kind's colour drawn clockwise, its text held, faded, and
//! its border erased clockwise. The library keeps the queue, the ledger and
//! the timing; placement, hit-testing and drawing are this interface's (ADR
//! 0011). A toast covering the selected session's canvas stops it counting
//! as viewed, and the attention jump and Enter dismiss a toast covering
//! their target (owner decision on #114): the library asks this module
//! whether it does.
use crate::{
    mouse::{Gesture, Mouse},
    theme::{self, Colours, Theme},
};
use climon2_core::config::tui::{Horizontal, ToastColors, ToastSettings, Vertical};
use climon2_monitor::{
    SessionState,
    toast::{Kind, Showing, Text, Toast},
    truncate,
};
use ratatui::{
    buffer::Buffer,
    layout::{Position, Rect},
    style::{Color, Style},
};
use std::{ops::Range, time::Duration};
use unicode_width::UnicodeWidthStr;

mod chip;
mod doubt;
mod tip;
use chip::chip_style;

/// A toast is at most this percentage of the viewport's width.
const WIDTH_PERCENT: u16 = 40;
/// The border and one blank cell on each side of the text.
const PADDING: u16 = 4;
/// The border's glyphs, by row (top, middle, bottom) and column (left,
/// middle, right).
const GLYPHS: [[&str; 3]; 3] = [["╭", "─", "╮"], ["│", " ", "│"], ["╰", "─", "╯"]];

/// What the shown toast does with a mouse report.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Taken {
    /// It is not the toast's.
    No,
    /// The toast keeps it and does nothing.
    Kept,
    /// A click on the toast: it only dismisses it.
    Dismissing,
}

impl Taken {
    /// Whether the toast took the report.
    pub(crate) fn taken(self) -> bool {
        self != Self::No
    }

    /// What the report asks of the monitor library: a click on the toast
    /// dismisses it, and nothing else asks anything.
    pub(crate) fn asks(self) -> Option<climon2_monitor::Look> {
        match self {
            Self::Dismissing => Some(climon2_monitor::Look::Toast(
                climon2_monitor::Toasting::Dismiss,
            )),
            Self::No | Self::Kept => None,
        }
    }
}

/// What a toast says: the machine it names, drawn as a chip before its
/// line (#1474), its line, and the line under it a copy too large to offer
/// has (toasts.md, "What a toast says").
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct Lines {
    /// The relay's name, apart from the text: no text can take its place.
    pub(crate) machine: Option<String>,
    /// One about input that may not have arrived has its session's name
    /// alone here.
    pub(crate) first: String,
    /// How many cells `first` starts with that are its session's name.
    pub(crate) named: usize,
    /// The colour that name is drawn in, the toast's own without one.
    pub(crate) name_colour: Option<Color>,
    pub(crate) second: Option<String>,
    pub(crate) wraps: Wraps,
}

/// How a toast's first line breaks into more.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum Wraps {
    /// It is one line, cut where it does not fit.
    #[default]
    No,
    /// A tip's: as many lines as it needs, never cut (#2082).
    Whole,
    /// Input that may not have arrived: the words around the session's name
    /// break, and the name is cut before they are (#2114).
    Doubt,
    /// A transport plugin's: as a tip's where that fits, and otherwise one
    /// line, cut, so that no plugin's name keeps it waiting (#2407).
    Fitting,
}

impl Lines {
    /// The lines this breaks into with `room` cells each, the first after
    /// its machine's chip: none for a toast of one line, or a tip that does
    /// not fit whole.
    fn broken(&self, room: usize) -> Option<Vec<String>> {
        match self.wraps {
            Wraps::No => None,
            Wraps::Whole => tip::wrapped(&self.first, room),
            Wraps::Doubt => doubt::said(&self.first, self.chip(room).1.min(room), room),
            Wraps::Fitting => Some(tip::fitted(&self.first, room)),
        }
    }
}

/// What `toast` says: a toast about a session names it `name • label`
/// while it has a `name` (#861); a remote session's toast and a link toast
/// name their machine, the toast's own or else its row's `machine`, apart
/// from that text; every other toast says its own text.
pub(crate) fn lines(toast: &Toast, (machine, name): (Option<&str>, Option<&str>)) -> Lines {
    if toast.kind == Kind::Unconfirmed {
        return Lines {
            machine: machine.map(str::to_owned),
            first: name.unwrap_or(&toast.label).to_owned(),
            wraps: Wraps::Doubt,
            ..Lines::default()
        };
    }
    let first = match name {
        Some(name) => format!("{name} \u{2022} {}", toast.label),
        None => toast.label.clone(),
    };
    Lines {
        machine: toast.machine.as_deref().or(machine).map(str::to_owned),
        first,
        named: name.map_or(0, |name| name.width()),
        second: toast.detail.clone(),
        wraps: [Wraps::No, Wraps::Fitting][usize::from(toast.kind == Kind::Transport)],
        ..Lines::default()
    }
}

/// Where a toast may go: the session's `viewport`, the spot and margin the
/// settings name, and the cells it must keep `clear` of.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Room<'a> {
    pub(crate) viewport: Rect,
    pub(crate) settings: ToastSettings,
    pub(crate) clear: &'a [Rect],
}

/// Where a toast saying `lines` shows in `room` (toasts.md, "Placement"):
/// as wide as its widest line and padding, at most [`WIDTH_PERCENT`] of
/// the viewport, three rows high, or four with a second line, at its spot
/// with its margin, the margin shrinking where the viewport is short of
/// it. A spot over a cell it keeps clear of moves one row at a time away
/// from its edge: a bottom spot up, a top spot down, a centre spot down
/// and then up. None without room for one cell of text, or for the whole
/// of a tip, or with no clear spot.
pub(crate) fn place(lines: &Lines, room: Room<'_>) -> Option<Rect> {
    let viewport = room.viewport;
    let (width, height) = fitting(lines, viewport)?;
    let (vertical, horizontal) = room.settings.position;
    let x = viewport.x
        + spot(
            [Horizontal::Left, Horizontal::Middle, Horizontal::Right]
                .iter()
                .position(|at| *at == horizontal),
            viewport.width - width,
            room.settings.margin_columns,
        );
    let rows = viewport.height - height;
    let at = [Vertical::Top, Vertical::Center, Vertical::Bottom]
        .iter()
        .position(|at| *at == vertical);
    let y = spot(at, rows, room.settings.margin_rows);
    let clear = |y: &u16| {
        let rect = Rect::new(x, viewport.y + y, width, height);
        !room.clear.iter().any(|kept| kept.intersects(rect))
    };
    let found = clear_row(vertical, (y, rows), clear);
    found.map(|y| Rect::new(x, viewport.y + y, width, height))
}

/// The first row from `y` within `0..=rows` where the toast is `clear`,
/// moving away from its edge: down from the top, up from the bottom, and
/// from the middle down, then up.
fn clear_row(
    vertical: Vertical,
    (y, rows): (u16, u16),
    clear: impl Fn(&u16) -> bool,
) -> Option<u16> {
    match vertical {
        Vertical::Top => (y..=rows).find(clear),
        Vertical::Bottom => (0..=y).rev().find(clear),
        Vertical::Center => (y..=rows).chain((0..y).rev()).find(clear),
    }
}

/// The width and height of a toast saying `lines`, if `viewport` has room
/// for one: for a cell of its text, or for the whole of a tip.
fn fitting(lines: &Lines, viewport: Rect) -> Option<(u16, u16)> {
    let (width, height) = match lines.wraps {
        Wraps::No => size(lines, viewport),
        _ => broken_size(lines, viewport)?,
    };
    (width > PADDING && viewport.height >= height).then_some((width, height))
}

/// The width and height of a toast saying `lines` in `viewport`, a tip's
/// aside: the widest line and its padding, at most 40% of the viewport wide.
fn size(lines: &Lines, viewport: Rect) -> (u16, u16) {
    let first = lines.chip(usize::MAX).1 + lines.first.width();
    let second = lines.second.as_ref().map(|line| line.width());
    let widest = first.max(second.unwrap_or_default());
    let widest = u16::try_from(widest).unwrap_or(u16::MAX);
    let width = widest.saturating_add(PADDING).min(widest_toast(viewport));
    (width, 3 + u16::from(lines.second.is_some()))
}

/// [`size`], for a toast that breaks into lines: none where they do not fit.
fn broken_size(lines: &Lines, viewport: Rect) -> Option<(u16, u16)> {
    let room = usize::from(widest_toast(viewport).checked_sub(PADDING)?);
    let broken = lines.broken(room)?;
    let chip = lines.chip(room).1;
    let chips = std::iter::once(chip).chain(std::iter::repeat(0));
    let widths = broken
        .iter()
        .zip(chips)
        .map(|(line, chip)| line.width() + chip);
    let widest = widths.max()?.min(room);
    Some((widest as u16 + PADDING, broken.len() as u16 + 2))
}

/// How wide a toast may be in `viewport`.
fn widest_toast(viewport: Rect) -> u16 {
    viewport.width * WIDTH_PERCENT / 100
}

/// The offset from the start of a line with `leftover` cells beside the
/// toast, for the near edge (`Some(0)`), the middle, where an odd cell goes
/// after it, or the far edge: `margin` from an edge, or as much of it as
/// is left over.
fn spot(at: Option<usize>, leftover: u16, margin: u16) -> u16 {
    let margin = margin.min(leftover);
    match at {
        Some(0) => margin,
        Some(1) => leftover / 2,
        _ => leftover - margin,
    }
}

/// Whether a toast at `rect` covers any cell of `canvas`.
pub(crate) fn covers(rect: Option<Rect>, canvas: Rect) -> bool {
    rect.is_some_and(|rect| rect.intersects(canvas))
}

/// What the toast drawn at `rect` does with `mouse` (spec #73, "Modals
/// and mouse"): it takes a report outside any gesture (`idle`) that lands
/// on it, so a toast never takes a gesture begun before it appeared. A
/// click it takes only dismisses it.
pub(crate) fn take(rect: Option<Rect>, mouse: Mouse, idle: bool) -> Taken {
    let (column, row) = mouse.host_cell();
    let on = rect.is_some_and(|rect| rect.contains(Position::new(column, row)));
    match (idle && on, mouse.gesture()) {
        (false, _) => Taken::No,
        (true, Gesture::Click) => Taken::Dismissing,
        (true, _) => Taken::Kept,
    }
}

/// The host cells of a canvas `geometry` (columns, rows) shows from the
/// top-left of `below`, the session's area: all of them before it has a
/// geometry.
pub(crate) fn canvas(below: Rect, geometry: Option<(u16, u16)>) -> Rect {
    geometry.map_or(below, |(width, height)| Rect {
        width,
        height,
        ..below
    })
}

/// The colour of a toast's border by its kind (toasts.md, "Border
/// colour"): the state's colour for attention, final outcomes and a link
/// toast, whose label is that state's (#1492), the session's error's for
/// input that may not have arrived (#2114), otherwise the `theme.toast`
/// setting; only the colour, never a state's bold, inverted or fill.
pub(crate) fn border_colour(kind: Kind, theme: Theme, settings: &ToastColors) -> Color {
    if kind == Kind::Unconfirmed {
        return theme.error().fg.unwrap_or(Color::Reset);
    }
    match session_state(kind) {
        Some(state) => theme.status(state).fg.unwrap_or(Color::Reset),
        None => theme.colour(theme::converted(configured(kind, settings))),
    }
}

/// The session state whose colour each kind of session news borrows.
const NEWS: [(Kind, SessionState); 3] = [
    (Kind::Attention, SessionState::NeedsAttention),
    (Kind::Failed, SessionState::FailedExit),
    (Kind::Succeeded, SessionState::Succeeded),
];

/// The state whose colour a toast of `kind` borrows, if any.
fn session_state(kind: Kind) -> Option<SessionState> {
    if let Kind::Link(state) = kind {
        return Some(state);
    }
    let news = NEWS.iter().find(|(news, _)| *news == kind);
    news.map(|(_, state)| *state)
}

/// The `theme.toast` colour of `kind`, a kind no state colours.
fn configured(kind: Kind, settings: &ToastColors) -> climon2_core::config::tui::Color {
    match kind {
        Kind::Copy => settings.copy,
        Kind::Overflow => settings.overflow,
        Kind::Notice | Kind::Transport => settings.notice,
        _ => settings.hint,
    }
}

/// Draws the shown toast as it looks `showing`, saying `lines`, at `rect`
/// in its `colour`, its text fading toward the background as `colours`
/// allow.
pub(crate) fn render(
    (showing, lines): (&Showing<'_>, &Lines),
    rect: Rect,
    (colour, colours): (Color, &Colours),
    buffer: &mut Buffer,
) {
    let look = look(showing, perimeter(rect));
    let text = text_colour(look.text, showing, colour, colours);
    unwiden(rect, buffer);
    if look.filled {
        fill(rect, buffer);
    }
    // Nothing of the cells beneath shows through: not a darkened dialog's
    // backdrop, a tint or reversed text (#1485).
    let border = Style::reset().fg(colour);
    for index in look.border.clone() {
        let (x, y) = border_cell(rect, index);
        buffer.set_string(x, y, glyph(rect, x, y), border);
    }
    if let Some(text) = text {
        let chip = chip_style(look.text, text, colours.theme());
        let name = lines.name_colour.unwrap_or(colour);
        let name = text_colour(look.text, showing, name, colours).unwrap_or(text);
        write(lines, rect, (Style::new().fg(text), chip, name), buffer);
    }
}

/// The colour of the shown toast's text as it looks: the border's, faded
/// toward the background, or none.
fn text_colour(
    text: Text,
    showing: &Showing<'_>,
    colour: Color,
    colours: &Colours,
) -> Option<Color> {
    match text {
        Text::Shown => Some(colour),
        Text::Faded => colours.faded(colour, faded(showing)),
        Text::Hidden => None,
    }
}

/// How far the shown toast's text has faded, 0 to 1.
fn faded(showing: &Showing<'_>) -> f64 {
    let into = showing.elapsed.saturating_sub(showing.schedule.fade);
    let span = showing.timings.fade.as_secs_f64();
    if span == 0.0 {
        return 1.0;
    }
    (into.as_secs_f64() / span).min(1.0)
}

/// What a toast shows at one moment.
#[derive(Debug, Eq, PartialEq)]
struct Look {
    /// The border cells drawn, counted clockwise from the top-left corner.
    border: Range<usize>,
    text: Text,
    /// Whether its inside is blank over what lies beneath: until its border
    /// starts erasing.
    filled: bool,
}

/// What a toast with a border of `perimeter` cells shows as `showing`
/// says: its border drawn clockwise in its border time, its text from
/// then until it fades, faded until the border starts erasing, and the
/// border erased clockwise in the same time for a whole border.
fn look(showing: &Showing<'_>, perimeter: usize) -> Look {
    let (elapsed, schedule) = (showing.elapsed, &showing.schedule);
    let span = showing.timings.border;
    let drawn = share(perimeter, elapsed.min(schedule.erase), span);
    let erased = share(perimeter, elapsed.saturating_sub(schedule.erase), span);
    let erased = [erased, 0][usize::from(elapsed < schedule.erase)];
    Look {
        border: erased.min(drawn)..drawn,
        text: climon2_monitor::toast::text(elapsed, schedule),
        filled: elapsed < schedule.erase,
    }
}

/// The cells of `perimeter` that `elapsed` of `span` reaches: all of them
/// once a zero span has begun.
fn share(perimeter: usize, elapsed: Duration, span: Duration) -> usize {
    let Some(span) = std::num::NonZeroU128::new(span.as_nanos()) else {
        return perimeter;
    };
    let reached = perimeter as u128 * elapsed.as_nanos() / span;
    usize::try_from(reached)
        .unwrap_or(usize::MAX)
        .min(perimeter)
}

/// How many cells a border around `rect` has.
fn perimeter(rect: Rect) -> usize {
    let (width, height) = (usize::from(rect.width), usize::from(rect.height));
    2 * (width + height) - 4
}

/// The border cell `index` cells clockwise from `rect`'s top-left corner:
/// along the top, down the right, back along the bottom and up the left.
fn border_cell(rect: Rect, index: usize) -> (u16, u16) {
    let (width, height) = (usize::from(rect.width), usize::from(rect.height));
    let (right, bottom) = (rect.right() - 1, rect.bottom() - 1);
    let offset = |count: usize| u16::try_from(count).unwrap_or(u16::MAX);
    if index < width {
        (rect.x + offset(index), rect.y)
    } else if index < width + height - 1 {
        (right, rect.y + offset(index + 1 - width))
    } else if index < 2 * width + height - 2 {
        (right - offset(index + 2 - width - height), bottom)
    } else {
        (rect.x, bottom - offset(index + 3 - 2 * width - height))
    }
}

/// The border glyph at `x`, `y` on `rect`'s edge.
fn glyph(rect: Rect, x: u16, y: u16) -> &'static str {
    let along = |at: u16, start: u16, end: u16| usize::from(at != start) + usize::from(at == end);
    GLYPHS[along(y, rect.y, rect.bottom() - 1)][along(x, rect.x, rect.right() - 1)]
}

/// Blanks each wide character that `rect`'s left edge would cut, so the
/// host never covers the border with it.
pub(crate) fn unwiden(rect: Rect, buffer: &mut Buffer) {
    let Some(x) = rect.x.checked_sub(1) else {
        return;
    };
    for y in rect.y..rect.bottom() {
        let cell = &mut buffer[(x, y)];
        if cell.symbol().width() > 1 {
            cell.reset();
        }
    }
}

/// Blanks the inside of `rect`'s border over what lies beneath.
fn fill(rect: Rect, buffer: &mut Buffer) {
    let blank = " ".repeat(usize::from(rect.width - 2));
    for y in rect.y + 1..rect.bottom() - 1 {
        buffer.set_string(rect.x + 1, y, &blank, Style::reset());
    }
}

/// Writes `lines` inside `rect`'s border, in `style`, each after one blank
/// cell and truncated with `…` before the last; the first after its
/// machine's chip, in `chip`'s style, and a space, any session's name it
/// starts with in the colour `name`.
fn write(
    lines: &Lines,
    rect: Rect,
    (style, chip, name): (Style, Style, Color),
    buffer: &mut Buffer,
) {
    let room = usize::from(rect.width - PADDING);
    let (x, y) = (rect.x + 2, rect.y + 1);
    let (machine, taken) = lines.chip(room);
    if let Some(machine) = machine {
        buffer.set_stringn(x, y, machine, room, chip);
    }
    let after = taken.min(room);
    if lines.wraps != Wraps::No {
        let starts = std::iter::once(after).chain(std::iter::repeat(0));
        let broken = lines.broken(room).unwrap_or_default();
        for ((y, start), line) in (y..).zip(starts).zip(broken) {
            buffer.set_string(x + start as u16, y, line, style);
        }
        return;
    }
    let first = truncate(&lines.first, room - after);
    let start = x + after as u16;
    buffer.set_string(start, y, first, style);
    let named = lines.named.min(room - after) as u16;
    buffer.set_style(Rect::new(start, y, named, 1), Style::new().fg(name));
    if let Some(second) = &lines.second {
        buffer.set_stringn(x, y + 1, truncate(second, room), room, style);
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::palette::{Reply, Slot};
    use climon2_monitor::SessionAt;
    use climon2_monitor::toast::{Timings, schedule};

    fn ms(millis: u64) -> Duration {
        Duration::from_millis(millis)
    }

    fn id(suffix: u8) -> SessionAt {
        let id = format!("00000000-0000-4000-8000-0000000000{suffix:02x}");
        SessionAt::local(id.parse().unwrap())
    }

    pub(crate) fn toast(kind: Kind, label: &str) -> Toast {
        Toast {
            kind,
            session: None,
            machine: None,
            label: label.to_owned(),
            detail: None,
        }
    }

    fn said(first: &str) -> Lines {
        Lines {
            first: first.to_owned(),
            ..Lines::default()
        }
    }

    /// `toast` shown `elapsed` after it began, titled as soon as it was
    /// drawn unless `dismissed` first, at `timings`.
    pub(super) fn showing(
        toast: &Toast,
        elapsed: u64,
        dismissed: Option<u64>,
        timings: Timings,
    ) -> Showing<'_> {
        let titled = Some(timings.border).filter(|_| dismissed.is_none());
        Showing {
            toast,
            elapsed: ms(elapsed),
            schedule: schedule(timings, titled, dismissed.map(ms)),
            timings,
        }
    }

    fn look_at(elapsed: u64, dismissed: Option<u64>, timings: Timings) -> Look {
        let shown = toast(Kind::Attention, "x");
        look(&showing(&shown, elapsed, dismissed, timings), 20)
    }

    /// NOT-02 (pure supplement): at the default timings, at each boundary
    /// and one before it, for a title written as soon as it is drawn: the
    /// border draws clockwise for 400 ms with no text, the text then holds
    /// for 2,000 ms, fades for 300 ms, and the border erases clockwise for
    /// 400 ms, the inside blank until it starts.
    #[test]
    fn a_toast_draws_holds_fades_and_erases_on_time() {
        let at = |millis| look_at(millis, None, Timings::default());
        let look_of = |border: Range<usize>, text, filled| Look {
            border,
            text,
            filled,
        };
        assert_eq!(at(0), look_of(0..0, Text::Hidden, true));
        assert_eq!(at(20), look_of(0..1, Text::Hidden, true));
        assert_eq!(at(399), look_of(0..19, Text::Hidden, true));
        assert_eq!(at(400), look_of(0..20, Text::Shown, true));
        assert_eq!(at(2399), look_of(0..20, Text::Shown, true));
        assert_eq!(at(2400), look_of(0..20, Text::Faded, true));
        assert_eq!(at(2699), look_of(0..20, Text::Faded, true));
        assert_eq!(at(2700), look_of(0..20, Text::Hidden, false));
        assert_eq!(at(2720), look_of(1..20, Text::Hidden, false));
        assert_eq!(at(3099), look_of(19..20, Text::Hidden, false));
        assert_eq!(at(3100), look_of(20..20, Text::Hidden, false));
    }

    /// NOT-02 (pure supplement, #859): the `tui.animation_ms` timings set
    /// the steps, and a zero border draws and erases at once.
    #[test]
    fn the_timings_come_from_the_settings_and_zero_is_immediate() {
        let quick = Timings {
            border: ms(100),
            hold: ms(1000),
            fade: ms(0),
        };
        assert_eq!(look_at(50, None, quick).border, 0..10);
        assert_eq!(look_at(1099, None, quick).text, Text::Shown);
        assert_eq!(look_at(1100, None, quick).text, Text::Hidden);
        assert_eq!(look_at(1150, None, quick).border, 10..20);
        let instant = Timings {
            border: ms(0),
            ..quick
        };
        assert_eq!(look_at(0, None, instant).border, 0..20);
        assert_eq!(look_at(0, None, instant).text, Text::Shown);
        assert_eq!(look_at(999, None, instant).border, 0..20);
        assert_eq!(look_at(1000, None, instant).border, 20..20);
    }

    /// NOT-02 (pure supplement): an early dismissal while the border draws
    /// erases only what was drawn, from then, as fast as it drew; one while
    /// the text holds fades it at once, then erases.
    #[test]
    fn an_early_dismissal_erases_only_what_was_drawn() {
        let at = |millis| look_at(millis, Some(200), Timings::default());
        assert_eq!(at(199).border, 0..9);
        assert_eq!(at(200).border, 0..10);
        assert_eq!(at(300).border, 5..10);
        assert_eq!(at(399).border, 9..10);
        assert!(
            [at(200), at(500)]
                .iter()
                .all(|look| look.text == Text::Hidden)
        );
    }

    fn settings(position: (Vertical, Horizontal)) -> ToastSettings {
        ToastSettings {
            position,
            ..ToastSettings::default()
        }
    }

    pub(super) fn room(viewport: Rect, position: (Vertical, Horizontal)) -> Room<'static> {
        Room {
            viewport,
            settings: settings(position),
            clear: &[],
        }
    }

    const ALL: [(Vertical, Horizontal); 9] = [
        (Vertical::Top, Horizontal::Left),
        (Vertical::Top, Horizontal::Middle),
        (Vertical::Top, Horizontal::Right),
        (Vertical::Center, Horizontal::Left),
        (Vertical::Center, Horizontal::Middle),
        (Vertical::Center, Horizontal::Right),
        (Vertical::Bottom, Horizontal::Left),
        (Vertical::Bottom, Horizontal::Middle),
        (Vertical::Bottom, Horizontal::Right),
    ];

    /// TST-01 (pure supplement): in a viewport of 41 by 10 from row 3, a
    /// 9-cell toast sits at each of the nine spots 1 row and 2 columns
    /// from the edges, the odd cell of the middle and centre going right
    /// and down; wide text is cut to 40% of the viewport's width.
    #[test]
    fn tst_01_a_toast_sits_at_its_spot_with_its_margin() {
        let viewport = Rect::new(0, 3, 41, 10);
        let placed: Vec<_> = ALL
            .iter()
            .map(|at| place(&said("Build"), room(viewport, *at)))
            .collect();
        let at = |x, y| Some(Rect::new(x, y, 9, 3));
        assert_eq!(
            placed,
            [
                at(2, 4),
                at(16, 4),
                at(30, 4),
                at(2, 6),
                at(16, 6),
                at(30, 6),
                at(2, 9),
                at(16, 9),
                at(30, 9),
            ]
        );
        let wide = said(&"w".repeat(60));
        let right = room(Rect::new(20, 0, 100, 10), ALL[8]);
        assert_eq!(place(&wide, right), Some(Rect::new(78, 6, 40, 3)));
        let mut detail = said("a: copy too large to offer (over 64 KiB)");
        detail.second = Some("the previous copy is still available".to_owned());
        let four = place(&detail, room(Rect::new(0, 0, 120, 10), ALL[8]));
        assert_eq!(four, Some(Rect::new(74, 5, 44, 4)));
    }

    /// TST-02 (pure supplement): a viewport short of the margin shrinks it
    /// first, then the toast waits: it needs its rows and one cell of
    /// text, at 40% of the width.
    #[test]
    fn tst_02_the_margin_shrinks_then_the_toast_waits() {
        let bottom_right =
            |cols, rows| place(&said("Build"), room(Rect::new(0, 1, cols, rows), ALL[8]));
        assert_eq!(bottom_right(30, 4), Some(Rect::new(19, 1, 9, 3)));
        assert_eq!(bottom_right(30, 3), Some(Rect::new(19, 1, 9, 3)));
        assert_eq!(bottom_right(30, 2), None);
        let top_left = |cols| place(&said("Build"), room(Rect::new(0, 0, cols, 5), ALL[0]));
        assert_eq!(top_left(13), Some(Rect::new(2, 1, 5, 3)));
        assert_eq!(top_left(12), None);
        assert_eq!(bottom_right(23, 10).map(|rect| rect.x), Some(12));
    }

    /// TST-03 (pure supplement): a toast whose spot covers a cell it keeps
    /// clear of moves a row at a time away from its edge: a bottom spot up,
    /// a top spot down, a centre spot down and then up; with no clear spot
    /// it waits.
    #[test]
    fn tst_03_a_toast_moves_away_from_its_edge_until_clear() {
        let viewport = Rect::new(0, 0, 40, 12);
        let kept = |clear: &[Rect], at| {
            let room = Room {
                clear,
                ..room(viewport, at)
            };
            place(&said("Build"), room).map(|rect| rect.y)
        };
        let row = |y| Rect::new(0, y, 40, 1);
        assert_eq!(kept(&[row(9)], ALL[8]), Some(6));
        assert_eq!(kept(&[row(2)], ALL[0]), Some(3));
        assert_eq!(kept(&[row(5)], ALL[4]), Some(6));
        let lower = Rect::new(0, 5, 40, 7);
        assert_eq!(kept(&[lower], ALL[4]), Some(2));
        assert_eq!(kept(&[lower, row(2)], ALL[4]), None);
        assert_eq!(kept(&[row(2), row(5), row(8)], ALL[8]), None);
        assert_eq!(kept(&[Rect::new(0, 9, 5, 1)], ALL[8]), Some(8));
    }

    /// TST-05 and CLP-01 (pure supplement, #1474): a toast about a session
    /// says its label after its name and ` • ` while named (#861), a copy
    /// with its second line too; its machine is kept apart from that text,
    /// the toast's own before its row's, and no text holds it.
    #[test]
    fn tst_05_a_toast_names_its_machine_apart_from_its_text() {
        let mut news = toast(Kind::Failed, "npm run dev");
        news.session = Some(id(1));
        let said = |toast: &Toast, machine, name| {
            let lines = lines(toast, (machine, name));
            (lines.machine, lines.first)
        };
        let chip = |machine: &str| Some(machine.to_owned());
        assert_eq!(
            said(&news, Some("laptop"), None),
            (chip("laptop"), "npm run dev".to_owned())
        );
        assert_eq!(said(&news, None, None), (None, "npm run dev".to_owned()));
        assert_eq!(lines(&news, (None, None)).named, 0, "no name to colour");
        assert_eq!(
            said(&news, Some("laptop"), Some("web")),
            (chip("laptop"), "web • npm run dev".to_owned())
        );
        let mut copy = toast(Kind::Copy, "a: copy too large");
        copy.machine = chip("yak");
        copy.detail = Some("the previous copy is still available".to_owned());
        assert_eq!(
            lines(&copy, (Some("its-row"), Some("api"))),
            Lines {
                machine: chip("yak"),
                first: "api • a: copy too large".to_owned(),
                named: 3,
                wraps: Wraps::No,
                name_colour: None,
                second: Some("the previous copy is still available".to_owned()),
            }
        );
        let mut link = toast(Kind::Notice, "Link lost");
        link.machine = chip("buildbox");
        assert_eq!(
            said(&link, None, None),
            (chip("buildbox"), "Link lost".to_owned())
        );
    }

    /// TST-08 (pure supplement): each kind's border colour, from the
    /// status colours and the `theme.toast` settings, never in a state's
    /// bold or inverted style; none in monochrome.
    #[test]
    fn tst_08_the_border_colour_shows_the_kind() {
        let theme = Theme::new(None);
        let mut settings = ToastColors::default();
        let kinds = [
            Kind::Attention,
            Kind::Failed,
            Kind::Succeeded,
            Kind::Copy,
            Kind::Overflow,
            Kind::Notice,
            Kind::Hint,
            Kind::Unconfirmed,
            Kind::Transport,
        ];
        let colours = kinds.map(|kind| border_colour(kind, theme, &settings));
        assert_eq!(
            colours,
            [
                Color::Yellow,
                Color::Red,
                Color::Green,
                Color::Cyan,
                Color::DarkGray,
                Color::DarkGray,
                Color::Magenta,
                Color::Red,
                Color::DarkGray,
            ]
        );
        settings.notice = climon2_core::config::tui::Color::Rgb(1, 2, 3);
        assert_eq!(
            border_colour(Kind::Notice, theme, &settings),
            Color::Rgb(1, 2, 3)
        );
        let mono = Theme::new(Some(std::ffi::OsStr::new("1")));
        assert!(
            kinds
                .iter()
                .all(|kind| border_colour(*kind, mono, &settings) == Color::Reset)
        );
    }

    /// #2407 (pure supplement): only what a toast says of a transport
    /// plugin breaks into lines where it does not fit.
    #[test]
    fn only_a_transport_toast_breaks_where_it_does_not_fit() {
        let wraps = |kind| lines(&toast(kind, "x"), (None, None)).wraps;
        assert_eq!(wraps(Kind::Transport), Wraps::Fitting);
        for kind in [Kind::Notice, Kind::Link(SessionState::NoTransport)] {
            assert_eq!(wraps(kind), Wraps::No);
        }
    }

    /// TST-08 and LNK-08 (pure supplement, #1492): a link toast's border
    /// takes the colour of the label it says, its `theme.status` entry's,
    /// and not the notice colour, whatever that entry's bold, inverted and
    /// fill; none in monochrome.
    #[test]
    fn tst_08_a_link_toasts_border_takes_its_labels_colour() {
        use climon2_core::config::tui::{Color as Setting, TuiSettings};
        let links = [
            SessionState::LinkLost,
            SessionState::OnHold,
            SessionState::RelayFull,
            SessionState::Upgrade,
            SessionState::PairAgain,
            SessionState::NoTransport,
        ];
        let mut tui = TuiSettings::default();
        let toasts = tui.theme.toast;
        let of = |tui: &TuiSettings, no_color: Option<&str>| {
            let no_color = no_color.map(std::ffi::OsStr::new);
            let colours = Colours::with(theme::Settings::of(tui, (no_color, None)));
            links.map(|state| border_colour(Kind::Link(state), colours.theme(), &toasts))
        };
        let defaults = of(&tui, None);
        let (gray, white) = (Color::DarkGray, Color::Gray);
        assert_eq!(
            defaults,
            [Color::Red, gray, gray, Color::Magenta, white, white]
        );
        let status = &mut tui.theme.status;
        for (index, label) in [
            &mut status.link_lost,
            &mut status.on_hold,
            &mut status.relay_full,
            &mut status.upgrade,
            &mut status.pair_again,
            &mut status.no_transport,
        ]
        .into_iter()
        .enumerate()
        {
            label.color = Setting::Rgb(1, 2, index as u8);
            (label.bold, label.inverted) = (true, true);
        }
        let set = [0, 1, 2, 3, 4, 5].map(|index| Color::Rgb(1, 2, index));
        assert_eq!(of(&tui, None), set);
        assert_eq!(of(&tui, Some("1")), [Color::Reset; 6]);
    }

    /// The text rows of `buffer`.
    fn text(buffer: &Buffer) -> Vec<String> {
        let width = usize::from(buffer.area.width);
        buffer
            .content()
            .chunks(width)
            .map(|row| row.iter().map(|cell| cell.symbol()).collect())
            .collect()
    }

    /// `shown` drawn `elapsed` after it began, as `colours` know, at the
    /// bottom-right of a 20 by 6 host all `x`.
    fn drawn(shown: &Toast, elapsed: u64, colours: &Colours) -> (Buffer, Vec<String>) {
        let mut buffer = Buffer::empty(Rect::new(0, 0, 20, 6));
        for y in 0..6 {
            buffer.set_string(0, y, "x".repeat(20), Style::new());
        }
        let showing = showing(shown, elapsed, None, Timings::default());
        let said = lines(shown, (None, None));
        let rect = Rect::new(12, 3, 8, 3);
        render(
            (&showing, &said),
            rect,
            (Color::Yellow, colours),
            &mut buffer,
        );
        let text = text(&buffer);
        (buffer, text)
    }

    /// NOT-02 and TST-08 (pure supplement): the toast in its cells, in its
    /// colour: its border clockwise from the top-left corner, its blank
    /// inside, its label truncated with `…` within the padding, never dim,
    /// faded to nothing in one step without RGB values, and once it erases
    /// the inside shows what lies beneath.
    #[test]
    fn a_toast_draws_its_border_and_label_in_its_colour() {
        let shown = toast(Kind::Attention, "Long label");
        let colours = Colours::new(None);
        let (_, early) = drawn(&shown, 100, &colours);
        assert_eq!(
            early[2..],
            [
                "xxxxxxxxxxxxxxxxxxxx",
                "xxxxxxxxxxxx╭───xxxx",
                "xxxxxxxxxxxxx      x",
                "xxxxxxxxxxxxxxxxxxxx",
            ]
        );
        let (held, shown_text) = drawn(&shown, 400, &colours);
        assert_eq!(
            shown_text[3..],
            [
                "xxxxxxxxxxxx╭──────╮",
                "xxxxxxxxxxxx│ Lon… │",
                "xxxxxxxxxxxx╰──────╯",
            ]
        );
        assert_eq!(held[(12, 3)].fg, Color::Yellow);
        assert_eq!(held[(14, 4)].fg, Color::Yellow);
        assert_eq!(held[(14, 4)].modifier, ratatui::style::Modifier::empty());
        assert_eq!(held[(13, 4)].fg, Color::Reset);
        let (_, faded) = drawn(&shown, 2400, &colours);
        assert_eq!(faded[4], "xxxxxxxxxxxx│      │");
        let (_, erasing) = drawn(&shown, 2900, &colours);
        assert_eq!(
            erasing[3..],
            [
                "xxxxxxxxxxxxxxxxxxxx",
                "xxxxxxxxxxxx│xxxxxxx",
                "xxxxxxxxxxxx╰──────╯",
            ]
        );
    }

    /// The suites and the measurement harness find a toast by its first
    /// corner, which it draws before it says anything, and by its text, until
    /// that has faded (#1920).
    #[test]
    fn a_toast_is_found_by_its_first_corner_and_then_its_text() {
        use climon2_test_net::look::{toast_begun, toast_says};
        let shown = toast(Kind::Attention, "s001");
        let screen = |elapsed| drawn(&shown, elapsed, &Colours::new(None)).1.join("\n");
        let found = |screen: String| (toast_begun(&screen), toast_says(&screen, "s001"));
        assert_eq!(found(screen(100)), (true, false), "its border is drawn");
        assert_eq!(found(screen(400)), (true, true), "it is shown");
        assert_eq!(found(screen(2900)), (false, false), "it is erased");
    }

    /// TST-08 (pure supplement, #1485): a toast's cells take nothing of
    /// those beneath, such as a dialog's backdrop: only its own colour, on
    /// the host's background; the cells round it keep theirs.
    #[test]
    fn tst_08_nothing_beneath_a_toast_shows_through() {
        let shown = toast(Kind::Attention, "Long label");
        let mut buffer = Buffer::empty(Rect::new(0, 0, 20, 6));
        let dark = Color::Rgb(50, 50, 50);
        buffer.set_style(buffer.area, Style::new().bg(dark).reversed());
        let showing = showing(&shown, 400, None, Timings::default());
        let rect = Rect::new(12, 3, 8, 3);
        let colours = Colours::new(None);
        let said = lines(&shown, (None, None));
        render(
            (&showing, &said),
            rect,
            (Color::Yellow, &colours),
            &mut buffer,
        );
        for at in buffer.area.positions() {
            let cell = &buffer[at];
            let (bg, plain) = [(dark, false), (Color::Reset, true)][usize::from(rect.contains(at))];
            assert_eq!((cell.bg, cell.modifier.is_empty()), (bg, plain), "{at:?}");
        }
    }

    /// TST-08 (pure supplement): with the RGB values of the colour and the
    /// background known, the text fades from its colour toward the
    /// background over the fade.
    #[test]
    fn tst_08_with_rgb_values_the_text_fades_to_the_background() {
        let mut colours = Colours::new(None);
        colours.reply(Reply {
            slot: Slot::Index(3),
            rgb: [200, 100, 0],
        });
        colours.reply(Reply {
            slot: Slot::Background,
            rgb: [0, 0, 0],
        });
        let shown = toast(Kind::Attention, "Build");
        let fg = |elapsed| drawn(&shown, elapsed, &colours).0[(14, 4)].fg;
        assert_eq!(fg(2399), Color::Yellow);
        assert_eq!(fg(2400), Color::Rgb(200, 100, 0));
        assert_eq!(fg(2550), Color::Rgb(100, 50, 0));
        assert_eq!(fg(2699), Color::Rgb(1, 0, 0));
        assert_eq!(drawn(&shown, 2550, &colours).1[4], "xxxxxxxxxxxx│ Bui… │");
    }

    /// TST-05 (pure supplement, #1492): a session's name is drawn in its
    /// colour after any chip, and the rest of the line in the toast's; a
    /// name cut short keeps its colour to its `…` and no further, one
    /// without a colour takes the toast's, and it fades from its own
    /// colour, or with the text while its RGB value is unknown.
    #[test]
    fn tst_05_a_sessions_name_is_in_its_colour() {
        let mut colours = Colours::new(None);
        for (slot, rgb) in [(Slot::Index(3), [200, 100, 0]), (Slot::Background, [0; 3])] {
            colours.reply(Reply { slot, rgb });
        }
        let named = |machine, colour, elapsed, width| {
            let news = toast(Kind::Attention, "vim");
            let said = Lines {
                name_colour: colour,
                ..lines(&news, (machine, Some("東京")))
            };
            let rect = Rect::new(0, 0, width, 3);
            let mut buffer = Buffer::empty(rect);
            let showing = showing(&news, elapsed, None, Timings::default());
            render(
                (&showing, &said),
                rect,
                (Color::Yellow, &colours),
                &mut buffer,
            );
            assert_eq!(buffer[(width - 1, 1)].fg, Color::Yellow, "the border");
            (2..width - 2)
                .map(|x| buffer[(x, 1)].fg)
                .collect::<Vec<_>>()
        };
        let line = |name, rest: Color| [vec![name; 4], vec![rest; 6]].concat();
        let (blue, yellow) = (Color::Rgb(0, 0, 200), Color::Yellow);
        assert_eq!(named(None, Some(blue), 400, 14), line(blue, yellow));
        assert_eq!(named(None, None, 400, 14), line(yellow, yellow));
        let remote = named(Some("pi"), Some(blue), 400, 19);
        assert_eq!(remote[5..], line(blue, yellow));
        assert!(!remote[..5].contains(&blue), "{remote:?}");
        assert_eq!(named(None, Some(blue), 400, 7), [blue; 3]);
        let cut = named(Some("pi"), Some(blue), 400, 11);
        assert_eq!(cut[5..], [blue; 2], "cut after the chip");
        let (half, fading) = (Color::Rgb(0, 0, 100), Color::Rgb(100, 50, 0));
        assert_eq!(named(None, Some(blue), 2550, 14), line(half, fading));
        let unknown = named(None, Some(Color::Cyan), 2550, 14);
        assert_eq!(unknown, line(fading, fading));
    }

    /// The border's cells in clockwise order from the top-left corner,
    /// each with its glyph.
    #[test]
    fn the_border_runs_clockwise_from_the_top_left_corner() {
        let rect = Rect::new(2, 1, 4, 3);
        let cells: Vec<_> = (0..perimeter(rect))
            .map(|index| {
                let (x, y) = border_cell(rect, index);
                (x, y, glyph(rect, x, y))
            })
            .collect();
        assert_eq!(
            cells,
            [
                (2, 1, "╭"),
                (3, 1, "─"),
                (4, 1, "─"),
                (5, 1, "╮"),
                (5, 2, "│"),
                (5, 3, "╯"),
                (4, 3, "─"),
                (3, 3, "─"),
                (2, 3, "╰"),
                (2, 2, "│"),
            ]
        );
    }

    /// A report at the host cell `column`, `row` (from 1).
    fn report(code: u16, column: u16, row: u16, released: bool) -> Mouse {
        Mouse {
            code,
            column,
            row,
            released,
        }
    }

    /// INP-05 and TST-08 (pure supplement): outside any gesture, the toast
    /// takes reports that land on it, and a left click it takes dismisses
    /// it; within a gesture begun before, or off its cells, it takes
    /// nothing. With no toast drawn nothing is taken. It covers a canvas
    /// that shares a cell with it.
    #[test]
    fn the_toast_takes_reports_outside_gestures_and_a_click_dismisses_it() {
        let rect = Some(Rect::new(111, 26, 9, 3));
        let click = report(0, 112, 28, false);
        assert_eq!(take(None, click, true), Taken::No);
        assert_eq!(take(rect, click, false), Taken::No);
        assert_eq!(take(rect, report(0, 111, 28, false), true), Taken::No);
        for other in [report(0, 120, 29, true), report(64, 120, 29, false)] {
            assert_eq!(take(rect, other, true), Taken::Kept);
        }
        let clicked = take(rect, click, true);
        assert_eq!(clicked, Taken::Dismissing);
        assert!(clicked.taken() && Taken::Kept.taken() && !Taken::No.taken());
        assert_eq!(
            clicked.asks(),
            Some(climon2_monitor::Look::Toast(
                climon2_monitor::Toasting::Dismiss
            ))
        );
        assert_eq!(Taken::Kept.asks(), None);
        assert_eq!(Taken::No.asks(), None);
        let below = Rect::new(0, 1, 120, 29);
        assert_eq!(canvas(below, None), below);
        assert_eq!(canvas(below, Some((80, 24))), Rect::new(0, 1, 80, 24));
        assert!(covers(rect, canvas(below, Some((112, 26)))));
        assert!(!covers(rect, canvas(below, Some((111, 29)))));
        assert!(!covers(None, below));
    }

    /// TRM-01 (pure supplement): a wide character that the toast's left
    /// edge would cut is blanked, so the border shows whole; a narrow one
    /// stays.
    #[test]
    fn a_wide_character_cut_by_the_toast_is_blanked() {
        let shown = toast(Kind::Notice, "Build");
        let showing = showing(&shown, 400, None, Timings::default());
        let mut buffer = Buffer::empty(Rect::new(0, 0, 20, 6));
        buffer.set_string(11, 3, "界", Style::new());
        buffer.set_string(11, 4, "a", Style::new());
        let rect = Rect::new(12, 3, 8, 3);
        let colours = Colours::new(None);
        render(
            (&showing, &said("Build")),
            rect,
            (Color::DarkGray, &colours),
            &mut buffer,
        );
        assert_eq!(buffer[(11, 3)].symbol(), " ");
        assert_eq!(buffer[(11, 4)].symbol(), "a");
        assert_eq!(buffer[(12, 3)].symbol(), "╭");
    }
}
