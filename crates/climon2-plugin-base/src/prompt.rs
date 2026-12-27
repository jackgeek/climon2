//! A prompt: what a plugin has its host show its user or ask them, and
//! what comes back. A plugin has one open at most, and says nothing to its
//! user in any other way.
use serde::Serialize;
use serde_json::Value;
use std::fmt;

/// The most characters of an address the contract lets a prompt carry.
const LONGEST_ADDRESS: usize = 2_048;

/// The most characters of a code.
const LONGEST_CODE: usize = 64;

/// The most characters of a host's name, and of one label of it.
const LONGEST_NAME: usize = 253;
const LONGEST_LABEL: usize = 63;

/// A prompt that was sent. Its answer names it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Prompt(pub(crate) i64);

/// A message for the user to read and dismiss, such as where to sign in.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Show {
    /// The plugin's own words, 1,000 characters at most. The host refuses
    /// a longer text; it does not cut it.
    pub text: String,
    /// Where the user is to go in a browser.
    #[serde(rename = "url", skip_serializing_if = "Option::is_none")]
    pub address: Option<Address>,
    /// What the user is to type there.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<Passcode>,
}

/// An address in the one form a prompt may carry: `https://`, a host's DNS
/// name, an optional port, and then whatever path, query and fragment it
/// has. There is no other way to make one, so what a provider's program
/// printed is shown only if it is one.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Address {
    whole: String,
    /// How many bytes of `whole` the host's name ends after.
    name_ends: usize,
}

impl Serialize for Address {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.whole)
    }
}

/// A code in the form a prompt may carry: 1 to 64 printable ASCII
/// characters, none a space.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Passcode(String);

/// Whether the user is to see what they type into an `ask`. There is no
/// default: a secret is never shown because nobody said which.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Typing {
    /// A secret: the host shows a dot for each character.
    Hidden,
    Seen,
}

/// What became of a prompt.
#[derive(Debug, Eq, PartialEq)]
pub enum Reply {
    /// The user read a `show` and dismissed it. It does not say that they
    /// did what it asked: the provider says that.
    Dismissed,
    /// The line the user gave an `ask`.
    Typed(Typed),
    /// The user backed out. The plugin does not ask again at once.
    Cancelled,
    /// This host has nowhere to show a prompt, now or later: the plugin
    /// sends no other.
    Unsupported,
    /// The host did not show it: it was outside the contract's form, or
    /// the answer was.
    Refused,
}

/// What the user typed, which may be a secret. It is handed to the
/// provider's own keeping and to nothing else: no file, no argument or
/// environment of a program, no message and no standard error.
///
/// One plugin has an exception, agreed for it alone (#935, item 10; THR-04):
/// `ngrok`'s own command takes the authtoken it saves only as an argument.
/// That plugin turns the line into a type of its own, which one function
/// spends on that one command. No other plugin may do so.
#[derive(Eq, PartialEq)]
pub struct Typed(String);

const SCHEME: &str = "https://";

impl Address {
    /// `text` as an address, when it is one from its first character to
    /// its last.
    pub fn parse(text: &str) -> Option<Self> {
        let rest = text.strip_prefix(SCHEME)?;
        let ends = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        let name = name_of(&rest[..ends])?;
        let fits = text.len() <= LONGEST_ADDRESS;
        let printable = text.bytes().all(|byte| byte.is_ascii_graphic());
        (fits && printable).then(|| Self {
            whole: text.to_owned(),
            name_ends: SCHEME.len() + name.len(),
        })
    }

    /// The host's name, as it was written.
    pub fn host(&self) -> &str {
        &self.whole[SCHEME.len()..self.name_ends]
    }

    /// Everything after the host's name: the port, the path and the rest.
    pub fn after_host(&self) -> &str {
        &self.whole[self.name_ends..]
    }
}

/// The name in `authority`, which is a DNS name and may have a port after
/// it.
fn name_of(authority: &str) -> Option<&str> {
    let (name, port) = match authority.split_once(':') {
        Some((name, port)) => (name, Some(port)),
        None => (authority, None),
    };
    (is_name(name) && port.is_none_or(is_port)).then_some(name)
}

/// Whether `name` is a DNS name: labels of letters, digits and hyphens
/// with a dot between them.
fn is_name(name: &str) -> bool {
    let of_a_label = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'-';
    let is_label =
        |label: &str| (1..=LONGEST_LABEL).contains(&label.len()) && label.bytes().all(of_a_label);
    name.len() <= LONGEST_NAME && name.split('.').all(is_label)
}

/// Whether `text` is a port from 1 to 65535 in digits alone.
fn is_port(text: &str) -> bool {
    let digits = text.bytes().all(|byte| byte.is_ascii_digit());
    digits && text.parse::<u16>().is_ok_and(|port| port != 0)
}

impl Passcode {
    /// `text` as a code, when it is one.
    pub fn parse(text: &str) -> Option<Self> {
        let fits = (1..=LONGEST_CODE).contains(&text.len());
        let printable = text.bytes().all(|byte| byte.is_ascii_graphic());
        (fits && printable).then(|| Self(text.to_owned()))
    }
}

impl Typed {
    /// The line itself, for the one place it is meant for.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

/// A line that may be a secret is in no message of a failed test or a
/// panic.
impl fmt::Debug for Typed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("hidden")
    }
}

/// Which of the two a prompt is, for reading its answer.
#[derive(Clone, Copy)]
pub(crate) enum Kind {
    Show,
    Ask,
}

impl Reply {
    /// What the host's answer to a prompt of `kind` says.
    pub(crate) fn read(kind: Kind, result: Option<Value>, error: Option<&Value>) -> Self {
        match error {
            Some(error) => Self::refusal(error),
            None => Self::answer(kind, result).unwrap_or(Self::Refused),
        }
    }

    fn refusal(error: &Value) -> Self {
        match error["data"]["code"].as_str() {
            Some("cancelled") => Self::Cancelled,
            Some("unsupported") => Self::Unsupported,
            _ => Self::Refused,
        }
    }

    /// What `result` says, when it is in the form of its kind.
    fn answer(kind: Kind, result: Option<Value>) -> Option<Self> {
        let result = result?;
        match kind {
            Kind::Show => Some(Self::Dismissed),
            Kind::Ask => Self::typed(&result),
        }
    }

    fn typed(result: &Value) -> Option<Self> {
        let line = result.get("answer")?.as_str()?;
        Some(Self::Typed(Typed(line.to_owned())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_is_https_a_dns_name_an_optional_port_and_the_rest() {
        let longest_label = "a".repeat(63);
        let longest_name = [longest_label.as_str(); 4].join(".")[..253].to_owned();
        let longest = format!("https://a.example/{}", "p".repeat(2_048 - 18));
        for (text, host, after) in [
            ("https://login.example", "login.example", ""),
            ("https://login.example/", "login.example", "/"),
            (
                "https://Login.Example/a/1b2c?x=1#y",
                "Login.Example",
                "/a/1b2c?x=1#y",
            ),
            ("https://a-1.example:8443/a", "a-1.example", ":8443/a"),
            ("https://localhost:1?x", "localhost", ":1?x"),
            ("https://example:65535#top", "example", ":65535#top"),
            (
                &format!("https://{longest_label}.example/"),
                &format!("{longest_label}.example"),
                "/",
            ),
            (&format!("https://{longest_name}"), &longest_name, ""),
            (&longest, "a.example", &longest[17..]),
        ] {
            let address = Address::parse(text).unwrap_or_else(|| panic!("{text}"));
            assert_eq!((address.host(), address.after_host()), (host, after));
            assert_eq!(serde_json::json!(address), serde_json::json!(text));
        }
    }

    #[test]
    fn anything_else_is_no_address() {
        let long_label = format!("https://{}.example/", "a".repeat(64));
        let long_name = format!("https://{}", [&"a".repeat(63)[..]; 4].join("."));
        let too_long = format!("https://a.example/{}", "p".repeat(2_048 - 17));
        for text in [
            "",
            "https://",
            "https:///a",
            "http://login.example/a",
            "HTTPS://login.example/a",
            " https://login.example/a",
            "https://login.example/a ",
            "https://login.example/a b",
            "https://login.example/a\tb",
            "https://login.example/\u{7f}",
            "https://login.example/é",
            "https://me@login.example/a",
            "https://me:word@login.example/a",
            "https://login..example/a",
            "https://.example/a",
            "https://login.example./a",
            "https://login_1.example/a",
            "https://[::1]/a",
            "https://login.example:/a",
            "https://login.example:0/a",
            "https://login.example:65536/a",
            "https://login.example:+80/a",
            "https://login.example:80:80/a",
            &long_label,
            &long_name,
            &too_long,
        ] {
            assert_eq!(Address::parse(text), None, "{text}");
        }
    }

    #[test]
    fn a_code_is_1_to_64_printable_characters_and_no_space() {
        let longest = "A".repeat(64);
        for text in ["A", "ABCD-1234", "~!@#", &longest] {
            let code = Passcode::parse(text).unwrap_or_else(|| panic!("{text}"));
            assert_eq!(serde_json::json!(code), serde_json::json!(text));
        }
        let too_long = "A".repeat(65);
        for text in ["", " ", "AB CD", "AB\n", "ABÉ", "\u{7f}", &too_long] {
            assert_eq!(Passcode::parse(text), None, "{text:?}");
        }
    }
}
