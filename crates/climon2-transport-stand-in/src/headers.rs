//! What the transport stand-in does to the address headers of a request
//! on its way to the web monitor: nothing, or what a transport that
//! rewrites them does.
//!
//! The rewriting is the one measured on a live dev tunnel
//! ([#660](https://github.com/jackgeek/climon2/issues/660)): `Host`
//! becomes `localhost` on the port the transport forwards to, an `Origin`
//! that is the transport's own public address becomes that `localhost`
//! over plain HTTP, and any other `Origin` passes as it came. A transport
//! may also say in `X-Forwarded-Host` which address the browser asked
//! for, in place of whatever the browser sent there.
//!
//! Everything else in a request passes byte for byte: the stand-in adds
//! no header of its own choosing and mends nothing.

/// What becomes of one address header.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Header {
    /// It passes as the browser sent it.
    Unchanged,
    /// It is rewritten to name `localhost` on the forwarded port.
    Rewritten,
}

/// What becomes of `X-Forwarded-Host`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Forwarded {
    /// What the browser sent passes as it came, and nothing is added.
    Passed,
    /// The transport states its public address there, once, in place of
    /// anything the browser sent.
    Stated,
}

/// How a transport treats the address headers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Headers {
    pub host: Header,
    pub origin: Header,
    pub forwarded_host: Forwarded,
}

impl Headers {
    /// Both header options set to unchanged, which is the supported way
    /// to run a dev tunnel: the transport still states its public address
    /// in `X-Forwarded-Host`.
    pub const UNCHANGED: Self = Self {
        host: Header::Unchanged,
        origin: Header::Unchanged,
        forwarded_host: Forwarded::Stated,
    };

    /// A dev tunnel's default: both headers rewritten, and the public
    /// address stated in `X-Forwarded-Host`.
    pub const REWRITTEN: Self = Self {
        host: Header::Rewritten,
        origin: Header::Rewritten,
        forwarded_host: Forwarded::Stated,
    };

    /// A transport that changes nothing and adds nothing.
    pub const PASSED: Self = Self {
        host: Header::Unchanged,
        origin: Header::Unchanged,
        forwarded_host: Forwarded::Passed,
    };
}

/// The two addresses a rewriting needs.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Ends<'a> {
    /// The transport's public address as `Host` names it: its name and
    /// its port.
    pub public: &'a str,
    /// The port the transport forwards to: the web monitor's own.
    pub port: u16,
}

/// The end of a request's first line and headers.
const BLANK_LINE: &[u8] = b"\r\n\r\n";

/// Where the first line and headers of the request that `bytes` begin
/// end, the blank line included. None while they are not whole.
#[must_use]
pub fn head_length(bytes: &[u8]) -> Option<usize> {
    let blank = bytes
        .windows(BLANK_LINE.len())
        .position(|window| window == BLANK_LINE);
    blank.map(|start| start + BLANK_LINE.len())
}

/// The name of the header that `line` holds, when it has one.
fn name(line: &str) -> Option<&str> {
    line.split_once(':').map(|(name, _)| name.trim())
}

/// Whether `line` is a header named `named`, in any case.
pub(crate) fn is(line: &str, named: &str) -> bool {
    name(line).is_some_and(|name| name.eq_ignore_ascii_case(named))
}

/// `head`, a request's first line and headers with their blank line, as a
/// transport that treats the address headers as `headers` says sends it
/// on between `ends`. A head that is not text passes as it came.
#[must_use]
pub fn forwarded(head: &[u8], headers: Headers, ends: Ends<'_>) -> Vec<u8> {
    let Ok(text) = std::str::from_utf8(head) else {
        return head.to_vec();
    };
    let Some(text) = text.strip_suffix("\r\n\r\n") else {
        return head.to_vec();
    };
    let local = format!("localhost:{}", ends.port);
    let mut lines: Vec<String> = Vec::new();
    for (index, line) in text.split("\r\n").enumerate() {
        if index == 0 {
            lines.push(line.to_owned());
        } else if is(line, "Host") && headers.host == Header::Rewritten {
            lines.push(format!("Host: {local}"));
        } else if is(line, "Origin") && headers.origin == Header::Rewritten {
            lines.push(origin(line, ends, &local));
        } else if !(is(line, "X-Forwarded-Host") && headers.forwarded_host == Forwarded::Stated) {
            lines.push(line.to_owned());
        }
    }
    if headers.forwarded_host == Forwarded::Stated {
        lines.push(format!("X-Forwarded-Host: {}", ends.public));
    }
    format!("{}\r\n\r\n", lines.join("\r\n")).into_bytes()
}

/// The `Origin` header `line` as a rewriting transport sends it on: its
/// own public address becomes `local` over plain HTTP, and any other
/// passes as it came.
fn origin(line: &str, ends: Ends<'_>, local: &str) -> String {
    let value = line.split_once(':').map_or("", |(_, value)| value.trim());
    if value == format!("https://{}", ends.public) {
        format!("Origin: http://{local}")
    } else {
        line.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ENDS: Ends<'static> = Ends {
        public: "front.example:8443",
        port: 7280,
    };

    const REQUEST: &str = "POST /pair?build=1 HTTP/1.1\r\nHost: front.example:8443\r\n\
        Origin: https://front.example:8443\r\nContent-Length: 2\r\n\r\n";

    fn sent(request: &str, headers: Headers) -> String {
        String::from_utf8(forwarded(request.as_bytes(), headers, ENDS)).unwrap()
    }

    /// A transport that changes nothing sends every byte on as it came, a
    /// request that is malformed included.
    #[test]
    fn a_transport_that_changes_nothing_sends_the_request_as_it_came() {
        for request in [
            REQUEST,
            "GET / HTTP/1.1\r\n\r\n",
            "GET / HTTP/1.1\r\nHost: a\r\nhost: b\r\nX-Forwarded-Host: c\r\nno colon\r\n\r\n",
            "nonsense\r\n\r\n",
        ] {
            assert_eq!(sent(request, Headers::PASSED), request, "{request:?}");
        }
    }

    /// With both header options unchanged, the address headers pass as
    /// they came, and the transport states its public address once.
    #[test]
    fn unchanged_headers_pass_and_the_public_address_is_stated() {
        assert_eq!(
            sent(REQUEST, Headers::UNCHANGED),
            "POST /pair?build=1 HTTP/1.1\r\nHost: front.example:8443\r\n\
             Origin: https://front.example:8443\r\nContent-Length: 2\r\n\
             X-Forwarded-Host: front.example:8443\r\n\r\n"
        );
        let claimed = "GET / HTTP/1.1\r\nHost: front.example:8443\r\n\
            X-Forwarded-Host: localhost\r\nx-forwarded-host: other.example\r\n\r\n";
        assert_eq!(
            sent(claimed, Headers::UNCHANGED),
            "GET / HTTP/1.1\r\nHost: front.example:8443\r\n\
             X-Forwarded-Host: front.example:8443\r\n\r\n",
            "what the browser sent there is replaced"
        );
    }

    /// The default rewriting names `localhost` on the forwarded port in
    /// `Host`, and in an `Origin` that was the transport's own address.
    /// Any other `Origin` passes as it came.
    #[test]
    fn rewritten_headers_name_localhost_on_the_forwarded_port() {
        assert_eq!(
            sent(REQUEST, Headers::REWRITTEN),
            "POST /pair?build=1 HTTP/1.1\r\nHost: localhost:7280\r\n\
             Origin: http://localhost:7280\r\nContent-Length: 2\r\n\
             X-Forwarded-Host: front.example:8443\r\n\r\n"
        );
        for other in [
            "https://other.example",
            "http://front.example:8443",
            "https://front.example",
            "null",
            "",
        ] {
            let request = format!("GET /socket HTTP/1.1\r\nHOST: x\r\norigin: {other}\r\n\r\n");
            assert_eq!(
                sent(&request, Headers::REWRITTEN),
                format!(
                    "GET /socket HTTP/1.1\r\nHost: localhost:7280\r\norigin: {other}\r\n\
                     X-Forwarded-Host: front.example:8443\r\n\r\n"
                ),
                "{other:?}"
            );
        }
    }

    /// Each option stands alone.
    #[test]
    fn each_header_option_stands_alone() {
        let only_host = Headers {
            host: Header::Rewritten,
            ..Headers::PASSED
        };
        assert_eq!(
            sent(REQUEST, only_host),
            REQUEST.replace("Host: front.example:8443", "Host: localhost:7280")
        );
        let only_origin = Headers {
            origin: Header::Rewritten,
            ..Headers::PASSED
        };
        assert_eq!(
            sent(REQUEST, only_origin),
            REQUEST.replace(
                "Origin: https://front.example:8443",
                "Origin: http://localhost:7280"
            )
        );
        let first_line = "GET /Host:Origin: HTTP/1.1\r\n\r\n";
        assert_eq!(
            sent(first_line, Headers::REWRITTEN),
            "GET /Host:Origin: HTTP/1.1\r\nX-Forwarded-Host: front.example:8443\r\n\r\n",
            "the first line is no header"
        );
    }

    /// A head that is not text, or has no blank line, passes as it came.
    #[test]
    fn what_is_no_head_passes_as_it_came() {
        for bytes in [
            &b"GET / HTTP/1.1\r\nHost: \xff\r\n\r\n"[..],
            b"GET / HTTP/1.1\r\n",
        ] {
            assert_eq!(forwarded(bytes, Headers::REWRITTEN, ENDS), bytes);
        }
    }

    /// The head ends with its first blank line.
    #[test]
    fn the_head_ends_with_its_blank_line() {
        assert_eq!(head_length(b"GET / HTTP/1.1\r\n\r\nbody\r\n\r\n"), Some(18));
        assert_eq!(head_length(b"\r\n\r\n"), Some(4));
        assert_eq!(head_length(b"GET / HTTP/1.1\r\n\r"), None);
        assert_eq!(head_length(b""), None);
    }
}
