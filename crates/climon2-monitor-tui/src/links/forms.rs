//! The links dialog's forms (#474, items 6 to 13; #1486): pairing, naming a
//! relay just paired with, editing a relay's name and address, and the
//! forget confirmation. Each ends in [buttons](crate::buttons), takes keys
//! and clicks and says what to ask the monitor for; a form whose change is
//! under way stays open until the monitor says what it came to.
use super::{Chooser, Field};
use crate::{
    buttons::{Button, Foot},
    press::{Press, press},
    router::Routed,
};
use climon2_core::plugin::PluginName;
use climon2_monitor::{
    Change, Installed, Linking, Paired, Pin, PublicKey, RelayView, links::Edits,
};

/// Why a PIN was not taken: as `c2 monitor pair` says it, before anything
/// is dialled (CM11).
pub(crate) const NOT_A_PIN: &str = "a PIN is 8 digits; hyphens and spaces are ignored";
/// Why a pairing with no address was not started.
pub(crate) const NO_ADDRESS: &str = "type the address that reaches the relay";

const CANCEL: Button = Button::new("Cancel");

/// The form open over the table.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Form {
    Pair(Pairing),
    Naming(Naming),
    Edit(Editing),
    Forget(Forgetting),
}

/// A field of a form, as its keys and clicks reach it.
enum Input<'a> {
    Text(&'a mut Field),
    Choice(&'a mut Chooser),
}

/// What input leaves of a form, and what it asks the monitor for.
type Step = (Option<Form>, Option<Linking>);

impl Form {
    /// Input for the form. While the pairing it asked for runs, input
    /// waits; Escape cancels otherwise.
    pub(crate) fn input(mut self, input: &Routed) -> Step {
        if self.is_pairing() {
            return (Some(self), None);
        }
        match press(input) {
            Some(Press::Cancel) => (None, None),
            Some(press) => self.key(press),
            None if self.stepped(input) => (Some(self), None),
            None => {
                let button = self.foot_mut().input(input);
                self.pressed(button)
            }
        }
    }

    /// Whether the pairing it asked for runs.
    pub(crate) fn is_pairing(&self) -> bool {
        matches!(self, Self::Pair(pairing) if pairing.pairing)
    }

    /// A key: it moves the focus, presses the focused button, or is the
    /// focused field's, where Enter does what the last button does.
    fn key(mut self, press: Press<'_>) -> Step {
        let walked = self.walked(press);
        let button = self.foot_mut().press(walked);
        if button.is_some() {
            return self.pressed(button);
        }
        if press == Press::Enter {
            return self.submit();
        }
        match self.focused() {
            Some(Input::Text(field)) => type_in(field, press),
            Some(Input::Choice(chooser)) => chooser.take(press),
            None => {}
        }
        (Some(self), None)
    }

    /// Whether `input` is a click on an arrow of its chooser, which steps
    /// wherever the focus is.
    fn stepped(&mut self, input: &Routed) -> bool {
        let Routed::Mouse(mouse) = input else {
            return false;
        };
        let chooser = self.chooser_mut();
        chooser.is_some_and(|chooser| chooser.click(*mouse))
    }

    /// Its transport chooser, if it has one.
    pub(crate) fn chooser_mut(&mut self) -> Option<&mut Chooser> {
        match self {
            Self::Pair(pairing) => match &mut pairing.with {
                With::New { transport, .. } => Some(transport),
                With::Again { .. } => None,
            },
            Self::Edit(editing) => Some(&mut editing.transport),
            _ => None,
        }
    }

    /// No frame shows it: neither its buttons nor its chooser is under a
    /// click.
    pub(crate) fn hide(&self) {
        self.foot().hide();
        let chooser = match self {
            Self::Pair(pairing) => pairing.with.chooser(),
            Self::Edit(editing) => Some(&editing.transport),
            _ => None,
        };
        if let Some(chooser) = chooser {
            chooser.hide();
        }
    }

    /// In a form with fields Up and Down walk as Shift+Tab and Tab do.
    fn walked<'a>(&self, press: Press<'a>) -> Press<'a> {
        match (self, press) {
            (Self::Forget(_), press) => press,
            (_, Press::Up) => Press::BackTab,
            (_, Press::Down) => Press::Tab,
            (_, press) => press,
        }
    }

    /// `button` was pressed, if any was: the last does what the form is
    /// for, and one before it cancels.
    fn pressed(self, button: Option<usize>) -> Step {
        match button {
            Some(button) if self.foot().confirms(button) => self.submit(),
            Some(_) => (None, None),
            None => (Some(self), None),
        }
    }

    /// Does what the form is for.
    fn submit(self) -> Step {
        match self {
            Self::Pair(pairing) => pairing.submit(),
            Self::Naming(naming) => naming.submit(),
            Self::Edit(editing) => editing.submit(),
            Self::Forget(forgetting) => {
                let asked = Linking::Relay(forgetting.relay, Change::Forget);
                (None, Some(asked))
            }
        }
    }

    pub(crate) fn foot(&self) -> &Foot {
        match self {
            Self::Pair(pairing) => &pairing.foot,
            Self::Naming(naming) => &naming.foot,
            Self::Edit(editing) => &editing.foot,
            Self::Forget(forgetting) => &forgetting.foot,
        }
    }

    fn foot_mut(&mut self) -> &mut Foot {
        match self {
            Self::Pair(pairing) => &mut pairing.foot,
            Self::Naming(naming) => &mut naming.foot,
            Self::Edit(editing) => &mut editing.foot,
            Self::Forget(forgetting) => &mut forgetting.foot,
        }
    }

    /// The buttons it ends in (links-dialog.md, "Forms").
    pub(crate) fn buttons(&self) -> Vec<Button> {
        match self {
            Self::Pair(_) => vec![CANCEL, Button::new("Pair")],
            Self::Naming(_) => vec![Button::new("Keep name")],
            Self::Edit(_) => vec![CANCEL, Button::new("Save")],
            Self::Forget(_) => vec![CANCEL, Button::danger("Forget")],
        }
    }

    /// The field with the focus, unless a button has it.
    fn focused(&mut self) -> Option<Input<'_>> {
        let at = self.foot().field();
        let mut fields = self.fields().into_iter();
        fields.nth(at?)
    }

    /// Its fields, in Tab's order.
    fn fields(&mut self) -> Vec<Input<'_>> {
        match self {
            Self::Pair(pairing) => pairing.fields(),
            Self::Naming(naming) => vec![Input::Text(&mut naming.name)],
            Self::Edit(editing) => editing.fields(),
            Self::Forget(_) => Vec::new(),
        }
    }

    /// The change it asked for was made: a naming or an edit is done.
    pub(crate) fn changed(self) -> Option<Self> {
        match self {
            Self::Naming(_) | Self::Edit(_) => None,
            form => Some(form),
        }
    }

    /// What it asked for was refused, for `why`: it says so, to try again.
    pub(crate) fn refused(mut self, why: &str) -> Self {
        let said = match &mut self {
            Self::Pair(pairing) => {
                pairing.pairing = false;
                &mut pairing.error
            }
            Self::Naming(naming) => &mut naming.error,
            Self::Edit(editing) => &mut editing.error,
            Self::Forget(_) => return self,
        };
        *said = Some(why.to_owned());
        self
    }
}

/// Typing in `field`: Backspace and text edit it at its cursor, which
/// Left, Right, Home and End move; nothing else does.
fn type_in(field: &mut Field, press: Press<'_>) {
    match press {
        Press::Text(text) => field.typed(text),
        Press::Space => field.typed(b" "),
        press => {
            if let Some((_, edit)) = EDITS.iter().find(|(each, _)| *each == press) {
                edit(field);
            }
        }
    }
}

/// An edit of a field.
type Edit = fn(&mut Field);

/// What each key but text does in a field.
const EDITS: [(Press<'static>, Edit); 5] = [
    (Press::Back, Field::back),
    (Press::Left, Field::left),
    (Press::Right, Field::right),
    (Press::Home, Field::home),
    (Press::End, Field::end),
];

/// The pairing form (#474, items 6, 7 and 10; #2405): the relay it pairs
/// with, and the PIN.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Pairing {
    pub(crate) with: With,
    pub(crate) pin: Field,
    pub(crate) foot: Foot,
    pub(crate) error: Option<String>,
    /// The pairing it asked for runs.
    pub(crate) pairing: bool,
}

/// The relay a pairing is with.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum With {
    /// One at the address typed, reached through the transport chosen.
    New { address: Field, transport: Chooser },
    /// A remembered one again, at its address and through its transport: the
    /// form asks only for the PIN.
    Again {
        name: String,
        address: String,
        transport: Option<PluginName>,
    },
}

impl With {
    pub(crate) fn address(&self) -> &str {
        match self {
            Self::New { address, .. } => address.text(),
            Self::Again { address, .. } => address,
        }
    }

    /// The transport to pair through, or why the one shown cannot be.
    fn transport(&self) -> Result<Option<PluginName>, String> {
        match self {
            Self::New { transport, .. } => transport.chosen(),
            Self::Again { transport, .. } => Ok(transport.clone()),
        }
    }

    pub(crate) fn chooser(&self) -> Option<&Chooser> {
        match self {
            Self::New { transport, .. } => Some(transport),
            Self::Again { .. } => None,
        }
    }
}

impl Pairing {
    /// Pairing with a new relay: the address first, and no transport of
    /// those `installed` chosen.
    pub(crate) fn new(installed: Option<&Installed>) -> Self {
        let with = With::New {
            address: Field::default(),
            transport: Chooser::on(None, installed),
        };
        Self::with(with, 3)
    }

    /// Pairing again with `relay`.
    pub(crate) fn again(relay: &RelayView) -> Self {
        let with = With::Again {
            name: relay.name.clone(),
            address: relay.address.clone(),
            transport: transport(relay),
        };
        Self::with(with, 1)
    }

    /// The form for pairing `with` a relay, of `fields` fields.
    fn with(with: With, fields: usize) -> Self {
        Self {
            with,
            pin: Field::masked(),
            foot: Foot::new(fields, 2),
            error: None,
            pairing: false,
        }
    }

    fn fields(&mut self) -> Vec<Input<'_>> {
        let pin = Input::Text(&mut self.pin);
        match &mut self.with {
            With::New { address, transport } => {
                vec![Input::Text(address), Input::Choice(transport), pin]
            }
            With::Again { .. } => vec![pin],
        }
    }

    /// What it asks for: once there is an address, a transport that can be
    /// chosen and a PIN of 8 digits. Otherwise which is wrong.
    fn asked(&self) -> Result<Linking, String> {
        let address = self.with.address().trim().to_owned();
        if address.is_empty() {
            return Err(NO_ADDRESS.to_owned());
        }
        let transport = self.with.transport()?;
        let pin = Pin::parse(self.pin.text()).ok_or(NOT_A_PIN)?;
        Ok(Linking::Pair {
            address,
            pin,
            transport,
        })
    }

    /// Pairs, or says what is wrong with the form, and dials nothing.
    fn submit(mut self) -> Step {
        let asked = self.asked();
        self.error = asked.as_ref().err().cloned();
        self.pairing = asked.is_ok();
        (Some(Form::Pair(self)), asked.ok())
    }
}

/// Naming a relay just paired with (#474, items 8 and 9): its suggested
/// name and fingerprint, to compare with the relay's screen, and a name
/// field filled with the suggested name. Keep name keeps the name typed, and
/// Escape the one it is remembered by.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Naming {
    pub(crate) paired: Paired,
    pub(crate) name: Field,
    pub(crate) foot: Foot,
    pub(crate) error: Option<String>,
}

impl Naming {
    pub(crate) fn new(paired: &Paired) -> Self {
        Self {
            name: Field::holding(&paired.suggested),
            paired: paired.clone(),
            foot: Foot::new(1, 1),
            error: None,
        }
    }

    /// The name it is remembered by is kept; another is asked for.
    fn submit(self) -> Step {
        let name = self.name.text().trim().to_owned();
        if name == self.paired.name {
            return (None, None);
        }
        let asked = Linking::Relay(
            self.paired.relay,
            Change::Edit(Edits {
                name: Some(name),
                ..Edits::default()
            }),
        );
        (Some(Form::Naming(self)), Some(asked))
    }
}

/// Editing a relay's name, address and transport in one form, with no PIN
/// (#474, item 11; #2405). It writes only the fields its user changed (spec #705, M1):
/// a form left open does not undo what another monitor of the home
/// changed meanwhile.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Editing {
    pub(crate) relay: PublicKey,
    pub(crate) name: Field,
    pub(crate) address: Field,
    pub(crate) transport: Chooser,
    /// The name and the address the form opened with.
    opened: (String, String),
    pub(crate) foot: Foot,
    pub(crate) error: Option<String>,
}

impl Editing {
    /// The form open on `relay`, its transport among those `installed`.
    pub(crate) fn new(relay: &RelayView, installed: Option<&Installed>) -> Self {
        Self {
            relay: relay.relay,
            name: Field::holding(&relay.name),
            address: Field::holding(&relay.address),
            transport: Chooser::on(transport(relay), installed),
            opened: (relay.name.clone(), relay.address.clone()),
            foot: Foot::new(3, 2),
            error: None,
        }
    }

    fn fields(&mut self) -> Vec<Input<'_>> {
        vec![
            Input::Text(&mut self.name),
            Input::Text(&mut self.address),
            Input::Choice(&mut self.transport),
        ]
    }

    /// Saves: each field its user changed is asked for, and no other; a
    /// form with nothing changed closes, asking for nothing. One that shows
    /// a transport that cannot be chosen says why.
    fn submit(mut self) -> Step {
        let transport = match self.transport.changed() {
            Ok(transport) => transport,
            Err(why) => {
                self.error = Some(why);
                return (Some(Form::Edit(self)), None);
            }
        };
        let edits = Edits {
            name: changed(&self.name, &self.opened.0),
            address: changed(&self.address, &self.opened.1),
            transport,
        };
        if edits == Edits::default() {
            return (None, None);
        }
        let asked = Linking::Relay(self.relay, Change::Edit(edits));
        (Some(Form::Edit(self)), Some(asked))
    }
}

/// The plugin `relay`'s record names.
fn transport(relay: &RelayView) -> Option<PluginName> {
    PluginName::parse(&relay.transport.as_ref()?.name)
}

/// What `field` holds, if it is not what it `opened` with.
fn changed(field: &Field, opened: &str) -> Option<String> {
    (field.text() != opened).then(|| field.text().to_owned())
}

/// The forget confirmation (#474, item 13): Cancel first with the focus,
/// then Forget.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Forgetting {
    pub(crate) relay: PublicKey,
    pub(crate) name: String,
    pub(crate) foot: Foot,
}

impl Forgetting {
    pub(crate) fn new(relay: &RelayView) -> Self {
        Self {
            relay: relay.relay,
            name: relay.name.clone(),
            foot: Foot::new(0, 2),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::*;
    use crate::paint::HostCursor;

    /// The line of the field `label` holding `text`, on a host of 100
    /// columns.
    fn field(label: &str, text: &str) -> String {
        format!("{label:11}[ {text:73} ]")
    }

    /// The terminal's cursor just after `text`, drawn in `lines`.
    fn cursor_after(lines: &[String], text: &str) -> HostCursor {
        use unicode_width::UnicodeWidthStr;
        let (row, at) = lines
            .iter()
            .enumerate()
            .find_map(|(row, line)| Some((row, line.find(text)?)))
            .unwrap_or_else(|| panic!("no {text:?} in {lines:#?}"));
        let column = lines[row][..at].width() + text.width();
        HostCursor {
            column: u16::try_from(column).unwrap(),
            row: u16::try_from(row).unwrap(),
            style: 0,
        }
    }
    use super::super::*;
    use crate::router::{Begin, Pasted};
    use climon2_monitor::{Pin, links::Edits};

    /// LNK-04 (pure supplement): in a form's field Left, Right, Home and
    /// End move the cursor, text and Backspace edit at it, and no other
    /// key changes it.
    #[test]
    fn lnk_04_a_forms_field_takes_the_cursor_keys() {
        let mut field = Field::holding("bx");
        let presses = [
            Press::Left,
            Press::Text(b"o"),
            Press::Home,
            Press::Text(b"<"),
            Press::End,
            Press::Text(b">"),
            Press::Left,
            Press::Back,
            Press::Right,
            Press::Up,
            Press::Enter,
            Press::Space,
        ];
        for press in presses {
            super::type_in(&mut field, press);
        }
        assert_eq!((field.text(), field.cursor()), ("<bo> ", 5));
    }

    /// PAIR-01, PAIR-04 and PAIR-09 for the dialog (#474, items 6, 7 and
    /// 10): `p` asks for an address and a PIN, typed, pasted or edited with
    /// Backspace; a PIN that is not 8 digits or a missing address is refused
    /// before anything is asked for. While it pairs, keys wait. A failure
    /// says why and the form stays to try again.
    #[test]
    fn pair_04_the_pair_form_refuses_bad_input_and_says_why_a_pairing_failed() {
        let mut dialog = opened();
        let listed = relays();
        dialog.pair(None);
        assert!(inputs(&mut dialog, &[enter()], &listed).is_empty());
        let Some(Form::Pair(pairing)) = &dialog.form else {
            panic!("{:?}", dialog.form);
        };
        assert_eq!(pairing.error.as_deref(), Some(forms::NO_ADDRESS));
        let pasted = Routed::Paste(Pasted {
            begin: Begin::Started,
            bytes: b"relay.example:72222".to_vec(),
            ends: true,
        });
        let mut keys = vec![pasted, key(b"\x7f"), key(b"\t"), key(b"\t")];
        keys.extend(typed("1234 567"));
        keys.push(enter());
        assert!(inputs(&mut dialog, &keys, &listed).is_empty());
        let Some(Form::Pair(pairing)) = &dialog.form else {
            panic!();
        };
        assert_eq!(pairing.error.as_deref(), Some(forms::NOT_A_PIN));
        let mut keys = typed("8");
        keys.push(enter());
        let asked = inputs(&mut dialog, &keys, &listed);
        let pin = Pin::parse("12345678").unwrap();
        let pair = Linking::Pair {
            address: "relay.example:7222".to_owned(),
            pin,
            transport: None,
        };
        assert_eq!(asked, [pair]);
        assert!(inputs(&mut dialog, &[enter(), ESCAPE, key(b"9")], &listed).is_empty());
        assert!(matches!(&dialog.form, Some(Form::Pair(pairing)) if pairing.pairing));

        dialog.heard(&LinkNews::Unpaired(
            "the relay at relay.example:7222 has no link invitation open".to_owned(),
        ));
        let Some(Form::Pair(pairing)) = &dialog.form else {
            panic!();
        };
        assert!(!pairing.pairing);
        assert_eq!(pairing.pin.text(), "1234 5678", "the form stays filled");
        let (lines, _) = rendered(&dialog, &listed, 100, 30);
        let form = in_form(&lines, "Pair with a relay");
        assert!(
            form.contains(
                &"the relay at relay.example:7222 has no link invitation open".to_owned()
            ),
            "{form:?}"
        );
        assert!(form.contains(&field("PIN", "•••••••••")), "{form:?}");
        assert!(!lines.concat().contains("1234"), "the PIN is never drawn");
        dialog.input(&ESCAPE, &listed);
        assert_eq!(dialog.form, None);
        assert!(dialog.is_open(), "Escape leaves the form, not the dialog");
    }

    /// PAIR-01 and PAIR-09 for the dialog (#474, items 8 and 9): a new relay
    /// is named next, its suggested name filled in beside its fingerprint.
    /// Enter keeps the name typed; a taken name is refused and asked for
    /// again; the name it is remembered by closes the form with nothing asked.
    #[test]
    fn pair_09_a_new_relay_is_named_and_a_taken_name_is_asked_for_again() {
        let mut dialog = opened();
        let listed = relays();
        dialog.pair(None);
        dialog.heard(&LinkNews::Paired(paired(false)));
        let (lines, _) = rendered(&dialog, &listed, 100, 30);
        let form = in_form(&lines, "Name the relay");
        let print = paired(false).fingerprint;
        for line in [
            "Paired. Suggested name: buildbox.".to_owned(),
            format!("Its key fingerprint is {print}:"),
            field("Name", "buildbox"),
            "[ Keep name ]".to_owned(),
        ] {
            assert!(form.contains(&line), "{line:?} in {form:?}");
        }
        assert_eq!(
            painted(&dialog, &listed, 100, 30).1.cursor,
            Some(cursor_after(&lines, "Name       [ buildbox")),
            "the name has the focus"
        );
        assert_eq!(
            inputs(&mut dialog, &[enter()], &listed),
            [rename("buildbox")]
        );
        dialog.heard(&LinkNews::Refused(
            "another relay is already named buildbox".to_owned(),
        ));
        let (lines, _) = rendered(&dialog, &listed, 100, 30);
        let named = in_form(&lines, "Name the relay");
        assert!(named.contains(&"another relay is already named buildbox".to_owned()));
        let mut keys = vec![key(b"\x7f"); 8];
        keys.extend(typed("buildbox-2"));
        keys.push(enter());
        assert!(inputs(&mut dialog, &keys, &listed).is_empty());
        assert_eq!(dialog.form, None);
        assert_eq!(dialog.highlighted, Some(paired(false).relay));

        dialog.pair(None);
        dialog.heard(&LinkNews::Paired(paired(false)));
        let mut keys = vec![key(b"\x7f")];
        keys.extend(typed("t"));
        keys.push(enter());
        assert_eq!(inputs(&mut dialog, &keys, &listed), [rename("buildbot")]);
        dialog.heard(&LinkNews::Changed);
        assert_eq!(dialog.form, None);
        dialog.pair(None);
        dialog.heard(&LinkNews::Paired(paired(false)));
        dialog.input(&ESCAPE, &listed);
        assert_eq!(
            dialog.form, None,
            "Escape keeps the name it is remembered by"
        );
    }

    /// PAIR-09 for the dialog (#474, item 10): pairing again with a relay
    /// that forgot this hub monitor asks only for the PIN, at its remembered
    /// address, and says once it has paired.
    #[test]
    fn pair_09_pair_again_asks_only_for_the_pin() {
        let mut dialog = opened();
        let listed = relays();
        dialog.pair(Some(&listed[2]));
        let mut keys = typed("8765-4321");
        keys.push(enter());
        let asked = inputs(&mut dialog, &keys, &listed);
        let again = Linking::Pair {
            address: "10.0.0.3:7222".to_owned(),
            pin: Pin::parse("87654321").unwrap(),
            transport: None,
        };
        assert_eq!(asked, [again]);
        let (lines, _) = rendered(&dialog, &listed, 100, 30);
        let form = in_form(&lines, "Pair again");
        assert!(
            form.contains(&"Pair again with pi at 10.0.0.3:7222".to_owned()),
            "{form:?}"
        );
        assert!(form.contains(&"Pairing with the relay at 10.0.0.3:7222...".to_owned()));
        assert!(form.contains(&"[ Cancel ] [ Pair ]".to_owned()), "{form:?}");
        dialog.heard(&LinkNews::Paired(paired(true)));
        assert_eq!(dialog.form, None);
        assert_eq!(dialog.said, Some(paired(true).to_string()));
    }

    /// DLG-02 (#474, items 9 and 11): `e` edits the name and the address in
    /// one form, Tab moving between them; a refusal stays with why, and a
    /// change closes it.
    #[test]
    fn dlg_02_one_form_edits_the_name_and_the_address() {
        let mut dialog = opened();
        let listed = relays();
        dialog.edit(&listed[1]);
        let mut keys = vec![key(b"\x7f")];
        keys.extend(typed("k2"));
        keys.extend([key(b"\t"), key(b"\x7f")]);
        keys.extend(typed("3"));
        keys.extend([UP]);
        keys.extend(typed("!"));
        keys.push(enter());
        let asked = inputs(&mut dialog, &keys, &listed);
        let edit = Linking::Relay(listed[1].relay, edits(Some("yak2!"), Some("10.0.0.2:7223")));
        assert_eq!(asked, [edit]);
        dialog.heard(&LinkNews::Refused(
            "another relay is already named yak2!".to_owned(),
        ));
        let (lines, _) = rendered(&dialog, &listed, 100, 30);
        let form = in_form(&lines, "Edit the relay");
        for line in [
            field("Name", "yak2!"),
            field("Address", "10.0.0.2:7223"),
            "another relay is already named yak2!".to_owned(),
            "[ Cancel ] [ Save ]".to_owned(),
        ] {
            assert!(form.contains(&line), "{line:?} in {form:?}");
        }
        dialog.heard(&LinkNews::Changed);
        assert_eq!(dialog.form, None);
        dialog.edit(&listed[1]);
        dialog.input(&ESCAPE, &listed);
        assert_eq!(dialog.form, None);
    }

    /// STO-05 (spec #705, M1): the edit form asks only for the fields its
    /// user changed, so one left open does not undo a rename another
    /// monitor of the home made meanwhile; with nothing changed, or a
    /// change typed back, it closes and asks for nothing.
    #[test]
    fn sto_05_the_edit_form_asks_only_for_the_fields_its_user_changed() {
        let listed = relays();
        let edit = |keys: &[Routed]| {
            let mut dialog = opened();
            dialog.edit(&listed[1]);
            let mut all = Vec::new();
            all.extend_from_slice(keys);
            all.push(enter());
            let asked = inputs(&mut dialog, &all, &listed);
            (asked, dialog.form.is_some())
        };
        let change = |name: Option<&str>, address: Option<&str>| {
            vec![Linking::Relay(listed[1].relay, edits(name, address))]
        };
        let (name, address) = (listed[1].name.clone(), listed[1].address.clone());
        let (named, moved) = (format!("{name}2"), format!("{address}3"));

        let only_address = [key(b"	"), key(b"3")];
        assert_eq!(edit(&only_address), (change(None, Some(&moved)), true));
        let only_name = [key(b"2")];
        assert_eq!(edit(&only_name), (change(Some(&named), None), true));
        let each = [key(b"2"), key(b"	"), key(b"3")];
        assert_eq!(edit(&each), (change(Some(&named), Some(&moved)), true));
        assert_eq!(edit(&[]), (Vec::new(), false));
        let typed_back = [key(b"2"), key(b""), key(b"	"), key(b"3"), key(b"")];
        assert_eq!(edit(&typed_back), (Vec::new(), false));
    }

    /// DLG-02 and LNK-05 (pure supplement; #474, item 13; #1486): Del asks
    /// to forget the highlighted relay, Cancel focused, saying what
    /// forgetting does; Tab, Shift+Tab, Left and Right move the focus,
    /// Enter and Space press the focused button and Escape cancels.
    #[test]
    fn dlg_02_forget_asks_first_with_cancel_focused() {
        let mut dialog = opened();
        let listed = relays();
        dialog.forget(&listed[0]);
        assert!(inputs(&mut dialog, &[enter()], &listed).is_empty());
        assert_eq!(dialog.form, None, "Enter on Cancel");
        dialog.forget(&listed[0]);
        let (lines, reversed) = rendered(&dialog, &listed, 100, 30);
        let form = boxed(&lines, " Forget the relay ");
        for line in [
            "Forget buildbox?",
            "Its link closes now if one is up, its sessions leave the list,",
            "and linking with it again needs a new PIN.",
            "[ Cancel ] [ Forget ]",
        ] {
            assert!(form.contains(&line.to_owned()), "{line:?} in {form:?}");
        }
        assert!(reversed.ends_with("[ Cancel ]"), "{reversed}");
        for tab in [&b"\t"[..], b"\x1b[Z"] {
            for focused in ["[ Forget ]", "[ Cancel ]"] {
                assert!(inputs(&mut dialog, &[key(tab)], &listed).is_empty());
                let (_, reversed) = rendered(&dialog, &listed, 100, 30);
                assert!(reversed.ends_with(focused), "Tab to {focused}: {reversed}");
            }
        }
        assert!(inputs(&mut dialog, &[key(b" ")], &listed).is_empty());
        assert_eq!(dialog.form, None, "Space on Cancel");
        dialog.forget(&listed[0]);
        assert!(inputs(&mut dialog, &[DOWN], &listed).is_empty());
        assert!(focus(&dialog).0.ends_with("[ Cancel ]"), "Down is no move");
        let moves = [RIGHT, LEFT, DOWN, UP, DOWN, RIGHT, RIGHT, UP, key(b"z")];
        assert!(inputs(&mut dialog, &moves, &listed).is_empty());
        let (_, reversed) = rendered(&dialog, &listed, 100, 30);
        assert!(reversed.ends_with("[ Forget ]"), "{reversed}");
        for press in [enter(), key(b" ")] {
            dialog.forget(&listed[0]);
            let asked = inputs(&mut dialog, &[RIGHT, press], &listed);
            assert_eq!(asked, [Linking::Relay(listed[0].relay, Change::Forget)]);
            assert_eq!(dialog.form, None);
        }
        dialog.forget(&listed[0]);
        dialog.input(&ESCAPE, &listed);
        assert_eq!(dialog.form, None);
        dialog.forget(&listed[0]);
        dialog.heard(&LinkNews::Refused("no".to_owned()));
        assert!(
            matches!(dialog.form, Some(Form::Forget(_))),
            "nothing to say"
        );
    }

    /// Draws the dialog and clicks where `text` starts.
    fn click(dialog: &mut LinksDialog, text: &str) -> Option<Linking> {
        let (lines, _) = rendered(dialog, &relays(), 100, 30);
        let at = cursor_after(&lines, text);
        click_at(dialog, (at.column - 1, at.row))
    }

    fn click_at(dialog: &mut LinksDialog, (column, row): (u16, u16)) -> Option<Linking> {
        let mouse = Mouse {
            code: 0,
            column: column + 1,
            row: row + 1,
            released: false,
        };
        inputs(dialog, &[Routed::Mouse(mouse)], &relays()).pop()
    }

    /// Which button is focused in the form open in `dialog`, and whether a
    /// field shows the cursor.
    fn focus(dialog: &LinksDialog) -> (String, bool) {
        let (buffer, shown) = painted(dialog, &relays(), 100, 30);
        (drawn(&buffer).1, shown.cursor.is_some())
    }

    /// LNK-04 (pure supplement, #1486; links-dialog.md, "Forms"): Tab and
    /// Shift+Tab walk a form's fields, then its buttons, and round; the
    /// cursor shows only in a field. On a button nothing typed or pasted
    /// changes a field; Space or Enter presses it, Cancel asking for
    /// nothing and the last doing what Enter in a field does.
    #[test]
    fn lnk_04_tab_walks_a_forms_fields_then_its_buttons() {
        let listed = relays();
        let typing = || (String::new(), true);
        let on = |button: &str| (button.to_owned(), false);
        let choice = || on("‹ none ›");
        let (pair, save) = ("[ Pair ]", "[ Save ]");
        let new = [typing(), choice(), typing(), on("[ Cancel ]"), on(pair)];
        let again = [typing(), on("[ Cancel ]"), on(pair)];
        let edit = [typing(), typing(), choice(), on("[ Cancel ]"), on(save)];
        let name = [typing(), on("[ Keep name ]")];
        type Opening<'a> = &'a dyn Fn(&mut LinksDialog);
        let forms: [(Opening<'_>, &[(String, bool)]); 4] = [
            (&|dialog| dialog.pair(None), &new),
            (&|dialog| dialog.pair(Some(&listed[2])), &again),
            (&|dialog| drop(dialog.edit(&listed[1])), &edit),
            (
                &|dialog| {
                    dialog.pair(None);
                    dialog.heard(&LinkNews::Paired(paired(false)));
                },
                &name,
            ),
        ];
        for (open, stops) in forms {
            for (on, back) in [(key(b"\t"), key(b"\x1b[Z")), (DOWN, UP)] {
                let mut dialog = opened();
                open(&mut dialog);
                for stop in stops.iter().chain([&stops[0]]) {
                    assert_eq!(&focus(&dialog), stop);
                    dialog.input(&on, &listed);
                }
                dialog.input(&back, &listed);
                for stop in [&stops[0]].into_iter().chain(stops.iter().rev()) {
                    assert_eq!(&focus(&dialog), stop);
                    dialog.input(&back, &listed);
                }
            }
        }

        let mut dialog = opened();
        dialog.edit(&listed[1]);
        let pasted = Routed::Paste(Pasted {
            begin: Begin::Started,
            bytes: b" ".to_vec(),
            ends: true,
        });
        let keys = [
            key(b"2"),
            key(b"\x1b[Z"),
            key(b"x"),
            key(b"\x7f"),
            pasted,
            LEFT,
            LEFT,
            RIGHT,
        ];
        assert!(inputs(&mut dialog, &keys, &listed).is_empty());
        assert_eq!(focus(&dialog), on(save));
        for press in [enter(), key(b" ")] {
            let asked = inputs(&mut dialog, &[press], &listed);
            let change = edits(Some("yak2"), None);
            assert_eq!(asked, [Linking::Relay(listed[1].relay, change)]);
        }
        for press in [enter(), key(b" ")] {
            dialog.edit(&listed[1]);
            let cancel = [key(b"2"), key(b"\x1b[Z"), LEFT, press];
            assert!(inputs(&mut dialog, &cancel, &listed).is_empty());
            assert_eq!(dialog.form, None);
        }
    }

    /// LNK-06 (pure supplement, #1486): a click presses a form's or the
    /// Forget confirmation's button wherever the focus is; beside one it
    /// does nothing, and so it does while a pairing runs. What an earlier
    /// form drew is no button of the next.
    #[test]
    fn lnk_06_a_click_presses_a_forms_button() {
        let listed = relays();
        let mut dialog = opened();
        dialog.edit(&listed[1]);
        dialog.input(&key(b"2"), &listed);
        assert_eq!(click(&mut dialog, "Name "), None);
        assert_eq!(click(&mut dialog, "[ Cancel ] "), None, "between the two");
        assert!(dialog.form.is_some());
        let change = edits(Some("yak2"), None);
        let asked = Some(Linking::Relay(listed[1].relay, change));
        assert_eq!(click(&mut dialog, "[ Save"), asked);
        assert_eq!(click(&mut dialog, "[ Cancel"), None);
        assert_eq!(dialog.form, None);

        dialog.forget(&listed[0]);
        assert_eq!(click(&mut dialog, "[ Cancel"), None);
        assert_eq!(dialog.form, None);
        dialog.forget(&listed[0]);
        let (lines, _) = rendered(&dialog, &listed, 100, 30);
        let at = cursor_after(&lines, "[ Forget");
        let forget = Some(Linking::Relay(listed[0].relay, Change::Forget));
        assert_eq!(click(&mut dialog, "[ Forget"), forget);
        // Asked again, it is no button until a frame has drawn it.
        dialog.forget(&listed[0]);
        assert_eq!(click_at(&mut dialog, (at.column - 1, at.row)), None);
        assert!(dialog.form.is_some());
        dialog.input(&ESCAPE, &listed);

        dialog.pair(None);
        let mut keys = typed("box:7222\t\t12345678");
        assert!(inputs(&mut dialog, &keys, &listed).is_empty());
        assert!(matches!(
            click(&mut dialog, "[ Pair "),
            Some(Linking::Pair { .. })
        ));
        assert!(dialog.pairing());
        assert_eq!(click(&mut dialog, "[ Cancel"), None);
        keys.push(key(b"\t"));
        assert!(inputs(&mut dialog, &keys, &listed).is_empty());
        assert!(dialog.pairing(), "input waits for the pairing");
        dialog.heard(&LinkNews::Paired(paired(false)));
        assert_eq!(click(&mut dialog, "[ Keep name"), Some(rename("buildbox")));
    }

    /// Asks for the relay just paired with to be named `name`.
    fn rename(name: &str) -> Linking {
        Linking::Relay(paired(false).relay, edits(Some(name), None))
    }

    /// An edit of the name and the address alone.
    fn edits(name: Option<&str>, address: Option<&str>) -> Change {
        Change::Edit(Edits {
            name: name.map(str::to_owned),
            address: address.map(str::to_owned),
            transport: None,
        })
    }
}
