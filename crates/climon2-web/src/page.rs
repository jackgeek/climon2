//! The page (ADR 0021): the document, its script and stylesheet, the
//! terminal's font, the icons and the manifest, compiled into the program
//! as a fixed table and answered from memory. Bun built them when the
//! program was built (`build.rs`); nothing here reads a file.
//!
//! A request is answered only when its method is `GET` or `HEAD` and its
//! path is, byte for byte, a path of the table. No path is decoded,
//! shortened or completed, so no request names anything else.
//!
//! The document and the manifest are never stored. Every other file has a
//! hash of its content in its name, so it may be kept for a year: a
//! changed file has another name. A text file has Brotli and gzip copies,
//! made when the program was built, and a request that accepts one gets
//! it. Nothing is compressed while serving.

/// One file of the page.
#[derive(Debug)]
pub(crate) struct File {
    /// The one path it is served at.
    pub(crate) path: &'static str,
    pub(crate) plain: &'static [u8],
    pub(crate) brotli: Option<&'static [u8]>,
    pub(crate) gzip: Option<&'static [u8]>,
}

// `BUILD`, the build that the page states and a hash of the page's files,
// and `FILES`, the table.
include!(concat!(env!("OUT_DIR"), "/page.rs"));

/// How long a browser may keep a file whose name holds a hash of its
/// content: a year, with no check in between.
const KEPT: &str = "public, max-age=31536000, immutable";
/// The document and the manifest are fetched afresh every time.
const NEVER_KEPT: &str = "no-store";

/// The compressed copies a request accepts.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct Accepts {
    brotli: bool,
    gzip: bool,
}

impl Accepts {
    /// Takes in one `Accept-Encoding` header's value. A coding counts when
    /// the value names it and does not give it the weight zero. Anything
    /// else in the value, a wildcard included, accepts nothing more.
    pub(crate) fn read(&mut self, value: &str) {
        for coding in value.to_ascii_lowercase().split(',') {
            let (name, weight) = coding.split_once(';').unwrap_or((coding, ""));
            let refused = weight
                .trim()
                .strip_prefix("q=")
                .is_some_and(|weight| weight.trim_start_matches(['0', '.']).is_empty());
            match name.trim() {
                "br" => self.brotli = !refused,
                "gzip" => self.gzip = !refused,
                _ => {}
            }
        }
    }
}

/// A whole answer: its status line and headers, and the body that follows
/// them, which is none for a `HEAD`.
#[derive(Debug, Eq, PartialEq)]
pub(crate) struct Answer {
    pub(crate) head: Vec<u8>,
    pub(crate) body: &'static [u8],
}

/// The answer to `method` on `path` from `files`, when the two name a
/// file of the page: `path` is the request's target as it was sent.
pub(crate) fn answer(
    files: &'static [File],
    method: &str,
    path: &str,
    accepts: Accepts,
) -> Option<Answer> {
    let with_body = match method {
        "GET" => true,
        "HEAD" => false,
        _ => return None,
    };
    let file = files.iter().find(|file| file.path == path)?;
    let kind = content_type(file.path)?;
    let (coding, body) = file.coded(accepts);
    let mut head = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: {}\r\n",
        body.len(),
        cache_control(file.path)
    );
    if let Some(coding) = coding {
        head.push_str(&format!("Content-Encoding: {coding}\r\n"));
    }
    if file.brotli.or(file.gzip).is_some() {
        head.push_str("Vary: Accept-Encoding\r\n");
    }
    head.push_str("Connection: close\r\n\r\n");
    Some(Answer {
        head: head.into_bytes(),
        body: if with_body { body } else { b"" },
    })
}

impl File {
    /// The smallest form of the file that a request accepts: its coding's
    /// name, none for the plain file, and the bytes.
    fn coded(&self, accepts: Accepts) -> (Option<&'static str>, &'static [u8]) {
        let brotli = self
            .brotli
            .filter(|_| accepts.brotli)
            .map(|copy| ("br", copy));
        let gzip = self
            .gzip
            .filter(|_| accepts.gzip)
            .map(|copy| ("gzip", copy));
        match brotli.or(gzip) {
            Some((coding, copy)) => (Some(coding), copy),
            None => (None, self.plain),
        }
    }
}

/// The exact content type of the file served at `path`, by its extension.
/// A file of another kind has none, and is not served.
fn content_type(path: &str) -> Option<&'static str> {
    if path == "/" {
        return Some("text/html; charset=utf-8");
    }
    match path.rsplit_once('.')?.1 {
        "js" => Some("text/javascript; charset=utf-8"),
        "css" => Some("text/css; charset=utf-8"),
        "webmanifest" => Some("application/manifest+json"),
        "woff2" => Some("font/woff2"),
        "png" => Some("image/png"),
        _ => None,
    }
}

/// How long a browser may keep the file served at `path`. Only a file
/// under `/assets/`, whose name holds a hash of its content, is kept.
fn cache_control(path: &str) -> &'static str {
    if path.starts_with("/assets/") {
        KEPT
    } else {
        NEVER_KEPT
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    static SAMPLE: &[File] = &[
        File {
            path: "/",
            plain: b"<!doctype html>",
            brotli: Some(b"brotli"),
            gzip: Some(b"gzip, longer"),
        },
        File {
            path: "/assets/font.0123456789abcdef.woff2",
            plain: b"a font",
            brotli: None,
            gzip: None,
        },
        File {
            path: "/assets/only.0123456789abcdef.css",
            plain: b"body{}",
            brotli: None,
            gzip: Some(b"gz"),
        },
        File {
            path: "/assets/notes.0123456789abcdef.txt",
            plain: b"a kind with no content type",
            brotli: None,
            gzip: None,
        },
    ];

    fn accepts(value: &str) -> Accepts {
        let mut accepts = Accepts::default();
        accepts.read(value);
        accepts
    }

    /// The answer's lines before its blank line, and its body.
    fn asked(method: &str, path: &str, accepts: Accepts) -> Option<(Vec<String>, &'static [u8])> {
        let answer = answer(SAMPLE, method, path, accepts)?;
        let head = String::from_utf8(answer.head).unwrap();
        let lines = head
            .strip_suffix("\r\n\r\n")
            .expect("a blank line ends the head");
        Some((
            lines.split("\r\n").map(str::to_owned).collect(),
            answer.body,
        ))
    }

    /// The document is never stored, states its exact type and length, and
    /// says that its bytes depend on what the request accepts.
    #[test]
    fn the_document_is_answered_whole_and_never_stored() {
        let (head, body) = asked("GET", "/", Accepts::default()).unwrap();
        assert_eq!(
            head,
            [
                "HTTP/1.1 200 OK",
                "Content-Type: text/html; charset=utf-8",
                "Content-Length: 15",
                "Cache-Control: no-store",
                "Vary: Accept-Encoding",
                "Connection: close",
            ]
        );
        assert_eq!(body, b"<!doctype html>");
    }

    /// A file under `/assets/` is kept for a year. One with no compressed
    /// copy is the same for every request, and says nothing of codings.
    #[test]
    fn a_hashed_file_is_kept_for_a_year() {
        let path = "/assets/font.0123456789abcdef.woff2";
        let (head, body) = asked("GET", path, accepts("br, gzip")).unwrap();
        assert_eq!(
            head,
            [
                "HTTP/1.1 200 OK",
                "Content-Type: font/woff2",
                "Content-Length: 6",
                "Cache-Control: public, max-age=31536000, immutable",
                "Connection: close",
            ]
        );
        assert_eq!(body, b"a font");
    }

    /// A request gets the Brotli copy when it accepts Brotli, else the
    /// gzip copy when it accepts gzip, else the plain file. The length is
    /// that of the bytes sent.
    #[test]
    fn a_request_gets_the_copy_it_accepts() {
        let sent = |value: &str, path: &str| {
            let (head, body) = asked("GET", path, accepts(value)).unwrap();
            let coding = head
                .iter()
                .find(|line| line.starts_with("Content-Encoding"));
            assert!(head.contains(&format!("Content-Length: {}", body.len())));
            assert!(head.contains(&"Vary: Accept-Encoding".to_owned()));
            (coding.cloned(), body)
        };
        let brotli = (Some("Content-Encoding: br".to_owned()), &b"brotli"[..]);
        let gzip = (
            Some("Content-Encoding: gzip".to_owned()),
            &b"gzip, longer"[..],
        );
        let plain = (None, &b"<!doctype html>"[..]);
        assert_eq!(sent("gzip, deflate, br, zstd", "/"), brotli);
        assert_eq!(sent("br", "/"), brotli);
        assert_eq!(sent("gzip, deflate", "/"), gzip);
        assert_eq!(sent("deflate, zstd", "/"), plain);
        assert_eq!(sent("", "/"), plain);
        // A file with a gzip copy alone.
        let only = "/assets/only.0123456789abcdef.css";
        assert_eq!(
            sent("br, gzip", only),
            (Some("Content-Encoding: gzip".to_owned()), &b"gz"[..])
        );
        assert_eq!(sent("br", only), (None, &b"body{}"[..]));
    }

    /// A coding counts when it is named without the weight zero, in any
    /// case and with any spaces. A wildcard and an unknown coding accept
    /// nothing, and a later header adds to an earlier one.
    #[test]
    fn accept_encoding_is_read_coding_by_coding() {
        let both = Accepts {
            brotli: true,
            gzip: true,
        };
        let brotli = Accepts {
            brotli: true,
            gzip: false,
        };
        let gzip = Accepts {
            brotli: false,
            gzip: true,
        };
        let none = Accepts::default();
        for (value, accepted) in [
            ("gzip, deflate, br, zstd", both),
            ("GZIP,BR", both),
            (" br ; q=1.0 , gzip;q=0.5", both),
            ("br;q=0, gzip", gzip),
            ("br;q=0.0, gzip;q=0.001", gzip),
            ("br;q=0.000,gzip; q=0", none),
            ("br, gzip;q=0.", brotli),
            ("br;q=0.1", brotli),
            ("br;Q=0, gzip", gzip),
            ("*", none),
            ("identity, *;q=0.5", none),
            ("brotli, x-gzip, gzipped", none),
            ("br;level=0", brotli),
            ("", none),
        ] {
            assert_eq!(accepts(value), accepted, "{value:?}");
        }
        let mut accepted = accepts("gzip");
        accepted.read("br");
        assert_eq!(accepted, both);
        accepted.read("gzip;q=0");
        assert_eq!(accepted, brotli);
    }

    /// `HEAD` gets the head that `GET` gets, and no body.
    #[test]
    fn head_gets_the_same_head_and_no_body() {
        for path in ["/", "/assets/font.0123456789abcdef.woff2"] {
            for accepted in [Accepts::default(), accepts("br")] {
                let got = answer(SAMPLE, "GET", path, accepted).unwrap();
                let head = answer(SAMPLE, "HEAD", path, accepted).unwrap();
                assert_eq!(head.head, got.head, "{path}");
                assert_eq!(head.body, b"", "{path}");
                assert!(!got.body.is_empty(), "{path}");
            }
        }
    }

    /// Only `GET` and `HEAD`, and only a path of the table byte for byte,
    /// are answered. A file whose kind has no content type is not served.
    #[test]
    fn nothing_else_is_answered() {
        for method in [
            "POST", "PUT", "DELETE", "OPTIONS", "get", "Get", "GETS", "", "HEAD ",
        ] {
            assert_eq!(asked(method, "/", Accepts::default()), None, "{method:?}");
        }
        for path in [
            "",
            "//",
            "/?",
            "/?build=1",
            "/#",
            "/index.html",
            "/assets",
            "/assets/",
            "/assets/font.woff2",
            "/assets/font.0123456789abcdef.woff2/",
            "/assets/font.0123456789abcdef.woff2?",
            "/assets/font.0123456789abcdef.woff2.br",
            "/assets/../",
            "/assets/%66ont.0123456789abcdef.woff2",
            "/ASSETS/font.0123456789abcdef.woff2",
            "assets/font.0123456789abcdef.woff2",
            "http://localhost/",
            "*",
            "/assets/notes.0123456789abcdef.txt",
        ] {
            assert_eq!(asked("GET", path, Accepts::default()), None, "{path:?}");
            assert_eq!(asked("HEAD", path, Accepts::default()), None, "{path:?}");
        }
    }

    /// Each kind of file has its exact content type, and no other kind
    /// has one.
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
            ("/assets/js", None),
            ("/js", None),
            ("", None),
        ] {
            assert_eq!(content_type(path), kind, "{path:?}");
        }
    }

    /// Only what is under `/assets/` is kept.
    #[test]
    fn only_a_file_under_assets_is_kept() {
        assert_eq!(cache_control("/assets/main.0.js"), KEPT);
        for path in [
            "/",
            "/manifest.webmanifest",
            "/assets",
            "/x/assets/main.0.js",
        ] {
            assert_eq!(cache_control(path), NEVER_KEPT, "{path}");
        }
    }

    fn file(path: &str) -> &'static File {
        let found = FILES.iter().find(|file| file.path == path);
        found.unwrap_or_else(|| panic!("the page has no {path}"))
    }

    fn text(path: &str) -> &'static str {
        std::str::from_utf8(file(path).plain).expect("UTF-8")
    }

    /// The one file of the page whose path ends with `extension`.
    fn asset(extension: &str) -> &'static File {
        let mut found = FILES.iter().filter(|file| file.path.ends_with(extension));
        let file = found.next().unwrap_or_else(|| panic!("no {extension}"));
        assert!(found.next().is_none(), "more than one {extension}");
        file
    }

    /// The compiled-in page is the document, the manifest and, under
    /// `/assets/`, one script, one stylesheet, the font in two weights and
    /// the icons; every one of them is answered.
    #[test]
    fn the_page_is_one_document_script_and_stylesheet_with_its_font_icons_and_manifest() {
        let mut kinds: Vec<_> = FILES
            .iter()
            .map(|file| {
                let name = file.path.rsplit_once('/').unwrap().1;
                let (stem, rest) = name.split_once('.').unwrap_or((name, ""));
                let extension = rest
                    .rsplit_once('.')
                    .map_or(rest, |(_, extension)| extension);
                format!("{stem} {extension}")
            })
            .collect();
        kinds.sort();
        assert_eq!(
            kinds,
            [
                " ",
                "JetBrainsMono-Bold woff2",
                "JetBrainsMono-Regular woff2",
                "icon-192 png",
                "icon-512 png",
                "main css",
                "main js",
                "manifest webmanifest",
            ]
        );
        for file in FILES {
            let answer = answer(FILES, "GET", file.path, Accepts::default());
            assert_eq!(
                answer.map(|answer| answer.body),
                Some(file.plain),
                "{}",
                file.path
            );
        }
    }

    /// Every file but the document and the manifest is under `/assets/`
    /// with the first 16 hexadecimal digits of its content's SHA-256 in
    /// its name, so a changed file has another name.
    #[test]
    fn a_kept_file_is_named_after_its_content() {
        for file in FILES {
            if ["/", "/manifest.webmanifest"].contains(&file.path) {
                assert_eq!(cache_control(file.path), NEVER_KEPT);
                continue;
            }
            assert_eq!(cache_control(file.path), KEPT, "{}", file.path);
            let digest = Sha256::digest(file.plain);
            let hash: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
            let named: Vec<_> = file.path.split('.').collect();
            assert_eq!(named.len(), 3, "{}", file.path);
            assert_eq!(named[1], &hash[..16], "{}", file.path);
        }
    }

    /// The text files have both compressed copies, each smaller than the
    /// file. The fonts and icons, which are compressed already, have none.
    #[test]
    fn text_files_have_compressed_copies() {
        for file in FILES {
            let text = [".js", ".css", ".webmanifest"]
                .iter()
                .any(|extension| file.path.ends_with(extension))
                || file.path == "/";
            assert_eq!(file.brotli.is_some(), text, "{}", file.path);
            assert_eq!(file.gzip.is_some(), text, "{}", file.path);
            for copy in file.brotli.iter().chain(&file.gzip) {
                assert!(copy.len() < file.plain.len(), "{}", file.path);
                // gzip's magic number, which Brotli has none of.
                assert_eq!(copy.starts_with(&[0x1f, 0x8b]), file.gzip == Some(*copy));
            }
        }
    }

    /// The document states the build, and names the script, the stylesheet,
    /// an icon and the manifest by the paths they are served at. The
    /// stylesheet names both fonts, and the manifest the icons.
    #[test]
    fn the_document_states_the_build_and_names_its_files_by_their_served_paths() {
        assert_eq!(BUILD.len(), 16);
        assert!(
            BUILD
                .bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
        );
        let document = text("/");
        assert!(document.contains(&format!("<html lang=\"en\" data-build=\"{BUILD}\">")));
        let script = format!(
            "<script type=\"module\" src=\"{}\"></script>",
            asset(".js").path
        );
        assert!(document.contains(&script), "{document}");
        let sheet = format!("<link rel=\"stylesheet\" href=\"{}\">", asset(".css").path);
        assert!(document.contains(&sheet), "{document}");
        assert!(document.contains("<link rel=\"manifest\" href=\"/manifest.webmanifest\">"));
        let served = |referrer: &'static str| {
            let mut paths: Vec<_> = referrer
                .match_indices("/assets/")
                .map(|(start, _)| {
                    let rest = &referrer[start..];
                    &rest[..rest.find(['"', ')']).expect("the reference's end")]
                })
                .collect();
            paths.sort();
            paths.dedup();
            for path in &paths {
                file(path);
            }
            paths
        };
        assert_eq!(served(document).len(), 3, "{document}");
        let fonts = served(text(asset(".css").path));
        assert_eq!(fonts.len(), 2);
        assert!(fonts.iter().all(|font| font.ends_with(".woff2")));
        let icons = served(text("/manifest.webmanifest"));
        assert_eq!(icons.len(), 2);
        assert!(icons.iter().all(|icon| icon.ends_with(".png")));
    }

    /// No source map is in the page, and no file points at one.
    #[test]
    fn no_source_map_is_in_the_page() {
        for file in FILES {
            assert!(!file.path.contains(".map"), "{}", file.path);
            let points = |bytes: &[u8]| {
                bytes
                    .windows(16)
                    .any(|window| window == b"sourceMappingURL")
            };
            assert!(!points(file.plain), "{}", file.path);
        }
    }
}
