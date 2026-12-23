//! #1361 (spec #1300): a passkey that a paired browser adds in a web
//! view, at the Web layer: the packaged web monitor and browser
//! stand-ins, real programs, no browser. The scenarios are the passkey
//! half of WLIM-03 of the web monitor acceptance documents
//! (`docs/for-humans/behaviour/web-monitor/`) and, as a supplement to
//! WSIGN-10, whose own layer is the page, what the web monitor does with
//! a passkey: it keeps one only when its device verified the user. Every
//! expectation is written here from those rows, from resolutions #236
//! (item 10), #1134 (item 14) and #1143 (item 9) and from the web view
//! protocol's Adding a passkey, never taken from the code under test:
//! each passkey is made by the stand-in's own device
//! (`climon2_test_term::browser_passkey`), which writes what a browser
//! returns byte by byte. Nothing here needs time to pass.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use climon2_test_term::{
    blanket,
    browser_pairing::Browser,
    browser_passkey::{Created, Device},
    browser_signin::{Socket, VIOLATION},
    web::WebMonitor,
};
use nix::sys::signal::Signal;
use serde_json::{Value, json};
use std::{fs, os::unix::fs::PermissionsExt, path::PathBuf};
use support::{
    Package,
    web::{next, pair, quiet, unhurried},
};

/// A device that verifies its user, and one that does not.
const VERIFYING: Device = Device {
    verifies_user: true,
};
const UNVERIFYING: Device = Device {
    verifies_user: false,
};

/// The address the web monitor is served at, as a browser names it.
fn here(web: &WebMonitor) -> String {
    format!("http://localhost:{}", web.port())
}

fn done(id: u64) -> Value {
    json!({ "type": "result", "id": id, "error": null })
}

/// The `result` of a request that was refused with `code` and no reason.
fn refused(id: u64, code: &str) -> Value {
    json!({ "type": "result", "id": id, "error": { "code": code, "text": null } })
}

/// A web view of `browser` that has read everything it is told first:
/// its `pairing` comes last.
fn opened(browser: &Browser) -> Socket {
    let mut view = browser.view();
    while next(&mut view)["type"] != "pairing" {}
    view
}

/// The `result` of `request`, which `view` sends: the next message it is
/// told.
fn answered(view: &mut Socket, request: &Value) -> Value {
    view.say(&request.to_string());
    next(view)
}

/// What a `passkey_begin` with the number `id` gives `view`: the
/// challenge, the bytes a device knows the user by, and the credential
/// IDs that are kept. Its `result` holds exactly these.
fn begun(view: &mut Socket, id: u64) -> (Vec<u8>, Vec<u8>, Vec<Vec<u8>>) {
    let result = answered(view, &json!({ "type": "passkey_begin", "id": id }));
    let bytes = |text: &Value| {
        let text = text.as_str().expect("base64url text");
        URL_SAFE_NO_PAD.decode(text).expect("base64url")
    };
    let (challenge, user) = (bytes(&result["challenge"]), bytes(&result["user"]));
    let exclude = result["exclude"].as_array().expect("a list");
    let exclude: Vec<Vec<u8>> = exclude.iter().map(bytes).collect();
    let expected = json!({ "type": "result", "id": id, "error": null,
        "challenge": result["challenge"], "user": result["user"], "exclude": result["exclude"] });
    assert_eq!(result, expected);
    assert_eq!((challenge.len(), user.len()), (32, 16));
    // The blanket check looks for it wherever the run wrote.
    blanket::key(&challenge);
    (challenge, user, exclude)
}

/// The file of passkeys in the package's home.
fn file(package: &Package) -> PathBuf {
    package.isolation.climon2_home().join("web/passkeys.json")
}

/// The passkeys the package's home holds in its file.
fn kept(package: &Package) -> Vec<Value> {
    let text = fs::read(file(package)).expect("the file of passkeys");
    let file: Value = serde_json::from_slice(&text).expect("JSON");
    assert_eq!(file["version"], 1);
    file["passkeys"].as_array().expect("passkeys").clone()
}

/// The passkey `made` as the file holds it once it was added at `address`
/// under `name`: its public part, and when it was added, which `entry`
/// says.
fn entry_of(made: &Created, name: &str, address: &str, entry: &Value) -> Value {
    assert!(entry["added"].as_u64().is_some_and(|added| added > 0));
    json!({
        "credential": URL_SAFE_NO_PAD.encode(&made.credential),
        "key": URL_SAFE_NO_PAD.encode(&made.public),
        "name": name,
        "address": address,
        "added": entry["added"],
    })
}

/// WSIGN-10 at the Web layer, as a supplement (P3, P10, W9): a paired
/// browser begins a passkey in a web view and is given a challenge. The
/// passkey of a device that did not verify its user is refused and
/// nothing is kept. The passkey of a device that did is added: the home
/// holds its public part alone, in a file only its user can read, and
/// every browser that begins one afterwards is told its credential ID.
/// A challenge adds one passkey and no second, a passkey made at another
/// address is refused, a connection that did not sign in begins nothing,
/// and no request acts for another browser.
#[test]
fn wsign_10_a_web_view_adds_a_passkey_only_when_its_device_verified_the_user() {
    let package = Package::new();
    let web = unhurried(&package, "");
    let phone = pair(&package, &web, "Phone");
    let laptop = pair(&package, &web, "Laptop");
    let here = here(&web);

    // Nothing that has not signed in begins one.
    let mut unsigned = phone.socket();
    let _ = unsigned.challenge();
    unsigned.say("{\"type\":\"passkey_begin\",\"id\":1}");
    assert!(unsigned.closed().close_code().is_some());
    assert!(!file(&package).exists());

    // A device that does not verify its user.
    let mut view = opened(&phone);
    let (challenge, user, exclude) = begun(&mut view, 1);
    assert_eq!(exclude, Vec::<Vec<u8>>::new());
    let unverified = UNVERIFYING.create(&challenge, &here);
    let added = answered(&mut view, &unverified.request(2, "Phone's key"));
    assert_eq!(added, refused(2, "invalid"));
    assert_eq!(kept(&package), Vec::<Value>::new());
    // Its challenge is spent: the same device, verifying now, adds
    // nothing with it.
    let late = VERIFYING.create(&challenge, &here);
    let added = answered(&mut view, &late.request(3, "Phone's key"));
    assert_eq!(added, refused(3, "invalid"));

    // A device that does.
    let (challenge, again, _) = begun(&mut view, 4);
    assert_eq!(again, user, "one value for the home");
    let made = VERIFYING.create(&challenge, &here);
    assert_eq!(
        answered(&mut view, &made.request(5, "Phone's key")),
        done(5)
    );
    let all = kept(&package);
    assert_eq!(all.len(), 1);
    assert_eq!(all, [entry_of(&made, "Phone's key", &here, &all[0])]);
    let mode = fs::metadata(file(&package)).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
    // The challenge added one passkey, and adds no second.
    let second = VERIFYING.create(&challenge, &here);
    let added = answered(&mut view, &second.request(6, "Second"));
    assert_eq!(added, refused(6, "invalid"));

    // It is listed for every browser that begins one from now on.
    let mut other = opened(&laptop);
    let (challenge, theirs, exclude) = begun(&mut other, 1);
    assert_eq!(theirs, user);
    assert_eq!(exclude, std::slice::from_ref(&made.credential));
    // A passkey made for the page of another address is refused.
    let elsewhere = VERIFYING.create(&challenge, "https://buildbox.example.net");
    let added = answered(&mut other, &elsewhere.request(2, "Laptop's key"));
    assert_eq!(added, refused(2, "invalid"));
    // No request names a browser, so none acts for another: one that
    // tries is a protocol violation.
    let (challenge, _, _) = begun(&mut other, 3);
    let mut naming = VERIFYING
        .create(&challenge, &here)
        .request(4, "Laptop's key");
    naming["browser"] = json!(phone.browser_id());
    other.say(&naming.to_string());
    assert_eq!(other.closed().close_code(), Some(VIOLATION));
    assert_eq!(kept(&package), all);
    assert!(quiet(&mut view), "the other web view was told nothing");

    // One record, which names the passkey and who added it.
    let log = web.log();
    let records: Vec<&str> = log
        .lines()
        .filter(|line| line.contains("passkey"))
        .collect();
    assert_eq!(records.len(), 1, "{log}");
    let record = format!(
        "passkey added passkey=\"Phone's key\" id=\"{}\" by=\"Phone\" browser=\"{}\" address=\"{here}\"",
        made.passkey_id(),
        phone.browser_id()
    );
    assert!(records[0].ends_with(&record), "{log}");
    web.stop(Signal::SIGTERM);
    package.isolation.assert_clean();
}

/// WLIM-03, the passkey half (M14): 32 passkeys are added. A 33rd is
/// refused when it is begun, with `full`, which the page says as "revoke
/// one first". Nothing is removed to make room: the 32 are kept as they
/// were.
#[test]
fn wlim_03_a_33rd_passkey_is_refused_when_it_is_begun() {
    let package = Package::new();
    let web = unhurried(&package, "");
    let phone = pair(&package, &web, "Phone");
    let here = here(&web);
    let mut view = opened(&phone);
    let mut credentials = Vec::new();
    for count in 0..32 {
        let (challenge, _, exclude) = begun(&mut view, 2 * count);
        assert_eq!(exclude, credentials, "passkey {count}");
        let made = VERIFYING.create(&challenge, &here);
        let name = format!("Key {count}");
        let added = answered(&mut view, &made.request(2 * count + 1, &name));
        assert_eq!(added, done(2 * count + 1), "passkey {count}");
        credentials.push(made.credential);
    }
    let all = kept(&package);
    assert_eq!(all.len(), 32);

    let full = answered(&mut view, &json!({ "type": "passkey_begin", "id": 100 }));
    assert_eq!(full, refused(100, "full"));
    // Without a challenge nothing is added either.
    let unasked = VERIFYING.create(&[0; 32], &here);
    let added = answered(&mut view, &unasked.request(101, "One more"));
    assert_eq!(added, refused(101, "invalid"));
    assert_eq!(kept(&package), all, "nothing was removed or added");
    let names: Vec<String> = all.iter().map(|kept| kept["name"].to_string()).collect();
    let expected: Vec<String> = (0..32).map(|count| format!("\"Key {count}\"")).collect();
    assert_eq!(names, expected);
    assert!(quiet(&mut view));
    web.stop(Signal::SIGTERM);
    package.isolation.assert_clean();
}
