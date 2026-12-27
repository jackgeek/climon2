//! #1329 (spec #1300, ADR 0021): the page's build, and the program that
//! holds what it built. These tests include the build script's own
//! modules (`builder/bun.rs`, `builder/page.rs`), so they run the build that
//! `build.rs` runs, with the pinned Bun (`tests/bun.rs` has its tests).
//!
//! WREQ-18 at Contract: two builds of the same files give the same build,
//! a changed file gives another, the bundle holds xterm.js 6.0.0 and its
//! two addons beside climon2's own code and nothing else, their licences
//! are in the notices, and no source map is served. Every expectation is
//! written here from the acceptance row, ADR 0021 and the packages' own
//! files, never taken from the build under test.
#![cfg(unix)]

#[path = "../builder/bun.rs"]
mod bun;
mod installed;
#[path = "../builder/page.rs"]
mod page;
#[allow(dead_code)]
mod support;

use climon2_test_term::{
    Isolation,
    web::{self, Answer, WebMonitor},
};
use nix::sys::signal::Signal;
use std::{
    collections::BTreeSet,
    fs, io,
    path::{Path, PathBuf},
};
use support::{held, pinned_bun, scratch, sha256};

const CRATE: &str = env!("CARGO_MANIFEST_DIR");
const NOTICES: &str = include_str!("../../../pins/THIRD-PARTY-NOTICES.txt");
const FONT_PIN: &str = include_str!("../../../pins/jetbrains-mono.txt");

fn xterm_pin() -> PathBuf {
    Path::new(CRATE).join("../../pins/xterm.txt")
}

/// The crate's page, built in a folder of the test's own.
fn built(name: &str) -> page::Built {
    let page = Path::new(CRATE).join("page");
    page::build(&pinned_bun(), &page, &xterm_pin(), &scratch(name)).expect("the page builds")
}

/// A copy of the page's sources that a test may change, and where it is
/// built.
struct Changed {
    page: PathBuf,
    work: PathBuf,
}

impl Changed {
    fn new(name: &str) -> Self {
        let folder = scratch(name);
        let page = folder.join("sources");
        // A copy of every file, whatever links lead to it: a test changes
        // the copy, never the page's own sources.
        page::copy_all(&Path::new(CRATE).join("page"), &page).unwrap();
        // Packages a developer installed beside the sources are no source.
        let _ = fs::remove_dir_all(page.join("node_modules"));
        Self {
            page,
            work: folder.join("work"),
        }
    }

    /// Replaces `from` with `to` in the source file `file`.
    fn replace(&self, file: &str, from: &str, to: &str) {
        let path = self.page.join(file);
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains(from), "{file} has no {from:?}");
        fs::write(path, text.replace(from, to)).unwrap();
    }

    fn build(&self, pins: &Path) -> io::Result<page::Built> {
        page::build(&pinned_bun(), &self.page, pins, &self.work)
    }
}

/// Every file below `folder`, by its path below it, with its SHA-256.
fn tree(folder: &Path) -> BTreeSet<(String, String)> {
    let mut files = BTreeSet::new();
    let mut folders = vec![folder.to_owned()];
    while let Some(next) = folders.pop() {
        for entry in fs::read_dir(next).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else {
                let below = path.strip_prefix(folder).unwrap().to_str().unwrap();
                files.insert((below.to_owned(), sha256(&fs::read(&path).unwrap())));
            }
        }
    }
    files
}

/// WREQ-18 (A2): two builds of the same files, in two folders, give the
/// same build and the same bytes of every file. A changed page file gives
/// another build, and a new name to that file alone.
#[test]
fn wreq_18_the_same_files_give_the_same_build_and_a_changed_file_gives_another() {
    let (first, second) = (built("same-1"), built("same-2"));
    assert_ne!(first.folder, second.folder);
    assert_eq!(first.build.len(), 16);
    assert!(first.build.bytes().all(|byte| byte.is_ascii_hexdigit()));
    assert_eq!(first.build, second.build);
    assert_eq!(first.paths, second.paths);
    assert_eq!(
        tree(&first.folder.join("site")),
        tree(&second.folder.join("site"))
    );
    // Each gzip copy names Unix as the system that made it, wherever it was
    // made (RFC 1952): no system's own number is in the page.
    for file in held(&first.folder.join("site/assets")) {
        if file.ends_with(".gz") {
            let copy = fs::read(first.folder.join("site/assets").join(&file)).unwrap();
            assert_eq!(copy[9], 3, "{file}");
        }
    }
    // The program under test holds this build.
    assert_eq!(climon2_web::BUILD, first.build);

    let changed = Changed::new("changed-file");
    changed.replace("src/main.css", "margin: 0;", "margin: 1px;");
    let other = changed.build(&xterm_pin()).unwrap();
    assert_ne!(other.build, first.build);
    let renamed: Vec<_> = other
        .paths
        .iter()
        .filter(|path| !first.paths.contains(path))
        .collect();
    assert_eq!(renamed.len(), 1, "{renamed:?}");
    assert!(renamed[0].starts_with("/assets/main.") && renamed[0].ends_with(".css"));
    assert_eq!(other.paths.len(), first.paths.len());
    // The document names the stylesheet by its new name, and states the
    // new build.
    let document = fs::read_to_string(other.file("/")).unwrap();
    assert!(
        document.contains(&format!("href=\"{}\"", renamed[0])),
        "{document}"
    );
    assert!(
        document.contains(&format!("data-build=\"{}\"", other.build)),
        "{document}"
    );

    // A change to the document alone changes the build too.
    let changed = Changed::new("changed-document");
    changed.replace(
        "src/index.html",
        "<title>🔗 climon2</title>",
        "<title>climon 2</title>",
    );
    let other = changed.build(&xterm_pin()).unwrap();
    assert_ne!(other.build, first.build);
    assert_eq!(other.paths, first.paths);
}

/// WREQ-18 (A4-5): beside climon2's own code, the script and the
/// stylesheet hold xterm.js 6.0.0 and its fit and unicode11 addons and nothing
/// else. The page names exactly those three packages, each at one exact version, and
/// the lockfile holds no other.
#[test]
fn wreq_18_only_xterm_js_and_its_two_addons_are_in_the_bundle() {
    let built = built("bundle");
    let inputs = fs::read_to_string(built.folder.join("inputs.txt")).unwrap();
    let (own, packaged): (Vec<_>, Vec<_>) =
        inputs.lines().partition(|input| input.starts_with("src/"));
    assert_eq!(
        own,
        [
            "src/acted.ts",
            "src/admitting.ts",
            "src/alternate.ts",
            "src/annotating.ts",
            "src/annotation-text.ts",
            "src/annotations-drawer.ts",
            "src/annotations-sheet.css",
            "src/annotations.css",
            "src/announced.ts",
            "src/area-buttons.ts",
            "src/areas.ts",
            "src/attempts.ts",
            "src/awake.ts",
            "src/bar.ts",
            "src/bell.ts",
            "src/browser-keys.ts",
            "src/browsers-panel.ts",
            "src/browsing.ts",
            "src/bytes.ts",
            "src/checked.ts",
            "src/choices.ts",
            "src/chords.ts",
            "src/clipboard.ts",
            "src/code.ts",
            "src/colour-picker.ts",
            "src/colouring.ts",
            "src/colours.ts",
            "src/commands.ts",
            "src/compose-panel.ts",
            "src/composer.ts",
            "src/connection.ts",
            "src/copy-grid.ts",
            "src/copy-panel.ts",
            "src/copying.ts",
            "src/credential.ts",
            "src/delete-panel.ts",
            "src/delete.ts",
            "src/drawer-height.ts",
            "src/edge.ts",
            "src/emulator.ts",
            "src/failing.ts",
            "src/finger.ts",
            "src/first-run.ts",
            "src/fit.ts",
            "src/following.ts",
            "src/font-buttons.ts",
            "src/foreign.ts",
            "src/forgetting.ts",
            "src/frame.ts",
            "src/frozen.ts",
            "src/full-screen.ts",
            "src/gestures.ts",
            "src/header.ts",
            "src/history-pane.ts",
            "src/history.ts",
            "src/hold.ts",
            "src/in-place.ts",
            "src/input.ts",
            "src/items.ts",
            "src/jump.ts",
            "src/key-row.css",
            "src/key-row.ts",
            "src/keys-panel.css",
            "src/keys-panel.ts",
            "src/keys.ts",
            "src/large-list.ts",
            "src/layout.ts",
            "src/lifting.ts",
            "src/link.ts",
            "src/linking.ts",
            "src/links-dialog.css",
            "src/links-dialog.ts",
            "src/links-slot.ts",
            "src/list.ts",
            "src/loss.ts",
            "src/lost.css",
            "src/main.css",
            "src/main.ts",
            "src/marked.ts",
            "src/marks.ts",
            "src/messages.ts",
            "src/modal.ts",
            "src/modifiers.ts",
            "src/more-contrast.ts",
            "src/name.ts",
            "src/note-height.ts",
            "src/notifications-panel.ts",
            "src/notifications.ts",
            "src/notified.ts",
            "src/own.ts",
            "src/pair-dialog.ts",
            "src/paired.ts",
            "src/pairing-page.ts",
            "src/pairing.ts",
            "src/palette-panel.ts",
            "src/palette.css",
            "src/palette.ts",
            "src/panels.css",
            "src/panels.ts",
            "src/parts.ts",
            "src/passkey.ts",
            "src/passkeys-panel.ts",
            "src/passkeys.ts",
            "src/pasting.ts",
            "src/phone.css",
            "src/picture-text.ts",
            "src/picture.css",
            "src/picture.ts",
            "src/placing.ts",
            "src/plain-keys.ts",
            "src/plain-text.ts",
            "src/pointer.ts",
            "src/pressed.ts",
            "src/ranking.ts",
            "src/reader-rows.ts",
            "src/reading.ts",
            "src/rebinding.ts",
            "src/registering.ts",
            "src/relay-commands.ts",
            "src/relays.ts",
            "src/report.ts",
            "src/requests.ts",
            "src/retained.ts",
            "src/router.ts",
            "src/routing.ts",
            "src/row-editing.ts",
            "src/row-editor.css",
            "src/row-editor.ts",
            "src/rows.css",
            "src/rows.ts",
            "src/said.ts",
            "src/schedule.ts",
            "src/screen-reader.ts",
            "src/screen.ts",
            "src/search.ts",
            "src/secure.ts",
            "src/settings.ts",
            "src/settled.ts",
            "src/sheet.ts",
            "src/showing.ts",
            "src/sidebar.ts",
            "src/signin.ts",
            "src/snapshot-mode.ts",
            "src/snapshot.ts",
            "src/sound.ts",
            "src/spot.ts",
            "src/stops.ts",
            "src/store.ts",
            "src/strip.ts",
            "src/supplied.ts",
            "src/swatches.ts",
            "src/swipe.ts",
            "src/switches.ts",
            "src/take.ts",
            "src/title.ts",
            "src/toast-box.ts",
            "src/toasts.css",
            "src/toasts.ts",
            "src/too-large.ts",
            "src/turned.ts",
            "src/typed.ts",
            "src/typing.ts",
            "src/uncovered.ts",
            "src/upgraded.css",
            "src/upgraded.ts",
            "src/vacant.ts",
            "src/versions.ts",
            "src/view.ts",
            "src/viewing.ts",
            "src/violations.ts",
            "src/ways.ts",
            "src/web-view.ts",
            "src/whereabouts.ts",
            "src/window.ts",
            "src/worker.ts",
            "src/zoom.ts",
        ]
    );
    assert_eq!(
        packaged,
        [
            "node_modules/@xterm/addon-fit/lib/addon-fit.mjs",
            "node_modules/@xterm/addon-unicode11/lib/addon-unicode11.mjs",
            "node_modules/@xterm/xterm/css/xterm.css",
            "node_modules/@xterm/xterm/lib/xterm.mjs",
        ]
    );
    let installed = built.folder.join("../page/node_modules");
    let version = |package: &str| {
        let manifest = fs::read_to_string(installed.join(package).join("package.json")).unwrap();
        let manifest: serde_json::Value = serde_json::from_str(&manifest).unwrap();
        manifest["version"].as_str().unwrap().to_owned()
    };
    assert_eq!(version("@xterm/xterm"), "6.0.0");
    assert_eq!(version("@xterm/addon-fit"), "0.11.0");
    assert_eq!(version("@xterm/addon-unicode11"), "0.9.0");
    assert_eq!(held(&installed), ["@xterm"]);
    assert_eq!(
        held(&installed.join("@xterm")),
        ["addon-fit", "addon-unicode11", "xterm"]
    );

    let page = Path::new(CRATE).join("page");
    let manifest = fs::read_to_string(page.join("package.json")).unwrap();
    let manifest: serde_json::Value = serde_json::from_str(&manifest).unwrap();
    assert_eq!(
        manifest["dependencies"],
        serde_json::json!({
            "@xterm/addon-fit": "0.11.0",
            "@xterm/addon-unicode11": "0.9.0",
            "@xterm/xterm": "6.0.0",
        })
    );
    for absent in [
        "devDependencies",
        "optionalDependencies",
        "trustedDependencies",
        "scripts",
    ] {
        assert!(manifest.get(absent).is_none(), "package.json has {absent}");
    }
    let lock = fs::read_to_string(page.join("bun.lock")).unwrap();
    let locked: Vec<_> = lock
        .lines()
        .filter_map(|line| line.trim().strip_prefix('"')?.split_once("\": [\""))
        .map(|(_, rest)| rest.split_once('"').unwrap().0)
        .collect();
    assert_eq!(
        locked,
        [
            "@xterm/addon-fit@0.11.0",
            "@xterm/addon-unicode11@0.9.0",
            "@xterm/xterm@6.0.0",
        ]
    );
    // Each locked package states the hash of its archive.
    assert_eq!(lock.matches("\"sha512-").count(), 3, "{lock}");
}

/// A file of a package goes into the page only if it is pinned with its
/// hash: the build fails on one that differs and on one that is not
/// listed, and says which.
#[test]
fn the_build_refuses_a_packaged_file_that_is_not_the_pinned_one() {
    let changed = Changed::new("pins");
    let pins = fs::read_to_string(xterm_pin()).unwrap();
    let script = pins
        .lines()
        .find(|line| line.starts_with("file @xterm/xterm/lib/xterm.mjs "))
        .unwrap();
    let other = changed.page.join("../other-pins.txt");

    let differs = format!("file @xterm/xterm/lib/xterm.mjs {}", "0".repeat(64));
    fs::write(&other, pins.replace(script, &differs)).unwrap();
    let refused = changed.build(&other).unwrap_err().to_string();
    assert!(
        refused.contains("node_modules/@xterm/xterm/lib/xterm.mjs is not the pinned file"),
        "{refused}"
    );

    fs::write(&other, pins.replace(script, "")).unwrap();
    let refused = changed.build(&other).unwrap_err().to_string();
    let unlisted = "node_modules/@xterm/xterm/lib/xterm.mjs is neither the page's own source nor a \
                    pinned file";
    assert!(refused.contains(unlisted), "{refused}");
    assert!(!changed.work.join("out/site").exists());

    // A licence goes into the page too, and is held to its pin.
    let licence = pins
        .lines()
        .find(|line| line.starts_with("file @xterm/addon-fit/LICENSE "))
        .unwrap();
    let differs = format!("file @xterm/addon-fit/LICENSE {}", "0".repeat(64));
    fs::write(&other, pins.replace(licence, &differs)).unwrap();
    let refused = changed.build(&other).unwrap_err().to_string();
    assert!(
        refused.contains("node_modules/@xterm/addon-fit/LICENSE is not the pinned file"),
        "{refused}"
    );
    assert!(!changed.work.join("out/site").exists());

    fs::write(&other, &pins).unwrap();
    changed.build(&other).unwrap();
}

/// A3: no package's script runs, and the lockfile decides what is
/// installed: a build whose packages the lockfile does not hold fails
/// rather than fetch them.
#[test]
fn no_install_script_runs_and_the_lockfile_decides() {
    let changed = Changed::new("scripts");
    let ran = changed.page.join("../ran");
    let scripts = format!(
        "\"private\": true,\n  \"scripts\": {{ \"preinstall\": \"touch {0}\", \"postinstall\": \"touch {0}\" }},",
        ran.display()
    );
    changed.replace("package.json", "\"private\": true,", &scripts);
    changed.build(&xterm_pin()).unwrap();
    assert!(!ran.exists(), "an install script ran");

    let changed = Changed::new("lockfile");
    changed.replace(
        "package.json",
        "\"@xterm/xterm\": \"6.0.0\"",
        "\"@xterm/xterm\": \"5.5.0\"",
    );
    let refused = changed.build(&xterm_pin()).unwrap_err().to_string();
    assert!(refused.contains("lockfile"), "{refused}");
    assert!(!changed.work.join("page/node_modules").exists());
}

/// A reference to a file the page does not have fails the build, so the
/// document, the stylesheet and the manifest name only what is served.
#[test]
fn a_reference_to_a_file_the_page_lacks_fails_the_build() {
    let changed = Changed::new("reference");
    changed.replace(
        "src/index.html",
        "/assets/icon-192.png",
        "/assets/icon-64.png",
    );
    let refused = changed.build(&xterm_pin()).unwrap_err().to_string();
    assert!(
        refused.contains("/assets/icon-64.png names no file of the page"),
        "{refused}"
    );
}

/// The integrity hash of `bytes` as a document states it: SHA-384, in
/// base64 (Subresource Integrity).
fn integrity(bytes: &[u8]) -> String {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    use sha2::{Digest, Sha384};
    format!("sha384-{}", STANDARD.encode(Sha384::digest(bytes)))
}

/// The tags of `document` that begin with `<name `, each up to its `>`.
fn tags<'a>(document: &'a str, name: &str) -> Vec<&'a str> {
    let opening = format!("<{name} ");
    let begun = document.split(opening.as_str()).skip(1);
    begun.map(|tag| tag.split('>').next().unwrap()).collect()
}

/// The value of the attribute `name` of `tag`.
fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let (_, value) = tag.split_once(&format!("{name}=\""))?;
    value.split('"').next()
}

/// WREQ-14 at Contract (A14): the document loads one script and one
/// stylesheet, and states for each the hash of exactly the bytes that are
/// served at its path. It loads no other script or stylesheet, and has
/// none written into it.
#[test]
fn wreq_14_the_document_states_the_hash_of_its_script_and_its_stylesheet() {
    let built = built("integrity");
    let document = fs::read_to_string(built.file("/")).unwrap();
    let scripts = tags(&document, "script");
    let links = tags(&document, "link");
    let sheets: Vec<&&str> = links
        .iter()
        .filter(|link| attribute(link, "rel") == Some("stylesheet"))
        .collect();
    let ([script], [sheet]) = (scripts.as_slice(), sheets.as_slice()) else {
        panic!("not one script and one stylesheet: {scripts:?} {sheets:?}");
    };
    for (tag, names, ending) in [(script, "src", ".js"), (*sheet, "href", ".css")] {
        let path = attribute(tag, names).expect("a path");
        assert!(path.starts_with("/assets/main.") && path.ends_with(ending));
        let served = fs::read(built.file(path)).unwrap();
        assert_eq!(attribute(tag, "integrity"), Some(&*integrity(&served)));
    }
    assert_eq!(document.matches("<script").count(), 1);
    assert_eq!(document.matches("<style").count(), 0);
    assert_eq!(document.matches("integrity=").count(), 2);
}

/// A14: a document that does not load the script or the stylesheet
/// fails the build, so none is built that vouches for neither.
#[test]
fn a_document_without_its_script_or_its_stylesheet_fails_the_build() {
    for (name, tag, file) in [
        (
            "no-script",
            "<script type=\"module\" src=\"/assets/main.js\"></script>",
            "main.js",
        ),
        (
            "no-sheet",
            "<link rel=\"stylesheet\" href=\"/assets/main.css\">",
            "main.css",
        ),
    ] {
        let changed = Changed::new(name);
        changed.replace("src/index.html", tag, "");
        let refused = changed.build(&xterm_pin()).unwrap_err().to_string();
        let expected = format!("src/index.html does not load /assets/{file}");
        assert!(refused.contains(&expected), "{refused}");
    }
}

/// WREQ-18 (A6): the source maps of the script and of the notification
/// worker are build outputs that are not among the served files, and no
/// served file points at one.
#[test]
fn wreq_18_the_source_map_is_built_and_not_served() {
    let built = built("maps");
    assert!(built.folder.join("maps/main.js.map").is_file());
    assert!(built.folder.join("maps/worker.js.map").is_file());
    for (file, _) in tree(&built.folder.join("site")) {
        assert!(!file.contains(".map"), "{file}");
        let bytes = fs::read(built.folder.join("site").join(&file)).unwrap();
        let points = bytes
            .windows(16)
            .any(|window| window == b"sourceMappingURL");
        assert!(!points, "{file} points at a source map");
    }
    assert!(built.paths.iter().all(|path| !path.contains(".map")));
}

/// WPUSH-10 (N34, A23): the notification worker is one file of its own at
/// its one path, whose folder holds nothing else. It is climon2's own
/// code alone, with nothing of the page's script or of xterm.js in it. It
/// names nothing that answers a page's request, keeps anything in the
/// browser, loads more code or asks any address for anything.
#[test]
fn wpush_10_the_notification_worker_is_a_small_file_of_its_own_that_keeps_nothing() {
    let built = built("worker");
    let below: Vec<_> = built
        .paths
        .iter()
        .filter(|path| path.starts_with("/notify"))
        .collect();
    assert_eq!(below, ["/notify/worker.js"]);
    let worker = fs::read_to_string(built.file("/notify/worker.js")).unwrap();
    let notice = "/*! climon2's notification worker: https://github.com/jackgeek/climon2 */\n";
    assert!(worker.starts_with(notice), "{worker}");
    assert!(worker.len() < 4096, "{} bytes", worker.len());
    for used in ["\"push\"", "\"notificationclick\"", "showNotification"] {
        assert!(worker.contains(used), "{used}");
    }
    for never in [
        "fetch",
        "caches",
        "indexedDB",
        "Storage",
        "cookie",
        "importScripts",
        "import(",
        "XMLHttpRequest",
        "WebSocket",
        "EventSource",
        "sendBeacon",
        "BroadcastChannel",
        "eval",
        "Function(",
        "xterm",
        "subtle",
    ] {
        assert!(!worker.contains(never), "the worker names {never}");
    }
    // The page's script does not hold it, and it holds none of the page's.
    let script = built.paths.iter().find(|path| path.ends_with(".js"));
    let script = fs::read_to_string(built.file(script.unwrap())).unwrap();
    assert!(!script.contains("showNotification"));
    assert!(!worker.contains("sign_in"));
}

/// WREQ-18 (A6, LK12): the notices hold the licence of each package in
/// the bundle, word for word as the package states it, and the font's.
/// The script and the stylesheet are headed by the packages' licences, and
/// by that of the icons in the document.
#[test]
fn wreq_18_the_notices_hold_the_licences_of_what_the_page_includes() {
    let built = built("notices");
    let installed = built.folder.join("../page/node_modules");
    let icons = Path::new(CRATE).join("page/src/icons/fluent.LICENSE.txt");
    let icons = fs::read_to_string(icons).unwrap();
    assert!(icons.contains("Copyright (c) 2020 Microsoft Corporation"));
    assert!(NOTICES.contains(icons.trim()));
    for package in ["@xterm/xterm", "@xterm/addon-fit", "@xterm/addon-unicode11"] {
        let licence = fs::read_to_string(installed.join(package).join("LICENSE")).unwrap();
        assert!(licence.contains("Permission is hereby granted, free of charge"));
        assert!(
            NOTICES.contains(licence.trim()),
            "the notices lack {package}'s licence"
        );
        for served in [".js", ".css"] {
            let path = built
                .paths
                .iter()
                .find(|path| path.ends_with(served))
                .unwrap();
            let text = fs::read_to_string(built.file(path)).unwrap();
            assert!(text.starts_with("/*!\n * climon2's web view"), "{path}");
            let head = &text[..text.find("\n */\n").expect("the heading comment's end")];
            for line in licence.trim().lines() {
                assert!(
                    head.contains(format!(" * {line}").trim_end()),
                    "{path} lacks {line:?}"
                );
            }
            assert!(head.contains(&format!(" * {package} ")), "{path}");
            let icons = icons.trim().lines();
            for line in icons.chain(["Fluent UI System Icons"]) {
                assert!(
                    head.contains(format!(" * {line}").trim_end()),
                    "{path} lacks {line:?}"
                );
            }
        }
    }
    for line in [
        "Copyright 2020 The JetBrains Mono Project Authors (https://github.com/JetBrains/JetBrainsMono)",
        "SIL OPEN FONT LICENSE Version 1.1 - 26 February 2007",
        "Copyright (c) Microsoft Corporation",
    ] {
        assert!(NOTICES.contains(line), "the notices lack {line:?}");
    }
}

/// The font the page ships is the pinned release's, unchanged, and the
/// notices hold its licence as the release states it.
#[test]
fn the_shipped_font_is_the_pinned_release_unchanged() {
    let pinned = |entry: &str| {
        let line = FONT_PIN
            .lines()
            .find_map(|line| line.strip_prefix(&format!("file {entry} ")));
        line.unwrap_or_else(|| panic!("no pin for {entry}"))
            .to_owned()
    };
    for font in ["JetBrainsMono-Regular.woff2", "JetBrainsMono-Bold.woff2"] {
        let shipped = fs::read(Path::new(CRATE).join("page/src/fonts").join(font)).unwrap();
        assert_eq!(
            sha256(&shipped),
            pinned(&format!("fonts/webfonts/{font}")),
            "{font}"
        );
    }
    let licence = NOTICES
        .find("Copyright 2020 The JetBrains Mono Project Authors")
        .map(|start| &NOTICES[start..])
        .expect("the font's licence");
    let end = "OTHER DEALINGS IN THE FONT SOFTWARE.\n";
    let licence = &licence[..licence.find(end).expect("the licence's end") + end.len()];
    assert_eq!(sha256(licence.as_bytes()), pinned("OFL.txt"));
}

/// The table names each served file below Cargo's output folder, with the
/// compressed copies the build made and no others, in the build's order.
#[test]
fn the_table_names_each_file_and_the_copies_it_has() {
    let root = scratch("table");
    let folder = root.join("page/out");
    for (file, bytes) in [
        ("site/index.html", "<html>"),
        ("site/index.html.br", "br"),
        ("site/index.html.gz", "gz"),
        ("site/assets/font.0f.woff2", "font"),
        ("site/assets/only.0f.css", "css"),
        ("site/assets/only.0f.css.gz", "gz"),
    ] {
        fs::create_dir_all(folder.join(file).parent().unwrap()).unwrap();
        fs::write(folder.join(file), bytes).unwrap();
    }
    let built = page::Built {
        folder: folder.clone(),
        build: "0123456789abcdef".to_owned(),
        paths: ["/", "/assets/font.0f.woff2", "/assets/only.0f.css"]
            .map(str::to_owned)
            .to_vec(),
    };
    assert_eq!(built.file("/"), folder.join("site/index.html"));
    assert_eq!(built.file("/assets/x.js"), folder.join("site/assets/x.js"));
    let named = |file: &str| {
        format!("include_bytes!(concat!(env!(\"OUT_DIR\"), \"/page/out/site/{file}\"))")
    };
    let expected = format!(
        "// Generated by build.rs from the page's build. Not a source file.\n\
         pub const BUILD: &str = \"0123456789abcdef\";\n\
         pub(crate) static FILES: &[File] = &[\n    \
         File {{ path: \"/\", kind: \"text/html; charset=utf-8\", plain: {}, \
         brotli: Some({}), gzip: Some({}) }},\n    \
         File {{ path: \"/assets/font.0f.woff2\", kind: \"font/woff2\", plain: {}, \
         brotli: None, gzip: None }},\n    \
         File {{ path: \"/assets/only.0f.css\", kind: \"text/css; charset=utf-8\", plain: {}, \
         brotli: None, gzip: Some({}) }},\n\
         ];\n",
        named("index.html"),
        named("index.html.br"),
        named("index.html.gz"),
        named("assets/font.0f.woff2"),
        named("assets/only.0f.css"),
        named("assets/only.0f.css.gz"),
    );
    assert_eq!(page::table(&built, &root).unwrap(), expected);
    // A file outside the output folder cannot be named.
    assert!(page::table(&built, &root.join("elsewhere")).is_err());
    // A file of a kind with no content type fails the build.
    fs::write(folder.join("site/assets/notes.0f.txt"), "notes").unwrap();
    let odd = page::Built {
        paths: vec!["/assets/notes.0f.txt".to_owned()],
        ..built
    };
    let refused = page::table(&odd, &root).unwrap_err();
    assert_eq!(
        refused.to_string(),
        "/assets/notes.0f.txt is of a kind the page has no content type for"
    );
}

/// Each kind of file the page has is given its exact content type, and
/// no other kind has one: text states that it is UTF-8, and a file that
/// only looks like one of them by its name's start has none.
#[test]
fn each_kind_of_file_has_its_exact_content_type() {
    for (path, kind) in [
        ("/", Some("text/html; charset=utf-8")),
        ("/assets/main.0.js", Some("text/javascript; charset=utf-8")),
        ("/assets/main.0.css", Some("text/css; charset=utf-8")),
        ("/manifest.webmanifest", Some("application/manifest+json")),
        ("/assets/font.0.woff2", Some("font/woff2")),
        ("/assets/icon.0.png", Some("image/png")),
        ("/assets/main.0.js.map", None),
        ("/assets/page.0.html", None),
        ("/assets/picture.0.svg", None),
        ("/assets/js", None),
        ("/js", None),
        ("", None),
    ] {
        assert_eq!(page::content_type(path).ok(), kind, "{path:?}");
    }
}

/// Only the page's sources are copied to where it is built, so packages
/// installed beside them are never used, and a build replaces what the
/// last one left.
#[test]
fn a_build_reads_only_the_pages_sources_and_replaces_the_last() {
    assert_eq!(
        page::SOURCES,
        ["package.json", "bun.lock", "bunfig.toml", "build.ts", "src"]
    );
    let changed = Changed::new("sources");
    let beside = changed.page.join("node_modules/@xterm/xterm");
    fs::create_dir_all(&beside).unwrap();
    fs::write(beside.join("package.json"), "not a package").unwrap();
    fs::create_dir_all(changed.work.join("page/src")).unwrap();
    fs::write(
        changed.work.join("page/src/left.ts"),
        "left by the last build",
    )
    .unwrap();
    let built = changed.build(&xterm_pin()).unwrap();
    assert_eq!(built.folder, changed.work.join("out"));
    assert!(!changed.work.join("page/src/left.ts").exists());
    assert_eq!(
        held(&changed.work.join("page")),
        [
            "build.ts",
            "bun.lock",
            "bunfig.toml",
            "node_modules",
            "package.json",
            "src",
        ]
    );
    assert_eq!(built.build, climon2_web::BUILD);
}

/// WREQ-18 (A1): the program holds the page that the build makes. Every
/// file of a fresh build is answered by the running program, byte for
/// byte, in a home and a working folder that hold no page file. So is
/// each compressed copy the build made (WREQ-15, A17): the program
/// compresses nothing itself.
#[test]
fn wreq_18_the_program_answers_with_the_page_that_was_built() {
    let built = built("program");
    let home = Isolation::new();
    let command = home.command(&*installed::WEB);
    let web =
        WebMonitor::start_on_free_port(&home, &command, |port| format!("[web]\nport = {port}\n"))
            .unwrap_or_else(|refused| panic!("the web monitor did not start: {refused:?}"));
    let address = web.addresses()[0];
    assert_eq!(built.paths.len(), 10);
    let mut copies = 0;
    for path in &built.paths {
        let request = format!("GET {path} HTTP/1.1\r\nHost: localhost\r\n\r\n");
        let answer = web::ask(address, request.as_bytes());
        let answer = Answer::parse(&answer).expect("an HTTP answer");
        assert_eq!(answer.status, "HTTP/1.1 200 OK", "{path}");
        assert_eq!(answer.body, fs::read(built.file(path)).unwrap(), "{path}");
        // WREQ-15 (A17): a compressed copy is the one the build made.
        for (coding, ending) in [("br", "br"), ("gzip", "gz")] {
            let mut copy = built.file(path).into_os_string();
            copy.push(format!(".{ending}"));
            let Ok(copy) = fs::read(copy) else { continue };
            copies += 1;
            let request = format!(
                "GET {path} HTTP/1.1\r\nHost: localhost\r\nAccept-Encoding: {coding}\r\n\r\n"
            );
            let answer = web::ask(address, request.as_bytes());
            let answer = Answer::parse(&answer).expect("an HTTP answer");
            assert_eq!(answer.header("Content-Encoding"), Some(coding), "{path}");
            assert_eq!(answer.body, copy, "{path} as {coding}");
        }
    }
    assert_eq!(copies, 10, "the five text files, each in both codings");
    let stopped = web.stop(Signal::SIGTERM);
    assert_eq!(stopped.status.code(), Some(143));
    home.assert_clean();
}
