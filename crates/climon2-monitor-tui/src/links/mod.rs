//! The links dialog (#512; the links dialog resolution of #474; redesigned
//! by #863, links-dialog.md): "Monitor links" opens it as a modal full
//! panel. A table lists every remembered relay, with a detail strip for the
//! highlighted one and a button for each relay command that applies (pair,
//! edit, disconnect, reconnect and forget), whose keys act here without the
//! prefix, and for closing, as Escape does. Pairing asks for the address,
//! the transport and the PIN, or only the PIN for a relay that forgot this
//! hub monitor, then lets the user name a new relay. Editing changes the
//! name, the address and the transport in one form. Forgetting asks first, Cancel focused. The monitor
//! library makes each change and says what it came to; a form it refused
//! stays open with why, to try again. What a relay's transport plugin asks
//! opens in a box over the dialog, only by its command, or over the form of
//! the pairing that waits on it. Nothing the dialog
//! receives reaches a session.
mod answering;
mod bar;
mod chooser;
mod draw;
mod field;
mod forms;
mod needs;
mod pairing;
mod table;
mod toasts;

pub(crate) use answering::{Did, Waiting};
pub(crate) use draw::Look;
pub(crate) use toasts::Watch;

use crate::mouse::{Gesture, Mouse};
use crate::press::{Press, press};
use crate::router::Routed;
use answering::{Answering, Asked};
use bar::{Act, Bar};
use chooser::Chooser;
use climon2_core::keys::ControlKey;
use climon2_monitor::command::{Command, ConsumerCommand, HighlightedRelay, KeyMode, Keymap};
use climon2_monitor::{Installed, LinkNews, Linking, PublicKey, RelayView};
use field::Field;
use forms::{Editing, Forgetting, Form, Naming};
use pairing::Pairing;
use ratatui::layout::{Position, Rect};
use std::cell::{Cell, RefCell};

/// The relay commands and their buttons' names, in the buttons' order
/// (links-dialog.md, "Relay commands").
const RELAY_COMMANDS: [(ConsumerCommand, &str); 6] = [
    (ConsumerCommand::Pair, "Pair"),
    (ConsumerCommand::Edit, "Edit"),
    (ConsumerCommand::Disconnect, "Disconnect"),
    (ConsumerCommand::Reconnect, "Reconnect"),
    (ConsumerCommand::Answer, "Answer"),
    (ConsumerCommand::Forget, "Forget"),
];

/// What input asks for.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Asks {
    /// To do this with a link.
    Link(Linking),
    /// To open what this relay's transport plugin asks
    /// ([`LinksDialog::answer`]).
    Prompt(PublicKey),
}

/// The links dialog: open or closed, the highlighted relay, the open form
/// and what the last change it asked for without a form came to.
pub(crate) struct LinksDialog {
    prefix: ControlKey,
    open: bool,
    /// The highlighted relay, by key, however the rows change.
    highlighted: Option<PublicKey>,
    form: Option<Form>,
    /// The box of a transport plugin's prompt, open over the table.
    answering: Option<Answering>,
    /// What the pairing under way waits on its user for.
    asked: Option<Asked>,
    /// Why the last change asked for from the table was refused, or what
    /// the last pairing again came to.
    said: Option<String>,
    /// While the monitor cannot read its pairing store, what it says of
    /// it (#789).
    notice: Option<String>,
    /// The transport plugins the monitor last found.
    installed: Option<Installed>,
    /// Whether they are to be found again: as the dialog, and each form with
    /// a chooser, opens.
    finds: bool,
    /// Each relay command's first key, as its button names it.
    keys: Vec<(ConsumerCommand, String)>,
    /// Whether key hints are on: a button's key is one.
    hints: bool,
    /// The buttons under the table, and the focus among it and them.
    bar: RefCell<Bar>,
    /// Where the last frame drew the table's rows, and the index of the
    /// first relay it showed, for clicks and paging.
    table: Cell<Option<(Rect, usize)>>,
}

impl LinksDialog {
    /// A closed dialog, under the configured `prefix`, its buttons naming
    /// `keymap`'s keys while key `hints` are on.
    pub(crate) fn new(prefix: ControlKey, keymap: &Keymap, hints: bool) -> Self {
        let mut dialog = Self {
            prefix,
            open: false,
            highlighted: None,
            form: None,
            answering: None,
            asked: None,
            said: None,
            notice: None,
            installed: None,
            finds: false,
            keys: Vec::new(),
            hints,
            bar: RefCell::new(Bar::new()),
            table: Cell::new(None),
        };
        dialog.rehint(keymap);
        dialog
    }

    /// The buttons name the keys `keymap` gives the relay commands, from
    /// now on (#853): Delete as `Del` on every platform, so that the
    /// buttons of a relay waiting to be redialled fit with their keys
    /// (#1489).
    pub(crate) fn rehint(&mut self, keymap: &Keymap) {
        let first = |(command, _)| {
            let spelled = keymap.spelled(Command::Consumer(command), KeyMode::Direct);
            let key = spelled.into_iter().next()?;
            let short = (key == "Delete").then(|| "Del".to_owned());
            Some((command, short.unwrap_or(key)))
        };
        self.keys = RELAY_COMMANDS.into_iter().filter_map(first).collect();
    }

    /// The monitor says `notice` of its pairing store while it cannot read
    /// it, or nothing (#789).
    pub(crate) fn notice(&mut self, notice: Option<String>) {
        self.notice = notice;
    }

    /// Whether the installed transport plugins are to be looked for, once
    /// for each time they are wanted (#2405).
    pub(crate) fn finds(&mut self) -> bool {
        std::mem::take(&mut self.finds)
    }

    /// The monitor found the plugins `installed`, which an open form's
    /// chooser lists from now on.
    pub(crate) fn installed(&mut self, installed: Installed) {
        if let Some(chooser) = self.form.as_mut().and_then(Form::chooser_mut) {
            chooser.follow(&installed);
        }
        self.installed = Some(installed);
    }

    /// "Monitor links" opens it with the focus on its table; while it is open it changes
    /// nothing.
    pub(crate) fn open(&mut self) {
        if !self.open {
            self.open = true;
            self.finds = true;
            self.said = None;
            self.bar = RefCell::new(Bar::new());
        }
    }

    /// A relay command chosen in the palette while it is closed opens it
    /// (#1502; links-dialog.md, "From the palette"): Pair relay on the form
    /// for a new relay, and any other with the focus on its button for the
    /// highlighted one of `relays`, or on Close when that has none. It runs
    /// on no relay: its user has not seen which one is highlighted.
    pub(crate) fn open_on(&mut self, command: ConsumerCommand, relays: &[RelayView]) {
        self.open();
        if command == ConsumerCommand::Pair {
            return self.pair(None);
        }
        let relay = self.highlighted(relays);
        self.bar.get_mut().focus(command, relay);
    }

    /// A selection closes it, as it closes every modal element.
    pub(crate) fn close(&mut self) {
        self.open = false;
        self.form = None;
        self.answering = None;
    }

    pub(crate) fn is_open(&self) -> bool {
        self.open
    }

    /// Whether a pairing it asked for runs: only exit acts meanwhile.
    pub(crate) fn pairing(&self) -> bool {
        self.form.as_ref().is_some_and(Form::is_pairing)
    }

    /// Whether it asks something the user types: a form, but not the forget
    /// confirmation, or a transport plugin's prompt. A click outside leaves
    /// it open.
    pub(crate) fn typing(&self) -> bool {
        self.answering() || !matches!(self.form, None | Some(Form::Forget(_)))
    }

    /// Whether it shows its table, where the relay commands' keys act.
    pub(crate) fn on_table(&self) -> bool {
        self.open && self.form.is_none() && !self.answering()
    }

    /// The relay it highlights among `relays` while it is open and no
    /// pairing runs, which a relay command acts on: none until its user
    /// knows it is the highlighted one, as another monitor can forget the
    /// one they saw at any moment.
    pub(crate) fn relay(&self, relays: &[RelayView]) -> Option<HighlightedRelay> {
        let open = self.open && !self.pairing();
        let relay = self.highlighted(relays).filter(|_| open)?;
        self.bar.borrow().knows(relay).then_some(())?;
        Some(HighlightedRelay {
            relay: relay.relay,
            offers: relay.offers,
        })
    }

    /// Input while the dialog is open, with `relays` listed: the open
    /// form takes it, or the table. Returns what it asks for.
    pub(crate) fn input(&mut self, input: &Routed, relays: &[RelayView]) -> Option<Asks> {
        let Some(form) = self.form.take() else {
            return self.table_input(input, relays);
        };
        let (form, asked) = form.input(input);
        self.form = form;
        asked.map(Asks::Link)
    }

    /// What a link action the dialog asked for came to: a pairing names
    /// its new relay, a change closes its form, and a refusal says why.
    pub(crate) fn heard(&mut self, news: &LinkNews) {
        let form = self.form.take();
        self.form = match (form, news) {
            (Some(Form::Pair(_)), LinkNews::Paired(paired)) => self.paired(paired),
            (Some(form), LinkNews::Changed) => form.changed(),
            (Some(form), LinkNews::Unpaired(why) | LinkNews::Refused(why)) => {
                Some(form.refused(why))
            }
            (form, news) => {
                self.said = said(news);
                form
            }
        };
    }

    /// A pairing succeeded: a new relay is named next and highlighted,
    /// and one paired with again says so.
    fn paired(&mut self, paired: &climon2_monitor::Paired) -> Option<Form> {
        self.highlighted = Some(paired.relay);
        if paired.known {
            self.said = Some(paired.to_string());
            return None;
        }
        Some(Form::Naming(Naming::new(paired)))
    }

    /// The relay command `command` run on `relay`, the highlighted one if
    /// any (LNK-03): Pair relay opens its form whether or not there is
    /// one; Edit and Forget open theirs, on a relay alone, and the others
    /// are what to ask the monitor for. An open prompt's box closes: its
    /// prompt waits on, without what was typed.
    pub(crate) fn run(
        &mut self,
        command: ConsumerCommand,
        relay: Option<&RelayView>,
    ) -> Option<Asks> {
        self.answering = None;
        if command == ConsumerCommand::Pair {
            self.pair(relay);
            return None;
        }
        self.on_relay(command, relay?)
    }

    /// A relay command but Pair relay run on `relay`.
    fn on_relay(&mut self, command: ConsumerCommand, relay: &RelayView) -> Option<Asks> {
        let change = match command {
            ConsumerCommand::Edit => return self.edit(relay),
            ConsumerCommand::Forget => return self.forget(relay),
            ConsumerCommand::Answer => return Some(Asks::Prompt(relay.relay)),
            command => change(command),
        };
        Some(Asks::Link(Linking::Relay(relay.relay, change)))
    }

    /// Pair relay: pairs again with `relay` if it asks for that, otherwise
    /// with a relay at an address typed.
    pub(crate) fn pair(&mut self, relay: Option<&RelayView>) {
        let again = relay.filter(|relay| relay.offers.pair_again);
        let new = || Pairing::new(self.installed.as_ref());
        self.form = Some(Form::Pair(again.map_or_else(new, Pairing::again)));
        self.finds = true;
    }

    /// Edit relay: edits `relay`'s name, address and transport.
    pub(crate) fn edit(&mut self, relay: &RelayView) -> Option<Asks> {
        self.form = Some(Form::Edit(Editing::new(relay, self.installed.as_ref())));
        self.finds = true;
        None
    }

    /// Forget relay: asks first.
    pub(crate) fn forget(&mut self, relay: &RelayView) -> Option<Asks> {
        self.form = Some(Form::Forget(Forgetting::new(relay)));
        None
    }

    /// The highlighted relay among `relays`: the first while none is, or
    /// once it has gone.
    fn highlighted<'a>(&self, relays: &'a [RelayView]) -> Option<&'a RelayView> {
        relays.get(self.index(relays))
    }

    /// The highlighted relay's index among `relays`: 0 while none is, or
    /// once it has gone.
    fn index(&self, relays: &[RelayView]) -> usize {
        let at = relays
            .iter()
            .position(|relay| Some(relay.relay) == self.highlighted);
        at.unwrap_or_default()
    }
}

/// What Disconnect relay or else Reconnect relay changes.
fn change(command: ConsumerCommand) -> climon2_monitor::Change {
    if command == ConsumerCommand::Disconnect {
        return climon2_monitor::Change::Disconnect;
    }
    climon2_monitor::Change::Reconnect
}

/// What the table says of `news` heard with no form open.
fn said(news: &LinkNews) -> Option<String> {
    match news {
        LinkNews::Paired(paired) => Some(paired.to_string()),
        LinkNews::Unpaired(why) | LinkNews::Refused(why) => Some(why.clone()),
        LinkNews::Changed => None,
    }
}

/// The links dialog's keys, forms and drawing (#512; #474; #863), as its
/// user meets them: what each key asks the monitor for, what each answer
/// does to the form, and what the dialog shows.
#[cfg(test)]
mod tests {
    pub(super) use super::draw::Drawn;
    use super::*;
    use crate::{
        dialog::tests::{BARE, LINED},
        router::Key,
        theme::Theme,
    };
    use climon2_core::keys::TakeControlKey;
    pub(super) use climon2_monitor::Change;
    use climon2_monitor::{Offers, Paired, PublicKey, SessionState};
    use ratatui::{buffer::Buffer, style::Color, style::Modifier};
    use unicode_width::UnicodeWidthStr;

    pub(super) fn prefix() -> ControlKey {
        ControlKey::from_byte(0x1d).unwrap()
    }

    /// The default keys, with `saved` the saved keys of the commands it
    /// names.
    pub(super) fn keymap_with(saved: &[(&str, &[&str])]) -> Keymap {
        let entry = |(id, keys): &(&str, &[&str])| {
            let keys = keys
                .iter()
                .map(|key| climon2_core::keys::Key::parse(key).unwrap());
            (Command::by_id(id).unwrap(), keys.collect())
        };
        let saved: Vec<_> = saved.iter().map(entry).collect();
        Keymap::with_saved(prefix(), TakeControlKey::from_name("t").unwrap(), &saved)
    }

    pub(super) fn keymap() -> Keymap {
        keymap_with(&[])
    }

    pub(super) fn key(bytes: &[u8]) -> Routed {
        Routed::Key(Key::Bytes(bytes.to_vec()))
    }

    pub(super) fn typed(text: &str) -> Vec<Routed> {
        text.bytes().map(|byte| key(&[byte])).collect()
    }

    pub(super) const UP: Routed = Routed::Key(Key::Cursor(b'A'));
    pub(super) const DOWN: Routed = Routed::Key(Key::Cursor(b'B'));
    pub(super) const RIGHT: Routed = Routed::Key(Key::Cursor(b'C'));
    pub(super) const LEFT: Routed = Routed::Key(Key::Cursor(b'D'));
    pub(super) const HOME: Routed = Routed::Key(Key::Cursor(b'H'));
    pub(super) const END: Routed = Routed::Key(Key::Cursor(b'F'));
    pub(super) const ESCAPE: Routed = Routed::Key(Key::Escape);

    pub(super) fn enter() -> Routed {
        key(b"\r")
    }

    pub(super) fn relay(byte: u8, name: &str, offers: Offers) -> RelayView {
        let relay = PublicKey::from_bytes([byte; 32]);
        RelayView {
            relay,
            name: name.to_owned(),
            state: "Linked",
            value: None,
            release: Some("0.4.2".to_owned()),
            address: format!("10.0.0.{byte}:7222"),
            last_linked: "2026-11-28".to_owned(),
            fingerprint: relay.fingerprint(),
            paired: "2026-11-27".to_owned(),
            down: None,
            transport: None,
            offers,
        }
    }

    pub(super) const DIALLED: Offers = Offers {
        disconnect: true,
        reconnect: false,
        pair_again: false,
        answer: false,
    };

    pub(super) fn relays() -> Vec<RelayView> {
        let mut lost = relay(2, "yak", DIALLED);
        lost.state = "Link lost";
        lost.value = Some(SessionState::LinkLost);
        lost.down = Some("link lost; redialling, next attempt in 3s".to_owned());
        lost.offers.reconnect = true;
        let mut forgot = relay(3, "pi", Offers::default());
        forgot.state = "Pair again";
        forgot.value = Some(SessionState::PairAgain);
        forgot.offers.pair_again = true;
        vec![relay(1, "buildbox", DIALLED), lost, forgot]
    }

    pub(super) fn opened() -> LinksDialog {
        let mut dialog = LinksDialog::new(prefix(), &keymap(), true);
        dialog.open();
        dialog
    }

    /// Each input in turn, and what each asked for.
    pub(super) fn inputs(
        dialog: &mut LinksDialog,
        input: &[Routed],
        relays: &[RelayView],
    ) -> Vec<Linking> {
        input
            .iter()
            .filter_map(|input| dialog.input(input, relays))
            .map(|asked| match asked {
                Asks::Link(linking) => linking,
                Asks::Prompt(relay) => panic!("a prompt of {relay:?}"),
            })
            .collect()
    }

    /// Each row of `buffer`, wide characters once, and the text of its
    /// reversed cells.
    pub(super) fn drawn(buffer: &Buffer) -> (Vec<String>, String) {
        let area = buffer.area;
        let mut reversed = String::new();
        let lines = (area.y..area.bottom())
            .map(|y| {
                let mut line = String::new();
                let mut skip = 0;
                for x in area.x..area.right() {
                    let cell = &buffer[(x, y)];
                    if cell.modifier.contains(Modifier::REVERSED) {
                        reversed.push_str(cell.symbol());
                    }
                    if skip > 0 {
                        skip -= 1;
                        continue;
                    }
                    skip = cell.symbol().width().saturating_sub(1);
                    line.push_str(cell.symbol());
                }
                line.trim_end().to_owned()
            })
            .collect();
        (lines, reversed)
    }

    /// The dialog drawn over a host `cols` by `rows` with chrome on, as a
    /// buffer, and what it told the frame.
    pub(super) fn painted(
        dialog: &LinksDialog,
        relays: &[RelayView],
        cols: u16,
        rows: u16,
    ) -> (Buffer, Drawn) {
        let area = Rect::new(0, 0, cols, rows);
        let mut buffer = Buffer::empty(area);
        let look = Look {
            relays,
            theme: Theme::new(None),
            dialog: LINED,
        };
        let drawn = dialog.render(look, area, &mut buffer);
        (buffer, drawn)
    }

    pub(super) fn rendered(
        dialog: &LinksDialog,
        relays: &[RelayView],
        cols: u16,
        rows: u16,
    ) -> (Vec<String>, String) {
        drawn(&painted(dialog, relays, cols, rows).0)
    }

    /// The lines inside the box whose top border starts `top` and ends at
    /// `corner`, up to the line starting `bottom`, without its borders or
    /// the spaces that pad them.
    fn framed(lines: &[String], (top, corner, bottom): (&str, char, char)) -> Vec<String> {
        let cells: Vec<Vec<char>> = lines.iter().map(|line| line.chars().collect()).collect();
        let (row, left) = lines
            .iter()
            .enumerate()
            .find_map(|(row, line)| {
                let at = line.find(top)?;
                Some((row, line[..at].chars().count()))
            })
            .unwrap_or_else(|| panic!("no box {top:?} in {lines:#?}"));
        let right = (left + 1..cells[row].len())
            .find(|column| cells[row][*column] == corner)
            .unwrap();
        cells[row + 1..]
            .iter()
            .take_while(|line| line.get(left) != Some(&bottom))
            .map(|line| {
                let inner: String = line[left + 1..right.min(line.len())].iter().collect();
                inner.trim().to_owned()
            })
            .collect()
    }

    /// The lines inside the box titled `title`.
    pub(super) fn boxed(lines: &[String], title: &str) -> Vec<String> {
        framed(lines, (&format!("╭─{title}"), '╮', '╰'))
    }

    /// The lines inside the links dialog.
    pub(super) fn inside(lines: &[String]) -> Vec<String> {
        boxed(lines, " links ─")
    }

    /// The lines of the open form headed `heading`, after it.
    pub(super) fn in_form(lines: &[String], heading: &str) -> Vec<String> {
        let inside = inside(lines);
        assert_eq!(
            inside.first().map(String::as_str),
            Some(heading),
            "{inside:#?}"
        );
        inside[1..].to_vec()
    }

    /// The buttons, the last line of the table.
    fn buttons(dialog: &LinksDialog, relays: &[RelayView]) -> String {
        let (lines, _) = rendered(dialog, relays, 120, 30);
        inside(&lines).last().cloned().unwrap_or_default()
    }

    fn separator(width: usize) -> String {
        "─".repeat(width)
    }

    /// LNK-01 (pure supplement): Escape closes the dialog, and only it, or
    /// with Escape as the prefix the prefix twice; opening it again changes
    /// nothing. A selection closes it and its form.
    #[test]
    fn lnk_01_escape_closes_the_dialog_and_opening_it_again_changes_nothing() {
        let mut dialog = LinksDialog::new(prefix(), &keymap(), true);
        assert!(!dialog.is_open());
        dialog.open();
        dialog.said = Some("kept".to_owned());
        dialog.open();
        assert_eq!(dialog.said.as_deref(), Some("kept"));
        assert!(inputs(&mut dialog, &[key(b"x"), RIGHT, enter()], &relays()).is_empty());
        assert!(dialog.is_open());
        dialog.input(&ESCAPE, &relays());
        assert!(!dialog.is_open());
        dialog.open();
        assert_eq!(dialog.said, None);
        dialog.input(&key(b"\x1b"), &relays());
        assert!(!dialog.is_open(), "the prefix twice, when it is Escape");
        dialog.open();
        dialog.pair(None);
        assert!(!dialog.on_table());
        dialog.close();
        assert!(!dialog.is_open());
        assert_eq!(dialog.form, None, "a selection closes the form too");
    }

    /// LNK-02 (pure supplement): centred, 92 cells wide at most; the
    /// dialog's gray line with ` links ` set into it; bold headings; the
    /// rows; the detail strip after a rule joined to the line; after
    /// another a button for each relay command that applies, with its key,
    /// and Close; the highlighted row reversed across the box. With no relays,
    /// what a relay is and how to get a PIN; closed, nothing.
    #[test]
    fn lnk_02_the_table_the_detail_strip_and_the_buttons() {
        let mut dialog = opened();
        let mut listed = relays();
        listed[2].release = None;
        let (buffer, drawn) = painted(&dialog, &listed, 100, 20);
        let drawn_at = Drawn {
            area: Some(Rect::new(4, 5, 92, 10)),
            ..Drawn::default()
        };
        assert_eq!(drawn, drawn_at);
        let (lines, reversed) = super::tests::drawn(&buffer);
        let print = listed[0].fingerprint.clone();
        let bar = "[ P Pair ] [ E Edit ] [ D Disconnect ] [ Del Forget ] [ Esc Close ]";
        assert_eq!(
            inside(&lines),
            [
                "NAME                  STATE           VERSION         ADDRESS                LAST LINKED",
                "buildbox              Linked          0.4.2           10.0.0.1:7222          2026-11-28",
                "yak                    Link lost      0.4.2           10.0.0.2:7222          2026-11-28",
                "pi                     Pair again     -               10.0.0.3:7222          2026-11-28",
                &separator(90),
                &format!("Fingerprint {print} · paired 2026-11-27"),
                &separator(90),
                bar,
            ]
        );
        assert!(
            lines[5].starts_with("    ╭─ links ─"),
            "centred: {lines:#?}"
        );
        assert!(lines[5].ends_with('╮') && lines[5].chars().count() == 96);
        assert!(lines[..5].iter().all(String::is_empty), "{lines:#?}");
        assert!(lines[10].trim().starts_with("├─") && lines[10].ends_with("─┤"));
        assert_eq!(
            lines.len()
                - lines
                    .iter()
                    .rev()
                    .take_while(|line| line.is_empty())
                    .count(),
            15
        );
        assert_eq!(
            reversed.chars().count(),
            89,
            "to the scroll bar: {reversed:?}"
        );
        assert!(reversed.starts_with(" buildbox"), "{reversed}");
        let style = |x, y| (buffer[(x, y)].fg, buffer[(x, y)].modifier);
        assert_eq!(style(4, 5), (Color::DarkGray, Modifier::empty()), "line");
        assert_eq!(style(6, 6), (Color::Reset, Modifier::BOLD), "heading");
        assert_eq!(style(6, 10).0, Color::DarkGray, "rule");
        dialog.input(&DOWN, &listed);
        let shown = inside(&rendered(&dialog, &listed, 100, 20).0);
        assert!(shown.contains(&"link lost; redialling, next attempt in 3s".to_owned()));
        // Every command, with its key.
        let bar =
            "[ P Pair ] [ E Edit ] [ D Disconnect ] [ R Reconnect ] [ Del Forget ] [ Esc Close ]";
        assert_eq!(shown.last().map(String::as_str), Some(bar));
        dialog.input(&DOWN, &listed);
        let bar = "[ P Pair again ] [ E Edit ] [ Del Forget ] [ Esc Close ]";
        assert_eq!(buttons(&dialog, &listed), bar);

        let (lines, _) = rendered(&opened(), &[], 100, 20);
        assert_eq!(
            inside(&lines),
            [
                "A relay is a program on another machine that offers that machine's sessions to this",
                "monitor. Run c2 relay on the other machine and press p there to get a PIN.",
                &separator(90),
                "[ P Pair ] [ Esc Close ]",
            ]
        );
        let closed = LinksDialog::new(prefix(), &keymap(), true);
        let (lines, _) = rendered(&closed, &listed, 100, 20);
        assert!(
            lines.iter().all(String::is_empty),
            "a closed dialog draws nothing"
        );
    }

    /// LNK-02 and LNK-03 (pure supplement): the buttons name the relay
    /// commands' keys as bound, one without a key its name alone, and with
    /// key hints off every one its name alone; with chrome
    /// off the dialog has a bold heading, no line, and the drawer tint.
    #[test]
    fn lnk_02_key_hints_and_chrome_change_the_frame_and_the_buttons() {
        let rebound = keymap_with(&[("links.disconnect", &["Ctrl+L"]), ("links.edit", &[])]);
        let mut dialog = LinksDialog::new(prefix(), &keymap(), true);
        dialog.rehint(&rebound);
        dialog.open();
        let bar = "[ P Pair ] [ Edit ] [ Ctrl+L Disconnect ] [ Del Forget ] [ Esc Close ]";
        assert_eq!(buttons(&dialog, &relays()), bar);
        // Delete is `Del` for whichever command has it; no other key is.
        let swapped = [
            ("links.edit", &["Delete"][..]),
            ("links.forget", &["Ctrl+K"]),
        ];
        dialog.rehint(&keymap_with(&swapped));
        let bar = "[ P Pair ] [ Del Edit ] [ D Disconnect ] [ Ctrl+K Forget ] [ Esc Close ]";
        assert_eq!(buttons(&dialog, &relays()), bar);
        let mut quiet = LinksDialog::new(prefix(), &keymap(), false);
        quiet.open();
        let shown = inside(&rendered(&quiet, &relays(), 100, 20).0);
        let bar = "[ Pair ] [ Edit ] [ Disconnect ] [ Forget ] [ Close ]";
        assert_eq!(shown.last().map(String::as_str), Some(bar));

        let area = Rect::new(0, 3, 100, 17);
        let mut buffer = Buffer::empty(Rect::new(0, 0, 100, 20));
        let tint = Color::Rgb(20, 20, 20);
        let look = Look {
            relays: &relays(),
            theme: Theme::new(None),
            dialog: crate::dialog::Look {
                tint: Some(tint),
                ..BARE
            },
        };
        dialog.render(look, area, &mut buffer);
        let (lines, _) = drawn(&buffer);
        assert!(!lines.concat().contains('╭'), "no frame");
        assert_eq!(lines[5], "     links");
        assert!(buffer[(5, 5)].modifier.contains(Modifier::BOLD));
        assert!(lines[6].starts_with("     NAME "), "{:?}", lines[6]);
        assert_eq!(buffer[(4, 5)].bg, tint);
        assert_eq!(buffer[(95, 13)].bg, tint, "its last line");
        assert_eq!(buffer[(3, 5)].bg, Color::Reset);
        assert_eq!(buffer[(4, 14)].bg, Color::Reset, "as tall as its content");
    }

    /// STA-09 and LNK-02 (pure supplement, #848, #1473): the STATE column
    /// draws each state but `Linked` in its state's colour and style,
    /// padded one space each side, and only its own cells, on the
    /// highlighted row too.
    #[test]
    fn sta_09_the_state_column_takes_each_states_style() {
        let mut dialog = opened();
        let listed = relays();
        let state = |dialog: &LinksDialog, name: &str, label: &str| {
            let (buffer, _) = painted(dialog, &listed, 100, 20);
            let (lines, _) = drawn(&buffer);
            let y = lines.iter().position(|line| line.contains(name)).unwrap();
            let x = lines[y].find(label).unwrap();
            let x = u16::try_from(lines[y][..x].width()).unwrap();
            let width = u16::try_from(label.width()).unwrap();
            let y = u16::try_from(y).unwrap();
            let cells: Vec<_> = (x - 1..=x + width)
                .map(|x| (buffer[(x, y)].fg, buffer[(x, y)].modifier))
                .collect();
            cells
        };
        let reversed = Modifier::REVERSED;
        let plain = Modifier::empty();
        let white = (Color::Gray, plain);
        let red = (Color::Red, plain);
        // The label and the space each side of it.
        assert_eq!(state(&dialog, "pi ", "Pair again"), vec![white; 12]);
        let wanted = vec![(Color::Reset, reversed); 8];
        assert_eq!(state(&dialog, "buildbox", "Linked"), wanted, "Linked");
        dialog.input(&DOWN, &listed);
        assert_eq!(state(&dialog, "yak", "Link lost"), vec![red; 11]);
    }

    /// LNK-02 (pure supplement, #1477): where the host allows, the
    /// highlighted relay's row is brightened across the dialog, its STATE's
    /// colour kept; no other row changes.
    #[test]
    fn lnk_02_the_highlighted_relay_brightens_across_the_dialog() {
        use crate::theme::tests::{BRIGHT, bright};
        let mut dialog = opened();
        let listed = relays();
        dialog.input(&DOWN, &listed);
        let area = Rect::new(0, 0, 100, 20);
        let mut buffer = Buffer::empty(area);
        let look = Look {
            relays: &listed,
            theme: bright(),
            dialog: LINED,
        };
        dialog.render(look, area, &mut buffer);
        let (lines, reversed) = drawn(&buffer);
        assert_eq!(reversed, "");
        let y = lines.iter().position(|line| line.contains("yak")).unwrap();
        let y = u16::try_from(y).unwrap();
        // The dialog is 92 cells wide, a line at each side, and the
        // table's scroll bar inside the right one.
        for x in (0..100).filter(|x| *x != 94) {
            let wanted = [Color::Reset, BRIGHT][usize::from((5..94).contains(&x))];
            assert_eq!(buffer[(x, y)].bg, wanted, "{x}");
            assert_eq!(buffer[(x, y + 1)].bg, Color::Reset, "{x}");
        }
        let bar = [y - 2, y - 1, y, y + 1, y + 2].map(|y| buffer[(94, y)].bg);
        let track = Color::DarkGray;
        let beside = [Color::Reset, track, track, track, Color::Reset];
        assert_eq!(bar, beside, "beside the three relays' rows alone");
        let red = (0..100)
            .filter(|x| buffer[(*x, y)].fg == Color::Red)
            .count();
        assert_eq!(red, 11, "Link lost, padded");
    }

    /// LNK-03 (pure supplement): the relay a relay command acts on is the
    /// highlighted one, with what applies to it, while the dialog is open
    /// and no pairing runs; it follows its relay however the rows change.
    /// Once that relay has gone it is none until a frame shows the next one
    /// highlighted.
    #[test]
    fn lnk_03_relay_commands_act_on_the_highlighted_relay() {
        let mut dialog = LinksDialog::new(prefix(), &keymap(), true);
        let listed = relays();
        assert_eq!(dialog.relay(&listed), None, "closed");
        dialog.open();
        assert_eq!(dialog.relay(&listed), None, "no frame has shown one");
        rendered(&dialog, &listed, 100, 20);
        let at = |index: usize| {
            Some(HighlightedRelay {
                relay: listed[index].relay,
                offers: listed[index].offers,
            })
        };
        assert_eq!(dialog.relay(&listed), at(0));
        assert_eq!(dialog.relay(&[]), None);
        dialog.input(&DOWN, &listed);
        assert_eq!(dialog.relay(&listed), at(1));
        let reordered = [listed[2].clone(), listed[1].clone()];
        assert_eq!(
            dialog.relay(&reordered).map(|relay| relay.relay),
            Some(listed[1].relay)
        );
        let gone = [listed[2].clone()];
        assert_eq!(dialog.relay(&gone), None, "not seen highlighted");
        dialog.input(&DOWN, &gone);
        assert_eq!(dialog.relay(&gone), None, "nor chosen from a seen one");
        rendered(&dialog, &gone, 100, 20);
        assert_eq!(
            dialog.relay(&gone).map(|relay| relay.relay),
            Some(listed[2].relay)
        );
        assert!(dialog.on_table());
        dialog.pair(None);
        assert!(!dialog.on_table());
        let mut keys = vec![key(b"\t"), key(b"\t")];
        keys.extend(typed("12345678"));
        keys.push(enter());
        let mut address = typed("box:7222");
        address.extend(keys);
        assert_eq!(inputs(&mut dialog, &address, &listed).len(), 1);
        assert!(dialog.pairing());
        assert_eq!(dialog.relay(&listed), None, "while a pairing runs");

        let mut dialog = opened();
        let yak = Some(&listed[1]);
        let on = |change| Some(Asks::Link(Linking::Relay(listed[1].relay, change)));
        assert_eq!(
            dialog.run(ConsumerCommand::Disconnect, yak),
            on(Change::Disconnect)
        );
        assert_eq!(
            dialog.run(ConsumerCommand::Reconnect, yak),
            on(Change::Reconnect)
        );
        assert!(dialog.on_table(), "they change nothing in the dialog");
        for command in [ConsumerCommand::Edit, ConsumerCommand::Forget] {
            assert_eq!(dialog.run(command, None), None);
            assert!(dialog.on_table(), "{command:?} without a relay");
            assert_eq!(dialog.run(command, yak), None);
            assert!(!dialog.on_table(), "{command:?} opens its form");
            dialog.input(&ESCAPE, &listed);
        }
        assert_eq!(dialog.run(ConsumerCommand::Pair, None), None);
        assert!(matches!(&dialog.form, Some(Form::Pair(_))));
    }

    pub(super) fn paired(known: bool) -> Paired {
        let relay = PublicKey::from_bytes([4; 32]);
        Paired {
            name: "buildbox-2".to_owned(),
            fingerprint: relay.fingerprint(),
            relay,
            suggested: "buildbox".to_owned(),
            taken: Some("buildbox".to_owned()),
            known,
        }
    }

    /// What the table says of a change asked for with no form open: why it
    /// was refused, or nothing once one is made.
    #[test]
    fn the_table_says_why_a_change_was_refused() {
        let mut dialog = opened();
        dialog.heard(&LinkNews::Refused(
            "this relay is no longer remembered".to_owned(),
        ));
        assert_eq!(
            dialog.said.as_deref(),
            Some("this relay is no longer remembered")
        );
        let shown = inside(&rendered(&dialog, &relays(), 100, 20).0);
        assert_eq!(shown[6], "this relay is no longer remembered", "{shown:#?}");
        dialog.heard(&LinkNews::Changed);
        assert_eq!(dialog.said, None);
        dialog.heard(&LinkNews::Unpaired("late".to_owned()));
        assert_eq!(dialog.said.as_deref(), Some("late"));
        dialog.heard(&LinkNews::Paired(paired(false)));
        assert_eq!(dialog.said, Some(paired(false).to_string()));
        assert_eq!(dialog.form, None);
    }

    /// #789 (#778, item 6): while the monitor cannot read its pairing
    /// store, the dialog's message line says so, with or without relays,
    /// and says nothing of it once the store reads again.
    #[test]
    fn the_dialog_says_why_its_store_cannot_be_read() {
        let mut dialog = opened();
        let notice = "relay changes not followed: damaged pairing file relays.json: malformed";
        dialog.notice(Some(notice.to_owned()));
        for listed in [relays(), Vec::new()] {
            let shown = inside(&rendered(&dialog, &listed, 110, 20).0);
            let at = shown.iter().position(|line| line == notice);
            let before = at.map(|at| shown[at - 1].as_str());
            assert!(
                before.is_some_and(|line| line.starts_with("Fingerprint") || line.starts_with('─')),
                "{shown:#?}"
            );
        }
        dialog.notice(None);
        let (lines, _) = rendered(&dialog, &relays(), 110, 20);
        assert!(
            !inside(&lines)
                .iter()
                .any(|line| line.contains("not followed"))
        );
    }

    /// With Escape as the prefix, the prefix twice cancels, and Close's
    /// button says so. A narrow host cuts every line.
    #[test]
    fn the_keys_named_follow_the_prefix_and_lines_are_clipped() {
        let escape = ControlKey::from_byte(0x1b).unwrap();
        let mut dialog = LinksDialog::new(escape, &keymap(), true);
        dialog.open();
        let (lines, _) = rendered(&dialog, &[], 110, 20);
        assert!(inside(&lines).contains(&"[ P Pair ] [ Ctrl+[ then Ctrl+[ Close ]".to_owned()));
        let mut dialog = opened();
        let listed = relays();
        let (lines, _) = rendered(&dialog, &listed, 30, 20);
        assert!(lines.iter().all(|line| line.width() <= 30));
        assert!(inside(&lines).iter().any(|line| line.ends_with('…')));
        dialog.forget(&listed[0]);
        let (lines, _) = rendered(&dialog, &listed, 30, 20);
        assert!(lines.iter().all(|line| line.width() <= 30));
        assert!(boxed(&lines, " Forget the relay ").contains(&"Forget buildbox?".to_owned()));
    }
}
