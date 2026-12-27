//! The `Transport` field of the pairing and edit forms (#2405; #938, items
//! 27 to 31; links-dialog.md, "The transport chooser"): `none`, then the
//! installed transport plugins, one at a time between two arrows. Left and
//! Right, a click on an arrow and a letter move among them. One that cannot
//! load is shown dimmed with climon2's reason and cannot be chosen; the one
//! a relay's record already names is kept, whatever is wrong with it, until
//! its user moves the choice.
use crate::{
    dialog::cells,
    highlight::lit,
    mouse::{Gesture, Mouse},
    press::Press,
    theme::Theme,
};
use climon2_core::plugin::PluginName;
use climon2_monitor::{Installed, truncate};
use ratatui::{
    buffer::Buffer,
    layout::{Position, Rect},
    style::{Color, Style},
};
use std::cell::Cell;
use unicode_width::UnicodeWidthStr;

/// The word for no plugin.
const NONE: &str = "none";
const LEFT: &str = "‹ ";
const RIGHT: &str = " ›";
/// The cells the two arrows take, with the space inside each.
const ARROWS: usize = 4;

/// One choice: a plugin, or none.
type Choice = Option<PluginName>;

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Chooser {
    /// What it opened on.
    opened: Choice,
    /// The choice shown.
    at: Choice,
    /// Whether its user moved the choice since.
    moved: bool,
    /// The plugins there are, once a look has found them.
    installed: Option<Installed>,
    /// Where the last frame drew each arrow.
    drawn: Cell<[Rect; 2]>,
}

impl Chooser {
    /// A chooser open on `opened`, among the plugins `installed`.
    pub(crate) fn on(opened: Choice, installed: Option<&Installed>) -> Self {
        Self {
            at: opened.clone(),
            opened,
            moved: false,
            installed: installed.cloned(),
            drawn: Cell::default(),
        }
    }

    /// The plugins are `installed` now. The choice stays as it is.
    pub(crate) fn follow(&mut self, installed: &Installed) {
        self.installed = Some(installed.clone());
    }

    /// The choices, in order. The one shown is among them even when the
    /// plugin is not listed, as a relay's own may be.
    fn choices(&self) -> Vec<Choice> {
        let installed = self.installed.iter();
        let listed = installed.flat_map(Installed::listed).cloned().map(Some);
        let mut choices: Vec<_> = [None].into_iter().chain(listed).collect();
        if !choices.contains(&self.at) {
            choices.push(self.at.clone());
        }
        choices
    }

    /// Takes a key: Left and Right step, and a letter goes to the next name
    /// that starts with it.
    pub(crate) fn take(&mut self, press: Press<'_>) {
        match press {
            Press::Left => self.step(false),
            Press::Right => self.step(true),
            Press::Text([letter]) => self.jump(letter.to_ascii_lowercase()),
            _ => {}
        }
    }

    /// Takes a click: whether it was on an arrow, which steps.
    pub(crate) fn click(&mut self, mouse: Mouse) -> bool {
        let at = Position::from(mouse.host_cell());
        let clicked = self.drawn.get().map(|arrow| arrow.contains(at));
        let steps = mouse.gesture() == Gesture::Click && clicked.contains(&true);
        if steps {
            self.step(clicked[1]);
        }
        steps
    }

    /// The choice after this one, or before it; the ends are ends.
    fn step(&mut self, on: bool) {
        let mut choices = self.choices();
        if !on {
            choices.reverse();
        }
        let mut after = choices.into_iter().skip_while(|choice| *choice != self.at);
        self.go(after.nth(1));
    }

    /// The next choice whose name starts with `letter`, from the first again
    /// after the last.
    fn jump(&mut self, letter: u8) {
        let choices = self.choices();
        let here = choices.iter().position(|choice| *choice == self.at);
        let here = here.unwrap_or_default();
        let after = choices.iter().cycle().skip(here + 1).take(choices.len());
        let named = |choice: &&Choice| named(choice).as_bytes().first() == Some(&letter);
        let found = after.into_iter().find(named).cloned();
        self.go(found);
    }

    fn go(&mut self, to: Option<Choice>) {
        if let Some(to) = to.filter(|to| *to != self.at) {
            self.at = to;
            self.moved = true;
        }
    }

    /// Why the choice shown is no usable plugin, if it is known not to be.
    fn fault(&self) -> Option<String> {
        self.installed.as_ref()?.why_not(self.at.as_ref()?)
    }

    /// What is chosen, or why what is shown cannot be. What it opened on is
    /// chosen until its user moves away from it.
    pub(crate) fn chosen(&self) -> Result<Choice, String> {
        let fault = self.fault().filter(|_| self.moved);
        fault.map_or(Ok(self.at.clone()), |why| {
            let name = named(&self.at);
            Err(format!("transport {name} not loaded: {why}"))
        })
    }

    /// What is chosen, if that is not what it opened on; or why what is
    /// shown cannot be.
    pub(crate) fn changed(&self) -> Result<Option<Choice>, String> {
        let chosen = self.chosen()?;
        Ok((chosen != self.opened).then_some(chosen))
    }

    /// Why there is no plugin to offer, if they could not be read.
    pub(crate) fn unread(&self) -> Option<&str> {
        self.installed.as_ref()?.unread()
    }

    /// What it shows between its arrows.
    fn shown(&self) -> String {
        let name = named(&self.at);
        let fault = self.fault().map(|why| format!(" ({why})"));
        format!("{name}{}", fault.unwrap_or_default())
    }

    /// This frame has not drawn it, or not yet.
    pub(crate) fn hide(&self) {
        self.drawn.take();
    }

    /// Draws it from the left of `area`, one row, its arrows as a field's
    /// brackets are while it is `focused` or not, on the highlight while it
    /// is.
    pub(crate) fn draw(&self, focused: bool, theme: Theme, area: Rect, buffer: &mut Buffer) {
        let shown = self.shown();
        let shown = truncate(&shown, usize::from(area.width).saturating_sub(ARROWS));
        let across = cells(shown.width() + ARROWS);
        if across > area.width {
            return;
        }
        let whole = Rect {
            width: across,
            ..area
        };
        let dimmed = [Style::new(), theme.text(Color::DarkGray)];
        let text = dimmed[usize::from(self.fault().is_some())];
        let bracket = crate::field::bracket(theme, focused);
        let highlight = focused.then(|| theme.drawer_highlight());
        let right = whole.right() - 2;
        lit(highlight, whole, buffer, |buffer| {
            buffer.set_string(whole.x, whole.y, LEFT, bracket);
            buffer.set_string(whole.x + 2, whole.y, &shown, text);
            buffer.set_string(right, whole.y, RIGHT, bracket);
        });
        let arrow = |x| Rect::new(x, whole.y, 1, 1);
        self.drawn.set([arrow(whole.x), arrow(right + 1)]);
    }
}

fn named(choice: &Choice) -> &str {
    choice.as_ref().map_or(NONE, PluginName::as_str)
}

#[cfg(test)]
mod tests {
    use super::super::{Form, LinksDialog, tests::*};
    use crate::router::{Key, Routed};
    use climon2_core::plugin::PluginName;
    use climon2_monitor::{
        Change, Installed, Linking, Pin, RelayView, TransportView, links::Edits,
    };
    use ratatui::style::{Color, Modifier};
    use unicode_width::UnicodeWidthStr;

    const MISSING: &str = "its metadata file is missing";

    fn name(text: &str) -> PluginName {
        PluginName::parse(text).unwrap()
    }

    /// Two plugins that load around one that does not.
    fn found() -> Installed {
        Installed::holding(&[
            ("tailscale", None),
            ("mytunnel", Some(MISSING)),
            ("tunnel", None),
        ])
    }

    /// The dialog, open, of a monitor that found [`found`].
    fn dialog() -> LinksDialog {
        let mut dialog = opened();
        dialog.installed(found());
        dialog
    }

    /// A relay whose record names `transport`.
    fn through(transport: &str) -> RelayView {
        let mut relay = relays().swap_remove(1);
        relay.transport = Some(TransportView {
            name: transport.to_owned(),
            state: None,
            why: None,
            linked_through: None,
            dials_stored: false,
        });
        relay
    }

    /// What the form's chooser shows.
    fn shown(dialog: &LinksDialog) -> String {
        let (lines, _) = rendered(dialog, &relays(), 100, 30);
        let lines = inside(&lines);
        let line = lines
            .iter()
            .find_map(|line| line.strip_prefix("Transport  ‹ "));
        let line = line.and_then(|line| line.strip_suffix(" ›"));
        line.unwrap_or_else(|| panic!("{lines:#?}")).to_owned()
    }

    /// The error the form shows, if any.
    fn error(dialog: &LinksDialog) -> Option<&str> {
        match dialog.form.as_ref().unwrap() {
            Form::Pair(pairing) => pairing.error.as_deref(),
            Form::Edit(editing) => editing.error.as_deref(),
            form => panic!("{form:?}"),
        }
    }

    fn press(dialog: &mut LinksDialog, keys: &[Routed]) -> Vec<Linking> {
        inputs(dialog, keys, &relays())
    }

    /// Draws the dialog and clicks the cell `past` cells after the first of
    /// `text`.
    fn click(dialog: &mut LinksDialog, text: &str, past: usize) -> Vec<Linking> {
        let (lines, _) = rendered(dialog, &relays(), 100, 30);
        let found = lines.iter().enumerate();
        let mut at = found.filter_map(|(row, line)| Some((row, line[..line.find(text)?].width())));
        let (row, column) = at
            .next_back()
            .unwrap_or_else(|| panic!("no {text} in {lines:#?}"));
        click_at(dialog, (column + past, row))
    }

    fn click_at(dialog: &mut LinksDialog, (column, row): (usize, usize)) -> Vec<Linking> {
        let mouse = crate::mouse::Mouse {
            code: 0,
            column: u16::try_from(column + 1).unwrap(),
            row: u16::try_from(row + 1).unwrap(),
            released: false,
        };
        press(dialog, &[Routed::Mouse(mouse)])
    }

    /// The edit of `relay`'s transport alone.
    fn moved(relay: &RelayView, transport: Option<&str>) -> Linking {
        let edits = Edits {
            transport: Some(transport.map(name)),
            ..Edits::default()
        };
        Linking::Relay(relay.relay, Change::Edit(edits))
    }

    fn missing() -> String {
        format!("mytunnel ({MISSING})")
    }

    /// TLK-14 (#938, items 27 to 30): the pairing form's chooser starts on
    /// `none`; Left and Right step without wrapping, a letter goes to the
    /// next name that starts with it, and no other key moves it.
    #[test]
    fn tlk_14_keys_step_the_pairing_forms_chooser() {
        let mut dialog = dialog();
        dialog.pair(None);
        assert_eq!(shown(&dialog), "none");
        press(&mut dialog, &[LEFT, key(b"\t"), LEFT]);
        assert_eq!(shown(&dialog), "none", "the first");
        let broken = missing();
        for next in ["tailscale", &broken, "tunnel", "tunnel"] {
            press(&mut dialog, &[RIGHT]);
            assert_eq!(shown(&dialog), next);
        }
        for next in [&broken, "tailscale", "none", "none"] {
            press(&mut dialog, &[LEFT]);
            assert_eq!(shown(&dialog), next);
        }
        let jumps = [
            ("t", "tailscale"),
            ("T", "tunnel"),
            ("t", "tailscale"),
            ("m", &broken),
            ("m", &broken),
            ("z", &broken),
            ("n", "none"),
        ];
        for (letter, next) in jumps {
            press(&mut dialog, &typed(letter));
            assert_eq!(shown(&dialog), next, "{letter}");
        }
        let home = Routed::Key(Key::Cursor(b'H'));
        let end = Routed::Key(Key::Cursor(b'F'));
        press(&mut dialog, &[end, key(b" "), key(b"\x7f"), home]);
        assert_eq!(shown(&dialog), "none");
        assert_eq!(error(&dialog), None);
    }

    /// TLK-14 (#938, item 31): the pairing asks for the plugin chosen by
    /// keys alone. One that cannot load is refused with why, and the form
    /// stays.
    #[test]
    fn tlk_14_a_pairing_goes_through_the_plugin_chosen() {
        let pair = |transport: Option<&str>| Linking::Pair {
            address: "yak.tailnet.example".to_owned(),
            pin: Pin::parse("12345678").unwrap(),
            transport: transport.map(name),
        };
        let mut dialog = dialog();
        dialog.pair(None);
        let mut keys = typed("yak.tailnet.example\tm\t12345678");
        keys.push(enter());
        assert!(press(&mut dialog, &keys).is_empty());
        let refused = format!("transport mytunnel not loaded: {MISSING}");
        assert_eq!(error(&dialog), Some(refused.as_str()));
        let (lines, _) = rendered(&dialog, &relays(), 100, 30);
        assert!(inside(&lines).contains(&refused), "{lines:#?}");
        let back = key(b"\x1b[Z");
        let asked = press(&mut dialog, &[back, LEFT, enter()]);
        assert_eq!(asked, [pair(Some("tailscale"))]);

        dialog.pair(None);
        let mut keys = typed("yak.tailnet.example\t\t12345678");
        keys.push(enter());
        assert_eq!(press(&mut dialog, &keys), [pair(None)]);
        // Nothing moves it while the pairing runs.
        let shown = inside(&rendered(&dialog, &relays(), 100, 30).0);
        assert!(shown.contains(&"Transport  ‹ none ›".to_owned()));
        assert!(click(&mut dialog, "›", 0).is_empty());
        assert_eq!(inside(&rendered(&dialog, &relays(), 100, 30).0), shown);
    }

    /// TLK-14: pairing again shows no chooser and goes through the plugin
    /// the relay's record names.
    #[test]
    fn tlk_14_pairing_again_goes_through_the_relays_own_plugin() {
        let mut relay = through("tunnel");
        relay.offers.pair_again = true;
        let mut dialog = dialog();
        dialog.pair(Some(&relay));
        let (lines, _) = rendered(&dialog, &relays(), 100, 30);
        assert!(!lines.concat().contains('‹'), "{lines:#?}");
        let mut keys = typed("12345678");
        keys.push(enter());
        let pair = Linking::Pair {
            address: relay.address.clone(),
            pin: Pin::parse("12345678").unwrap(),
            transport: Some(name("tunnel")),
        };
        assert_eq!(press(&mut dialog, &keys), [pair]);
    }

    /// TLK-14 (#938, item 29): a click on an arrow steps, wherever the focus
    /// is, which stays; beside an arrow it does nothing, and neither does
    /// one where an earlier form drew it.
    #[test]
    fn tlk_14_clicks_on_the_arrows_step_the_chooser() {
        let relay = through("tunnel");
        for edits in [false, true] {
            let mut dialog = dialog();
            if edits {
                dialog.edit(&relay);
                click(&mut dialog, "‹", 0);
                click(&mut dialog, "‹", 0);
                click(&mut dialog, "‹", 0);
            } else {
                dialog.pair(None);
            }
            let broken = missing();
            for next in ["tailscale", &broken, "tunnel", "tunnel"] {
                click(&mut dialog, "›", 0);
                assert_eq!(shown(&dialog), next);
            }
            for (text, past) in [("‹", 1), ("‹", 2), ("Transport  ‹", 10), ("tunnel ›", 6)]
            {
                click(&mut dialog, text, past);
                assert_eq!(shown(&dialog), "tunnel", "{text} {past}");
            }
            click(&mut dialog, "‹", 0);
            assert_eq!(shown(&dialog), broken);
            let (_, told) = painted(&dialog, &relays(), 100, 30);
            assert!(told.cursor.is_some(), "the first field keeps the focus");

            let (lines, _) = rendered(&dialog, &relays(), 100, 30);
            let row = lines.iter().position(|line| line.contains('‹')).unwrap();
            let left = lines[row].find('‹').unwrap();
            let left = lines[row][..left].width();
            dialog.input(&ESCAPE, &relays());
            dialog.pair(None);
            press(&mut dialog, &[key(b"\t"), RIGHT]);
            click_at(&mut dialog, (left, row));
            assert_eq!(shown(&dialog), "tailscale", "no frame has drawn it");
        }
    }

    /// TLK-14 (#938, item 31): the edit form opens on the plugin the record
    /// names and asks for it to change only when it did: a rename leaves it,
    /// and so does a choice moved and moved back.
    #[test]
    fn tlk_14_an_edit_asks_for_the_transport_only_when_it_changed() {
        let relay = through("tailscale");
        let edit = |keys: &[Routed]| {
            let mut dialog = dialog();
            dialog.edit(&relay);
            assert_eq!(shown(&dialog), "tailscale");
            press(&mut dialog, &[keys, &[enter()]].concat())
        };
        let (tab, none) = (key(b"\t"), key(b"n"));
        let on = [tab.clone(), tab.clone()];
        assert!(edit(&on).is_empty());
        let to = |keys: &[Routed]| edit(&[&on[..], keys].concat());
        assert_eq!(to(&[none]), [moved(&relay, None)]);
        assert_eq!(to(&typed("tt")), [], "round to where it was");
        assert_eq!(to(&typed("t")), [moved(&relay, Some("tunnel"))]);
        assert!(to(&[LEFT, RIGHT]).is_empty());
        assert!(to(&[RIGHT]).is_empty(), "it cannot be chosen");
        let renamed = Edits {
            name: Some(format!("{}2", relay.name)),
            ..Edits::default()
        };
        let renamed = Linking::Relay(relay.relay, Change::Edit(renamed));
        assert_eq!(edit(&typed("2")), [renamed]);

        let mut dialog = dialog();
        let plain = &relays()[1];
        dialog.edit(plain);
        assert_eq!(shown(&dialog), "none");
        let keys = [tab.clone(), tab, RIGHT, enter()];
        assert_eq!(press(&mut dialog, &keys), [moved(plain, Some("tailscale"))]);
    }

    /// TLK-14 (#938, item 30): a stored plugin that cannot load is shown
    /// with why and kept through an edit of the rest. One that is not
    /// installed is offered no more once its user moves away; one that is
    /// listed can be shown again and no longer chosen, except as what the
    /// record holds already.
    #[test]
    fn tlk_14_a_stored_plugin_that_cannot_load_is_kept_until_it_is_moved() {
        let gone = through("devtunnel");
        let mut dialog = dialog();
        dialog.edit(&gone);
        assert_eq!(shown(&dialog), "devtunnel (not installed)");
        let mut keys = typed("2");
        keys.push(enter());
        let renamed = Edits {
            name: Some(format!("{}2", gone.name)),
            ..Edits::default()
        };
        let asked = press(&mut dialog, &keys);
        assert_eq!(asked, [Linking::Relay(gone.relay, Change::Edit(renamed))]);
        assert_eq!(error(&dialog), None);
        dialog.edit(&gone);
        press(&mut dialog, &[key(b"\t"), key(b"\t"), LEFT]);
        assert_eq!(shown(&dialog), "tunnel");
        press(&mut dialog, &[RIGHT, key(b"d")]);
        assert_eq!(shown(&dialog), "tunnel");
        assert_eq!(
            press(&mut dialog, &[enter()]),
            [moved(&gone, Some("tunnel"))]
        );

        let broken = through("mytunnel");
        dialog.edit(&broken);
        assert_eq!(shown(&dialog), missing());
        assert!(press(&mut dialog, &[enter()]).is_empty());
        assert_eq!(dialog.form, None, "nothing changed");
    }

    /// TLK-14: a form opened before the plugins were found offers what is
    /// known, with no reason made up, and lists them once they are; the
    /// choice stays. Where they could not be read the form says why.
    #[test]
    fn tlk_14_an_open_form_follows_the_plugins_found() {
        let mut dialog = opened();
        assert!(dialog.finds(), "as the dialog opens");
        assert!(!dialog.finds(), "once");
        dialog.edit(&through("devtunnel"));
        assert!(dialog.finds(), "and as a form does");
        assert_eq!(shown(&dialog), "devtunnel");
        press(&mut dialog, &[key(b"\t"), key(b"\t"), RIGHT]);
        assert_eq!(shown(&dialog), "devtunnel");
        dialog.installed(found());
        assert_eq!(shown(&dialog), "devtunnel (not installed)");
        dialog.installed(Installed::holding(&[("devtunnel", None)]));
        assert_eq!(shown(&dialog), "devtunnel");

        dialog.pair(None);
        assert!(dialog.finds());
        press(&mut dialog, &[key(b"\t"), RIGHT]);
        assert_eq!(shown(&dialog), "devtunnel");
        assert!(!dialog.finds());
    }

    /// TLK-14 (#938, item 28): a plugin that cannot load is dimmed and one
    /// that can is not. The arrows are bold while the chooser has the focus,
    /// as a field's brackets are, and no text cursor shows in it.
    #[test]
    fn tlk_14_a_plugin_that_cannot_load_is_dimmed() {
        let mut dialog = dialog();
        dialog.pair(None);
        let look = |dialog: &LinksDialog| {
            let (buffer, told) = painted(dialog, &relays(), 100, 30);
            let (lines, _) = drawn(&buffer);
            let row = lines.iter().position(|line| line.contains('‹')).unwrap();
            let at = lines[row][..lines[row].find('‹').unwrap()].width();
            let row = u16::try_from(row).unwrap();
            let cell = |past: usize| &buffer[(u16::try_from(at + past).unwrap(), row)];
            let bold = cell(0).modifier.contains(Modifier::BOLD);
            (cell(2).fg == Color::DarkGray, bold, told.cursor.is_some())
        };
        assert_eq!(look(&dialog), (false, false, true));
        press(&mut dialog, &[key(b"\t"), key(b"m")]);
        assert_eq!(look(&dialog), (true, true, false));
        press(&mut dialog, &[LEFT]);
        assert_eq!(look(&dialog), (false, true, false));
    }

    /// TLK-14 (pure supplement): a reason too long for the form is cut
    /// before the arrow, and a form with no room for the arrows draws and
    /// clicks none.
    #[test]
    fn tlk_14_a_narrow_form_cuts_the_reason() {
        let mut dialog = dialog();
        dialog.pair(None);
        press(&mut dialog, &[key(b"\t"), key(b"m")]);
        let line = |columns: u16| {
            let (lines, _) = rendered(&dialog, &relays(), columns, 30);
            let mut line = inside(&lines).into_iter();
            line.rfind(|line| line.starts_with("Transport"))
        };
        assert_eq!(line(40).unwrap(), "Transport  ‹ mytunnel (its metada… ›");
        assert_eq!(line(20).unwrap(), "Transport  ‹ … ›");
        assert_eq!(line(18).unwrap(), "Transport");
    }
}
