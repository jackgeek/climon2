//! The status drawer and the status bar (chrome.md): the selected
//! session's label, status, control, key mode, error and links, and the
//! command palette's hint, in their default layout. Pure.
use super::*;
use climon2_core::config::tui::{StatusItem, StatusItemKind, Width as SetWidth};
use climon2_monitor::SessionState;

pub(super) mod links_slot;
mod row;

pub(super) use links_slot::LinksSlot;
use row::{CUE, Item, Width, cells, draw};

/// Between two items of a row: three spaces.
const GAP: u16 = 3;
/// The key-mode slot's width.
const MODE_SLOT: u16 = 8;
/// What the pending-prefix cue adds to the key mode, and says alone where
/// the row is too narrow.
const WAITING: &str = "prefix…";

/// What the status drawer or bar shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Status<'a> {
    /// The selected session's label, which carries no machine (LNK-09),
    /// or that none is selected.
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
    /// Whether the error slot says the session's own error, which
    /// `tui.theme.bar.error` styles, and not a notice.
    pub(super) failed: bool,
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
    /// The drawer's heading's `≪` or `≫`: runs Toggle collapsed sessions
    /// drawer.
    Fold,
}

/// What a click on each part runs, in [`Spot`]'s order.
const RUNS: [ConsumerCommand; 5] = [
    ConsumerCommand::Annotations,
    ConsumerCommand::Links,
    ConsumerCommand::Palette,
    ConsumerCommand::SessionsList,
    ConsumerCommand::CollapseDrawer,
];

impl Spot {
    /// The command a click on this part runs.
    pub(crate) fn command(self) -> Command {
        Command::Consumer(RUNS[self as usize])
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
            (
                StatusItemKind::Control,
                Some(self.control(Width::Natural, theme)),
            ),
            (
                StatusItemKind::KeyMode,
                Some(self.mode(Width::Natural, theme)),
            ),
            (
                StatusItemKind::Error,
                Some(self.error(Width::Natural, theme)),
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
            self.control(Width::Cells(CONTROL_SLOT), theme),
            self.mode_slot(theme),
            self.error(Width::Rest, theme),
        ];
        slots.extend(self.links(theme));
        slots
    }

    /// The control slot, `width` wide, as `tui.theme.bar.control` says.
    fn control(&self, width: Width, theme: Theme) -> Item {
        Item {
            style: theme.control(),
            control: true,
            ..Item::new(self.control, width)
        }
    }

    /// The error slot, `width` wide: the session's own error as
    /// `tui.theme.bar.error` says, a notice in the row's style.
    fn error(&self, width: Width, theme: Theme) -> Item {
        Item {
            style: [Style::new(), theme.error()][usize::from(self.failed)],
            ..Item::new(self.error.unwrap_or_default(), width)
        }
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

    /// The key mode's name, `width` wide, as `tui.theme.bar.mode` says, or while the prefix waits the
    /// pending-prefix cue at its own width, bold as well, which never goes
    /// (chrome.md, "The pending-prefix cue").
    fn mode(&self, width: Width, theme: Theme) -> Item {
        let style = theme.mode();
        if !self.waiting {
            return Item {
                style,
                ..Item::new(self.mode, width)
            };
        }
        Item {
            style: style.patch(CUE),
            short: Some(WAITING.to_owned()),
            stays: true,
            ..Item::new(format!("{} · {WAITING}", self.mode), Width::Natural)
        }
    }

    /// The key-mode slot: [`MODE_SLOT`] cells, or the cue's width.
    fn mode_slot(&self, theme: Theme) -> Item {
        self.mode(Width::Cells(MODE_SLOT), theme)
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
        draw(buffer, area, self.items(area.width, theme))
    }

    /// Whether the header on a row `width` cells wide shows the control
    /// slot's word whole: it may be left out of the items the setting
    /// lists, dropped from a narrow row, or cut.
    pub(super) fn says(&self, width: u16, theme: Theme) -> bool {
        row::whole(self.items(width, theme), width)
    }

    /// The header's items on a row `width` cells wide: the label, the
    /// slots and the hint, or the items the setting lists.
    fn items(&self, width: u16, theme: Theme) -> Vec<Item> {
        if let Some(listed) = self.items {
            return self.listed(listed, width, theme);
        }
        let mut items = vec![self.label(Width::Natural, theme)];
        items.extend(self.slots(theme));
        let hint = self
            .hint
            .map(|hint| Item::new(hint, Width::Natural).spot(Spot::Hint));
        items.extend(hint);
        items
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

#[cfg(test)]
pub(super) mod tests {
    use super::links_slot::tests::{on, relay};
    use super::*;
    use crate::theme::tests::{Host, themed};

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
            failed: false,
            links: None,
            hint: Some("Ctrl+P: Commands"),
            items: None,
            colour: None,
        }
    }

    pub(super) fn bar(status: &Status<'_>, width: u16) -> String {
        let area = Rect::new(0, 0, width, 1);
        let mut buffer = Buffer::empty(area);
        status.bar(&mut buffer, area, (Theme::new(None), None));
        rows(&buffer).remove(0)
    }

    /// CHR-06 (pure supplement; chrome.md, "Mouse"): a click on the label
    /// opens the annotations editor, on the links slot the links dialog,
    /// on the hint the command palette and on `⌕` the sessions list; on
    /// `≪` or `≫` it runs Toggle collapsed sessions drawer.
    #[test]
    fn each_spot_opens_its_own_element() {
        let opens = |spot: Spot| spot.command();
        let consumer = Command::Consumer;
        assert_eq!(opens(Spot::Label), consumer(ConsumerCommand::Annotations));
        assert_eq!(opens(Spot::Links), consumer(ConsumerCommand::Links));
        assert_eq!(opens(Spot::Hint), consumer(ConsumerCommand::Palette));
        assert_eq!(opens(Spot::Search), consumer(ConsumerCommand::SessionsList));
        assert_eq!(opens(Spot::Fold), consumer(ConsumerCommand::CollapseDrawer));
    }

    /// CHR-01 (pure supplement): with no session selected the label says
    /// so, status and control are blank, and the key mode still shows;
    /// with key hints off there is no hint.
    #[test]
    fn with_no_session_the_bar_shows_only_the_label_and_the_key_mode() {
        let status = Status {
            label: "No session selected".to_owned(),
            mode: "Prefixed",
            ..Status::default()
        };
        assert_eq!(
            bar(&status, 70),
            "No session selected                                          Prefixed "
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

    /// CHR-10 (pure supplement, #1210): a black session's label is bright
    /// black, to be read, as a bright black one's is.
    #[test]
    fn chr_10_a_black_sessions_label_is_bright_black() {
        for colour in [Color::Black, Color::DarkGray] {
            let status = Status {
                colour: Some(colour),
                ..running()
            };
            let area = Rect::new(0, 0, 60, 1);
            let mut buffer = Buffer::empty(area);
            status.bar(&mut buffer, area, (Theme::new(None), Some(Color::Blue)));
            let cell = |x| (buffer[(x, 0)].symbol(), buffer[(x, 0)].fg);
            assert_eq!(cell(0), ("a", Color::DarkGray), "the name");
            assert_eq!(cell(6), ("v", Color::DarkGray), "the title");
        }
    }

    /// CHR-06 (pure supplement; chrome.md, "Mouse"): the bar
    /// says where the label, the links slot and the hint were drawn, the
    /// parts a click acts on; a part not drawn has no spot.
    #[test]
    fn the_label_links_and_hint_are_where_they_were_drawn() {
        let status = Status {
            label: "vim".to_owned(),
            links: links(),
            ..running()
        };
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

    /// CLP-05 (pure supplement, #2030; chrome.md, "Too narrow" and
    /// "Widths"): the header says whether it shows the control slot's
    /// word whole. With no setting it does from the width that holds the
    /// label, the status slot and the control slot; with the setting,
    /// where the slot is listed and its width holds the word.
    #[test]
    fn the_header_says_whether_it_shows_the_control_slots_word_whole() {
        let theme = Theme::new(None);
        let status = Status {
            label: "vim".to_owned(),
            control: "Snapshot",
            ..running()
        };
        for width in 0..=90 {
            let drawn = bar(&status, width).contains("Snapshot");
            assert_eq!(status.says(width, theme), drawn, "{width}");
            assert_eq!(drawn, width >= 3 + GAP + 18 + GAP + CONTROL_SLOT);
        }
        let control = |cells: u16| entry(StatusItemKind::Control, Some(SetWidth::Cells(cells)));
        let free = entry(StatusItemKind::Control, None);
        let mode = entry(StatusItemKind::KeyMode, None);
        let label = entry(StatusItemKind::Label, None);
        let cases: [(&[StatusItem], u16, bool); 9] = [
            (&[label, control(8)], 40, true),
            (&[label, control(7)], 40, false),
            (&[label, mode], 40, false),
            (&[], 40, false),
            (&[label, free], 3 + GAP + 8, true),
            (&[label, free], 3 + GAP + 7, false),
            // The first item is cut, not dropped.
            (&[free, mode], 8, true),
            (&[free, mode], 7, false),
            (&[mode, free, label], 6 + GAP + 8, true),
        ];
        for (items, width, whole) in cases {
            let status = Status {
                items: Some(items),
                ..status.clone()
            };
            assert_eq!(status.says(width, theme), whole, "{items:?} {width}");
            let drawn = bar(&status, width).contains("Snapshot");
            assert_eq!(drawn, whole, "{items:?} {width}");
        }
    }

    /// CHR-02, CHR-08, CHR-10 and SET-01 (pure supplement, #2054):
    /// `bar.control` styles the control slot's word alone, whatever it
    /// says, on the band, on a tinted bar and with the items listed. On a
    /// bar in reverse video the word takes its style alone, as the status
    /// label does; in monochrome a colour alone leaves it reversed.
    #[test]
    fn chr_02_the_control_setting_styles_the_control_slot() {
        let listed = [entry(StatusItemKind::Control, Some(SetWidth::Cells(18)))];
        let tint = Color::Rgb(16, 16, 16);
        let area = Rect::new(0, 0, 80, 1);
        let drawn = |style: &str, host, (tint, items), control| {
            let config = format!("[tui.theme.bar]\ncontrol = {style}\n");
            let status = Status {
                control,
                items,
                error: Some("refused"),
                ..running()
            };
            let mut buffer = Buffer::empty(area);
            status.bar(&mut buffer, area, (themed(&config, host), tint));
            buffer
        };
        let shown = |buffer: &Buffer, fg, bg, modifier| -> String {
            let cells = buffer.content.iter();
            let cells =
                cells.filter(|cell| (cell.fg, cell.bg, cell.modifier) == (fg, bg, modifier));
            cells.map(|cell| cell.symbol()).collect()
        };
        let set = "{ color = \"magenta\", bold = true }";
        for control in ["Controlling", "Not controlling", "Read-only"] {
            for items in [None, Some(&listed[..])] {
                for (tint, bg) in [(Some(tint), tint), (None, Color::Reset)] {
                    let buffer = drawn(set, Host::Bright, (tint, items), control);
                    let word = shown(&buffer, Color::Magenta, bg, Modifier::BOLD);
                    assert_eq!(word, control, "{tint:?}");
                }
            }
        }
        let reversed = Modifier::REVERSED;
        let mono = |style| {
            let buffer = drawn(style, Host::Monochrome, (None, None), "Controlling");
            shown(&buffer, Color::Reset, Color::Reset, reversed)
        };
        assert!(mono("{ color = \"magenta\" }").contains("Controlling"));
        assert!(!mono("{ italic = true }").contains("Controlling"));
    }

    /// CHR-02, CHR-08, CHR-10, KEY-15 and SET-01 (pure supplement, #2054):
    /// the key mode is cyan and the session's error red, or as `bar.mode`
    /// and `bar.error` say, on a tint and, alone, on a bar in reverse
    /// video, with the items listed too; the pending-prefix cue is bold as
    /// well. A notice in the error slot keeps the row's own style, and in
    /// monochrome so do all three, but for the cue's bold.
    #[test]
    fn chr_02_the_key_mode_and_an_error_have_their_colours() {
        let set = "[tui.theme.bar]\nmode = { color = \"magenta\", italic = true }\n\
             error = { color = \"green\", fill = true }\n";
        let listed = [StatusItemKind::KeyMode, StatusItemKind::Error].map(|item| entry(item, None));
        let area = Rect::new(0, 0, 90, 1);
        let (none, bold, italic) = (Modifier::empty(), Modifier::BOLD, Modifier::ITALIC);
        let fill = Some(Color::Rgb(0, 60, 30));
        let (red, green) = ((Color::Red, None), (Color::Green, fill));
        for (config, (ink, slant), (wrong, fill)) in [
            ("", (Color::Cyan, none), red),
            (set, (Color::Magenta, italic), green),
        ] {
            let cases = [None, Some(&listed[..])]
                .into_iter()
                .flat_map(|items| [Some(Color::Blue), None].map(|tint| (items, tint)));
            for ((items, tint), failed) in cases.flat_map(|case| [(case, true), (case, false)]) {
                let resting = (
                    Color::Reset,
                    tint.unwrap_or_default(),
                    [Modifier::REVERSED, none][usize::from(tint.is_some())],
                );
                let own = tint.unwrap_or_default();
                for (waiting, word, weight) in
                    [(false, "Direct", none), (true, "Direct · prefix…", bold)]
                {
                    let status = Status {
                        waiting,
                        error: Some("refused"),
                        failed,
                        items,
                        ..running()
                    };
                    let mut buffer = Buffer::empty(area);
                    let theme = themed(config, Host::Bright);
                    status.bar(&mut buffer, area, (theme, tint));
                    let what = format!("{config:?} {tint:?} {waiting} {failed}");
                    assert_eq!(look(&buffer, word), (ink, own, slant | weight), "{what}");
                    let error = (wrong, fill.unwrap_or(own), none);
                    let wanted = [resting, error][usize::from(failed)];
                    assert_eq!(look(&buffer, "refused"), wanted, "{what}");
                    let theme = themed("", Host::Monochrome);
                    let mut buffer = Buffer::empty(area);
                    status.bar(&mut buffer, area, (theme, tint));
                    let (fg, bg, rest) = resting;
                    assert_eq!(look(&buffer, word), (fg, bg, rest | weight), "{what}");
                    assert_eq!(look(&buffer, "refused"), resting, "{what}");
                }
            }
        }
    }

    /// How every cell of `word` on `buffer`'s one row is drawn.
    fn look(buffer: &Buffer, word: &str) -> (Color, Color, Modifier) {
        let row = rows(buffer).remove(0);
        let at = row[..row.find(word).unwrap()].chars().count();
        let cells = &buffer.content[at..at + word.chars().count()];
        let looks = cells.iter().map(|cell| (cell.fg, cell.bg, cell.modifier));
        let looks: Vec<_> = looks.collect();
        assert!(looks.iter().all(|look| *look == looks[0]), "{looks:?}");
        looks[0]
    }
}
