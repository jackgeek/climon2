//! The first line and headers of a visitor's request: whether they are
//! whole yet, and what they ask for.
use super::{HEAD_MOST, HEADERS_MOST};
use crate::{
    answers::{Answer, Refusal},
    page,
    refused::Reason,
    request::{self, Addresses, Asked, Opening, Posting, Request},
};

/// What the bytes read so far are of a request's first line and headers.
#[derive(Debug, Eq, PartialEq)]
pub(super) enum Head {
    /// The answer to the request, whose head is whole.
    Complete(Answer),
    /// The refusal of the request, and what it is counted as: its head is
    /// whole and failed a check, or is already more than this web monitor
    /// reads.
    Refused(Reason, Answer),
    /// A pairing request whose head is whole, and what came of its body
    /// with the head.
    Post(Posting, Vec<u8>),
    /// A request that opens the socket, and what came after its head.
    Socket(Opening, Vec<u8>),
    /// More bytes are needed to tell.
    Partial,
    /// Not an HTTP request: it gets no answer.
    Malformed,
}

/// Reads `bytes` as the start of an HTTP request to the web monitor that
/// is served at `addresses`. A first line and headers longer than [`HEAD_MOST`],
/// or more than [`HEADERS_MOST`] headers, get the refusal for that, whole
/// or not. What follows the first line and headers does not count toward
/// their length.
pub(super) fn head(bytes: &[u8], addresses: &Addresses) -> Head {
    let mut headers = [httparse::EMPTY_HEADER; HEADERS_MOST];
    let mut parsed = httparse::Request::new(&mut headers);
    match parsed.parse(bytes) {
        Ok(httparse::Status::Complete(length)) if length <= HEAD_MOST => {
            let request = Request {
                minor: parsed.version.unwrap_or_default(),
                method: parsed.method.unwrap_or(""),
                target: parsed.path.unwrap_or(""),
                headers: parsed.headers,
            };
            asked(&request, &bytes[length..], addresses)
        }
        Ok(httparse::Status::Partial) if bytes.len() < HEAD_MOST => Head::Partial,
        Ok(_) | Err(httparse::Error::TooManyHeaders) => {
            Head::Refused(Reason::Headers, too_large(bytes))
        }
        Err(_) => Head::Malformed,
    }
}

/// The refusal of a request whose first line and headers are more than
/// this web monitor reads, without a body when the request is a `HEAD`.
fn too_large(bytes: &[u8]) -> Answer {
    Refusal::HEADERS.answer(!bytes.starts_with(b"HEAD "))
}

/// What the whole head `request` is, with `body`, the bytes that came after
/// it so far.
fn asked(request: &Request<'_>, body: &[u8], addresses: &Addresses) -> Head {
    match request::asked(request, addresses, page::FILES, page::BUILD) {
        Asked::Answer(answer) => Head::Complete(answer),
        Asked::Refused(reason, answer) => Head::Refused(reason, answer),
        Asked::Post(posting) => Head::Post(posting, body.to_vec()),
        Asked::Socket(opening) => Head::Socket(opening, body.to_vec()),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::visitors::tests::PORT;

    fn head(bytes: &[u8]) -> Head {
        super::head(bytes, &Addresses::new(PORT, &[]))
    }

    /// Whether `bytes` are a whole head.
    fn whole(bytes: &[u8]) -> bool {
        matches!(head(bytes), Head::Complete(_) | Head::Refused(..))
    }

    /// The refusal of a head that is more than is read.
    fn too_large() -> Head {
        Head::Refused(Reason::Headers, Refusal::HEADERS.answer(true))
    }

    /// A request's head is whole at its blank line, partial before it, and
    /// anything that is not HTTP is malformed. More than 64 headers are
    /// refused as too large.
    #[test]
    fn a_head_is_whole_at_its_blank_line() {
        assert!(whole(b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n"));
        assert!(whole(b"POST /pair HTTP/1.1\r\n\r\nbody"));
        assert_eq!(head(b""), Head::Partial);
        assert_eq!(
            head(b"GET / HTTP/1.1\r\nHost: localhost\r\n"),
            Head::Partial
        );
        assert_eq!(head(b"\x16\x03\x01\x02\x00\x01\x00"), Head::Malformed);
        assert_eq!(head(b"GET / HTTP/1.1\r\nno colon\r\n\r\n"), Head::Malformed);
        let many = "X: y\r\n".repeat(HEADERS_MOST);
        let request = format!("GET /x HTTP/1.1\r\nHost: localhost\r\n{many}\r\n");
        assert_eq!(head(request.as_bytes()), too_large());
        let most = "X: y\r\n".repeat(HEADERS_MOST - 1);
        let request = format!("GET /x HTTP/1.1\r\nHost: localhost\r\n{most}\r\n");
        assert_eq!(head(request.as_bytes()), not_found());
    }

    fn not_found() -> Head {
        Head::Refused(Reason::Path, Refusal::PATH.answer(true))
    }

    /// A pairing request with a body of `length` bytes declared, from the
    /// page of this build.
    pub(crate) fn pairing(length: usize) -> String {
        format!(
            "POST /pair?build={} HTTP/1.1\r\nHost: localhost:{PORT}\r\n\
             Origin: http://localhost:{PORT}\r\nSec-Fetch-Site: same-origin\r\n\
             Content-Type: application/json\r\nContent-Length: {length}\r\n\r\n",
            page::BUILD
        )
    }

    /// The head of a pairing request that passed every check names the
    /// request and holds what followed the head, which begins its body.
    #[test]
    fn a_pairing_requests_head_says_where_its_body_begins() {
        let request = pairing(9);
        let posting = Posting {
            post: crate::request::Post::Pair,
            address: format!("http://localhost:{PORT}"),
            length: 9,
        };
        for body in ["", "{\"a\":1}", "{\"a\":12}", "{\"a\":12} and more"] {
            let whole = format!("{request}{body}");
            let expected = Head::Post(posting.clone(), body.as_bytes().to_vec());
            assert_eq!(head(whole.as_bytes()), expected, "{body}");
        }
    }

    /// 32 KiB of first line and headers is read, and not one byte more,
    /// whole or not: one byte more gets the refusal for that, without a
    /// body when the request is a `HEAD`. A body after the head does not
    /// count.
    #[test]
    fn a_head_over_32_kib_is_refused_as_too_large() {
        let sized = |bytes: usize| {
            let fixed = "GET /x HTTP/1.1\r\nHost: localhost\r\nX: \r\n\r\n".len();
            let filler = "a".repeat(bytes - fixed);
            format!("GET /x HTTP/1.1\r\nHost: localhost\r\nX: {filler}\r\n\r\n")
        };
        let exact = sized(HEAD_MOST);
        assert_eq!(exact.len(), 32 * 1024);
        assert_eq!(head(exact.as_bytes()), not_found());
        assert_eq!(head(format!("{exact}a body").as_bytes()), not_found());
        assert_eq!(head(&exact.as_bytes()[..HEAD_MOST - 1]), Head::Partial);
        assert_eq!(head(sized(HEAD_MOST + 1).as_bytes()), too_large());
        let partial = format!("GET / HTTP/1.1\r\nX: {}", "a".repeat(HEAD_MOST));
        assert_eq!(head(&partial.as_bytes()[..HEAD_MOST - 1]), Head::Partial);
        assert_eq!(head(&partial.as_bytes()[..HEAD_MOST]), too_large());
        let headed = sized(HEAD_MOST + 1).replacen("GET ", "HEAD ", 1);
        assert_eq!(
            head(&headed.as_bytes()[..HEAD_MOST]),
            Head::Refused(Reason::Headers, Refusal::HEADERS.answer(false))
        );
        assert_eq!(head(&vec![b'a'; HEAD_MOST - 1]), Head::Partial);
        assert_eq!(head(&vec![b'a'; HEAD_MOST]), too_large());
    }

    /// The answer to `request`, which is a whole head.
    pub(crate) fn answered(request: &str) -> Answer {
        match head(request.as_bytes()) {
            Head::Complete(answer) | Head::Refused(_, answer) => answer,
            other => panic!("{request:?} is {other:?}"),
        }
    }

    /// A whole head is answered as the request checks say, from the page
    /// that is compiled in and with the web monitor's own port: a file of
    /// the page, the redirect or a refusal.
    #[test]
    fn a_whole_head_gets_the_checked_answer() {
        let document = page::FILES.iter().find(|file| file.path == "/").unwrap();
        let got = answered("GET / HTTP/1.1\r\nHost: localhost\r\nAccept-Encoding: br\r\n\r\n");
        assert!(got.head.starts_with(b"HTTP/1.1 200 OK\r\n"));
        assert_eq!(Some(got.body), document.brotli);
        let headed = answered("HEAD / HTTP/1.1\r\nHost: localhost\r\n\r\n");
        assert!(headed.head.starts_with(b"HTTP/1.1 200 OK\r\n"));
        assert_eq!(headed.body, b"");
        assert_eq!(
            answered("GET /x HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n"),
            crate::answers::redirect(PORT, true)
        );
        assert_eq!(
            answered("GET / HTTP/1.1\r\n\r\n"),
            Refusal::ADDRESS.answer(true)
        );
        assert_eq!(
            answered("POST / HTTP/1.1\r\nHost: localhost\r\n\r\n"),
            Refusal::PATH.answer(true)
        );
    }
}
