//! The links dialog's input and its relay commands (LNK-03): a relay
//! command's key runs it on the table, and each runs on the relay the
//! dialog highlights. What that relay's transport plugin asks opens only so
//! (#2406), and its user's reply goes to that plugin alone.

use super::*;
use crate::links::{Asks, Did, Waiting};
use selection::Copy;

/// The command that opens what a transport plugin asks.
const ANSWER: Command = Command::Consumer(ConsumerCommand::Answer);

impl Interface {
    /// Input for the open links dialog: on its table a relay command's key
    /// runs it, without the prefix, if it applies (LNK-03); anything else
    /// goes to the dialog, what it asks for the library does, and the
    /// dialog hears what that came to. An open prompt's box takes it all,
    /// and a pairing that runs only what [`Self::pairing_input`] does.
    pub(super) fn links_input(&mut self, input: &Routed) -> Option<Ending> {
        if self.device.links.answering() {
            self.prompt_input(input);
            return None;
        }
        if self.device.links.pairing() {
            self.pairing_input(input);
            return None;
        }
        if let Some(command) = self.relay_command(input) {
            return self.command(command);
        }
        let relays = self.monitor.relays();
        let asked = self.device.links.input(input, &relays);
        self.linked(asked);
        None
    }

    /// Does what the links dialog asks for, if anything.
    fn linked(&mut self, asked: Option<Asks>) {
        match asked {
            Some(Asks::Link(linking)) => self.ask(library::Action::Link(linking)),
            Some(Asks::Prompt(relay)) => self.device.links.answer(self.monitor.prompt(&relay)),
            None => {}
        }
    }

    /// Input while a pairing runs (#2405). It waits, but while the pairing
    /// waits on what its transport plugin asks, Answer transport prompt's
    /// key or a click on the line that names it opens that, and Escape
    /// gives the pairing up.
    fn pairing_input(&mut self, input: &Routed) {
        let answers = self.dialogs_command(input) == Some(ANSWER);
        match self.device.links.waiting(input, answers) {
            Some(Waiting::Answer) => self.device.links.answer(self.monitor.pairing_prompt()),
            Some(Waiting::GiveUp) if self.monitor.give_up_pairing() => {
                self.device.links.given_up();
            }
            _ => {}
        }
    }

    /// Input for the open box of a transport plugin's prompt. One whose
    /// prompt has just gone takes none, until a frame has shown that.
    fn prompt_input(&mut self, input: &Routed) {
        self.follow_prompt();
        match self.device.links.prompted(input) {
            Some(Did::Reply(to, reply)) => self.monitor.answer_prompt(to, reply),
            Some(Did::Copy(address)) => self.finish(Some(Copy::Text(address))),
            None => {}
        }
    }

    /// The open box of a transport plugin's prompt learns whether that
    /// prompt still waits.
    pub(super) fn follow_prompt(&mut self) {
        let monitor = &self.monitor;
        let waits = |number| monitor.prompt_waits(number);
        self.device.links.follow_prompt(waits);
    }

    /// The links dialog learns which transport plugins there are, which are
    /// looked for when it wants them, and what the plugin of the pairing
    /// under way asks (#2405).
    pub(super) fn follow_plugins(&mut self) {
        let links = &mut self.device.links;
        links.pairing_asks(self.monitor.pairing_prompt().as_ref());
        if links.finds() {
            self.monitor.find_plugins();
        }
        if let Some(installed) = self.monitor.installed() {
            links.installed(installed);
        }
    }

    /// The relay command whose key `input` is, while the links dialog shows
    /// its table.
    pub(super) fn relay_command(&self, input: &Routed) -> Option<Command> {
        let command = self.dialogs_command(input);
        command.filter(|_| self.device.links.on_table())
    }

    /// The relay command that has the key `input`.
    fn dialogs_command(&self, input: &Routed) -> Option<Command> {
        let Routed::Key(key) = input else {
            return None;
        };
        self.keymap.local(Scope::LinksDialog, keys::decode(key)?)
    }

    /// A relay command run on `context`'s relay, as the links dialog's key
    /// or the palette opened over it ran it: pair, edit and forget open
    /// their form, answer opens its plugin's prompt, and disconnect and
    /// reconnect act at once. Chosen in the
    /// palette while the dialog is closed, it opens the dialog and runs on
    /// no relay (#1502).
    pub(super) fn relay(&mut self, command: ConsumerCommand, context: &Context) {
        let key = context.relay.map(|relay| relay.relay);
        let relays = self.monitor.relays();
        if !self.device.links.is_open() {
            return self.device.links.open_on(command, &relays);
        }
        let relay = relays.iter().find(|relay| Some(relay.relay) == key);
        let asked = self.device.links.run(command, relay);
        self.linked(asked);
    }
}

#[cfg(all(test, unix))]
#[path = "relays.unix.tests.rs"]
mod unix_tests;

#[cfg(test)]
mod tests {
    use super::super::Event;
    use super::super::tests::{Runtime, Stopping, started};
    use super::{Command, ConsumerCommand, Interface};

    /// LNK-03 (Monitor supplement): the relay commands' keys reach nothing
    /// outside the links dialog, though the palette can run them there
    /// (#1502); in it Pair relay's key opens its form without the prefix,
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
        assert_eq!(interface.monitor.available(pair, &interface.now()), Ok(()));
        interface.input(b"p\x1b[3~").unwrap();
        assert!(!interface.device.links.is_open());
        interface.input(b"\x0c").unwrap();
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

    /// LNK-03 and KEY-05 (Monitor supplement, #1487, #1498): saved keys
    /// give Pair relay the key that opens the dialog, and Monitor links
    /// keeps it: the key opens the dialog, in it runs Pair relay, whose
    /// button names it, and in the form neither.
    #[test]
    fn lnk_03_a_relay_command_shares_the_key_that_opens_the_dialog() {
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let bindings = "version = 1\n[bindings]\n\"links.pair\" = \"Ctrl+L\"\n";
        std::fs::write(home.join("keybindings.toml"), bindings).unwrap();
        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(started(&home), runtime);
        let interface = &mut stopping.0;
        interface.input(b"\x0c").unwrap();
        assert!(interface.device.links.on_table(), "Monitor links");
        interface.input(b"p").unwrap();
        assert!(interface.device.links.on_table(), "no longer its key");
        interface.input(b"\x0c").unwrap();
        let on_form = |interface: &Interface| {
            let links = &interface.device.links;
            links.is_open() && !links.on_table()
        };
        assert!(on_form(interface), "Pair relay");
        interface.input(b"\x0c").unwrap();
        assert!(on_form(interface));
        interface.collected();
        interface.show().unwrap();
    }

    /// A relay record as the store holds it, with the key `byte`,
    /// disconnected by its user or forgotten by the relay: neither is ever
    /// dialled.
    pub(super) fn record(byte: u8, name: &str, disconnected: bool) -> serde_json::Value {
        let key = format!("{byte:02x}").repeat(32);
        serde_json::json!({
            "name": name,
            "address": "127.0.0.1:9",
            "relay_public_key": key,
            "public_key": key,
            "private_key": key,
            "paired_at": 1,
            "last_linked_at": null,
            "disconnected": disconnected,
            "forgotten_by_relay": !disconnected,
        })
    }

    /// LNK-03 and LNK-06 (Monitor supplement, #1489): another monitor of the
    /// home forgets the highlighted relay, and the highlight falls to the
    /// first. A relay command's key typed before a frame has shown that acts
    /// on no relay; after the frame it acts on the relay highlighted there.
    #[test]
    fn lnk_03_a_relay_commands_key_waits_for_the_relay_to_be_seen() {
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        remember(
            &home,
            &[record(1, "first", true), record(2, "second", true)],
        );
        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(started(&home), runtime);
        let interface = &mut stopping.0;
        let show = |interface: &mut Interface| {
            // The host has taken what was queued, so a frame is drawn.
            interface.output = crate::host::Output::default();
            interface.show().unwrap();
        };
        let asked = |interface: &mut Interface| {
            interface.input(b"e").unwrap();
            interface.input(b"\x1b[3~").unwrap();
            !interface.device.links.on_table()
        };
        interface.input(b"\x0c").unwrap();
        assert!(!asked(interface), "no frame has shown the dialog");
        show(interface);
        interface.input(b"\x1b[B").unwrap();
        assert!(asked(interface), "the user moved to it");
        interface.input(b"\x1b\x1b[I").unwrap();
        assert!(interface.device.links.on_table());
        show(interface);

        let layout = climon2_core::layout::HomeLayout::at(&home).unwrap();
        climon2_monitor::links::forget(&layout, "second").unwrap();
        crate::give_up::wait_for("the relay forgotten elsewhere", || {
            let events = interface.monitor.step(&super::System, &interface.device);
            interface.deliver(events);
            (interface.monitor.relays().len() == 1).then_some(())
        });
        assert!(!asked(interface), "the first relay was not seen");
        show(interface);
        assert!(asked(interface), "now it was");
        interface.input(b"\x1b\x1b[I").unwrap();
        interface.collected();
        interface.show().unwrap();
    }

    /// LNK-03 and KEY-07 (Monitor supplement, #1502): chosen in the palette
    /// while the links dialog is closed, Pair relay opens it on its form,
    /// and Forget relay opens it with the focus on its button. Nothing is
    /// pressed until a frame has shown the dialog; then Down chooses the
    /// relay and Enter asks first, on Cancel, so a second Enter forgets
    /// nothing. Over the open dialog the palette's Reconnect relay acts at
    /// once on the highlighted relay, as before.
    #[test]
    fn lnk_03_a_relay_command_chosen_in_the_palette_opens_the_dialog() {
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        remember(
            &home,
            &[record(1, "first", true), record(2, "second", true)],
        );
        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(started(&home), runtime);
        let interface = &mut stopping.0;
        let show = |interface: &mut Interface| {
            // The host has taken what was queued, so a frame is drawn.
            interface.output = crate::host::Output::default();
            interface.show().unwrap();
        };
        let on_form = |interface: &Interface| {
            let links = &interface.device.links;
            links.is_open() && !links.on_table()
        };
        interface.input(b"\x10pair relay\r").unwrap();
        assert!(on_form(interface), "the pair form");
        interface.input(b"\x1b\x1b[I").unwrap();
        assert!(interface.device.links.on_table());
        interface.input(b"\x1b\x1b[I").unwrap();
        assert!(!interface.device.links.is_open());

        interface.input(b"\x10forget relay\r").unwrap();
        assert!(interface.device.links.on_table(), "it only opens");
        interface.input(b"\r").unwrap();
        interface.input(b"\x1b[B").unwrap();
        interface.input(b" ").unwrap();
        assert!(interface.device.links.on_table(), "no frame has shown it");
        show(interface);
        interface.input(b"\r").unwrap();
        assert!(on_form(interface), "Forget asks first");
        interface.input(b"\r").unwrap();
        assert!(interface.device.links.on_table(), "it opened on Cancel");
        let names = |interface: &Interface| {
            let relays = interface.monitor.relays();
            relays
                .into_iter()
                .map(|relay| relay.name)
                .collect::<Vec<_>>()
        };
        assert_eq!(names(interface), ["first", "second"]);

        show(interface);
        interface.input(b"\x10reconnect relay\r").unwrap();
        crate::give_up::wait_for("the highlighted relay reconnected", || {
            let events = interface.monitor.step(&super::System, &interface.device);
            interface.deliver(events);
            let store = std::fs::read(home.join("links/relays.json")).unwrap();
            let store: serde_json::Value = serde_json::from_slice(&store).unwrap();
            let kept = |at: usize| store["relays"][at]["disconnected"] == true;
            (kept(0) && !kept(1)).then_some(())
        });
        interface.collected();
        interface.show().unwrap();
    }

    /// The pairing store of `home` holding `relays`.
    pub(super) fn remember(home: &std::path::Path, relays: &[serde_json::Value]) {
        use climon2_platform::private::{create_private_file, private_directory};
        use std::io::Write;
        private_directory(&home.join("links")).unwrap();
        let store = serde_json::json!({ "version": 1, "relays": relays });
        let mut file = create_private_file(&home.join("links/relays.json")).unwrap();
        file.write_all(store.to_string().as_bytes()).unwrap();
    }

    /// LNK-07 (Monitor supplement): from a home's own pairing store, the
    /// library gives a reason for both a relay its user disconnected and
    /// one that forgot this home; the links slot draws the mark of the
    /// second alone in the Link lost colour. With no session selected no
    /// mark is filled and no name follows.
    #[test]
    fn lnk_07_a_relay_its_user_disconnected_is_not_drawn_as_down() {
        use climon2_vt::view::{Ansi, Colour, Content, Screen};
        use climon2_vt::{Geometry, Limits, Model, Parser};
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        remember(
            &home,
            &[record(1, "gone", true), record(2, "forgot", false)],
        );
        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(started(&home), runtime);
        let interface = &mut stopping.0;
        let listed = interface.monitor.relays();
        let reasons: Vec<_> = listed.iter().map(|relay| relay.down.is_some()).collect();
        assert_eq!(reasons, [true, true]);
        interface.device.colours = crate::theme::Colours::new(None);
        // The host has taken what start-up queued, so a frame is drawn.
        interface.output = crate::host::Output::default();
        // Wide enough for anything that would follow the marks.
        let wide = climon2_core::protocol::TerminalSize {
            cols: 100,
            rows: 12,
        };
        interface.handle(Event::Resize(wide)).unwrap();
        assert!(interface.hand_on().unwrap());
        // What a terminal shows once it has taken the frame.
        let limits = Limits {
            bytes: 64 << 20,
            history_rows: 0,
        };
        let mut host = Model::new(Geometry::for_host(100, 12).unwrap(), limits).unwrap();
        let frame = interface.output.pending();
        host.feed(&mut Parser::new(), frame).unwrap();
        let view = host.view();
        let (Screen::Normal { rows, .. } | Screen::Alternate { rows }) = view.screen();
        let band: Vec<_> = (rows.get(0).unwrap().cells())
            .map(|cell| match cell.content {
                Content::Narrow(glyph) => (glyph.character, cell.foreground),
                _ => ('?', cell.foreground),
            })
            .collect();
        let marks = band.iter().position(|(glyph, _)| *glyph == '○').unwrap();
        let up = ('○', Colour::Default);
        let lost = ('○', Colour::Ansi(Ansi::Red));
        assert_eq!(
            band[marks - 1..marks + 4],
            [(' ', Colour::Default), up, up, lost, (' ', Colour::Default)]
        );
    }
}
