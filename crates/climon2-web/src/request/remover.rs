//! The answer to a browser that asks for a worker's script the web
//! monitor does not serve (resolution #1014, item 28; threat model,
//! THR-19). A browser keeps a worker that a page at this address once
//! registered, and asks for its script again from time to time. The web
//! monitor registers one worker at most, the notification worker at
//! [`OWN`], so a request for any other worker's script is for one that
//! another program left in the browser while it answered here. It gets a
//! worker that removes itself and reloads its pages, which then load from
//! the web monitor.
//!
//! - **Which request.** A `GET` that the browser marks as fetching a
//!   worker's script, with a `Service-Worker` header that says `script`,
//!   for any target but [`OWN`]. The mark is compared as sent.
//! - **Which checks.** It is checked like a file of the page: its address
//!   first, and it may carry no body. Its path is not checked: that is
//!   the point.
//! - **The answer** is the same for every path: [`SCRIPT`], never stored,
//!   with the headers every answer carries. It widens no scope. It is
//!   answered as a file of the page is, [`WORKER`], which no path names.
//!
//! The notification worker's own path is the one exception, and stays so
//! when that worker is served: a marked request for [`OWN`] is answered
//! as that path is answered without the mark.
use super::Request;
use crate::page::File;

/// The one path a worker of the web monitor's own is served at (web view
/// protocol, HTTP paths).
pub(crate) const OWN: &str = "/notify/worker.js";

/// The header a browser marks a request for a worker's script with, and
/// what it says.
const MARK: (&str, &[u8]) = ("Service-Worker", b"script");

/// The worker that removes itself: it takes the place of the one the
/// browser holds at once, unregisters, and reloads each page it controls.
const SCRIPT: &str = "\
// climon2: this worker is not the web monitor's own. It removes itself and
// reloads its pages.
self.addEventListener(\"install\", () => self.skipWaiting());
self.addEventListener(\"activate\", (event) => {
  event.waitUntil(
    (async () => {
      const pages = await self.clients.matchAll({ type: \"window\" });
      await self.registration.unregister();
      for (const page of pages) {
        page.navigate(page.url).catch(() => {});
      }
    })(),
  );
});
";

impl Request<'_> {
    /// Whether the request asks for the script of a worker that is not
    /// the web monitor's own.
    pub(super) fn for_foreign_worker(&self) -> bool {
        let (name, says) = MARK;
        self.method == "GET" && self.target != OWN && self.all(name).any(|value| value == says)
    }
}

/// The worker that removes itself, as a file. It has no path of its own:
/// it answers at every path, and a file outside `/assets/` is never
/// stored.
pub(super) static WORKER: File = File {
    path: "",
    kind: "text/javascript; charset=utf-8",
    plain: SCRIPT.as_bytes(),
    brotli: None,
    gzip: None,
};

#[cfg(test)]
mod tests {
    // Every expectation is written from the web view protocol's HTTP
    // paths page and resolution #1014, items 23 and 26 to 29.
    use super::*;
    use crate::{
        answers::tests::{fixed, parts},
        request::tests::{
            NOT_FOUND, OK, OPENING, REDIRECT, TOO_LARGE, WORKER, WRONG_ADDRESS, asked, host, status,
        },
    };

    const LOCAL: &str = "Host: localhost:7280\r\n";
    const MARKED: &str = "Service-Worker: script\r\n";

    /// The status of a `GET` of `target` at `localhost` with the header
    /// lines `headers`.
    fn got(target: &str, headers: &str) -> String {
        status("GET", target, &format!("{LOCAL}{headers}"))
    }

    /// A28: a request for a worker's script, whatever its path, gets the
    /// worker that removes itself: JavaScript, never stored, with every
    /// fixed header and no other.
    #[test]
    fn a_request_for_a_foreign_workers_script_gets_the_worker_that_removes_itself() {
        for target in [
            "/",
            "/sw.js",
            "/worker.js",
            "/notify/",
            "/notify/worker.js?",
            "/notify/worker.js?x=1",
            "/notify/other.js",
            "/Notify/worker.js",
            "/notify/worker.js/",
            "//notify/worker.js",
            "/assets/font.0123456789abcdef.woff2",
            "/socket",
            "/socket?build=0123456789abcdef",
            "/pair",
            "/a/deep/path/sw.js?v=2",
        ] {
            let answer = asked(&format!("GET {target} HTTP/1.1\r\n{LOCAL}{MARKED}\r\n"));
            let (status, headers, body) = parts(&answer);
            assert_eq!(status, "HTTP/1.1 200 OK", "{target}");
            let mut expected = vec![
                ("Content-Type", "text/javascript; charset=utf-8".to_owned()),
                ("Content-Length", SCRIPT.len().to_string()),
                ("Cache-Control", "no-store".to_owned()),
            ]
            .into_iter()
            .map(|(name, value)| (name.to_owned(), value))
            .collect::<Vec<_>>();
            expected.extend(fixed());
            assert_eq!(headers, expected, "{target}");
            assert_eq!(body, SCRIPT.as_bytes(), "{target}");
        }
    }

    /// The worker takes the place of the one a browser holds without
    /// waiting, unregisters and reloads its pages. It asks for nothing
    /// and holds nothing of a request.
    #[test]
    fn the_worker_removes_itself_and_reloads_its_pages() {
        for part in [
            "self.addEventListener(\"install\", () => self.skipWaiting());",
            "self.addEventListener(\"activate\", (event) => {",
            "await self.registration.unregister();",
            "self.clients.matchAll({ type: \"window\" })",
            "page.navigate(page.url)",
        ] {
            assert!(SCRIPT.contains(part), "{part}");
        }
        for never in ["fetch", "importScripts", "caches", "http", "message"] {
            assert!(!SCRIPT.contains(never), "{never}");
        }
        assert!(SCRIPT.is_ascii());
    }

    /// A23, A25 and A28: the notification worker's own path is the one
    /// exception. It is answered as it is without the mark: with the
    /// notification worker, never stored, under the fixed headers and no
    /// other, so that nothing widens its scope.
    #[test]
    fn the_web_monitors_own_worker_path_is_the_one_exception() {
        assert_eq!(OWN, "/notify/worker.js");
        let marked = asked(&format!("GET {OWN} HTTP/1.1\r\n{LOCAL}{MARKED}\r\n"));
        let (status, headers, body) = parts(&marked);
        assert_eq!(status, "HTTP/1.1 200 OK");
        assert_eq!(body, WORKER);
        assert_ne!(body, SCRIPT.as_bytes());
        let mut expected: Vec<_> = [
            ("Content-Type", "text/javascript; charset=utf-8".to_owned()),
            ("Content-Length", WORKER.len().to_string()),
            ("Cache-Control", "no-store".to_owned()),
        ]
        .into_iter()
        .map(|(name, value)| (name.to_owned(), value))
        .collect();
        expected.extend(fixed());
        assert_eq!(headers, expected);
        assert_eq!(asked(&format!("GET {OWN} HTTP/1.1\r\n{LOCAL}\r\n")), marked);
        // Its folder holds nothing else, and no page.
        assert_eq!(got("/notify/", ""), NOT_FOUND);
        assert_eq!(got("/notify", ""), NOT_FOUND);
    }

    /// Only a `GET` with the mark as a browser sends it is such a
    /// request. Everything else is answered as it was.
    #[test]
    fn only_a_marked_get_is_a_request_for_a_workers_script() {
        // No mark, or a header that is not the mark.
        for headers in [
            "",
            "Service-Worker: Script\r\n",
            "Service-Worker: scripts\r\n",
            "Service-Worker: \r\n",
            "Service-Worker: script, script\r\n",
            "Service-Worker-Script: script\r\n",
            "X-Service-Worker: script\r\n",
            "Sec-Fetch-Dest: script\r\n",
        ] {
            assert_eq!(got("/sw.js", headers), NOT_FOUND, "{headers:?}");
            assert_eq!(got("/", headers), OK, "{headers:?}");
        }
        // The header's name in any case, the space around a value, which
        // is no part of it, and the mark beside another value of the
        // header.
        for headers in [
            "service-worker: script\r\n",
            "Service-Worker:  script \r\n",
            "SERVICE-WORKER: script\r\n",
            "Service-Worker: other\r\nService-Worker: script\r\n",
            "Service-Worker: script\r\nService-Worker: other\r\n",
        ] {
            assert_eq!(got("/sw.js", headers), OK, "{headers:?}");
        }
        // Another method.
        for method in ["HEAD", "POST", "PUT", "DELETE", "OPTIONS", "get"] {
            let headers = format!("{LOCAL}{MARKED}");
            assert_eq!(status(method, "/sw.js", &headers), NOT_FOUND, "{method}");
        }
        let head = asked(&format!("HEAD / HTTP/1.1\r\n{LOCAL}{MARKED}\r\n"));
        assert_eq!(parts(&head).1[0].1, "text/html; charset=utf-8");
        // The socket still opens for a request without the mark.
        let upgrade = "Origin: http://localhost:7280\r\nUpgrade: websocket\r\n\
            Connection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\
            Sec-WebSocket-Version: 13\r\n";
        assert_eq!(got("/socket?build=0123456789abcdef", upgrade), OPENING);
    }

    /// The address is checked first and the body as for a file: no other
    /// address is answered, and a request with a body is refused. Where
    /// the page was loaded from is not asked: a browser names none.
    #[test]
    fn a_request_for_a_workers_script_passes_the_checks_of_a_file() {
        for (named, expected) in [
            ("localhost", OK),
            ("localhost:7280", OK),
            ("web.example.com", OK),
            ("127.0.0.1:7280", REDIRECT),
            ("[::1]:7280", REDIRECT),
            ("other.example.com", WRONG_ADDRESS),
            ("localhost.example.com", WRONG_ADDRESS),
        ] {
            let headers = format!("{}{MARKED}", host(named));
            assert_eq!(status("GET", "/sw.js", &headers), expected, "{named}");
        }
        let forwarded = format!("{MARKED}X-Forwarded-Host: other.example.com\r\n");
        assert_eq!(got("/sw.js", &forwarded), WRONG_ADDRESS);
        for body in [
            "Content-Length: 1\r\n",
            "Transfer-Encoding: chunked\r\n",
            "Content-Length: x\r\n",
        ] {
            assert_eq!(
                got("/sw.js", &format!("{MARKED}{body}")),
                TOO_LARGE,
                "{body}"
            );
        }
        assert_eq!(got("/sw.js", &format!("{MARKED}Content-Length: 0\r\n")), OK);
        for origin in ["Origin: http://localhost:7280\r\n", "Origin: null\r\n", ""] {
            assert_eq!(got("/sw.js", &format!("{MARKED}{origin}")), OK, "{origin}");
        }
    }
}
