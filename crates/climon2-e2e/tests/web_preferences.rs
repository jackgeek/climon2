//! #1345 (spec #1300): the web view preferences at the Web layer: the
//! packaged web monitor and browser stand-ins, with no browser. The
//! scenarios are WPREF-01 to WPREF-03 of the web monitor acceptance
//! documents (`docs/for-humans/behaviour/web-monitor/`). Every expectation
//! is written here from those rows, the web view preferences page and the
//! web view protocol.

#[cfg(unix)]
#[allow(dead_code)]
mod support;
#[cfg(windows)]
#[allow(dead_code)]
#[path = "windows/mod.rs"]
mod support;

use climon2_test_term::{
    browser_signin::{Socket, VIOLATION},
    web::{Kept, WebMonitor, lines},
};
use serde_json::{Value, json};
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::{
    fs,
    path::{Path, PathBuf},
};
use support::{
    Package,
    web::{next, pair, unhurried},
};

#[cfg(windows)]
climon2_test_term::console_interrupter!();

/// The preferences file of the package's home.
fn file(package: &Package) -> PathBuf {
    package
        .isolation
        .climon2_home()
        .join("web-preferences.toml")
}

/// The next `preferences` message `view` is told.
fn preferences(view: &mut Socket) -> Value {
    loop {
        let message = next(view);
        if message["type"] == "preferences" {
            return message;
        }
    }
}

/// Asks on `view` for the preference `name` to be `value`, as request `id`,
/// and returns the error of its `result`.
fn set(view: &mut Socket, id: u64, name: &str, value: &Value) -> Value {
    let set = json!({ "type": "preference_set", "id": id, "name": name, "value": value });
    view.say(&set.to_string());
    loop {
        let message = next(view);
        if message["type"] == "result" {
            assert_eq!(message["id"], id);
            return message["error"].clone();
        }
    }
}

/// The lines `web` printed and the records of its log, once it stopped.
fn left(web: WebMonitor) -> (Vec<String>, String) {
    let log = web.log_file();
    let printed = web.stopped();
    let printed = [printed.stdout, printed.stderr].concat();
    (lines(&printed), fs::read_to_string(log).unwrap())
}

/// Whether the file at `path` is its user's alone.
fn is_private(path: &Path) -> bool {
    let file = Kept::at(path).expect("the file");
    #[cfg(unix)]
    return file.mode == 0o600;
    #[cfg(windows)]
    file.exposed().is_none()
}

/// Lets others than its user read the file at `path`, which the user wrote.
#[cfg(unix)]
fn let_others_read(path: &Path) {
    fs::set_permissions(path, PermissionsExt::from_mode(0o644)).unwrap();
}

/// As on macOS and Linux: everyone may read it.
#[cfg(windows)]
fn let_others_read(path: &Path) {
    icacls(path, &["/grant", "*S-1-1-0:R"]);
}

/// Does `meanwhile` while nothing can be made in the folder `folder`.
#[cfg(unix)]
fn unwritable<T>(folder: &Path, meanwhile: impl FnOnce() -> T) -> T {
    let was = fs::metadata(folder).unwrap().permissions();
    fs::set_permissions(folder, PermissionsExt::from_mode(0o500)).unwrap();
    let done = meanwhile();
    fs::set_permissions(folder, was).unwrap();
    done
}

/// As on macOS and Linux: everyone is denied making a file or a folder
/// there, the user too.
#[cfg(windows)]
fn unwritable<T>(folder: &Path, meanwhile: impl FnOnce() -> T) -> T {
    icacls(folder, &["/deny", "*S-1-1-0:(WD,AD)"]);
    let done = meanwhile();
    icacls(folder, &["/remove:d", "*S-1-1-0"]);
    done
}

/// Has Windows' own tool change the access list of what is at `path`.
#[cfg(windows)]
fn icacls(path: &Path, change: &[&str]) {
    let mut icacls = std::process::Command::new("icacls.exe");
    let done = icacls.arg(path).args(change).output();
    let done = done.expect("icacls runs");
    assert!(done.status.success(), "{done:?}");
}

/// Why a file cannot be made in a folder that is [`unwritable`], as the
/// system says it.
const DENIED: &str = if cfg!(windows) {
    "Access is denied"
} else {
    "Permission denied"
};

/// WPREF-01 (F1-2, F8, C28-30): each preference changed in one web view is
/// told at once to a web view of another browser. Both get the same set
/// when they are opened again, and so does a browser paired after that, and
/// all of it is there after a restart. A release archive runs all of it on
/// the system's clock, as it does the other two.
#[test]
fn wpref_01_one_shared_set_is_applied_at_once_and_kept() {
    let changes = [
        ("key_mode", json!("prefixed")),
        ("sidebar", json!("closed")),
        ("sidebar_width", json!(320)),
        ("annotations_height", json!(180)),
        ("drawers_hidden", json!(true)),
        ("font_size_wide", json!(16)),
        ("font_size_phone", json!(10)),
        ("key_row", json!(["Esc", "F5", "|", "web.settings"])),
        ("bell", json!(true)),
        ("first_run_hint_shown", json!(true)),
        ("strip_decorations", json!(false)),
        ("screen_reader_mode", json!(true)),
        ("minimum_contrast", json!(true)),
        ("phone_zoom", json!(true)),
    ];
    let package = Package::new();
    let web = unhurried(&package, "");
    let (laptop, phone) = (
        pair(&package, &web, "Laptop"),
        pair(&package, &web, "Phone"),
    );
    let (mut here, mut there) = (laptop.view(), phone.view());
    let mut expected = preferences(&mut here);
    assert_eq!(preferences(&mut there), expected);
    assert_eq!(
        expected.as_object().unwrap().len(),
        changes.len() + 1,
        "every preference, and the type: {expected}"
    );
    assert!(!file(&package).exists());
    for (id, (name, value)) in (1..).zip(&changes) {
        assert_ne!(&expected[name], value, "{name}");
        expected[name] = value.clone();
        assert_eq!(set(&mut here, id, name, value), Value::Null, "{name}");
        assert_eq!(preferences(&mut here), expected, "{name}");
        assert_eq!(preferences(&mut there), expected, "{name}");
    }
    assert!(is_private(&file(&package)));
    drop((here, there));
    let tablet = pair(&package, &web, "Tablet");
    for browser in [&laptop, &phone, &tablet] {
        assert_eq!(preferences(&mut browser.view()), expected);
    }
    let (_, log) = left(web);
    assert!(!log.contains("web view preference"), "{log}");
    let web = unhurried(&package, "");
    let again = pair(&package, &web, "Again");
    assert_eq!(preferences(&mut again.view()), expected);
    web.stopped();
    package.isolation.assert_clean();
}

/// WPREF-02 (F12-13, F18, C28): a file that is not TOML and one without a
/// version give defaults; one with a wrong field gives that field alone its
/// default. Each problem is one line and one record, without what the file
/// holds. The file is as it was until a choice changes; then a field this
/// release does not know is still there, and only the user can read it.
#[test]
fn wpref_02_a_file_with_mistakes_is_used_as_far_as_it_goes() {
    let package = Package::new();
    let web = unhurried(&package, "");
    let defaults = preferences(&mut pair(&package, &web, "Phone").view());
    let (printed, log) = left(web);
    assert!(!printed.concat().contains("preferences"), "{printed:?}");
    assert!(!log.contains("web view preferences"), "{log}");
    assert!(!file(&package).exists(), "a missing file stays so");

    let wrong = "version = 1 # mine\nsidebar = \"secret\"\nlater = \"secret\"\nbell = true\n";
    let version = "version is missing or not a whole number of at least 1";
    let sidebar = "sidebar must be \"expanded\" or \"collapsed\" or \"closed\"";
    for (text, problem, bell) in [
        ("version = 1\nbell = secret\n", "not TOML: ", false),
        ("bell = true\nlater = \"secret\"\n", version, false),
        (wrong, sidebar, true),
    ] {
        fs::write(file(&package), text).unwrap();
        let_others_read(&file(&package));
        assert!(!is_private(&file(&package)));
        let web = unhurried(&package, "");
        let mut view = pair(&package, &web, "Phone").view();
        let mut expected = defaults.clone();
        expected["bell"] = json!(bell);
        assert_eq!(preferences(&mut view), expected);
        assert_eq!(fs::read_to_string(file(&package)).unwrap(), text);
        assert_eq!(set(&mut view, 1, "phone_zoom", &json!(true)), Value::Null);
        assert!(is_private(&file(&package)));
        if bell {
            let kept = format!("{text}phone_zoom = true\n");
            assert_eq!(fs::read_to_string(file(&package)).unwrap(), kept);
        }
        let (printed, log) = left(web);
        let said = format!("web view preferences: {problem}");
        let said: Vec<_> = printed.iter().filter(|line| line.contains(&said)).collect();
        assert_eq!(said.len(), 1, "{printed:?}");
        assert!(said[0].ends_with("; using defaults"), "{said:?}");
        let records = log
            .lines()
            .filter(|record| record.contains("web view preferences"));
        assert_eq!(records.count(), 1, "{log}");
        assert!(!printed.concat().contains("secret"), "{printed:?}");
        assert!(!log.contains("secret"), "{log}");
    }
    package.isolation.assert_clean();
}

/// WPREF-03 (F19): in a home that cannot be written to, a changed
/// preference is answered `not_saved`, with why, and holds: every web view
/// has it, one that connects later too. Made again once the home can be
/// written to, it is saved. What names no preference closes the socket.
#[test]
fn wpref_03_a_choice_that_cannot_be_saved_holds_for_the_run() {
    let package = Package::new();
    let web = unhurried(&package, "");
    let browser = pair(&package, &web, "Phone");
    let (mut view, mut other) = (browser.view(), browser.view());
    preferences(&mut view);
    preferences(&mut other);
    let home = package.isolation.climon2_home();
    let (error, later) = unwritable(&home, || {
        let error = set(&mut view, 1, "bell", &json!(true));
        (error, preferences(&mut browser.view()))
    });
    assert_eq!(error["code"], "not_saved", "{error}");
    let why = error["text"].as_str().unwrap();
    assert!(why.contains(DENIED), "{why}");
    for told in [preferences(&mut view), preferences(&mut other), later] {
        assert_eq!(told["bell"], true);
    }
    assert!(!file(&package).exists());
    assert_eq!(set(&mut view, 2, "bell", &json!(true)), Value::Null);
    let saved = fs::read_to_string(file(&package)).unwrap();
    assert!(saved.contains("bell = true\n"), "{saved}");

    // A new web view, which no ping is due for yet on a release archive.
    let mut wrong = browser.view();
    preferences(&mut wrong);
    assert_eq!(
        next(&mut wrong)["type"],
        "pairing",
        "the last it is told first"
    );
    wrong.say("{\"type\":\"preference_set\",\"id\":1,\"name\":\"version\",\"value\":2}");
    assert_eq!(wrong.closed().close_code(), Some(VIOLATION));
    assert_eq!(fs::read_to_string(file(&package)).unwrap(), saved);
    let (_, log) = left(web);
    let records = log
        .lines()
        .filter(|record| record.contains("web view preference not saved"));
    assert_eq!(records.count(), 1, "{log}");
    package.isolation.assert_clean();
}
