//! The blanket check "the user's alone" for what a web monitor keeps (spec
//! #1300, "owner-only files"; WREV-07, WCMD-07; THR-15): every file and
//! folder is its user's, and nobody else has any permission on it.
//!
//! The harness lists what is there, so a file that the web monitor comes
//! to keep later is checked without a test naming it:
//!
//! - everything in the home's `web` folder, and the folder;
//! - everything in the folder that holds the command socket, and the
//!   folder;
//! - each log of a web monitor in the home's `logs` folder, and the
//!   folders it is in.
//!
//! It makes the check each time it signals the web monitor and when it
//! ends one that its test left running. `web-preferences.toml` is not in
//! it: the user may write that file by hand, and WREV-07 shows how the web
//! monitor writes it.
//!
//! On macOS and Linux it reads each one's owner and permissions. On Windows
//! it reads each one's descriptor, which has to be the private one
//! (ADR 0013). The command socket has the access list that its folder gives
//! it, the user's alone. Its owner is not judged: the system names one for
//! an administrator's program that need not be the user.
//!
//! **What it does not show.** That another user gets nothing rests on the
//! permissions seen here and on the operating system holding to them. On
//! Windows WREV-07-W and WCMD-07-W also try as a second account; on macOS
//! and Linux no test can be a second user.
#[cfg(windows)]
use crate::blanket::descriptor;
#[cfg(unix)]
use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

/// What one name is.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Kind {
    File,
    Folder,
    Socket,
    /// A link, a pipe or a device: nothing a web monitor keeps.
    Other,
}

/// One file, folder or socket that a web monitor keeps.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Kept {
    pub path: PathBuf,
    pub kind: Kind,
    /// Its permission bits, the set-ID and sticky bits among them.
    #[cfg(unix)]
    pub mode: u32,
    /// The user that owns it.
    #[cfg(unix)]
    pub owner: u32,
    /// Its owner and access list, as SDDL has them.
    #[cfg(windows)]
    pub descriptor: String,
}

/// What `metadata` says one name is.
#[cfg(unix)]
fn kind_of(metadata: &fs::Metadata) -> Kind {
    let kind = metadata.file_type();
    if kind.is_file() {
        Kind::File
    } else if kind.is_dir() {
        Kind::Folder
    } else if kind.is_socket() {
        Kind::Socket
    } else {
        Kind::Other
    }
}

/// What `metadata` says one name is. Windows has a socket as a file with a
/// reparse point, which is no link.
#[cfg(windows)]
fn kind_of(metadata: &fs::Metadata) -> Kind {
    use std::os::windows::fs::MetadataExt as _;
    use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
    let reparse = metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0;
    let kind = metadata.file_type();
    match (reparse, kind.is_dir(), kind.is_file()) {
        (false, true, _) => Kind::Folder,
        (false, _, true) => Kind::File,
        (true, false, true) => Kind::Socket,
        _ => Kind::Other,
    }
}

impl Kept {
    /// What is at `path`, itself and not what a link there names. None
    /// when nothing is: a file that is being replaced has a name for a
    /// moment only.
    ///
    /// # Panics
    ///
    /// When what is there cannot be looked at.
    #[must_use]
    pub fn at(path: &Path) -> Option<Self> {
        let metadata = match fs::symlink_metadata(path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return None,
            Err(error) => panic!("look at {}: {error}", path.display()),
        };
        #[cfg(windows)]
        let descriptor = match descriptor::found(path) {
            Ok(descriptor) => descriptor,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return None,
            Err(error) => panic!("read the descriptor of {}: {error}", path.display()),
        };
        Some(Self {
            path: path.to_owned(),
            kind: kind_of(&metadata),
            #[cfg(unix)]
            mode: metadata.mode() & 0o7777,
            #[cfg(unix)]
            owner: metadata.uid(),
            #[cfg(windows)]
            descriptor,
        })
    }

    /// Why this is not the test's user's alone, in words. None when it is:
    /// a file or a folder with the private descriptor, or a socket with the
    /// access list of its private folder.
    #[cfg(windows)]
    #[must_use]
    pub fn exposed(&self) -> Option<String> {
        let place = self.path.display();
        let kind = match self.kind {
            Kind::File => descriptor::Kind::File,
            Kind::Folder => descriptor::Kind::Folder,
            Kind::Socket => return self.socket_exposed(),
            Kind::Other => {
                return Some(format!(
                    "{place} is not a file, a folder or a socket of its own"
                ));
            }
        };
        let private = descriptor::private(kind).expect("the private descriptor");
        (self.descriptor != private).then(|| {
            let found = &self.descriptor;
            format!("{place} has the descriptor {found}, and the private one is {private}")
        })
    }

    /// As [`Kept::exposed`], for a socket.
    #[cfg(windows)]
    fn socket_exposed(&self) -> Option<String> {
        let found = descriptor::access_list(&self.descriptor);
        let inherited = descriptor::inherited().expect("the access list of a private folder");
        (found != inherited).then(|| {
            format!(
                "{} has the access list {found}, and its private folder gives {inherited}",
                self.path.display()
            )
        })
    }

    /// Why this is not `user`'s alone, in words. None when it is: a file,
    /// a folder or a socket that `user` owns, on which the group and
    /// everyone else have no permission.
    #[cfg(unix)]
    #[must_use]
    pub fn exposed_to_others_than(&self, user: u32) -> Option<String> {
        let place = self.path.display();
        if self.kind == Kind::Other {
            return Some(format!(
                "{place} is not a file, a folder or a socket of its own"
            ));
        }
        if self.owner != user {
            return Some(format!("{place} is owned by user {}", self.owner));
        }
        if self.mode & 0o077 != 0 {
            return Some(format!(
                "{place} has mode {:o}, which lets others than its user in",
                self.mode
            ));
        }
        None
    }
}

/// What is at `path` and, when that is a folder, everything in it at any
/// depth, in order. Nothing when nothing is there.
fn tree(path: &Path) -> Vec<Kept> {
    let Some(top) = Kept::at(path) else {
        return Vec::new();
    };
    let inside = if top.kind == Kind::Folder {
        let entries =
            fs::read_dir(path).unwrap_or_else(|error| panic!("list {}: {error}", path.display()));
        let mut names: Vec<PathBuf> = entries
            .map(|entry| entry.expect("a directory entry").path())
            .collect();
        names.sort();
        names.iter().flat_map(|name| tree(name)).collect()
    } else {
        Vec::new()
    };
    [vec![top], inside].concat()
}

/// Whether `path` is named as a log of a web monitor is.
fn is_web_log(path: &Path) -> bool {
    let name = path.file_name().and_then(|name| name.to_str());
    name.is_some_and(|name| name.starts_with("web-"))
}

/// The logs of web monitors under the home's `logs` folder `logs`, and
/// each folder that holds one.
fn web_logs(logs: &Path) -> Vec<Kept> {
    let all = tree(logs);
    let logs: Vec<&Kept> = all
        .iter()
        .filter(|kept| kept.kind != Kind::Folder && is_web_log(&kept.path))
        .collect();
    let holds = |folder: &Kept| logs.iter().any(|log| log.path.starts_with(&folder.path));
    all.iter()
        .filter(|kept| logs.contains(kept) || (kept.kind == Kind::Folder && holds(kept)))
        .cloned()
        .collect()
}

/// Everything that the web monitor of the climon2 home `home` keeps, found
/// by listing: its `web` folder, the folder of its command socket `socket`
/// and its logs, each with all that is in it. See the module's page.
#[must_use]
pub fn kept(home: &Path, socket: &Path) -> Vec<Kept> {
    let runtime = socket.parent().map(tree).unwrap_or_default();
    [
        tree(&home.join("web")),
        runtime,
        web_logs(&home.join("logs")),
    ]
    .concat()
}

/// Why each of `kept` that is not the test's user's alone is not.
pub(super) fn exposed_to_others(kept: &[Kept]) -> Vec<String> {
    #[cfg(unix)]
    return exposed(kept, nix::unistd::geteuid().as_raw());
    #[cfg(windows)]
    kept.iter().filter_map(Kept::exposed).collect()
}

/// Why each of `kept` that is not `user`'s alone is not.
#[cfg(unix)]
#[must_use]
pub fn exposed(kept: &[Kept], user: u32) -> Vec<String> {
    kept.iter()
        .filter_map(|kept| kept.exposed_to_others_than(user))
        .collect()
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::{
        fs::{PermissionsExt, symlink},
        net::UnixListener,
    };

    /// A file or a folder at `path` with `mode`.
    fn made(path: &Path, mode: u32) {
        if path.extension().is_some() {
            fs::write(path, "").unwrap();
        } else {
            fs::create_dir(path).unwrap();
        }
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    }

    /// A home with a `web` folder, a runtime folder with a socket beside
    /// it, and logs of a web monitor and of a session, all the user's
    /// alone but the session's log.
    fn home() -> (tempfile::TempDir, PathBuf) {
        let folder = tempfile::tempdir().unwrap();
        let home = folder.path().join("home");
        for (name, mode) in [
            ("home", 0o755),
            ("home/web", 0o700),
            ("home/web/browsers.json", 0o600),
            ("home/web/later", 0o700),
            ("home/web/later/new.json", 0o600),
            ("home/logs", 0o700),
            ("home/logs/general", 0o700),
            ("home/logs/general/web-1-7.log", 0o600),
            ("home/logs/general/cli-1-8.log", 0o644),
            ("home/logs/sessions", 0o755),
            ("home/web-preferences.toml", 0o644),
            ("runtime", 0o700),
        ] {
            made(&folder.path().join(name), mode);
        }
        let socket = folder.path().join("runtime/web.sock");
        drop(UnixListener::bind(&socket).unwrap());
        fs::set_permissions(&socket, fs::Permissions::from_mode(0o700)).unwrap();
        (folder, home)
    }

    fn user() -> u32 {
        nix::unistd::geteuid().as_raw()
    }

    /// The list is found by listing: the `web` folder and the socket's
    /// folder with all that is in them, at any depth, and the web
    /// monitor's logs with their folders. Nothing else of the home is in
    /// it.
    #[test]
    fn what_is_kept_is_found_by_listing() {
        let (folder, home) = home();
        let socket = folder.path().join("runtime/web.sock");
        let found: Vec<(String, Kind, u32)> = kept(&home, &socket)
            .into_iter()
            .map(|kept| {
                let inside = kept.path.strip_prefix(folder.path()).unwrap();
                assert_eq!(kept.owner, user());
                (inside.to_str().unwrap().to_owned(), kept.kind, kept.mode)
            })
            .collect();
        let expected = [
            ("home/web", Kind::Folder, 0o700),
            ("home/web/browsers.json", Kind::File, 0o600),
            ("home/web/later", Kind::Folder, 0o700),
            ("home/web/later/new.json", Kind::File, 0o600),
            ("runtime", Kind::Folder, 0o700),
            ("runtime/web.sock", Kind::Socket, 0o700),
            ("home/logs", Kind::Folder, 0o700),
            ("home/logs/general", Kind::Folder, 0o700),
            ("home/logs/general/web-1-7.log", Kind::File, 0o600),
        ];
        let expected: Vec<_> = expected
            .into_iter()
            .map(|(name, kind, mode)| (name.to_owned(), kind, mode))
            .collect();
        assert_eq!(found, expected);
        assert_eq!(exposed(&kept(&home, &socket), user()), [""; 0]);
        // A home no web monitor ran in keeps nothing.
        let empty = tempfile::tempdir().unwrap();
        assert_eq!(kept(empty.path(), &empty.path().join("none/web.sock")), []);
    }

    /// Each permission of the group or of everyone else, on a file, a
    /// folder or a socket wherever it is found, is said with its name
    /// and its mode. The user's own permissions are the user's business.
    #[test]
    fn any_permission_of_another_is_said_with_the_name() {
        let (folder, home) = home();
        let socket = folder.path().join("runtime/web.sock");
        for name in [
            "home/web",
            "home/web/browsers.json",
            "home/web/later/new.json",
            "home/logs",
            "home/logs/general",
            "home/logs/general/web-1-7.log",
            "runtime",
            "runtime/web.sock",
        ] {
            let path = folder.path().join(name);
            let was = fs::metadata(&path).unwrap().permissions();
            for others in [0o040, 0o020, 0o010, 0o004, 0o002, 0o001] {
                let mode = was.mode() & 0o700 | others;
                fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
                let said = format!(
                    "{} has mode {mode:o}, which lets others than its user in",
                    path.display()
                );
                assert_eq!(exposed(&kept(&home, &socket), user()), [said]);
            }
            for own in [0o700, 0o500] {
                fs::set_permissions(&path, fs::Permissions::from_mode(own)).unwrap();
                assert_eq!(exposed(&kept(&home, &socket), user()), [""; 0], "{name}");
            }
            fs::set_permissions(&path, was).unwrap();
        }
    }

    /// No test can make a file that another user owns, so the owner is
    /// judged here against a user other than this one. A link is nothing
    /// a web monitor keeps, and is not followed.
    #[test]
    fn another_users_file_and_a_link_are_said() {
        let (folder, home) = home();
        let socket = folder.path().join("runtime/web.sock");
        let all = kept(&home, &socket);
        let said = exposed(&all, user() + 1);
        assert_eq!(said.len(), all.len());
        let owned = format!("{} is owned by user {}", home.join("web").display(), user());
        assert_eq!(said[0], owned);

        let link = home.join("web/link.json");
        symlink(home.join("web-preferences.toml"), &link).unwrap();
        let said = format!(
            "{} is not a file, a folder or a socket of its own",
            link.display()
        );
        assert_eq!(exposed(&kept(&home, &socket), user()), [said]);
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use crate::blanket::descriptor::{Kind as Made, create_private};

    /// The list is found by listing, and what lacks the private descriptor
    /// is said with its name: here a file and a folder made by hand, which
    /// have what their folder gives them.
    #[test]
    fn what_is_kept_without_the_private_descriptor_is_said() {
        let folder = tempfile::tempdir().unwrap();
        let home = folder.path().join("home");
        let runtime = folder.path().join("runtime");
        fs::create_dir(&home).unwrap();
        for made in [&home.join("web"), &home.join("logs"), &runtime] {
            create_private(made, Made::Folder, b"");
        }
        create_private(&home.join("web/state.json"), Made::File, b"{}");
        create_private(&home.join("logs/web-1-7.log"), Made::File, b"");
        fs::write(home.join("logs/cli-1-8.log"), "").unwrap();
        let socket = runtime.join("web.sock");
        let found = kept(&home, &socket);
        let names: Vec<_> = found
            .iter()
            .map(|kept| kept.path.strip_prefix(folder.path()).unwrap().to_owned())
            .collect();
        let expected = [
            "home/web",
            "home/web/state.json",
            "runtime",
            "home/logs",
            "home/logs/web-1-7.log",
        ];
        assert_eq!(names, expected.map(PathBuf::from));
        assert_eq!(exposed_to_others(&found), [""; 0]);

        for made in ["home/web/later.json", "runtime/later"] {
            let path = folder.path().join(made);
            if path.extension().is_some() {
                fs::write(&path, "").unwrap();
            } else {
                fs::create_dir(&path).unwrap();
            }
            let said = exposed_to_others(&kept(&home, &socket));
            let named = format!("{} has the descriptor ", path.display());
            assert!(said.len() == 1 && said[0].starts_with(&named), "{said:?}");
            if path.is_dir() {
                fs::remove_dir(&path).unwrap();
            } else {
                fs::remove_file(&path).unwrap();
            }
        }
    }

    /// A socket is told from a file, and has to have the access list that a
    /// private folder gives it: one with another is said with its name.
    #[test]
    fn a_socket_has_the_access_list_of_its_private_folder() {
        let folder = tempfile::tempdir().unwrap();
        let runtime = folder.path().join("r");
        create_private(&runtime, Made::Folder, b"");
        let socket = runtime.join("web.sock");
        let _listener = climon2_platform::runtime::bind(&socket).unwrap();
        let found = kept(folder.path(), &socket);
        let kinds: Vec<Kind> = found.iter().map(|kept| kept.kind).collect();
        assert_eq!(kinds, [Kind::Folder, Kind::Socket]);
        assert_eq!(exposed_to_others(&found), [""; 0]);

        let open = folder.path().join("open");
        fs::create_dir(&open).unwrap();
        let socket = open.join("web.sock");
        let _listener = climon2_platform::runtime::bind(&socket).unwrap();
        let found = Kept::at(&socket).expect("the socket");
        let said = found.exposed().expect("it is not the user's alone");
        let named = format!("{} has the access list D:", socket.display());
        assert!(said.starts_with(&named), "{said}");
    }
}
