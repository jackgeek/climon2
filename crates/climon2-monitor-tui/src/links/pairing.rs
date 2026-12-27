//! The pairing form of the links dialog (#474, items 6, 7 and 10; #2405):
//! what it asks for, what it shows and what it sends the monitor.
use super::{
    Chooser, Field, Form,
    draw::{ADDRESS, PIN, Part, Parts, field, text, unread},
    forms::{Input, NO_ADDRESS, NOT_A_PIN, Step, transport},
};
use crate::buttons::Foot;
use climon2_core::plugin::PluginName;
use climon2_monitor::{Installed, Linking, Pin, RelayView};

/// The pairing form (#474, items 6, 7 and 10; #2405): the relay it pairs
/// with, and the PIN.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Pairing {
    pub(super) with: With,
    pub(super) pin: Field,
    pub(super) foot: Foot,
    pub(super) error: Option<String>,
    /// The pairing it asked for runs.
    pub(super) pairing: bool,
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
    pub(super) fn address(&self) -> &str {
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

    pub(super) fn chooser_mut(&mut self) -> Option<&mut Chooser> {
        match self {
            Self::New { transport, .. } => Some(transport),
            Self::Again { .. } => None,
        }
    }

    pub(super) fn chooser(&self) -> Option<&Chooser> {
        match self {
            Self::New { transport, .. } => Some(transport),
            Self::Again { .. } => None,
        }
    }
}

impl Pairing {
    /// Pairing with a new relay: the address first, and no transport of
    /// those `installed` chosen.
    pub(super) fn new(installed: Option<&Installed>) -> Self {
        let with = With::New {
            address: Field::default(),
            transport: Chooser::on(None, installed),
        };
        Self::with(with, 3)
    }

    /// Pairing again with `relay`.
    pub(super) fn again(relay: &RelayView) -> Self {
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

    pub(super) fn fields(&mut self) -> Vec<Input<'_>> {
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
    pub(super) fn submit(mut self) -> Step {
        let asked = self.asked();
        self.error = asked.as_ref().err().cloned();
        self.pairing = asked.is_ok();
        (Some(Form::Pair(self)), asked.ok())
    }

    /// The heading the pairing form starts with.
    pub(super) fn title(&self) -> &'static str {
        match self.with {
            With::New { .. } => "Pair with a relay",
            With::Again { .. } => "Pair again",
        }
    }

    pub(super) fn parts(&self) -> Parts<'_> {
        let at = self.foot.field();
        let mut parts = self.with.parts(at);
        // The PIN is the last field, or the only one.
        let last = at == Some([0, 2][usize::from(self.with.chooser().is_some())]);
        parts.push(field(("PIN", PIN), &self.pin, last));
        let pairing = format!("Pairing with the relay at {}...", self.with.address());
        let said = self.error.clone().map(Part::Message);
        let said = said.or(self.pairing.then(|| text(pairing)));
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

#[cfg(test)]
mod tests {
    use super::super::{Form, tests::*};

    /// PAIR-09 (pure supplement; links-dialog.md, "The dialog"): a name or
    /// an address too long for a form's line is cut with `…` where a line
    /// quotes it, on that one line. Why a pairing failed is given whole, on
    /// as many rows as it takes.
    #[test]
    fn a_form_cuts_what_a_line_quotes_and_gives_a_failure_whole() {
        let listed = relays();
        let long = "n".repeat(200);
        let quoting = |form: Form, start: &str| {
            let mut dialog = opened();
            dialog.form = Some(form);
            let lines = inside(&rendered(&dialog, &listed, 100, 30).0);
            let from = lines.iter().position(|line| line.starts_with(start));
            let from = from.unwrap_or_else(|| panic!("no {start} in {lines:#?}"));
            let said = lines[from..].iter().take_while(|line| !line.is_empty());
            said.cloned().collect::<Vec<_>>()
        };

        let mut dialog = opened();
        dialog.edit(&listed[0]);
        let taken = format!("another relay is already named {long}");
        let edit = dialog.form.take().unwrap().refused(&taken);
        let said = quoting(edit, "another relay");
        assert_eq!(said.len(), 1, "{said:#?}");
        assert!(said[0].ends_with("n…"), "{said:#?}");

        dialog.pair(None);
        let mut keys = typed(&format!("{long}:7222\t\t12345678"));
        keys.push(enter());
        assert_eq!(inputs(&mut dialog, &keys, &listed).len(), 1);
        let pairing = dialog.form.take().unwrap();
        let failed = format!("could not reach the relay at {long}: it refused");
        for (form, start, rows) in [
            (pairing, "Pairing with", 1),
            (
                Form::Pair(super::Pairing::new(None)).refused(&failed),
                "could not",
                4,
            ),
        ] {
            let said = quoting(form, start);
            assert_eq!(said.len(), rows, "{said:#?}");
            assert_eq!(said[0].ends_with("n…"), rows == 1, "{said:#?}");
            assert_eq!(said.concat().ends_with("it refused"), rows > 1, "{said:#?}");
        }
    }
}
