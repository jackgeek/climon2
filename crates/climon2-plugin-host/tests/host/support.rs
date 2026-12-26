//! A climon2 home and a version folder of a test's own, and plugins in them.
//! At this layer the test supplies each file's owner and mode (PLG-03).
pub mod harness;
pub mod kept;
pub mod reference;
pub mod stand_in;

use climon2_core::{layout::HomeLayout, plugin::PluginName};
use climon2_platform::plugin_file::{Facts, Kind, Source};
use climon2_plugin_host::{Check, Found, Metadata, Places, Snapshot};
use std::{
    collections::HashMap,
    env::consts::EXE_SUFFIX,
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

/// The user the supplied facts say the host runs as.
pub const USER: u32 = 1000;

/// The file facts a test supplies. A path it says nothing of is what the
/// file system holds there, owned by the user, who alone may write it.
#[derive(Clone, Debug, Default)]
pub struct Supplied {
    facts: Arc<Mutex<HashMap<PathBuf, Result<Facts, io::ErrorKind>>>>,
    links: Arc<Mutex<HashMap<PathBuf, PathBuf>>>,
}

impl Supplied {
    pub fn set(&self, path: &Path, kind: Kind, owner: u32, mode: u32) {
        let facts = Facts { kind, owner, mode };
        self.facts
            .lock()
            .unwrap()
            .insert(path.to_owned(), Ok(facts));
    }

    /// Makes `path`'s facts impossible to read.
    pub fn deny(&self, path: &Path) {
        let error = Err(io::ErrorKind::PermissionDenied);
        self.facts.lock().unwrap().insert(path.to_owned(), error);
    }

    /// Makes `path` a symbolic link to `target`.
    pub fn link(&self, path: &Path, target: &Path) {
        let mut links = self.links.lock().unwrap();
        links.insert(path.to_owned(), target.to_owned());
    }

    /// Where `path` leads once every link the test made is followed.
    pub fn end(&self, path: &Path) -> PathBuf {
        let links = self.links.lock().unwrap();
        let mut end = path;
        while let Some(target) = links.get(end) {
            end = target;
        }
        end.to_owned()
    }

    /// Forgets everything said of `path`.
    pub fn forget(&self, path: &Path) {
        self.facts.lock().unwrap().remove(path);
        self.links.lock().unwrap().remove(path);
    }
}

impl Source for Supplied {
    fn user(&self) -> u32 {
        USER
    }

    fn resolved(&self, path: &Path) -> io::Result<PathBuf> {
        let end = self.end(path);
        if end != path {
            return Ok(end);
        }
        let known = self.facts.lock().unwrap().contains_key(path);
        if known || path.try_exists()? {
            Ok(path.to_owned())
        } else {
            Err(io::ErrorKind::NotFound.into())
        }
    }

    fn link(&self, path: &Path) -> io::Result<Option<PathBuf>> {
        Ok(self.links.lock().unwrap().get(path).cloned())
    }

    fn facts(&self, path: &Path) -> io::Result<Facts> {
        if let Some(known) = self.facts.lock().unwrap().get(path) {
            return known.map_err(io::Error::from);
        }
        let kind = if fs::metadata(path)?.is_dir() {
            Kind::Folder
        } else {
            Kind::File
        };
        Ok(Facts {
            kind,
            owner: USER,
            mode: 0o755,
        })
    }
}

pub struct Installed {
    root: tempfile::TempDir,
    pub places: Places,
    pub facts: Supplied,
}

impl Installed {
    /// An empty version folder and an empty home.
    pub fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        for folder in ["version", "home"] {
            fs::create_dir(root.path().join(folder)).unwrap();
        }
        let home = HomeLayout::at(&root.path().join("home")).unwrap();
        let facts = Supplied::default();
        let places =
            Places::new(&root.path().join("version"), &home).checked_by(Check::unix(facts.clone()));
        Self {
            root,
            places,
            facts,
        }
    }

    pub fn version(&self) -> PathBuf {
        self.root.path().join("version")
    }

    pub fn home(&self) -> PathBuf {
        self.root.path().join("home")
    }

    /// What a host that starts now reads of the home's options files.
    pub fn snapshot(&self) -> Snapshot {
        Snapshot::take(&HomeLayout::at(&self.home()).unwrap())
    }

    /// Writes `text` as the options file of the plugin `foo`.
    pub fn write_options(&self, text: impl AsRef<[u8]>) {
        fs::write(self.home().join("transport-foo.toml"), text).unwrap();
    }

    /// The home's `plugins` folder, made as its user makes it.
    pub fn plugins(&self) -> PathBuf {
        let folder = self.home().join("plugins");
        fs::create_dir_all(&folder).unwrap();
        folder
    }
}

pub fn name(text: &str) -> PluginName {
    PluginName::parse(text).unwrap()
}

/// The executable's file name for `name`, a plugin's or not.
pub fn executable(name: &str) -> String {
    format!("climon2-transport-{name}{EXE_SUFFIX}")
}

/// Both files of a plugin called `name` in `folder`.
pub fn install(folder: &Path, name: &str, metadata: &[u8]) {
    fs::write(folder.join(executable(name)), "never run").unwrap();
    fs::write(
        folder.join(format!("climon2-transport-{name}.toml")),
        metadata,
    )
    .unwrap();
}

/// What the host reads from a metadata file that says `text`.
pub fn metadata(text: &str) -> Metadata {
    let installed = Installed::new();
    install(&installed.plugins(), "foo", text.as_bytes());
    let listed = installed.places.list().unwrap();
    let read = listed.into_iter().find_map(|listed| match listed.found {
        Found::Plugin { name, loaded, .. } if name.as_str() == "foo" => loaded.ok(),
        _ => None,
    });
    read.unwrap()
}
