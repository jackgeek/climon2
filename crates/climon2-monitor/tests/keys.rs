//! #851 (spec #845; the library's seam "Command registry", decided on
//! #618): the command registry, each command's keys and the pure key
//! resolver, through the library's own interface
//! (docs/for-humans/behaviour/monitor/keys.md; docs/tui/keyboard.md).

mod common;

use climon2_core::{
    commands,
    keys::{ControlKey, TakeControlKey},
};
use climon2_monitor::{
    Action, Choice, Monitor, SessionAt, System,
    command::{
        Command, ConsumerCommand, Context, Key, KeyMode, Keymap, LibraryCommand, Modal, Resolved,
        Scope, Source, Unavailable,
    },
};
use common::{give_up, *};
use std::collections::BTreeSet;

const DIRECT: KeyMode = KeyMode::Direct;
const PREFIXED: KeyMode = KeyMode::Prefixed;

fn key(text: &str) -> Key {
    Key::parse(text).unwrap_or_else(|error| panic!("{text}: {error:?}"))
}

/// The keys with the escape prefix `prefix` and the saved entries `saved`.
fn keymap_with(prefix: &str, saved: &[(&str, &[&str])]) -> Keymap {
    let saved: Vec<(Command, Vec<Key>)> = saved
        .iter()
        .map(|(id, keys)| (command(id), keys.iter().map(|text| key(text)).collect()))
        .collect();
    let take = TakeControlKey::from_name("t").unwrap();
    Keymap::with_saved(ControlKey::from_name(prefix).unwrap(), take, &saved)
}

fn keymap() -> Keymap {
    keymap_with("Ctrl+]", &[])
}

fn command(id: &str) -> Command {
    Command::by_id(id).unwrap_or_else(|| panic!("{id}"))
}

fn run(id: &str) -> Resolved {
    Resolved::Run(command(id))
}

/// The keys `id` has, as the registry shows them.
fn shown(keymap: &Keymap, id: &str) -> Vec<String> {
    let keys = keymap.keys(command(id));
    keys.iter().map(|(key, _)| key.to_string()).collect()
}

/// Every key the binding vocabulary can name, bindable or not.
fn vocabulary() -> Vec<Key> {
    let mut texts: Vec<String> = Vec::new();
    let named = [
        "Up", "Down", "Left", "Right", "PageUp", "PageDown", "Home", "End", "Delete",
    ];
    let reserved = ["Tab", "Shift+Tab"].map(str::to_owned);
    for letter in 'a'..='z' {
        for modifiers in ["", "Shift+", "Ctrl+", "Ctrl+Shift+", "Alt+", "Alt+Shift+"] {
            texts.push(format!("{modifiers}{letter}"));
        }
    }
    for character in "0123456789!\"#$%&'()*+,-./:;<=>?@[\\]^_`{|}~".chars() {
        texts.push(character.to_string());
    }
    for name in named {
        for modifiers in ["", "Ctrl+", "Alt+"] {
            texts.push(format!("{modifiers}{name}"));
        }
    }
    texts.extend(["Ctrl+]", "Ctrl+^", "Ctrl+_", "Ctrl+Space"].map(str::to_owned));
    texts.extend(reserved);
    texts.iter().filter_map(|text| Key::named(text)).collect()
}

/// KEY-13: every command is in the palette's list, once, with the ID
/// the saved key bindings file uses; and every key that works everywhere runs a registered
/// command that has that key, in either mode, with or without the prefix.
#[test]
fn key_13_every_key_that_works_everywhere_runs_a_registered_command() {
    let all: Vec<Command> = Command::all().collect();
    let ids: Vec<&str> = all.iter().map(|command| command.id()).collect();
    assert_eq!(ids, commands::ids());
    assert_eq!(all.iter().collect::<BTreeSet<_>>().len(), all.len());
    for each in &all {
        assert_eq!(Command::by_id(each.id()), Some(*each));
        assert!(!each.name().is_empty(), "{}", each.id());
    }
    let keymap = keymap();
    for typed in vocabulary() {
        for (mode, pending) in [
            (DIRECT, false),
            (DIRECT, true),
            (PREFIXED, false),
            (PREFIXED, true),
        ] {
            if let Resolved::Run(ran) = keymap.resolve(mode, pending, typed) {
                assert!(all.contains(&ran), "{typed}");
                let has = keymap.keys(ran).iter().any(|(each, _)| *each == typed);
                assert!(has, "{typed} ran {} without being its key", ran.id());
                assert_eq!(ran.scope(), Scope::Everywhere, "{typed}");
            }
        }
    }
}

/// KEY-13 (#975): the keyboard documentation's table lists exactly the
/// registered commands, in order, with each one's ID, name, group and
/// default keys.
#[test]
fn key_13_the_keyboard_documentation_lists_every_command() {
    let page = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/tui/keyboard.md");
    let page = std::fs::read_to_string(page).unwrap();
    let mut lines = page.lines();
    let heading = "| ID | Name | Group | Default keys |";
    assert!(lines.any(|line| line == heading), "no {heading}");
    let rows = lines.skip(1).take_while(|line| line.starts_with('|'));
    let documented: Vec<(String, String, String, Vec<String>)> = rows
        .map(|row| {
            let cells: Vec<&str> = row.trim_matches('|').split('|').map(str::trim).collect();
            let [id, name, group, keys] = cells[..] else {
                panic!("{row}")
            };
            let keys = keys.split('`').skip(1).step_by(2).map(str::to_owned);
            (
                id.replace('`', ""),
                name.to_owned(),
                group.to_owned(),
                keys.collect(),
            )
        })
        .collect();
    let keymap = keymap();
    let registered: Vec<_> = Command::all()
        .map(|each| {
            let keys = shown(&keymap, each.id());
            (
                each.id().to_owned(),
                each.name().to_owned(),
                each.group().name().to_owned(),
                keys,
            )
        })
        .collect();
    assert_eq!(documented, registered);
}

/// KEY-11: a command has one default key at most; Next and Previous
/// session alone have two, prefix `Down` and `Up` beside `Alt+Down` and
/// `Alt+Up`. Toggle collapsed sessions drawer, Toggle chrome, Toggle bell,
/// Copy selection (#1507) and Toggle snapshot mode (#1508) have none, nor
/// do Send prefix and Send next key to session, whose keys are the
/// routing's.
#[test]
fn key_11_a_command_has_one_default_key() {
    let keymap = keymap();
    for each in Command::all() {
        let expected = match each.id() {
            "sessions.next" | "sessions.previous" => 2,
            "sessions.collapse" | "chrome.toggle" | "bell.toggle" | "selection.copy"
            | "session.snapshot" => 0,
            "session.send_prefix" | "session.send_key" => 0,
            _ => 1,
        };
        assert_eq!(keymap.keys(each).len(), expected, "{}", each.id());
    }
}

/// KEY-11 and INP-01: the second defaults a command had before #1498 are
/// no command's keys: after the prefix each goes to the session with it.
#[test]
fn key_11_the_dropped_second_defaults_run_nothing() {
    let keymap = keymap();
    for dropped in ["P", "G", "J", "K", "D", "R", "C", "H", "?", "L"] {
        for mode in [DIRECT, PREFIXED] {
            let after_prefix = keymap.resolve(mode, true, key(dropped));
            assert_eq!(after_prefix, Resolved::SendPrefixed, "{dropped}");
        }
    }
}

/// KEY-11: every default Ctrl key is on the browser-safe list; the other
/// defaults use Alt with an arrow, or are prefix commands; none uses Cmd or
/// Super, which the key vocabulary cannot name.
#[test]
fn key_11_every_default_key_is_browser_safe() {
    let safe = [
        "Ctrl+B", "Ctrl+E", "Ctrl+F", "Ctrl+G", "Ctrl+K", "Ctrl+L", "Ctrl+O", "Ctrl+P", "Ctrl+R",
        "Ctrl+S", "Ctrl+U", "Ctrl+Y", "Ctrl+5", "Ctrl+6", "Ctrl+7",
    ];
    let arrows = ["Alt+Up", "Alt+Down", "Alt+Left", "Alt+Right"];
    let keymap = keymap();
    for each in Command::all() {
        for (typed, source) in keymap.keys(each) {
            let table = [Source::Default, Source::Fixed][usize::from(each.fixed())];
            assert_eq!(*source, table, "{}", each.id());
            let text = typed.to_string();
            if typed.ctrl() {
                assert!(safe.contains(&text.as_str()), "{}: {text}", each.id());
            } else if typed.alt() {
                assert!(arrows.contains(&text.as_str()), "{}: {text}", each.id());
            }
        }
    }
}

/// The defaults the keyboard design lists, as the registry shows them.
#[test]
fn the_default_keys_are_the_keyboard_designs() {
    let keymap = keymap();
    for (id, keys) in [
        ("palette", &["Ctrl+P"][..]),
        ("mode.direct", &["1"]),
        ("mode.prefixed", &["2"]),
        ("sessions.focus", &["Ctrl+S"]),
        ("sessions.large", &["Ctrl+G"]),
        ("sessions.collapse", &[]),
        ("sessions.next", &["Alt+Down", "Down"]),
        ("sessions.previous", &["Alt+Up", "Up"]),
        ("attention.jump", &["Ctrl+F"]),
        ("clipboard.copy", &["Ctrl+Y"]),
        ("selection.copy", &[]),
        ("session.snapshot", &[]),
        ("session.take_control", &["T"]),
        ("session.delete", &["Ctrl+K"]),
        ("session.annotations", &["Ctrl+E"]),
        ("session.rename", &["Ctrl+R"]),
        ("session.colour", &["Ctrl+U"]),
        ("session.note", &["N"]),
        ("session.revert_field", &["Ctrl+R"]),
        ("session.send_prefix", &[]),
        ("session.send_key", &[]),
        ("drawers.toggle", &["Ctrl+O"]),
        ("focus.next", &["Tab"]),
        ("focus.previous", &["Shift+Tab"]),
        ("chrome.toggle", &[]),
        ("bell.toggle", &[]),
        ("keys.list", &["Ctrl+B"]),
        ("links.open", &["Ctrl+L"]),
        ("links.pair", &["P"]),
        ("links.edit", &["E"]),
        ("links.disconnect", &["D"]),
        ("links.reconnect", &["R"]),
        ("links.answer", &["S"]),
        ("links.forget", &["Delete"]),
        ("exit", &["X"]),
    ] {
        assert_eq!(shown(&keymap, id), keys, "{id}");
    }
    assert_eq!(command("exit"), Command::Consumer(ConsumerCommand::Exit));
    assert_eq!(
        command("attention.jump"),
        Command::Library(LibraryCommand::Jump)
    );
    assert_eq!(command("clipboard.copy").name(), "Copy session clipboard");
}

/// KEY-01: each mode follows the routing table: a bound Ctrl or Alt key
/// alone runs its command in Direct mode and goes to the session in
/// Prefixed mode; after the prefix it goes alone to the session in Direct
/// mode and runs in Prefixed mode; a bound plain key after the prefix runs
/// in both; an unbound one after the prefix is sent with the prefix; the
/// prefix twice sends one; `Tab` and `Shift+Tab` after the prefix are the
/// focus commands in both and alone go to the session; a lone prefix waits; any other key goes to the
/// session.
#[test]
fn key_01_each_mode_follows_the_routing_table() {
    let keymap = keymap();
    let prefix = key("Ctrl+]");
    for (mode, pending, typed, expected) in [
        (DIRECT, false, "Ctrl+S", run("sessions.focus")),
        (DIRECT, false, "Alt+Down", run("sessions.next")),
        (PREFIXED, false, "Ctrl+S", Resolved::Send),
        (PREFIXED, false, "Alt+Up", Resolved::Send),
        (DIRECT, true, "Ctrl+S", Resolved::Send),
        (DIRECT, true, "Alt+Up", Resolved::Send),
        (PREFIXED, true, "Ctrl+S", run("sessions.focus")),
        (PREFIXED, true, "Alt+Up", run("sessions.previous")),
        (DIRECT, false, "Ctrl+R", run("session.rename")),
        (DIRECT, true, "Ctrl+R", Resolved::Send),
        (PREFIXED, false, "Ctrl+R", Resolved::Send),
        (PREFIXED, true, "Ctrl+R", run("session.rename")),
        (DIRECT, true, "x", run("exit")),
        (PREFIXED, true, "x", run("exit")),
        (DIRECT, true, "Down", run("sessions.next")),
        (DIRECT, false, "x", Resolved::Send),
        (PREFIXED, false, "g", Resolved::Send),
        (DIRECT, true, "z", Resolved::SendPrefixed),
        (PREFIXED, true, "Ctrl+T", Resolved::SendPrefixed),
        (DIRECT, false, "Ctrl+T", Resolved::Send),
        (DIRECT, false, "Ctrl+]", Resolved::Await),
        (PREFIXED, false, "Ctrl+]", Resolved::Await),
        (DIRECT, true, "Ctrl+]", Resolved::Send),
        (DIRECT, false, "Tab", Resolved::Send),
        (PREFIXED, false, "Shift+Tab", Resolved::Send),
        (DIRECT, true, "Tab", run("focus.next")),
        (PREFIXED, true, "Tab", run("focus.next")),
        (DIRECT, true, "Shift+Tab", run("focus.previous")),
        (PREFIXED, true, "Shift+Tab", run("focus.previous")),
        (PREFIXED, true, "Ctrl+]", Resolved::Send),
    ] {
        let typed = if typed == "Ctrl+]" {
            prefix
        } else {
            Key::named(typed).unwrap()
        };
        assert_eq!(
            keymap.resolve(mode, pending, typed),
            expected,
            "{mode:?} {pending} {typed}"
        );
    }
}

/// KEY-01 and KEY-03: with `Ctrl+[` as the prefix, a bare Escape is the
/// prefix.
#[test]
fn key_01_a_custom_prefix_awaits_and_a_default_equal_to_it_is_dropped() {
    let escape = keymap_with("Ctrl+[", &[]);
    let typed = Key::from(ControlKey::from_name("Ctrl+[").unwrap());
    assert_eq!(escape.resolve(DIRECT, false, typed), Resolved::Await);
    assert_eq!(escape.prefix(), typed);
    let palette = keymap_with("Ctrl+P", &[]);
    assert!(shown(&palette, "palette").is_empty());
    assert_eq!(
        palette.resolve(DIRECT, false, key("Ctrl+P")),
        Resolved::Await
    );
}

/// KEY-02: a letter names its key, so `r` and `R` are one binding and
/// `Shift+R` another; after the prefix, `j` runs the command bound to `J` and `Shift+J`,
/// bound to nothing, is sent with the prefix.
#[test]
fn key_02_a_letter_names_its_key_and_shift_is_another_binding() {
    let keymap = keymap_with(
        "Ctrl+]",
        &[
            ("exit", &["r"]),
            ("session.rename", &["Shift+R"]),
            ("attention.jump", &["J"]),
        ],
    );
    assert_eq!(keymap.resolve(DIRECT, true, key("R")), run("exit"));
    assert_eq!(
        keymap.resolve(DIRECT, true, key("Shift+R")),
        run("session.rename")
    );
    assert_eq!(shown(&keymap, "exit"), ["R"]);
    assert_eq!(
        keymap.resolve(DIRECT, true, key("j")),
        run("attention.jump")
    );
    assert_eq!(
        keymap.resolve(DIRECT, true, key("Shift+J")),
        Resolved::SendPrefixed
    );
}

/// SET-04 (the registry's part): a saved entry takes its key from another
/// command's default, and its keys are the entry's; a key in one element
/// is not taken by a command whose keys act elsewhere.
#[test]
fn a_saved_entry_takes_its_key_from_a_default() {
    let keymap = keymap_with("Ctrl+]", &[("bell.toggle", &["Ctrl+G", "B"])]);
    assert_eq!(shown(&keymap, "bell.toggle"), ["Ctrl+G", "B"]);
    assert_eq!(keymap.keys(command("bell.toggle"))[0].1, Source::Saved);
    assert!(shown(&keymap, "sessions.large").is_empty());
    assert_eq!(
        keymap.resolve(DIRECT, false, key("Ctrl+G")),
        run("bell.toggle")
    );
    let relay = keymap_with("Ctrl+]", &[("links.reconnect", &["Ctrl+P", "X"])]);
    assert!(shown(&relay, "palette").is_empty());
    assert_eq!(shown(&relay, "exit"), ["X"]);
    assert_eq!(shown(&relay, "links.pair"), ["P"]);
}

/// The relay commands, Revert field and take control have keys only in
/// their element, without the prefix, and never run from a key elsewhere.
#[test]
fn an_elements_own_keys_act_only_inside_it() {
    let keymap = keymap();
    for (scope, typed, id) in [
        (Scope::LinksDialog, "p", "links.pair"),
        (Scope::LinksDialog, "D", "links.disconnect"),
        (Scope::LinksDialog, "Delete", "links.forget"),
        (Scope::AnnotationsEditor, "Ctrl+R", "session.revert_field"),
        (Scope::TakeControlScreen, "t", "session.take_control"),
    ] {
        assert_eq!(
            keymap.local(scope, key(typed)),
            Some(command(id)),
            "{typed}"
        );
        for (mode, pending) in [(DIRECT, false), (DIRECT, true), (PREFIXED, true)] {
            assert_ne!(
                keymap.resolve(mode, pending, key(typed)),
                run(id),
                "{typed}"
            );
        }
    }
    assert_eq!(keymap.local(Scope::LinksDialog, key("x")), None);
    assert_eq!(keymap.local(Scope::TakeControlScreen, key("Shift+T")), None);
    let shifted = Keymap::new(
        ControlKey::from_name("Ctrl+]").unwrap(),
        TakeControlKey::from_name("Ctrl+T").unwrap(),
    );
    assert_eq!(shown(&shifted, "session.take_control"), ["Ctrl+T"]);
    assert_eq!(
        shifted.keys(command("session.take_control"))[0].1,
        Source::Settings
    );
}

/// KEY-06 and KEY-12 (the registry's part): keys are spelled for the mode,
/// and the prefix and `Ctrl+^` and `Ctrl+_` as `Ctrl+5`, `Ctrl+6` and
/// `Ctrl+7`.
#[test]
fn keys_are_spelled_for_the_mode_and_the_prefix_as_a_digit() {
    let keymap = keymap();
    let spelled = |id: &str, mode| keymap.spelled(command(id), mode);
    assert_eq!(spelled("sessions.large", DIRECT), ["Ctrl+G"]);
    assert_eq!(spelled("sessions.large", PREFIXED), ["Ctrl+5 then Ctrl+G"]);
    assert_eq!(
        spelled("sessions.next", DIRECT),
        ["Alt+Down", "Ctrl+5 then Down"]
    );
    assert_eq!(
        spelled("sessions.next", PREFIXED),
        ["Ctrl+5 then Alt+Down", "Ctrl+5 then Down"]
    );
    assert_eq!(spelled("links.forget", PREFIXED), ["Delete"]);
    // LNK-03 and KEY-07 (#1502): a palette over a closed links dialog says
    // where a relay command's key acts; over the open dialog, and for any
    // other command, the key is as it is.
    let over = |id: &str, modal| keymap.spelled_over(command(id), PREFIXED, modal);
    for closed in [None, Some(Modal::KeyBindings)] {
        assert_eq!(over("links.pair", closed), ["P in the dialog"]);
        assert_eq!(over("links.forget", closed), ["Delete in the dialog"]);
        assert_eq!(over("sessions.large", closed), ["Ctrl+5 then Ctrl+G"]);
        assert_eq!(over("session.revert_field", closed), ["Ctrl+R"]);
        assert_eq!(over("chrome.toggle", closed), [""; 0]);
    }
    let open = Some(Modal::LinksDialog);
    assert_eq!(over("links.pair", open), ["P"]);
    assert_eq!(over("sessions.large", open), ["Ctrl+5 then Ctrl+G"]);
    assert_eq!(
        spelled("session.send_prefix", DIRECT),
        ["Ctrl+5 then Ctrl+5"]
    );
    for mode in [DIRECT, PREFIXED] {
        assert_eq!(spelled("focus.next", mode), ["Ctrl+5 then Tab"]);
        assert_eq!(spelled("focus.previous", mode), ["Ctrl+5 then Shift+Tab"]);
    }
    for (prefix, shown) in [("Ctrl+^", "Ctrl+6"), ("Ctrl+_", "Ctrl+7")] {
        let keymap = keymap_with(prefix, &[]);
        assert_eq!(
            keymap.spelled(command("exit"), DIRECT),
            [format!("{shown} then X")]
        );
    }
}

/// KEY-05 and KEY-04 through the monitor: with no session a session
/// command is unavailable and acts on nothing; the jump and exit act from
/// anywhere, and under a modal element only they do.
#[test]
fn key_05_with_no_session_a_session_command_is_unavailable() {
    let (_directory, root) = home();
    let monitor = started(&root);
    let nowhere = Context::default();
    let copy = LibraryCommand::Copy;
    assert_eq!(monitor.acted_on(&nowhere), None);
    assert_eq!(
        monitor.available(Command::Library(copy), &nowhere),
        Err(Unavailable::NoSession)
    );
    assert_eq!(monitor.command(copy, &nowhere), None);
    assert_eq!(
        monitor.command(LibraryCommand::Jump, &nowhere),
        Some(Action::Choose(Choice::Jump))
    );
    assert_eq!(monitor.command(LibraryCommand::NextSession, &nowhere), None);
    let covered = Context {
        modal: Some(Modal::SessionsList),
        ..Context::default()
    };
    assert_eq!(monitor.available(command("exit"), &covered), Ok(()));
    assert_eq!(
        monitor.available(command("palette"), &covered),
        Err(Unavailable::Covered)
    );
}

/// CLP-04 and KEY-11 (Library, #1507): Copy selection is `selection.copy`,
/// a command its consumer carries out, beside Copy session clipboard, which
/// keeps its ID, name and key. It has no default key and takes one from the
/// saved key bindings. It is available only while its consumer says it
/// holds a text selection, whichever session the consumer names, and
/// otherwise unavailable with `No text selected`; under a modal element it
/// is covered like any other command. The library lists it so.
#[test]
fn clp_04_copy_selection_is_available_only_with_a_text_selection() {
    let copy = command("selection.copy");
    assert_eq!(copy, Command::Consumer(ConsumerCommand::CopySelection));
    assert_eq!(copy.name(), "Copy selection");
    assert_eq!(copy.scope(), Scope::Everywhere);
    let session_copy = command("clipboard.copy");
    assert_eq!(session_copy, Command::Library(LibraryCommand::Copy));
    assert_eq!(shown(&keymap(), "clipboard.copy"), ["Ctrl+Y"]);
    let all: Vec<Command> = Command::all().collect();
    let place = all.iter().position(|each| *each == copy).unwrap();
    assert_eq!(all[place - 1], session_copy);

    assert!(keymap().keys(copy).is_empty());
    let bound = keymap_with("Ctrl+]", &[("selection.copy", &["Ctrl+T"])]);
    assert_eq!(shown(&bound, "selection.copy"), ["Ctrl+T"]);
    let ran = Resolved::Run(copy);
    assert_eq!(bound.resolve(DIRECT, false, key("Ctrl+T")), ran);
    assert_eq!(bound.resolve(PREFIXED, true, key("Ctrl+T")), ran);
    assert_eq!(
        keymap().resolve(DIRECT, false, key("Ctrl+T")),
        Resolved::Send
    );

    let (_directory, root) = home();
    uncertain(&root, &id(1), "top");
    let one = SessionAt::local(id(1));
    let mut monitor = started(&root);
    listing(&mut monitor, &[&one]);
    let nothing = Context::default();
    let selected = Context {
        text_selected: true,
        ..Context::default()
    };
    let covered = Context {
        modal: Some(Modal::Palette),
        ..selected.clone()
    };
    let none = Err(Unavailable::NoTextSelected);
    let reason = Unavailable::NoTextSelected.to_string();
    assert_eq!(reason, "No text selected");
    assert_eq!(monitor.available(copy, &nothing), none);
    assert_eq!(monitor.available(copy, &selected), Ok(()));
    assert_eq!(monitor.available(copy, &covered), Err(Unavailable::Covered));
    for session in [None, Some(&one)] {
        assert_eq!(monitor.available_on(copy, &nothing, session), none);
        assert_eq!(monitor.available_on(copy, &selected, session), Ok(()));
        for (context, expected) in [(&nothing, none), (&selected, Ok(()))] {
            let listed = monitor.availability(context, session);
            assert_eq!(listed[place], (copy, expected));
        }
    }
}

/// CLP-05 and KEY-11 (Library, #1508): Toggle snapshot mode is
/// `session.snapshot`, a command its consumer carries out, after Copy
/// selection. It has no default key and takes one from the saved key
/// bindings. It is always available, and covered under a modal element
/// like any other command. While its consumer says it is in Snapshot mode,
/// Copy selection is available with no text selection, whichever session
/// the consumer names, and no other command's availability changes. The
/// library lists both so.
#[test]
fn clp_05_toggle_snapshot_mode_is_always_available_and_the_mode_offers_copy_selection() {
    let toggle = command("session.snapshot");
    assert_eq!(toggle, Command::Consumer(ConsumerCommand::Snapshot));
    assert_eq!(toggle.name(), "Toggle snapshot mode");
    assert_eq!(toggle.scope(), Scope::Everywhere);
    let copy = command("selection.copy");
    let all: Vec<Command> = Command::all().collect();
    let place = all.iter().position(|each| *each == toggle).unwrap();
    assert_eq!(all[place - 1], copy);

    assert!(keymap().keys(toggle).is_empty());
    let bound = keymap_with("Ctrl+]", &[("session.snapshot", &["Ctrl+T"])]);
    assert_eq!(shown(&bound, "session.snapshot"), ["Ctrl+T"]);
    let ran = Resolved::Run(toggle);
    assert_eq!(bound.resolve(DIRECT, false, key("Ctrl+T")), ran);
    assert_eq!(bound.resolve(PREFIXED, true, key("Ctrl+T")), ran);

    let (_directory, root) = home();
    uncertain(&root, &id(1), "top");
    let one = SessionAt::local(id(1));
    let mut monitor = started(&root);
    listing(&mut monitor, &[&one]);
    let nothing = Context::default();
    let frozen = Context {
        snapshot: true,
        ..Context::default()
    };
    let covered = Context {
        modal: Some(Modal::Palette),
        ..frozen.clone()
    };
    let none = Err(Unavailable::NoTextSelected);
    assert_eq!(monitor.available(toggle, &nothing), Ok(()));
    assert_eq!(monitor.available(toggle, &frozen), Ok(()));
    assert_eq!(
        monitor.available(toggle, &covered),
        Err(Unavailable::Covered)
    );
    assert_eq!(monitor.available(copy, &nothing), none);
    assert_eq!(monitor.available(copy, &frozen), Ok(()));
    assert_eq!(monitor.available(copy, &covered), Err(Unavailable::Covered));
    for session in [None, Some(&one)] {
        assert_eq!(monitor.available_on(toggle, &nothing, session), Ok(()));
        assert_eq!(monitor.available_on(copy, &frozen, session), Ok(()));
        let listed = monitor.availability(&frozen, session);
        assert_eq!(listed[place], (toggle, Ok(())));
        assert_eq!(listed[place - 1], (copy, Ok(())));
        let listed = monitor.availability(&nothing, session);
        assert_eq!(listed[place], (toggle, Ok(())));
        assert_eq!(listed[place - 1], (copy, none));
        // Snapshot mode changes no other command's availability.
        for command in Command::all().filter(|each| *each != copy) {
            let without = monitor.available_on(command, &nothing, session);
            let within = monitor.available_on(command, &frozen, session);
            assert_eq!(within, without, "{}", command.id());
        }
    }
}

/// Next and previous session select the neighbouring row in the rows'
/// order, the first or the last with none selected, and go round at either
/// end; with the only session selected they do nothing.
#[test]
fn next_and_previous_session_select_the_neighbouring_row() {
    let (_directory, root) = home();
    uncertain(&root, &id(1), "top");
    uncertain(&root, &id(2), "htop");
    let mut monitor = started(&root);
    until_rows(&mut monitor, &["Unavailable|-|top", "Unavailable|-|htop"]);
    let rows: Vec<_> = monitor.rows().into_iter().map(|row| row.id).collect();
    let context = Context::default();
    let select = |index: usize| Some(Action::Choose(Choice::Select(rows[index].clone())));
    let (next, previous) = (LibraryCommand::NextSession, LibraryCommand::PreviousSession);
    assert_eq!(monitor.command(next, &context), select(0));
    assert_eq!(monitor.command(previous, &context), select(1));
    monitor.act(
        Action::Choose(Choice::Select(rows[0].clone())),
        now(),
        &Fake,
    );
    assert_eq!(monitor.command(next, &context), select(1));
    assert_eq!(monitor.command(previous, &context), select(1));
    monitor.act(
        Action::Choose(Choice::Select(rows[1].clone())),
        now(),
        &Fake,
    );
    assert_eq!(monitor.command(next, &context), select(0));
    assert_eq!(monitor.command(previous, &context), select(0));
    assert_eq!(monitor.acted_on(&context), Some(rows[1].clone()));

    let (_directory, root) = home();
    uncertain(&root, &id(1), "top");
    let mut monitor = started(&root);
    until_rows(&mut monitor, &["Unavailable|-|top"]);
    let only = monitor.rows()[0].id.clone();
    monitor.act(Action::Choose(Choice::Select(only)), now(), &Fake);
    assert_eq!(monitor.command(next, &context), None);
    assert_eq!(monitor.command(previous, &context), None);
}

/// Steps `monitor` until it lists every one of `ids`.
fn listing(monitor: &mut Monitor, ids: &[&SessionAt]) {
    give_up::wait_for("the sessions listed", || {
        monitor.step(&System, &Fake);
        ids.iter().all(|id| monitor.listed(id)).then_some(())
    });
}

/// WKEY-06 (Library supplement, #1320): a consumer that keeps its own
/// session, as a web view does or as a palette keeps the target it opened
/// on, asks whether each command can run for that session, not the
/// monitor's selected one. A session the monitor no longer lists counts as
/// none, so a session command does not run; take control needs that
/// session to show the take control screen; the drawer's highlighted row is still
/// the target while the drawer has the focus.
#[test]
fn wkey_06_a_command_is_available_for_the_session_a_consumer_names() {
    let (_directory, root) = home();
    uncertain(&root, &id(1), "top");
    uncertain(&root, &id(2), "htop");
    let (one, two) = (SessionAt::local(id(1)), SessionAt::local(id(2)));
    let mut monitor = started(&root);
    listing(&mut monitor, &[&one, &two]);
    let nowhere = Context::default();
    let copy = Command::Library(LibraryCommand::Copy);
    let take = Command::Library(LibraryCommand::TakeControl);
    assert_eq!(monitor.selected(), None);
    assert_eq!(
        monitor.available(copy, &nowhere),
        Err(Unavailable::NoSession)
    );
    assert_eq!(monitor.available_on(copy, &nowhere, Some(&one)), Ok(()));
    assert_eq!(
        monitor.available_on(copy, &nowhere, None),
        Err(Unavailable::NoSession)
    );
    let gone = SessionAt::local(id(9));
    assert_eq!(
        monitor.available_on(copy, &nowhere, Some(&gone)),
        Err(Unavailable::NoSession)
    );
    assert_eq!(
        monitor.available_on(take, &nowhere, Some(&one)),
        Err(Unavailable::NoTakeControlScreen)
    );
    let focused = Context {
        drawer_focused: true,
        highlighted: Some(two.clone()),
        ..Context::default()
    };
    assert_eq!(monitor.available_on(copy, &focused, Some(&gone)), Ok(()));
    let covered = Context {
        modal: Some(Modal::KeyBindings),
        ..Context::default()
    };
    assert_eq!(
        monitor.available_on(copy, &covered, Some(&one)),
        Err(Unavailable::Covered)
    );
}

/// WKEY-06 (Library supplement, #1320): the library lists every command,
/// in the palette's order, with whether it can run for a session and, if
/// not, why, so every palette lists the same commands.
#[test]
fn wkey_06_the_library_lists_every_command_with_why_it_cannot_run() {
    let (_directory, root) = home();
    uncertain(&root, &id(1), "top");
    let one = SessionAt::local(id(1));
    let mut monitor = started(&root);
    listing(&mut monitor, &[&one]);
    for (context, session) in [
        (Context::default(), Some(&one)),
        (Context::default(), None),
        (
            Context {
                modal: Some(Modal::LinksDialog),
                ..Context::default()
            },
            Some(&one),
        ),
    ] {
        let listed = monitor.availability(&context, session);
        let commands: Vec<Command> = listed.iter().map(|(command, _)| *command).collect();
        assert_eq!(commands, Command::all().collect::<Vec<_>>());
        for (command, available) in listed {
            let expected = monitor.available_on(command, &context, session);
            assert_eq!(available, expected, "{}", command.id());
        }
    }
    let reasons = |session| {
        let listed = monitor.availability(&Context::default(), session);
        let find = |id: &str| {
            listed
                .iter()
                .find(|(each, _)| *each == command(id))
                .unwrap()
                .1
        };
        [find("clipboard.copy"), find("links.pair"), find("exit")]
    };
    assert_eq!(reasons(Some(&one)), [Ok(()), Ok(()), Ok(())]);
    assert_eq!(reasons(None), [Err(Unavailable::NoSession), Ok(()), Ok(())]);
}
