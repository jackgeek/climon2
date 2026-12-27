//! What a pairing says of a transport plugin that gave it nowhere to dial
//! (#938, items 4 and 5): the same words from `c2 monitor pair` (#2402) and
//! from the links dialog (#2405).
use climon2_core::plugin::PluginName;
use climon2_plugin_host::{Candidates, Code, UNUSABLE_ADDRESS, Unresolved};

/// A plugin that is not loaded, for `why`.
pub(crate) fn not_loaded(name: &PluginName, why: &str) -> String {
    format!("transport {name} not loaded: {why}")
}

/// A plugin that has no candidates, with why if that is known.
pub(crate) fn offers_none(name: &PluginName, why: Option<&str>) -> String {
    let why = why.map(|why| format!("{why}; ")).unwrap_or_default();
    format!("transport {name}: {why}it offers no address")
}

/// A plugin that waits for a sign-in it cannot ask for where it was started.
pub(crate) fn mute(name: &PluginName) -> String {
    format!("transport {name}: sign-in needed: run c2 monitor pair in a terminal once")
}

/// A plugin's answer that holds no candidate.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct Empty {
    /// It said that it is not ready yet, so it may have some later.
    pub(crate) unready: bool,
    /// The reason it gave, as its user reads it.
    pub(crate) why: Option<String>,
}

impl Empty {
    /// What `answer`, of the plugin `name`, says of having no candidate.
    pub(crate) fn of(name: &PluginName, answer: &Result<Candidates, Unresolved>) -> Self {
        match answer {
            Ok(found) => Self {
                unready: false,
                why: found.unusable.then(|| UNUSABLE_ADDRESS.to_owned()),
            },
            Err(Unresolved::Refused(fault)) => Self {
                unready: fault.code == Code::NotReady,
                why: Some(fault.shown(name)),
            },
            Err(Unresolved::Late) => Self {
                unready: false,
                why: Some("it did not answer in time".to_owned()),
            },
            Err(Unresolved::Gone) => Self::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// #2405: a plugin that did not answer in the time it had is not waited
    /// for again, though one that is not ready is; one that ended said
    /// nothing of its own.
    #[test]
    fn a_plugin_that_did_not_answer_in_time_is_not_one_that_is_not_ready() {
        let foo = PluginName::parse("foo").unwrap();
        let empty = |unready, why: Option<&str>| Empty {
            unready,
            why: why.map(str::to_owned),
        };
        let late = Empty::of(&foo, &Err(Unresolved::Late));
        assert_eq!(late, empty(false, Some("it did not answer in time")));
        let gone = Empty::of(&foo, &Err(Unresolved::Gone));
        assert_eq!(gone, empty(false, None));
    }
}
