//! #1439 (spec #1300, ADR 0025): what the packaged web monitor promises on
//! Windows alone of the two files it sends notifications with, the file of
//! subscriptions and the notification key: WREV-07-W for both (THR-15). And
//! that these and the web monitor's other files are replaced and removed
//! while another program has them open (#2565). The notifications themselves are held for every platform, in
//! `web_notifications.rs`, `web_sending.rs`, `web_looking.rs` and
//! `web_following.rs`.
//!
//! A release archive sends to real push services alone, so these scenarios
//! do not run against one.
#![cfg(windows)]

#[allow(dead_code)]
#[path = "windows/mod.rs"]
mod support;

use climon2_platform::home_lock::{self, Taken};
use climon2_test_term::{
    as_account,
    browser_pairing::Browser,
    browser_signin::Socket,
    give_up,
    push_service::{PushService, Subscription},
    second_account,
    web::{Kept, WebMonitor},
};
use serde_json::{Value, json};
use std::{
    fs::{self, File, OpenOptions},
    io,
    os::windows::fs::OpenOptionsExt as _,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    thread,
};
use support::{
    Package,
    library::archive,
    push::{LISTED, assert_private, private_file, told_again, told_of, turn_on},
    scripted, scripted_with,
    web::{next, pair, paired},
};

climon2_test_term::console_interrupter!();

/// `FILE_SHARE_READ | FILE_SHARE_WRITE`: others may read and write, and
/// neither replace nor remove.
const SHARES_NO_DELETE: u32 = 0x1 | 0x2;

/// The two files, by their names in the `web` folder.
const SUBSCRIPTIONS: &str = "subscriptions.json";
const KEY: &str = "notification.key";
/// The file of paired browsers and the file of passkeys, beside them, and the
/// lock of the first.
const BROWSERS: &str = "browsers.json";
const PASSKEYS: &str = "passkeys.json";
const LOCK: &str = "browsers.lock";

/// The `result` of `request`, which `view` sends.
fn answered(view: &mut Socket, request: &Value) -> Value {
    view.say(&request.to_string());
    result(view)
}

/// The next `result` that `view` is told.
fn result(view: &mut Socket) -> Value {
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

/// A home whose web monitor runs, and one paired browser that turned its
/// notifications on and was sent the test notification.
struct On {
    web: WebMonitor,
    phone: Browser,
    service: PushService,
    /// The `web` folder of the home.
    folder: PathBuf,
    package: Package,
}

impl On {
    fn new() -> Self {
        let package = Package::new();
        let service = PushService::start();
        let web = told_of(&package, &service, LISTED).0;
        let phone = pair(&package, &web, "Phone");
        let mut view = phone.view();
        let on = turn_on(1, &Subscription::new("phone"));
        assert_eq!(answered(&mut view, &on), done(1));
        assert_eq!(service.awaited(1).len(), 1, "the test notification");
        Self {
            web,
            phone,
            service,
            folder: package.isolation.climon2_home().join("web"),
            package,
        }
    }

    /// Its web monitor is stopped and, once `between` has been, started
    /// again at the same port.
    fn again<T>(self, between: impl FnOnce(&Path) -> T) -> (Self, T) {
        self.web.stopped();
        let made = between(&self.folder);
        let web = told_again(&self.package, self.service.variables()).0;
        (Self { web, ..self }, made)
    }
}

/// Lets every account read what is at `path`: what a user might do by hand.
fn let_everyone_read(path: &Path) {
    let done = Command::new("icacls.exe")
        .arg(path)
        .args(["/grant", "*S-1-1-0:R"])
        .output()
        .expect("icacls runs");
    assert!(done.status.success(), "{done:?}");
}

/// Lets everyone read the file at `path`: what is there then.
fn changed(path: &Path) -> Kept {
    let_everyone_read(path);
    let changed = Kept::at(path).expect("the file");
    assert!(changed.exposed().is_some(), "{changed:?}");
    changed
}

/// Holds that `said` names the file `changed`, which is as it was.
fn assert_refused(said: &str, changed: &Kept) {
    let path = fs::canonicalize(&changed.path).expect("it is there");
    let path = path.to_str().expect("Unicode").trim_start_matches(r"\\?\");
    assert!(said.contains(path), "{path} is not named: {said}");
    assert_eq!(Kept::at(&changed.path).as_ref(), Some(changed));
}

/// WREV-07-W (THR-15): the file of subscriptions and the notification key,
/// as the web monitor writes them when a browser turns its notifications
/// on, have exactly the private descriptor, and are still so when a web
/// monitor that started again has replaced the first. The user opens each.
/// A second account opens neither, though it opens a file beside them that
/// everyone may read.
#[test]
fn wrev_07_w_a_second_account_opens_neither_the_subscriptions_nor_the_key() {
    if archive() {
        return;
    }
    let (on, before) = On::new().again(|folder| fs::read(folder.join(SUBSCRIPTIONS)).unwrap());
    let mut view = on.phone.view();
    let hide = json!({ "type": "notifications_hide_names", "id": 1, "hide": true });
    assert_eq!(answered(&mut view, &hide), done(1));
    let files = [SUBSCRIPTIONS, KEY].map(|name| on.folder.join(name));
    assert_ne!(fs::read(&files[0]).unwrap(), before, "it was replaced");
    let kept = on.web.kept();
    for file in &files {
        assert!(kept.iter().any(|kept| kept.path == *file), "{kept:?}");
        assert_private(file);
        File::open(file).expect("the user opens it");
    }

    if let Some((account, password)) = second_account() {
        let shared = on.folder.join("shared.txt");
        fs::write(&shared, "everyone may read this").unwrap();
        let_everyone_read(&shared);
        let (read, denied) = as_account(&account, &password, || {
            (fs::read(&shared), files.each_ref().map(File::open))
        });
        read.expect("the account reads what everyone may");
        for (file, opened) in files.iter().zip(denied) {
            let error = opened.expect_err("the account opens it");
            let kind = error.kind();
            assert_eq!(kind, io::ErrorKind::PermissionDenied, "{file:?}: {error}");
        }
        // Everything in the folder is private when the web monitor stops.
        fs::remove_file(&shared).unwrap();
    }
    drop(view);
    on.web.stopped();
    on.package.isolation.assert_clean();
}

/// WREV-07-W: a file of subscriptions whose access list was changed is
/// refused by its name and left as it was. The web monitor that starts
/// offers no notifications, `c2 web status` says why, and nothing is sent.
#[test]
fn wrev_07_w_changed_subscriptions_are_refused_and_left_as_they_were() {
    if archive() {
        return;
    }
    let (on, changed) = On::new().again(|folder| changed(&folder.join(SUBSCRIPTIONS)));
    let status = scripted(&on.package, "c2", &["web", "status", "-j"]);
    assert_eq!(status.status.code(), Some(0), "{status:?}");
    let status: Value = serde_json::from_slice(&status.stdout).expect("JSON");
    let stands = &status["notifications"];
    assert_eq!(stands["offered"], false, "{stands}");
    assert_refused(stands["why"].as_str().expect("a reason"), &changed);

    let mut view = on.phone.view();
    let setup = next(&mut view);
    assert_eq!(setup["notifications"], false, "{setup}");
    let off = json!({ "type": "notifications_off", "id": 1 });
    let refused = answered(&mut view, &off);
    assert_eq!(refused["error"]["code"], "unavailable", "{refused}");
    assert_refused(stands["why"].as_str().unwrap(), &changed);
    assert_eq!(on.service.received().len(), 1, "nothing more is sent");
    drop(view);
    // The harness holds that everything is private when it stops.
    fs::remove_file(&changed.path).unwrap();
    on.web.stopped();
    on.package.isolation.assert_clean();
}

/// WREV-07-W: a notification key whose access list was changed is refused
/// by its name and left as it was: no browser is given it, and nothing is
/// signed with it. Once the user has removed it, the next browser that asks
/// has a new one made, which is private.
#[test]
fn wrev_07_w_a_changed_notification_key_is_refused_and_left_as_it_was() {
    if archive() {
        return;
    }
    let (on, changed) = On::new().again(|folder| changed(&folder.join(KEY)));
    let old = fs::read(&changed.path).unwrap();
    let mut view = on.phone.view();
    let ask = |id: u64| json!({ "type": "notifications_key", "id": id });
    for (id, request) in [
        (1, ask(1)),
        (2, turn_on(2, &Subscription::new("phone-again"))),
    ] {
        let refused = answered(&mut view, &request);
        assert_eq!(refused["id"], id);
        assert_eq!(refused["error"]["code"], "unavailable", "{refused}");
        let said = refused["error"]["text"].as_str().expect("a reason");
        assert_refused(said, &changed);
    }
    assert_eq!(on.service.received().len(), 1, "nothing more is sent");

    fs::remove_file(&changed.path).unwrap();
    let made = answered(&mut view, &ask(3));
    assert!(made["key"].is_string(), "{made}");
    assert_private(&changed.path);
    assert_ne!(fs::read(&changed.path).unwrap(), old);
    drop(view);
    on.web.stopped();
    on.package.isolation.assert_clean();
}

/// Opens the file at `path` as a program does that lets nobody replace or
/// remove it meanwhile.
fn held(path: &Path) -> File {
    let mut options = OpenOptions::new();
    let options = options.read(true).share_mode(SHARES_NO_DELETE);
    options.open(path).expect("the user opens it")
}

/// Holds that `does` is not over while `holders` have their files open, though
/// another command starts and ends meanwhile, and gives what it came to once
/// they let go. It has begun once there is something at `begun`, and `held` is
/// held of it then.
fn waited_for<T: Send>(
    package: &Package,
    holders: Vec<File>,
    begun: &Path,
    held: impl FnOnce(),
    does: impl FnOnce() -> T + Send,
) -> T {
    thread::scope(|scope| {
        let doing = scope.spawn(does);
        give_up::wait_for("it to begin", || begun.exists().then_some(()));
        held();
        let other = scripted(package, "c2", &["--version"]);
        assert_eq!(other.status.code(), Some(0), "{other:?}");
        assert!(!doing.is_finished(), "it waits for the holder");
        drop(holders);
        doing.join().expect("it ends")
    })
}

/// `c2 web <args>` with no web monitor running, while another program has
/// `files` of the `web` folder open: it waits, and lets go of the lock of the
/// paired browsers meanwhile, which this test then has.
fn commanded(package: &Package, files: &[&str], args: &[&str]) -> Output {
    let folder = package.isolation.climon2_home().join("web");
    let lock = folder.join(LOCK);
    fs::remove_file(&lock).expect("nobody has the lock");
    let files: Vec<_> = files.iter().map(|name| folder.join(name)).collect();
    let free = || {
        give_up::wait_for("the lock while the command waits", || {
            matches!(home_lock::take(&lock), Ok(Taken::Held(_))).then_some(())
        });
        assert!(files.iter().all(|file| file.exists()), "they are held");
    };
    let holders = files.iter().map(|file| held(file)).collect();
    waited_for(package, holders, &lock, free, || {
        scripted(package, "c2", &[&["web"], args].concat())
    })
}

/// ADR 0025, decision 2 (WREV-02): another program of the user has the file
/// of subscriptions open, and lets nobody replace it. The web monitor's
/// change waits for it, and is made whole once it lets go.
#[test]
fn wrev_02_a_file_is_replaced_though_another_program_has_it_open() {
    if archive() {
        return;
    }
    let on = On::new();
    let file = on.folder.join(SUBSCRIPTIONS);
    let mut view = on.phone.view();
    let holder = held(&file);
    let hide = json!({ "type": "notifications_hide_names", "id": 1, "hide": true });
    view.say(&hide.to_string());
    // The new file is beside the old one while its replace is refused.
    give_up::wait_for("the new file of subscriptions", || {
        let mut names = fs::read_dir(&on.folder).unwrap().flatten();
        let new = names.any(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            name.starts_with(".subscriptions.json.") && name.ends_with(".tmp")
        });
        new.then_some(())
    });
    drop(holder);
    assert_eq!(result(&mut view), done(1));
    let text = fs::read(&file).unwrap();
    let kept: Value = serde_json::from_slice(&text).expect("JSON");
    assert_eq!(kept["subscriptions"][0]["hide_names"], true, "{kept}");
    assert_private(&file);
    drop(view);
    on.web.stopped();
    on.package.isolation.assert_clean();
}

/// ADR 0025, decision 2 (#2565): so do a change of the file of paired browsers
/// by a command, and a web monitor that starts where a killed one left its
/// state file.
#[test]
fn wrev_02_paired_browsers_and_the_state_file_are_replaced_though_they_are_open() {
    if archive() {
        return;
    }
    let on = On::new();
    let state = on.folder.join("state.json");
    let left = fs::read_to_string(&state).expect("a web monitor runs");
    on.web.stopped();

    let edit = ["edit", "Phone", "--name", "Tablet"];
    let edited = commanded(&on.package, &[BROWSERS], &edit);
    assert_eq!(edited.status.code(), Some(0), "{edited:?}");
    let now = paired(&on.package);
    assert_eq!((now.len(), &now[0]["name"]), (1, &json!("Tablet")));
    assert_private(&on.folder.join(BROWSERS));

    private_file(&state, &left);
    let holders = vec![held(&state)];
    let fresh = on.folder.join("state.json.new");
    let still = || assert_eq!(fs::read_to_string(&state).unwrap(), left);
    let variables = on.service.variables();
    let web = waited_for(&on.package, holders, &fresh, still, || {
        told_again(&on.package, variables).0
    });
    assert_ne!(fs::read_to_string(&state).unwrap(), left);
    assert_private(&state);
    web.stopped();
    on.package.isolation.assert_clean();
}

/// ADR 0025, decision 2 (WREV-02, #2565): `c2 web revoke --all` waits for a
/// program that has any of the four files open, with no web monitor running,
/// and all are gone when it returns. One that is held for as long as the
/// command waits makes it fail and say so, and the others are gone.
#[test]
fn wrev_02_everything_is_revoked_though_another_program_has_the_files_open() {
    if archive() {
        return;
    }
    let on = On::new();
    on.web.stopped();
    let all = [BROWSERS, PASSKEYS, SUBSCRIPTIONS, KEY];
    let there = |name: &&str| on.folder.join(name).exists();
    // What a file holds does not keep it from going.
    let filled = || {
        for name in all.iter().filter(|name| !there(name)) {
            private_file(&on.folder.join(name), "{}");
        }
    };
    let each = all.iter().map(std::slice::from_ref);
    for files in [&all[..]].into_iter().chain(each) {
        filled();
        let revoked = commanded(&on.package, files, &["revoke", "--all"]);
        assert_eq!(revoked.status.code(), Some(0), "{files:?}: {revoked:?}");
        assert!(!all.iter().any(&there), "{files:?}");
    }

    filled();
    let browsers = on.folder.join(BROWSERS);
    let holder = held(&browsers);
    // The test refuses it, so a test build waits as long as the user's does.
    let refused = [("CLIMON2_KEY_FILE_REFUSED", browsers.as_path())];
    let args = ["web", "revoke", "--all"];
    let failed = scripted_with(&on.package, "c2", &args, Stdio::piped(), &refused);
    assert_eq!(failed.status.code(), Some(125), "{failed:?}");
    let said = String::from_utf8_lossy(&failed.stderr);
    assert!(said.contains("not everything could be removed"), "{said}");
    let left: Vec<_> = all.iter().filter(|name| there(name)).collect();
    assert_eq!(left, [&BROWSERS]);
    drop(holder);
    fs::remove_file(&browsers).unwrap();
    on.package.isolation.assert_clean();
}
