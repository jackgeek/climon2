//! Every answer the web monitor gives is made here, so that none lacks the
//! fixed headers (resolution #1014, items 7 to 13): a file of the page, a
//! refusal and the redirect alike.
//!
//! Each answer carries the content security policy, the headers that keep
//! other sites from framing the page, reading an answer or keeping a
//! handle on its window, an exact content type, and `Connection: close`.
//! None carries a header that grants another site access to it, a `Server`
//! header, `Strict-Transport-Security` or `Service-Worker-Allowed`: no
//! such header is written anywhere in this crate.
//!
//! A refusal is one fixed status and one fixed line. It repeats nothing
//! from the request, and is never stored.
use crate::refused::Reason;

/// A whole answer: its status line and headers, and the body that follows
/// them, which is none for a `HEAD`. A body that was made for this one
/// answer is no fixed text of this program: it is kept with the head
/// ([`made`]).
#[derive(Debug, Eq, PartialEq)]
pub(crate) struct Answer {
    pub(crate) head: Vec<u8>,
    pub(crate) body: &'static [u8],
}

/// The content security policy of every answer (resolution #1014, items 7
/// to 9, with the one named exception of #1145, item 7). Styles written
/// into the page are its one relaxation, which xterm.js needs. Where a
/// browser supports it, the page's script cannot turn text into markup or
/// script; `climon2-worker` is the one name an exception may have.
pub(crate) const POLICY: &str = "default-src 'none'; script-src 'self'; \
    style-src 'self' 'unsafe-inline'; connect-src 'self'; img-src 'self' data:; \
    font-src 'self'; manifest-src 'self'; worker-src 'self'; base-uri 'none'; \
    form-action 'none'; frame-ancestors 'none'; require-trusted-types-for 'script'; \
    trusted-types climon2-worker";

/// What the page may ask a browser for: reading and writing the clipboard,
/// passkeys, full screen and the screen wake lock (#1934), at its own
/// address. Every other feature named here is denied.
///
/// A browser says in its console that it does not know a name it has no
/// feature for, so the list holds only names that a browser knows on some
/// platform. `bluetooth` and `web-share` stay although Chromium on Linux
/// has neither feature: it has both on Windows and macOS, where the denial
/// counts.
pub(crate) const PERMISSIONS: &str = "accelerometer=(), autoplay=(), bluetooth=(), camera=(), \
    compute-pressure=(), cross-origin-isolated=(), display-capture=(), encrypted-media=(), \
    gamepad=(), geolocation=(), gyroscope=(), hid=(), \
    identity-credentials-get=(), idle-detection=(), local-fonts=(), magnetometer=(), \
    microphone=(), midi=(), otp-credentials=(), payment=(), picture-in-picture=(), \
    serial=(), speaker-selection=(), storage-access=(), usb=(), \
    web-share=(), window-management=(), xr-spatial-tracking=(), clipboard-read=(self), \
    clipboard-write=(self), publickey-credentials-create=(self), \
    publickey-credentials-get=(self), fullscreen=(self), screen-wake-lock=(self)";

/// The headers every answer carries besides its own, in the order sent.
pub(crate) const FIXED: [(&str, &str); 8] = [
    ("Content-Security-Policy", POLICY),
    ("X-Frame-Options", "DENY"),
    ("Cross-Origin-Opener-Policy", "same-origin"),
    ("Cross-Origin-Resource-Policy", "same-origin"),
    ("X-Content-Type-Options", "nosniff"),
    ("Referrer-Policy", "no-referrer"),
    ("X-Robots-Tag", "noindex, nofollow"),
    ("Permissions-Policy", PERMISSIONS),
];

/// An answer that is fetched afresh every time: a browser never stores it.
pub(crate) const NEVER_KEPT: &str = "no-store";

const PLAIN: &str = "text/plain; charset=utf-8";
const JSON: &str = "application/json";

/// The status line and headers of an answer with `status`, whose body is
/// `length` bytes of the content type `kind`, kept by a browser as `cache`
/// says. `own` are the headers that only this answer has. The fixed
/// headers follow, and the connection closes after every answer.
pub(crate) fn head(
    status: &str,
    kind: &str,
    length: usize,
    cache: &str,
    own: &[(&str, &str)],
) -> Vec<u8> {
    let mut head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {length}\r\n\
         Cache-Control: {cache}\r\n"
    );
    for (name, value) in own.iter().chain(&FIXED) {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str("Connection: close\r\n\r\n");
    head.into_bytes()
}

/// An answer of one fixed plain-text line, never stored: `whole` with the
/// line, or its status line and headers alone.
fn line(status: &str, line: &'static str, own: &[(&str, &str)], whole: bool) -> Answer {
    Answer {
        head: head(status, PLAIN, line.len(), NEVER_KEPT, own),
        body: if whole { line.as_bytes() } else { b"" },
    }
}

/// The answer to a pairing request: one of a few fixed JSON objects, with
/// status 200, never stored.
pub(crate) fn object(json: &'static str) -> Answer {
    Answer {
        head: head("200 OK", JSON, json.len(), NEVER_KEPT, &[]),
        body: json.as_bytes(),
    }
}

/// The answer to a pairing request whose JSON object `json` was made for
/// it: as [`object`], with the body kept after the head.
pub(crate) fn made(json: &str) -> Answer {
    let mut head = head("200 OK", JSON, json.len(), NEVER_KEPT, &[]);
    head.extend_from_slice(json.as_bytes());
    Answer { head, body: b"" }
}

/// The answer that makes a connection the socket: the upgrade a browser
/// asked for, with `accept` proving that this web monitor read its
/// request. It has no body, so it states no content type, and the
/// connection stays open. The fixed headers follow, as on every answer.
pub(crate) fn switching(accept: &str) -> Answer {
    let mut head = format!(
        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\n\
         Connection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n"
    );
    for (name, value) in &FIXED {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str("\r\n");
    Answer {
        head: head.into_bytes(),
        body: b"",
    }
}

/// One of the fixed refusals (web view protocol, HTTP paths, Refusals).
#[derive(Debug, Eq, PartialEq)]
pub(crate) struct Refusal {
    status: &'static str,
    line: &'static str,
    /// What it is counted as.
    pub(crate) reason: Reason,
}

impl Refusal {
    /// The first line and headers of the request are larger than 32 KiB,
    /// or more than this web monitor reads.
    pub(crate) const HEADERS: Self = Self {
        status: "431 Request Header Fields Too Large",
        line: "Request headers too large\n",
        reason: Reason::Headers,
    };
    /// The request names an address that the web monitor does not serve.
    pub(crate) const ADDRESS: Self = Self {
        status: "421 Misdirected Request",
        line: "climon2: the web monitor is not served at this address. To serve it here, add \
               the address to the web.addresses setting.\n",
        reason: Reason::Address,
    };
    /// The method and path are not on the closed list.
    pub(crate) const PATH: Self = Self {
        status: "404 Not Found",
        line: "Not found\n",
        reason: Reason::Path,
    };
    /// The request does not come from the web monitor's own page.
    pub(crate) const ORIGIN: Self = Self {
        status: "403 Forbidden",
        line: "Forbidden\n",
        reason: Reason::Origin,
    };
    /// The request has a body where none is read, or one over the cap.
    pub(crate) const BODY: Self = Self {
        status: "413 Content Too Large",
        line: "Request body too large or not allowed\n",
        reason: Reason::Body,
    };

    /// The page that asks is of another build than this web monitor, or
    /// states none.
    pub(crate) const BUILD: Self = Self {
        status: "409 Conflict",
        line: "This page is from another version of climon2. Reload it.\n",
        reason: Reason::Build,
    };
    /// The request is not what its path expects: a `POST` whose body is
    /// not the object, or a request for the socket that is no WebSocket
    /// upgrade.
    pub(crate) const OBJECT: Self = Self {
        status: "400 Bad Request",
        line: "Bad request\n",
        reason: Reason::Request,
    };

    /// The refusal as an answer: `whole` with its line, or its status
    /// line and headers alone.
    pub(crate) fn answer(&self, whole: bool) -> Answer {
        line(self.status, self.line, &[], whole)
    }
}

/// The address of the web monitor that listens on `port`: `localhost` on
/// that port, the one address it is served at so far.
pub(crate) fn localhost(port: u16) -> String {
    format!("http://localhost:{port}")
}

/// The redirect to the root of `localhost` on `port`, the web monitor's
/// own. Nothing of it comes from a request.
pub(crate) fn redirect(port: u16, whole: bool) -> Answer {
    let root = format!("{}/", localhost(port));
    line(
        "307 Temporary Redirect",
        "Redirecting to localhost\n",
        &[("Location", &root)],
        whole,
    )
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// The status line, the headers in order and the body of `answer`.
    pub(crate) fn parts(answer: &Answer) -> (String, Vec<(String, String)>, &'static [u8]) {
        let head = std::str::from_utf8(&answer.head).unwrap();
        let lines = head
            .strip_suffix("\r\n\r\n")
            .expect("a blank line ends the head");
        let mut lines = lines.split("\r\n");
        let status = lines.next().unwrap().to_owned();
        let headers = lines
            .map(|line| {
                let (name, value) = line.split_once(": ").expect("a header");
                (name.to_owned(), value.to_owned())
            })
            .collect();
        (status, headers, answer.body)
    }

    /// The headers every answer ends with, written out here by hand from
    /// resolution #1014, items 7, 9 and 11, and #1145, item 7.
    pub(crate) fn fixed() -> Vec<(String, String)> {
        [
            (
                "Content-Security-Policy",
                "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; \
                 connect-src 'self'; img-src 'self' data:; font-src 'self'; \
                 manifest-src 'self'; worker-src 'self'; base-uri 'none'; form-action 'none'; \
                 frame-ancestors 'none'; require-trusted-types-for 'script'; \
                 trusted-types climon2-worker",
            ),
            ("X-Frame-Options", "DENY"),
            ("Cross-Origin-Opener-Policy", "same-origin"),
            ("Cross-Origin-Resource-Policy", "same-origin"),
            ("X-Content-Type-Options", "nosniff"),
            ("Referrer-Policy", "no-referrer"),
            ("X-Robots-Tag", "noindex, nofollow"),
            ("Permissions-Policy", PERMISSIONS),
            ("Connection", "close"),
        ]
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .to_vec()
    }

    /// The answer that opens the socket is the 101 with the three headers
    /// of the upgrade, then every fixed header but `Connection: close`:
    /// the connection stays. It has no body and states no content.
    #[test]
    fn the_upgrade_is_answered_with_the_101_and_the_fixed_headers() {
        let accept = "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=";
        let (status, headers, body) = parts(&switching(accept));
        assert_eq!(status, "HTTP/1.1 101 Switching Protocols");
        let mut expected: Vec<(String, String)> = [
            ("Upgrade", "websocket"),
            ("Connection", "Upgrade"),
            ("Sec-WebSocket-Accept", accept),
        ]
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .to_vec();
        let mut fixed = fixed();
        assert_eq!(
            fixed.pop(),
            Some(("Connection".to_owned(), "close".to_owned()))
        );
        expected.extend(fixed);
        assert_eq!(headers, expected);
        assert_eq!(body, b"");
    }

    /// The headers of a refusal whose line is `length` bytes, with `own`
    /// between its own three and the fixed ones.
    fn refusal_headers(length: usize, own: &[(&str, &str)]) -> Vec<(String, String)> {
        let length = length.to_string();
        let first = [
            ("Content-Type", "text/plain; charset=utf-8"),
            ("Content-Length", length.as_str()),
            ("Cache-Control", "no-store"),
        ];
        let named = first.iter().chain(own);
        let mut headers: Vec<_> = named
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect();
        headers.extend(fixed());
        headers
    }

    /// Each refusal is its one status and its one line, of an exact type
    /// and stated length, never stored, with every fixed header. Asked for
    /// with `HEAD`, it has the same head and no body.
    #[test]
    fn each_refusal_is_one_fixed_status_and_line_with_every_fixed_header() {
        for (refusal, status, line) in [
            (
                &Refusal::HEADERS,
                "HTTP/1.1 431 Request Header Fields Too Large",
                "Request headers too large\n",
            ),
            (
                &Refusal::ADDRESS,
                "HTTP/1.1 421 Misdirected Request",
                "climon2: the web monitor is not served at this address. To serve it here, \
                 add the address to the web.addresses setting.\n",
            ),
            (&Refusal::PATH, "HTTP/1.1 404 Not Found", "Not found\n"),
            (&Refusal::ORIGIN, "HTTP/1.1 403 Forbidden", "Forbidden\n"),
            (
                &Refusal::BODY,
                "HTTP/1.1 413 Content Too Large",
                "Request body too large or not allowed\n",
            ),
        ] {
            let whole = refusal.answer(true);
            assert_eq!(
                parts(&whole),
                (
                    status.to_owned(),
                    refusal_headers(line.len(), &[]),
                    line.as_bytes()
                )
            );
            let headed = refusal.answer(false);
            assert_eq!(headed.head, whole.head, "{status}");
            assert_eq!(headed.body, b"", "{status}");
        }
    }

    /// The redirect names the root of `localhost` on the port it is given
    /// and nothing else, with every fixed header.
    #[test]
    fn the_redirect_goes_to_the_root_of_localhost_on_the_given_port() {
        let line = "Redirecting to localhost\n";
        for (port, root) in [
            (7280, "http://localhost:7280/"),
            (80, "http://localhost:80/"),
        ] {
            let whole = redirect(port, true);
            assert_eq!(
                parts(&whole),
                (
                    "HTTP/1.1 307 Temporary Redirect".to_owned(),
                    refusal_headers(line.len(), &[("Location", root)]),
                    line.as_bytes()
                )
            );
            let headed = redirect(port, false);
            assert_eq!(headed.head, whole.head);
            assert_eq!(headed.body, b"");
        }
    }

    /// The permissions policy denies every feature it names but the six
    /// the web view uses, which it allows at the page's own address only,
    /// and names no feature twice.
    #[test]
    fn the_permissions_policy_allows_only_what_the_web_view_uses() {
        let mut allowed = Vec::new();
        let mut names = Vec::new();
        for feature in PERMISSIONS.split(", ") {
            let (name, list) = feature.split_once('=').expect("a feature and its list");
            names.push(name);
            match list {
                "()" => {}
                "(self)" => allowed.push(name),
                other => panic!("{name} is allowed for {other}"),
            }
        }
        assert_eq!(
            allowed,
            [
                "clipboard-read",
                "clipboard-write",
                "publickey-credentials-create",
                "publickey-credentials-get",
                "fullscreen",
                "screen-wake-lock"
            ]
        );
        for denied in [
            "camera",
            "microphone",
            "geolocation",
            "display-capture",
            "usb",
            "bluetooth",
            "web-share",
        ] {
            assert!(names.contains(&denied), "{denied}");
        }
        // Names that no browser has a feature for on any platform.
        for unknown in ["ambient-light-sensor", "browsing-topics"] {
            assert!(!names.contains(&unknown), "{unknown}");
        }
        assert_eq!(names.len(), 34);
        let count = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), count);
    }

    /// No header that this crate writes lets another site read an answer,
    /// names the program, tells a browser to insist on HTTPS for the host
    /// or widens a worker's scope.
    #[test]
    fn no_answer_names_a_header_that_must_never_be_sent() {
        let answers = [
            Refusal::PATH.answer(true),
            redirect(1, true),
            Answer {
                head: head("200 OK", "text/html", 0, "no-store", &[("Vary", "x")]),
                body: b"",
            },
        ];
        for answer in &answers {
            let (_, headers, _) = parts(answer);
            for (name, _) in headers {
                let name = name.to_ascii_lowercase();
                assert!(!name.starts_with("access-control-"), "{name}");
                assert!(
                    ![
                        "server",
                        "strict-transport-security",
                        "service-worker-allowed"
                    ]
                    .contains(&name.as_str()),
                    "{name}"
                );
            }
        }
    }
}
