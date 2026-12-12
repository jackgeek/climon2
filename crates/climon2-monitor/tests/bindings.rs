//! #853 (spec #845): the saved key bindings file, `keybindings.toml`, and
//! the changes the key bindings screen makes through the library's
//! [`Bindings`] (docs/for-humans/behaviour/monitor/saved-files.md, "The
//! saved key bindings file"; docs/for-humans/behaviour/monitor/keys.md,
//! "Key bindings screen").
use climon2_core::{
    config::tui::KeySettings,
    keys::{ControlKey, TakeControlKey},
    layout::HomeLayout,
};
use climon2_monitor::command::{
    Bindings, Command, Group, Key, Mark, Refusal, Source, Taken, marks,
};
use std::fs;

struct Home {
    _directory: tempfile::TempDir,
    layout: HomeLayout,
}

fn home() -> Home {
    let directory = tempfile::tempdir().unwrap();
    let layout = HomeLayout::at(directory.path()).unwrap();
    Home {
        _directory: directory,
        layout,
    }
}

fn key(text: &str) -> Key {
    Key::parse(text).unwrap_or_else(|error| panic!("{text}: {error:?}"))
}

fn command(id: &str) -> Command {
    Command::by_id(id).unwrap_or_else(|| panic!("{id}"))
}

impl Home {
    fn write(&self, text: &str) {
        fs::write(self.layout.keybindings(), text).unwrap();
    }

    fn text(&self) -> String {
        fs::read_to_string(self.layout.keybindings()).unwrap()
    }

    /// The bindings with the prefix `prefix` and `settings`.
    fn load_with(
        &self,
        prefix: &str,
        settings: &[(&'static str, &[&str])],
    ) -> (Bindings, Option<String>) {
        let settings = KeySettings {
            bindings: settings
                .iter()
                .map(|(id, keys)| (*id, keys.iter().map(|text| key(text)).collect()))
                .collect(),
            ..KeySettings::default()
        };
        let prefix = ControlKey::from_name(prefix).unwrap();
        let take = TakeControlKey::from_name("t").unwrap();
        Bindings::load(&self.layout, prefix, take, &settings)
    }

    fn load(&self) -> Bindings {
        let (bindings, problem) = self.load_with("Ctrl+]", &[]);
        assert_eq!(problem, None);
        bindings
    }
}

/// `id`'s keys as shown, and where they come from.
fn shown(bindings: &Bindings, id: &str) -> (Vec<String>, Source) {
    let keymap = bindings.keymap();
    let keys = keymap
        .keys(command(id))
        .iter()
        .map(|(key, _)| key.to_string());
    (keys.collect(), keymap.source(command(id)))
}

fn keys(texts: &[&str], source: Source) -> (Vec<String>, Source) {
    (texts.iter().map(|text| text.to_string()).collect(), source)
}

/// SET-04 and SET-08: a missing file saves nothing; a saved entry gives
/// its command exactly its keys, taking them from a setting and a
/// default; `[]` means none; a single key string is a one-key list;
/// unknown commands and fields are ignored.
#[test]
fn saved_entries_replace_the_settings_and_the_defaults() {
    let home = home();
    let (bindings, problem) = home.load_with("Ctrl+]", &[]);
    assert_eq!(problem, None);
    assert_eq!(
        shown(&bindings, "palette"),
        keys(&["Ctrl+P", "P"], Source::Default)
    );
    assert!(!home.layout.keybindings().exists());
    home.write(
        "version = 3\nlater = true\n[bindings]\n\"clipboard.copy\" = [\"ctrl+g\"]\n\
         \"session.delete\" = []\n\"exit\" = [\"Ctrl+O\", \"q\"]\n\"some.later\" = [\"Ctrl+U\"]\n",
    );
    let (bindings, problem) = home.load_with("Ctrl+]", &[("exit", &["Ctrl+O"])]);
    assert_eq!(problem, None);
    assert_eq!(
        shown(&bindings, "clipboard.copy"),
        keys(&["Ctrl+G"], Source::Saved)
    );
    assert_eq!(
        shown(&bindings, "sessions.large"),
        keys(&["G"], Source::Default)
    );
    assert_eq!(shown(&bindings, "session.delete"), keys(&[], Source::Saved));
    assert_eq!(
        shown(&bindings, "exit"),
        keys(&["Ctrl+O", "Q"], Source::Saved)
    );
    // A single key string is a list of that one key.
    home.write("version = 1\n[bindings]\n\"links.open\" = \"Ctrl+L\"\n");
    let (bindings, problem) = home.load_with("Ctrl+]", &[]);
    assert_eq!(problem, None);
    assert_eq!(
        shown(&bindings, "links.open"),
        keys(&["Ctrl+L"], Source::Saved)
    );
    assert_eq!(
        Source::Saved.name(),
        "saved",
        "the key bindings screen's source column"
    );
}

/// SET-08: each bad entry falls back, its command keeping its keys from
/// the settings or defaults, with one notice naming the first problem; a
/// saved key that is the prefix is dropped from its entry.
#[test]
fn set08_bad_entries_fall_back_with_one_notice() {
    let home = home();
    for (entry, problem) in [
        (
            "\"exit\" = \"Ctrl+F1\"",
            "exit: invalid key string \"Ctrl+F1\"; using defaults for exit",
        ),
        (
            "\"exit\" = [\"A\", \"B\", \"C\"]",
            "exit must be a key or a list of up to two keys; using defaults for exit",
        ),
        (
            "\"exit\" = [1]",
            "exit must be a key or a list of up to two keys; using defaults for exit",
        ),
        (
            "\"exit\" = [\"Ctrl+F1\"]",
            "exit: invalid key string \"Ctrl+F1\"; using defaults for exit",
        ),
        (
            "\"exit\" = [\"Ctrl+Shift+C\"]",
            "exit: Ctrl+Shift+C cannot be bound: Ctrl+C is interrupt; using defaults for exit",
        ),
        (
            "\"session.take_control\" = [\"U\"]\n\"exit\" = [\"Ctrl+F1\"]",
            "session.take_control: set client.take_control_key instead; \
             using defaults for session.take_control",
        ),
        (
            "\"exit\" = [\"Ctrl+O\"]\n\"palette\" = [\"ctrl+o\"]",
            "exit and palette both use Ctrl+O; using defaults for exit and palette",
        ),
    ] {
        home.write(&format!("version = 1\n[bindings]\n{entry}\n"));
        let (bindings, notice) = home.load_with("Ctrl+]", &[("palette", &["Ctrl+B"])]);
        assert_eq!(
            notice,
            Some(format!("Saved key bindings: {problem}")),
            "{entry}"
        );
        assert_eq!(
            shown(&bindings, "exit"),
            keys(&["X"], Source::Default),
            "{entry}"
        );
        assert_eq!(
            shown(&bindings, "palette"),
            keys(&["Ctrl+B"], Source::Settings)
        );
        assert_eq!(
            shown(&bindings, "session.take_control"),
            keys(&["T"], Source::Default)
        );
    }
    // The links dialog's D and the prefix command D act in different
    // places, so two entries may share them.
    home.write(
        "version = 1\n[bindings]\n\"links.disconnect\" = [\"D\"]\n\"session.note\" = [\"d\"]\n",
    );
    let (bindings, notice) = home.load_with("Ctrl+]", &[]);
    assert_eq!(notice, None);
    assert_eq!(
        shown(&bindings, "session.note"),
        keys(&["D"], Source::Saved)
    );
    assert_eq!(
        shown(&bindings, "session.annotations"),
        keys(&[], Source::Default)
    );
    home.write("version = 1\n[bindings]\n\"exit\" = [\"Ctrl+B\", \"Q\"]\n");
    let (bindings, notice) = home.load_with("Ctrl+B", &[]);
    assert_eq!(notice, None);
    assert_eq!(shown(&bindings, "exit"), keys(&["Q"], Source::Saved));
}

/// SET-08: a file that is not TOML, or has no valid version, counts as
/// missing, with its notice.
#[test]
fn set08_a_broken_file_counts_as_missing() {
    let home = home();
    for (text, problem) in [
        ("version = ", "not TOML: "),
        ("[bindings]\n\"exit\" = [\"Q\"]\n", "version is missing"),
        ("version = 0\n", "version is missing"),
        (
            "version = 1\nbindings = 3\n",
            "bindings must be a table; using defaults",
        ),
    ] {
        home.write(text);
        let (bindings, notice) = home.load_with("Ctrl+]", &[]);
        let notice = notice.unwrap();
        assert!(
            notice.starts_with(&format!("Saved key bindings: {problem}")),
            "{notice}"
        );
        assert!(notice.ends_with("; using defaults"), "{notice}");
        assert_eq!(shown(&bindings, "exit"), keys(&["X"], Source::Default));
    }
}

/// KEY-08 and SET-08: a captured key, a deleted key and a reset are saved
/// at once and survive a restart; a reset removes the entry; comments,
/// layout and unknown entries survive; the file is user-only.
#[test]
fn key_08_changes_are_saved_and_survive_a_restart() {
    let home = home();
    let mut bindings = home.load();
    bindings
        .bind(command("clipboard.copy"), key("Ctrl+O"))
        .unwrap();
    assert_eq!(
        home.text(),
        "version = 1\n\n[bindings]\n\"clipboard.copy\" = [\"Ctrl+Y\", \"Ctrl+O\"]\n"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(home.layout.keybindings())
            .unwrap()
            .permissions();
        assert_eq!(mode.mode() & 0o777, 0o600);
    }
    // With two keys, a captured key replaces the second.
    bindings
        .bind(command("clipboard.copy"), key("Ctrl+U"))
        .unwrap();
    let restarted = home.load();
    assert_eq!(
        shown(&restarted, "clipboard.copy"),
        keys(&["Ctrl+Y", "Ctrl+U"], Source::Saved)
    );
    home.write(
        "# mine\nversion = 1\nlater = \"kept\"\n\n[bindings]\n# copy\n\
         \"clipboard.copy\" = [\"Ctrl+Y\"]\n\"some.later\" = [\"Q\"]\n",
    );
    let mut bindings = home.load();
    bindings.remove(command("palette")).unwrap();
    assert_eq!(
        shown(&bindings, "palette"),
        keys(&["Ctrl+P"], Source::Saved)
    );
    bindings.reset(command("clipboard.copy")).unwrap();
    assert_eq!(
        shown(&bindings, "clipboard.copy"),
        keys(&["Ctrl+Y"], Source::Default)
    );
    assert_eq!(
        home.text(),
        "# mine\nversion = 1\nlater = \"kept\"\n\n[bindings]\n\"some.later\" = [\"Q\"]\n\
         palette = [\"Ctrl+P\"]\n"
    );
    let restarted = home.load();
    assert_eq!(
        shown(&restarted, "palette"),
        keys(&["Ctrl+P"], Source::Saved)
    );
    bindings.reset_all().unwrap();
    assert_eq!(
        shown(&bindings, "palette"),
        keys(&["Ctrl+P", "P"], Source::Default)
    );
    assert_eq!(
        home.text(),
        "# mine\nversion = 1\nlater = \"kept\"\n\n[bindings]\n\"some.later\" = [\"Q\"]\n"
    );
}

/// KEY-09: a captured key another command has takes it from that command,
/// a saved one included, whose entry is saved too; a broken file is
/// replaced by one with every current entry; a failed save keeps the
/// change for the run.
#[test]
fn key_09_a_replaced_key_leaves_the_command_that_had_it() {
    let home = home();
    home.write("version = 1\n[bindings]\nexit = [\"Ctrl+O\", \"X\"]\n");
    let mut bindings = home.load();
    let capture = bindings
        .check(command("palette"), Some(key("Ctrl+O")), false)
        .unwrap();
    let taken = Taken {
        from: command("exit"),
        last: false,
    };
    assert_eq!(capture.taken, Some(taken));
    assert_eq!(
        capture.question().unwrap(),
        "Ctrl+O is bound to Exit the monitor. Replace it? Exit the monitor will lose this key."
    );
    bindings.bind(command("palette"), key("Ctrl+O")).unwrap();
    assert_eq!(
        shown(&bindings, "palette"),
        keys(&["Ctrl+P", "Ctrl+O"], Source::Saved)
    );
    assert_eq!(shown(&bindings, "exit"), keys(&["X"], Source::Saved));
    let restarted = home.load();
    assert_eq!(shown(&restarted, "exit"), keys(&["X"], Source::Saved));
    let copy = bindings
        .check(command("palette"), Some(key("Ctrl+Y")), true)
        .unwrap();
    assert_eq!(
        copy.question().unwrap(),
        "Ctrl+Y is bound to Copy session clipboard. Replace it? Copy session clipboard will \
         lose this key. It will then be reachable only from the command palette."
    );
    // A relay command's key clashes only with another relay command's.
    let pair = bindings
        .check(command("links.pair"), Some(key("G")), true)
        .unwrap();
    assert_eq!(pair.taken, None);
    let pair = bindings
        .check(command("links.pair"), Some(key("E")), true)
        .unwrap();
    assert_eq!(
        pair.taken.map(|taken| taken.from),
        Some(command("links.edit"))
    );
    home.write("not toml");
    bindings.bind(command("exit"), key("Ctrl+U")).unwrap();
    assert_eq!(
        home.text(),
        "version = 1\n\n[bindings]\npalette = [\"Ctrl+P\", \"Ctrl+O\"]\nexit = [\"X\", \"Ctrl+U\"]\n"
    );
    let gone = HomeLayout::at(&home.layout.root().join("gone")).unwrap();
    let settings = KeySettings::default();
    let prefix = ControlKey::from_name("Ctrl+]").unwrap();
    let take = TakeControlKey::from_name("t").unwrap();
    let (mut unwritable, _) = Bindings::load(&gone, prefix, take, &settings);
    assert!(unwritable.bind(command("exit"), key("Ctrl+U")).is_err());
    let exit = unwritable.keymap().keys(command("exit"));
    assert_eq!(exit.len(), 2, "{exit:?}");
}

/// KEY-09: the prefix, unbindable keys, `Ctrl+Alt` with a letter,
/// `Alt+Shift+O`, take control's key and keys outside the vocabulary are
/// refused with their reasons; `Alt` keys are marked; on a legacy host a
/// Ctrl letter is named as sent; a plain key or `Shift` with a letter is
/// a prefix command.
#[test]
fn key_09_captured_keys_are_refused_with_their_reasons_or_noted() {
    let home = home();
    let bindings = home.load();
    let exit = command("exit");
    let refused = |key: Option<Key>| bindings.check(exit, key, false).unwrap_err().to_string();
    let decoded = |code, ctrl, alt, shift| Some(Key::new(code, ctrl, alt, shift));
    use climon2_core::keys::Code;
    assert_eq!(
        refused(decoded(Code::Char(']'), true, false, false)),
        "This is the prefix"
    );
    assert_eq!(
        refused(decoded(Code::Char('i'), true, false, false)),
        "Ctrl+I is Tab"
    );
    assert_eq!(
        refused(decoded(Code::Char('t'), true, true, false)),
        "Ctrl+Alt is AltGr on Windows"
    );
    assert_eq!(
        refused(decoded(Code::Char('o'), false, true, true)),
        "Alt+Shift+O looks like the start of another key"
    );
    assert_eq!(refused(None), "The monitor cannot bind this key");
    assert_eq!(
        refused(decoded(Code::Up, false, false, true)),
        "The monitor cannot bind this key"
    );
    let take = bindings.check(command("session.take_control"), Some(key("U")), false);
    assert_eq!(take, Err(Refusal::TakeControl));
    assert_eq!(
        take.unwrap_err().to_string(),
        "Set client.take_control_key instead"
    );
    let noted = |text: &str, enhanced: bool| {
        bindings
            .check(exit, Some(key(text)), enhanced)
            .unwrap()
            .notes
    };
    let alt = "May not work on macOS unless Option sends Alt";
    assert_eq!(noted("Alt+Q", true), [alt]);
    assert_eq!(noted("Alt+Shift+Q", false), [alt]);
    assert_eq!(
        noted("Ctrl+U", false),
        ["Your terminal sends this as Ctrl+U"]
    );
    assert_eq!(noted("Ctrl+U", true), Vec::<String>::new());
    assert_eq!(noted("Shift+Q", false), Vec::<String>::new());
    let shifted = bindings.check(exit, Some(key("Shift+Q")), false).unwrap();
    assert_eq!(shifted.key.to_string(), "Shift+Q");
}

/// KEY-08: a key that needs the kitty protocol, that browsers keep, or
/// that is Alt with a letter is marked.
#[test]
fn key_08_keys_that_may_not_work_everywhere_are_marked() {
    for (text, expected) in [
        ("Ctrl+Shift+S", &[Mark::Kitty][..]),
        ("Ctrl+W", &[Mark::Browser]),
        ("Ctrl+Shift+T", &[Mark::Kitty, Mark::Browser]),
        ("Ctrl+Shift+P", &[Mark::Kitty, Mark::Browser]),
        ("Ctrl+PageDown", &[Mark::Browser]),
        ("Alt+X", &[Mark::Alt]),
        ("Alt+Shift+X", &[Mark::Alt]),
        ("Ctrl+P", &[]),
        ("Alt+Down", &[]),
        ("Ctrl+5", &[]),
        ("Q", &[]),
    ] {
        assert_eq!(marks(key(text)), expected, "{text}");
    }
    assert_eq!(Mark::Kitty.to_string(), "Needs the kitty keyboard protocol");
    assert_eq!(
        Mark::Browser.to_string(),
        "This key may not reach the web monitor"
    );
}

/// KEY-08: the screen lists every command under its group, the relay
/// commands under `Links dialog`.
#[test]
fn key_08_commands_are_grouped_with_the_relay_commands_under_links_dialog() {
    let names: Vec<&str> = Group::ALL.iter().map(|group| group.name()).collect();
    assert_eq!(
        names,
        ["General", "Sessions", "Annotations", "Links dialog"]
    );
    for (id, group) in [
        ("palette", Group::General),
        ("links.open", Group::General),
        ("exit", Group::General),
        ("sessions.next", Group::Sessions),
        ("session.take_control", Group::Sessions),
        ("session.send_key", Group::Sessions),
        ("session.note", Group::Annotations),
        ("session.revert_field", Group::Annotations),
        ("links.pair", Group::LinksDialog),
        ("links.forget", Group::LinksDialog),
    ] {
        assert_eq!(command(id).group(), group, "{id}");
    }
}
