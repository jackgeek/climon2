//! The checks every request passes before it is answered, in the agreed
//! order (web view protocol, HTTP paths, Refusals). The first that fails
//! gives the request its one fixed refusal, and nothing after it is done:
//!
//! 1. **The address** (421). Exactly one `Host` header, naming
//!    `localhost`, alone or with a port. A forwarded host header
//!    (`X-Forwarded-Host`, `X-Original-Host`, or a `host` in `Forwarded`)
//!    must say the same as `Host`: it can refuse a request and never admit
//!    one. A `GET` or `HEAD` whose `Host` is `127.0.0.1` or `[::1]` is
//!    redirected to the root of `localhost` on the web monitor's own port,
//!    whatever it asked for.
//! 2. **The path** (404). The method and path must be on the closed list:
//!    a file of the page, the socket, or one of the pairing requests.
//! 3. **The origin** (403), on the socket and on every `POST`. Exactly
//!    one `Origin` header, naming the scheme, host and port the request
//!    was sent to.
//! 4. **The body** (413). A `POST` declares at most 16 KiB, and any other
//!    request none. A request that declares its body in a way this web
//!    monitor does not read is refused the same way.
//!
//! Every comparison is of the bytes as sent: no name is folded to one
//! case, decoded, shortened or completed. The web monitor never learns an
//! address from a request, and a refusal repeats nothing from one.
//!
//! 5. **The build** (409), on a `POST` that is built. Its query must be
//!    `build=` and this web monitor's own build, so a page of another
//!    version learns that it is out of date.
//!
//! A `POST` that passed all of these is answered once its body has
//! arrived ([`crate::posts`]). The socket and the passkey requests are on
//! the list and are not built yet: one that passes every check gets the
//! 404 until its ticket builds it
//! ([#1333](https://github.com/jackgeek/climon2/issues/1333),
//! [#1362](https://github.com/jackgeek/climon2/issues/1362)).
use crate::{
    answers::{self, Answer, Refusal},
    page::{Accepts, File},
};

/// The most bytes of a pairing or passkey request's body (resolution
/// #1134, item 29).
pub(crate) const BODY_MOST: usize = 16 * 1024;

/// The paths that answer a `POST`, each with the request that is built
/// for it so far.
const POSTS: [(&str, Option<Post>); 4] = [
    ("/pair", Some(Post::Pair)),
    ("/pair/status", Some(Post::Status)),
    ("/passkey/challenge", None),
    ("/passkey", None),
];

/// A `POST` that this web monitor answers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Post {
    /// `POST /pair`: a new browser enters a pairing code.
    Pair,
    /// `POST /pair/status`: it asks whether the pairing was approved.
    Status,
}

/// A `POST` that passed every check of its first line and headers, and is
/// answered once its body has arrived.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Posting {
    pub(crate) post: Post,
    /// The address the request came to, as the browser names it, such as
    /// `http://localhost:7280`: what its `Host` named, which its `Origin`
    /// was held to.
    pub(crate) address: String,
    /// The bytes of body it declared, [`BODY_MOST`] at most.
    pub(crate) length: usize,
}

/// What a request whose first line and headers are whole comes to.
#[derive(Debug, Eq, PartialEq)]
pub(crate) enum Asked {
    /// Its answer.
    Answer(Answer),
    /// A `POST` that waits for its body.
    Post(Posting),
}

/// A request whose first line and headers are whole.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Request<'a> {
    pub(crate) method: &'a str,
    /// The request's target as it was sent.
    pub(crate) target: &'a str,
    pub(crate) headers: &'a [httparse::Header<'a>],
}

/// What `request` comes to at the web monitor that listens on `port`,
/// serves `files` and has the build `build`.
pub(crate) fn asked(
    request: &Request<'_>,
    port: u16,
    files: &'static [File],
    build: &str,
) -> Asked {
    let whole = request.method != "HEAD";
    Asked::Answer(match request.checked(files, build) {
        Ok(Served::File(file)) => file.answer(request.accepts(), whole),
        Ok(Served::Redirect) => answers::redirect(port, whole),
        Ok(Served::Post(posting)) => return Asked::Post(posting),
        Err(refusal) => refusal.answer(whole),
    })
}

/// What a request that passed every check is answered with.
#[derive(Debug)]
enum Served {
    File(&'static File),
    /// The redirect to `localhost`.
    Redirect,
    /// What its body asks for.
    Post(Posting),
}

/// An entry of the closed list.
#[derive(Clone, Copy, Debug)]
enum Route {
    File(&'static File),
    Socket,
    /// A `POST`, with the request that is built for its path.
    Post(Option<Post>),
}

impl Route {
    /// Whether a request for it must come from the web monitor's own page.
    fn origin_checked(self) -> bool {
        !matches!(self, Self::File(_))
    }

    /// The most bytes of body a request for it may declare.
    fn body_most(self) -> usize {
        match self {
            Self::Post(_) => BODY_MOST,
            Self::File(_) | Self::Socket => 0,
        }
    }
}

/// The address a `Host` header names.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Host<'a> {
    /// The header's value.
    named: &'a str,
    /// Whether it is one of the two numeric loopback addresses.
    numeric: bool,
}

impl<'a> Host<'a> {
    /// The address `value` names: `localhost`, `127.0.0.1` or `[::1]`,
    /// alone or with a port. None for anything else.
    fn read(value: &'a [u8]) -> Option<Self> {
        let named = std::str::from_utf8(value).ok()?;
        let names = [("localhost", false), ("127.0.0.1", true), ("[::1]", true)];
        let numeric = names.into_iter().find_map(|(name, numeric)| {
            let rest = named.strip_prefix(name)?;
            let ported = rest.strip_prefix(':').is_some_and(is_port);
            (rest.is_empty() || ported).then_some(numeric)
        })?;
        Some(Self { named, numeric })
    }
}

/// Whether `text` is a port as a browser writes one: 1 to 65535 in
/// decimal digits, with no sign and no leading zero.
fn is_port(text: &str) -> bool {
    !text.starts_with('0')
        && text.bytes().all(|byte| byte.is_ascii_digit())
        && text.parse::<u16>().is_ok()
}

/// The length `value` states: decimal digits alone.
fn length(value: &[u8]) -> Option<usize> {
    let digits = std::str::from_utf8(value).ok()?;
    let plain = digits.bytes().all(|byte| byte.is_ascii_digit());
    digits.parse().ok().filter(|_| plain)
}

/// The value of each `host` parameter in a `Forwarded` header's `value`.
/// It reads more as a parameter than the header's grammar does, never
/// less: what it finds can only refuse a request.
fn forwarded_hosts(value: &[u8]) -> impl Iterator<Item = &[u8]> {
    let pairs = value.split(|byte| matches!(byte, b',' | b';'));
    pairs.filter_map(|pair| {
        let equals = pair.iter().position(|byte| *byte == b'=')?;
        let (name, value) = pair.split_at(equals);
        name.trim_ascii()
            .eq_ignore_ascii_case(b"host")
            .then(|| unquoted(value[1..].trim_ascii()))
    })
}

/// `value` without the quotation marks around it, when it has both.
fn unquoted(value: &[u8]) -> &[u8] {
    let inner = value.strip_prefix(b"\"");
    inner
        .and_then(|inner| inner.strip_suffix(b"\""))
        .unwrap_or(value)
}

impl<'a> Request<'a> {
    /// The value of every header named `name`, whatever the name's case.
    fn all(&self, name: &'a str) -> impl Iterator<Item = &'a [u8]> + use<'a> {
        let named = self
            .headers
            .iter()
            .filter(move |header| header.name.eq_ignore_ascii_case(name));
        named.map(|header| header.value)
    }

    /// The value of the header named `name` when the request has exactly
    /// one. A header that is missing or repeated is none.
    fn one(&self, name: &'a str) -> Option<&'a [u8]> {
        let mut values = self.all(name);
        let first = values.next()?;
        values.next().is_none().then_some(first)
    }

    /// The compressed copies the request accepts.
    fn accepts(&self) -> Accepts {
        let mut accepts = Accepts::default();
        let codings = self.all("Accept-Encoding");
        for value in codings.filter_map(|value| std::str::from_utf8(value).ok()) {
            accepts.read(value);
        }
        accepts
    }

    /// Passes the request through every check in order, and gives what it
    /// is answered with or the refusal of the first check that failed.
    fn checked(&self, files: &'static [File], build: &str) -> Result<Served, &'static Refusal> {
        let host = self.address().ok_or(&Refusal::ADDRESS)?;
        if host.numeric {
            return self.redirected();
        }
        let route = self.route(files).ok_or(&Refusal::PATH)?;
        let length = self.admitted(route, host)?;
        self.served(route, host, length, build)
    }

    /// What a request for `route` that passed the checks of its origin and
    /// its body is answered with.
    fn served(
        &self,
        route: Route,
        host: Host<'_>,
        length: usize,
        build: &str,
    ) -> Result<Served, &'static Refusal> {
        match route {
            Route::File(file) => Ok(Served::File(file)),
            Route::Post(Some(post)) => self.posting(post, host, length, build),
            // The socket and the passkey requests: on the list and not
            // built yet.
            _ => Err(&Refusal::PATH),
        }
    }

    /// The checks of a request for `route`, sent to `host`, that come
    /// after its path: its origin, then its body. Gives the length of the
    /// body it declares.
    fn admitted(&self, route: Route, host: Host<'_>) -> Result<usize, &'static Refusal> {
        if route.origin_checked() && !self.sent_by_own_page(host) {
            return Err(&Refusal::ORIGIN);
        }
        let length = self.body().filter(|length| *length <= route.body_most());
        length.ok_or(&Refusal::BODY)
    }

    /// The `POST` of `post` to `host`, with `length` bytes of body to
    /// come, when it states this web monitor's `build` and nothing else
    /// in its query.
    fn posting(
        &self,
        post: Post,
        host: Host<'_>,
        length: usize,
        build: &str,
    ) -> Result<Served, &'static Refusal> {
        let stated = self.target.split_once('?').map(|(_, query)| query);
        let own = stated.and_then(|query| query.strip_prefix("build=")) == Some(build);
        if !own {
            return Err(&Refusal::BUILD);
        }
        Ok(Served::Post(Posting {
            post,
            address: format!("http://{}", host.named),
            length,
        }))
    }

    /// The address the request was sent to, when it is one this web
    /// monitor knows and every forwarded host header says the same.
    fn address(&self) -> Option<Host<'a>> {
        let host = Host::read(self.one("Host")?)?;
        let same = |value: &[u8]| value == host.named.as_bytes();
        let agreed = self.all("X-Forwarded-Host").all(same)
            && self.all("X-Original-Host").all(same)
            && self
                .all("Forwarded")
                .all(|value| forwarded_hosts(value).all(same));
        agreed.then_some(host)
    }

    /// A request to a numeric loopback address: a `GET` or a `HEAD` is
    /// redirected, and nothing else is served there.
    fn redirected(&self) -> Result<Served, &'static Refusal> {
        if matches!(self.method, "GET" | "HEAD") {
            Ok(Served::Redirect)
        } else {
            Err(&Refusal::ADDRESS)
        }
    }

    /// The entry of the closed list that the method and target name. A
    /// file's path is the whole target; the socket and a `POST` may have
    /// a query after their path.
    fn route(&self, files: &'static [File]) -> Option<Route> {
        let path = self
            .target
            .split_once('?')
            .map_or(self.target, |(path, _)| path);
        let file = || files.iter().find(|file| file.path == self.target);
        match self.method {
            "GET" if path == "/socket" => Some(Route::Socket),
            "GET" | "HEAD" => file().map(Route::File),
            "POST" => POSTS
                .iter()
                .find(|(posted, _)| *posted == path)
                .map(|(_, post)| Route::Post(*post)),
            _ => None,
        }
    }

    /// Whether the request's one `Origin` header names the address it was
    /// sent to, `host`, over plain HTTP, which is how `localhost` is
    /// served.
    fn sent_by_own_page(&self, host: Host<'_>) -> bool {
        let own = format!("http://{}", host.named);
        self.one("Origin") == Some(own.as_bytes())
    }

    /// The length of the body the request declares: none declared is 0.
    /// None when it declares one this web monitor does not read: a
    /// `Transfer-Encoding`, or a `Content-Length` that is repeated or is
    /// not a plain number.
    fn body(&self) -> Option<usize> {
        if self.all("Transfer-Encoding").next().is_some() {
            return None;
        }
        let mut lengths = self.all("Content-Length");
        let Some(first) = lengths.next() else {
            return Some(0);
        };
        length(first).filter(|_| lengths.next().is_none())
    }
}

#[cfg(test)]
mod tests;
