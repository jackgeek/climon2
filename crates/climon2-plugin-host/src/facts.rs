//! The two reading facts of a web address (#905, item 18; #938, items 34 and
//! 35): who can read what is sent through it, and who can reach it. They are
//! the plugin's word, which the host does not test. A fact that is missing,
//! or that the host does not know, is `None`. A surface shows that as the
//! worst there is, and nothing here guesses one fact from the other.
use crate::plain;
use serde_json::Value;

/// The most characters of a provider's name that are kept.
pub const LONGEST_PROVIDER: usize = 40;

/// What a plugin says of an address it reports in the web role.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Facts {
    /// Who can read what is sent through the address, if that is known.
    pub reads: Option<Reads>,
    /// Who can reach the address, if that is known.
    pub reach: Option<Reach>,
}

/// Who can read what is sent through an address.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Reads {
    /// The user's own devices only.
    Devices,
    /// The provider, by the name the plugin gave it: 1 to
    /// [`LONGEST_PROVIDER`] characters of plain text. None when it gave no
    /// name that can be shown.
    Provider(Option<String>),
}

/// Who can reach an address.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Reach {
    /// Those the provider lets in, as the user told it to.
    Gated,
    /// Anyone who knows the address.
    Open,
}

impl Facts {
    /// The facts in `given`, an entry of `addresses`.
    pub(crate) fn read(given: &Value) -> Self {
        Self {
            reads: reads(given),
            reach: reach(given),
        }
    }

    /// Both facts on one line (#938, item 34): the short form of each, and
    /// of one that is not known the worst there is.
    pub fn short(&self) -> String {
        let (reader, reach) = (self.reader(), self.reached());
        format!("read by {reader}, {reach}")
    }

    fn reader(&self) -> &str {
        match &self.reads {
            Some(Reads::Devices) => "your devices only",
            Some(Reads::Provider(name)) => name.as_deref().unwrap_or("the provider"),
            None => "a third party",
        }
    }

    fn reached(&self) -> &'static str {
        match self.reach {
            Some(Reach::Gated) => "gated by the provider",
            Some(Reach::Open) | None => "open to anyone",
        }
    }
}

fn reads(given: &Value) -> Option<Reads> {
    match given["reads"].as_str()? {
        "devices" => Some(Reads::Devices),
        "provider" => Some(Reads::Provider(provider(&given["provider"]))),
        _ => None,
    }
}

fn reach(given: &Value) -> Option<Reach> {
    match given["reach"].as_str()? {
        "gated" => Some(Reach::Gated),
        "open" => Some(Reach::Open),
        _ => None,
    }
}

/// The provider's name in `given`, if anything of it can be shown.
fn provider(given: &Value) -> Option<String> {
    let name = plain::paragraph(given.as_str()?);
    let kept: String = name.chars().take(LONGEST_PROVIDER).collect();
    Some(kept).filter(|kept| !kept.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_short_form_tells_the_worst_of_what_is_not_known() {
        for (given, short) in [
            (
                json!({"reads": "devices", "reach": "gated"}),
                "read by your devices only, gated by the provider",
            ),
            (
                json!({"reads": "provider", "provider": "Example", "reach": "open"}),
                "read by Example, open to anyone",
            ),
            (
                json!({"reads": "provider"}),
                "read by the provider, open to anyone",
            ),
            (json!({}), "read by a third party, open to anyone"),
        ] {
            assert_eq!(Facts::read(&given).short(), short);
        }
    }
}
