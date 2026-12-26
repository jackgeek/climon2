//! A climon2 home and a version folder of a test's own, and plugins in them.
pub mod harness;
pub mod stand_in;

use climon2_core::{layout::HomeLayout, plugin::PluginName};
use climon2_plugin_host::{Found, Metadata, Places, Snapshot};
use std::{
    env::consts::EXE_SUFFIX,
    fs,
    path::{Path, PathBuf},
};

pub struct Installed {
    root: tempfile::TempDir,
    pub places: Places,
}

impl Installed {
    /// An empty version folder and an empty home.
    pub fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        for folder in ["version", "home"] {
            fs::create_dir(root.path().join(folder)).unwrap();
        }
        let home = HomeLayout::at(&root.path().join("home")).unwrap();
        let places = Places::new(&root.path().join("version"), &home);
        Self { root, places }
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
