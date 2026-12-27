//! The plugin file check seam (#2389): PLG-03's cases over supplied file
//! facts, which every platform runs, and what a check of real files
//! promises everywhere. `plugin_file_unix.rs` and `plugin_file_windows.rs`
//! hold what real files are to each platform.
use climon2_platform::plugin_file::{
    AccessFacts, AccessSource, Check, Checked, Exposed, Exposure, Facts, File, Grant, How, Kind,
    Part, Refusal, Sid, Source, Unchecked,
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
        self.checked().map(|_| ())
    }

    /// The check's whole answer: the paths it resolved the two files to.
    fn checked(&self) -> Result<Checked, Refusal> {
        Check::unix(self.clone()).run(Path::new(EXECUTABLE), Path::new(METADATA))
    }

    fn linked(&self, path: &Path) -> Option<Result<PathBuf, io::ErrorKind>> {
        self.links.lock().unwrap().get(path).cloned()
    }
}

/// How many links the stand-in file system itself follows: more than the
/// check does.
const FOLLOWED: usize = 64;

impl Source for Supplied {
    fn user(&self) -> u32 {
        USER
    }

    fn resolved(&self, path: &Path) -> io::Result<PathBuf> {
        let mut end = path.to_owned();
        for _ in 0..FOLLOWED {
            match self.linked(&end) {
                Some(target) => end = target?,
                None => break,
            }
        }
        if end != path || self.facts.lock().unwrap().contains_key(path) {
            Ok(end)
        } else {
            Err(io::ErrorKind::NotFound.into())
        }
    }

    fn link(&self, path: &Path) -> io::Result<Option<PathBuf>> {
        Ok(self.linked(path).transpose()?)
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
                // Root's own program must be one its user may run.
                let mode = if path == EXECUTABLE && owner == ROOT {
                    mode | 0o001
                } else {
                    mode
                };
                let supplied = Supplied::good();
                supplied.set(path, kind, owner, mode);
                assert_eq!(supplied.check(), Ok(()), "{path} {owner} {mode:o}");
            }
        }
    }
}

/// The check that passes gives the two paths it examined: each name as
/// it is, or what a link at that name resolves to.
#[test]
fn a_check_gives_the_paths_it_resolved() {
    let supplied = Supplied::good();
    let named = Checked {
        executable: EXECUTABLE.into(),
        metadata: METADATA.into(),
    };
    assert_eq!(supplied.checked(), Ok(named));

    supplied.set("/opt", Kind::Folder, ROOT, 0o755);
    supplied.set("/opt/real", Kind::File, USER, 0o755);
    supplied.set("/opt/real.toml", Kind::File, USER, 0o644);
    supplied.link(EXECUTABLE, Ok("/opt/middle"));
    supplied.link("/opt/middle", Ok("/opt/real"));
    supplied.link(METADATA, Ok("/opt/real.toml"));
    let resolved = Checked {
        executable: "/opt/real".into(),
        metadata: "/opt/real.toml".into(),
    };
    assert_eq!(supplied.checked(), Ok(resolved));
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
}

/// A source that says the host runs as root.
#[derive(Debug)]
struct AsRoot(Supplied);

impl Source for AsRoot {
    fn user(&self) -> u32 {
        ROOT
    }

    fn resolved(&self, path: &Path) -> io::Result<PathBuf> {
        self.0.resolved(path)
    }

    fn link(&self, path: &Path) -> io::Result<Option<PathBuf>> {
        Source::link(&self.0, path)
    }

    fn facts(&self, path: &Path) -> io::Result<Facts> {
        self.0.facts(path)
    }
}

/// The execute permission that counts is the one of the user who will
/// run the program: the owner's bit on the user's own file, the group's
/// or the others' on a file of root's, and any of the three for root.
#[test]
fn plg_03_the_executable_is_one_its_user_may_run() {
    let refused = Err(Refusal::NotRegular(File::Executable));
    for (owner, mode, runs) in [
        (USER, 0o100, true),
        (USER, 0o700, true),
        (USER, 0o611, false),
        (USER, 0o655, false),
        (ROOT, 0o700, false),
        (ROOT, 0o744, false),
        (ROOT, 0o710, true),
        (ROOT, 0o701, true),
        (ROOT, 0o755, true),
    ] {
        let supplied = Supplied::good();
        supplied.set(EXECUTABLE, Kind::File, owner, mode);
        let expected = if runs { Ok(()) } else { refused.clone() };
        assert_eq!(supplied.check(), expected, "{owner} {mode:o}");
    }
    for (owner, mode, runs) in [
        (ROOT, 0o100, true),
        (ROOT, 0o010, true),
        (ROOT, 0o001, true),
        (ROOT, 0o644, false),
    ] {
        let supplied = Supplied::good();
        supplied.set(EXECUTABLE, Kind::File, owner, mode);
        supplied.set("/plugins", Kind::Folder, ROOT, 0o755);
        supplied.set(METADATA, Kind::File, ROOT, 0o644);
        let check = Check::unix(AsRoot(supplied));
        let checked = check.run(Path::new(EXECUTABLE), Path::new(METADATA));
        let expected = if runs { Ok(()) } else { refused.clone() };
        assert_eq!(checked.map(|_| ()), expected, "root: {owner} {mode:o}");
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

/// PLG-03: a link may lead to another link. The folder of every link on
/// the way must be owned and kept as the plugin's own folder is, and the
/// first that is not is the one named.
#[test]
fn plg_03_the_folder_of_every_link_on_the_way_is_checked() {
    for (path, _) in FILES {
        let chained = || {
            let supplied = Supplied::good();
            supplied.link(path, Ok("/first/link"));
            supplied.link("/first/link", Ok("/second/link"));
            supplied.link("/second/link", Ok("/opt/real"));
            for folder in ["/first", "/second", "/opt"] {
                supplied.set(folder, Kind::Folder, ROOT, 0o755);
            }
            supplied.set("/opt/real", Kind::File, USER, 0o755);
            supplied
        };
        assert_eq!(chained().check(), Ok(()), "{path}");
        for folder in ["/first", "/second", "/opt"] {
            let supplied = chained();
            supplied.set(folder, Kind::Folder, ROOT, 0o757);
            let refused = Err(Refusal::Replaceable(Part::Folder, How::Writable));
            assert_eq!(supplied.check(), refused, "{path} {folder}");

            let supplied = chained();
            supplied.set(folder, Kind::Folder, STRANGER, 0o755);
            let refused = Err(Refusal::Replaceable(Part::Folder, How::OwnedByAnother));
            assert_eq!(supplied.check(), refused, "{path} {folder}");

            let supplied = chained();
            supplied.unreadable(folder);
            assert_eq!(supplied.check(), Err(UNREADABLE), "{path} {folder}");
        }
        // The first folder at fault on the way is the one named.
        let supplied = chained();
        supplied.set("/first", Kind::Folder, STRANGER, 0o755);
        supplied.set("/second", Kind::Folder, ROOT, 0o777);
        let refused = Err(Refusal::Replaceable(Part::Folder, How::OwnedByAnother));
        assert_eq!(supplied.check(), refused, "{path}");
    }
}

/// A chain of 40 links is followed to its end, and a longer one is
/// refused: links that do not end are never passed.
#[test]
fn links_that_do_not_end_are_refused() {
    let chain = |links: usize| {
        let supplied = Supplied::good();
        supplied.set("/chain", Kind::Folder, USER, 0o755);
        supplied.link(EXECUTABLE, Ok("/chain/1"));
        for link in 1..links {
            let next = format!("/chain/{}", link + 1);
            supplied.link(&format!("/chain/{link}"), Ok(&next));
        }
        supplied.set(&format!("/chain/{links}"), Kind::File, USER, 0o755);
        supplied
    };
    for links in [1, 2, 39, 40] {
        let end = PathBuf::from(format!("/chain/{links}"));
        let checked = chain(links).checked().map(|checked| checked.executable);
        assert_eq!(checked, Ok(end), "{links}");
    }
    for links in [41, 42, 63] {
        assert_eq!(chain(links).check(), Err(UNREADABLE), "{links}");
    }
    let supplied = Supplied::good();
    supplied.link(EXECUTABLE, Ok("/plugins/other"));
    supplied.link("/plugins/other", Ok(EXECUTABLE));
    assert_eq!(supplied.check(), Err(UNREADABLE));
}

/// A link that cannot be read on the way is refused, and one whose
/// target is not there is missing.
#[test]
fn a_link_on_the_way_that_cannot_be_followed_is_refused() {
    for (path, file) in FILES {
        let supplied = Supplied::good();
        supplied.set("/opt", Kind::Folder, ROOT, 0o755);
        supplied.set("/opt/real", Kind::File, USER, 0o755);
        supplied.link(path, Ok("/opt/middle"));
        supplied.link("/opt/middle", Err(io::ErrorKind::PermissionDenied));
        assert_eq!(supplied.check(), Err(UNREADABLE), "{path}");
        supplied.link("/opt/middle", Err(io::ErrorKind::NotFound));
        assert_eq!(supplied.check(), Err(Refusal::Missing(file)), "{path}");
        supplied.link("/opt/middle", Ok("/opt/real"));
        assert_eq!(supplied.check(), Ok(()), "{path}");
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
    let run = || {
        let checked = check.run(Path::new(EXECUTABLE), Path::new(METADATA));
        checked.map(|_| ())
    };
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

const SYSTEM: &str = "S-1-5-18";
const ADMINISTRATORS: &str = "S-1-5-32-544";
const TRUSTED_INSTALLER: &str = "S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464";
const ME: &str = "S-1-5-21-1-2-3-1001";
const NEIGHBOUR: &str = "S-1-5-21-1-2-3-1002";
const USERS: &str = "S-1-5-32-545";
const OWNER_RIGHTS: &str = "S-1-3-4";

/// Every right a file has.
const FULL: u32 = 0x001F_01FF;
/// What Windows calls "Read & execute".
const READ_AND_EXECUTE: u32 = 0x0012_00A9;

/// What a test says is at each path on Windows. A path it never named is
/// not there.
#[derive(Clone, Debug)]
struct SuppliedAccess {
    user: Result<&'static str, io::ErrorKind>,
    facts: Arc<Mutex<HashMap<PathBuf, Result<AccessFacts, io::ErrorKind>>>>,
}

impl SuppliedAccess {
    /// A plugin as a user's own profile holds one.
    fn good() -> Self {
        let supplied = Self {
            user: Ok(ME),
            facts: Arc::default(),
        };
        for (path, kind, _) in PARTS {
            let grants = [SYSTEM, ADMINISTRATORS, ME].map(|account| (account, FULL));
            let facts = AccessFacts {
                kind,
                link: false,
                owner: Sid(ME.to_owned()),
                grants: Some(granted(&grants)),
            };
            supplied
                .facts
                .lock()
                .unwrap()
                .insert(path.into(), Ok(facts));
        }
        supplied
    }

    /// The same, with what `change` makes of the facts of `path`.
    fn with(path: &str, change: impl FnOnce(&mut AccessFacts)) -> Self {
        let supplied = Self::good();
        supplied.change(path, change);
        supplied
    }

    fn change(&self, path: &str, change: impl FnOnce(&mut AccessFacts)) {
        let mut facts = self.facts.lock().unwrap();
        change(facts.get_mut(Path::new(path)).unwrap().as_mut().unwrap());
    }

    fn fails(path: &str, error: io::ErrorKind) -> Self {
        let supplied = Self::good();
        supplied
            .facts
            .lock()
            .unwrap()
            .insert(path.into(), Err(error));
        supplied
    }

    fn check(&self) -> Result<(), Refusal> {
        let check = Check::windows(self.clone());
        let checked = check.run(Path::new(EXECUTABLE), Path::new(METADATA));
        checked.map(|_| ())
    }
}

impl AccessSource for SuppliedAccess {
    fn user(&self) -> io::Result<Sid> {
        Ok(Sid(self.user?.to_owned()))
    }

    fn facts(&self, path: &Path) -> io::Result<AccessFacts> {
        let known = self.facts.lock().unwrap().get(path).cloned();
        Ok(known.unwrap_or(Err(io::ErrorKind::NotFound))?)
    }

    fn name(&self, account: &Sid) -> String {
        format!("the name of {account}")
    }
}

fn granted(grants: &[(&str, u32)]) -> Vec<Grant> {
    let grant = |&(account, rights): &(&str, u32)| Grant {
        account: Sid(account.to_owned()),
        rights,
    };
    grants.iter().map(grant).collect()
}

fn exposed(path: &str, how: Exposure) -> Result<(), Refusal> {
    let path = path.into();
    Err(Refusal::Exposed(Exposed { path, how }))
}

fn named(account: &str) -> String {
    format!("the name of {account}")
}

/// WPLG-02: a plugin in its user's profile passes, and the check gives the
/// two paths as they are: there is no link to resolve.
#[test]
fn wplg_02_a_plugin_only_the_user_and_windows_can_change_passes() {
    let checked =
        Check::windows(SuppliedAccess::good()).run(Path::new(EXECUTABLE), Path::new(METADATA));
    let named = Checked {
        executable: EXECUTABLE.into(),
        metadata: METADATA.into(),
    };
    assert_eq!(checked, Ok(named));
}

/// WPLG-02: each of the four accepted owners passes, and any other fails.
#[test]
fn wplg_02_only_the_four_accounts_may_own_a_part() {
    for (path, _, _) in PARTS {
        for owner in [ME, ADMINISTRATORS, SYSTEM, TRUSTED_INSTALLER] {
            let supplied = SuppliedAccess::with(path, |facts| facts.owner = Sid(owner.into()));
            assert_eq!(supplied.check(), Ok(()), "{path} {owner}");
        }
        for owner in [NEIGHBOUR, USERS, "S-1-1-0", "S-1-5-32-5440", "S-1-5-1"] {
            let supplied = SuppliedAccess::with(path, |facts| facts.owner = Sid(owner.into()));
            let refused = exposed(path, Exposure::OwnedBy(named(owner)));
            assert_eq!(supplied.check(), refused, "{path}");
        }
    }
}

/// WPLG-02: nobody but the four may do more than read and execute: each
/// other right alone is refused, for the first account that has one.
#[test]
fn wplg_02_anyone_else_may_only_read_and_execute() {
    let grant = |path, grants: &[(&str, u32)]| {
        SuppliedAccess::with(path, |facts| facts.grants = Some(granted(grants))).check()
    };
    for (path, _, _) in PARTS {
        assert_eq!(grant(path, &[]), Ok(()), "{path}");
        let four = [ME, ADMINISTRATORS, SYSTEM, TRUSTED_INSTALLER];
        assert_eq!(grant(path, &four.map(|it| (it, u32::MAX))), Ok(()));
        for right in (0..u32::BITS).map(|bit| 1 << bit) {
            // The two generic rights stand for reading and for executing.
            let reads = [0x8000_0000, 0x2000_0000].contains(&right);
            let expected = if reads || READ_AND_EXECUTE & right != 0 {
                Ok(())
            } else {
                exposed(path, Exposure::ChangeableBy(named(USERS)))
            };
            assert_eq!(grant(path, &[(USERS, right)]), expected, "{right:#x}");
        }
        let several = [
            (ME, FULL),
            (USERS, READ_AND_EXECUTE),
            (NEIGHBOUR, 2),
            (USERS, FULL),
        ];
        let first = exposed(path, Exposure::ChangeableBy(named(NEIGHBOUR)));
        assert_eq!(grant(path, &several), first);
    }
}

/// WPLG-02: an entry for "OWNER RIGHTS" is for the owner, who is checked as
/// one: it adds nobody, whoever the owner is, and it owns nothing itself.
/// "CREATOR OWNER" beside it in Windows's list of accounts is not the same.
#[test]
fn wplg_02_an_entry_for_the_owners_rights_is_the_owners() {
    for (path, _, _) in PARTS {
        let owned = |owner: &str, account| {
            let supplied = SuppliedAccess::with(path, |facts| {
                facts.owner = Sid(owner.to_owned());
                facts.grants = Some(granted(&[(account, FULL)]));
            });
            supplied.check()
        };
        assert_eq!(owned(ME, OWNER_RIGHTS), Ok(()), "{path}");
        for owner in [NEIGHBOUR, OWNER_RIGHTS] {
            let refused = exposed(path, Exposure::OwnedBy(named(owner)));
            assert_eq!(owned(owner, OWNER_RIGHTS), refused, "{path}");
        }
        let creator = "S-1-3-0";
        let refused = exposed(path, Exposure::ChangeableBy(named(creator)));
        assert_eq!(owned(ME, creator), refused, "{path}");
    }
}

/// WPLG-02: no access list, as on a volume that keeps none, is refused, and
/// said before the owner such a volume makes up.
#[test]
fn wplg_02_a_part_with_no_access_list_is_refused() {
    for (path, _, _) in PARTS {
        let supplied = SuppliedAccess::with(path, |facts| {
            facts.grants = None;
            facts.owner = Sid("S-1-1-0".to_owned());
        });
        assert_eq!(supplied.check(), exposed(path, Exposure::NoAccessList));
    }
}

/// WPLG-02: a link of any kind is refused as one, whatever else it is.
#[test]
fn wplg_02_a_part_that_is_a_link_is_refused() {
    for (path, _, _) in PARTS {
        for kind in [Kind::File, Kind::Folder, Kind::Other] {
            let supplied = SuppliedAccess::with(path, |facts| {
                facts.link = true;
                facts.kind = kind;
                facts.grants = None;
            });
            assert_eq!(supplied.check(), exposed(path, Exposure::Link));
        }
    }
}

/// WPLG-02: a file that is not there is missing, anything but a file in its
/// place is not regular, and what cannot be examined is never passed.
#[test]
fn wplg_02_what_is_no_file_or_cannot_be_examined_is_refused() {
    for (path, file) in FILES {
        let missing = SuppliedAccess::fails(path, io::ErrorKind::NotFound);
        assert_eq!(missing.check(), Err(Refusal::Missing(file)), "{path}");
        for kind in [Kind::Folder, Kind::Other] {
            let supplied = SuppliedAccess::with(path, |facts| {
                facts.kind = kind;
                facts.grants = None;
            });
            assert_eq!(supplied.check(), Err(Refusal::NotRegular(file)), "{path}");
        }
    }
    for (path, _, _) in PARTS {
        let unreadable = SuppliedAccess::fails(path, io::ErrorKind::PermissionDenied);
        assert_eq!(unreadable.check(), Err(UNREADABLE), "{path}");
    }
    let gone = SuppliedAccess::fails("/plugins", io::ErrorKind::NotFound);
    assert_eq!(gone.check(), Err(UNREADABLE));
    let nobody = SuppliedAccess {
        user: Err(io::ErrorKind::PermissionDenied),
        ..SuppliedAccess::good()
    };
    assert_eq!(nobody.check(), Err(UNREADABLE));
    // A file in no folder at all.
    let rootless = SuppliedAccess::good();
    let file = rootless.facts.lock().unwrap()[Path::new(EXECUTABLE)].clone();
    rootless.facts.lock().unwrap().insert("/".into(), file);
    let rootless = Check::windows(rootless).run(Path::new("/"), Path::new(METADATA));
    assert_eq!(rootless, Err(UNREADABLE));
}

/// The executable's faults come before its folder's, and those before the
/// metadata file's. Nothing is remembered between two checks.
#[test]
fn wplg_02_the_first_fault_in_order_is_the_one_named_and_facts_are_read_afresh() {
    let supplied = SuppliedAccess::good();
    let check = Check::windows(supplied.clone());
    let run = || {
        let checked = check.run(Path::new(EXECUTABLE), Path::new(METADATA));
        checked.map(|_| ())
    };
    assert_eq!(run(), Ok(()));
    for path in [METADATA, "/plugins", EXECUTABLE] {
        supplied.change(path, |facts| facts.owner = Sid(NEIGHBOUR.to_owned()));
        let refused = exposed(path, Exposure::OwnedBy(named(NEIGHBOUR)));
        assert_eq!(run(), refused);
    }
    for (path, _, _) in PARTS {
        supplied.change(path, |facts| facts.owner = Sid(ME.to_owned()));
    }
    assert_eq!(run(), Ok(()));
}

/// WPLG-01: Windows ignores the case of a file's name, so a listed file is
/// looked up in lower case there. No other character turns into a letter.
#[test]
fn wplg_01_only_windows_ignores_the_case_of_a_file_name() {
    let mixed = "Climon2-Transport-FOO.Exe";
    let windows = Check::windows(SuppliedAccess::good());
    assert_eq!(windows.looked_up_as(mixed), "climon2-transport-foo.exe");
    assert_eq!(windows.looked_up_as("\u{212a}\u{130}É"), "\u{212a}\u{130}É");
    assert_eq!(Check::unix(Supplied::good()).looked_up_as(mixed), mixed);
}
