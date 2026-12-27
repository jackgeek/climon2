//! The sign-in address and code in a line that `devtunnel user login -d`
//! prints. The line is untrusted in form: an address is taken only when it
//! is, whole, one of the few device sign-in pages of the account's
//! provider, and a code only in the form such codes have. Nothing else of
//! the line is ever shown or kept.
use crate::settings::Account;
use climon2_plugin_base::{Address, Passcode};

/// The device sign-in pages of Microsoft accounts, each a host's name and
/// what follows it.
const MICROSOFT: &[(&str, &str)] = &[
    ("microsoft.com", "/devicelogin"),
    ("login.microsoft.com", "/device"),
    ("www.microsoft.com", "/link"),
];

/// The device sign-in page of GitHub.
const GITHUB: &[(&str, &str)] = &[("github.com", "/login/device")];

/// The fewest and the most characters of a code.
const SHORTEST_CODE: usize = 4;
const LONGEST_CODE: usize = 16;

/// Where the user signs in, and the code they type there.
#[derive(Clone, Eq, PartialEq)]
pub struct Offer {
    pub address: Address,
    pub code: Passcode,
}

/// A line that names a place, and no sign-in this plugin shows.
#[derive(Debug, Eq, PartialEq)]
pub struct NotShown;

/// What `line` offers a user who signs in with `account`: nothing when it
/// names no place at all.
pub fn read(line: &str, account: Account) -> Option<Result<Offer, NotShown>> {
    let words: Vec<&str> = line.split_whitespace().collect();
    let mut places = (0..words.len()).filter(|at| words[*at].contains("://"));
    let at = places.next()?;
    let alone = places.next().is_none();
    let offer = alone.then(|| offer(words[at], &words[at + 1..], account));
    Some(offer.flatten().ok_or(NotShown))
}

/// The offer of the address `place` and the code that `after` names.
fn offer(place: &str, after: &[&str], account: Account) -> Option<Offer> {
    Some(Offer {
        address: sign_in_page(place, account)?,
        code: code(after)?,
    })
}

/// `place` as an address, when it is a device sign-in page of `account`'s
/// provider.
fn sign_in_page(place: &str, account: Account) -> Option<Address> {
    let pages = match account {
        Account::Microsoft => MICROSOFT,
        Account::GitHub => GITHUB,
    };
    let address = Address::parse(place)?;
    let page = (address.host(), address.after_host());
    pages.contains(&page).then_some(address)
}

/// The code in `words`: the word after `code`.
fn code(words: &[&str]) -> Option<Passcode> {
    let named = words
        .iter()
        .position(|word| ["code", "code:"].contains(word))?;
    let code = words.get(named + 1)?;
    is_code(code).then(|| Passcode::parse(code)).flatten()
}

/// Whether `word` has the form of a device code: capital letters and
/// digits, with hyphens between them. No code of either provider is
/// known in another form, and a word of the sentence is not taken for one.
fn is_code(word: &str) -> bool {
    let fits = (SHORTEST_CODE..=LONGEST_CODE).contains(&word.len());
    let edged = word.starts_with('-') || word.ends_with('-');
    fits && !edged && word.bytes().all(of_a_code)
}

fn of_a_code(byte: u8) -> bool {
    byte.is_ascii_uppercase() || byte.is_ascii_digit() || byte == b'-'
}
