//! #1321 (spec #1300, W3; docs/for-humans/behaviour/web-monitor,
//! WKEY-01 and WUI-06): the one file of key and search cases, generated
//! from the monitor library's routing, search and ranking rules. The
//! library and the terminal interface's router are tested against it here
//! and in `climon2-monitor-tui`; the web view's page is tested against the
//! same file. A test fails when the committed file is not what the library
//! generates now. Write it again with
//!
//! ```text
//! CLIMON2_KEY_CASES=write cargo test -p climon2-monitor --test cases
//! ```
use climon2_core::keys::{ControlKey, TakeControlKey};
use climon2_monitor::{
    LOCAL, SessionAt, SessionState, View,
    annotations::{Annotations, Name},
    command::{Command, Key, KeyMode, Keymap, Resolved, Routing, Scope, ranked},
    search::{Search, matched, text},
};
use serde_json::{Value, json};
use std::{path::PathBuf, time::SystemTime};

/// The file, beside the crate's manifest.
const FILE: &str = "key-and-search-cases.json";
/// Set to `write` to write the file again.
const REGENERATE: &str = "CLIMON2_KEY_CASES";

/// The keymaps the routing cases use: a name, the escape prefix, and saved
/// key bindings entries. The take-control key is its default.
/// Saved key bindings entries: each command's ID and its keys.
type Saved = &'static [(&'static str, &'static [&'static str])];

const KEYMAPS: [(&str, &str, Saved); 3] = [
    ("default", "Ctrl+]", &[]),
    // A prefix that is a command's default key, which the command then
    // lacks.
    ("prefix Ctrl+G", "Ctrl+G", &[]),
    (
        "saved",
        "Ctrl+]",
        &[
            ("exit", &["Q"]),
            ("palette", &["Ctrl+O", "O"]),
            ("clipboard.copy", &[]),
        ],
    ),
];

const MODES: [(&str, KeyMode); 2] = [("direct", KeyMode::Direct), ("prefixed", KeyMode::Prefixed)];

/// Keys routed beside the prefix and every key a command has: plain,
/// shifted, Ctrl and named keys that may be bound to nothing.
const EXTRA_KEYS: [&str; 19] = [
    "A",
    "F",
    "Q",
    "Z",
    "0",
    "/",
    "Shift+J",
    "Shift+X",
    "Ctrl+T",
    "Ctrl+Space",
    "Ctrl+6",
    "Left",
    "Right",
    "Home",
    "End",
    "PageUp",
    "PageDown",
    "Ctrl+Right",
    "Alt+Left",
];

const ABOUT: [&str; 15] = [
    "Generated from the monitor library by crates/climon2-monitor/tests/cases.rs; do not edit.",
    "Write it again with: CLIMON2_KEY_CASES=write cargo test -p climon2-monitor --test cases",
    "Keys are spelled as keybindings.toml spells them: a letter alone is its key unshifted (P types p), Shift+P types P, and Ctrl+5, Ctrl+6 and Ctrl+7 are Ctrl+], Ctrl+^ and Ctrl+_.",
    "commands: every command, in the palette's order, by the name that a palette shows, with the session that it acts on: target (the highlighted row while the sessions drawer has the keys, else the selected session), selected, or null for none.",
    "keymaps: each keymap's escape prefix, take-control key and saved key bindings entries; bindings: the keys each command then has, and where they act.",
    "Tab and Shift+Tab are keys no command can be given: only the focus commands have them, fixed, after the prefix in both key modes.",
    "routing: steps from a fresh start, in a keymap and a key mode. A press gives wait (a prefix waits for the next key, with no timer), run (the command runs and nothing is typed) or send (the keys the session receives, in order).",
    "A change of the target (the selected session or what covers it) or of control drops a pending prefix and a pending send_next.",
    "send_next is Send next key to session: the next key goes to the session as it is, and a pending prefix stays pending.",
    "A paste gives the keys the session receives before the pasted text: a pending prefix, once. A paste never runs or completes a command.",
    "rows: sessions as the sessions list shows them; text is the string a search matches, built from status, machine (none or local names no machine), name and label.",
    "search: the rows a query matches, in row order: every query character occurs in order in the text, ignoring case. The search never reorders rows.",
    "pasted: a paste into an empty search of at most limit UTF-8 bytes gives query: one line, line breaks and tabs as spaces, other control characters dropped; a paste over the limit is refused whole and leaves the query empty.",
    "ranking: the palette's entries over every command, for a query and the commands run, the most recent first: with a query the commands whose names match, best first, ties in table order; with none, the recent ones first, then the rest in table order.",
    "letters count Unicode scalar values of the command's name, from 0.",
];

/// One step of a routing case.
#[derive(Clone, Copy)]
enum Step {
    Press(Key),
    /// The selected session or what covers it changed.
    Target,
    /// Control changed.
    Control,
    Paste,
    SendNext,
}

fn key(text: &str) -> Key {
    Key::named(text).unwrap_or_else(|| panic!("{text}"))
}

fn command(id: &str) -> Command {
    Command::by_id(id).unwrap_or_else(|| panic!("{id}"))
}

fn take_control() -> TakeControlKey {
    TakeControlKey::from_name("t").unwrap()
}

fn keymap_of(prefix: &str, saved: Saved) -> Keymap {
    let saved: Vec<(Command, Vec<Key>)> = saved
        .iter()
        .map(|(id, keys)| (command(id), keys.iter().map(|text| key(text)).collect()))
        .collect();
    let prefix = ControlKey::from_name(prefix).unwrap();
    Keymap::with_saved(prefix, take_control(), &saved)
}

fn scope_name(scope: Scope) -> &'static str {
    match scope {
        Scope::Everywhere => "everywhere",
        Scope::TakeControlScreen => "placeholder",
        Scope::AnnotationsEditor => "annotations_editor",
        Scope::LinksDialog => "links_dialog",
    }
}

fn quoted(text: &str) -> String {
    serde_json::to_string(text).unwrap()
}

fn keys_json(keys: &[Key]) -> Value {
    keys.iter().map(|key| key.to_string()).collect()
}

/// What `step` gives, through the library's routing: none for a change.
fn replay(routing: &mut Routing, prefix: Key, step: Step) -> Option<Value> {
    match step {
        Step::Press(pressed) => Some(match routing.press(Some(pressed)) {
            Resolved::Await => json!("wait"),
            Resolved::Run(command) => json!({ "run": command.id() }),
            Resolved::Send => json!({ "send": keys_json(&[pressed]) }),
            Resolved::SendPrefixed => json!({ "send": keys_json(&[prefix, pressed]) }),
        }),
        Step::Target | Step::Control => {
            routing.retarget();
            None
        }
        Step::Paste => {
            let before: &[Key] = if routing.paste() { &[prefix] } else { &[] };
            Some(json!({ "send": keys_json(before) }))
        }
        Step::SendNext => {
            routing.send_next();
            None
        }
    }
}

/// A step as the file writes it, with what it gives.
fn step_json(step: Step, gives: Option<Value>) -> String {
    let head = match step {
        Step::Press(key) => format!("\"press\":{}", quoted(&key.to_string())),
        Step::Target => "\"change\":\"target\"".to_owned(),
        Step::Control => "\"change\":\"control\"".to_owned(),
        Step::Paste => "\"paste\":true".to_owned(),
        Step::SendNext => "\"send_next\":true".to_owned(),
    };
    match gives {
        Some(gives) => format!("{{{head},\"gives\":{gives}}}"),
        None => format!("{{{head}}}"),
    }
}

/// Every key `keymap`'s commands have, in table order, once each.
fn bound_keys(keymap: &Keymap) -> Vec<Key> {
    let mut keys = Vec::new();
    for command in Command::all() {
        for (key, _) in keymap.keys(command) {
            if !keys.contains(key) {
                keys.push(*key);
            }
        }
    }
    keys
}

/// The keys routed in `keymap`: the prefix, every bound key, then the
/// extra keys.
fn routed_keys(keymap: &Keymap) -> Vec<Key> {
    let mut keys = vec![keymap.prefix()];
    let extra = EXTRA_KEYS.iter().map(|text| key(text));
    for each in bound_keys(keymap).into_iter().chain(extra) {
        if !keys.contains(&each) {
            keys.push(each);
        }
    }
    keys
}

/// A key for each kind the step sequences try: the prefix, an extra key
/// bound to nothing, and the first plain and the first Ctrl or Alt key of
/// a command whose keys act everywhere.
fn sample_keys(keymap: &Keymap) -> Vec<Key> {
    let bound = bound_keys(keymap);
    let unbound = EXTRA_KEYS
        .iter()
        .map(|text| key(text))
        .find(|each| !bound.contains(each));
    let everywhere: Vec<Key> = Command::all()
        .filter(|command| command.scope() == Scope::Everywhere)
        .flat_map(|command| keymap.keys(command).iter().map(|(key, _)| *key))
        .collect();
    let modified = |key: &Key| key.ctrl() || key.alt();
    let plain = everywhere.iter().find(|key| !modified(key));
    let held = everywhere.iter().find(|key| modified(key));
    let mut keys = vec![keymap.prefix()];
    keys.extend(
        unbound
            .into_iter()
            .chain(plain.copied())
            .chain(held.copied()),
    );
    keys
}

/// Every sequence of steps routed in `keymap`.
fn sequences(keymap: &Keymap) -> Vec<Vec<Step>> {
    use Step::{Control, Paste, Press, SendNext, Target};
    let prefix = Press(keymap.prefix());
    let mut sequences: Vec<Vec<Step>> = Vec::new();
    for key in routed_keys(keymap) {
        sequences.push(vec![Press(key)]);
        sequences.push(vec![prefix, Press(key)]);
    }
    for key in sample_keys(keymap) {
        let key = Press(key);
        sequences.extend([
            vec![prefix, prefix, key],
            vec![prefix, Target, key],
            vec![prefix, Control, key],
            vec![prefix, Paste, key],
            vec![SendNext, key],
            vec![SendNext, Target, key],
            vec![SendNext, Control, key],
            vec![SendNext, Paste, key],
            vec![prefix, SendNext, key, key],
        ]);
    }
    sequences.push(vec![Paste]);
    sequences
}

/// The commands section: each command's name, and the session it acts on.
fn commands_section() -> Vec<String> {
    Command::all()
        .map(|command| {
            let session = match (command.sends(), command.on_session()) {
                (true, _) => Some("selected"),
                (false, true) => Some("target"),
                (false, false) => None,
            };
            format!(
                "{{\"id\":{},\"name\":{},\"session\":{}}}",
                quoted(command.id()),
                quoted(command.name()),
                json!(session)
            )
        })
        .collect()
}

/// The keymaps section: each keymap's inputs.
fn keymaps_section() -> Vec<String> {
    KEYMAPS
        .iter()
        .map(|(name, prefix, saved)| {
            let prefix = Key::from(ControlKey::from_name(prefix).unwrap());
            let saved: Vec<String> = saved
                .iter()
                .map(|(id, keys)| {
                    let keys = keys_json(&keys.iter().map(|text| key(text)).collect::<Vec<_>>());
                    format!("{{\"id\":{},\"keys\":{keys}}}", quoted(id))
                })
                .collect();
            format!(
                "{{\"name\":{},\"prefix\":{},\"take_control\":{},\"saved\":[{}]}}",
                quoted(name),
                quoted(&prefix.to_string()),
                quoted(&take_control().to_string()),
                saved.join(",")
            )
        })
        .collect()
}

/// The bindings section: each keymap's keys for every command.
fn bindings_section() -> Vec<String> {
    let mut lines = Vec::new();
    for (name, prefix, saved) in KEYMAPS {
        let keymap = keymap_of(prefix, saved);
        for command in Command::all() {
            let keys: Vec<Key> = keymap.keys(command).iter().map(|(key, _)| *key).collect();
            lines.push(format!(
                "{{\"keymap\":{},\"id\":{},\"scope\":{},\"keys\":{}}}",
                quoted(name),
                quoted(command.id()),
                quoted(scope_name(command.scope())),
                keys_json(&keys)
            ));
        }
    }
    lines
}

/// The routing section: every sequence in every keymap and key mode.
fn routing_section() -> Vec<String> {
    let mut lines = Vec::new();
    for (name, prefix, saved) in KEYMAPS {
        let keymap = keymap_of(prefix, saved);
        for (mode_name, mode) in MODES {
            for sequence in sequences(&keymap) {
                let mut routing = Routing::new(keymap.clone(), mode);
                let steps: Vec<String> = sequence
                    .into_iter()
                    .map(|step| step_json(step, replay(&mut routing, keymap.prefix(), step)))
                    .collect();
                lines.push(format!(
                    "{{\"keymap\":{},\"mode\":{},\"steps\":[{}]}}",
                    quoted(name),
                    quoted(mode_name),
                    steps.join(",")
                ));
            }
        }
    }
    lines
}

/// The rows the search cases search: status, machine, name, label.
const ROWS: [(&str, Option<&str>, Option<&str>, &str); 7] = [
    ("Running", None, None, "vim notes"),
    ("Idle", Some("buildbox"), None, "cargo build"),
    ("Needs attention", None, Some("api"), "npm run dev"),
    ("Failed (exit 143)", Some(LOCAL), None, "make test"),
    ("Running", Some("laptop"), Some("docs"), "mdbook serve"),
    ("Idle", None, None, "été 日本語 cafe\u{301}"),
    ("Succeeded", None, None, ""),
];

const QUERIES: [&str; 26] = [
    "",
    "vim",
    "VIM",
    "bld",
    "run",
    "running vim",
    "vim running",
    "local",
    "buildbox",
    "box: cargo",
    "api",
    "api \u{2022} npm",
    "docs mdbook",
    "laptop: docs",
    "exit 143",
    "needs",
    "n r d",
    "ÉTÉ",
    "日語",
    "語日",
    "e\u{301}",
    "ß",
    "zzz",
    "  ",
    "succeeded ",
    "i",
];

/// Pasted text and the search's limit in UTF-8 bytes.
const PASTES: [(&str, usize); 6] = [
    ("vim", 4096),
    ("cargo\r\nbuild\tnow", 4096),
    ("a\rb\nc\u{7}d\u{1d}x", 4096),
    ("été", 4096),
    ("0123456789", 8),
    ("01234567", 8),
];

fn view((status, machine, name, label): (&str, Option<&str>, Option<&str>, &str)) -> View {
    View {
        id: SessionAt::local("00000000-0000-4000-8000-000000000001".parse().unwrap()),
        status: status.to_owned(),
        state: SessionState::Running,
        machine: machine.map(str::to_owned),
        label: label.to_owned(),
        since: SystemTime::UNIX_EPOCH,
        annotations: Annotations {
            name: name.and_then(|name| Name::new(name.to_owned())),
            ..Annotations::default()
        },
    }
}

fn rows_section() -> Vec<String> {
    ROWS.iter()
        .map(|row| {
            let (status, machine, name, label) = *row;
            format!(
                "{{\"status\":{},\"machine\":{},\"name\":{},\"label\":{},\"text\":{}}}",
                quoted(status),
                json!(machine),
                json!(name),
                quoted(label),
                quoted(&text(&view(*row)))
            )
        })
        .collect()
}

/// The rows `query` matches, in row order.
fn matching(query: &str) -> Value {
    let rows = ROWS.iter().enumerate();
    let matched = rows.filter(|(_, row)| matched(query, &text(&view(**row))).is_some());
    matched.map(|(index, _)| index).collect()
}

fn search_section() -> Vec<String> {
    QUERIES
        .iter()
        .map(|query| {
            format!(
                "{{\"query\":{},\"matches\":{}}}",
                quoted(query),
                matching(query)
            )
        })
        .collect()
}

/// What a paste of `pasted` into an empty search of `limit` bytes leaves.
fn pasted_query(pasted: &str, limit: usize) -> String {
    let mut search = Search::new(limit);
    search.paste_start();
    search.paste_data(pasted.as_bytes());
    search.paste_end();
    search.text().to_owned()
}

fn pasted_section() -> Vec<String> {
    PASTES
        .iter()
        .map(|(pasted, limit)| {
            format!(
                "{{\"pasted\":{},\"limit\":{limit},\"query\":{}}}",
                quoted(pasted),
                quoted(&pasted_query(pasted, *limit))
            )
        })
        .collect()
}

/// Palette queries, each with the commands run, the most recent first.
const RANKINGS: [(&str, &[&str]); 14] = [
    ("", &[]),
    ("", &["exit", "palette", "sessions.next"]),
    ("s", &[]),
    ("s", &["exit"]),
    ("session", &[]),
    ("next", &[]),
    ("pal", &[]),
    ("jump", &[]),
    ("SEND", &[]),
    ("x", &[]),
    ("rel", &[]),
    ("e e", &[]),
    ("links", &[]),
    ("zzz", &[]),
];

/// The palette's entries for `query` with `recent` run: each command's ID
/// and the letters of its name the query matched.
fn ranking(query: &str, recent: &[&str]) -> Vec<(&'static str, Vec<usize>)> {
    let offered: Vec<Command> = Command::all().collect();
    let recent: Vec<Command> = recent.iter().map(|id| command(id)).collect();
    let ranked = ranked(query, &offered, &recent).into_iter();
    ranked
        .map(|entry| (entry.command.id(), entry.letters))
        .collect()
}

fn ranking_section() -> Vec<String> {
    RANKINGS
        .iter()
        .map(|(query, recent)| {
            let entries: Vec<String> = ranking(query, recent)
                .iter()
                .map(|(id, letters)| {
                    format!("{{\"id\":{},\"letters\":{}}}", quoted(id), json!(letters))
                })
                .collect();
            format!(
                "{{\"query\":{},\"recent\":{},\"ranked\":[{}]}}",
                quoted(query),
                json!(recent),
                entries.join(",")
            )
        })
        .collect()
}

/// The whole file: one object whose sections are arrays, one entry a line.
fn generate() -> String {
    let about: Vec<String> = ABOUT.iter().map(|line| quoted(line)).collect();
    let sections = [
        ("about", about),
        ("commands", commands_section()),
        ("keymaps", keymaps_section()),
        ("bindings", bindings_section()),
        ("routing", routing_section()),
        ("rows", rows_section()),
        ("search", search_section()),
        ("pasted", pasted_section()),
        ("ranking", ranking_section()),
    ];
    let sections: Vec<String> = sections
        .iter()
        .map(|(name, entries)| format!("  \"{name}\": [\n    {}\n  ]", entries.join(",\n    ")))
        .collect();
    format!("{{\n{}\n}}\n", sections.join(",\n"))
}

fn path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(FILE)
}

fn writing() -> bool {
    std::env::var(REGENERATE).as_deref() == Ok("write")
}

fn committed() -> String {
    std::fs::read_to_string(path()).unwrap_or_else(|error| panic!("{FILE}: {error}"))
}

/// The cases the tests read: the committed file's, or while it is being
/// written again, the ones written.
fn file() -> Value {
    let text = if writing() { generate() } else { committed() };
    serde_json::from_str(&text).unwrap_or_else(|error| panic!("{FILE}: {error}"))
}

fn section(file: &Value, name: &str) -> Vec<Value> {
    file[name]
        .as_array()
        .unwrap_or_else(|| panic!("{name}"))
        .clone()
}

fn string(value: &Value) -> &str {
    value.as_str().unwrap_or_else(|| panic!("{value}"))
}

/// The committed file is what the library generates now.
#[test]
fn the_case_file_is_what_the_library_generates() {
    let generated = generate();
    if writing() {
        std::fs::write(path(), &generated).unwrap();
    }
    assert!(
        committed() == generated,
        "{FILE} is stale: write it again with \
         {REGENERATE}=write cargo test -p climon2-monitor --test cases"
    );
}

/// Each keymap the file names, as the library builds it from the file's
/// inputs.
fn keymaps(file: &Value) -> Vec<(String, Keymap)> {
    section(file, "keymaps")
        .iter()
        .map(|keymap| {
            let prefix = key(string(&keymap["prefix"]));
            let prefix = (0..0x20)
                .filter_map(ControlKey::from_byte)
                .find(|each| Key::from(*each) == prefix)
                .expect("a prefix is a control key");
            let take = TakeControlKey::from_name(string(&keymap["take_control"])).unwrap();
            let saved: Vec<(Command, Vec<Key>)> = section(keymap, "saved")
                .iter()
                .map(|entry| {
                    let keys = section(entry, "keys");
                    let keys = keys.iter().map(|each| key(string(each))).collect();
                    (command(string(&entry["id"])), keys)
                })
                .collect();
            let name = string(&keymap["name"]).to_owned();
            (name, Keymap::with_saved(prefix, take, &saved))
        })
        .collect()
}

fn step_of(step: &Value) -> Step {
    match (&step["press"], &step["change"]) {
        (Value::String(pressed), _) => Step::Press(key(pressed)),
        (_, Value::String(change)) if change == "target" => Step::Target,
        (_, Value::String(change)) if change == "control" => Step::Control,
        _ if step["paste"] == json!(true) => Step::Paste,
        _ if step["send_next"] == json!(true) => Step::SendNext,
        _ => panic!("no step: {step}"),
    }
}

/// WKEY-01 (Contract, the library): every routing case, read from the
/// file, gives through the library's routing what the file says, step by
/// step; a press never both runs a command and sends a key.
#[test]
fn wkey_01_every_routing_case_routes_through_the_library() {
    let file = file();
    let keymaps = keymaps(&file);
    let routing = section(&file, "routing");
    assert!(routing.len() > 500, "{}", routing.len());
    for case in routing {
        let name = string(&case["keymap"]);
        let (_, keymap) = keymaps.iter().find(|(each, _)| each == name).unwrap();
        let mode = MODES
            .iter()
            .find(|(each, _)| *each == string(&case["mode"]))
            .unwrap()
            .1;
        let mut routing = Routing::new(keymap.clone(), mode);
        for step in section(&case, "steps") {
            let gives = replay(&mut routing, keymap.prefix(), step_of(&step));
            assert_eq!(gives.as_ref(), step.get("gives"), "{case}");
        }
    }
}

/// The bindings section is each keymap's keys, as the library has them.
#[test]
fn the_bindings_are_each_keymaps_keys() {
    let file = file();
    let keymaps = keymaps(&file);
    for binding in section(&file, "bindings") {
        let name = string(&binding["keymap"]);
        let (_, keymap) = keymaps.iter().find(|(each, _)| each == name).unwrap();
        let command = command(string(&binding["id"]));
        let keys: Vec<Key> = keymap.keys(command).iter().map(|(key, _)| *key).collect();
        assert_eq!(binding["keys"], keys_json(&keys), "{binding}");
        assert_eq!(binding["scope"], scope_name(command.scope()), "{binding}");
    }
}

/// WUI-06 (Contract, the library): every search, paste and palette case,
/// read from the file, gives through the library what the file says.
#[test]
fn wui_06_every_search_and_ranking_case_holds_in_the_library() {
    let file = file();
    let rows = section(&file, "rows");
    assert_eq!(rows.len(), ROWS.len());
    for (row, each) in rows.iter().zip(ROWS) {
        let built = view((
            string(&row["status"]),
            row["machine"].as_str(),
            row["name"].as_str(),
            string(&row["label"]),
        ));
        assert_eq!(string(&row["text"]), text(&built), "{row}");
        assert_eq!(text(&built), text(&view(each)));
    }
    for case in section(&file, "search") {
        assert_eq!(case["matches"], matching(string(&case["query"])), "{case}");
    }
    for case in section(&file, "pasted") {
        let limit = usize::try_from(case["limit"].as_u64().unwrap()).unwrap();
        let query = pasted_query(string(&case["pasted"]), limit);
        assert_eq!(string(&case["query"]), query, "{case}");
    }
    for case in section(&file, "ranking") {
        let recent: Vec<&str> = case["recent"]
            .as_array()
            .unwrap()
            .iter()
            .map(string)
            .collect();
        let ranked = ranking(string(&case["query"]), &recent);
        let ranked: Value = ranked
            .iter()
            .map(|(id, letters)| json!({ "id": id, "letters": letters }))
            .collect();
        assert_eq!(case["ranked"], ranked, "{case}");
    }
}
