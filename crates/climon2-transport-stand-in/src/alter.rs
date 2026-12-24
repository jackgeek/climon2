//! What a transport stand-in that alters traffic does to one file on its
//! way to the browser: it turns over one bit of one byte of the file, so
//! that a test can show what the browser does with a file that is not
//! the one the web monitor sent.
//!
//! The byte is one of the file's own. So that it is, the request for the
//! file is sent on without its `Accept-Encoding` header, and the web
//! monitor answers with the file as it is and no compressed copy of it.
use crate::headers;

/// Which byte of an answer's body is changed, counted from 0: the eighth.
pub const CHANGED_AT: usize = 7;

/// The path that the request with the first line and headers `head` asks
/// for: what stands between the first two spaces of its first line.
#[must_use]
pub fn path(head: &[u8]) -> Option<&str> {
    let line = head.split(|byte| *byte == b'\r').next()?;
    let mut words = std::str::from_utf8(line).ok()?.split(' ');
    words.nth(1)
}

/// `head`, a request's first line and headers with their blank line,
/// without any `Accept-Encoding` header: the request of a browser that
/// takes a file only as it is. A head that is not text passes as it came.
#[must_use]
pub fn uncompressed(head: &[u8]) -> Vec<u8> {
    let Ok(text) = std::str::from_utf8(head) else {
        return head.to_vec();
    };
    let lines = text.split_inclusive("\r\n");
    let kept = lines.filter(|line| !headers::is(line, "Accept-Encoding"));
    kept.collect::<String>().into_bytes()
}

/// An answer on its way to the browser, of which one byte is changed.
#[derive(Debug, Default)]
pub struct Answer {
    /// Its first line and headers, as far as they have come, until they
    /// are whole.
    head: Vec<u8>,
    /// How many bytes of its body have passed, once its headers are
    /// whole.
    body: Option<usize>,
}

impl Answer {
    /// Passes `piece`, the next bytes of the answer, and turns over the
    /// lowest bit of the body's byte at [`CHANGED_AT`] when it is among
    /// them. Every other byte passes as it came.
    pub fn pass(&mut self, piece: &mut [u8]) {
        let (begins, passed) = match self.body {
            Some(passed) => (0, passed),
            None => {
                let before = self.head.len();
                self.head.extend_from_slice(piece);
                let Some(end) = headers::head_length(&self.head) else {
                    return;
                };
                (end - before, 0)
            }
        };
        let body = &mut piece[begins..];
        self.body = Some(passed + body.len());
        let changed = CHANGED_AT.checked_sub(passed);
        if let Some(byte) = changed.and_then(|at| body.get_mut(at)) {
            *byte ^= 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The path is what the first line names, with its query.
    #[test]
    fn the_path_is_what_the_first_line_asks_for() {
        let head = b"GET /assets/main.0f.js?x=1 HTTP/1.1\r\nHost: a b c\r\n\r\n";
        assert_eq!(path(head), Some("/assets/main.0f.js?x=1"));
        assert_eq!(path(b"GET / HTTP/1.1\r\n\r\n"), Some("/"));
        assert_eq!(path(b"GET\r\nHost: a /b c\r\n\r\n"), None);
        assert_eq!(path(b""), None);
        assert_eq!(path(b"GET /\xff HTTP/1.1\r\n\r\n"), None);
    }

    /// Only the `Accept-Encoding` headers are left out, in any case, and
    /// every other byte passes as it came.
    #[test]
    fn a_request_is_sent_on_without_its_accepted_codings() {
        let head = "GET /a HTTP/1.1\r\nHost: h\r\nAccept-Encoding: gzip, br\r\n\
                    Accept: */*\r\naccept-encoding: br\r\nX-Accept-Encoding: br\r\n\r\n";
        let sent = String::from_utf8(uncompressed(head.as_bytes())).unwrap();
        assert_eq!(
            sent,
            "GET /a HTTP/1.1\r\nHost: h\r\nAccept: */*\r\nX-Accept-Encoding: br\r\n\r\n"
        );
        let without = "GET /a HTTP/1.1\r\nHost: h\r\n\r\n";
        assert_eq!(uncompressed(without.as_bytes()), without.as_bytes());
        let no_text = b"GET /\xff HTTP/1.1\r\nAccept-Encoding: br\r\n\r\n";
        assert_eq!(uncompressed(no_text), no_text);
    }

    /// What comes of `answer` when it passes in the pieces that `cuts`
    /// ends, each a place in it.
    fn passed(answer: &[u8], cuts: &[usize]) -> Vec<u8> {
        let mut passing = Answer::default();
        let mut bytes = answer.to_vec();
        let mut from = 0;
        for end in cuts.iter().copied().chain([answer.len()]) {
            passing.pass(&mut bytes[from..end]);
            from = end;
        }
        bytes
    }

    const ANSWER: &[u8] = b"HTTP/1.1 200 OK\r\nContent-Length: 12\r\n\r\n0123456789ab";

    /// The eighth byte of the body has its lowest bit turned over, and
    /// nothing else is changed, however the answer is cut into pieces.
    #[test]
    fn one_bit_of_the_eighth_byte_of_the_body_is_turned_over() {
        let expected = b"HTTP/1.1 200 OK\r\nContent-Length: 12\r\n\r\n0123456689ab";
        let head = ANSWER.len() - 12;
        assert_eq!(passed(ANSWER, &[]), expected);
        for cut in 0..=ANSWER.len() {
            assert_eq!(passed(ANSWER, &[cut]), expected, "cut at {cut}");
        }
        let each: Vec<usize> = (1..ANSWER.len()).collect();
        assert_eq!(passed(ANSWER, &each), expected);
        assert_eq!(passed(ANSWER, &[head, head + 7, head + 8]), expected);
        // The bit is turned the other way too.
        let odd = b"HTTP/1.1 200 OK\r\n\r\n0000000100";
        assert_eq!(passed(odd, &[]), b"HTTP/1.1 200 OK\r\n\r\n0000000000");
    }

    /// An answer whose body is shorter, or that has none, passes whole.
    #[test]
    fn a_body_of_fewer_than_eight_bytes_passes_as_it_came() {
        let short = b"HTTP/1.1 200 OK\r\n\r\n0123456";
        assert_eq!(passed(short, &[]), short);
        assert_eq!(passed(short, &[20, 22]), short);
        let none = b"HTTP/1.1 404 Not Found\r\n\r\n";
        assert_eq!(passed(none, &[3]), none);
        let unfinished = b"HTTP/1.1 200 OK\r\nContent-Length: 12\r\n0123456789";
        assert_eq!(passed(unfinished, &[5]), unfinished);
    }
}
