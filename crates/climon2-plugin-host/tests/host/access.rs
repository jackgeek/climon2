//! WPLG-02 and WPLG-01's list (Host): the Windows form of the check before
//! every start, over file facts the test supplies, on every platform. Each
//! refusal is `Not loaded` with a sentence that names the path and the
//! account. The platform package's tests make the cases on real files.
use crate::support::{executable, install, name};
use climon2_core::layout::HomeLayout;
use climon2_platform::plugin_file::{AccessFacts, AccessSource, Grant, Kind, Sid};
use climon2_plugin_host::{Check, Found, NeverRun, NotLoaded, Places, Role};
use std::{
    collections::HashMap,
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

const ME: &str = "S-1-5-21-1-2-3-1001";
const USERS: &str = "S-1-5-32-545";
const ADMINISTRATORS: &str = "S-1-5-32-544";
/// The rights Windows calls "Full control" and "Read & execute".
const FULL: u32 = 0x001F_01FF;
const READ_AND_EXECUTE: u32 = 0x0012_00A9;

/// How a test changes the facts of a path.
type Change = fn(&mut AccessFacts);

/// The facts a test supplies. A path it says nothing of is what the file
/// system holds there, with a profile's owner and access list.
#[derive(Clone, Debug, Default)]
struct Supplied(Arc<Mutex<HashMap<PathBuf, Change>>>);

impl AccessSource for Supplied {
    fn user(&self) -> io::Result<Sid> {
        Ok(Sid(ME.to_owned()))
    }

    fn facts(&self, path: &Path) -> io::Result<AccessFacts> {
        let kind = if fs::metadata(path)?.is_dir() {
            Kind::Folder
        } else {
            Kind::File
        };
        let mut facts = AccessFacts {
            kind,
            link: false,
            owner: Sid(ME.to_owned()),
            grants: Some(vec![
                grant(ME, FULL),
                grant(ADMINISTRATORS, FULL),
                grant(USERS, READ_AND_EXECUTE),
            ]),
        };
        if let Some(change) = self.0.lock().unwrap().get(path) {
            change(&mut facts);
        }
        Ok(facts)
    }

    fn name(&self, account: &Sid) -> String {
        assert_eq!(account.0, USERS);
        // A name is shown as text, whatever is in it.
        "BUILTIN\\Us\u{202e}er\u{1b}s".to_owned()
    }
}

fn grant(account: &str, rights: u32) -> Grant {
    let account = Sid(account.to_owned());
    Grant { account, rights }
}

/// An empty version folder and a home whose `plugins` folder is empty.
struct Setup {
    _root: tempfile::TempDir,
    plugins: PathBuf,
    places: Places,
    facts: Supplied,
}

impl Setup {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let home = HomeLayout::at(root.path()).unwrap();
        let plugins = home.plugins();
        fs::create_dir(&plugins).unwrap();
        let facts = Supplied::default();
        let places = Places::new(&root.path().join("version"), &home);
        Self {
            _root: root,
            plugins,
            places: places.checked_by(Check::windows(facts.clone())),
            facts,
        }
    }

    /// What a start of `x` says, and that a list says the same.
    fn load(&self) -> Result<(), NotLoaded> {
        let loaded = self.places.load(&name("x"), Role::Web);
        if let Ok(files) = &loaded {
            assert_eq!(files, &self.places.files(&name("x")));
        }
        let loaded = loaded.map(|_| ());
        let listed = self.places.list().unwrap();
        let listed = listed.into_iter().find_map(|row| match row.found {
            Found::Plugin { name, loaded, .. } if name.as_str() == "x" => Some(loaded),
            _ => None,
        });
        assert_eq!(listed.unwrap().map(|_| ()), loaded);
        loaded
    }
}

#[test]
fn wplg_02_each_part_another_account_could_change_is_named_with_the_account() {
    let faults: [(Change, &str); 4] = [
        (
            |facts| facts.link = true,
            "is a link or an online-only file: put the file or folder itself there",
        ),
        (
            |facts| facts.grants = None,
            "has no access list, so any account can change it",
        ),
        (
            |facts| facts.owner = Sid(USERS.to_owned()),
            "is owned by BUILTIN\\Users: its owner must be you or Administrators",
        ),
        (
            |facts| facts.grants = Some(vec![grant(USERS, FULL)]),
            "can be changed by BUILTIN\\Users: only you and Administrators may change it",
        ),
    ];
    let setup = Setup::new();
    install(&setup.plugins, "x", b"web = true");
    let files = setup.places.files(&name("x"));
    for path in [&files.executable, &files.metadata, &setup.plugins] {
        for (change, why) in faults {
            setup.facts.0.lock().unwrap().insert(path.clone(), change);
            let sentence = setup.load().unwrap_err().to_string();
            assert_eq!(sentence, format!("{} {why}", path.display()));
        }
        // The check runs again before every start.
        setup.facts.0.lock().unwrap().remove(path);
        assert_eq!(setup.load(), Ok(()));
    }
}

/// WPLG-01: a file is listed by its name in lower case, and only when that
/// is a plugin's.
#[test]
fn wplg_01_a_list_reads_a_files_name_in_lower_case() {
    let setup = Setup::new();
    let strays = [
        "foo.cmd",
        "foo.bat",
        "foo.com",
        "foo.ps1",
        "foo.py",
        "K\u{212a}",
    ];
    for file in ["Foo", "SSH"].into_iter().chain(strays) {
        let file = executable(file).replace("climon2-transport", "Climon2-Transport");
        fs::write(setup.plugins.join(file), "never run").unwrap();
    }
    fs::write(setup.plugins.join("CLIMON2-TRANSPORT-BAR.TOML"), "").unwrap();
    let listed = setup.places.list().unwrap();
    let mut plugins = Vec::new();
    let mut never = Vec::new();
    for row in listed.into_iter().skip(4) {
        match row.found {
            Found::Plugin { name, .. } => plugins.push(name.to_string()),
            Found::NeverRun(why) => never.push(why),
        }
    }
    assert_eq!(plugins, ["bar", "foo"]);
    let mut expected = vec![NeverRun::Reserved(name("ssh"))];
    expected.extend(strays.map(|_| NeverRun::Misnamed));
    assert_eq!(never, expected);
}
