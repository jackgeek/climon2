//! The links dialog's input and its relay commands (LNK-03): a relay
//! command's key runs it on the table, and each runs on the relay the
//! dialog highlights.

use super::*;

impl Interface {
    /// Input for the open links dialog: on its table a relay command's key
    /// runs it, without the prefix, if it applies (LNK-03); anything else
    /// goes to the dialog, what it asks for the library does, and the
    /// dialog hears what that came to.
    pub(super) fn links_input(&mut self, input: &Routed) -> Option<Ending> {
        if let Some(command) = self.relay_command(input) {
            return self.command(command);
        }
        let relays = self.monitor.relays();
        if let Some(linking) = self.device.links.input(input, &relays) {
            self.ask(library::Action::Link(linking));
        }
        None
    }

    /// The relay command whose key `input` is, while the links dialog shows
    /// its table.
    fn relay_command(&self, input: &Routed) -> Option<Command> {
        let Routed::Key(key) = input else {
            return None;
        };
        let key = keys::decode(key).filter(|_| self.device.links.on_table())?;
        self.keymap.local(Scope::LinksDialog, key)
    }

    /// A relay command run on `context`'s relay, as the links dialog's key
    /// or the palette opened over it ran it: pair, edit and forget open
    /// their form, and disconnect and reconnect act at once.
    pub(super) fn relay(&mut self, command: ConsumerCommand, context: &Context) {
        let key = context.relay.map(|relay| relay.relay);
        let relays = self.monitor.relays();
        let relay = relays.iter().find(|relay| Some(relay.relay) == key);
        let links = &mut self.device.links;
        let change = match (command, relay) {
            (ConsumerCommand::Pair, relay) => return links.pair(relay),
            (ConsumerCommand::Edit, Some(relay)) => return links.edit(relay),
            (ConsumerCommand::Forget, Some(relay)) => return links.forget(relay),
            (ConsumerCommand::Disconnect, Some(_)) => library::Change::Disconnect,
            (ConsumerCommand::Reconnect, Some(_)) => library::Change::Reconnect,
            _ => return,
        };
        let linking = library::Linking::Relay(key.expect("a relay was found"), change);
        self.ask(library::Action::Link(linking));
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{Runtime, Stopping, started};
    use super::{Command, ConsumerCommand, Interface};

    /// LNK-03 (Monitor supplement): the relay commands are unavailable
    /// outside the links dialog, with why, and their keys there reach
    /// nothing; in it Pair relay's key opens its form without the prefix,
    /// as the palette opened over it does, and a relay command that does
    /// not apply, with no relay remembered, does nothing by key or from
    /// the palette.
    #[test]
    fn lnk_03_relay_commands_run_in_the_dialog_by_key_and_from_the_palette() {
        use climon2_monitor::command::Modal;
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(started(&home), runtime);
        let interface = &mut stopping.0;
        let pair = Command::Consumer(ConsumerCommand::Pair);
        let refused = interface.monitor.available(pair, &interface.now());
        assert_eq!(
            refused.unwrap_err().to_string(),
            "Open the links dialog first"
        );
        interface.input(b"p\x1b[3~").unwrap();
        assert!(!interface.device.links.is_open());
        interface.input(b"\x1dl").unwrap();
        let modal = |interface: &Interface| interface.device.context().modal;
        assert_eq!(modal(interface), Some(Modal::LinksDialog));
        interface.input(b"de\x1b[3~").unwrap();
        assert!(interface.device.links.on_table(), "nothing applies");
        interface.input(b"p").unwrap();
        assert!(!interface.device.links.on_table(), "the pair form");
        interface.input(b"\x1b\x1b[I").unwrap();
        assert!(interface.device.links.on_table());
        interface.input(b"\x10edit relay\r").unwrap();
        assert_eq!(
            modal(interface),
            Some(Modal::Palette),
            "Edit does not apply"
        );
        interface.input(b"\x1b\x1b[I\x10pair relay\r").unwrap();
        assert_eq!(modal(interface), Some(Modal::LinksDialog));
        assert!(!interface.device.links.on_table(), "the pair form");
        interface.collected();
        interface.show().unwrap();
    }
}
