//! #853 (spec #845): the saved key bindings file, `keybindings.toml`, and
//! the changes the key bindings screen makes through the library's
//! [`Bindings`] (docs/for-humans/behaviour/monitor/saved-files.md, "The
//! saved key bindings file"; docs/for-humans/behaviour/monitor/keys.md,
//! "Key bindings screen").
use climon2_core::{
    commands,
    keys::{ControlKey, TakeControlKey},
    layout::{HomeLayout, KEYBINDINGS},
};
use climon2_monitor::command::{
    Bindings, Command, Group, Key, KeyMode, Mark, Refusal, Resolved, Source, Taken, marks,
};
use climon2_monitor::saved::{self, Opened};
use climon2_platform::patience::Patience;
use std::fs;

include!("../../climon2-platform/tests/support/unreadable.rs");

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

/// `home`'s saved key bindings file, as a start reads it.
fn opened(home: &HomeLayout) -> Opened {
    saved::open(home.keybindings(), &mut Patience::default())
}

impl Home {
    fn write(&self, text: &str) {
        fs::write(self.layout.keybindings(), text).unwrap();
    }

    fn text(&self) -> String {
        fs::read_to_string(self.layout.keybindings()).unwrap()
    }

    /// The bindings with the prefix `prefix`.
    fn load_with(&self, prefix: &str) -> (Bindings, Option<String>) {
        let prefix = ControlKey::from_name(prefix).unwrap();
        let take = TakeControlKey::from_name("t").unwrap();
        Bindings::load(opened(&self.layout), prefix, take)
    }

    fn load(&self) -> Bindings {
        let (bindings, problem) = self.load_with("Ctrl+]");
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
/// its command exactly its keys, taking them from a default; `[]` means none; a single key string is a one-key list;
/// unknown commands and fields are ignored.
#[test]
fn saved_entries_replace_the_defaults() {
    let home = home();
    let (bindings, problem) = home.load_with("Ctrl+]");
    assert_eq!(problem, None);
    assert_eq!(
        shown(&bindings, "palette"),
        keys(&["Ctrl+P"], Source::Default)
    );
    assert!(!home.layout.keybindings().exists());
    home.write(
        "version = 3\nlater = true\n[bindings]\n\"clipboard.copy\" = [\"ctrl+g\"]\n\
         \"session.delete\" = []\n\"exit\" = [\"Ctrl+O\", \"q\"]\n\"some.later\" = [\"Ctrl+U\"]\n",
    );
    let (bindings, problem) = home.load_with("Ctrl+]");
    assert_eq!(problem, None);
    assert_eq!(
        shown(&bindings, "clipboard.copy"),
        keys(&["Ctrl+G"], Source::Saved)
    );
    assert_eq!(
        shown(&bindings, "sessions.large"),
        keys(&[], Source::Default)
    );
    assert_eq!(shown(&bindings, "session.delete"), keys(&[], Source::Saved));
    assert_eq!(
        shown(&bindings, "exit"),
        keys(&["Ctrl+O", "Q"], Source::Saved)
    );
    // A single key string is a list of that one key.
    home.write("version = 1\n[bindings]\n\"links.open\" = \"Ctrl+L\"\n");
    let (bindings, problem) = home.load_with("Ctrl+]");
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

/// SET-04 and SET-08 (#1498, ADR 0022): a file saved while commands had a
/// second default key means what it meant: each entry's command has
/// exactly the keys the file gives it, a former default included, and no
/// other command has them; a command the file leaves out has the default
/// keys of this release, less a key the file gives another command. Loading
/// says nothing and leaves the file as it was.
#[test]
fn set08_a_file_saved_before_the_defaults_changed_keeps_its_meaning() {
    let home = home();
    let text = "version = 1\n\n[bindings]\npalette = [\"Ctrl+P\", \"P\"]\n\
                \"attention.jump\" = [\"J\", \"Ctrl+E\"]\n\"keys.list\" = [\"?\"]\n\
                \"links.open\" = []\n\"session.note\" = [\"N\", \"D\"]\n";
    home.write(text);
    let bindings = home.load();
    for (id, expected) in [
        ("palette", &["Ctrl+P", "P"][..]),
        ("attention.jump", &["J", "Ctrl+E"]),
        ("keys.list", &["?"]),
        ("links.open", &[]),
        ("session.note", &["N", "D"]),
    ] {
        assert_eq!(shown(&bindings, id), keys(expected, Source::Saved), "{id}");
        for typed in expected {
            let modified = typed.starts_with("Ctrl+");
            let resolved = bindings
                .keymap()
                .resolve(KeyMode::Direct, !modified, key(typed));
            assert_eq!(resolved, Resolved::Run(command(id)), "{typed}");
        }
    }
    for (id, expected) in [
        ("session.rename", &["Ctrl+R"][..]),
        ("drawers.toggle", &["Ctrl+O"]),
        ("session.annotations", &[]),
    ] {
        assert_eq!(
            shown(&bindings, id),
            keys(expected, Source::Default),
            "{id}"
        );
    }
    assert_eq!(home.text(), text);
}

/// SET-08: each bad entry falls back, its command keeping its default
/// keys, with one notice naming the first problem; a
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
            "\"exit\" = [\"Q\", \"tab\"]",
            "exit: Tab cannot be bound: Tab moves between areas; using defaults for exit",
        ),
        (
            "\"exit\" = \"Shift+Tab\"",
            "exit: Shift+Tab cannot be bound: Shift+Tab moves between areas; \
             using defaults for exit",
        ),
        (
            "\"focus.next\" = \"Ctrl+N\"",
            "focus.next: its key is fixed; using defaults for focus.next",
        ),
        (
            "\"exit\" = [\"Ctrl+O\"]\n\"palette\" = [\"ctrl+o\"]",
            "exit and palette both use Ctrl+O; using defaults for exit and palette",
        ),
    ] {
        home.write(&format!("version = 1\n[bindings]\n{entry}\n"));
        let (bindings, notice) = home.load_with("Ctrl+]");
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
            keys(&["Ctrl+P"], Source::Default)
        );
        assert_eq!(
            shown(&bindings, "session.take_control"),
            keys(&["T"], Source::Default)
        );
    }
    // The links dialog's X and the prefix command X act in different
    // places, so two entries may share them.
    home.write(
        "version = 1\n[bindings]\n\"links.disconnect\" = [\"X\"]\n\"session.note\" = [\"x\"]\n",
    );
    let (bindings, notice) = home.load_with("Ctrl+]");
    assert_eq!(notice, None);
    assert_eq!(
        shown(&bindings, "session.note"),
        keys(&["X"], Source::Saved)
    );
    assert_eq!(shown(&bindings, "exit"), keys(&[], Source::Default));
    home.write("version = 1\n[bindings]\n\"exit\" = [\"Ctrl+B\", \"Q\"]\n");
    let (bindings, notice) = home.load_with("Ctrl+B");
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
        let (bindings, notice) = home.load_with("Ctrl+]");
        let notice = notice.unwrap();
        assert!(
            notice.starts_with(&format!("Saved key bindings: {problem}")),
            "{notice}"
        );
        assert!(notice.ends_with("; using defaults"), "{notice}");
        assert_eq!(shown(&bindings, "exit"), keys(&["X"], Source::Default));
    }
}

/// SET-08: a file with a version and no `bindings` changes no key and is no
/// mistake; a captured key adds the table and leaves the rest as it was.
#[test]
fn set08_a_file_without_bindings_changes_no_key() {
    let home = home();
    home.write("version = 1\nlater = \"kept\"\n");
    let (mut bindings, notice) = home.load_with("Ctrl+]");
    assert_eq!(notice, None);
    assert_eq!(shown(&bindings, "exit"), keys(&["X"], Source::Default));
    bindings.bind(command("exit"), key("Q")).unwrap();
    assert_eq!(
        home.text(),
        "version = 1\nlater = \"kept\"\n\n[bindings]\nexit = [\"X\", \"Q\"]\n"
    );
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
    bindings.remove(command("sessions.next")).unwrap();
    assert_eq!(
        shown(&bindings, "sessions.next"),
        keys(&["Alt+Down"], Source::Saved)
    );
    bindings.reset(command("clipboard.copy")).unwrap();
    assert_eq!(
        shown(&bindings, "clipboard.copy"),
        keys(&["Ctrl+Y"], Source::Default)
    );
    assert_eq!(
        home.text(),
        "# mine\nversion = 1\nlater = \"kept\"\n\n[bindings]\n# copy\n\"some.later\" = [\"Q\"]\n\
         \"sessions.next\" = [\"Alt+Down\"]\n"
    );
    let restarted = home.load();
    assert_eq!(
        shown(&restarted, "sessions.next"),
        keys(&["Alt+Down"], Source::Saved)
    );
    bindings.reset_all().unwrap();
    assert_eq!(
        shown(&bindings, "sessions.next"),
        keys(&["Alt+Down", "Down"], Source::Default)
    );
    assert_eq!(
        home.text(),
        "# mine\nversion = 1\nlater = \"kept\"\n\n[bindings]\n# copy\n\"some.later\" = [\"Q\"]\n"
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
    let prefix = ControlKey::from_name("Ctrl+]").unwrap();
    let take = TakeControlKey::from_name("t").unwrap();
    let (mut unwritable, _) = Bindings::load(opened(&gone), prefix, take);
    assert!(unwritable.bind(command("exit"), key("Ctrl+U")).is_err());
    let exit = unwritable.keymap().keys(command("exit"));
    assert_eq!(exit.len(), 2, "{exit:?}");
}

/// KEY-09: binding a key that no other command holds leaves every other
/// entry in the file byte for byte, one in the same scope included.
#[test]
fn key_09_a_free_key_leaves_the_other_entries_as_written() {
    let home = home();
    home.write("version = 1\n[bindings]\nexit = 'Ctrl+O'\n");
    let mut bindings = home.load();
    bindings.bind(command("palette"), key("Ctrl+K")).unwrap();
    assert_eq!(
        home.text(),
        "version = 1\n[bindings]\nexit = 'Ctrl+O'\npalette = [\"Ctrl+P\", \"Ctrl+K\"]\n"
    );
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
    for (shift, why) in [
        (false, "Tab moves between areas"),
        (true, "Shift+Tab moves between areas"),
    ] {
        assert_eq!(refused(decoded(Code::Tab, false, false, shift)), why);
    }
    assert_eq!(
        refused(decoded(Code::Tab, true, false, false)),
        "The monitor cannot bind this key"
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

/// KEY-14, KEY-09 and SET-03 (Library, #1499): the focus commands' keys are
/// fixed: no key is captured for them, none is removed, and a saved entry
/// for one is ignored, takes its key from no other command and stays in the
/// file until a reset. An entry that binds `Tab` is ignored alone: the other
/// entries mean what they say.
#[test]
fn key_14_the_focus_commands_keys_are_fixed() {
    let home = home();
    let mut bindings = home.load();
    let fixed = [("focus.next", "Tab"), ("focus.previous", "Shift+Tab")];
    for (id, shown_key) in fixed {
        let refused = bindings.check(command(id), Some(key("Q")), false);
        assert_eq!(refused, Err(Refusal::FIXED));
        assert_eq!(refused.unwrap_err().to_string(), "Its key is fixed");
        bindings.remove(command(id)).unwrap();
        bindings.reset(command(id)).unwrap();
        assert_eq!(shown(&bindings, id), keys(&[shown_key], Source::Fixed));
    }
    assert_eq!(Source::Fixed.name(), "fixed");
    assert!(!home.layout.keybindings().exists(), "nothing to save");
    let text = "version = 1\n\n[bindings]\n\"focus.next\" = [\"Ctrl+O\"]\n\
                exit = [\"Q\", \"Tab\"]\n\"palette\" = [\"Ctrl+G\"]\n";
    home.write(text);
    let (mut bindings, problem) = home.load_with("Ctrl+]");
    let said = "Saved key bindings: focus.next: its key is fixed; using defaults for focus.next";
    assert_eq!(problem.as_deref(), Some(said));
    for (id, expected) in [
        ("focus.next", keys(&["Tab"], Source::Fixed)),
        ("drawers.toggle", keys(&["Ctrl+O"], Source::Default)),
        ("exit", keys(&["X"], Source::Default)),
        ("palette", keys(&["Ctrl+G"], Source::Saved)),
        ("sessions.large", keys(&[], Source::Default)),
    ] {
        assert_eq!(shown(&bindings, id), expected, "{id}");
    }
    assert_eq!(home.text(), text);
    bindings.reset(command("focus.next")).unwrap();
    let reset = text.replace("\"focus.next\" = [\"Ctrl+O\"]\n", "");
    assert_eq!(home.text(), reset);
}

/// WKEY-03 (Library supplement, #1320): a key a web view names in the
/// text `keybindings.toml` uses passes the same checks as a key a host
/// sent: text outside the shared vocabulary is refused, a kept key with its
/// reason, the prefix as the prefix even when the terminal keeps it too,
/// take control's key with the setting to change; a key another command
/// has asks first, and a free key binds with its notes.
#[test]
fn wkey_03_a_named_key_is_checked_as_a_sent_key_is() {
    let home = home();
    let bindings = home.load();
    let exit = command("exit");
    let refused = |name: &str| {
        bindings
            .check_named(exit, name, true)
            .unwrap_err()
            .to_string()
    };
    assert_eq!(refused("F5"), "The monitor cannot bind this key");
    assert_eq!(refused("Ctrl+Up+"), "The monitor cannot bind this key");
    assert_eq!(refused("Ctrl+C"), "Ctrl+C is interrupt");
    assert_eq!(refused("Ctrl+Alt+T"), "Ctrl+Alt is AltGr on Windows");
    assert_eq!(refused("Ctrl+]"), "This is the prefix");
    assert_eq!(refused("Tab"), "Tab moves between areas");
    assert_eq!(refused("Shift+Tab"), "Shift+Tab moves between areas");
    assert_eq!(refused("Ctrl+I"), "Ctrl+I is Tab");
    let take = bindings.check_named(command("session.take_control"), "U", true);
    assert_eq!(take, Err(Refusal::TakeControl));
    let taken = bindings.check_named(exit, "Ctrl+S", true).unwrap();
    assert_eq!(
        taken.taken,
        Some(Taken {
            from: command("sessions.focus"),
            last: true
        })
    );
    assert_eq!(
        taken.question().unwrap(),
        "Ctrl+S is bound to Open sessions drawer. Replace it? Open sessions drawer \
         will lose this key. It will then be reachable only from the command palette."
    );
    let free = bindings.check_named(exit, "alt+q", true).unwrap();
    assert_eq!(free.key, key("Alt+Q"));
    assert_eq!(free.taken, None);
    assert_eq!(
        free.notes,
        ["May not work on macOS unless Option sends Alt"]
    );
    let legacy = bindings.check_named(exit, "Ctrl+U", false).unwrap();
    assert_eq!(legacy.notes, ["Your terminal sends this as Ctrl+U"]);
    let (enter, _) = home.load_with("Ctrl+M");
    let prefix = enter.check_named(exit, "Ctrl+M", true).unwrap_err();
    assert_eq!(prefix, Refusal::Prefix);
}

/// #1395: a web view removes the key that its user sees, whichever of the
/// command's two it is. A key the command does not have, as after another
/// web view removed it, changes and writes nothing, and no key of a command
/// whose keys cannot be changed is removed.
#[test]
fn wkey_03_a_named_key_of_a_command_is_removed() {
    let home = home();
    let mut bindings = home.load();
    let next = command("sessions.next");
    bindings.unbind(next, key("Q")).unwrap();
    for (id, held) in [("session.take_control", "T"), ("focus.next", "Tab")] {
        let kept = Key::named(held).unwrap();
        bindings.unbind(command(id), kept).unwrap();
        assert_eq!(shown(&bindings, id).0, [held]);
    }
    assert!(!home.layout.keybindings().exists(), "nothing to save");
    bindings.unbind(next, key("Alt+Down")).unwrap();
    let left = keys(&["Down"], Source::Saved);
    assert_eq!(shown(&bindings, "sessions.next"), left);
    assert_eq!(shown(&home.load(), "sessions.next"), left);
    bindings.unbind(next, key("Down")).unwrap();
    assert_eq!(
        shown(&home.load(), "sessions.next"),
        keys(&[], Source::Saved)
    );
}

/// #1395: a consumer can ask whether the keys of a command can be changed
/// at all, before any key is captured.
#[test]
fn wkey_03_a_command_says_whether_its_keys_can_be_changed() {
    for (id, expected) in [
        ("exit", None),
        ("session.take_control", Some(Refusal::TakeControl)),
        ("focus.previous", Some(Refusal::FIXED)),
    ] {
        assert_eq!(Bindings::unchangeable(command(id)), expected, "{id}");
    }
}

/// #1395: the commands whose saved entries are ignored can be told, until a
/// change of a command replaces its entry.
#[test]
fn wkey_04_the_commands_with_ignored_entries_are_told() {
    let home = home();
    assert_eq!(home.load().ignored(), []);
    home.write(
        "version = 1\n[bindings]\nexit = \"Ctrl+\"\npalette = 5\n\
         \"clipboard.copy\" = \"Ctrl+U\"\n\"focus.next\" = \"Q\"\n",
    );
    let (mut bindings, _) = home.load_with("Ctrl+]");
    let [exit, palette, focus] = ["exit", "palette", "focus.next"].map(command);
    assert_eq!(bindings.ignored(), [exit, palette, focus]);
    bindings.bind(exit, key("Q")).unwrap();
    assert_eq!(bindings.ignored(), [palette, focus]);
    bindings.reset(palette).unwrap();
    assert_eq!(bindings.ignored(), [focus]);
    bindings.reset_all().unwrap();
    assert_eq!(bindings.ignored(), []);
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
        ("Ctrl+Up", &[]),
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

/// KEY-08 (#1501): the commands fall into six groups, in the order the key
/// bindings screen lists them.
#[test]
fn key_08_the_commands_fall_into_six_groups() {
    let grouped = Group::ALL.map(|group| {
        let within = Command::all().filter(|each| each.group() == group);
        (group.name(), within.map(Command::id).collect::<Vec<_>>())
    });
    let expected: [(&str, &[&str]); 6] = [
        (
            "Monitor",
            &[
                "palette",
                "mode.direct",
                "mode.prefixed",
                "keys.list",
                "exit",
            ],
        ),
        (
            "Sessions",
            &[
                "sessions.focus",
                "sessions.large",
                "sessions.collapse",
                "sessions.next",
                "sessions.previous",
                "attention.jump",
            ],
        ),
        (
            "Session",
            &[
                "clipboard.copy",
                "selection.copy",
                "session.snapshot",
                "session.take_control",
                "session.delete",
                "session.annotations",
                "session.rename",
                "session.colour",
                "session.note",
                "session.revert_field",
                "session.send_prefix",
                "session.send_key",
            ],
        ),
        (
            "Screen",
            &[
                "drawers.toggle",
                "focus.next",
                "focus.previous",
                "chrome.toggle",
                "bell.toggle",
            ],
        ),
        ("Links", &["links.open"]),
        (
            "Links dialog",
            &[
                "links.pair",
                "links.edit",
                "links.disconnect",
                "links.reconnect",
                "links.forget",
            ],
        ),
    ];
    assert_eq!(grouped, expected.map(|(name, ids)| (name, ids.to_vec())));
}

/// A later release's file: a higher version, fields and a table this
/// release does not know, an entry for a command it does not know, which
/// names a key of one it does, and an entry with a key it cannot bind.
/// `<exit>` and `<copy>` are the lines of those two commands, and `<new>`
/// is where a write adds an entry.
const LATER: &str = "# Mine.\nversion = 9 # nine\n\ttips.seen = [ 'x',\n  'y' ]\ntips.next = 1\n\n\
     [bindings] # keys\n# theirs\n'some.later' = [ 'Ctrl+Y',  \"F13\" ] # later\n\
     <exit># mine\n<copy><new>\n\
     [later]\nexit = 'another'\nz.b = 1\na = 2\nz.a = 1\n";

/// `text` with LF or CRLF endings, with and without a byte order mark and
/// a final newline.
fn shapes(text: &str) -> Vec<String> {
    let mut shapes = Vec::new();
    for ending in ["\n", "\r\n"] {
        for mark in ["", "\u{feff}"] {
            let whole = format!("{mark}{}", text.replace('\n', ending));
            shapes.push(whole.trim_end().to_owned());
            shapes.push(whole);
        }
    }
    shapes
}

/// An entry whose first key this release cannot bind.
const EXIT: &str = "exit   =   [ \"Ctrl+F1\", 'Q' ]\t# a later key\n";
const COPY: &str = "\"clipboard.copy\"   =   'Ctrl+Y' # copy\n";

/// [`LATER`] in every shape, with these lines in it.
fn later([exit, copy, new]: [&str; 3]) -> Vec<String> {
    let text = LATER.replace("<exit>", exit).replace("<copy>", copy);
    shapes(&text.replace("<new>", new))
}

/// One change the key bindings screen makes.
type Change = fn(&mut Bindings) -> std::io::Result<()>;

/// SET-07 and SET-08 (#975): a later release's file loads with one notice,
/// for the key this release cannot bind, and its unknown command takes no
/// key away; its version, unknown fields, unknown command and unbindable
/// entry survive every write of another command, byte for byte outside the
/// entry that changed.
#[test]
fn set07_a_later_releases_file_survives_a_write_byte_for_byte() {
    let changes: [(Change, [&str; 3]); 3] = [
        (
            |bindings| bindings.bind(command("clipboard.copy"), key("Ctrl+U")),
            [
                EXIT,
                "\"clipboard.copy\"   =   [\"Ctrl+Y\", \"Ctrl+U\"] # copy\n",
                "",
            ],
        ),
        (
            |bindings| bindings.remove(command("sessions.next")),
            [EXIT, COPY, "\"sessions.next\" = [\"Alt+Down\"]\n"],
        ),
        (
            |bindings| bindings.reset(command("clipboard.copy")),
            [EXIT, "", ""],
        ),
    ];
    for (change, after) in changes {
        for (text, wanted) in later([EXIT, COPY, ""]).iter().zip(later(after)) {
            let home = home();
            home.write(text);
            let (mut bindings, notice) = home.load_with("Ctrl+]");
            assert_eq!(
                notice.as_deref(),
                Some(
                    "Saved key bindings: exit: invalid key string \"Ctrl+F1\"; \
                     using defaults for exit"
                )
            );
            assert_eq!(shown(&bindings, "exit"), keys(&["X"], Source::Default));
            assert_eq!(
                shown(&bindings, "clipboard.copy"),
                keys(&["Ctrl+Y"], Source::Saved)
            );
            change(&mut bindings).unwrap();
            assert_eq!(home.text(), wanted);
        }
    }
}

/// SET-08 (#975): resetting a command removes its entry even when this
/// release ignores it and the command has its default keys already, and
/// resetting every command removes the ignored entries of every command
/// this release knows; each keeps every other byte, an unknown command's
/// entry included, and the next start has no notice.
#[test]
fn set08_a_reset_removes_an_ignored_entry() {
    let resets: [(Change, [&str; 3]); 2] = [
        (|bindings| bindings.reset(command("exit")), ["", COPY, ""]),
        (Bindings::reset_all, ["", "", ""]),
    ];
    for (reset, after) in resets {
        for (text, wanted) in later([EXIT, COPY, ""]).iter().zip(later(after)) {
            let home = home();
            home.write(text);
            let (mut bindings, notice) = home.load_with("Ctrl+]");
            assert!(notice.is_some());
            reset(&mut bindings).unwrap();
            assert_eq!(home.text(), wanted);
            assert_eq!(shown(&home.load(), "exit"), keys(&["X"], Source::Default));
        }
    }
    // Every entry that is ignored can be reset: take control's, and both of
    // two that share a key.
    let home = home();
    home.write(
        "version = 1\n[bindings]\n\"session.take_control\" = \"U\"\nexit = \"Q\"\n\
         palette = \"Q\"\n",
    );
    let (mut bindings, notice) = home.load_with("Ctrl+]");
    assert!(notice.is_some());
    bindings.reset(command("session.take_control")).unwrap();
    bindings.reset(command("exit")).unwrap();
    assert_eq!(home.text(), "version = 1\n[bindings]\npalette = \"Q\"\n");
    assert_eq!(shown(&home.load(), "palette"), keys(&["Q"], Source::Saved));
    bindings.reset_all().unwrap();
    assert_eq!(home.text(), "version = 1\n[bindings]\n");
}

/// SET-08 (#975): an entry for a command this release does not know, or
/// has retired, is ignored whatever it holds: no notice, and it takes no
/// key from a command this release does know.
#[test]
fn set08_an_unknown_or_retired_commands_entry_is_ignored() {
    let retired = commands::retired().iter().map(|retired| retired.id);
    for id in ["some.later"].into_iter().chain(retired) {
        for value in [
            "\"X\"",
            "[\"X\", \"P\", \"F13\"]",
            "3",
            "{ keys = [\"X\"] }",
        ] {
            let home = home();
            home.write(&format!("version = 1\n[bindings]\n\"{id}\" = {value}\n"));
            let bindings = home.load();
            assert_eq!(
                bindings.keymap(),
                self::home().load().keymap(),
                "{id} = {value}"
            );
        }
    }
}

/// The names in the climon2 home beside the saved key bindings file,
/// sorted.
fn beside(home: &Home) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(home.layout.root())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter(|name| name != KEYBINDINGS)
        .collect();
    names.sort();
    names
}

/// SET-08 (#975): a file that counts as missing is kept as a backup before
/// a save replaces it, and a later backup never overwrites an earlier one.
/// Starting the monitor makes none.
#[test]
fn set08_a_file_that_counts_as_missing_is_kept_as_a_backup() {
    let home = home();
    let broken: [&[u8]; 3] = [
        b"version = ",
        b"[bindings]\nexit = \"Q\"\n",
        b"version = 1\n\xff",
    ];
    for bytes in broken {
        fs::write(home.layout.keybindings(), bytes).unwrap();
        let backups = beside(&home);
        let (mut bindings, notice) = home.load_with("Ctrl+]");
        assert!(notice.is_some());
        assert_eq!(beside(&home), backups);
        bindings.bind(command("exit"), key("Ctrl+U")).unwrap();
        bindings.remove(command("exit")).unwrap();
        assert_eq!(shown(&home.load(), "exit"), keys(&["X"], Source::Saved));
    }
    let names = [1, 2, 3].map(|number| format!("{KEYBINDINGS}.{number}.bak"));
    assert_eq!(beside(&home), names);
    for (name, bytes) in names.iter().zip(broken) {
        assert_eq!(fs::read(home.layout.root().join(name)).unwrap(), bytes);
    }
}

/// SET-08 (#1259): a file that is there but cannot be read does not count
/// as missing. The run uses the defaults and says so, and no change of it
/// touches the file, even once it can be read again; each change holds for
/// the run. The next start reads the file as it was.
#[test]
fn set08_a_file_that_cannot_be_read_is_never_replaced() {
    let home = home();
    let theirs = "version = 9 # mine\n[bindings]\nexit = \"Q\"\n";
    home.write(theirs);
    let Some(unreadable) = make_unreadable(&home.layout.keybindings()) else {
        return;
    };
    let (mut bindings, notice) = home.load_with("Ctrl+]");
    let notice = notice.unwrap();
    assert!(
        notice.starts_with("Saved key bindings: cannot read keybindings.toml: ")
            && notice.ends_with("; using defaults"),
        "{notice}"
    );
    assert_eq!(shown(&bindings, "exit"), keys(&["X"], Source::Default));
    let not_saved = "keybindings.toml could not be read when the monitor started";
    let refused = bindings.remove(command("exit")).unwrap_err();
    assert_eq!(refused.to_string(), not_saved);
    drop(unreadable);
    let changes: [Change; 3] = [
        |bindings| bindings.bind(command("exit"), key("Ctrl+U")),
        |bindings| bindings.reset(command("exit")),
        |bindings| {
            let _ = bindings.remove(command("palette"));
            bindings.reset_all()
        },
    ];
    for change in changes {
        let refused = change(&mut bindings).unwrap_err();
        assert_eq!(refused.to_string(), not_saved);
    }
    assert!(bindings.bind(command("exit"), key("Ctrl+U")).is_err());
    assert_eq!(
        shown(&bindings, "exit"),
        keys(&["X", "Ctrl+U"], Source::Saved)
    );
    assert_eq!(home.text(), theirs);
    assert_eq!(beside(&home), Vec::<String>::new());
    assert_eq!(shown(&home.load(), "exit"), keys(&["Q"], Source::Saved));
}

/// SET-08 (#1259): a file that was read at start-up but cannot be when a
/// key is saved is not replaced: that save fails, and the next one that can
/// read it changes only its own entry.
#[test]
fn set08_a_file_a_save_cannot_read_is_not_replaced() {
    let home = home();
    let theirs = "version = 9 # mine\n[bindings]\nexit = \"Q\"\n";
    home.write(theirs);
    let mut bindings = home.load();
    let Some(unreadable) = make_unreadable(&home.layout.keybindings()) else {
        return;
    };
    let refused = bindings.remove(command("exit")).unwrap_err().to_string();
    let why = "cannot read keybindings.toml: ";
    assert!(refused.starts_with(why), "{refused}");
    assert_eq!(shown(&bindings, "exit"), keys(&[], Source::Saved));
    drop(unreadable);
    assert_eq!(home.text(), theirs);
    assert_eq!(beside(&home), Vec::<String>::new());
    bindings.remove(command("sessions.next")).unwrap();
    assert_eq!(
        home.text(),
        format!("{theirs}\"sessions.next\" = [\"Alt+Down\"]\n")
    );
}

/// SET-07: a file whose `bindings` or entry is not written as the monitor
/// writes it, as only a hand can, is still changed, every value it holds
/// kept.
#[test]
fn set07_entries_written_another_way_are_still_changed() {
    for (before, after) in [
        (
            "version = 2\nbindings = { later = 3, exit = 'Q' } # mine\n",
            "version = 2\nbindings = { later = 3, exit = [\"Q\", \"U\"] } # mine\n",
        ),
        (
            "version = 2\nbindings = { later = 3 } # mine\n",
            "version = 2\nbindings = { later = 3 , exit = [\"X\", \"U\"] } # mine\n",
        ),
        (
            "version = 2\nbindings.later = 3\n",
            "version = 2\nbindings.later = 3\nbindings.exit = [\"X\", \"U\"]\n",
        ),
        (
            "version = 2\n[bindings.exit]\nkeys = 'Q'\n[bindings.later]\nx = 1\n",
            "version = 2\n\n[bindings]\nexit = [\"X\", \"U\"]\n[bindings.later]\nx = 1\n",
        ),
        (
            "version = 2\nbindings = 3\nlater = 1\n",
            "version = 2\nlater = 1\n\n[bindings]\nexit = [\"X\", \"U\"]\n",
        ),
    ] {
        let home = home();
        home.write(before);
        let (mut bindings, _) = home.load_with("Ctrl+]");
        bindings.bind(command("exit"), key("U")).unwrap();
        assert_eq!(home.text(), after);
    }
    let home = home();
    home.write("version = 2\nbindings = { exit = 'Q', later = 3 }\n");
    home.load().reset(command("exit")).unwrap();
    assert_eq!(home.text(), "version = 2\nbindings = { later = 3 }\n");
}
