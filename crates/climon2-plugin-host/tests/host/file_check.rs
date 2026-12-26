//! PLG-03 (Host): before every start a plugin's two files and their folder
//! are checked, over file facts the test supplies, and each failing case
//! is `Not loaded` with its own sentence. The platform package's tests make
//! the mode, directory and symlink cases on real files.
use crate::support::{Installed, USER, install, name};
use climon2_core::layout::HomeLayout;
use climon2_platform::plugin_file::Kind;
use climon2_plugin_host::{
    File, Files, Found, How, NotLoaded, Part, Places, Refusal, Role, Unchecked,
};
use std::{fs, path::PathBuf};

const STRANGER: u32 = 1001;

/// A plugin called `x` that passes, with its two files and their folder.
struct Plugin {
    installed: Installed,
    files: Files,
    folder: PathBuf,
}

impl Plugin {
    fn new() -> Self {
        let installed = Installed::new();
        let folder = installed.plugins();
        install(&folder, "x", b"web = true");
        let files = installed.places.files(&name("x"));
        Self {
            installed,
            files,
            folder,
        }
    }

    /// Each part with its kind and what a refusal names it as.
    fn parts(&self) -> [(&PathBuf, Kind, Part); 3] {
        [
            (&self.files.executable, Kind::File, Part::Executable),
            (&self.files.metadata, Kind::File, Part::Metadata),
            (&self.folder, Kind::Folder, Part::Folder),
        ]
    }

    /// What a start says, and that a list says the same.
    fn load(&self) -> Result<(), NotLoaded> {
        let loaded = self.installed.places.load(&name("x"), Role::Web);
        let listed = self.installed.places.list().unwrap();
        let listed = listed.into_iter().find_map(|row| match row.found {
            Found::Plugin { name, loaded, .. } if name.as_str() == "x" => Some(loaded),
            _ => None,
        });
        // A start is handed the paths the check examined.
        let facts = &self.installed.facts;
        let examined = Files {
            executable: facts.end(&self.files.executable),
            metadata: facts.end(&self.files.metadata),
        };
        let loaded = loaded.map(|files| assert_eq!(files, examined));
        assert_eq!(listed.unwrap().map(|_| ()), loaded);
        loaded
    }

    /// The sentence a start is refused with.
    fn sentence(&self) -> String {
        self.load().unwrap_err().to_string()
    }
}

/// PLG-03: files and a folder owned by the user or root, which only their
/// owner may write, load.
#[test]
fn plg_03_files_only_the_user_and_root_can_change_load() {
    let plugin = Plugin::new();
    assert_eq!(plugin.load(), Ok(()));
    for (path, kind, _) in plugin.parts() {
        for owner in [USER, 0] {
            plugin.installed.facts.set(path, kind, owner, 0o755);
            assert_eq!(plugin.load(), Ok(()), "{}", path.display());
        }
    }
}

/// PLG-03: the plugin file and its metadata file missing, a directory and
/// not executable, each with its own sentence.
#[test]
fn plg_03_a_missing_or_irregular_file_has_its_sentence() {
    let plugin = Plugin::new();
    let facts = &plugin.installed.facts;
    let (executable, metadata) = (&plugin.files.executable, &plugin.files.metadata);

    facts.set(executable, Kind::Folder, USER, 0o755);
    assert_eq!(
        plugin.load(),
        Err(Refusal::NotRegular(File::Executable).into())
    );
    assert_eq!(plugin.sentence(), "not a regular executable file");
    facts.set(executable, Kind::File, USER, 0o644);
    assert_eq!(plugin.sentence(), "not a regular executable file");
    facts.forget(executable);

    facts.set(metadata, Kind::Folder, USER, 0o755);
    let irregular = Refusal::NotRegular(File::Metadata);
    assert_eq!(plugin.load(), Err(irregular.into()));
    assert_eq!(plugin.sentence(), "its metadata file cannot be read");
    facts.set(metadata, Kind::File, USER, 0o644);
    assert_eq!(plugin.load(), Ok(()));
    facts.forget(metadata);

    fs::remove_file(metadata).unwrap();
    assert_eq!(plugin.load(), Err(NotLoaded::METADATA_MISSING));
    assert_eq!(plugin.sentence(), "its metadata file is missing");
    // The metadata file alone keeps the plugin in the list.
    fs::write(metadata, "web = true").unwrap();
    fs::remove_file(executable).unwrap();
    assert_eq!(plugin.load(), Err(NotLoaded::NOT_INSTALLED));
    assert_eq!(plugin.sentence(), "not installed");
}

/// PLG-03: the plugin file, its metadata file and their folder owned by
/// another user, group-writable and world-writable, each with its own
/// sentence.
#[test]
fn plg_03_each_part_another_account_could_change_has_its_sentence() {
    let owned = [
        "owned by another user",
        "its metadata file is owned by another user",
        "in a directory owned by another user",
    ];
    let writable = [
        "writable by group or others",
        "its metadata file is writable by group or others",
        "in a directory writable by group or others",
    ];
    let plugin = Plugin::new();
    let facts = &plugin.installed.facts;
    for (index, (path, kind, part)) in plugin.parts().into_iter().enumerate() {
        facts.set(path, kind, STRANGER, 0o755);
        assert_eq!(
            plugin.load(),
            Err(Refusal::Replaceable(part, How::OwnedByAnother).into())
        );
        assert_eq!(plugin.sentence(), owned[index]);
        for mode in [0o775, 0o757] {
            facts.set(path, kind, USER, mode);
            assert_eq!(
                plugin.load(),
                Err(Refusal::Replaceable(part, How::Writable).into())
            );
            assert_eq!(plugin.sentence(), writable[index], "{mode:o}");
        }
        facts.forget(path);
        assert_eq!(plugin.load(), Ok(()));
    }
}

/// PLG-03: a symlink to a file that passes loads, and one to a file that
/// fails is refused for what its target is.
#[test]
fn plg_03_a_symlinks_target_is_what_is_checked() {
    let plugin = Plugin::new();
    let facts = &plugin.installed.facts;
    let target = plugin.installed.version().join("target");
    fs::write(&target, "never run").unwrap();
    facts.link(&plugin.files.executable, &target);
    // Nothing is asked of the link's own path but where it leads.
    facts.deny(&plugin.files.executable);
    assert_eq!(plugin.load(), Ok(()));

    facts.set(&target, Kind::File, USER, 0o775);
    assert_eq!(plugin.sentence(), "writable by group or others");
    facts.set(&target, Kind::File, STRANGER, 0o755);
    assert_eq!(plugin.sentence(), "owned by another user");
    facts.set(&target, Kind::Folder, USER, 0o755);
    assert_eq!(plugin.sentence(), "not a regular executable file");
    facts.forget(&target);

    let folder = plugin.installed.version();
    facts.set(&folder, Kind::Folder, USER, 0o757);
    assert_eq!(
        plugin.sentence(),
        "in a directory writable by group or others"
    );
    facts.forget(&folder);

    fs::remove_file(&target).unwrap();
    assert_eq!(plugin.sentence(), "its files cannot be checked");
}

/// PLG-03: a link may lead to another link, and the folder of each link
/// on the way counts as the plugin's own folder does.
#[test]
fn plg_03_the_folder_of_every_link_on_the_way_is_checked() {
    let plugin = Plugin::new();
    let facts = &plugin.installed.facts;
    let between = plugin.installed.home().join("between");
    let target = plugin.installed.version().join("target");
    fs::create_dir(&between).unwrap();
    fs::write(&target, "never run").unwrap();
    facts.link(&plugin.files.executable, &between.join("middle"));
    facts.link(&between.join("middle"), &target);
    assert_eq!(plugin.load(), Ok(()));

    facts.set(&between, Kind::Folder, USER, 0o775);
    assert_eq!(
        plugin.sentence(),
        "in a directory writable by group or others"
    );
    facts.set(&between, Kind::Folder, STRANGER, 0o755);
    assert_eq!(plugin.sentence(), "in a directory owned by another user");
    facts.forget(&between);
    assert_eq!(plugin.load(), Ok(()));
}

/// What a start reads and runs is what the check examined: a link's
/// target as the check resolved it, never the name looked up again. A
/// list still shows the plugin under its name.
#[test]
fn a_start_uses_the_paths_the_check_examined() {
    let plugin = Plugin::new();
    let facts = &plugin.installed.facts;
    let folder = plugin.installed.version();
    let (program, file) = (folder.join("program"), folder.join("file"));
    fs::write(&program, "never run").unwrap();
    fs::write(&file, "link = [\"hub\"]").unwrap();
    facts.link(&plugin.files.executable, &program);
    facts.link(&plugin.files.metadata, &file);

    let places = &plugin.installed.places;
    let (files, metadata) = places.checked(&name("x"), Role::Hub).unwrap();
    assert_eq!(
        files,
        Files {
            executable: program,
            metadata: file
        }
    );
    assert_eq!(metadata.roles().collect::<Vec<_>>(), [Role::Hub]);
    // A command that only reads the metadata file reads it there too.
    let read = places.metadata(&name("x")).unwrap();
    assert_eq!(read.roles().collect::<Vec<_>>(), [Role::Hub]);
    let lacking = Err(NotLoaded::Lacks(Role::Web));
    assert_eq!(places.load(&name("x"), Role::Web), lacking);

    let listed = places.list().unwrap();
    assert!(listed.iter().any(|row| row.path == plugin.files.executable));
}

/// A file or a folder that cannot be examined is never passed.
#[test]
fn what_cannot_be_examined_is_not_loaded() {
    let plugin = Plugin::new();
    for (path, _, _) in plugin.parts() {
        plugin.installed.facts.deny(path);
        assert_eq!(
            plugin.load(),
            Err(Refusal::Unchecked(Unchecked::Unreadable).into())
        );
        assert_eq!(plugin.sentence(), "its files cannot be checked");
        plugin.installed.facts.forget(path);
    }
}

/// PLG-03: the check runs again before every start, so a file damaged
/// between two starts is refused at the second.
#[test]
fn plg_03_the_check_runs_again_before_every_start() {
    let plugin = Plugin::new();
    assert_eq!(plugin.load(), Ok(()));
    let executable = &plugin.files.executable;
    plugin
        .installed
        .facts
        .set(executable, Kind::File, USER, 0o777);
    assert_eq!(plugin.sentence(), "writable by group or others");
    plugin.installed.facts.forget(executable);
    assert_eq!(plugin.load(), Ok(()));
}

/// A metadata file that goes, or turns into something else, after the file
/// check passed it is still never read.
#[test]
fn a_metadata_file_that_changes_after_the_check_is_not_read() {
    let plugin = Plugin::new();
    let metadata = &plugin.files.metadata;
    plugin
        .installed
        .facts
        .set(metadata, Kind::File, USER, 0o644);
    fs::remove_file(metadata).unwrap();
    assert_eq!(plugin.load(), Err(NotLoaded::METADATA_MISSING));
    fs::create_dir(metadata).unwrap();
    assert_eq!(plugin.load(), Err(NotLoaded::MetadataUnreadable));
}

/// Places made without a check of a test's own make this platform's: no
/// plugin is found installed in empty places, whose files it reads.
#[test]
fn places_check_real_files_unless_told_otherwise() {
    let installed = Installed::new();
    let home = HomeLayout::at(&installed.home()).unwrap();
    let places = Places::new(&installed.version(), &home);
    let loaded = places.load(&name("x"), Role::Web);
    assert_eq!(loaded, Err(NotLoaded::NOT_INSTALLED));
    assert_eq!(
        NotLoaded::from(Refusal::Unchecked(Unchecked::NoForm)).to_string(),
        "its files cannot be checked on Windows yet"
    );
}
