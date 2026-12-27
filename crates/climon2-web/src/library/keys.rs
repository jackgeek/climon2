//! The keys of the commands and which commands can run, as web views are
//! told of them (#1391; web view protocol, `bindings` and `availability`).
//! The monitor library decides both. The page of a web view decides what a
//! key press does with them, by the library's own rules.
//!
//! - The keys are those of the command table, with the user's saved key
//!   bindings file over them. The file is read once, when the web monitor
//!   starts, and never refuses a start: what is wrong in it is ignored and
//!   said once.
//! - A web view changes them, and every web view is told the change at
//!   once. The library checks each key and saves the change.
//! - What can run is judged for each web view and the session that it
//!   selected. What else decides it, such as an open panel, is the page's
//!   to know.
//! - Two commands of the library's never run in a web view. They are told
//!   as unavailable, with why, whatever is selected.
use super::{library, saved};
use crate::{
    asked::{Answer, Code, Refusal},
    board, records,
};
use climon2_core::{config::web::WebConfig, layout::HomeLayout};
use climon2_monitor::command::{
    Bindings, Command, ConsumerCommand, Context, Key, Mark, Scope, Unavailable, marks,
};
use climon2_platform::patience::Patience;
use serde_json::{Value, json};
use std::io;

/// The most bytes of what is said of the file, as JSON: it may quote an
/// entry. It is cut as every text for a browser is.
const NOTICE_MOST: usize = 300;

/// The commands that no web view runs, and why.
const NEVER: [(Command, &str); 2] = [
    (
        Command::Consumer(ConsumerCommand::Exit),
        "Close the page to leave: the web monitor goes on",
    ),
    (
        Command::Consumer(ConsumerCommand::Chrome),
        "The web view has no chrome to turn off",
    ),
];

/// The keys of every command, as web views are told them and change them.
#[derive(Debug)]
pub(crate) struct Keys {
    bindings: Bindings,
    take_control: Key,
    /// What is wrong in the file, while that is so.
    problem: Option<String>,
    message: String,
}

impl Keys {
    /// The keys that `config` and the saved key bindings file of `home`
    /// give.
    pub(crate) fn read(home: &HomeLayout, config: &WebConfig) -> Self {
        let opened = saved::open(home.keybindings(), &mut Patience::default());
        let monitor = config.monitor();
        let take = monitor.take_control_key();
        let (bindings, problem) = Bindings::load(opened, monitor.escape_prefix(), take);
        let problem = problem.map(|problem: String| board::within(&problem, NOTICE_MOST));
        let mut keys = Self {
            bindings,
            take_control: take.key(),
            problem,
            message: String::new(),
        };
        keys.message = keys.written();
        keys
    }

    /// The `bindings` message.
    pub(crate) fn message(&self) -> &str {
        &self.message
    }

    /// The first problem of the saved key bindings file, if it had one that
    /// no change has mended.
    pub(crate) fn problem(&self) -> Option<&str> {
        self.problem.as_deref()
    }

    /// Gives the command `id` the key named `key`. One that another command
    /// has is refused with that command's ID, unless it is to `replace` it
    /// there. None for an ID that no command has.
    pub(crate) fn binds(&mut self, id: &str, key: &str, replace: bool) -> Option<Answer> {
        let command = Command::by_id(id)?;
        let checked = self.bindings.check_named(command, key);
        Some(checked.map_err(invalid).and_then(
            |capture| match capture.taken.filter(|_| !replace) {
                Some(taken) => Err(refused(Code::Conflict, taken.from.id())),
                None => self.changes(|bindings| bindings.bind(command, capture.key)),
            },
        ))
    }

    /// Takes the key named `key` from the command `id`. One that it does not
    /// have is as the request wants. None for an ID that no command has.
    pub(crate) fn removes(&mut self, id: &str, key: &str) -> Option<Answer> {
        let command = Command::by_id(id)?;
        if let Some(refusal) = Bindings::unchangeable(command) {
            return Some(Err(invalid(refusal)));
        }
        Some(Key::named(key).map_or(Ok(()), |key| {
            self.changes(|bindings| bindings.unbind(command, key))
        }))
    }

    /// Gives the command `id` its default keys again, or every command with
    /// none. None for an ID that no command has.
    pub(crate) fn resets(&mut self, id: Option<&str>) -> Option<Answer> {
        let Some(id) = id else {
            return Some(self.changes(Bindings::reset_all));
        };
        let command = Command::by_id(id)?;
        Some(self.changes(|bindings| bindings.reset(command)))
    }

    /// Has the library make `change`, which holds for every web view whether
    /// or not it can be saved.
    fn changes(&mut self, change: impl FnOnce(&mut Bindings) -> io::Result<()>) -> Answer {
        let ignored = self.bindings.ignored().len();
        let before = self.commands();
        let saved = change(&mut self.bindings);
        let left = self.bindings.ignored().len();
        // With no entry ignored the file as a whole could not be used, and
        // the first change that is saved writes a new one.
        let afresh = left == 0 && saved.is_ok() && self.commands() != before;
        if left != ignored || afresh {
            self.problem = None;
        }
        self.message = self.written();
        saved.map_err(|error| {
            records::key_bindings_not_saved(&error);
            refused(Code::NotSaved, &error.to_string())
        })
    }

    /// The `bindings` message as it is now.
    fn written(&self) -> String {
        json!({
            "type": "bindings",
            "prefix": self.bindings.keymap().prefix().to_string(),
            "take_control": self.take_control.to_string(),
            "commands": self.commands(),
            "notice": self.problem,
        })
        .to_string()
    }

    /// Every command, in the order of the library's table.
    fn commands(&self) -> Value {
        let commands = Command::all();
        commands
            .map(|command| told(command, &self.bindings))
            .collect()
    }
}

/// The refusal of a key, with the library's reason.
fn invalid(refusal: climon2_monitor::command::Refusal) -> Refusal {
    refused(Code::Invalid, &refusal.to_string())
}

fn refused(code: Code, text: &str) -> Refusal {
    Refusal {
        code,
        text: Some(text.to_owned()),
    }
}

/// `command` with its name, the session it acts on and its keys in
/// `bindings`.
fn told(command: Command, bindings: &Bindings) -> Value {
    let keymap = bindings.keymap();
    let keys = keymap.keys(command).iter().map(|(key, source)| {
        // A browser tells the keys apart that only some terminals do.
        let marks = marks(*key).into_iter().filter(|mark| *mark != Mark::Kitty);
        let warnings: Vec<String> = marks.map(|mark| mark.to_string()).collect();
        json!({ "key": key.to_string(), "source": source.name(), "warnings": warnings })
    });
    json!({
        "id": command.id(),
        "name": command.name(),
        "group": command.group().name(),
        "session": about(command),
        "scope": within(command.scope()),
        "source": keymap.source(command).name(),
        "ignored": bindings.ignored().contains(&command),
        "keys": keys.collect::<Value>(),
    })
}

/// The protocol's word for the session that a command acts on, or none.
fn about(command: Command) -> Option<&'static str> {
    if command.sends() {
        return Some("selected");
    }
    command.on_session().then_some("target")
}

/// The protocol's word for where the keys of a command act.
fn within(scope: Scope) -> &'static str {
    match scope {
        Scope::Everywhere => "everywhere",
        Scope::TakeControlScreen => "placeholder",
        Scope::AnnotationsEditor => "annotations_editor",
        Scope::LinksDialog => "links_dialog",
    }
}

/// The `availability` message of a web view for which the library `listed`
/// every command.
pub(super) fn availability(listed: Vec<(Command, Result<(), Unavailable>)>) -> String {
    let commands = listed.into_iter().filter_map(|(command, available)| {
        let never = NEVER.iter().find(|(each, _)| *each == command);
        let never = never.map(|(_, reason)| (*reason).to_owned());
        let reason = never.or_else(|| available.err().map(|why| why.to_string()))?;
        Some(json!({ "id": command.id(), "reason": reason }))
    });
    json!({ "type": "availability", "commands": commands.collect::<Value>() }).to_string()
}

/// The `availability` message of a web view that selected no session.
pub(crate) fn unselected() -> String {
    availability(library::Monitor::availability_unselected(
        &Context::default(),
    ))
}

#[cfg(test)]
pub(crate) mod tests {
    // WKEY-02, WKEY-04 and WKEY-06 of the web monitor acceptance documents,
    // in the crate: what a web view is told of the keys and of what can
    // run. The keys are those of docs/tui/keyboard.md's table.
    use super::*;
    use std::fs;

    /// The keys of a home in `folder` that saved none.
    pub(crate) fn keys_in(folder: &std::path::Path) -> Keys {
        let config = WebConfig::parse(b"").unwrap();
        Keys::read(&HomeLayout::at(folder).unwrap(), &config)
    }

    /// The keys of a home whose saved key bindings file holds `file`, with
    /// `config` its settings.
    fn read(config: &str, file: Option<&str>) -> (Value, Option<String>) {
        let folder = tempfile::tempdir().unwrap();
        let home = HomeLayout::at(folder.path()).unwrap();
        if let Some(file) = file {
            fs::write(home.keybindings(), file).unwrap();
        }
        let config = WebConfig::parse(config.as_bytes()).unwrap();
        let keys = Keys::read(&home, &config);
        let message = serde_json::from_str(keys.message()).unwrap();
        (message, keys.problem().map(str::to_owned))
    }

    /// The command `id` of a `bindings` message.
    fn command<'a>(message: &'a Value, id: &str) -> &'a Value {
        let mut commands = message["commands"].as_array().unwrap().iter();
        commands.find(|command| command["id"] == id).unwrap()
    }

    fn key(key: &str, source: &str, warnings: &[&str]) -> Value {
        json!({ "key": key, "source": source, "warnings": warnings })
    }

    /// WKEY-02: every command of the library is told in the table's order,
    /// with its name, the session it acts on, where its keys act, each key and
    /// where that comes from. A
    /// command that has no key is told too.
    #[test]
    fn wkey_02_the_default_keys_are_the_librarys_table() {
        let (message, problem) = read("", None);
        assert_eq!(problem, None);
        assert_eq!(message["type"], "bindings");
        assert_eq!(message["prefix"], "Ctrl+5");
        assert_eq!(message["take_control"], "T");
        assert_eq!(message["notice"], Value::Null);
        assert_eq!(message.as_object().unwrap().len(), 5);
        let ids: Vec<&str> = message["commands"]
            .as_array()
            .unwrap()
            .iter()
            .map(|command| command["id"].as_str().unwrap())
            .collect();
        assert_eq!(ids, Command::all().map(Command::id).collect::<Vec<_>>());
        let mac = "May not work on macOS unless Option sends Alt";
        for (id, name, group, session, scope, keys) in [
            (
                "sessions.focus",
                "Open sessions drawer",
                "Sessions",
                None,
                "everywhere",
                vec![key("Ctrl+S", "default", &[])],
            ),
            (
                "sessions.next",
                "Next session",
                "Sessions",
                None,
                "everywhere",
                vec![key("Alt+Down", "default", &[]), key("Down", "default", &[])],
            ),
            (
                "sessions.collapse",
                "Toggle collapsed sessions drawer",
                "Sessions",
                None,
                "everywhere",
                vec![],
            ),
            (
                "focus.next",
                "Focus next area",
                "Screen",
                None,
                "everywhere",
                vec![key("Tab", "fixed", &[])],
            ),
            (
                "session.send_key",
                "Send next key to session",
                "Session",
                Some("selected"),
                "everywhere",
                vec![],
            ),
            (
                "session.take_control",
                "Take control",
                "Session",
                Some("target"),
                "placeholder",
                vec![key("T", "default", &[])],
            ),
            (
                "session.revert_field",
                "Revert field",
                "Session",
                Some("target"),
                "annotations_editor",
                vec![key("Ctrl+R", "default", &[])],
            ),
            (
                "links.pair",
                "Pair relay",
                "Links dialog",
                None,
                "links_dialog",
                vec![key("P", "default", &[])],
            ),
        ] {
            let source = if id == "focus.next" {
                "fixed"
            } else {
                "default"
            };
            let expected = json!({
                "id": id, "name": name, "group": group, "session": session, "scope": scope,
                "source": source, "ignored": false, "keys": keys,
            });
            assert_eq!(command(&message, id), &expected);
        }
        let (alt, _) = read("", Some("version = 1\n[bindings]\nexit = \"Alt+X\"\n"));
        assert_eq!(
            command(&alt, "exit")["keys"],
            json!([key("Alt+X", "saved", &[mac])])
        );
    }

    /// The prefix and the take-control key are the configuration's. A saved
    /// key that browsers keep is told with that, and one that only some
    /// terminals tell apart with nothing.
    #[test]
    fn wkey_02_the_users_keys_are_told_with_where_they_come_from() {
        let config = "client.escape_prefix = \"Ctrl+G\"\nclient.take_control_key = \"Shift+T\"\n";
        let file = "version = 1\n[bindings]\nexit = [\"Ctrl+W\", \"Ctrl+Shift+A\"]\n";
        let (message, problem) = read(config, Some(file));
        assert_eq!(problem, None);
        assert_eq!(message["prefix"], "Ctrl+G");
        assert_eq!(message["take_control"], "Shift+T");
        assert_eq!(
            command(&message, "session.take_control")["keys"],
            json!([key("Shift+T", "settings", &[])])
        );
        assert_eq!(
            command(&message, "exit")["keys"],
            json!([
                key(
                    "Ctrl+W",
                    "saved",
                    &["This key may not reach the web monitor"]
                ),
                key("Ctrl+Shift+A", "saved", &[]),
            ])
        );
    }

    /// WKEY-04: a damaged entry is ignored, and so is a file that is none.
    /// What is wrong is said, in few words however long the entry is.
    #[test]
    fn wkey_04_a_damaged_file_is_said_and_never_refused() {
        let damaged = "version = 1\n[bindings]\nexit = \"Ctrl+\"\npalette = \"Ctrl+Y\"\n";
        let (message, problem) = read("", Some(damaged));
        let expected =
            "Saved key bindings: exit: invalid key string \"Ctrl+\"; using defaults for exit";
        assert_eq!(problem.as_deref(), Some(expected));
        assert_eq!(message["notice"], expected);
        assert_eq!(
            command(&message, "exit")["keys"],
            json!([key("X", "default", &[])])
        );
        assert_eq!(
            command(&message, "palette")["keys"],
            json!([key("Ctrl+Y", "saved", &[])])
        );
        let (message, problem) = read("", Some("="));
        assert!(problem.unwrap().ends_with("; using defaults"));
        assert_eq!(
            command(&message, "exit")["keys"],
            json!([key("X", "default", &[])])
        );
        let long = format!(
            "version = 1\n[bindings]\nexit = \"{}\"\n",
            "x".repeat(100_000)
        );
        let (_, problem) = read("", Some(&long));
        // Cut where every text for a browser is, and it says so.
        let problem = problem.unwrap();
        let bytes = Value::from(problem.as_str()).to_string().len() - 2;
        assert!(problem.ends_with('…'), "{problem}");
        assert!((NOTICE_MOST - 3..=NOTICE_MOST).contains(&bytes), "{bytes}");
    }

    /// The keys of a home whose saved key bindings file holds `file`, and
    /// the home.
    fn kept(file: Option<&str>) -> (Keys, HomeLayout, tempfile::TempDir) {
        let folder = tempfile::tempdir().unwrap();
        let home = HomeLayout::at(folder.path()).unwrap();
        if let Some(file) = file {
            fs::write(home.keybindings(), file).unwrap();
        }
        (keys_in(folder.path()), home, folder)
    }

    fn message(keys: &Keys) -> Value {
        serde_json::from_str(keys.message()).unwrap()
    }

    const DONE: Option<Answer> = Some(Ok(()));

    /// WKEY-04: an ignored entry is marked at its command, whose keys are the
    /// defaults, until that command is changed. What is said of the file is
    /// said until then, and no longer.
    #[test]
    fn wkey_04_an_ignored_entry_is_marked_until_it_is_replaced() {
        let damaged = "version = 1\n[bindings]\nexit = \"Ctrl+\"\npalette = \"Ctrl+Y\"\n";
        let (mut keys, home, _folder) = kept(Some(damaged));
        let marked = |keys: &Keys| -> Vec<String> {
            let message = message(keys);
            let commands = message["commands"].as_array().unwrap().iter();
            let ignored = commands.filter(|command| command["ignored"] == true);
            ignored
                .map(|command| command["id"].as_str().unwrap().to_owned())
                .collect()
        };
        assert_eq!(marked(&keys), ["exit"]);
        assert_eq!(command(&message(&keys), "exit")["source"], "default");
        assert_eq!(command(&message(&keys), "palette")["source"], "saved");
        // A change of another command mends nothing of it.
        assert_eq!(keys.binds("palette", "Ctrl+A", false), DONE);
        assert_eq!(marked(&keys), ["exit"]);
        assert!(keys.problem().is_some());
        assert_eq!(keys.resets(Some("exit")), DONE);
        assert_eq!(marked(&keys), [""; 0]);
        assert_eq!(keys.problem(), None);
        assert_eq!(message(&keys)["notice"], Value::Null);
        assert!(
            !fs::read_to_string(home.keybindings())
                .unwrap()
                .contains("exit")
        );
    }

    /// WKEY-04: a file that is none is said until a change writes a new one,
    /// and a change that changes nothing writes none.
    #[test]
    fn wkey_04_a_file_that_is_none_is_said_until_a_change_writes_one() {
        let (mut keys, home, _folder) = kept(Some("="));
        assert_eq!(keys.resets(None), DONE);
        assert_eq!(keys.removes("exit", "Q"), DONE);
        assert!(keys.problem().is_some());
        assert_eq!(keys.binds("exit", "Q", false), DONE);
        assert_eq!(keys.problem(), None);
        assert!(
            fs::read_to_string(home.keybindings())
                .unwrap()
                .contains("exit")
        );
    }

    /// WKEY-04: a key that cannot be saved holds all the same, and why it was
    /// not saved is the reason of the system.
    #[test]
    fn wkey_04_a_key_that_cannot_be_saved_holds() {
        let (mut keys, home, _folder) = kept(None);
        fs::create_dir(home.keybindings()).unwrap();
        let Some(Err(refusal)) = keys.binds("exit", "Ctrl+A", false) else {
            panic!("it was saved");
        };
        assert_eq!(refusal.code, Code::NotSaved);
        assert!(!refusal.text.unwrap().is_empty());
        let told = message(&keys);
        assert_eq!(command(&told, "exit")["source"], "saved");
        assert_eq!(command(&told, "exit")["keys"][1]["key"], "Ctrl+A");
        // What was wrong before stays said while no file could be written.
        let (mut keys, home, _folder) = kept(Some("="));
        fs::remove_file(home.keybindings()).unwrap();
        fs::create_dir(home.keybindings()).unwrap();
        assert!(matches!(keys.binds("exit", "Q", false), Some(Err(_))));
        assert!(keys.problem().is_some());
    }

    /// WKEY-03: a key is taken from the command that has it only to replace
    /// it there. No key of take control or of a command whose key is fixed is
    /// removed, and one that a command does not have needs nothing.
    #[test]
    fn wkey_03_what_the_library_refuses_is_refused() {
        let (mut keys, _home, _folder) = kept(None);
        let before = keys.message().to_owned();
        let refusal = |code, text: &str| Some(Err(refused(code, text)));
        assert_eq!(
            keys.binds("exit", "Ctrl+S", false),
            refusal(Code::Conflict, "sessions.focus")
        );
        assert_eq!(
            keys.removes("session.take_control", "T"),
            refusal(Code::Invalid, "Set client.take_control_key instead")
        );
        assert_eq!(
            keys.removes("focus.next", "Tab"),
            refusal(Code::Invalid, "Its key is fixed")
        );
        assert_eq!(keys.removes("exit", "Hyper+Q"), DONE);
        assert_eq!(keys.message(), before);
        assert_eq!(keys.binds("exit", "Ctrl+S", true), DONE);
        assert_eq!(
            command(&message(&keys), "sessions.focus")["keys"],
            json!([])
        );
        assert_eq!(keys.removes("exit", "X"), DONE);
        assert_eq!(command(&message(&keys), "exit")["keys"][0]["key"], "Ctrl+S");
        let none = [
            keys.binds("no", "Q", true),
            keys.removes("no", "Q"),
            keys.resets(Some("no")),
        ];
        assert_eq!(none, [None, None, None]);
    }

    /// WKEY-06: a web view is told each command that cannot run, with why,
    /// and no other. `Exit the monitor` and `Toggle chrome` never can.
    #[test]
    fn wkey_06_what_cannot_run_is_told_with_why() {
        let told = |message: &str| -> Value { serde_json::from_str(message).unwrap() };
        let never = [
            json!({ "id": "chrome.toggle", "reason": "The web view has no chrome to turn off" }),
            json!({ "id": "exit", "reason": "Close the page to leave: the web monitor goes on" }),
        ];
        let all = Command::all().map(|command| (command, Ok(()))).collect();
        let expected = json!({ "type": "availability", "commands": never });
        assert_eq!(told(&availability(all)), expected);
        let none = told(&unselected());
        let commands = none["commands"].as_array().unwrap();
        for id in ["session.delete", "clipboard.copy", "session.send_prefix"] {
            let expected = json!({ "id": id, "reason": "No session selected" });
            assert!(commands.contains(&expected), "{none}");
        }
        assert!(
            never.iter().all(|command| commands.contains(command)),
            "{none}"
        );
        assert!(
            commands
                .iter()
                .all(|command| command["id"] != "sessions.focus")
        );
    }
}
