//! The blanket checks of the monitor-link acceptance criteria (SEC-07,
//! SEC-10): after every Relay and Pair scenario, whatever it was about, no
//! secret the run used is anywhere it may not be, and `links/` is
//! owner-only.
//!
//! A test registers each secret as it learns it: every PIN it reads off a
//! relay's pair box or a stand-in, and the session keys a stand-in derived.
//! The private keys are read from each home's key files when it is checked.
//! [`Isolation`](crate::Isolation) checks its climon2 home when it is
//! dropped, if the home has a `links/` folder, so a scenario that never
//! paired or ran a relay is not checked and one that did cannot skip it. A
//! hub monitor's terminal is checked when it is dropped, if its test asked
//! for that with [`Terminal::check_on_drop`](crate::Terminal::check_on_drop).
//!
//! The PIN may appear only in the relay's invitation box and at the hub
//! monitor's PIN prompt, neither of which is scanned here: the relay's
//! terminal is not checked, and a hub monitor has no PIN prompt until the
//! links dialog (#512) gives it one.

#[cfg(windows)]
pub(crate) mod descriptor;
pub mod web;

use base64::{
    Engine,
    engine::general_purpose::{STANDARD_NO_PAD, URL_SAFE_NO_PAD},
};
use climon2_core::pairing::{RELAY_IDENTITY_FILE, RELAYS_FILE};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
};

/// Every secret the test process registered, in each form a log could
/// hold it in.
static SECRETS: Mutex<Vec<Secret>> = Mutex::new(Vec::new());

/// One secret, and the forms it is looked for in.
#[derive(Clone)]
struct Secret {
    what: &'static str,
    forms: Vec<Form>,
}

/// One form of a secret.
#[derive(Clone)]
enum Form {
    /// These bytes anywhere.
    Bytes(Vec<u8>),
    /// These digits, with no digit either side.
    Digits(Vec<u8>),
}

/// Registers the PIN `pin`, as shown (`1234-5678`) or as typed: its
/// eight digits are looked for alone, with a hyphen and with a space.
pub fn pin(pin: &str) {
    let digits: Vec<u8> = pin.bytes().filter(u8::is_ascii_digit).collect();
    assert_eq!(digits.len(), 8, "a PIN has eight digits: {pin:?}");
    let (high, low) = digits.split_at(4);
    let forms = [b"-", b" "]
        .into_iter()
        .map(|between| Form::Bytes([high, between, low].concat()))
        .chain([Form::Digits(digits.clone())])
        .collect();
    register(Secret {
        what: "a PIN",
        forms,
    });
}

/// Registers the key `key`, a private or a session key: its bytes, its
/// hexadecimal digits in either case, and its base64 in either alphabet.
pub fn key(key: &[u8]) {
    register(Secret {
        what: "a key",
        forms: key_forms(key),
    });
}

fn key_forms(key: &[u8]) -> Vec<Form> {
    let lower: String = key.iter().map(|byte| format!("{byte:02x}")).collect();
    vec![
        Form::Bytes(key.to_vec()),
        Form::Bytes(lower.to_uppercase().into_bytes()),
        Form::Bytes(lower.into_bytes()),
        // Without padding, which the padded text begins with.
        Form::Bytes(STANDARD_NO_PAD.encode(key).into_bytes()),
        Form::Bytes(URL_SAFE_NO_PAD.encode(key).into_bytes()),
    ]
}

fn register(secret: Secret) {
    SECRETS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .push(secret);
}

/// Every registered secret, with the private keys `home`'s key files hold.
fn secrets(home: &Path) -> Vec<Secret> {
    let mut secrets = SECRETS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone();
    secrets.extend(private_keys(home).iter().map(|key| Secret {
        what: "a private key",
        forms: key_forms(key),
    }));
    secrets
}

/// The private keys `home`'s key files hold: the relay's identity and the
/// hub monitor's key for each relay.
fn private_keys(home: &Path) -> Vec<Vec<u8>> {
    let links = home.join("links");
    let mut keys = Vec::new();
    for name in [RELAY_IDENTITY_FILE, RELAYS_FILE] {
        let Ok(text) = fs::read_to_string(links.join(name)) else {
            continue;
        };
        let value: serde_json::Value = serde_json::from_str(&text).expect("a key file is JSON");
        collect_private(&value, &mut keys);
    }
    keys
}

/// Every `private_key` field in `value`, decoded from its hexadecimal.
fn collect_private(value: &serde_json::Value, keys: &mut Vec<Vec<u8>>) {
    match value {
        serde_json::Value::Object(fields) => {
            for (name, field) in fields {
                match (name.as_str(), field.as_str()) {
                    ("private_key", Some(hex)) => keys.push(unhex(hex)),
                    _ => collect_private(field, keys),
                }
            }
        }
        serde_json::Value::Array(items) => {
            for item in items {
                collect_private(item, keys);
            }
        }
        _ => {}
    }
}

fn unhex(hex: &str) -> Vec<u8> {
    (0..hex.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).expect("hexadecimal digits"))
        .collect()
}

/// The blanket checks of the climon2 home `home`, once a scenario is over:
/// `links/` and every file in it are owner-only, and no secret is in a log
/// or in a file under `links/` that is not a key file.
pub fn check(home: &Path) {
    let links = home.join("links");
    owner_only(&links, Owned::Folder);
    let mut scanned = files(&home.join("logs"));
    for file in files(&links) {
        owner_only(&file, Owned::File);
        if !is_key_file(&file) {
            scanned.push(file);
        }
    }
    let secrets = secrets(home);
    for file in scanned {
        let bytes = fs::read(&file).unwrap_or_default();
        assert_free(&secrets, &bytes, &file.display().to_string());
    }
}

/// The blanket check of a hub monitor's terminal output `output`, for the
/// hub monitor of the climon2 home `home`: no secret is in it.
pub fn check_output(home: &Path, output: &[u8]) {
    assert_free(&secrets(home), output, "the hub monitor's terminal output");
}

fn is_key_file(file: &Path) -> bool {
    file.file_name()
        .is_some_and(|name| name == RELAY_IDENTITY_FILE || name == RELAYS_FILE)
}

/// What an owner-only path is: `links/` or a file in it.
#[derive(Clone, Copy)]
enum Owned {
    Folder,
    File,
}

/// Asserts that `path` is owner-only: on Windows it holds the private
/// descriptor (ADR 0013).
#[cfg(windows)]
fn owner_only(path: &Path, owned: Owned) {
    let kind = match owned {
        Owned::Folder => descriptor::Kind::Folder,
        Owned::File => descriptor::Kind::File,
    };
    descriptor::assert_private(path, kind);
}

/// Asserts that `path` is owner-only: `0700` for `links/`, `0600` for a
/// file in it.
#[cfg(unix)]
fn owner_only(path: &Path, owned: Owned) {
    use std::os::unix::fs::PermissionsExt;
    let mode = match owned {
        Owned::Folder => 0o700,
        Owned::File => 0o600,
    };
    let metadata = fs::symlink_metadata(path).expect("a checked path exists");
    let found = metadata.permissions().mode() & 0o7777;
    assert_eq!(
        found,
        mode,
        "{} is {found:o}, not owner-only {mode:o}",
        path.display()
    );
}

/// Every file under `directory`, at any depth; none if it is missing.
fn files(directory: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(directory) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for entry in entries {
        let path = entry.expect("a directory entry").path();
        if path.is_dir() {
            found.extend(files(&path));
        } else {
            found.push(path);
        }
    }
    found
}

/// Asserts that no form of any of `secrets` is in `bytes`, from `place`.
fn assert_free(secrets: &[Secret], bytes: &[u8], place: &str) {
    for secret in secrets {
        assert!(
            !secret.forms.iter().any(|form| holds(bytes, form)),
            "{} the run used is in {place}",
            secret.what
        );
    }
}

/// Whether `bytes` hold `form`.
fn holds(bytes: &[u8], form: &Form) -> bool {
    match form {
        Form::Bytes(wanted) => windows(bytes, wanted).next().is_some(),
        Form::Digits(wanted) => windows(bytes, wanted).any(|at| {
            let before = at.checked_sub(1).map(|before| bytes[before]);
            let after = bytes.get(at + wanted.len()).copied();
            !before.is_some_and(|byte| byte.is_ascii_digit())
                && !after.is_some_and(|byte| byte.is_ascii_digit())
        }),
    }
}

/// Where `wanted` starts in `bytes`, each time.
fn windows<'a>(bytes: &'a [u8], wanted: &'a [u8]) -> impl Iterator<Item = usize> + 'a {
    bytes
        .windows(wanted.len())
        .enumerate()
        .filter(move |(_, window)| *window == wanted)
        .map(|(at, _)| at)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn a_pin_is_found_shown_typed_or_spaced_but_not_inside_a_longer_number() {
        let forms = |pin: &str| {
            let digits: Vec<u8> = pin.bytes().filter(u8::is_ascii_digit).collect();
            let (high, low) = digits.split_at(4);
            vec![
                Form::Bytes([high, b"-", low].concat()),
                Form::Bytes([high, b" ", low].concat()),
                Form::Digits(digits.clone()),
            ]
        };
        let found = |text: &str| {
            forms("1234-5678")
                .iter()
                .any(|form| holds(text.as_bytes(), form))
        };
        assert!(found("pin=1234-5678"));
        assert!(found("typed 12345678\n"));
        assert!(found("12345678"));
        assert!(found("1234 5678"));
        assert!(!found("bytes=912345678"));
        assert!(!found("123456789"));
        assert!(!found("1234-5679"));
    }

    #[test]
    fn a_key_is_found_as_bytes_or_hexadecimal_in_either_case() {
        let forms = key_forms(&[0xab, 0x01]);
        let found = |bytes: &[u8]| forms.iter().any(|form| holds(bytes, form));
        assert!(found(b"key=ab01"));
        assert!(found(b"key=AB01"));
        assert!(found(&[0, 0xab, 0x01, 0]));
        assert!(!found(b"key=ab02"));
        let forms = key_forms(&[0xfb, 0xff, 0xbe, 0x01]);
        let found = |bytes: &[u8]| forms.iter().any(|form| holds(bytes, form));
        assert!(found(b"\"+/++AQ==\""));
        assert!(found(b"key=-_--AQ"));
        assert!(!found(b"key=-_--AA"));
    }

    /// A home as a scenario leaves it: an owner-only `links/` with a key
    /// file holding `private`, a store file and a log saying `logged`.
    fn home(private: &str, logged: &str) -> tempfile::TempDir {
        let home = tempfile::tempdir().unwrap();
        let links = home.path().join("links");
        #[cfg(unix)]
        {
            fs::create_dir(&links).unwrap();
            fs::set_permissions(&links, fs::Permissions::from_mode(0o700)).unwrap();
        }
        #[cfg(windows)]
        descriptor::create_private(&links, descriptor::Kind::Folder, b"");
        let identity = format!(r#"{{"version":1,"private_key":"{private}"}}"#);
        for (name, text) in [
            (RELAY_IDENTITY_FILE, identity.as_str()),
            ("hub-monitors.json", "{}"),
        ] {
            let file = links.join(name);
            #[cfg(unix)]
            {
                fs::write(&file, text).unwrap();
                fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
            }
            #[cfg(windows)]
            descriptor::create_private(&file, descriptor::Kind::File, text.as_bytes());
        }
        let logs = home.path().join("logs/general");
        fs::create_dir_all(&logs).unwrap();
        fs::write(logs.join("relay.log"), logged).unwrap();
        home
    }

    fn fails(check: impl FnOnce() + std::panic::UnwindSafe) -> String {
        let failure = std::panic::catch_unwind(check).expect_err("the check fails");
        failure
            .downcast_ref::<String>()
            .cloned()
            .unwrap_or_default()
    }

    #[test]
    fn a_clean_home_passes_and_a_leaked_secret_fails() {
        let clean = home("c0ffee", "INFO relay started\n");
        check(clean.path());

        let leaked = home("c0ffee", "INFO key=C0FFEE\n");
        let failure = fails(|| check(leaked.path()));
        assert!(
            failure.contains("a private key the run used is in"),
            "{failure}"
        );

        pin("8642-1357");
        let told = home("c0ffee", "INFO typed 86421357\n");
        assert!(fails(|| check(told.path())).contains("a PIN"));
        let terminal = home("c0ffee", "");
        assert!(fails(|| check_output(terminal.path(), b"PIN 8642 1357")).contains("a PIN"));
        check_output(terminal.path(), b"no secret here");
    }

    /// Unix modes.
    #[cfg(unix)]
    #[test]
    fn a_loose_file_or_folder_fails() {
        let loose = home("c0ffee", "");
        let store = loose.path().join("links/hub-monitors.json");
        fs::set_permissions(&store, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(fails(|| check(loose.path())).contains("is 644, not owner-only 600"));
        let open = home("c0ffee", "");
        let links = open.path().join("links");
        fs::set_permissions(&links, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(fails(|| check(open.path())).contains("is 755, not owner-only 700"));
    }

    /// Windows descriptors (ADR 0013): a file or folder that inherits its
    /// parent's DACL is not private.
    #[cfg(windows)]
    #[test]
    fn a_file_or_folder_without_the_private_descriptor_fails() {
        let loose = home("c0ffee", "");
        let store = loose.path().join("links").join("hub-monitors.json");
        fs::remove_file(&store).unwrap();
        fs::write(&store, "{}").unwrap();
        let failure = fails(|| check(loose.path()));
        assert!(
            failure.contains("hub-monitors.json does not hold"),
            "{failure}"
        );
        let open = tempfile::tempdir().unwrap();
        fs::create_dir(open.path().join("links")).unwrap();
        let failure = fails(|| check(open.path()));
        assert!(failure.contains("links does not hold"), "{failure}");
    }

    #[test]
    fn every_private_key_in_a_key_file_is_read() {
        let value = serde_json::json!({
            "version": 1,
            "private_key": "0a0b",
            "relays": [{"private_key": "ff00", "public_key": "1111"}],
        });
        let mut keys = Vec::new();
        collect_private(&value, &mut keys);
        keys.sort();
        assert_eq!(keys, vec![vec![0x0a, 0x0b], vec![0xff, 0x00]]);
    }
}
