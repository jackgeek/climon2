//! The plugin file check seam (#2389): PLG-03's cases over supplied file
//! facts, which every platform runs, and what a check of real files
//! promises everywhere. `plugin_file_unix.rs` and `plugin_file_windows.rs`
//! hold what real files are to each platform.
use climon2_platform::plugin_file::{
    Check, Facts, File, How, Kind, Part, Refusal, Source, Unchecked,
};
use std::{
    collections::HashMap,
    io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

const UNREADABLE: Refusal = Refusal::Unchecked(Unchecked::Unreadable);
const USER: u32 = 1000;
const ROOT: u32 = 0;
const STRANGER: u32 = 1001;

/// What a test says is at each path. A path it never named is not there.
#[derive(Clone, Debug, Default)]
struct Supplied {
    facts: Arc<Mutex<HashMap<PathBuf, Result<Facts, io::ErrorKind>>>>,
    links: Arc<Mutex<HashMap<PathBuf, Result<PathBuf, io::ErrorKind>>>>,
}

impl Supplied {
    /// A plugin that passes: both files in `/plugins`.
    fn good() -> Self {
        let supplied = Self::default();
        supplied.set("/plugins", Kind::Folder, USER, 0o755);
        supplied.set(EXECUTABLE, Kind::File, USER, 0o755);
        supplied.set(METADATA, Kind::File, USER, 0o644);
        supplied
    }

    fn set(&self, path: &str, kind: Kind, owner: u32, mode: u32) {
        let facts = Facts { kind, owner, mode };
        self.facts.lock().unwrap().insert(path.into(), Ok(facts));
    }

    fn unreadable(&self, path: &str) {
        let error = Err(io::ErrorKind::PermissionDenied);
        self.facts.lock().unwrap().insert(path.into(), error);
    }

    fn link(&self, path: &str, target: Result<&str, io::ErrorKind>) {
        let target = target.map(PathBuf::from);
        self.links.lock().unwrap().insert(path.into(), target);
    }

    fn check(&self) -> Result<(), Refusal> {
        Check::unix(self.clone()).run(Path::new(EXECUTABLE), Path::new(METADATA))
    }
}

impl Source for Supplied {
    fn user(&self) -> u32 {
        USER
    }

    fn resolved(&self, path: &Path) -> io::Result<PathBuf> {
        match self.links.lock().unwrap().get(path) {
            Some(target) => target.clone().map_err(io::Error::from),
            None if self.facts.lock().unwrap().contains_key(path) => Ok(path.to_owned()),
            None => Err(io::ErrorKind::NotFound.into()),
        }
    }

    fn facts(&self, path: &Path) -> io::Result<Facts> {
        let known = self.facts.lock().unwrap().get(path).copied();
        known
            .unwrap_or(Err(io::ErrorKind::NotFound))
            .map_err(io::Error::from)
    }
}

const EXECUTABLE: &str = "/plugins/climon2-transport-x";
const METADATA: &str = "/plugins/climon2-transport-x.toml";

/// The two files with what a refusal names each as.
const FILES: [(&str, File); 2] = [(EXECUTABLE, File::Executable), (METADATA, File::Metadata)];

/// Each of the three parts with what a refusal names it as.
const PARTS: [(&str, Kind, Part); 3] = [
    (EXECUTABLE, Kind::File, Part::Executable),
    (METADATA, Kind::File, Part::Metadata),
    ("/plugins", Kind::Folder, Part::Folder),
];

/// PLG-03: files and a folder the user or root owns, which only their
/// owner may write, pass. Bits that let others read or run do not matter.
#[test]
fn plg_03_files_only_the_user_and_root_can_change_pass() {
    assert_eq!(Supplied::good().check(), Ok(()));
    for (path, kind, _) in PARTS {
        for owner in [USER, ROOT] {
            for mode in [0o755, 0o700, 0o100, 0o4755, 0o1755] {
                let supplied = Supplied::good();
                supplied.set(path, kind, owner, mode);
                assert_eq!(supplied.check(), Ok(()), "{path} {owner} {mode:o}");
            }
        }
    }
}

/// PLG-03: a file that is not there is missing, the executable first.
#[test]
fn plg_03_a_missing_file_is_missing() {
    for (path, file) in FILES {
        let supplied = Supplied::good();
        supplied.facts.lock().unwrap().remove(Path::new(path));
        assert_eq!(supplied.check(), Err(Refusal::Missing(file)), "{path}");
    }
    assert_eq!(
        Supplied::default().check(),
        Err(Refusal::Missing(File::Executable))
    );
}

/// PLG-03: a folder or anything else that is no regular file is refused,
/// and so is an executable nobody may run. The metadata file needs no
/// execute bit.
#[test]
fn plg_03_what_is_no_regular_executable_file_is_refused() {
    for (path, file) in FILES {
        for kind in [Kind::Folder, Kind::Other] {
            let supplied = Supplied::good();
            supplied.set(path, kind, USER, 0o755);
            assert_eq!(supplied.check(), Err(Refusal::NotRegular(file)), "{path}");
        }
    }
    for mode in [0o644, 0o600, 0o000] {
        let supplied = Supplied::good();
        supplied.set(EXECUTABLE, Kind::File, USER, mode);
        let refused = Err(Refusal::NotRegular(File::Executable));
        assert_eq!(supplied.check(), refused, "{mode:o}");
        supplied.set(EXECUTABLE, Kind::File, USER, 0o755);
        supplied.set(METADATA, Kind::File, USER, mode);
        assert_eq!(supplied.check(), Ok(()), "{mode:o}");
    }
    for mode in [0o700, 0o070, 0o001] {
        let supplied = Supplied::good();
        supplied.set(EXECUTABLE, Kind::File, ROOT, mode & !0o022);
        assert_eq!(supplied.check(), Ok(()), "{mode:o}");
    }
}

/// PLG-03: each file and their folder must be owned by the user or root.
#[test]
fn plg_03_a_part_owned_by_another_user_is_refused() {
    for (path, kind, part) in PARTS {
        let supplied = Supplied::good();
        supplied.set(path, kind, STRANGER, 0o755);
        let refused = Err(Refusal::Replaceable(part, How::OwnedByAnother));
        assert_eq!(supplied.check(), refused, "{path}");
    }
}

/// PLG-03: neither group nor others may write a file or the folder, each
/// bit alone and whoever of the user and root owns it.
#[test]
fn plg_03_a_part_group_or_others_may_write_is_refused() {
    for (path, kind, part) in PARTS {
        for owner in [USER, ROOT] {
            for mode in [0o775, 0o757, 0o777] {
                let supplied = Supplied::good();
                supplied.set(path, kind, owner, mode);
                let refused = Err(Refusal::Replaceable(part, How::Writable));
                assert_eq!(supplied.check(), refused, "{path} {mode:o}");
            }
        }
    }
}

/// A part with more than one fault is refused for its owner first, and a
/// plugin for its executable, then that file's folder, then its metadata
/// file.
#[test]
fn the_first_fault_in_order_is_the_one_named() {
    let supplied = Supplied::good();
    supplied.set(METADATA, Kind::File, STRANGER, 0o666);
    let metadata = Err(Refusal::Replaceable(Part::Metadata, How::OwnedByAnother));
    assert_eq!(supplied.check(), metadata);
    supplied.set("/plugins", Kind::Folder, USER, 0o777);
    assert_eq!(
        supplied.check(),
        Err(Refusal::Replaceable(Part::Folder, How::Writable))
    );
    supplied.set(EXECUTABLE, Kind::File, STRANGER, 0o777);
    let executable = Err(Refusal::Replaceable(Part::Executable, How::OwnedByAnother));
    assert_eq!(supplied.check(), executable);
    supplied.set(EXECUTABLE, Kind::Folder, STRANGER, 0o777);
    let irregular = Err(Refusal::NotRegular(File::Executable));
    assert_eq!(supplied.check(), irregular);
}

/// PLG-03: a symbolic link is resolved and its target is what is checked,
/// with the folder the target is in.
#[test]
fn plg_03_a_links_target_is_what_is_checked() {
    for (path, file) in FILES {
        let part = Part::from(file);
        let linked = || {
            let supplied = Supplied::good();
            // The check asks nothing of the link's own path but where it leads.
            supplied.unreadable(path);
            supplied.link(path, Ok("/opt/real"));
            supplied.set("/opt", Kind::Folder, ROOT, 0o755);
            supplied.set("/opt/real", Kind::File, USER, 0o755);
            supplied
        };
        assert_eq!(linked().check(), Ok(()), "{path}");

        let supplied = linked();
        supplied.set("/opt/real", Kind::File, USER, 0o775);
        assert_eq!(
            supplied.check(),
            Err(Refusal::Replaceable(part, How::Writable)),
            "{path}"
        );

        let supplied = linked();
        supplied.set("/opt/real", Kind::File, STRANGER, 0o755);
        let refused = Err(Refusal::Replaceable(part, How::OwnedByAnother));
        assert_eq!(supplied.check(), refused, "{path}");

        let supplied = linked();
        supplied.set("/opt/real", Kind::Folder, USER, 0o755);
        assert_eq!(supplied.check(), Err(Refusal::NotRegular(file)), "{path}");

        let supplied = linked();
        supplied.set("/opt", Kind::Folder, ROOT, 0o777);
        let refused = Err(Refusal::Replaceable(Part::Folder, How::Writable));
        assert_eq!(supplied.check(), refused, "{path}");

        let supplied = linked();
        supplied.set("/opt", Kind::Folder, STRANGER, 0o755);
        let refused = Err(Refusal::Replaceable(Part::Folder, How::OwnedByAnother));
        assert_eq!(supplied.check(), refused, "{path}");

        // The folder the link itself is in still counts.
        let supplied = linked();
        supplied.set("/plugins", Kind::Folder, USER, 0o775);
        let refused = Err(Refusal::Replaceable(Part::Folder, How::Writable));
        assert_eq!(supplied.check(), refused, "{path}");

        let supplied = linked();
        supplied.link(path, Err(io::ErrorKind::NotFound));
        assert_eq!(supplied.check(), Err(Refusal::Missing(file)), "{path}");
    }
}

/// What cannot be examined is refused, never passed: a path that does not
/// resolve for any reason but being absent, and a file or a folder whose
/// facts cannot be read.
#[test]
fn what_cannot_be_examined_is_refused() {
    for (path, _) in FILES {
        let supplied = Supplied::good();
        supplied.link(path, Err(io::ErrorKind::PermissionDenied));
        assert_eq!(supplied.check(), Err(UNREADABLE), "{path}");
    }
    for (path, _, _) in PARTS {
        let supplied = Supplied::good();
        supplied.unreadable(path);
        assert_eq!(supplied.check(), Err(UNREADABLE), "{path}");
    }
    let supplied = Supplied::good();
    supplied.link(EXECUTABLE, Ok("/gone/real"));
    assert_eq!(supplied.check(), Err(UNREADABLE));
    supplied.set("/gone/real", Kind::File, USER, 0o755);
    assert_eq!(supplied.check(), Err(UNREADABLE));
}

/// Nothing is remembered: a check sees what changed since the last one.
#[test]
fn plg_03_every_check_reads_the_facts_afresh() {
    let supplied = Supplied::good();
    let check = Check::unix(supplied.clone());
    let run = || check.run(Path::new(EXECUTABLE), Path::new(METADATA));
    assert_eq!(run(), Ok(()));
    supplied.set(EXECUTABLE, Kind::File, USER, 0o777);
    assert_eq!(
        run(),
        Err(Refusal::Replaceable(Part::Executable, How::Writable))
    );
    supplied.set(EXECUTABLE, Kind::File, USER, 0o755);
    assert_eq!(run(), Ok(()));
}

/// On every platform, the real check finds a plugin with no executable
/// missing, and changes nothing.
#[test]
fn a_real_plugin_with_no_executable_is_missing() {
    let folder = tempfile::tempdir().unwrap();
    let executable = folder.path().join("climon2-transport-x");
    let metadata = folder.path().join("climon2-transport-x.toml");
    let check = Check::real().run(&executable, &metadata);
    assert_eq!(check, Err(Refusal::Missing(File::Executable)));
    assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 0);
}
