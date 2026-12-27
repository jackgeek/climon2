//! How a monitor's transport plugins stand (#2404), as their thread last
//! left them for the monitor's thread to show and publish. Their thread
//! alone writes it, whole at every turn, so however often a plugin changes
//! its state only the latest is ever held.
use climon2_core::plugin::{Condition, PluginName};
use climon2_plugin_host::Standing;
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
}

impl Stood {
    /// How the plugin `name` stands: nothing for one that is stopped.
    pub(super) fn of(name: &PluginName, standing: &Standing) -> Option<Self> {
        Some(Self {
            condition: standing.condition()?,
            why: standing.why(name),
        })
    }
}

/// Each plugin of a monitor that something needs, by its name.
pub(crate) type Stands = BTreeMap<PluginName, Stood>;

/// Where the plugins' thread leaves [`Stands`] for the monitor's.
#[derive(Clone, Debug, Default)]
pub(crate) struct Standings(Arc<Mutex<Stands>>);

impl Standings {
    pub(crate) fn leave(&self, stands: Stands) {
        *self.0.lock().expect("no holder panics") = stands;
    }

    pub(crate) fn latest(&self) -> Stands {
        self.0.lock().expect("no holder panics").clone()
    }
}
