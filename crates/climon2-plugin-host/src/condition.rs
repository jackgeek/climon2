//! What every surface shows of a plugin as it stands (#938, items 1, 3 and
//! 8): one of the seven state words, and the sentence for the reason.
use crate::{Report, Standing};
use climon2_core::plugin::{Condition, PluginName};

impl Standing {
    /// The state a surface shows: none for a plugin its host stopped,
    /// which nothing needs.
    pub fn condition(&self) -> Option<Condition> {
        match self {
            Self::Running(report) => Some(report.condition()),
            Self::NotLoaded(_) => Some(Condition::NotLoaded),
            Self::Restarting(_) => Some(Condition::Restarting),
            Self::Stopped => None,
        }
    }

    /// The sentence a surface shows beside the state of the plugin `name`,
    /// if there is one: the host's own, then the plugin's words in quotes
    /// if it sent any.
    pub fn why(&self, name: &PluginName) -> Option<String> {
        match self {
            Self::Running(report) => report.why(name),
            Self::NotLoaded(unloaded) => Some(unloaded.to_string()),
            Self::Restarting(crash) => Some(crash.to_string()),
            Self::Stopped => None,
        }
    }
}

impl Report {
    fn condition(&self) -> Condition {
        match self {
            Self::Up(_) => Condition::Up,
            Self::Retrying(_) => Condition::Retrying,
            Self::Failed(_) => Condition::Failed,
            waiting => waiting.waiting(),
        }
    }

    /// The state of a plugin that has not been up and reports no fault.
    fn waiting(&self) -> Condition {
        if *self == Self::SignInNeeded {
            Condition::SignInNeeded
        } else {
            Condition::Starting
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Code, Crash, Fault, NotLoaded, UNUSABLE_ADDRESS, Unloaded, Up};

    /// #938, items 1, 3 and 8: each way a plugin stands has its state word,
    /// but for one its host stopped, and the sentence for the reason where
    /// there is one.
    #[test]
    fn each_standing_has_its_state_and_the_sentence_for_the_reason() {
        let fault = || Fault {
            code: Code::ProviderError,
            says: Some("service returned 503".to_owned()),
        };
        let faulty = "its provider reported a fault; the plugin says \"service returned 503\"";
        let unloaded = Unloaded {
            why: NotLoaded::METADATA_MISSING,
            says: None,
        };
        let dropped = Up {
            addresses: Vec::new(),
            unusable: true,
        };
        let running = Standing::Running;
        let cases = [
            (running(Report::Starting), "Starting", None),
            (running(Report::SignInNeeded), "Sign-in needed", None),
            (running(Report::Up(Up::default())), "Up", None),
            (running(Report::Up(dropped)), "Up", Some(UNUSABLE_ADDRESS)),
            (running(Report::Retrying(None)), "Retrying", None),
            (
                running(Report::Retrying(Some(fault()))),
                "Retrying",
                Some(faulty),
            ),
            (running(Report::Failed(fault())), "Failed", Some(faulty)),
            (
                Standing::NotLoaded(unloaded),
                "Not loaded",
                Some("its metadata file is missing"),
            ),
            (
                Standing::Restarting(Crash::Exited),
                "Restarting",
                Some("it exited unexpectedly"),
            ),
        ];
        let name = PluginName::parse("foo").unwrap();
        for (standing, word, why) in cases {
            let shown = standing.condition().map(|state| state.to_string());
            assert_eq!(shown.as_deref(), Some(word), "{standing:?}");
            assert_eq!(standing.why(&name).as_deref(), why, "{standing:?}");
        }
        assert_eq!(Standing::Stopped.condition(), None);
        assert_eq!(Standing::Stopped.why(&name), None);
    }
}
