//! #1329 (spec #1300, ADR 0021): the page the packaged web monitor serves,
//! at the Web layer: `c2 web` in a test home, real programs, no browser.
//! The scenarios are rows of the web monitor acceptance documents
//! (`docs/for-humans/behaviour/web-monitor/`): WREQ-15, and the Web part
//! of WREQ-18. Every expectation is written here from those rows, the web
//! view protocol's HTTP paths and resolution #1014, never taken from the
//! code under test. The files are found as a browser finds them: from
//! what the document, the stylesheet and the manifest name. The copies
//! are decoded by decoders the web monitor's build does not use.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_test_term::{
    give_up,
    web::{self, Answer},
};
use nix::sys::signal::Signal;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{Read, Write},
    net::{Shutdown, SocketAddr, TcpStream},
    path::{Path, PathBuf},
};
use support::{Package, web::started};

const OK: &str = "HTTP/1.1 200 OK";
const MANIFEST: &str = "/manifest.webmanifest";
/// Resolution #1014, A16: what is stored, and for how long.
const NEVER_STORED: &str = "no-store";
const KEPT_A_YEAR: &str = "public, max-age=31536000, immutable";

/// The answer to `method path`, from a client that accepts the content
/// codings `accepts` names, or that says nothing of them.
fn asked(address: SocketAddr, method: &str, path: &str, accepts: Option<&str>) -> Answer {
    let accepts = accepts.map_or_else(String::new, |codings| {
        format!("Accept-Encoding: {codings}\r\n")
    });
    let request = format!("{method} {path} HTTP/1.1\r\nHost: localhost\r\n{accepts}\r\n");
    let bytes = web::ask(address, request.as_bytes());
    Answer::parse(&bytes).unwrap_or_else(|| {
        panic!(
            "{method} {path} was not answered in HTTP: {:?}",
            bytes.escape_ascii().to_string()
        )
    })
}

/// The file at `path`, plain.
fn file(address: SocketAddr, path: &str) -> Answer {
    let answer = asked(address, "GET", path, None);
    assert_eq!(answer.status, OK, "{path}");
    assert_eq!(answer.header("Content-Encoding"), None, "{path}");
    answer
}

/// Every path under `/assets/` that `text` names.
fn assets_named(text: &str) -> BTreeSet<String> {
    text.match_indices("/assets/")
        .map(|(start, _)| {
            let rest = &text[start..];
            let end = rest
                .find(|c: char| !(c.is_ascii_alphanumeric() || "/.-_".contains(c)))
                .unwrap_or(rest.len());
            rest[..end].to_owned()
        })
        .collect()
}

/// The one path of the notification worker's script.
const WORKER: &str = "/notify/worker.js";

/// Every file of the page, by its path, plain: the document, the manifest
/// it names, each asset that the document, the stylesheet and the
/// manifest name, and the notification worker's script, which nothing
/// names.
fn page(address: SocketAddr) -> BTreeMap<String, Vec<u8>> {
    let document = String::from_utf8(file(address, "/").body).expect("a UTF-8 document");
    assert!(
        document.contains(&format!("href=\"{MANIFEST}\"")),
        "{document}"
    );
    let manifest = String::from_utf8(file(address, MANIFEST).body).expect("a UTF-8 manifest");
    let mut assets = assets_named(&document);
    assets.extend(assets_named(&manifest));
    let stylesheets: Vec<_> = assets
        .iter()
        .filter(|path| path.ends_with(".css"))
        .cloned()
        .collect();
    for path in stylesheets {
        let stylesheet = String::from_utf8(file(address, &path).body).expect("UTF-8 styles");
        assets.extend(assets_named(&stylesheet));
    }
    let mut files = BTreeMap::from([
        ("/".to_owned(), document.into_bytes()),
        (MANIFEST.to_owned(), manifest.into_bytes()),
        (WORKER.to_owned(), file(address, WORKER).body),
    ]);
    for path in assets {
        let body = file(address, &path).body;
        files.insert(path, body);
    }
    files
}

/// Makes the folder `folder` and all that is in it the user's alone: mode
/// 700 for a folder and 600 for a file.
fn private(folder: &Path) {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(folder, fs::Permissions::from_mode(0o700)).unwrap();
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            private(&path);
        } else {
            fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        }
    }
}

/// An asset's name without its hash, and the hash:
/// `/assets/<name>.<hash>.<extension>` (web view protocol, HTTP paths).
fn unhashed(path: &str) -> (String, &str) {
    let name = path.strip_prefix("/assets/").expect("an asset");
    let parts: Vec<_> = name.split('.').collect();
    let [stem, hash, extension] = parts[..] else {
        panic!("{path} is not <name>.<hash>.<extension>");
    };
    (format!("{stem}.{extension}"), hash)
}

fn sha256(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Whether a file of this kind is text, which compresses: the document,
/// the script, the stylesheet and the manifest. A font and a picture are
/// compressed by their own formats.
fn is_text(path: &str) -> bool {
    path == "/"
        || [".js", ".css", ".webmanifest"]
            .iter()
            .any(|end| path.ends_with(end))
}

fn decoded(coding: &str, bytes: &[u8]) -> Vec<u8> {
    let mut plain = Vec::new();
    match coding {
        "br" => brotli_decompressor::Decompressor::new(bytes, 4096).read_to_end(&mut plain),
        "gzip" => flate2::read::GzDecoder::new(bytes).read_to_end(&mut plain),
        other => panic!("no decoder for {other}"),
    }
    .unwrap_or_else(|error| panic!("the {coding} copy does not decode: {error}"));
    plain
}

/// WREQ-15 (A16, A25): the document, the manifest and the notification
/// worker's script are never stored. Every other file of the page has a
/// hash of its content in its name, so a changed file has a new name, and
/// is kept for a year. `HEAD` is answered as `GET` is, without the file.
/// The page is the files the ticket lists and no other.
#[test]
fn wreq_15_the_document_and_the_manifest_are_never_stored_and_named_files_are_kept_a_year() {
    let package = Package::new();
    let web = started(&package, "");
    for address in web.addresses() {
        let files = page(address);
        let assets: Vec<_> = files
            .keys()
            .filter(|path| path.starts_with("/assets/"))
            .collect();
        let names: BTreeSet<_> = assets.iter().map(|path| unhashed(path).0).collect();
        assert_eq!(
            names.iter().map(String::as_str).collect::<Vec<_>>(),
            [
                "JetBrainsMono-Bold.woff2",
                "JetBrainsMono-Regular.woff2",
                "icon-192.png",
                "icon-512.png",
                "logo.png",
                "main.css",
                "main.js",
            ]
        );
        assert_eq!(names.len(), assets.len(), "{assets:?}");
        assert_eq!(files.len(), assets.len() + 3, "{:?}", files.keys());
        for (path, plain) in &files {
            let got = asked(address, "GET", path, None);
            let stored = got.header("Cache-Control").expect("one Cache-Control");
            if path.starts_with("/assets/") {
                assert_eq!(stored, KEPT_A_YEAR, "{path}");
                // The protocol says the hash is of the file's content. The
                // crate's README says which: the first 16 hexadecimal
                // digits of its SHA-256.
                assert_eq!(unhashed(path).1, &sha256(plain)[..16], "{path}");
            } else {
                assert_eq!(stored, NEVER_STORED, "{path}");
            }
            // Resolution #1014, A11: exact content types.
            let kind = match path.rsplit_once('.').map(|(_, kind)| kind) {
                None => "text/html; charset=utf-8",
                Some("js") => "text/javascript; charset=utf-8",
                Some("css") => "text/css; charset=utf-8",
                Some("webmanifest") => "application/manifest+json",
                Some("woff2") => "font/woff2",
                Some("png") => "image/png",
                Some(other) => panic!("{path}: no content type is agreed for .{other}"),
            };
            assert_eq!(got.header("Content-Type"), Some(kind), "{path}");
            let length = plain.len().to_string();
            assert_eq!(
                got.header("Content-Length"),
                Some(length.as_str()),
                "{path}"
            );
            let head = asked(address, "HEAD", path, None);
            assert_eq!(head.status, OK, "HEAD {path}");
            assert_eq!(head.headers, got.headers, "HEAD {path}");
            assert_eq!(head.body, b"", "HEAD {path}");
        }
    }
    assert_eq!(web.stop(Signal::SIGTERM).status.code(), Some(143));
    package.isolation.assert_clean();
}

/// WREQ-15 (A17): each file is asked for with and without support for
/// compression. Without, it is plain. With, a text file comes as Brotli
/// when the client accepts it, else as gzip, and each copy decodes to the
/// plain file and is smaller. A coding the client refuses is not sent. A
/// font and a picture are always sent as they are. An answer that depends
/// on the request's codings says so, for a cache between the two.
/// (`climon2-web`'s own tests show that each copy is the one its build
/// made.)
#[test]
fn wreq_15_each_file_comes_plain_or_as_a_compressed_copy_that_decodes_to_it() {
    let package = Package::new();
    let web = started(&package, "");
    let address = web.addresses()[0];
    let files = page(address);
    // What the client says it accepts, and the coding a text file has then.
    let cases = [
        (None, None),
        (Some("identity"), None),
        (Some("deflate, zstd"), None),
        (Some("br"), Some("br")),
        (Some("gzip"), Some("gzip")),
        (Some("gzip, deflate, br, zstd"), Some("br")),
        (Some("GZIP, BR"), Some("br")),
        (Some("br;q=0, gzip"), Some("gzip")),
        (Some("br;q=0.0, gzip;q=0"), None),
        (Some("br;q=0.5, gzip;q=1.0"), Some("br")),
        (Some("*"), None),
    ];
    let mut text = 0;
    for (path, plain) in &files {
        text += usize::from(is_text(path));
        for (accepts, coding) in cases {
            let coding = coding.filter(|_| is_text(path));
            let answer = asked(address, "GET", path, accepts);
            assert_eq!(answer.status, OK, "{path} {accepts:?}");
            assert_eq!(
                answer.header("Content-Encoding"),
                coding,
                "{path} {accepts:?}"
            );
            let varies = is_text(path).then_some("Accept-Encoding");
            assert_eq!(answer.header("Vary"), varies, "{path} {accepts:?}");
            let length = answer.body.len().to_string();
            assert_eq!(
                answer.header("Content-Length"),
                Some(length.as_str()),
                "{path} {accepts:?}"
            );
            let Some(coding) = coding else {
                assert_eq!(&answer.body, plain, "{path} {accepts:?}");
                continue;
            };
            assert!(answer.body.len() < plain.len(), "{path} {accepts:?}");
            assert_eq!(&decoded(coding, &answer.body), plain, "{path} {accepts:?}");
            // The copy is stored as the plain file is.
            let stored = asked(address, "GET", path, None);
            assert_eq!(
                answer.header("Cache-Control"),
                stored.header("Cache-Control"),
                "{path} {accepts:?}"
            );
            let head = asked(address, "HEAD", path, accepts);
            assert_eq!(head.headers, answer.headers, "HEAD {path} {accepts:?}");
            assert_eq!(head.body, b"", "HEAD {path} {accepts:?}");
        }
    }
    assert_eq!(
        text, 5,
        "the document, the manifest, the script, the stylesheet and the notification worker"
    );
    assert_eq!(web.stop(Signal::SIGTERM).status.code(), Some(143));
    package.isolation.assert_clean();
}

/// A client that ends its side of the connection once it has asked, as
/// TCP lets it, gets each file whole, as one that keeps its side open
/// does, and the fixed refusal for anything else.
#[test]
fn a_client_that_ends_its_side_once_it_has_asked_gets_its_whole_answer() {
    let package = Package::new();
    let web = started(&package, "");
    let address = web.addresses()[0];
    let asked_and_ended = |path: &str| {
        let mut stream = TcpStream::connect(address).unwrap();
        give_up::limit_tcp_reads(&stream);
        let request = format!("GET {path} HTTP/1.1\r\nHost: localhost\r\n\r\n");
        stream.write_all(request.as_bytes()).unwrap();
        stream.shutdown(Shutdown::Write).unwrap();
        let mut answer = Vec::new();
        stream.read_to_end(&mut answer).unwrap();
        Answer::parse(&answer).unwrap_or_else(|| panic!("{path} was not answered in HTTP"))
    };
    for (path, plain) in &page(address) {
        // More than once: the request and the end may arrive together or
        // apart.
        for _ in 0..8 {
            let answer = asked_and_ended(path);
            assert_eq!(answer.status, OK, "{path}");
            assert_eq!(&answer.body, plain, "{path}");
        }
    }
    let refused = asked_and_ended("/nothing");
    assert_eq!(refused.status, "HTTP/1.1 404 Not Found");
    assert_eq!(refused.body, b"Not found\n");
    assert_eq!(web.stop(Signal::SIGTERM).status.code(), Some(143));
    package.isolation.assert_clean();
}

/// The one refusal every request gets that is not for a file of the page.
fn assert_refused(address: SocketAddr, path: &str) {
    for accepts in [None, Some("br, gzip")] {
        let answer = asked(address, "GET", path, accepts);
        assert_eq!(answer.status, "HTTP/1.1 404 Not Found", "{path}");
        assert_eq!(answer.body, b"Not found\n", "{path}");
    }
}

/// WREQ-18 (A6): the source maps are not served. No answer names one, the
/// script and the stylesheet name none, and the places a map would be are
/// refused as every unknown path is.
#[test]
fn wreq_18_no_source_map_is_served_and_no_file_names_one() {
    let package = Package::new();
    let web = started(&package, "");
    let address = web.addresses()[0];
    let files = page(address);
    for (path, plain) in &files {
        let answer = asked(address, "GET", path, Some("br"));
        for header in ["SourceMap", "X-SourceMap"] {
            assert_eq!(answer.header(header), None, "{path}");
        }
        if is_text(path) {
            let text = std::str::from_utf8(plain).expect("UTF-8 text");
            assert!(!text.contains("sourceMappingURL"), "{path}");
        }
        assert!(!path.ends_with(".map"), "{path}");
        if path != "/" {
            assert_refused(address, &format!("{path}.map"));
        }
    }
    for path in [
        "/assets/main.js.map",
        "/assets/main.css.map",
        "/main.js.map",
        "/maps/main.js.map",
    ] {
        assert_refused(address, path);
    }
    assert_eq!(web.stop(Signal::SIGTERM).status.code(), Some(143));
    package.isolation.assert_clean();
}

/// Every file below `folder`.
fn files_below(folder: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut folders = vec![folder.to_owned()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(&folder).unwrap() {
            let entry = entry.unwrap();
            if entry.file_type().unwrap().is_dir() {
                folders.push(entry.path());
            } else {
                found.push(entry.path());
            }
        }
    }
    found
}

fn holds(all: &[u8], part: &[u8]) -> bool {
    let first = &part[..part.len().min(32)];
    all.windows(first.len())
        .enumerate()
        .any(|(at, window)| window == first && all[at..].starts_with(part))
}

/// WREQ-18 (A1): there is no mode that reads page files from disk. The
/// package holds no file of the page: every one is inside the web
/// monitor's executable, whole. Files with the page's names, put wherever
/// a program might look for them, change no answer, and a file put beside
/// them is not served. The document states its build, which a second web
/// monitor of the same package states too.
#[test]
fn wreq_18_the_page_is_inside_the_executable_and_no_file_on_disk_changes_it() {
    let package = Package::private();
    let web = started(&package, "");
    let address = web.addresses()[0];
    let files = page(address);

    let installed = files_below(&package.executable_home());
    let programs: Vec<_> = installed
        .iter()
        .filter(|path| path.file_name().is_some_and(|name| name == "climon2-web"))
        .collect();
    let [program] = programs[..] else {
        panic!("one climon2-web in the package: {programs:?}");
    };
    let executable = fs::read(program).unwrap();
    for (path, plain) in &files {
        assert!(holds(&executable, plain), "{path} is not in the executable");
    }
    for path in &installed {
        let kind = path.extension().and_then(|kind| kind.to_str());
        let of_a_page = [
            "html",
            "js",
            "mjs",
            "ts",
            "css",
            "map",
            "woff2",
            "png",
            "webmanifest",
        ];
        assert!(
            kind.is_none_or(|kind| !of_a_page.contains(&kind)),
            "{} is in the package",
            path.display()
        );
    }

    let document = std::str::from_utf8(&files["/"]).unwrap();
    let build = document
        .split_once("data-build=\"")
        .and_then(|(_, rest)| rest.split_once('"'))
        .map(|(build, _)| build)
        .expect("the document states its build");
    assert_eq!(build.len(), 16, "{build}");
    assert!(
        build
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)),
        "{build}"
    );
    assert_eq!(web.stop(Signal::SIGTERM).status.code(), Some(143));

    let home = package.isolation.home();
    let climon2 = package.isolation.climon2_home();
    let beside = program.parent().unwrap();
    for folder in [
        home.to_owned(),
        home.join("page"),
        home.join("page/src"),
        home.join("site"),
        climon2.clone(),
        climon2.join("web"),
        climon2.join("web/page"),
        beside.to_owned(),
        beside.join("page"),
        beside.join("web"),
        package.executable_home(),
    ] {
        fs::create_dir_all(folder.join("assets")).unwrap();
        fs::write(folder.join("index.html"), "<!doctype html><p>planted").unwrap();
        fs::write(
            folder.join("manifest.webmanifest"),
            "{\"name\":\"planted\"}",
        )
        .unwrap();
        fs::write(folder.join("planted.html"), "planted").unwrap();
        fs::write(folder.join("assets/planted.js"), "planted()").unwrap();
        for path in files.keys().filter(|path| path.starts_with("/assets/")) {
            fs::write(folder.join(&path[1..]), "planted").unwrap();
            fs::write(folder.join("assets").join(unhashed(path).0), "planted").unwrap();
        }
    }
    // What is planted in the web monitor's own folder is as private as
    // what it keeps there, which the harness checks of all that is in it.
    private(&climon2.join("web"));
    let web = started(&package, "");
    let address = web.addresses()[0];
    assert_eq!(page(address), files);
    for path in [
        "/index.html",
        "/planted.html",
        "/assets/planted.js",
        "/assets/main.js",
        "/assets/",
        "/assets",
        "/page/index.html",
        "/web/index.html",
        "/./index.html",
        "/assets/../index.html",
        "//index.html",
    ] {
        assert_refused(address, path);
    }
    assert_eq!(web.stop(Signal::SIGTERM).status.code(), Some(143));
    package.isolation.assert_clean();
}
