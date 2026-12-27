//! The metadata file beside every plugin (#938, items 9 to 13; #977, item
//! 22): which roles and ends the plugin supports and which options it takes,
//! known without starting it.
use crate::{Declared, NotLoaded, declared, toml_file};
use serde::Deserialize;
use std::{collections::BTreeSet, path::Path};

/// What a plugin is started for: the web role, or one end of the link role.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Role {
    Web,
    Hub,
    Relay,
}

impl Role {
    /// The host's sentence for a plugin that does not serve it.
    pub(crate) fn lacking(self) -> &'static str {
        match self {
            Self::Web => "it has no web role",
            Self::Hub => "it has no link role for a hub",
            Self::Relay => "it has no link role for a relay",
        }
    }
}

/// What a metadata file says. Its words are third-party text: of its roles
/// only what climon2 knows is kept, and its options are kept as
/// [`Declared`], made safe to show.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Metadata {
    roles: BTreeSet<Role>,
    options: Vec<Declared>,
    ill_formed: Vec<String>,
}

/// The file's known keys; serde ignores the rest.
#[derive(Deserialize)]
struct Raw {
    #[serde(default)]
    web: bool,
    #[serde(default)]
    link: Vec<String>,
    /// Of any shape: these tables are for display only, so a fault in one
    /// never keeps a plugin from loading.
    options: Option<toml::Value>,
}

impl Metadata {
    /// The roles and ends declared, the web role first.
    pub fn roles(&self) -> impl Iterator<Item = Role> {
        self.roles.iter().copied()
    }

    /// The options declared, by key, the retired ones last.
    pub fn options(&self) -> &[Declared] {
        &self.options
    }

    /// The option tables that are not in the contract's form, each by its
    /// key, safe to show. They keep no plugin from loading; they are for
    /// its author (#2435).
    pub fn ill_formed_options(&self) -> &[String] {
        &self.ill_formed
    }

    /// Whether the plugin may be started for `role`.
    pub fn serves(&self, role: Role) -> Result<(), NotLoaded> {
        let served = self.roles.contains(&role);
        served.then_some(()).ok_or(NotLoaded::Lacks(role))
    }

    /// The metadata file at `path`, never read past its cap.
    pub(crate) fn read(path: &Path) -> Result<Self, NotLoaded> {
        match toml_file::text(path) {
            Ok(None) => Err(NotLoaded::METADATA_MISSING),
            Ok(Some(text)) => Self::parse(&text).ok_or(NotLoaded::MetadataUnreadable),
            Err(_) => Err(NotLoaded::MetadataUnreadable),
        }
    }

    fn parse(text: &str) -> Option<Self> {
        let raw: Raw = toml::from_str(text).ok()?;
        let web = raw.web.then_some(Role::Web);
        let ends = raw.link.iter().filter_map(|end| end_named(end));
        Some(Self {
            roles: web.into_iter().chain(ends).collect(),
            ill_formed: declared::ill_formed(raw.options.as_ref()),
            options: declared::read(raw.options),
        })
    }
}

/// The end of a link `word` names; a word climon2 does not know is ignored,
/// as an unknown key is.
pub(crate) fn end_named(word: &str) -> Option<Role> {
    match word {
        "hub" => Some(Role::Hub),
        "relay" => Some(Role::Relay),
        _ => None,
    }
}
