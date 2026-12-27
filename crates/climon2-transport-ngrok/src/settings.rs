//! The options that are not the program's place. Each has a value of its
//! kind already; here it is held to a strict form, so that none reaches a
//! command line or a file ngrok reads unchecked.
use climon2_plugin_base::Options;
use serde_json::Value;

/// The most characters of a DNS name, and of one label of it.
const LONGEST_NAME: usize = 253;
const LONGEST_LABEL: usize = 63;

/// The most characters of an email address, and of the part before its `@`.
const LONGEST_EMAIL: usize = 254;
const LONGEST_MAILBOX: usize = 64;

/// An option's key, the form its text must have, and the end of the
/// sentence `<key> must be`.
type Form = (&'static str, fn(&str) -> bool, &'static str);

const FORMS: &[Form] = &[
    (
        "domain",
        is_name,
        "a host name alone, such as example.ngrok.app",
    ),
    (
        "tcp_address",
        is_address,
        "a host name and a port, such as 1.tcp.ngrok.io:12345",
    ),
    (
        "allow_emails",
        is_email,
        "a list of plain email addresses, such as you@example.com",
    ),
];

/// Holds what the user wrote to the forms it may have.
///
/// # Errors
///
/// When an option holds a value it may not: what is wrong, naming it.
pub fn check(options: &Options) -> Result<(), String> {
    for (key, fits, form) in FORMS {
        let value = options.get(key);
        if !value.is_none_or(|value| texts(value).all(fits)) {
            return Err(format!("{key} must be {form}"));
        }
    }
    Ok(())
}

/// The text `value` is, or each one it lists.
fn texts(value: &Value) -> impl Iterator<Item = &str> {
    let listed = value.as_array().into_iter().flatten();
    listed.chain(Some(value)).filter_map(Value::as_str)
}

/// Whether `name` is a DNS name of two labels or more.
fn is_name(name: &str) -> bool {
    name.len() <= LONGEST_NAME && name.contains('.') && name.split('.').all(is_label)
}

/// Whether `label` is letters, digits and hyphens, with no hyphen at either
/// end, so that no name can be read as an option of a program.
fn is_label(label: &str) -> bool {
    let of_a_label = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'-';
    let edged = label.starts_with('-') || label.ends_with('-');
    (1..=LONGEST_LABEL).contains(&label.len()) && !edged && label.bytes().all(of_a_label)
}

fn is_address(address: &str) -> bool {
    let parts = address.split_once(':');
    parts.is_some_and(|(name, port)| is_name(name) && is_port(port))
}

/// Whether `text` is a port from 1 to 65535, in digits alone and with no
/// zero before them.
fn is_port(text: &str) -> bool {
    text.starts_with(|first: char| ('1'..='9').contains(&first))
        && text.bytes().all(|byte| byte.is_ascii_digit())
        && text.parse::<u16>().is_ok()
}

/// Whether `email` is a plain address. The addresses are to stand in an
/// expression of ngrok's (#2427), so nothing that could end a text there is
/// taken: no quote, no backslash and no space.
fn is_email(email: &str) -> bool {
    let parts = email.split_once('@');
    email.len() <= LONGEST_EMAIL
        && parts.is_some_and(|(mailbox, name)| is_mailbox(mailbox) && is_name(name))
}

fn is_mailbox(mailbox: &str) -> bool {
    let of_a_mailbox = |byte: u8| byte.is_ascii_alphanumeric() || b"._%+-".contains(&byte);
    (1..=LONGEST_MAILBOX).contains(&mailbox.len()) && mailbox.bytes().all(of_a_mailbox)
}
