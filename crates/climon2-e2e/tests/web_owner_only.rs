//! #1365 (spec #1300): another user of the serving machine gets nothing, at
//! the Web layer: the packaged web monitor, the packaged commands and
//! browser stand-ins, with no browser. The scenarios are WREV-07 and
//! WCMD-07 of the web monitor acceptance documents
//! (`docs/for-humans/behaviour/web-monitor/`), which are evidence for the
//! threat model's THR-15. Every expectation is written here from those
//! rows, from the specification's "owner-only files" and from the
//! web-control protocol, never taken from the code under test.
//!
//! No test can be a second user. What another user is kept from is shown
//! by the owner and the permissions of each file, folder and socket, which
//! the harness finds by listing (`climon2_test_term::web::kept`): a file
//! that a later ticket has the web monitor keep is in the list without
//! being named here. The harness makes the same check as it ends the web
//! monitor of every other Web scenario. A row states what is defended and
//! what must be seen.
//!
//! Every program here is started with no umask at all, so a permission
//! that only a umask took away would be seen.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use climon2_platform::runtime::SocketStream;
use climon2_test_term::{
    browser::{Request, Visitor},
    browser_pairing::{Browser, dialog_reads_keys},
    browser_passkey::Device,
    browser_signin::{Heard, NOT_PAIRED, Socket, VIOLATION},
    give_up,
    push_service::{PushService, Subscription},
    sign_in,
    web::{Kept, Kind, WebClock, WebMonitor},
};
use nix::sys::{signal::Signal, stat};
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    io::{Read as _, Write as _},
    path::{Path, PathBuf},
    process::Output,
};
use support::{
    Package,
    library::archive,
    scripted,
    web::{c2, config, next, pair, paired, pairings, quiet, shown_code, terminal, unhurried},
};

/// A device that verifies its user.
const VERIFYING: Device = Device {
    verifies_user: true,
};

/// The host of the push service stand-in's subscriptions, listed.
const LISTED: &str = "web.notifications.extra_push_hosts = [\"push.example.net\"]";

/// Lets this test's programs create files as permissively as a umask
/// allows: what they keep must be the user's alone whatever the umask.
fn permissive() {
    stat::umask(stat::Mode::empty());
}

/// The user this test runs as, who is the web monitor's.
fn user() -> u32 {
    nix::unistd::geteuid().as_raw()
}

/// A web monitor in the package's home on a clock that stands still. A
/// test build's is told of the push service stand-in `service`. A release
/// archive has neither: it runs on the system's clock, and is told of no
/// stand-in.
fn started(package: &Package, service: &PushService) -> WebMonitor {
    if archive() {
        return unhurried(package, "");
    }
    let clock = WebClock::stopped(package.isolation.home().join("web-clock"));
    let mut command = c2(package, &["web"]);
    command.env("CLIMON2_WEB_CLOCK", clock.file());
    for (variable, value) in service.variables() {
        command.env(variable, value);
    }
    WebMonitor::start_on_free_port(&package.isolation, &command, |port| config(port, LISTED))
        .unwrap_or_else(|refused| panic!("c2 web did not start: {refused:?}"))
}

/// The `result` of `request`, which `view` sends: the next `result` it
/// is told.
fn answered(view: &mut Socket, request: &Value) -> Value {
    view.say(&request.to_string());
    loop {
        let message = next(view);
        if message["type"] == "result" {
            return message;
        }
    }
}

fn done(id: u64) -> Value {
    json!({ "type": "result", "id": id, "error": null })
}

/// `c2 web <args>`, run as a script runs it, which succeeds.
fn c2_web(package: &Package, args: &[&str]) -> Output {
    let args: Vec<&str> = ["web"].into_iter().chain(args.iter().copied()).collect();
    let done = scripted(package, "c2", &args);
    assert_eq!(done.status.code(), Some(0), "{done:?}");
    done
}

/// What `kept` holds, each as its name, its kind and its mode: a name is
/// the path inside the home or, for the folder of the command socket and
/// what is in it, `runtime` and the name in it. The log of a run is named
/// `web.log`, whatever its date and its process.
fn named(kept: &[Kept], home: &Path, runtime: &Path) -> Vec<(String, Kind, u32)> {
    let name = |path: &Path| {
        let name = match path.strip_prefix(runtime) {
            Ok(inside) => Path::new("runtime").join(inside),
            Err(_) => path.strip_prefix(home).expect("in the home").to_owned(),
        };
        let name = name
            .to_str()
            .expect("Unicode")
            .trim_end_matches('/')
            .to_owned();
        if name.starts_with("logs/general/web-") {
            "logs/general/web.log".to_owned()
        } else {
            name
        }
    };
    let mut named: Vec<_> = kept
        .iter()
        .map(|kept| (name(&kept.path), kept.kind, kept.mode))
        .collect();
    named.sort();
    named
}

/// Each of `names` as a file with mode 600 or, when it is in `folders`,
/// as a folder with mode 700.
fn private(names: &[&str], folders: &[&str]) -> Vec<(String, Kind, u32)> {
    let mut expected: Vec<_> = names
        .iter()
        .map(|name| {
            if folders.contains(name) {
                ((*name).to_owned(), Kind::Folder, 0o700)
            } else {
                ((*name).to_owned(), Kind::File, 0o600)
            }
        })
        .collect();
    expected.sort();
    expected
}

/// The mode of the file at `path`, and who owns it.
fn mode_and_owner(path: &Path) -> (u32, u32) {
    use std::os::unix::fs::MetadataExt as _;
    let metadata = fs::symlink_metadata(path).expect("the file");
    (metadata.mode() & 0o7777, metadata.uid())
}

/// WREV-07 (P1, P14; "owner-only files"): a web monitor that has paired a
/// browser, added a passkey, given the notification key, taken a
/// subscription, saved a preference and written its log keeps each of
/// those in a file that is its user's with mode 600, in a folder that is
/// its user's with mode 700, and so are its locks, its state file and the
/// folder of its command socket. The list is found by listing, and holds
/// nothing else. The user opens each file. With no umask at all nothing
/// is looser. What the commands write while no web monitor runs is the
/// same.
///
/// A release archive is told of no push service stand-in, and no test
/// contacts a real push service: against one no subscription is made.
#[test]
fn wrev_07_only_the_user_can_open_what_the_web_monitor_keeps() {
    permissive();
    let package = Package::new();
    let service = PushService::start();
    let web = started(&package, &service);
    let home = package.isolation.climon2_home();
    let runtime = web.state().socket.parent().expect("a folder").to_owned();
    let here = format!("http://localhost:{}", web.port());

    let phone = pair(&package, &web, "Phone");
    let mut view = phone.view();
    while next(&mut view)["type"] != "pairing" {}
    // A passkey.
    let begun = answered(&mut view, &json!({ "type": "passkey_begin", "id": 1 }));
    let challenge = begun["challenge"].as_str().expect("a challenge");
    let challenge = URL_SAFE_NO_PAD.decode(challenge).expect("base64url");
    climon2_test_term::blanket::key(&challenge);
    let made = VERIFYING.create(&challenge, &here);
    assert_eq!(
        answered(&mut view, &made.request(2, "Phone's key")),
        done(2)
    );
    // The key that notifications are sent with, and a subscription.
    let key = answered(&mut view, &json!({ "type": "notifications_key", "id": 3 }));
    assert!(key["key"].is_string(), "{key}");
    if !archive() {
        let subscription = Subscription::new("phone");
        let turn_on = json!({
            "type": "notifications_on", "id": 4, "endpoint": subscription.endpoint(),
            "key": subscription.p256dh(), "secret": subscription.auth(),
            "renewal": false,
        });
        assert_eq!(answered(&mut view, &turn_on), done(4));
        let _ = service.awaited(1);
    }
    // A preference.
    let set = json!({ "type": "preference_set", "id": 5, "name": "bell", "value": true });
    assert_eq!(answered(&mut view, &set), done(5));

    // Everything it keeps, while it runs.
    let folders = ["web", "runtime", "logs", "logs/general"];
    let mut files = vec![
        "web",
        "web/browsers.json",
        "web/browsers.lock",
        "web/notification.key",
        "web/passkeys.json",
        "web/passkeys.lock",
        "web/state.json",
        "web/web.lock",
        "logs",
        "logs/general",
        "logs/general/web.log",
        "runtime",
    ];
    if !archive() {
        files.push("web/subscriptions.json");
    }
    let kept = web.kept();
    let mut expected = private(&files, &folders);
    expected.push(("runtime/web.sock".to_owned(), Kind::Socket, 0o700));
    expected.sort();
    assert_eq!(named(&kept, &home, &runtime), expected);
    for kept in &kept {
        assert_eq!(kept.owner, user(), "{}", kept.path.display());
        // The user opens each.
        match kept.kind {
            Kind::File => drop(File::open(&kept.path).expect("the user opens it")),
            Kind::Folder => drop(fs::read_dir(&kept.path).expect("the user lists it")),
            Kind::Socket => drop(SocketStream::connect(&kept.path).expect("the user connects")),
            Kind::Other => panic!("{}", kept.path.display()),
        }
    }
    // The preferences are beside the folder, where the user may also
    // write them by hand: the web monitor wrote this file.
    assert_eq!(
        mode_and_owner(&home.join("web-preferences.toml")),
        (0o600, user())
    );
    drop(view);
    web.stop(Signal::SIGTERM);

    // Stopped, it leaves its state file and its socket behind no more.
    // What a command then writes is the user's alone too.
    c2_web(&package, &["edit", "--name", "Pocket", "Phone"]);
    c2_web(&package, &["list"]);
    assert_eq!(paired(&package)[0]["name"], "Pocket");
    let after = climon2_test_term::web::kept(&home, &runtime.join("web.sock"));
    let gone = ["web/state.json", "runtime/web.sock"];
    expected.retain(|(name, _, _)| !gone.contains(&name.as_str()));
    assert_eq!(named(&after, &home, &runtime), expected);
    assert_eq!(climon2_test_term::web::exposed(&after, user()), [""; 0]);
    package.isolation.assert_clean();
}

/// The one refusal of an answer that signs nobody in: a close with code
/// 4003 and nothing more.
const REFUSAL: [u8; 4] = [0x88, 0x02, 0x0f, 0xa3];

/// The file of paired browsers in the package's home.
fn browsers_file(package: &Package) -> PathBuf {
    package.isolation.climon2_home().join("web/browsers.json")
}

/// WREV-07 (P1, P14; THR-15): the file of paired browsers holds, for each
/// browser, its public key, its name, the address it was paired at and
/// two dates, and nothing else. The browser stand-in that is given the
/// whole file, and no browser's key, signs in as none of them: each value
/// the file holds, presented as a signature or used as a key to sign
/// with, gets the one refusal that every answer gets which signs nobody
/// in. The browsers themselves sign in before and after.
///
/// That no private key is in the file, or in any other file of the home,
/// is also searched for by the harness when the scenario ends: it knows
/// the key of each browser stand-in it made.
#[test]
fn wrev_07_what_the_file_of_paired_browsers_holds_signs_no_browser_in() {
    permissive();
    let package = Package::new();
    let web = unhurried(&package, "");
    let phone = pair(&package, &web, "Phone");
    let laptop = pair(&package, &web, "Laptop");
    assert!(phone.sign_in().is_open_and_quiet());

    // All of the file.
    let before = pairings(&package);
    let file = fs::read(browsers_file(&package)).expect("the file");
    let read: Value = serde_json::from_slice(&file).expect("JSON");
    let top: Vec<_> = read.as_object().expect("an object").keys().collect();
    assert_eq!(top, ["browsers", "version"]);
    let entries = read["browsers"].as_array().expect("browsers");
    assert_eq!(entries.len(), 2);
    for (entry, browser) in entries.iter().zip([&phone, &laptop]) {
        let members: Vec<_> = entry.as_object().expect("an object").keys().collect();
        assert_eq!(
            members,
            ["address", "key", "name", "paired", "shown", "used"]
        );
        // The key is the public one: the 65 bytes of a point.
        assert_eq!(entry["key"], json!(browser.key_text()));
        assert_eq!(browser.public_key().len(), 65);
        assert!(
            entry["paired"].is_u64() && entry["used"].is_u64(),
            "{entry}"
        );
    }

    // The stand-in that holds the file, at the address they were paired
    // at. It needs no key of its own to open the socket.
    let reader = Browser::open(web.addresses()[0]);
    let mut count = 0;
    let mut socket = reader.socket();
    let nonce = socket.challenge();
    for posed in sign_in::posed_from_file(&file, &nonce, socket.address()) {
        // Each answer has a connection and a challenge of its own.
        let mut socket = reader.socket();
        let nonce = socket.challenge();
        let again = sign_in::posed_from_file(&file, &nonce, socket.address());
        let posed = again
            .into_iter()
            .find(|one| one.how == posed.how)
            .expect("the same answer for this challenge");
        socket.say(&posed.answer);
        let closed = socket.closed();
        assert_eq!(closed.close_code(), Some(NOT_PAIRED), "{}", posed.how);
        assert_eq!(closed.bytes, REFUSAL, "{}", posed.how);
        count += 1;
    }
    // Each of the two keys was tried with every value: the whole file,
    // the version, and six of each entry (its key as text and as bytes,
    // its name, its address, its two dates) and the entry whole.
    assert!(count >= 2 * (2 + 2 * 7) * 2, "{count}");

    // Nobody was signed in, removed or added, and the browsers sign in.
    assert_eq!(pairings(&package), before);
    assert!(phone.sign_in().is_open_and_quiet());
    assert!(laptop.sign_in().is_open_and_quiet());
    web.stop(Signal::SIGTERM);
    package.isolation.assert_clean();
}

/// A connection to the command socket at `path`, as a program of this
/// user makes one. Its reads end at the give-up limit.
fn command_socket(path: &Path) -> SocketStream {
    let stream = SocketStream::connect(path).expect("the user connects");
    give_up::limit_socket_reads(&stream);
    stream
}

/// Everything the web monitor sends on `stream` until it closes it.
fn until_closed(mut stream: &SocketStream) -> Vec<u8> {
    let mut sent = Vec::new();
    stream
        .read_to_end(&mut sent)
        .expect("the web monitor closes the connection");
    sent
}

/// Whether the web monitor still holds `stream` and has sent it nothing.
fn held_and_silent(mut stream: &SocketStream) -> bool {
    stream.set_nonblocking(true).expect("no waiting");
    let read = stream.read(&mut [u8::default(); 16]);
    stream.set_nonblocking(false).expect("waiting again");
    matches!(read, Err(error) if error.kind() == std::io::ErrorKind::WouldBlock)
}

/// WCMD-07 (W12): the command socket is a socket of the user's alone, in
/// a folder of the user's alone, and the web monitor listens for browsers
/// on TCP at loopback addresses and nowhere else. A message that is not
/// of the web-control protocol, sent by a program of the user, closes
/// that connection with no answer, and it alone: a pairing that another
/// connection started goes on and pairs its browser, a connection that
/// has said nothing yet is still held, a web view is told nothing, and
/// the next command is served.
#[test]
fn wcmd_07_an_unknown_message_on_the_command_socket_closes_that_connection_alone() {
    permissive();
    let package = Package::new();
    let web = unhurried(&package, "");
    let phone = pair(&package, &web, "Phone");
    let mut view = phone.view();
    while next(&mut view)["type"] != "pairing" {}

    // The socket: the user's alone, as is the folder that holds it.
    let path = web.state().socket.clone();
    let folder = path.parent().expect("a folder");
    assert_eq!(mode_and_owner(folder), (0o700, user()));
    let kept = web.kept();
    let socket = kept.iter().find(|kept| kept.path == path).expect("listed");
    assert_eq!((socket.kind, socket.owner), (Kind::Socket, user()));
    assert_eq!(socket.mode & 0o077, 0, "{:o}", socket.mode);
    // It is no internet socket: those are the loopback listeners.
    assert_eq!(web.listeners(), web.addresses());

    // A pairing under way, and a connection that has said nothing.
    let mut command = terminal(&package, &["web", "pair"]);
    let code = shown_code(&mut command);
    let silent = command_socket(&path);

    let unknown = [
        "{\"type\":\"launch\"}",
        "{\"type\":\"revoke_everything\",\"now\":true}",
        "{\"type\":7}",
        "{\"kind\":\"hello\"}",
        "[\"hello\"]",
        "hello",
        "GET / HTTP/1.1",
        "",
    ];
    for line in unknown {
        let mut stream = command_socket(&path);
        stream.write_all(line.as_bytes()).expect("send");
        stream.write_all(b"\n").expect("send");
        assert_eq!(
            until_closed(&stream).escape_ascii().to_string(),
            "",
            "{line}"
        );
        assert!(held_and_silent(&silent), "{line}");
    }

    // Nothing else was touched.
    assert!(quiet(&mut view));
    assert!(web.log().lines().all(|record| !record.contains("ERROR")));
    let tablet = Browser::open(web.addresses()[0]);
    assert_eq!(tablet.enter(&code, "Tablet")["result"], "waiting");
    command.wait_for_text("[> Cancel <]").expect("the dialog");
    dialog_reads_keys(&mut command);
    command.send("\t").expect("choose Approve");
    command
        .wait_for_text("[> Approve <]")
        .expect("Approve chosen");
    command.send("\r").expect("press Enter");
    assert_eq!(command.wait_exit().expect("the command ends"), 0);
    assert_eq!(paired(&package).len(), 2);
    assert!(tablet.sign_in().is_open_and_quiet());
    assert!(held_and_silent(&silent));
    let list = c2_web(&package, &["list", "-j"]);
    let list: Value = serde_json::from_slice(&list.stdout).expect("JSON");
    assert_eq!(list["browsers"].as_array().map(Vec::len), Some(2), "{list}");
    drop(silent);
    web.stop(Signal::SIGTERM);
    package.isolation.assert_clean();
}

/// WCMD-07 (W12): nothing a browser sends reaches the command socket. A
/// request that names the socket's path, or carries a message of the
/// web-control protocol, gets the refusal of any request for what the web
/// monitor does not have. A paired browser's web view that sends such a
/// message has broken the web view protocol and is closed. No command's
/// work is done by any of it: no pairing starts, nobody is paired or
/// revoked, and the commands themselves are served afterwards.
#[test]
fn wcmd_07_no_request_of_a_browser_reaches_the_command_socket() {
    permissive();
    let package = Package::new();
    let web = unhurried(&package, "");
    let phone = pair(&package, &web, "Phone");
    let before = pairings(&package);
    let started = |web: &WebMonitor| web.log().matches("pairing started").count();
    let begun = started(&web);
    assert_eq!(begun, 1, "the one that paired the phone");
    let host = format!("localhost:{}", web.port());
    let origin = format!("http://{host}");
    let path = web.state().socket.clone();
    let path_text = path.to_str().expect("Unicode");

    let hello = json!({ "type": "hello", "build": phone.build() }).to_string();
    let commands = [
        hello.clone(),
        json!({ "type": "pair", "address": origin }).to_string(),
        "{\"type\":\"reread\"}".to_owned(),
        "{\"type\":\"list\"}".to_owned(),
        "{\"type\":\"status\"}".to_owned(),
        "{\"type\":\"approve\",\"name\":\"Mine\"}".to_owned(),
        "{\"type\":\"cancel\"}".to_owned(),
    ];

    // As requests: at the socket's path, at a file's and at the paths a
    // page does post to.
    let encoded = path_text.replace('/', "%2F");
    let targets = [
        path_text.to_owned(),
        format!("/{encoded}"),
        "/web.sock".to_owned(),
        "/control".to_owned(),
    ];
    for visitor in web.addresses().into_iter().map(Visitor::at) {
        for target in &targets {
            let get = Request::new("GET", target).host(&host);
            let answer = visitor.ask(&get);
            assert_eq!(answer.status, "404 Not Found", "GET {target}");
            assert_eq!(answer.text(), "Not found\n", "GET {target}");
            for command in &commands {
                let lines = format!("{hello}\n{command}\n");
                let post = Request::new("POST", &format!("{target}?build={}", phone.build()))
                    .host(&host)
                    .origin(&origin)
                    .header("Content-Type: application/json")
                    .body(lines.as_bytes());
                let answer = visitor.ask(&post);
                assert_eq!(answer.status, "404 Not Found", "POST {target}: {command}");
                assert_eq!(answer.text(), "Not found\n", "POST {target}: {command}");
            }
        }
    }

    // As messages of a web view, before and after its own `hello`.
    for command in &commands {
        let mut first = phone.sign_in();
        first.say(command);
        assert_eq!(closed_with(&mut first), VIOLATION, "first: {command}");
        let mut view = phone.view();
        while next(&mut view)["type"] != "pairing" {}
        view.say(command);
        assert_eq!(closed_with(&mut view), VIOLATION, "later: {command}");
    }

    // No command's work was done.
    assert_eq!(started(&web), begun, "{}", web.log());
    assert_eq!(pairings(&package), before);
    assert!(phone.sign_in().is_open_and_quiet());
    let list = c2_web(&package, &["list", "-j"]);
    let list: Value = serde_json::from_slice(&list.stdout).expect("JSON");
    assert_eq!(list["browsers"].as_array().map(Vec::len), Some(1), "{list}");
    web.stop(Signal::SIGTERM);
    package.isolation.assert_clean();
}

/// The code `view` is closed with: the next close frame.
fn closed_with(view: &mut Socket) -> u16 {
    loop {
        match view.hear() {
            Heard::Frame(frame) => {
                if let Some(code) = frame.close_code() {
                    return code;
                }
            }
            Heard::Ended => panic!("the socket ended with no close"),
        }
    }
}
