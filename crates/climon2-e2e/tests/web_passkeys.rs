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
//!
//! A passkey is removed by a web view (`passkey_revoke`) and by the
//! packaged `c2 web revoke`, by its passkey ID (resolution #1142, items
//! 2, 4 and 5), with the web monitor running and stopped.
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
use std::{fs, os::unix::fs::PermissionsExt, path::PathBuf, process::Output};
use support::{
    Package, scripted,
    web::{announced, listing, next, pair, pair_at, paired, quiet, unhurried},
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
    // It is announced in the web views that are connected (WTOAST-03).
    let added = format!(
        "Passkey added: \"Phone's key\" ({}) for {here}, in \"Phone\" ({})",
        made.passkey_id(),
        phone.browser_id()
    );
    announced(&mut view, &added);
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

    // One record, which names the passkey and who added it. The start
    // record holds the limits, of passkeys too, and names none.
    let log = web.log();
    let records: Vec<&str> = log
        .lines()
        .filter(|line| line.contains("passkey") && !line.contains("web monitor started"))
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
        // Each is announced.
        let added = format!(
            "Passkey added: \"{name}\" ({}) for {here}, in \"Phone\" ({})",
            made.passkey_id(),
            phone.browser_id()
        );
        announced(&mut view, &added);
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

/// `c2 web revoke <named>`, run as a script runs it.
fn revoke(package: &Package, named: &str) -> Output {
    scripted(package, "c2", &["web", "revoke", named])
}

/// What a failed `revoked` said on stderr, after the climon2 error code.
/// It printed nothing else.
fn refusal(revoked: &Output) -> String {
    assert_eq!(revoked.status.code(), Some(125), "{revoked:?}");
    assert!(revoked.stdout.is_empty(), "{revoked:?}");
    String::from_utf8(revoked.stderr.clone()).expect("UTF-8 on stderr")
}

/// Holds that `revoked` succeeded and said that it removed the passkey
/// `made`, added under `name`, and nothing else.
fn assert_removed(revoked: &Output, name: &str, made: &Created) {
    assert_eq!(revoked.status.code(), Some(0), "{revoked:?}");
    let said = format!(
        "Removed the passkey \"{name}\" (passkey ID {}).\n",
        made.passkey_id()
    );
    assert_eq!(String::from_utf8_lossy(&revoked.stdout), said);
    assert!(revoked.stderr.is_empty(), "{revoked:?}");
}

/// The names of the passkeys that the package's home holds, in order.
fn names(package: &Package) -> Vec<String> {
    let kept = kept(package);
    let names = kept.iter().map(|kept| kept["name"].as_str());
    names.map(|name| name.expect("a name").to_owned()).collect()
}

/// Asks on `view`, as request `id`, for the passkey `made` to be removed,
/// and gives the `result`.
fn removed(view: &mut Socket, id: u64, made: &Created) -> Value {
    let passkey = made.passkey_id();
    answered(
        view,
        &json!({ "type": "passkey_revoke", "id": id, "passkey": passkey }),
    )
}

/// Removing a passkey (C2, C4-5, W9): any paired browser removes one in a
/// web view, by its passkey ID, and `c2 web revoke` removes one from the
/// serving machine, with the web monitor running and stopped. That
/// passkey alone goes, nothing is asked first, and the web monitor that
/// runs knows it no longer from that moment: the next passkey that is
/// begun is not told of it, and it cannot be removed again. No web view
/// is closed. Text that is a paired browser's name and a passkey ID as
/// well revokes neither, and a passkey's name is no way to name it.
#[test]
fn a_passkey_is_removed_by_a_web_view_and_by_the_command_at_once() {
    let package = Package::new();
    let web = unhurried(&package, "");
    let phone = pair(&package, &web, "Phone");
    let laptop = pair(&package, &web, "Laptop");
    let here = here(&web);
    let mut view = opened(&phone);
    let [first, second, third] = [(0, "First"), (2, "Second"), (4, "Third")].map(|(id, name)| {
        let (challenge, _, _) = begun(&mut view, id);
        let made = VERIFYING.create(&challenge, &here);
        assert_eq!(
            answered(&mut view, &made.request(id + 1, name)),
            done(id + 1)
        );
        // Each is announced there.
        let added = format!(
            "Passkey added: \"{name}\" ({}) for {here}, in \"Phone\" ({})",
            made.passkey_id(),
            phone.browser_id()
        );
        announced(&mut view, &added);
        made
    });

    // From a web view of another paired browser.
    let mut other = opened(&laptop);
    assert_eq!(removed(&mut other, 1, &first), done(1));
    let gone = format!(
        "Passkey removed: \"First\" ({}), in \"Laptop\" ({})",
        first.passkey_id(),
        laptop.browser_id()
    );
    for told in [&mut other, &mut view] {
        announced(told, &gone);
    }
    assert_eq!(names(&package), ["Second", "Third"]);
    let (_, _, exclude) = begun(&mut view, 6);
    assert_eq!(
        exclude,
        [second.credential.clone(), third.credential.clone()]
    );
    assert_eq!(removed(&mut other, 2, &first), refused(2, "gone"));

    // From the serving machine, with the web monitor running.
    assert_removed(&revoke(&package, &second.passkey_id()), "Second", &second);
    assert_eq!(names(&package), ["Third"]);
    let gone = format!(
        "Passkey removed: \"Second\" ({}), on this machine",
        second.passkey_id()
    );
    for told in [&mut other, &mut view] {
        announced(told, &gone);
    }
    let (_, _, exclude) = begun(&mut view, 7);
    assert_eq!(exclude, std::slice::from_ref(&third.credential));
    assert_eq!(removed(&mut view, 8, &second), refused(8, "gone"));
    assert!(quiet(&mut view) && quiet(&mut other), "nobody is closed");

    // Its name does not name it, and text that names a browser as well
    // revokes neither.
    let nobody = "climon2: error: no paired browser has the name or the browser ID \"Third\", and \
                  no passkey has that passkey ID\n";
    assert_eq!(refusal(&revoke(&package, "Third")), nobody);
    let namesake = pair(&package, &web, &third.passkey_id());
    let named = format!("\"{}\" ({})", third.passkey_id(), namesake.browser_id());
    for told in [&mut other, &mut view] {
        announced(
            told,
            &format!("Paired {named} at {here}, with a pairing code"),
        );
    }
    let both = format!(
        "climon2: error: \"{id}\" is the passkey ID of the passkey \"Third\", and names a paired \
         browser as well (browser ID {}). Nothing was revoked. A browser is also named by its \
         browser ID\n",
        namesake.browser_id(),
        id = third.passkey_id()
    );
    assert_eq!(refusal(&revoke(&package, &third.passkey_id())), both);
    assert_eq!(names(&package), ["Third"]);
    assert_eq!(paired(&package).len(), 3);
    assert!(namesake.sign_in().is_open_and_quiet(), "it stays paired");
    let revoked = revoke(&package, &namesake.browser_id());
    assert_eq!(revoked.status.code(), Some(0), "{revoked:?}");
    assert_eq!(paired(&package).len(), 2);
    for told in [&mut other, &mut view] {
        announced(told, &format!("Revoked {named} at {here}, on this machine"));
    }

    // One record of the web monitor for the passkey a web view removed,
    // and one for the passkey the command removed while it ran.
    let log = web.log();
    let records: Vec<&str> = log
        .lines()
        .filter(|line| line.contains("passkey removed"))
        .collect();
    assert_eq!(records.len(), 2, "{log}");
    let there = format!(
        "passkey removed passkey=\"Second\" id=\"{}\" by=\"this machine\"",
        second.passkey_id()
    );
    assert!(records[1].ends_with(&there), "{log}");
    let record = format!(
        "passkey removed passkey=\"First\" id=\"{}\" by=\"Laptop\" browser=\"{}\"",
        first.passkey_id(),
        laptop.browser_id()
    );
    assert!(records[0].ends_with(&record), "{log}");

    // With the web monitor stopped.
    web.stop(Signal::SIGTERM);
    assert_removed(&revoke(&package, &third.passkey_id()), "Third", &third);
    assert_eq!(names(&package), [] as [&str; 0]);
    package.isolation.assert_clean();
}

/// P10, at a listed public address (A20-21): a browser that was paired at
/// a public address adds a passkey there, made for that address exactly as
/// it is listed, and the home's file says so. A passkey made for
/// `localhost`, for the other listed address, or for that host name with
/// another scheme or port is refused, and a browser paired at `localhost`
/// adds none that was made for the public address: a passkey is good for
/// the address of the connection that adds it and for no other.
#[test]
fn a_passkey_is_added_at_a_listed_public_address_for_that_address_alone() {
    let package = Package::new();
    let listed = [
        "https://web.example.com".to_owned(),
        "https://tunnel.example.net:8443".to_owned(),
    ];
    let web = unhurried(&package, &listing(&listed));
    let local = here(&web);
    let away = Browser::open_public(web.addresses()[0], "web.example.com");
    assert_eq!(away.origin(), listed[0]);
    pair_at(&package, &away, "Away", &listed[0]);
    let mut view = opened(&away);
    let mut id = 0;
    for elsewhere in [
        local.as_str(),
        listed[1].as_str(),
        "http://web.example.com",
        "https://web.example.com:8443",
        "https://example.com",
    ] {
        let (challenge, _, _) = begun(&mut view, id);
        let made = VERIFYING.create(&challenge, elsewhere);
        let added = answered(&mut view, &made.request(id + 1, "Key"));
        assert_eq!(added, refused(id + 1, "invalid"), "{elsewhere}");
        id += 2;
    }
    assert_eq!(kept(&package), Vec::<Value>::new());
    let (challenge, _, _) = begun(&mut view, id);
    let made = VERIFYING.create(&challenge, &listed[0]);
    assert_eq!(
        answered(&mut view, &made.request(id + 1, "Away's key")),
        done(id + 1)
    );
    let all = kept(&package);
    assert_eq!(all.len(), 1);
    assert_eq!(all, [entry_of(&made, "Away's key", &listed[0], &all[0])]);

    // A browser at localhost adds none that was made for the public
    // address.
    let phone = pair(&package, &web, "Phone");
    let mut near = opened(&phone);
    let (challenge, _, _) = begun(&mut near, 0);
    let made = VERIFYING.create(&challenge, &listed[0]);
    let added = answered(&mut near, &made.request(1, "Phone's key"));
    assert_eq!(added, refused(1, "invalid"));
    assert_eq!(kept(&package), all);
    web.stop(Signal::SIGTERM);
    package.isolation.assert_clean();
}
