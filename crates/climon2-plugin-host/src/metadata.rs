//! The metadata file beside every plugin (#938, items 9 to 13; #977, item
//! 22): which roles and ends the plugin supports, known without starting it.
use crate::NotLoaded;
use serde::Deserialize;
use std::{
    collections::BTreeSet,
    fs::{self, File},
    io::{self, Read},
    path::Path,
};

/// The most bytes a metadata file may hold.
const LARGEST: usize = 16_384;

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

/// What a metadata file says. Its words are third-party text: only what
/// climon2 knows is kept, so nothing the file wrote can reach a screen.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Metadata {
    roles: BTreeSet<Role>,
}

/// The file's known keys; serde ignores the rest.
#[derive(Deserialize)]
struct Raw {
    #[serde(default)]
    web: bool,
    #[serde(default)]
    link: Vec<String>,
}

impl Metadata {
    /// The roles and ends declared, the web role first.
    pub fn roles(&self) -> impl Iterator<Item = Role> {
        self.roles.iter().copied()
    }

    /// Whether the plugin may be started for `role`.
    pub fn serves(&self, role: Role) -> Result<(), NotLoaded> {
        let served = self.roles.contains(&role);
        served.then_some(()).ok_or(NotLoaded::Lacks(role))
    }

    /// The metadata file at `path`, never read past its cap. Only a regular
    /// file, or a link to one, is opened: another kind could keep the host
    /// waiting.
    pub(crate) fn read(path: &Path) -> Result<Self, NotLoaded> {
        match fs::metadata(path) {
            Ok(file) if file.is_file() => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Err(NotLoaded::MetadataMissing);
            }
            _ => return Err(NotLoaded::MetadataUnreadable),
        }
        capped(path)
            .ok()
            .and_then(|bytes| Self::parse(&bytes))
            .ok_or(NotLoaded::MetadataUnreadable)
    }

    fn parse(bytes: &[u8]) -> Option<Self> {
        if bytes.len() > LARGEST {
            return None;
        }
        let raw: Raw = toml::from_str(std::str::from_utf8(bytes).ok()?).ok()?;
        let web = raw.web.then_some(Role::Web);
        let ends = raw.link.iter().filter_map(|end| end_named(end));
        Some(Self {
            roles: web.into_iter().chain(ends).collect(),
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

/// The file's bytes, up to one more than the cap.
fn capped(path: &Path) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    File::open(path)?
        .take(LARGEST as u64 + 1)
        .read_to_end(&mut bytes)?;
    Ok(bytes)
}
