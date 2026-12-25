//! WKEY-01 (Contract, the terminal interface's router; #1321): every
//! routing case of the file of key and search cases the monitor library
//! generates (`crates/climon2-monitor/key-and-search-cases.json`) runs
//! through the router as a legacy host sends its keys, and gives what the
//! file says: the command that runs, or the keys, and their bytes, that the
//! session receives.
use super::super::{Key, Routed, Router};
use crate::keys::decode;
use climon2_core::keys::{ControlKey, TakeControlKey};
use climon2_monitor::command::{Code, Command, Key as Named, KeyMode, Keymap};
use serde_json::{Value, json};

const FILE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../climon2-monitor/key-and-search-cases.json"
));

const ESC: u8 = 0x1b;

fn named(text: &str) -> Named {
    Named::named(text).unwrap_or_else(|| panic!("{text}"))
}

fn string(value: &Value) -> &str {
    value.as_str().unwrap_or_else(|| panic!("{value}"))
}

fn section<'a>(value: &'a Value, name: &str) -> &'a [Value] {
    value[name].as_array().unwrap_or_else(|| panic!("{name}"))
}

/// The bytes a legacy host sends for `key`: a character, Shift and a
/// letter as the upper-case letter, Ctrl and a character as its control
/// byte, and the named keys as xterm's sequences with its modifier
/// parameter.
fn legacy(key: Named) -> Vec<u8> {
    let modifiers = 1 + u8::from(key.shift()) + 2 * u8::from(key.alt()) + 4 * u8::from(key.ctrl());
    let (final_byte, number) = match key.code() {
        Code::Char(character) => return typed(character, key),
        Code::Space => return vec![0],
        Code::Tab if key.shift() => return b"\x1b[Z".to_vec(),
        Code::Tab => return b"\t".to_vec(),
        Code::Up => (b'A', None),
        Code::Down => (b'B', None),
        Code::Right => (b'C', None),
        Code::Left => (b'D', None),
        Code::Home => (b'H', None),
        Code::End => (b'F', None),
        Code::Delete => (b'~', Some("3")),
        Code::PageUp => (b'~', Some("5")),
        Code::PageDown => (b'~', Some("6")),
    };
    let parameters = match (number, modifiers) {
        (number, 1) => number.unwrap_or_default().to_owned(),
        (number, modifiers) => format!("{};{modifiers}", number.unwrap_or("1")),
    };
    [&[ESC, b'['], parameters.as_bytes(), &[final_byte]].concat()
}

/// The byte a legacy host sends for `character` with `key`'s modifiers.
fn typed(character: char, key: Named) -> Vec<u8> {
    let byte = u8::try_from(character).expect("an ASCII key");
    match (key.ctrl(), key.alt(), key.shift()) {
        (false, false, false) => vec![byte],
        (false, false, true) => vec![byte.to_ascii_uppercase()],
        (true, false, false) => vec![byte.to_ascii_uppercase() ^ 0x40],
        _ => panic!("{key} has no legacy bytes"),
    }
}

/// The control key `key` is.
fn control(key: Named) -> ControlKey {
    (0..0x20)
        .filter_map(ControlKey::from_byte)
        .find(|each| Named::from(*each) == key)
        .expect("a prefix is a control key")
}

/// Each keymap the file names: its prefix and keys, as the file's inputs
/// build them.
fn keymaps(file: &Value) -> Vec<(&str, ControlKey, Keymap)> {
    section(file, "keymaps")
        .iter()
        .map(|keymap| {
            let prefix = control(named(string(&keymap["prefix"])));
            let take = TakeControlKey::from_name(string(&keymap["take_control"])).unwrap();
            let saved: Vec<(Command, Vec<Named>)> = section(keymap, "saved")
                .iter()
                .map(|entry| {
                    let keys = section(entry, "keys").iter().map(|key| named(string(key)));
                    let id = string(&entry["id"]);
                    (Command::by_id(id).unwrap(), keys.collect())
                })
                .collect();
            let keys = Keymap::with_saved(prefix, take, &saved);
            (string(&keymap["name"]), prefix, keys)
        })
        .collect()
}

/// The name of the key a session receives as `key`.
fn name(key: &Key) -> String {
    decode(key).map_or_else(|| panic!("{key:?} has no name"), |key| key.to_string())
}

/// What one host read gave, as the file writes it.
fn gives(routed: &[Routed], prefix: ControlKey) -> Value {
    match routed {
        [] => json!("wait"),
        [Routed::Command(command) | Routed::Shared(command, _)] => json!({ "run": command.id() }),
        [Routed::Key(key) | Routed::Sent(key)] => json!({ "send": [name(key)] }),
        [Routed::Unknown(_, key, _)] => {
            json!({ "send": [Named::from(prefix).to_string(), name(key)] })
        }
        [Routed::Paste(pasted)] => {
            let before = pasted
                .begin
                .prefix()
                .map(|_| Named::from(prefix).to_string());
            json!({ "send": before.into_iter().collect::<Vec<_>>() })
        }
        other => panic!("one read gave {other:?}"),
    }
}

/// The bytes a session receives for the keys `send` names.
fn expected_bytes(send: &Value) -> Vec<u8> {
    let keys = send.as_array().map_or(&[][..], Vec::as_slice);
    keys.iter()
        .flat_map(|key| legacy(named(string(key))))
        .collect()
}

/// One step through `router`: what it gives, if it is a read.
fn step(router: &mut Router, prefix: ControlKey, step: &Value) -> Option<Value> {
    if let Some(pressed) = step["press"].as_str() {
        let routed = router.read(&legacy(named(pressed)));
        let gives = gives(&routed, prefix);
        let session = super::sent(&routed, &super::modes(false, false));
        let pasted = matches!(routed.as_slice(), [Routed::Paste(_)]);
        if !pasted {
            assert_eq!(session, expected_bytes(&gives["send"]), "{step}");
        }
        return Some(gives);
    }
    if step["paste"] == json!(true) {
        let routed = router.read(b"\x1b[200~pasted\x1b[201~");
        return Some(gives(&routed, prefix));
    }
    match step.get("change").and_then(Value::as_str) {
        Some("target" | "control") => router.retarget(),
        _ if step["send_next"] == json!(true) => router.send_next(),
        _ => panic!("no step: {step}"),
    }
    None
}

/// WKEY-01 (Contract, the terminal interface's router): every routing
/// case, in each keymap and key mode, gives what the file says, step by
/// step.
#[test]
fn wkey_01_every_routing_case_routes_through_the_router() {
    let file: Value = serde_json::from_str(FILE).expect("the case file is JSON");
    let keymaps = keymaps(&file);
    let cases = section(&file, "routing");
    assert!(cases.len() > 500, "{}", cases.len());
    for case in cases {
        let wanted = string(&case["keymap"]);
        let (_, prefix, keymap) = keymaps.iter().find(|(name, ..)| *name == wanted).unwrap();
        let mode = match string(&case["mode"]) {
            "direct" => KeyMode::Direct,
            "prefixed" => KeyMode::Prefixed,
            other => panic!("{other}"),
        };
        let mut router = Router::new(*prefix, keymap.clone(), mode);
        for each in section(case, "steps") {
            let gave = step(&mut router, *prefix, each);
            assert_eq!(gave.as_ref(), each.get("gives"), "{case}");
        }
    }
}

/// KEY-01 (pure input-router supplement, #1499): with `Ctrl+I` as the
/// prefix, Tab, which sends the same byte, is the prefix: twice it is one
/// prefix for the session; Shift+Tab after it is a focus command. With
/// another prefix Send next key passes Tab on.
#[test]
fn key_01_tab_is_the_prefix_ctrl_i() {
    let mut router = super::router("Ctrl+I");
    assert_eq!(router.read(b"\tx"), [super::EXIT]);
    assert_eq!(router.read(b"\t\t"), [super::sent_on(b"\t")]);
    let previous = super::consumer(super::ConsumerCommand::FocusPrevious);
    assert_eq!(router.read(b"\t\x1b[Z"), [previous]);
    let mut router = super::router("Ctrl+]");
    router.send_next();
    assert_eq!(
        router.read(b"\t\t"),
        [super::sent_on(b"\t"), super::bytes(b"\t")]
    );
}

/// The legacy bytes this test sends are those the router decodes to the
/// same keys.
#[test]
fn legacy_bytes_decode_to_their_keys() {
    for text in [
        "X",
        "Shift+J",
        "?",
        "Ctrl+P",
        "Ctrl+5",
        "Ctrl+Space",
        "Down",
        "Alt+Down",
        "Home",
        "Delete",
        "Tab",
        "Shift+Tab",
        "PageUp",
        "Ctrl+PageDown",
        "Ctrl+Right",
    ] {
        let key = named(text);
        let bytes = legacy(key);
        let mut router = super::router("Ctrl+B");
        router.send_next();
        match router.read(&bytes).as_slice() {
            [Routed::Sent(sent)] => assert_eq!(decode(sent), Some(key), "{text}"),
            other => panic!("{text}: {other:?}"),
        }
    }
}
