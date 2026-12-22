//! The status drawer and the status bar (chrome.md): the selected
//! session's label, status, control, key mode, error and links, and the
//! command palette's hint, in their default layout. Pure.
use super::*;
use climon2_core::config::tui::{StatusItem, StatusItemKind, Width as SetWidth};
use climon2_monitor::SessionState;

pub(super) mod links_slot;
mod row;

pub(super) use links_slot::LinksSlot;
use row::{CUE, Item, Width, cells, draw, fit, kept};

/// Between two items of a row: three spaces.
const GAP: u16 = 3;
/// The key-mode slot's width.
const MODE_SLOT: u16 = 8;
/// What the pending-prefix cue adds to the key mode, and says alone where
/// the row is too narrow.
const WAITING: &str = "prefix…";
/// The status drawer's border, rounded.
const BORDER: ratatui::symbols::border::Set = ratatui::symbols::border::ROUNDED;

/// What the status drawer or bar shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Status<'a> {
    /// The selected session's label, with any machine, or that none is
    /// selected.
    pub(super) label: String,
    /// The status label and its state, while a session shows one.
    pub(super) status: Option<(&'a str, SessionState)>,
    /// The control slot; empty when blank.
    pub(super) control: &'a str,
    /// The key mode's name, always shown.
    pub(super) mode: &'a str,
    /// Whether the prefix was pressed and the next key is awaited, which
    /// the pending-prefix cue in the key mode's slot says.
    pub(super) waiting: bool,
    pub(super) error: Option<&'a str>,
    /// The links slot, while a relay is remembered.
    pub(super) links: Option<LinksSlot>,
    /// The command palette's hint, while key hints are on.
    pub(super) hint: Option<&'a str>,
    /// `tui.status_bar.items`: what shows, in what order and how wide, or
    /// `None` for the default layout.
    pub(super) items: Option<&'a [StatusItem]>,
    /// The session's colour, which paints the label and the drawer's
    /// border (#861); bright black lines and a plain label without one.
    pub(super) colour: Option<Color>,
}

/// A part of the status drawer or bar that a click acts on (chrome.md,
/// "Mouse").
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Spot {
    /// Opens the annotations editor.
    Label,
    /// Opens the links dialog.
    Links,
    /// Opens the command palette.
    Hint,
    /// The drawer's heading's `⌕`: opens the sessions list.
    Search,
}

impl Spot {
    /// The command a click on this part runs.
    pub(crate) fn command(self) -> Command {
        Command::Consumer(match self {
            Self::Label => ConsumerCommand::Annotations,
            Self::Links => ConsumerCommand::Links,
            Self::Hint => ConsumerCommand::Palette,
            Self::Search => ConsumerCommand::SessionsList,
        })
    }
}

impl Status<'_> {
    /// The label, `width` wide, as text in the session's colour.
    fn label(&self, width: Width, theme: Theme) -> Item {
        let style = self
            .colour
            .map_or(Style::new(), |colour| theme.text(colour));
        Item {
            style,
            ..Item::new(self.label.as_str(), width).spot(Spot::Label)
        }
    }

    /// The status slot, `width` wide: the status label in its state's
    /// style, or blank.
    fn status(&self, theme: Theme, width: Width) -> Item {
        self.status.map_or_else(
            || Item::new("", width),
            |(text, state)| {
                let span = theme.label(state, text);
                Item {
                    style: span.style,
                    ..Item::new(span.content, width)
                }
            },
        )
    }

    /// The status slot: [`STATUS_SLOT`] cells, or its label's width when
    /// that is wider, so a Windows NTSTATUS such as `Failed (0xC000013A)`
    /// shows whole (#658).
    fn status_slot(&self, theme: Theme) -> Item {
        let item = self.status(theme, Width::Natural);
        let width = Width::Cells(cells(&item.text).max(STATUS_SLOT));
        Item { width, ..item }
    }

    /// What `kind` shows now, at its content's width, unless it shows
    /// nothing: the links without a relay, the hint with key hints off.
    fn item(&self, kind: StatusItemKind, theme: Theme) -> Option<Item> {
        let natural = |text: &str| Item::new(text, Width::Natural);
        let items = [
            (
                StatusItemKind::Status,
                Some(self.status(theme, Width::Natural)),
            ),
            (StatusItemKind::Control, Some(natural(self.control))),
            (StatusItemKind::KeyMode, Some(self.mode(Width::Natural))),
            (
                StatusItemKind::Error,
                Some(natural(self.error.unwrap_or_default())),
            ),
            (StatusItemKind::Links, self.links(theme)),
            (
                StatusItemKind::Label,
                Some(self.label(Width::Natural, theme)),
            ),
            (
                StatusItemKind::PaletteHint,
                self.hint.map(|hint| natural(hint).spot(Spot::Hint)),
            ),
        ];
        let shown = items.into_iter().find(|(listed, _)| *listed == kind);
        shown.and_then(|(_, item)| item)
    }

    /// The items `listed` names, in its order, on a row `row` cells wide:
    /// each at its set width, or its content's.
    fn listed(&self, listed: &[StatusItem], row: u16, theme: Theme) -> Vec<Item> {
        let shown = |entry: &StatusItem| {
            let item = self.item(entry.item, theme)?;
            let Some(width) = entry.width else {
                return Some(item);
            };
            let reserved = reserved(width, row);
            Some(set(item, reserved))
        };
        listed.iter().filter_map(shown).collect()
    }

    /// The slots both the drawer's inside row and the bar show, in order:
    /// status, control, key mode, error and links.
    fn slots(&self, theme: Theme) -> Vec<Item> {
        let mut slots = vec![
            self.status_slot(theme),
            Item::new(self.control, Width::Cells(CONTROL_SLOT)),
            self.mode_slot(),
            Item::new(self.error.unwrap_or_default(), Width::Rest),
        ];
        slots.extend(self.links(theme));
        slots
    }

    /// The links slot at its content's width, while a relay is remembered:
    /// its marks alone once it has to give way.
    fn links(&self, theme: Theme) -> Option<Item> {
        let slot = self.links.as_ref()?;
        let (marks, text) = (slot.styles(theme), slot.text());
        Some(Item {
            short: Some(text.chars().take(marks.len()).collect()),
            marks,
            ..Item::new(text, Width::Natural).spot(Spot::Links)
        })
    }

    /// The key mode's name, `width` wide, or while the prefix waits the
    /// pending-prefix cue at its own width, which never goes (chrome.md,
    /// "The pending-prefix cue").
    fn mode(&self, width: Width) -> Item {
        if !self.waiting {
            return Item::new(self.mode, width);
        }
        Item {
            style: CUE,
            short: Some(WAITING.to_owned()),
            stays: true,
            ..Item::new(format!("{} · {WAITING}", self.mode), Width::Natural)
        }
    }

    /// The key-mode slot: [`MODE_SLOT`] cells, or the cue's width.
    fn mode_slot(&self) -> Item {
        self.mode(Width::Cells(MODE_SLOT))
    }

    /// The status bar on the row `area`: the label, the slots and the
    /// hint, on the drawer `tint`, or reversed without one. Returns where
    /// the parts a click acts on were drawn.
    pub(super) fn bar(
        &self,
        buffer: &mut Buffer,
        area: Rect,
        (theme, tint): (Theme, Option<Color>),
    ) -> Vec<(Spot, Rect)> {
        buffer.set_style(area, base(tint));
        self.header(buffer, area, theme)
    }

    /// The header on the row `area`: the label, the slots and the hint,
    /// or the items the setting lists, over what is drawn there. Returns
    /// where the parts a click acts on were drawn.
    pub(super) fn header(
        &self,
        buffer: &mut Buffer,
        area: Rect,
        theme: Theme,
    ) -> Vec<(Spot, Rect)> {
        if let Some(listed) = self.items {
            let items = self.listed(listed, area.width, theme);
            return draw(buffer, area, items);
        }
        let mut items = vec![self.label(Width::Natural, theme)];
        items.extend(self.slots(theme));
        let hint = self
            .hint
            .map(|hint| Item::new(hint, Width::Natural).spot(Spot::Hint));
        items.extend(hint);
        draw(buffer, area, items)
    }

    /// The three-row status drawer in `area`: a rounded border in the
    /// session's colour, or bright black without one, with the label set
    /// into its top on the left and the hint on the right, and the slots
    /// on the row inside. Returns where the parts a click acts on were
    /// drawn.
    pub(super) fn drawer(
        &self,
        buffer: &mut Buffer,
        area: Rect,
        theme: Theme,
    ) -> Vec<(Spot, Rect)> {
        let line = Style::new().fg(theme.colour(self.colour.unwrap_or(BRIGHT_BLACK)));
        let width = area.width;
        let inner = width.saturating_sub(2);
        let row = |left: &str, fill: &str, right: &str| {
            format!("{left}{}{right}", fill.repeat(inner.into()))
        };
        let (top, middle, bottom) = (area.y, area.y + 1, area.y + 2);
        let edges = [
            (
                top,
                row(BORDER.top_left, BORDER.horizontal_top, BORDER.top_right),
            ),
            (
                middle,
                row(BORDER.vertical_left, " ", BORDER.vertical_right),
            ),
            (
                bottom,
                row(
                    BORDER.bottom_left,
                    BORDER.horizontal_bottom,
                    BORDER.bottom_right,
                ),
            ),
        ];
        for (y, text) in edges {
            buffer.set_stringn(area.x, y, text, width.into(), line);
        }
        let within_edges = |y| Rect::new(area.x + 2, y, width.saturating_sub(4), 1);
        let mut spots = self.titles(buffer, within_edges(top), theme);
        let inside = within_edges(middle);
        // The border's colour is for lines: what the row says takes the
        // default foreground (chrome.md, "Colour").
        buffer.set_style(inside, Style::reset());
        let slots = match self.items {
            Some(listed) => self.listed(&within(listed, false), inside.width, theme),
            None => self.slots(theme),
        };
        spots.extend(draw(buffer, inside, slots));
        spots
    }

    /// Sets the label on the left and the hint on the right into the top
    /// border's row `area`, each with a space either side and cut or padded
    /// within them, keeping them as the setting's list, or the default's,
    /// orders them. Returns where they were drawn.
    fn titles(&self, buffer: &mut Buffer, area: Rect, theme: Theme) -> Vec<(Spot, Rect)> {
        let listed = self
            .items
            .map_or_else(|| BORDER_ITEMS.to_vec(), |listed| within(listed, true));
        let spaced = |item: Item| {
            let padded = |cells: u16| Width::Cells(cells.saturating_add(2));
            Item {
                width: item.needs().map_or(item.width, padded),
                ..item
            }
        };
        let mut items: Vec<Item> = self
            .listed(&listed, area.width, theme)
            .into_iter()
            .map(spaced)
            .collect();
        items.truncate(kept(&items, area.width));
        let (left, right): (Vec<Item>, Vec<Item>) = items
            .into_iter()
            .partition(|item| item.spot == Some(Spot::Label));
        let row: Vec<Item> = left
            .into_iter()
            .chain([Item::new("", Width::Rest)])
            .chain(right)
            .collect();
        let mut spots = Vec::new();
        for (index, x, cells) in fit(&row, area.width) {
            let item = &row[index];
            let Some(spot) = item.spot else { continue };
            let inner = usize::from(cells.saturating_sub(2));
            let text = truncate(&item.text, inner);
            let pad = " ".repeat(inner.saturating_sub(text.width()));
            let x = area.x + x;
            buffer.set_stringn(
                x,
                area.y,
                format!(" {text}{pad} "),
                cells.into(),
                Style::reset().patch(item.style),
            );
            spots.push((spot, Rect::new(x, area.y, cells, 1)));
        }
        spots
    }
}

/// `item` at the set width of `reserved` cells: its text cut to them, or
/// the cue's short text where the whole does not fit.
fn set(item: Item, reserved: u16) -> Item {
    let short = item
        .short
        .filter(|_| item.stays && cells(&item.text) > reserved);
    Item {
        text: short.unwrap_or(item.text),
        short: None,
        width: Width::Cells(reserved),
        ..item
    }
}

/// The status bar's background: the drawer `tint`, or reverse video
/// without one.
pub(super) fn base(tint: Option<Color>) -> Style {
    tint.map_or_else(|| Style::new().reversed(), |tint| Style::new().bg(tint))
}

/// The top border's items without the setting: the label, then the hint.
const BORDER_ITEMS: [StatusItem; 2] = [
    StatusItem {
        item: StatusItemKind::Label,
        width: None,
    },
    StatusItem {
        item: StatusItemKind::PaletteHint,
        width: None,
    },
];

/// The entries of `listed` the drawer sets into its top border, the label
/// and the hint, when `border`, and otherwise those of its inside row, in
/// the list's order.
fn within(listed: &[StatusItem], border: bool) -> Vec<StatusItem> {
    let bordered = |entry: &&StatusItem| {
        matches!(
            entry.item,
            StatusItemKind::Label | StatusItemKind::PaletteHint
        ) == border
    };
    listed.iter().filter(bordered).copied().collect()
}

/// The cells a set `width` reserves on a row `row` cells wide: a
/// percentage rounds down, and is at least 1 cell.
fn reserved(width: SetWidth, row: u16) -> u16 {
    match width {
        SetWidth::Cells(cells) => cells,
        SetWidth::Percent(percent) => {
            let cells = u32::from(row) * u32::from(percent) / 100;
            u16::try_from(cells).unwrap_or(row).max(1)
        }
    }
}

/// Bright black, palette index 8, for lines.
const BRIGHT_BLACK: Color = Color::DarkGray;

#[cfg(test)]
pub(super) mod tests {
    use super::links_slot::tests::{on, relay};
    use super::*;

    /// The links slot of a monitor with one relay, `yak`, whose session is
    /// selected: `○● yak`.
    pub(super) fn links() -> Option<LinksSlot> {
        LinksSlot::new(&[relay(1, "yak", None)], Some(&on(1)), false)
    }

    /// The text of each row of `buffer`.
    fn rows(buffer: &Buffer) -> Vec<String> {
        (0..buffer.area.height)
            .map(|y| {
                (0..buffer.area.width)
                    .map(|x| buffer[(x, y)].symbol())
                    .collect()
            })
            .collect()
    }

    pub(in crate::screen) fn running() -> Status<'static> {
        Status {
            label: "api • vim notes.txt".to_owned(),
            status: Some(("Running", SessionState::Running)),
            control: "Controlling",
            mode: "Direct",
            waiting: false,
            error: None,
            links: None,
            hint: Some("Ctrl+P: Commands"),
            items: None,
            colour: None,
        }
    }

    pub(super) fn drawer(status: &Status<'_>, width: u16) -> Vec<String> {
        let area = Rect::new(0, 0, width, 3);
        let mut buffer = Buffer::empty(area);
        status.drawer(&mut buffer, area, Theme::new(None));
        rows(&buffer)
    }

    pub(super) fn bar(status: &Status<'_>, width: u16) -> String {
        let area = Rect::new(0, 0, width, 1);
        let mut buffer = Buffer::empty(area);
        status.bar(&mut buffer, area, (Theme::new(None), None));
        rows(&buffer).remove(0)
    }

    /// CHR-06 (pure supplement; chrome.md, "Mouse"): a click on the label
    /// opens the annotations editor, on the links slot the links dialog,
    /// on the hint the command palette and on `⌕` the sessions list.
    #[test]
    fn each_spot_opens_its_own_element() {
        let opens = |spot: Spot| spot.command();
        let consumer = Command::Consumer;
        assert_eq!(opens(Spot::Label), consumer(ConsumerCommand::Annotations));
        assert_eq!(opens(Spot::Links), consumer(ConsumerCommand::Links));
        assert_eq!(opens(Spot::Hint), consumer(ConsumerCommand::Palette));
        assert_eq!(opens(Spot::Search), consumer(ConsumerCommand::SessionsList));
    }

    /// CHR-01 and CHR-13 (pure supplement; chrome.md, "The status
    /// drawer"): the label and the hint are set into the top border, and
    /// the inside row holds the status in 18 cells, the control in 15, the
    /// key mode in 8 and the error in the rest, three spaces apart.
    #[test]
    fn the_status_drawer_sets_the_label_and_hint_in_its_border() {
        let status = Status {
            error: Some("connection refused"),
            ..running()
        };
        assert_eq!(
            drawer(&status, 75),
            [
                "╭─ api • vim notes.txt ──────────────────────────────── Ctrl+P: Commands ─╮",
                "│  Running             Controlling       Direct     connection refused    │",
                "╰─────────────────────────────────────────────────────────────────────────╯",
            ]
        );
    }

    /// CHR-01 (pure supplement): with no session selected the label says
    /// so, status and control are blank, and the key mode still shows;
    /// with key hints off there is no hint.
    #[test]
    fn with_no_session_the_drawer_shows_only_the_label_and_the_key_mode() {
        let status = Status {
            label: "No session selected".to_owned(),
            mode: "Prefixed",
            ..Status::default()
        };
        assert_eq!(
            drawer(&status, 60),
            [
                "╭─ No session selected ────────────────────────────────────╮",
                "│                                        Prefixed          │",
                "╰──────────────────────────────────────────────────────────╯",
            ]
        );
    }

    /// CHR-03 and CHR-13 (pure supplement; chrome.md, "The status bar"):
    /// the bar shows the label, the slots and the links, with the hint on
    /// the right, and drops items from the end when too narrow.
    #[test]
    fn the_status_bar_shows_the_same_slots_on_one_row() {
        let status = Status {
            label: "vim".to_owned(),
            links: links(),
            ..running()
        };
        assert_eq!(
            bar(&status, 84),
            "vim    Running             Controlling       Direct        ○● yak   Ctrl+P: Commands"
        );
        assert_eq!(
            bar(&status, 70),
            "vim    Running             Controlling       Direct             ○● yak"
        );
        let unlinked = Status {
            label: "vim".to_owned(),
            ..running()
        };
        assert_eq!(
            bar(&unlinked, 75),
            "vim    Running             Controlling       Direct        Ctrl+P: Commands"
        );
        assert_eq!(bar(&unlinked, 10), "vim       ");
    }

    /// CHR-08 (pure supplement): the bar sits on the drawer tint, its status
    /// label over it in its state's style; without a tint it is reversed
    /// and the label's cells take only their state's style.
    #[test]
    fn the_status_bar_is_tinted_or_reversed() {
        let status = Status {
            label: "vim".to_owned(),
            status: Some(("Failed (exit 2)", SessionState::FailedExit)),
            hint: None,
            ..running()
        };
        let styles = |tint| {
            let area = Rect::new(0, 0, 40, 1);
            let mut buffer = Buffer::empty(area);
            status.bar(&mut buffer, area, (Theme::new(None), tint));
            let cell = |x: u16| {
                (
                    buffer[(x, 0)].fg,
                    buffer[(x, 0)].bg,
                    buffer[(x, 0)].modifier,
                )
            };
            (cell(0), cell(6))
        };
        let tint = Color::Rgb(20, 20, 20);
        let plain = Modifier::empty();
        assert_eq!(
            styles(Some(tint)),
            ((Color::Reset, tint, plain), (Color::Red, tint, plain))
        );
        assert_eq!(
            styles(None),
            (
                (Color::Reset, Color::Reset, Modifier::REVERSED),
                (Color::Red, Color::Reset, plain)
            )
        );
    }

    /// CHR-08 and CHR-10 (pure supplement): in monochrome the whole bar is
    /// reversed, a coloured session's label too, as it has no colour there.
    #[test]
    fn chr_10_in_monochrome_a_coloured_sessions_label_stays_reversed() {
        let theme = Theme::new(Some(std::ffi::OsStr::new("1")));
        let area = Rect::new(0, 0, 60, 1);
        let drawn = |colour| {
            let status = Status {
                label: "vim".to_owned(),
                status: None,
                colour,
                ..running()
            };
            let mut buffer = Buffer::empty(area);
            status.bar(&mut buffer, area, (theme, None));
            buffer
        };
        let plain = drawn(None);
        assert_eq!(plain[(0, 0)].symbol(), "v");
        assert_eq!(plain[(0, 0)].modifier, Modifier::REVERSED);
        for colour in [Color::Green, Color::Black, Color::DarkGray] {
            assert_eq!(drawn(Some(colour)), plain, "{colour:?}");
        }
    }

    /// CHR-10 (pure supplement): the drawer's border is bright black, and
    /// in monochrome has no colour.
    #[test]
    fn the_drawers_border_is_bright_black() {
        let area = Rect::new(0, 0, 40, 3);
        for (theme, colour) in [
            (Theme::new(None), Color::DarkGray),
            (Theme::new(Some(std::ffi::OsStr::new("1"))), Color::Reset),
        ] {
            let mut buffer = Buffer::empty(area);
            running().drawer(&mut buffer, area, theme);
            assert_eq!(buffer[(0, 0)].fg, colour);
            assert_eq!(buffer[(39, 1)].fg, colour);
            assert_eq!(buffer[(5, 0)].fg, Color::Reset, "the label");
        }
    }

    /// CHR-10 and LNK-07 (pure supplement; chrome.md, "Colour"): the
    /// drawer's border takes the session's colour, black and bright black
    /// too, and the control, the key mode, the error and the links slot
    /// inside it the default foreground.
    #[test]
    fn the_drawers_inside_row_is_not_in_the_borders_colour() {
        for colour in [Color::Green, Color::Black, Color::DarkGray] {
            let status = Status {
                error: Some("refused"),
                links: links(),
                colour: Some(colour),
                ..running()
            };
            let area = Rect::new(0, 0, 80, 3);
            let mut buffer = Buffer::empty(area);
            status.drawer(&mut buffer, area, Theme::new(None));
            assert_eq!(buffer[(0, 1)].fg, colour);
            assert_eq!(buffer[(79, 1)].fg, colour);
            // From the control slot to the links slot's last cell.
            let inside: Vec<_> = (23..78).map(|x| buffer[(x, 1)].fg).collect();
            assert_eq!(inside, [Color::Reset; 55], "{colour:?}");
        }
    }

    /// CHR-10 (pure supplement, #1210): a black session's label is bright
    /// black, to be read, in the drawer's black border and in the bar; a
    /// bright black session's label and border are both bright black.
    #[test]
    fn chr_10_a_black_sessions_label_is_bright_black_in_a_black_border() {
        for (colour, line) in [
            (Color::Black, Color::Black),
            (Color::DarkGray, Color::DarkGray),
        ] {
            let status = Status {
                colour: Some(colour),
                ..running()
            };
            let area = Rect::new(0, 0, 60, 3);
            let mut buffer = Buffer::empty(area);
            status.drawer(&mut buffer, area, Theme::new(None));
            let cell = |x, y| (buffer[(x, y)].symbol(), buffer[(x, y)].fg);
            assert_eq!(cell(3, 0), ("a", Color::DarkGray), "the name");
            assert_eq!(cell(9, 0), ("v", Color::DarkGray), "the title");
            assert_eq!(cell(0, 0), ("╭", line));
            assert_eq!(cell(0, 1), ("│", line));
            let area = Rect::new(0, 0, 60, 1);
            let mut buffer = Buffer::empty(area);
            status.bar(&mut buffer, area, (Theme::new(None), Some(Color::Blue)));
            let text: Vec<_> = (0..4).map(|x| buffer[(x, 0)].fg).collect();
            assert!(text.contains(&Color::DarkGray), "the bar's label");
            assert!(!text.contains(&Color::Black), "the bar's label");
        }
    }

    /// CHR-06 (pure supplement; chrome.md, "Mouse"): the drawer and the
    /// bar say where the label, the links slot and the hint were drawn, the
    /// parts a click acts on; a part not drawn has no spot.
    #[test]
    fn the_label_links_and_hint_are_where_they_were_drawn() {
        let status = Status {
            label: "vim".to_owned(),
            links: links(),
            ..running()
        };
        let area = Rect::new(0, 0, 80, 3);
        let mut buffer = Buffer::empty(area);
        let spots = status.drawer(&mut buffer, area, Theme::new(None));
        assert_eq!(
            spots,
            [
                (Spot::Label, Rect::new(2, 0, 5, 1)),
                (Spot::Hint, Rect::new(60, 0, 18, 1)),
                (Spot::Links, Rect::new(72, 1, 6, 1)),
            ]
        );
        let row = Rect::new(0, 0, 84, 1);
        let spots = status.bar(&mut Buffer::empty(row), row, (Theme::new(None), None));
        assert_eq!(
            spots,
            [
                (Spot::Label, Rect::new(0, 0, 3, 1)),
                (Spot::Links, Rect::new(59, 0, 6, 1)),
                (Spot::Hint, Rect::new(68, 0, 16, 1)),
            ]
        );
        let narrow = Rect::new(0, 0, 10, 1);
        let spots = status.bar(&mut Buffer::empty(narrow), narrow, (Theme::new(None), None));
        assert_eq!(spots, [(Spot::Label, Rect::new(0, 0, 3, 1))]);
    }

    /// The setting's entry for `item`, with `width` if set.
    pub(super) fn entry(item: StatusItemKind, width: Option<SetWidth>) -> StatusItem {
        StatusItem { item, width }
    }

    /// CHR-14 (pure supplement; chrome.md, "Choosing the items"): with the
    /// setting the bar shows the items listed, in list order, three spaces
    /// apart, each at its content's width; an item left out is hidden.
    #[test]
    fn the_bar_shows_the_items_listed_in_their_order() {
        let items = [
            entry(StatusItemKind::KeyMode, None),
            entry(StatusItemKind::Label, None),
            entry(StatusItemKind::PaletteHint, None),
            entry(StatusItemKind::Error, None),
        ];
        let status = Status {
            label: "vim".to_owned(),
            error: Some("refused"),
            items: Some(&items),
            ..running()
        };
        assert_eq!(
            bar(&status, 50),
            "Direct   vim   Ctrl+P: Commands   refused         "
        );
    }

    /// CHR-14 (pure supplement; chrome.md, "Choosing the items"): in the
    /// status drawer the label and the hint stay set into the top border,
    /// on the left and the right, at any set width, and the other items
    /// fill the inside row in the list's order.
    #[test]
    fn the_drawer_sets_the_label_and_hint_in_its_border_and_the_rest_inside() {
        let items = [
            entry(StatusItemKind::Error, Some(SetWidth::Cells(10))),
            entry(StatusItemKind::PaletteHint, None),
            entry(StatusItemKind::Status, None),
            entry(StatusItemKind::Label, Some(SetWidth::Cells(5))),
        ];
        let status = Status {
            error: Some("connection refused"),
            items: Some(&items),
            ..running()
        };
        assert_eq!(
            drawer(&status, 40),
            [
                "╭─ api … ─────────── Ctrl+P: Commands ─╮",
                "│ connectio…    Running                │",
                "╰──────────────────────────────────────╯",
            ]
        );
        let wide = [entry(StatusItemKind::Label, Some(SetWidth::Percent(50)))];
        let status = Status {
            label: "vim".to_owned(),
            items: Some(&wide),
            ..running()
        };
        assert_eq!(drawer(&status, 24)[0], "╭─ vim        ─────────╮");
    }
}
