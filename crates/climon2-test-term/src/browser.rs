//! The browser stand-in (spec #1300, Testing Decisions): a test-only
//! program part that speaks a web monitor's protocol as a browser would,
//! exact or with one deliberate defect. It is never shipped. So far it is
//! a **visitor**: it holds no credential, sends one HTTP request on a
//! connection and reads the answer to its end.
//!
//! It checks with its own code. What every answer must carry is written
//! out here by hand, from resolution #1014 (items 7, 9 and 11 to 13, and
//! item 23) and #1145 (item 7), and shares nothing with the web monitor,
//! so that a mistake there cannot hide itself. [`Visitor::ask`] makes
//! those checks on every answer, a refusal and a redirect included, and
//! panics with the first that fails.
//!
//! A request is built exactly as the test says: the stand-in adds no
//! header, so a missing, repeated or malformed one is sent as written.
use crate::web;
use std::net::SocketAddr;

/// The content security policy every answer carries.
pub const POLICY: &str = "default-src 'none'; script-src 'self'; \
    style-src 'self' 'unsafe-inline'; connect-src 'self'; img-src 'self' data:; \
    font-src 'self'; manifest-src 'self'; worker-src 'self'; base-uri 'none'; \
    form-action 'none'; frame-ancestors 'none'; require-trusted-types-for 'script'; \
    trusted-types climon2-worker";

/// The features the page may use, at its own address only: the clipboard,
/// passkeys, full screen and the screen wake lock (#1934). Every other
/// feature the permissions policy names is denied.
pub const ALLOWED_FEATURES: [&str; 6] = [
    "clipboard-read",
    "clipboard-write",
    "publickey-credentials-create",
    "publickey-credentials-get",
    "fullscreen",
    "screen-wake-lock",
];

/// Features a terminal page has no use for, which the permissions policy
/// must deny by name. The policy may deny more.
pub const DENIED_FEATURES: [&str; 10] = [
    "camera",
    "microphone",
    "geolocation",
    "display-capture",
    "usb",
    "serial",
    "hid",
    "bluetooth",
    "payment",
    "midi",
];

/// The headers every answer carries, each exactly once with exactly this
/// value. The permissions policy is checked by [`permissions_fault`].
pub const FIXED: [(&str, &str); 8] = [
    ("Content-Security-Policy", POLICY),
    ("X-Frame-Options", "DENY"),
    ("Cross-Origin-Opener-Policy", "same-origin"),
    ("Cross-Origin-Resource-Policy", "same-origin"),
    ("X-Content-Type-Options", "nosniff"),
    ("Referrer-Policy", "no-referrer"),
    ("X-Robots-Tag", "noindex, nofollow"),
    ("Connection", "close"),
];

/// The exact content types an answer may have.
pub const CONTENT_TYPES: [&str; 8] = [
    "application/json",
    "text/html; charset=utf-8",
    "text/javascript; charset=utf-8",
    "text/css; charset=utf-8",
    "application/manifest+json",
    "font/woff2",
    "image/png",
    "text/plain; charset=utf-8",
];

/// Headers no answer may carry: one that names the program, tells a
/// browser to insist on HTTPS for the host, widens a worker's scope,
/// gives the browser something to send back by itself, or asks it for a
/// password.
pub const NEVER: [&str; 6] = [
    "Server",
    "Strict-Transport-Security",
    "Service-Worker-Allowed",
    "Set-Cookie",
    "WWW-Authenticate",
    "X-Powered-By",
];

/// The headers an answer may carry besides the fixed ones. An answer
/// with any other header is at fault: a header nobody agreed could say
/// something of the machine.
pub const OWN: [&str; 7] = [
    "Content-Type",
    "Content-Length",
    "Cache-Control",
    "Content-Encoding",
    "Vary",
    "Location",
    "Permissions-Policy",
];

/// One HTTP request, sent as written.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Request {
    pub method: String,
    pub target: String,
    /// Header lines in order, each `Name: value` without its line end.
    pub headers: Vec<String>,
    pub body: Vec<u8>,
}

impl Request {
    /// `method target` with no header at all.
    #[must_use]
    pub fn new(method: &str, target: &str) -> Self {
        Self {
            method: method.to_owned(),
            target: target.to_owned(),
            headers: Vec::new(),
            body: Vec::new(),
        }
    }

    /// With one more header line, `Name: value`.
    #[must_use]
    pub fn header(mut self, line: &str) -> Self {
        self.headers.push(line.to_owned());
        self
    }

    /// With `Host: host`.
    #[must_use]
    pub fn host(self, host: &str) -> Self {
        self.header(&format!("Host: {host}"))
    }

    /// With `Origin: origin`.
    #[must_use]
    pub fn origin(self, origin: &str) -> Self {
        self.header(&format!("Origin: {origin}"))
    }

    /// With `body` after the headers. No header is added for it.
    #[must_use]
    pub fn body(mut self, body: &[u8]) -> Self {
        self.body = body.to_vec();
        self
    }

    /// The bytes sent.
    #[must_use]
    pub fn bytes(&self) -> Vec<u8> {
        let mut text = format!("{} {} HTTP/1.1\r\n", self.method, self.target);
        for line in &self.headers {
            text.push_str(line);
            text.push_str("\r\n");
        }
        text.push_str("\r\n");
        [text.as_bytes(), &self.body].concat()
    }

    /// The request in one line, for a failure's message.
    #[must_use]
    pub fn shown(&self) -> String {
        let headers = self.headers.join(" | ");
        let cut: String = headers.chars().take(200).collect();
        format!(
            "{} {} [{cut}] with {} bytes of body",
            self.method,
            self.target.chars().take(80).collect::<String>(),
            self.body.len()
        )
    }
}

/// An answer the stand-in has checked.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Answer {
    /// The status code and its words, such as `404 Not Found`.
    pub status: String,
    pub answer: web::Answer,
}

impl Answer {
    /// The value of the one header named `name`.
    #[must_use]
    pub fn header(&self, name: &str) -> Option<&str> {
        self.answer.header(name)
    }

    /// The body as text.
    ///
    /// # Panics
    ///
    /// When it is not UTF-8.
    #[must_use]
    pub fn text(&self) -> &str {
        std::str::from_utf8(&self.answer.body).expect("a body of text")
    }
}

/// A visitor of the web monitor at one of its listeners.
#[derive(Clone, Copy, Debug)]
pub struct Visitor {
    address: SocketAddr,
}

impl Visitor {
    #[must_use]
    pub fn at(address: SocketAddr) -> Self {
        Self { address }
    }

    /// The listener it visits.
    #[must_use]
    pub fn address(&self) -> SocketAddr {
        self.address
    }

    /// Sends `request` on a connection of its own and returns the checked
    /// answer.
    ///
    /// # Panics
    ///
    /// When the web monitor does not answer in HTTP, or its answer fails
    /// one of the stand-in's checks ([`fault`]).
    #[must_use]
    pub fn ask(&self, request: &Request) -> Answer {
        self.checked(request, &web::ask(self.address, &request.bytes()))
    }

    /// As [`Self::ask`], with the request sent a piece at a time, each
    /// piece `piece` bytes, as a slow visitor sends it.
    ///
    /// # Panics
    ///
    /// As [`Self::ask`].
    #[must_use]
    pub fn ask_slowly(&self, request: &Request, piece: usize) -> Answer {
        let bytes = request.bytes();
        let sent = web::ask_in_pieces(self.address, &bytes, piece);
        self.checked(request, &sent)
    }

    /// What the web monitor sends back for `bytes`, which need be no
    /// request at all, unchecked.
    #[must_use]
    pub fn send(&self, bytes: &[u8]) -> Vec<u8> {
        web::ask(self.address, bytes)
    }

    fn checked(&self, request: &Request, bytes: &[u8]) -> Answer {
        let shown = request.shown();
        let Some(answer) = web::Answer::parse(bytes) else {
            panic!(
                "{} did not answer {shown} in HTTP: {:?}",
                self.address,
                bytes.escape_ascii().to_string()
            )
        };
        if let Some(fault) = fault(&request.method, &answer) {
            panic!("{}'s answer to {shown}: {fault}\n{answer:#?}", self.address);
        }
        let status = answer.status.strip_prefix("HTTP/1.1 ");
        let status = status.expect("checked").to_owned();
        Answer { status, answer }
    }
}

/// The first thing wrong with `answer`, given to a request of `method`:
/// none when it carries everything every answer must and nothing that
/// none may.
#[must_use]
pub fn fault(method: &str, answer: &web::Answer) -> Option<String> {
    let checks = [
        status_fault(answer),
        fixed_fault(answer),
        answer.header("Permissions-Policy").map_or_else(
            || Some("no one Permissions-Policy".to_owned()),
            permissions_fault,
        ),
        never_fault(answer),
        content_fault(method, answer),
    ];
    checks.into_iter().flatten().next()
}

/// The headers of the upgrade itself, which the answer that opens the
/// socket carries and no other answer does.
const UPGRADE: [&str; 3] = ["Upgrade", "Connection", "Sec-WebSocket-Accept"];

/// The first thing wrong with `answer`, the 101 that opens the socket:
/// none when it carries every fixed header but `Connection: close`, the
/// permissions policy, the three headers of the upgrade, and nothing
/// else. It has no body, so it states no content.
#[must_use]
pub fn upgrade_fault(answer: &web::Answer) -> Option<String> {
    let fixed = FIXED.iter().filter(|(name, _)| *name != "Connection");
    let fixed: Vec<_> = fixed.collect();
    let wrong = fixed.iter().find_map(|(name, value)| {
        let got = answer.header(name);
        (got != Some(*value))
            .then(|| format!("{name} is {got:?}, and must be there once as {value:?}"))
    });
    let policy = answer.header("Permissions-Policy").map_or_else(
        || Some("no one Permissions-Policy".to_owned()),
        permissions_fault,
    );
    let other = answer.headers.iter().find_map(|(name, _)| {
        let listed = fixed.iter().any(|(fixed, _)| fixed == name)
            || UPGRADE.contains(&name.as_str())
            || name == "Permissions-Policy";
        (!listed).then(|| format!("it carries {name}, which a 101 does not"))
    });
    let body = (!answer.body.is_empty()).then(|| "it has a body".to_owned());
    [wrong, policy, other, body].into_iter().flatten().next()
}

fn status_fault(answer: &web::Answer) -> Option<String> {
    let status = answer.status.strip_prefix("HTTP/1.1 ");
    let code = status.and_then(|status| status.split(' ').next());
    let known = [
        "200", "307", "400", "403", "404", "409", "413", "421", "431",
    ];
    match code {
        Some(code) if known.contains(&code) => None,
        _ => Some(format!("the status line is {:?}", answer.status)),
    }
}

/// A fixed header that is missing, repeated or has another value.
fn fixed_fault(answer: &web::Answer) -> Option<String> {
    FIXED.iter().find_map(|(name, value)| {
        let got = answer.header(name);
        (got != Some(*value))
            .then(|| format!("{name} is {got:?}, and must be there once as {value:?}"))
    })
}

/// What is wrong with a permissions policy: it must deny every feature
/// it names but the six allowed ones, allow those for the page's own
/// address only, and deny each feature of [`DENIED_FEATURES`] by name.
#[must_use]
pub fn permissions_fault(policy: &str) -> Option<String> {
    let mut named = Vec::new();
    for feature in policy.split(',') {
        let Some((name, list)) = feature.trim().split_once('=') else {
            return Some(format!("the permissions policy holds {feature:?}"));
        };
        let allowed = ALLOWED_FEATURES.contains(&name);
        let expected = if allowed { "(self)" } else { "()" };
        if list != expected {
            return Some(format!("the permissions policy gives {name} to {list}"));
        }
        named.push(name);
    }
    let needed = ALLOWED_FEATURES.iter().chain(&DENIED_FEATURES);
    let missing = needed.copied().find(|name| !named.contains(name));
    missing.map(|name| format!("the permissions policy does not name {name}"))
}

/// A header that no answer may carry, or one outside the agreed list.
fn never_fault(answer: &web::Answer) -> Option<String> {
    answer.headers.iter().find_map(|(name, _)| {
        let forbidden = NEVER.iter().any(|never| never.eq_ignore_ascii_case(name))
            || name.to_ascii_lowercase().starts_with("access-control-");
        let agreed = FIXED.iter().any(|(fixed, _)| fixed == name) || OWN.contains(&name.as_str());
        match (forbidden, agreed) {
            (true, _) => Some(format!("it carries {name}")),
            (false, false) => Some(format!("it carries {name}, which is on no list")),
            (false, true) => None,
        }
    })
}

/// A content type that is not exact, a length that is not the body's, a
/// body after a `HEAD`, or no word on whether the answer may be stored.
fn content_fault(method: &str, answer: &web::Answer) -> Option<String> {
    let kind = answer.header("Content-Type");
    if !kind.is_some_and(|kind| CONTENT_TYPES.contains(&kind)) {
        return Some(format!("Content-Type is {kind:?}"));
    }
    let length = answer.header("Content-Length");
    let stated = length.and_then(|length| length.parse::<usize>().ok());
    let sent = answer.body.len();
    let whole = method != "HEAD";
    if stated.is_none() || (whole && stated != Some(sent)) || (!whole && sent != 0) {
        return Some(format!(
            "Content-Length is {length:?} and the body is {sent} bytes"
        ));
    }
    let cache = answer.header("Cache-Control");
    let known = ["no-store", "public, max-age=31536000, immutable"];
    (!cache.is_some_and(|cache| known.contains(&cache)))
        .then(|| format!("Cache-Control is {cache:?}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PERMISSIONS: &str = "camera=(), microphone=(), geolocation=(), display-capture=(), \
        usb=(), serial=(), hid=(), bluetooth=(), payment=(), midi=(), \
        clipboard-read=(self), clipboard-write=(self), \
        publickey-credentials-create=(self), publickey-credentials-get=(self), \
        fullscreen=(self), screen-wake-lock=(self)";

    /// An answer with everything every answer must carry.
    fn sound() -> web::Answer {
        let mut headers = vec![
            ("Content-Type", "text/plain; charset=utf-8"),
            ("Content-Length", "10"),
            ("Cache-Control", "no-store"),
        ];
        headers.extend(FIXED);
        headers.push(("Permissions-Policy", PERMISSIONS));
        web::Answer {
            status: "HTTP/1.1 404 Not Found".to_owned(),
            headers: headers
                .into_iter()
                .map(|(name, value)| (name.to_owned(), value.to_owned()))
                .collect(),
            body: b"Not found\n".to_vec(),
        }
    }

    fn changed(change: impl FnOnce(&mut web::Answer)) -> Option<String> {
        let mut answer = sound();
        change(&mut answer);
        fault("GET", &answer)
    }

    fn set(name: &'static str, value: &'static str) -> impl FnOnce(&mut web::Answer) {
        move |answer| {
            for header in &mut answer.headers {
                if header.0 == name {
                    value.clone_into(&mut header.1);
                }
            }
        }
    }

    /// A sound answer passes, with its body or, after a `HEAD`, without.
    #[test]
    fn a_sound_answer_has_no_fault() {
        assert_eq!(fault("GET", &sound()), None);
        let mut headed = sound();
        headed.body.clear();
        assert_eq!(fault("HEAD", &headed), None);
    }

    /// Each fixed header that is missing, repeated or changed is a fault.
    #[test]
    fn a_missing_repeated_or_changed_fixed_header_is_a_fault() {
        for (name, value) in FIXED {
            let missing = changed(|answer| answer.headers.retain(|header| header.0 != name));
            assert!(
                missing.is_some_and(|fault| fault.starts_with(name)),
                "{name}"
            );
            let repeated = changed(|answer| {
                answer.headers.push((name.to_owned(), value.to_owned()));
            });
            assert!(repeated.is_some(), "{name}");
            assert!(changed(set(name, "other")).is_some(), "{name}");
        }
        assert!(changed(set("Content-Security-Policy", "default-src 'self'")).is_some());
    }

    /// A header that no answer may carry is a fault, whatever its case.
    #[test]
    fn a_header_that_must_never_be_sent_is_a_fault() {
        for name in [
            "Server",
            "server",
            "Strict-Transport-Security",
            "Service-Worker-Allowed",
            "Set-Cookie",
            "Access-Control-Allow-Origin",
            "access-control-allow-credentials",
            "Access-Control-Max-Age",
        ] {
            let found = changed(|answer| answer.headers.push((name.to_owned(), "*".to_owned())));
            assert_eq!(found, Some(format!("it carries {name}")));
        }
        for name in ["X-Hostname", "Date", "Via"] {
            let found = changed(|answer| answer.headers.push((name.to_owned(), "x".to_owned())));
            let expected = format!("it carries {name}, which is on no list");
            assert_eq!(found, Some(expected));
        }
    }

    /// A status outside the protocol's list, a content type that is not
    /// exact, a wrong length, a body after a `HEAD` and a missing or
    /// unknown caching rule are faults.
    #[test]
    fn a_wrong_status_type_length_or_caching_rule_is_a_fault() {
        assert!(changed(|answer| answer.status = "HTTP/1.1 500 Oops".to_owned()).is_some());
        assert!(changed(|answer| answer.status = "HTTP/1.0 404 Not Found".to_owned()).is_some());
        assert!(changed(set("Content-Type", "text/plain")).is_some());
        assert!(changed(set("Content-Type", "text/html")).is_some());
        assert!(changed(set("Content-Length", "9")).is_some());
        assert!(changed(set("Content-Length", "ten")).is_some());
        assert!(changed(set("Cache-Control", "public")).is_some());
        assert!(
            changed(|answer| answer.headers.retain(|header| header.0 != "Cache-Control")).is_some()
        );
        assert!(fault("HEAD", &sound()).is_some());
    }

    /// The permissions policy must deny what it names, allow the six
    /// features for the page alone and name every feature it must deny.
    #[test]
    fn a_permissions_policy_that_allows_more_or_names_less_is_a_fault() {
        assert_eq!(permissions_fault(PERMISSIONS), None);
        for policy in [
            PERMISSIONS.replace("camera=()", "camera=(self)"),
            PERMISSIONS.replace("camera=()", "camera=*"),
            PERMISSIONS.replace("camera=(), ", ""),
            PERMISSIONS.replace("clipboard-read=(self)", "clipboard-read=*"),
            PERMISSIONS.replace("clipboard-read=(self)", "clipboard-read=()"),
            PERMISSIONS.replace(", publickey-credentials-get=(self)", ""),
            PERMISSIONS.replace("fullscreen=(self)", "fullscreen=()"),
            PERMISSIONS.replace("fullscreen=(self)", "fullscreen=*"),
            PERMISSIONS.replace(
                "fullscreen=(self)",
                "fullscreen=(self \"https://example.com\")",
            ),
            PERMISSIONS.replace("screen-wake-lock=(self)", "screen-wake-lock=()"),
            PERMISSIONS.replace("screen-wake-lock=(self)", "screen-wake-lock=*"),
            PERMISSIONS.replace(", screen-wake-lock=(self)", ""),
            format!("{PERMISSIONS}, nonsense"),
            String::new(),
        ] {
            assert!(permissions_fault(&policy).is_some(), "{policy}");
            let found = changed(|answer| {
                answer
                    .headers
                    .retain(|header| header.0 != "Permissions-Policy");
                answer
                    .headers
                    .push(("Permissions-Policy".to_owned(), policy.clone()));
            });
            assert!(found.is_some(), "{policy}");
        }
        let none = changed(|answer| {
            answer
                .headers
                .retain(|header| header.0 != "Permissions-Policy")
        });
        assert_eq!(none, Some("no one Permissions-Policy".to_owned()));
    }

    /// A request is sent exactly as written, with nothing added.
    #[test]
    fn a_request_is_sent_as_written() {
        let request = Request::new("POST", "/pair?build=1")
            .host("localhost:7280")
            .origin("http://localhost:7280")
            .header("Content-Length: 2")
            .body(b"{}");
        assert_eq!(
            request.bytes(),
            b"POST /pair?build=1 HTTP/1.1\r\nHost: localhost:7280\r\n\
              Origin: http://localhost:7280\r\nContent-Length: 2\r\n\r\n{}"
        );
        assert_eq!(Request::new("GET", "/").bytes(), b"GET / HTTP/1.1\r\n\r\n");
    }
}
