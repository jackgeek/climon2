//! The options that are not the program's place. Each has a value of its
//! kind already; here it is held to the few values it may have, so that
//! none reaches a command line unchecked.
use climon2_plugin_base::Options;

/// The most characters of `label`. The label of a tunnel is `climon2-at-`
/// and then this, and the service takes 50 characters.
const LONGEST_LABEL: usize = 39;

/// The kind of account the user signs in with.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Account {
    Microsoft,
    GitHub,
}

/// What the user wrote, checked.
#[derive(Debug, Eq, PartialEq)]
pub struct Settings {
    pub account: Account,
}

impl Settings {
    /// # Errors
    ///
    /// When an option holds a value it may not: what is wrong, naming it.
    pub fn read(options: &Options) -> Result<Self, String> {
        let text = |key| options.get(key).and_then(|value| value.as_str());
        if text("label").is_some_and(|label| !is_label(label)) {
            let most = LONGEST_LABEL;
            return Err(format!(
                "label must be 1 to {most} letters, digits, hyphens or underscores"
            ));
        }
        let account = match text("account") {
            None | Some("microsoft") => Account::Microsoft,
            Some("github") => Account::GitHub,
            Some(_) => return Err("account must be microsoft or github".to_owned()),
        };
        Ok(Self { account })
    }
}

/// Whether `label` may stand in a tunnel's label, and so on a command
/// line.
fn is_label(label: &str) -> bool {
    let of_a_label = |byte: u8| byte.is_ascii_alphanumeric() || b"-_".contains(&byte);
    (1..=LONGEST_LABEL).contains(&label.len()) && label.bytes().all(of_a_label)
}
