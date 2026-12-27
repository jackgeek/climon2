//! Where plugins are (#902, items 1 to 3). A name has one possible place:
//! a reserved name the version folder climon2 runs from, any other name the
//! climon2 home's `plugins` folder. Nothing here reads `PATH` or the
//! working directory, or creates anything.
use crate::{Check, Metadata, NotLoaded, Role, options};
use climon2_core::{layout::HomeLayout, plugin::PluginName};
use std::{
    collections::BTreeSet,
    env::consts::EXE_SUFFIX,
    ffi::OsStr,
    fs, io,
    path::{Path, PathBuf},
};

/// The first-party plugins' names, in the order lists show them.
const RESERVED: [&str; 4] = ["tailscale", "devtunnel", "ngrok", "ssh"];

/// What every transport plugin's files are named by, before its name.
const PREFIX: &str = "climon2-transport-";

const METADATA_SUFFIX: &str = ".toml";

/// Who installs the plugins of a place.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Origin {
    /// The version folder: installed and upgraded with climon2.
    Climon2,
    /// The home's `plugins` folder: installed by the user.
    Plugins,
}

/// The two files of one plugin. From [`Places::files`] they are the names
/// a plugin's files have, side by side. From [`Places::load`] and
/// [`Places::checked`] they are the paths the check before a start
/// resolved those names to and examined: the ones to read and to start.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Files {
    pub executable: PathBuf,
    pub metadata: PathBuf,
}

/// The two places of one running climon2.
#[derive(Clone, Debug)]
pub struct Places {
    version_folder: PathBuf,
    home: HomeLayout,
    check: Check,
}

/// One row of [`Places::list`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Listed {
    pub from: Origin,
    /// The plugin's executable, or the file that is never run.
    pub path: PathBuf,
    pub found: Found,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Found {
    Plugin {
        name: PluginName,
        loaded: Result<Metadata, NotLoaded>,
        /// Whether the user wrote an options file for it.
        options_file: bool,
    },
    NeverRun(NeverRun),
}

/// Why a file in the `plugins` folder can never run.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum NeverRun {
    /// It has a first-party plugin's name, which is looked up only in the
    /// version folder.
    Reserved(PluginName),
    /// Its name is no plugin's.
    Misnamed,
}

impl Places {
    /// The places of the climon2 installed in `version_folder`, used with
    /// `home`. Their plugins' files get this platform's check.
    pub fn new(version_folder: &Path, home: &HomeLayout) -> Self {
        Self {
            version_folder: version_folder.to_owned(),
            home: home.clone(),
            check: Check::real(),
        }
    }

    /// These places with their plugins' files checked by `check`: how a
    /// test supplies the file facts.
    #[must_use]
    pub fn checked_by(self, check: Check) -> Self {
        Self { check, ..self }
    }

    /// The plugin `name`'s files, whether or not they exist: the one place
    /// a name becomes a file name.
    pub fn files(&self, name: &PluginName) -> Files {
        let folder = match origin(name) {
            Origin::Climon2 => self.version_folder.clone(),
            Origin::Plugins => self.home.plugins(),
        };
        Files {
            executable: folder.join(format!("{PREFIX}{name}{EXE_SUFFIX}")),
            metadata: folder.join(format!("{PREFIX}{name}{METADATA_SUFFIX}")),
        }
    }

    /// The files of the plugin `name`, checked for a start in `role`, as
    /// the paths that were checked. Every start calls it afresh: nothing
    /// is remembered between calls.
    pub fn load(&self, name: &PluginName, role: Role) -> Result<Files, NotLoaded> {
        self.checked(name, role).map(|(files, _)| files)
    }

    /// What [`Places::load`] gives, with what the metadata file said in
    /// that same check: the two a start hands on, read once, so the plugin
    /// is held to the file that was checked.
    pub fn checked(&self, name: &PluginName, role: Role) -> Result<(Files, Metadata), NotLoaded> {
        let (files, metadata) = self.check(&self.files(name))?;
        metadata.serves(role)?;
        Ok((files, metadata))
    }

    /// What the metadata file of the plugin `name` says, once its files pass
    /// the checks before a start that need no role. It is read at the path
    /// the check resolved and examined, as a start reads it.
    pub fn metadata(&self, name: &PluginName) -> Result<Metadata, NotLoaded> {
        let checked = self.check(&self.files(name));
        checked.map(|(_, metadata)| metadata)
    }

    /// Every reserved name in its fixed order, then every plugin in the
    /// home's `plugins` folder by name, then that folder's files that can
    /// never run. A missing folder holds no plugins.
    pub fn list(&self) -> io::Result<Vec<Listed>> {
        let mut names = BTreeSet::new();
        let mut never = BTreeSet::new();
        for path in entries(&self.home.plugins())? {
            match self.identify(&path) {
                Ok(name) => {
                    names.insert(name);
                }
                Err(why) => {
                    never.insert((why, path));
                }
            }
        }
        let reserved = RESERVED.into_iter().filter_map(PluginName::parse);
        let plugins = reserved.chain(names).map(|name| self.plugin(name));
        let never = never.into_iter().map(|(why, path)| Listed {
            from: Origin::Plugins,
            path,
            found: Found::NeverRun(why),
        });
        Ok(plugins.chain(never).collect())
    }

    fn plugin(&self, name: PluginName) -> Listed {
        let files = self.files(&name);
        Listed {
            from: origin(&name),
            found: Found::Plugin {
                loaded: self.check(&files).map(|(_, metadata)| metadata),
                options_file: self.options_file(&name).exists(),
                name,
            },
            path: files.executable,
        }
    }

    /// The user's own settings for the plugin `name`, `transport-<name>.toml`
    /// in the climon2 home (#977, item 1), whether or not it exists.
    pub fn options_file(&self, name: &PluginName) -> PathBuf {
        self.home.root().join(options::file_name(name))
    }

    /// The checks before a plugin's start that need no role, in order:
    /// the file check (#2389), which finds a plugin that is not installed,
    /// then the metadata file's own. They give the files as the check
    /// resolved them, and what the metadata file read at that path says.
    /// Listing makes them too, so a list shows what a start would meet.
    fn check(&self, files: &Files) -> Result<(Files, Metadata), NotLoaded> {
        let checked = self.check.run(&files.executable, &files.metadata)?;
        let files = Files {
            executable: checked.executable,
            metadata: checked.metadata,
        };
        let metadata = Metadata::read(&files.metadata)?;
        Ok((files, metadata))
    }

    /// The plugin the file at `path` in the `plugins` folder is one of the
    /// two files of, or why it is no plugin's.
    fn identify(&self, path: &Path) -> Result<PluginName, NeverRun> {
        let file = path.file_name().and_then(OsStr::to_str);
        let name = file
            .and_then(|file| named(&self.check.looked_up_as(file)))
            .ok_or(NeverRun::Misnamed)?;
        match origin(&name) {
            Origin::Climon2 => Err(NeverRun::Reserved(name)),
            Origin::Plugins => Ok(name),
        }
    }
}

/// The plugin that has a file called `file`.
fn named(file: &str) -> Option<PluginName> {
    let file = file.strip_prefix(PREFIX)?;
    let name = file
        .strip_suffix(METADATA_SUFFIX)
        .or_else(|| file.strip_suffix(EXE_SUFFIX))?;
    PluginName::parse(name)
}

fn origin(name: &PluginName) -> Origin {
    if RESERVED.contains(&name.as_str()) {
        Origin::Climon2
    } else {
        Origin::Plugins
    }
}

/// The paths in `folder`, or none when there is no such folder.
fn entries(folder: &Path) -> io::Result<Vec<PathBuf>> {
    let unreadable = |error: io::Error| {
        let text = format!("cannot read {}: {error}", folder.display());
        io::Error::new(error.kind(), text)
    };
    match fs::read_dir(folder) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        read => read
            .and_then(|entries| entries.map(|entry| Ok(entry?.path())).collect())
            .map_err(unreadable),
    }
}
