//! The links dialog's forms (#474, items 6 to 13): pairing, naming a relay
//! just paired with, editing a relay's name and address, and the forget
//! confirmation. Each takes keys and says what to ask the monitor for; a
//! form whose change is under way stays open until the monitor says what
//! it came to.
use super::{Field, Press};
use climon2_monitor::{Change, Linking, Paired, Pin, PublicKey, RelayView};

/// Why a PIN was not taken: as `c2 monitor pair` says it, before anything
/// is dialled (CM11).
pub(crate) const NOT_A_PIN: &str = "a PIN is 8 digits; hyphens and spaces are ignored";
/// Why a pairing with no address was not started.
pub(crate) const NO_ADDRESS: &str = "type the address that reaches the relay";

/// The form open over the table.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Form {
    Pair(Pairing),
    Naming(Naming),
    Edit(Editing),
    Forget(Forgetting),
}

/// What a key leaves of a form, and what it asks the monitor for.
type Step = (Option<Form>, Option<Linking>);

impl Form {
    /// A key in the form.
    pub(crate) fn press(self, press: Press<'_>) -> Step {
        match self {
            Self::Pair(pairing) => pairing.press(press),
            Self::Naming(naming) => naming.press(press),
            Self::Edit(editing) => editing.press(press),
            Self::Forget(forgetting) => {
                let (form, asked) = forgetting.press(press);
                (form.map(Self::Forget), asked)
            }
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
    if let Press::Text(text) = press {
        return field.typed(text);
    }
    if let Some((_, edit)) = EDITS.iter().find(|(each, _)| *each == press) {
        edit(field);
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

/// Where the forget confirmation's focus is after `press`, from whether
/// Forget had it: Tab and Shift+Tab move it either way, Right to Forget
/// and Left back.
fn focused(press: Press<'_>, confirming: bool) -> bool {
    match press {
        Press::Tab | Press::BackTab => !confirming,
        Press::Left | Press::Right => press == Press::Right,
        _ => confirming,
    }
}

/// Whether `press` moves the focus between two fields.
fn moves(press: Press<'_>) -> bool {
    matches!(press, Press::Tab | Press::BackTab | Press::Up | Press::Down)
}

/// The pairing form: the address and the PIN, or only the PIN to pair
/// again with a remembered relay at its address (#474, items 6, 7 and 10).
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Pairing {
    /// The remembered relay paired with again, by name; none for a new one.
    pub(crate) again: Option<String>,
    pub(crate) address: Field,
    pub(crate) pin: Field,
    /// The PIN field has the focus.
    pub(crate) on_pin: bool,
    pub(crate) error: Option<String>,
    /// The pairing it asked for runs.
    pub(crate) pairing: bool,
}

impl Pairing {
    /// Pairing with a new relay: the address first.
    pub(crate) fn new() -> Self {
        Self {
            again: None,
            address: Field::default(),
            pin: Field::masked(),
            on_pin: false,
            error: None,
            pairing: false,
        }
    }

    /// Pairing again with `relay`, at its remembered address: the PIN
    /// only.
    pub(crate) fn again(relay: &RelayView) -> Self {
        Self {
            again: Some(relay.name.clone()),
            address: Field::holding(&relay.address),
            on_pin: true,
            ..Self::new()
        }
    }

    /// A key: while the pairing it asked for runs, keys wait.
    fn press(self, press: Press<'_>) -> Step {
        if self.pairing {
            return (Some(Form::Pair(self)), None);
        }
        self.typed(press)
    }

    fn typed(mut self, press: Press<'_>) -> Step {
        match press {
            Press::Cancel => (None, None),
            Press::Enter => self.submit(),
            press => {
                self.keyed(press);
                (Some(Form::Pair(self)), None)
            }
        }
    }

    /// A key that moves the focus, which pairing again keeps on the PIN,
    /// or edits the field that has it.
    fn keyed(&mut self, press: Press<'_>) {
        if moves(press) {
            self.on_pin = self.again.is_some() || !self.on_pin;
        } else {
            type_in(self.focused(), press);
        }
    }

    fn focused(&mut self) -> &mut Field {
        if self.on_pin {
            &mut self.pin
        } else {
            &mut self.address
        }
    }

    /// Enter: pairs, once the PIN is 8 digits and there is an address;
    /// otherwise says which is wrong, and dials nothing.
    fn submit(mut self) -> Step {
        let address = self.address.text().trim().to_owned();
        let pin = Pin::parse(self.pin.text());
        let (error, asked) = match (address.is_empty(), pin) {
            (true, _) => (Some(NO_ADDRESS), None),
            (false, None) => (Some(NOT_A_PIN), None),
            (false, Some(pin)) => (None, Some(Linking::Pair { address, pin })),
        };
        self.error = error.map(str::to_owned);
        self.pairing = asked.is_some();
        (Some(Form::Pair(self)), asked)
    }
}

/// Naming a relay just paired with (#474, items 8 and 9): its suggested
/// name and fingerprint, to compare with the relay's screen, and a name
/// field filled with the suggested name. Enter keeps the name typed, and
/// Escape the one it is remembered by.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Naming {
    pub(crate) paired: Paired,
    pub(crate) name: Field,
    pub(crate) error: Option<String>,
}

impl Naming {
    pub(crate) fn new(paired: &Paired) -> Self {
        Self {
            name: Field::holding(&paired.suggested),
            paired: paired.clone(),
            error: None,
        }
    }

    fn press(mut self, press: Press<'_>) -> Step {
        match press {
            Press::Cancel => return (None, None),
            Press::Enter => return self.submit(),
            press => type_in(&mut self.name, press),
        }
        (Some(Form::Naming(self)), None)
    }

    /// Enter: the name it is remembered by is kept; another is asked for.
    fn submit(self) -> Step {
        let name = self.name.text().trim().to_owned();
        if name == self.paired.name {
            return (None, None);
        }
        let asked = Linking::Relay(
            self.paired.relay,
            Change::Edit {
                name: Some(name),
                address: None,
            },
        );
        (Some(Form::Naming(self)), Some(asked))
    }
}

/// Editing a relay's name and address in one form, with no PIN (#474,
/// item 11). It writes only the fields its user changed (spec #705, M1):
/// a form left open does not undo what another monitor of the home
/// changed meanwhile.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Editing {
    pub(crate) relay: PublicKey,
    pub(crate) name: Field,
    pub(crate) address: Field,
    /// The name and the address the form opened with.
    opened: (String, String),
    /// The address field has the focus.
    pub(crate) on_address: bool,
    pub(crate) error: Option<String>,
}

impl Editing {
    pub(crate) fn new(relay: &RelayView) -> Self {
        Self {
            relay: relay.relay,
            name: Field::holding(&relay.name),
            address: Field::holding(&relay.address),
            opened: (relay.name.clone(), relay.address.clone()),
            on_address: false,
            error: None,
        }
    }

    fn press(mut self, press: Press<'_>) -> Step {
        match press {
            Press::Cancel => (None, None),
            Press::Enter => self.submit(),
            press => {
                self.keyed(press);
                (Some(Form::Edit(self)), None)
            }
        }
    }

    /// A key that moves the focus, or edits the field that has it.
    fn keyed(&mut self, press: Press<'_>) {
        if moves(press) {
            self.on_address = !self.on_address;
        } else {
            type_in(self.focused(), press);
        }
    }

    fn focused(&mut self) -> &mut Field {
        if self.on_address {
            &mut self.address
        } else {
            &mut self.name
        }
    }

    /// Enter: each field its user changed is asked for, and no other; a
    /// form with nothing changed closes, asking for nothing.
    fn submit(self) -> Step {
        let name = changed(&self.name, &self.opened.0);
        let address = changed(&self.address, &self.opened.1);
        if name.is_none() && address.is_none() {
            return (None, None);
        }
        let asked = Linking::Relay(self.relay, Change::Edit { name, address });
        (Some(Form::Edit(self)), Some(asked))
    }
}

/// What `field` holds, if it is not what it `opened` with.
fn changed(field: &Field, opened: &str) -> Option<String> {
    (field.text() != opened).then(|| field.text().to_owned())
}

/// The forget confirmation (#474, item 13): Cancel first with the focus,
/// then Forget. Tab, Left and Right move the focus, Enter activates it and
/// Escape cancels.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Forgetting {
    pub(crate) relay: PublicKey,
    pub(crate) name: String,
    /// Forget has the focus; Cancel has it at first.
    pub(crate) confirming: bool,
}

impl Forgetting {
    pub(crate) fn new(relay: &RelayView) -> Self {
        Self {
            relay: relay.relay,
            name: relay.name.clone(),
            confirming: false,
        }
    }

    fn press(mut self, press: Press<'_>) -> (Option<Self>, Option<Linking>) {
        match press {
            Press::Cancel => (None, None),
            Press::Enter => (
                None,
                self.confirming
                    .then_some(Linking::Relay(self.relay, Change::Forget)),
            ),
            press => {
                self.confirming = focused(press, self.confirming);
                (Some(self), None)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::*;
    use crate::paint::HostCursor;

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
    use climon2_monitor::Pin;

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
        ];
        for press in presses {
            super::type_in(&mut field, press);
        }
        assert_eq!((field.text(), field.cursor()), ("<bo>", 4));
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
        let mut keys = vec![pasted, key(b"\x7f"), key(b"\t")];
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
        assert!(form.contains(&"PIN     •••••••••".to_owned()), "{form:?}");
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
            "Paired. The relay suggests the name buildbox.".to_owned(),
            format!("Its key fingerprint is {print}:"),
            "Name    buildbox".to_owned(),
            "Enter Keep this name  Esc Keep buildbox-2".to_owned(),
        ] {
            assert!(form.contains(&line), "{line:?} in {form:?}");
        }
        assert_eq!(
            painted(&dialog, &listed, 100, 30).1.cursor,
            Some(cursor_after(&lines, "Name    buildbox")),
            "the name has the focus"
        );
        let rename = |name: &str| {
            Linking::Relay(
                paired(false).relay,
                Change::Edit {
                    name: Some(name.to_owned()),
                    address: None,
                },
            )
        };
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
        let mut keys = vec![key(b"\t")];
        keys.extend(typed("8765-4321"));
        keys.push(enter());
        let asked = inputs(&mut dialog, &keys, &listed);
        let again = Linking::Pair {
            address: "10.0.0.3:7222".to_owned(),
            pin: Pin::parse("87654321").unwrap(),
        };
        assert_eq!(asked, [again]);
        let (lines, _) = rendered(&dialog, &listed, 100, 30);
        let form = in_form(&lines, "Pair again");
        assert!(
            form.contains(&"Pair again with pi at 10.0.0.3:7222".to_owned()),
            "{form:?}"
        );
        assert!(form.contains(&"Pairing with the relay at 10.0.0.3:7222...".to_owned()));
        assert!(
            form.contains(&"Enter Pair  Esc Cancel".to_owned()),
            "{form:?}"
        );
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
        let edit = Linking::Relay(
            listed[1].relay,
            Change::Edit {
                name: Some("yak2!".to_owned()),
                address: Some("10.0.0.2:7223".to_owned()),
            },
        );
        assert_eq!(asked, [edit]);
        dialog.heard(&LinkNews::Refused(
            "another relay is already named yak2!".to_owned(),
        ));
        let (lines, _) = rendered(&dialog, &listed, 100, 30);
        let form = in_form(&lines, "Edit the relay");
        for line in [
            "Name    yak2!",
            "Address 10.0.0.2:7223",
            "another relay is already named yak2!",
            "Enter Save  Tab Next field  Esc Cancel",
        ] {
            assert!(form.contains(&line.to_owned()), "{line:?} in {form:?}");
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
            let (name, address) = (name.map(str::to_owned), address.map(str::to_owned));
            vec![Linking::Relay(
                listed[1].relay,
                Change::Edit { name, address },
            )]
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

    /// DLG-02 (#474, item 13): Del asks to forget the highlighted relay,
    /// Cancel focused, saying what forgetting does; Tab, Left and Right move
    /// the focus, Enter acts on it and Escape cancels.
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
            "[ Cancel ]  [ Forget ]",
        ] {
            assert!(form.contains(&line.to_owned()), "{line:?} in {form:?}");
        }
        assert!(reversed.ends_with("[ Cancel ]"), "{reversed}");
        for focused in ["[ Forget ]", "[ Cancel ]"] {
            assert!(inputs(&mut dialog, &[key(b"\t")], &listed).is_empty());
            let (_, reversed) = rendered(&dialog, &listed, 100, 30);
            assert!(reversed.ends_with(focused), "Tab to {focused}: {reversed}");
        }
        let moves = [RIGHT, LEFT, RIGHT, RIGHT, key(b"z")];
        assert!(inputs(&mut dialog, &moves, &listed).is_empty());
        let (_, reversed) = rendered(&dialog, &listed, 100, 30);
        assert!(reversed.ends_with("[ Forget ]"), "{reversed}");
        let asked = inputs(&mut dialog, &[enter()], &listed);
        assert_eq!(asked, [Linking::Relay(listed[0].relay, Change::Forget)]);
        assert_eq!(dialog.form, None);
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
}
