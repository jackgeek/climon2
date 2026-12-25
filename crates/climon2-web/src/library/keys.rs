//! The keys of the commands and which commands can run, as web views are
//! told of them (#1391; web view protocol, `bindings` and `availability`).
//! The monitor library decides both. The page of a web view decides what a
//! key press does with them, by the library's own rules.
//!
//! - The keys are those of the command table, with the user's saved key
//!   bindings file over them. The file is read once, when the web monitor
//!   starts, and never refuses a start: what is wrong in it is ignored and
//!   said once.
//! - What can run is judged for each web view and the session that it
//!   selected. What else decides it, such as an open panel, is the page's
//!   to know.
//! - Two commands of the library's never run in a web view. They are told
//!   as unavailable, with why, whatever is selected.
use super::{library, saved};
use climon2_core::{config::web::WebConfig, layout::HomeLayout};
use climon2_monitor::command::{
    Bindings, Command, ConsumerCommand, Context, Keymap, Mark, Scope, Unavailable, marks,
};
use climon2_platform::patience::Patience;
use serde_json::{Value, json};

/// The most cells of what is said of the file: it may quote an entry.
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

/// The keys of every command, as web views are told them.
#[derive(Debug)]
pub(crate) struct Keys {
    message: String,
    problem: Option<String>,
}

impl Keys {
    /// The keys that `config` and the saved key bindings file of `home`
    /// give.
    pub(crate) fn read(home: &HomeLayout, config: &WebConfig) -> Self {
        let opened = saved::open(home.keybindings(), &mut Patience::default());
        let monitor = config.monitor();
        let take = monitor.take_control_key();
        let (bindings, problem) = Bindings::load(opened, monitor.escape_prefix(), take);
        let problem =
            problem.map(|problem: String| library::truncate(&problem, NOTICE_MOST).into_owned());
        let keymap = bindings.keymap();
        let message = json!({
            "type": "bindings",
            "prefix": keymap.prefix().to_string(),
            "take_control": take.key().to_string(),
            "commands": Command::all().map(|command| keys(command, keymap)).collect::<Value>(),
            "notice": problem,
        });
        Self {
            message: message.to_string(),
            problem,
        }
    }

    /// The `bindings` message.
    pub(crate) fn message(&self) -> &str {
        &self.message
    }

    /// The first problem of the saved key bindings file, if it had one.
    pub(crate) fn problem(&self) -> Option<&str> {
        self.problem.as_deref()
    }
}

/// `command` with its name, the session it acts on and its keys in `keymap`.
fn keys(command: Command, keymap: &Keymap) -> Value {
    let keys = keymap.keys(command).iter().map(|(key, source)| {
        // A browser tells the keys apart that only some terminals do.
        let marks = marks(*key).into_iter().filter(|mark| *mark != Mark::Kitty);
        let warnings: Vec<String> = marks.map(|mark| mark.to_string()).collect();
        json!({ "key": key.to_string(), "source": source.name(), "warnings": warnings })
    });
    json!({
        "id": command.id(),
        "name": command.name(),
        "session": about(command),
        "scope": within(command.scope()),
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
        for (id, name, session, scope, keys) in [
            (
                "sessions.focus",
                "Open sessions drawer",
                None,
                "everywhere",
                vec![key("Ctrl+S", "default", &[])],
            ),
            (
                "sessions.next",
                "Next session",
                None,
                "everywhere",
                vec![key("Alt+Down", "default", &[]), key("Down", "default", &[])],
            ),
            (
                "sessions.collapse",
                "Toggle collapsed sessions drawer",
                None,
                "everywhere",
                vec![],
            ),
            (
                "focus.next",
                "Focus next area",
                None,
                "everywhere",
                vec![key("Tab", "fixed", &[])],
            ),
            (
                "session.send_key",
                "Send next key to session",
                Some("selected"),
                "everywhere",
                vec![],
            ),
            (
                "session.take_control",
                "Take control",
                Some("target"),
                "placeholder",
                vec![key("T", "default", &[])],
            ),
            (
                "session.revert_field",
                "Revert field",
                Some("target"),
                "annotations_editor",
                vec![key("Ctrl+R", "default", &[])],
            ),
            (
                "links.pair",
                "Pair relay",
                None,
                "links_dialog",
                vec![key("P", "default", &[])],
            ),
        ] {
            let expected = json!({
                "id": id, "name": name, "session": session, "scope": scope, "keys": keys,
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
        assert_eq!(problem.unwrap().chars().count(), NOTICE_MOST);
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
