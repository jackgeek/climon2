//! How a monitor's transport plugins stand (#2404), as their thread last
//! left them for the monitor's thread to show and publish. Their thread
//! alone writes it, whole at every turn, so however often a plugin changes
//! its state only the latest is ever held.
use climon2_core::plugin::{Condition, PluginName};
use climon2_plugin_host::{Prompt, PromptNumber, Standing};
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

/// How one plugin stands, as every surface shows it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Stood {
    pub(crate) condition: Condition,
    /// The host's sentence for the reason, then the plugin's own words in
    /// quotes, both plain text.
    pub(crate) why: Option<String>,
    /// What it asks its user, until they reply or it takes that back
    /// (#2406). Its words are for the surface its user opens it on.
    pub(crate) prompt: Option<Prompt>,
}

impl Stood {
    /// How the plugin `name` stands, with the `prompt` it has open: nothing
    /// for one that is stopped.
    pub(super) fn of(
        name: &PluginName,
        standing: &Standing,
        prompt: Option<Prompt>,
    ) -> Option<Self> {
        Some(Self {
            condition: standing.condition()?,
            why: standing.why(name),
            prompt,
        })
    }
}

impl Stood {
    /// Why the plugin is not loaded, while it is not.
    pub(crate) fn unloaded(&self) -> Option<&str> {
        let why = self.why.as_deref();
        why.filter(|_| self.condition == Condition::NotLoaded)
    }
}

/// Each plugin of a monitor that something needs, by its name.
pub(crate) type Stands = BTreeMap<PluginName, Stood>;

/// Where the plugins' thread leaves [`Stands`] for the monitor's.
#[derive(Clone, Debug, Default)]
pub(crate) struct Standings {
    left: Arc<Mutex<Stands>>,
    /// Held for as long as a turn of the plugins takes.
    turning: Arc<Mutex<()>>,
}

impl Standings {
    /// Takes one `turn` of the plugins, and leaves how they stand after it.
    pub(crate) fn turn(&self, turn: impl FnOnce() -> Stands) {
        let _turning = self.turning.lock().expect("no holder panics");
        let stands = turn();
        *self.left.lock().expect("no holder panics") = stands;
    }

    /// How the plugins stand after the turn under way, if one is: so after
    /// the turn of an answer its caller already has. It waits for that turn,
    /// and is not for the monitor's thread.
    pub(crate) fn settled(&self) -> Stands {
        drop(self.turning.lock().expect("no holder panics"));
        self.latest()
    }

    /// The prompt the plugin `name` has open.
    pub(crate) fn prompt(&self, name: &PluginName) -> Option<Prompt> {
        let stands = self.left.lock().expect("no holder panics");
        stands.get(name)?.prompt.clone()
    }

    /// Whether `number` is the prompt a plugin has open.
    pub(crate) fn asks(&self, number: PromptNumber) -> bool {
        let stands = self.left.lock().expect("no holder panics");
        let mut prompts = stands.values().filter_map(|stood| stood.prompt.as_ref());
        prompts.any(|prompt| prompt.number() == number)
    }

    pub(crate) fn latest(&self) -> Stands {
        self.left.lock().expect("no holder panics").clone()
    }
}
