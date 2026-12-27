//! The transport plugins a user can choose from for a relay (#2405; #938,
//! items 27 to 31): what the pairing and edit forms' chooser lists. They are
//! the plugins `c2 plugin list` finds, in its order, each checked as a start
//! checks it and none started.
//!
//! Finding them reads the disk, so a thread of its own does it whenever a
//! consumer asks, and the monitor's thread only ever takes what that left.
use climon2_core::plugin::PluginName;
use climon2_plugin_host::{Found, Listed, NotLoaded, Places, Role};
use std::{
    sync::{Arc, Mutex},
    thread::{self, JoinHandle},
};

/// The plugins one look found.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Installed {
    plugins: Vec<(PluginName, Fit)>,
    /// Why the look found none: the `plugins` folder cannot be read.
    unread: Option<String>,
}

/// Whether a plugin can find the way to a relay.
#[derive(Clone, Debug, Eq, PartialEq)]
enum Fit {
    Usable,
    /// It cannot load, for the reason climon2's own sentence gives.
    Unloadable(String),
    /// It loads, and has no hub end.
    NoHubEnd,
}

impl Fit {
    fn of(loaded: Result<climon2_plugin_host::Metadata, NotLoaded>) -> Self {
        match loaded {
            Err(why) => Self::Unloadable(why.to_string()),
            Ok(metadata) if metadata.serves(Role::Hub).is_err() => Self::NoHubEnd,
            Ok(_) => Self::Usable,
        }
    }

    fn why_not(&self) -> Option<String> {
        match self {
            Self::Usable => None,
            Self::Unloadable(why) => Some(why.clone()),
            Self::NoHubEnd => Some(NotLoaded::Lacks(Role::Hub).to_string()),
        }
    }
}

impl Installed {
    /// What `places` hold now.
    fn found(places: &Places) -> Self {
        match places.list() {
            Ok(listed) => Self {
                plugins: listed.into_iter().filter_map(fitted).collect(),
                unread: None,
            },
            Err(why) => Self {
                plugins: Vec::new(),
                unread: Some(why.to_string()),
            },
        }
    }

    /// The names a chooser lists, in order: a plugin that cannot load among
    /// them, and one with no hub end not.
    pub fn listed(&self) -> impl Iterator<Item = &PluginName> {
        let plugins = self.plugins.iter();
        let shown = plugins.filter(|(_, fit)| *fit != Fit::NoHubEnd);
        shown.map(|(name, _)| name)
    }

    /// Why the plugin `name` cannot be chosen, in climon2's own words: none
    /// for one that can, and none while the plugins could not be read. A name
    /// that was not found is not installed.
    pub fn why_not(&self, name: &PluginName) -> Option<String> {
        if self.unread.is_some() {
            return None;
        }
        let found = self.plugins.iter().find(|(each, _)| each == name);
        found.map_or_else(
            || Some(NotLoaded::NOT_INSTALLED.to_string()),
            |(_, fit)| fit.why_not(),
        )
    }

    /// Why nothing could be found at all.
    pub fn unread(&self) -> Option<&str> {
        self.unread.as_deref()
    }

    /// What a look that found `plugins` leaves, each with why it cannot
    /// load, if it cannot: for a consumer's tests.
    #[doc(hidden)]
    pub fn holding(plugins: &[(&str, Option<&str>)]) -> Self {
        let fitted = |(name, why): &(&str, Option<&str>)| {
            let fit = why.map_or(Fit::Usable, |why| Fit::Unloadable(why.to_owned()));
            Some((PluginName::parse(name)?, fit))
        };
        Self {
            plugins: plugins.iter().filter_map(fitted).collect(),
            unread: None,
        }
    }
}

/// The plugin of one row of `c2 plugin list`, unless the row is a file that
/// is no plugin's.
fn fitted(row: Listed) -> Option<(PluginName, Fit)> {
    match row.found {
        Found::Plugin { name, loaded, .. } => Some((name, Fit::of(loaded))),
        Found::NeverRun(_) => None,
    }
}

/// Looks for a monitor's plugins, and what the last look found.
pub(crate) struct Finder {
    places: Places,
    found: Arc<Mutex<Option<Installed>>>,
    looking: Option<JoinHandle<()>>,
}

impl Finder {
    pub(crate) fn new(places: Places) -> Self {
        Self {
            places,
            found: Arc::default(),
            looking: None,
        }
    }

    /// Looks again, and returns at once. While a look is still under way
    /// there is no second.
    pub(crate) fn look(&mut self) {
        let running = |look: &JoinHandle<()>| !look.is_finished();
        if self.looking.as_ref().is_some_and(running) {
            return;
        }
        let (places, found) = (self.places.clone(), Arc::clone(&self.found));
        let look = thread::Builder::new().name("plugin list".into());
        let look = look.spawn(move || {
            let installed = Installed::found(&places);
            *found.lock().expect("no holder panics") = Some(installed);
        });
        match look {
            Ok(look) => self.looking = Some(look),
            Err(error) => tracing::warn!(%error, "transport plugins not looked for"),
        }
    }

    /// What the last look found: nothing before the first has ended.
    pub(crate) fn latest(&self) -> Option<Installed> {
        self.found.lock().expect("no holder panics").clone()
    }
}
