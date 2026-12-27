//! The links dialog's own buttons (#1487; links-dialog.md, "Buttons"): one
//! for each relay command that applies to the highlighted relay, then
//! Close. They change with that relay, whoever changes it: the focus stays
//! on its command, and moves to Close when that command's button goes. A
//! key presses nothing until a frame has shown a change its user did not
//! make, so it never does what the user did not see focused, and a relay
//! command's own key runs on no relay they did not see highlighted.
use super::*;
use crate::buttons::{Button, Foot};

/// What a button does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Act {
    Run(ConsumerCommand),
    Close,
}

/// The buttons, the focus among the table and them, and the relay they are
/// for.
pub(super) struct Bar {
    relay: Option<PublicKey>,
    acts: Vec<Act>,
    foot: Foot,
    seen: Seen,
}

/// What the user knows of the buttons from the frames so far.
#[derive(Default)]
struct Seen {
    /// A frame has shown the relay, and it has not changed since from the
    /// one its user left highlighted.
    relay: bool,
    /// The focus has moved from where its user left it, and no frame has
    /// shown that.
    focus_moved: bool,
}

impl Bar {
    /// The focus is on the table; there are no buttons until
    /// [`Bar::follow`] is told of a relay.
    pub(super) fn new() -> Self {
        let acts = Vec::new();
        Self {
            relay: None,
            foot: Foot::new(1, acts.len()),
            acts,
            seen: Seen::default(),
        }
    }

    /// The buttons are those of `relay`, as it is now, or of no relay.
    pub(super) fn follow(&mut self, relay: Option<&RelayView>) {
        let (key, acts) = (relay.map(|relay| relay.relay), offered(relay));
        if key == self.relay && acts == self.acts {
            return;
        }
        let place = |at: usize| acts.iter().position(|act| *act == self.acts[at]);
        let focused = self.foot.button().map(place);
        self.seen.relay &= key == self.relay;
        self.seen.focus_moved |= focused == Some(None);
        let close = acts.len() - 1;
        let focused = focused.map(|at| at.unwrap_or(close));
        self.foot.change(acts.len(), focused);
        (self.relay, self.acts) = (key, acts);
    }

    /// The focus is on `command`'s button among those of `relay`, or on
    /// Close when `relay` has no such button (#1502).
    pub(super) fn focus(&mut self, command: ConsumerCommand, relay: Option<&RelayView>) {
        self.follow(relay);
        let button = |act: &Act| *act == Act::Run(command);
        let close = self.acts.len() - 1;
        let at = self.acts.iter().position(button).unwrap_or(close);
        self.foot.change(self.acts.len(), Some(at));
    }

    /// The user highlighted `relay`: its buttons follow as they expect.
    pub(super) fn chosen(&mut self, relay: PublicKey) {
        self.relay = Some(relay);
    }

    /// A frame shows `relay`'s buttons.
    pub(super) fn shown(&mut self, relay: Option<&RelayView>) {
        self.follow(relay);
        self.seen = Seen {
            relay: true,
            focus_moved: false,
        };
    }

    /// Something covered the buttons: none is pressed, and no relay is
    /// known to be highlighted, until a frame shows them again.
    pub(super) fn covered(&mut self) {
        self.seen = Seen::default();
    }

    /// Whether the user knows `relay` is the highlighted one: a frame has
    /// shown it so, or they highlighted it themselves.
    pub(super) fn knows(&self, relay: &RelayView) -> bool {
        self.seen.relay && self.relay == Some(relay.relay)
    }

    /// Takes a key or a mouse report: what the button it presses does.
    pub(super) fn input(&mut self, input: &Routed) -> Option<Act> {
        let at = self.foot.input(input)?;
        let seen = self.seen.relay && !self.seen.focus_moved;
        seen.then(|| self.acts[at])
    }

    pub(super) fn foot(&self) -> &Foot {
        &self.foot
    }

    /// Each button, `key` giving a button's key while it shows one.
    pub(super) fn buttons(
        &self,
        pair_again: bool,
        key: impl Fn(Act) -> Option<String>,
    ) -> Vec<Button> {
        let button = |act: &Act| Button::new(name(*act, pair_again)).keyed(key(*act));
        self.acts.iter().map(button).collect()
    }
}

/// What the buttons for `relay` do, in their order.
fn offered(relay: Option<&RelayView>) -> Vec<Act> {
    let offers = relay.map(|relay| relay.offers).unwrap_or_default();
    let offered = [
        (ConsumerCommand::Pair, true),
        (ConsumerCommand::Edit, relay.is_some()),
        (ConsumerCommand::Disconnect, offers.disconnect),
        (ConsumerCommand::Reconnect, offers.reconnect),
        (ConsumerCommand::Answer, offers.answer),
        (ConsumerCommand::Forget, relay.is_some()),
    ];
    let applies = |command: &ConsumerCommand| offered.contains(&(*command, true));
    let commands = RELAY_COMMANDS.map(|(command, _)| command);
    let commands = commands.into_iter().filter(applies);
    commands.map(Act::Run).chain([Act::Close]).collect()
}

/// The name of the button that does `act`, for a relay to pair with again
/// or not.
fn name(act: Act, pair_again: bool) -> &'static str {
    if pair_again && act == Act::Run(ConsumerCommand::Pair) {
        return "Pair again";
    }
    let mut commands = RELAY_COMMANDS.into_iter();
    let command = commands.find(|(command, _)| Act::Run(*command) == act);
    command.map_or("Close", |(_, name)| name)
}

#[cfg(test)]
mod tests {
    use super::super::tests::*;
    use super::*;

    /// The focused button a new frame shows, if one is; the highlighted row
    /// is before it.
    fn focused(dialog: &LinksDialog, relays: &[RelayView]) -> Option<String> {
        let (_, reversed) = rendered(dialog, relays, 100, 30);
        reversed.rfind('[').map(|at| reversed[at..].to_owned())
    }

    /// Whether `shown` is the button named `name`, whatever its key.
    fn is(shown: Option<String>, name: &str) -> bool {
        shown.is_some_and(|shown| shown.ends_with(&format!(" {name} ]")))
    }

    /// `dialog` with the focus on the button named `name` for `relays`, and
    /// a frame drawn.
    fn focus(dialog: &mut LinksDialog, name: &str, relays: &[RelayView]) {
        for _ in 0..7 {
            if is(focused(dialog, relays), name) {
                return;
            }
            dialog.input(&key(b"\t"), relays);
        }
        panic!("no button {name:?}");
    }

    /// The dialog open on `relays`, the one at `index` highlighted and the
    /// button named `name` focused.
    fn on(index: usize, name: &str, relays: &[RelayView]) -> LinksDialog {
        let mut dialog = opened();
        inputs(&mut dialog, &vec![DOWN; index], relays);
        focus(&mut dialog, name, relays);
        dialog
    }

    /// A click on the middle of the last `text` a new frame shows.
    fn click(dialog: &LinksDialog, text: &str, relays: &[RelayView]) -> Routed {
        let (lines, _) = rendered(dialog, relays, 100, 30);
        let found = lines.iter().enumerate().rev();
        let found = found.filter_map(|(row, line)| Some((row, line.rfind(text)?)));
        let (row, at) = found.into_iter().next().unwrap();
        let column = lines[row][..at].chars().count() + text.len() / 2;
        Routed::Mouse(Mouse {
            code: 0,
            column: u16::try_from(column + 1).unwrap(),
            row: u16::try_from(row + 1).unwrap(),
            released: false,
        })
    }

    /// The presses of a focused button.
    fn presses() -> [Routed; 2] {
        [enter(), key(b" ")]
    }

    /// LNK-02 (pure supplement, #1487): the dialog opens with the focus on
    /// its table, where Left, Right, Enter and Space do nothing; Tab and
    /// Shift+Tab walk the table, then each button, and round; Left and
    /// Right move between buttons, stopping at the ends. Closed and opened
    /// again, the focus is on the table again.
    #[test]
    fn lnk_02_the_focus_walks_the_table_then_the_buttons() {
        let (mut dialog, listed) = (opened(), relays());
        let names = ["Pair", "Edit", "Disconnect", "Forget", "Close"];
        assert_eq!(focused(&dialog, &listed), None);
        for nothing in [LEFT, RIGHT, enter(), key(b" ")] {
            assert_eq!(dialog.input(&nothing, &listed), None);
            assert_eq!(focused(&dialog, &listed), None);
            assert!(dialog.on_table());
        }
        for name in names {
            dialog.input(&key(b"\t"), &listed);
            assert!(is(focused(&dialog, &listed), name), "{name}");
        }
        dialog.input(&key(b"\t"), &listed);
        assert_eq!(focused(&dialog, &listed), None, "round");
        dialog.input(&key(b"\x1b[Z"), &listed);
        dialog.input(&RIGHT, &listed);
        assert!(is(focused(&dialog, &listed), "Close"), "the last");
        for name in ["Forget", "Disconnect", "Edit", "Pair", "Pair"] {
            dialog.input(&LEFT, &listed);
            assert!(is(focused(&dialog, &listed), name), "{name}");
        }
        dialog.close();
        dialog.open();
        assert_eq!(focused(&dialog, &listed), None);
    }

    /// LNK-03 and LNK-06 (pure supplement, #1487): Enter, Space or a click
    /// on a button runs its command on the highlighted relay: Pair and Edit
    /// open their form, Disconnect and Reconnect ask for it at once, and
    /// Forget asks first, on Cancel. Close closes the dialog.
    #[test]
    fn lnk_03_each_button_runs_its_command_on_the_highlighted_relay() {
        let listed = relays();
        let pressed = |name: &str, how: usize| {
            let mut dialog = on(1, name, &listed);
            let click = click(&dialog, &format!("{name} ]"), &listed);
            let [enter, space] = presses();
            let asked = dialog.input(&[enter, space, click][how], &listed);
            (dialog, asked)
        };
        for how in 0..3 {
            for (name, change) in [
                ("Disconnect", Change::Disconnect),
                ("Reconnect", Change::Reconnect),
            ] {
                let (dialog, asked) = pressed(name, how);
                let wanted = Linking::Relay(listed[1].relay, change);
                assert_eq!(asked, Some(Asks::Link(wanted)));
                assert!(dialog.on_table());
            }
            let form = |name| {
                let (dialog, asked) = pressed(name, how);
                assert_eq!(asked, None);
                assert!(dialog.is_open());
                dialog.form
            };
            assert!(matches!(form("Pair"), Some(Form::Pair(_))));
            assert!(
                matches!(form("Edit"), Some(Form::Edit(edit)) if edit.relay == listed[1].relay)
            );
            let forget = form("Forget");
            assert_eq!(
                forget.as_ref().map(|form| form.foot().button()),
                Some(Some(0))
            );
            assert!(matches!(forget, Some(Form::Forget(asks)) if asks.relay == listed[1].relay));
            let (dialog, asked) = pressed("Close", how);
            assert_eq!(asked, None);
            assert!(!dialog.is_open());
        }
        // Twice in a row, it stops at the confirmation's Cancel.
        let mut dialog = on(1, "Forget", &listed);
        assert!(inputs(&mut dialog, &[enter(), enter()], &listed).is_empty());
        assert_eq!(dialog.form, None);
        assert!(
            is(focused(&dialog, &listed), "Forget"),
            "back on its button"
        );
    }

    /// LNK-03 (pure supplement, #1487): Up, Down and the other keys of the
    /// table move the highlight with a button focused; the focus stays on
    /// its command, wherever its button now is, and moves to Close when the
    /// button goes, staying there though the command comes back. A press
    /// typed at once after the key that made it go does nothing; one after
    /// a frame closes.
    #[test]
    fn lnk_03_the_focus_stays_on_its_command_as_the_relay_changes() {
        let listed = relays();
        let mut dialog = on(0, "Forget", &listed);
        for (move_, relay) in [(DOWN, 1), (DOWN, 2), (HOME, 0), (END, 2), (UP, 1)] {
            dialog.input(&move_, &listed);
            // Its press runs it on the relay just moved to, seen or not.
            dialog.input(&enter(), &listed);
            let Some(Form::Forget(asks)) = &dialog.form else {
                panic!("{:?}", dialog.form);
            };
            assert_eq!(asks.relay, listed[relay].relay);
            dialog.input(&ESCAPE, &listed);
            assert!(is(focused(&dialog, &listed), "Forget"));
        }
        let mut dialog = on(1, "Disconnect", &listed);
        dialog.input(&DOWN, &listed);
        assert!(is(focused(&dialog, &listed), "Close"));
        for press in presses() {
            let mut dialog = on(1, "Disconnect", &listed);
            assert!(inputs(&mut dialog, &[DOWN, press.clone()], &listed).is_empty());
            assert!(dialog.is_open(), "Close was not seen focused");
            assert!(is(focused(&dialog, &listed), "Close"));
            dialog.input(&UP, &listed);
            assert!(is(focused(&dialog, &listed), "Close"));
            assert_eq!(dialog.input(&press, &listed), None);
            assert!(!dialog.is_open());
        }
    }

    /// LNK-03 and LNK-06 (pure supplement, #1487): when the relay changes
    /// or goes without its user's doing, no key presses, and no click
    /// finds, a button its user did not see, until a frame shows it.
    #[test]
    fn lnk_03_a_change_not_yet_shown_takes_no_press() {
        let listed = relays();
        let mut cut = listed.clone();
        cut[1].offers.disconnect = false;
        let gone = [listed[0].clone(), listed[2].clone()];
        for press in presses() {
            let mut dialog = on(1, "Disconnect", &listed);
            assert_eq!(dialog.input(&press, &cut), None);
            assert!(dialog.is_open());
            assert!(is(focused(&dialog, &cut), "Close"));

            let mut dialog = on(1, "Disconnect", &listed);
            assert_eq!(dialog.input(&press, &gone), None, "another relay");
            assert!(is(focused(&dialog, &gone), "Disconnect"));
            let asked = Linking::Relay(gone[0].relay, Change::Disconnect);
            assert_eq!(dialog.input(&press, &gone), Some(Asks::Link(asked)));

            // A command that stays is pressed where it now is.
            let mut dialog = on(1, "Forget", &listed);
            dialog.input(&press, &cut);
            assert!(matches!(dialog.form, Some(Form::Forget(_))));
        }
        // Neither before the first frame.
        let mut dialog = opened();
        assert!(inputs(&mut dialog, &[key(b"\t"), enter()], &[]).is_empty());
        assert!(dialog.on_table());
        for changed in [&cut[..], &gone] {
            let mut dialog = opened();
            dialog.input(&DOWN, &listed);
            let click = click(&dialog, "Disconnect", &listed);
            assert_eq!(dialog.input(&click, changed), None);
            assert!(dialog.on_table());
        }
    }

    /// A closed dialog that `command`, chosen in the palette, opens on
    /// `relays`.
    fn chosen(command: ConsumerCommand, relays: &[RelayView]) -> LinksDialog {
        let mut dialog = LinksDialog::new(prefix(), &keymap(), true);
        dialog.open_on(command, relays);
        dialog
    }

    /// LNK-03 (pure supplement, #1502): a relay command chosen while the
    /// dialog is closed opens it with the focus on that command's button,
    /// and on Close when the highlighted relay has no such button or no
    /// relay is remembered. No press counts until a frame has shown the
    /// dialog. Up and Down then choose the relay with the focus kept, and
    /// it moves to Close when the button goes. Forget still asks first, on
    /// Cancel.
    #[test]
    fn lnk_03_a_command_chosen_with_the_dialog_closed_focuses_its_button() {
        use ConsumerCommand::{Disconnect, Edit, Forget, Reconnect};
        let listed = relays();
        for (command, name) in [
            (Edit, "Edit"),
            (Disconnect, "Disconnect"),
            (Forget, "Forget"),
            (Reconnect, "Close"),
        ] {
            let mut dialog = chosen(command, &listed);
            assert!(dialog.on_table(), "{name}");
            assert!(inputs(&mut dialog, &presses(), &listed).is_empty());
            assert!(dialog.on_table(), "no frame has shown {name} focused");
            assert!(is(focused(&dialog, &listed), name), "{name}");
        }
        for command in [Edit, Disconnect, Reconnect, Forget] {
            let mut dialog = chosen(command, &[]);
            assert!(is(focused(&dialog, &[]), "Close"), "{command:?}");
            assert_eq!(dialog.input(&enter(), &[]), None);
            assert!(!dialog.is_open(), "Close is pressed");
        }

        let mut dialog = chosen(Reconnect, &listed[1..]);
        assert!(is(focused(&dialog, &listed[1..]), "Reconnect"));
        let asked = Linking::Relay(listed[1].relay, Change::Reconnect);
        assert_eq!(
            dialog.input(&enter(), &listed[1..]),
            Some(Asks::Link(asked))
        );

        let mut dialog = chosen(Disconnect, &listed);
        dialog.input(&DOWN, &listed);
        assert!(is(focused(&dialog, &listed), "Disconnect"));
        dialog.input(&DOWN, &listed);
        assert!(is(focused(&dialog, &listed), "Close"), "it has gone");

        let mut dialog = chosen(Forget, &listed);
        assert!(inputs(&mut dialog, &[DOWN, enter()], &listed).is_empty());
        assert!(dialog.on_table(), "no frame has shown the dialog");
        assert!(is(focused(&dialog, &listed), "Forget"));
        assert_eq!(dialog.input(&enter(), &listed), None);
        let Some(Form::Forget(asks)) = &dialog.form else {
            panic!("{:?}", dialog.form);
        };
        assert_eq!(asks.relay, listed[1].relay);
        let cancel = dialog.form.as_ref().map(|form| form.foot().button());
        assert_eq!(cancel, Some(Some(0)), "Cancel");
    }

    /// LNK-03 (pure supplement, #1502): Pair relay chosen while the dialog
    /// is closed opens it on the form for a new relay, which asks for an
    /// address, whatever relay the closed dialog would highlight: its user
    /// has not seen that one. Escape leaves the dialog open on its table.
    #[test]
    fn lnk_03_pair_chosen_with_the_dialog_closed_opens_its_form() {
        let listed = relays();
        for relays in [&listed[..], &listed[2..], &[]] {
            let mut dialog = chosen(ConsumerCommand::Pair, relays);
            assert!(matches!(dialog.form, Some(Form::Pair(_))));
            let (lines, _) = rendered(&dialog, relays, 100, 30);
            assert!(lines.iter().any(|line| line.contains("Address    [")));
            dialog.input(&ESCAPE, relays);
            assert!(dialog.on_table());
            assert_eq!(focused(&dialog, relays), None, "the table");
        }
    }

    /// LNK-06 (pure supplement, #1487): a form covers the buttons: a click
    /// where one was does nothing once it closes, until a frame shows them.
    #[test]
    fn lnk_06_a_click_never_finds_a_covered_button() {
        let (mut dialog, listed) = (opened(), relays());
        let click = click(&dialog, "Disconnect", &listed);
        dialog.edit(&listed[0]);
        rendered(&dialog, &listed, 100, 30);
        dialog.input(&ESCAPE, &listed);
        assert_eq!(dialog.input(&click, &listed), None);
        rendered(&dialog, &listed, 100, 30);
        assert!(dialog.input(&click, &listed).is_some());
    }

    /// LNK-02 (pure supplement, #1487): in a dialog too narrow, the row
    /// drops its keys, then buttons from its end, but never the focused one.
    #[test]
    fn lnk_02_a_narrow_dialog_drops_keys_then_buttons() {
        let (mut dialog, listed) = (opened(), relays());
        let bar = |dialog: &LinksDialog, cols: u16| {
            let (lines, _) = rendered(dialog, &listed, cols, 30);
            inside(&lines).last().unwrap().clone()
        };
        let plain = "[ Pair ] [ Edit ] [ Disconnect ] [ Forget ] [ Close ]";
        assert_eq!(bar(&dialog, 64), plain);
        let fewer = "[ Pair ] [ Edit ] [ Disconnect ] [ Forget ]";
        assert_eq!(bar(&dialog, 50), fewer);
        dialog.input(&key(b"\x1b[Z"), &listed);
        let close = "[ Pair ] [ Edit ] [ Disconnect ] [ Close ]";
        assert_eq!(bar(&dialog, 50), close);
    }

    /// LNK-02 (pure supplement, #1487): a dialog too short for its content
    /// keeps its buttons and as much as fits of the rest: with relays the
    /// headings, the highlighted row and the last lines before the buttons;
    /// with none the first of what a relay is. With no room for even those,
    /// what has the focus is in view, and a click still finds the row or
    /// the button it is on.
    #[test]
    fn lnk_02_a_short_dialog_keeps_its_buttons() {
        let (mut dialog, listed) = (opened(), relays());
        dialog.input(&DOWN, &listed);
        // The host's rows, and what each line of the dialog starts with.
        let starts = |dialog: &LinksDialog, relays: &[RelayView], rows: u16| {
            let lines = inside(&rendered(dialog, relays, 100, rows).0);
            let first = |line: &String| line.chars().take(3).collect::<String>();
            lines.iter().map(first).collect::<Vec<_>>()
        };
        let rule = "───";
        let whole = ["NAM", "bui", "yak", "pi", rule, "Fin", "lin", rule, "[ P"];
        let trimmed = |shown: Vec<String>| -> Vec<String> {
            shown.iter().map(|line| line.trim().to_owned()).collect()
        };
        let shown = |dialog: &LinksDialog, rows| trimmed(starts(dialog, &listed, rows));
        assert_eq!(shown(&dialog, 15), whole);
        assert_eq!(
            shown(&dialog, 13),
            ["NAM", "yak", rule, "Fin", "lin", rule, "[ P"]
        );
        assert_eq!(
            shown(&dialog, 12),
            ["NAM", "yak", "Fin", "lin", rule, "[ P"]
        );
        assert_eq!(shown(&dialog, 5), ["NAM", "yak", "[ P"]);
        assert_eq!(shown(&dialog, 4), ["NAM", "yak"]);
        let none = opened();
        let none = |rows| trimmed(starts(&none, &[], rows));
        assert_eq!(none(12), ["A r", "mon", rule, "[ P"]);
        assert_eq!(none(6), ["A r", "mon", rule, "[ P"]);
        assert_eq!(none(4), ["A r", "[ P"]);

        // With chrome off the heading takes a row and there is no line.
        let mut buffer = ratatui::buffer::Buffer::empty(Rect::new(0, 0, 100, 5));
        let look = Look {
            relays: &listed,
            theme: crate::theme::Theme::new(None),
            dialog: crate::dialog::tests::BARE,
        };
        dialog.render(look, buffer.area, &mut buffer);
        let (lines, _) = drawn(&buffer);
        assert!(lines[4].contains("[ P Pair ]"), "{lines:#?}");

        let at = |row: u16| {
            Routed::Mouse(Mouse {
                code: 0,
                column: 8,
                row,
                released: false,
            })
        };
        dialog.input(&key(b"\t"), &listed);
        assert_eq!(shown(&dialog, 4), ["yak", "[ P"]);
        let (rows, first) = dialog.table.get().unwrap();
        assert_eq!((rows.y, rows.height, first), (1, 1, 1));
        dialog.input(&HOME, &listed);
        rendered(&dialog, &listed, 100, 4);
        dialog.input(&at(2), &listed);
        assert_eq!(dialog.relay(&listed).unwrap().relay, listed[0].relay);
        dialog.input(&at(3), &listed);
        assert!(matches!(dialog.form, Some(Form::Pair(_))));
    }
}
