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
//! **What it does not show.** A test cannot be a second user. That another
//! user gets nothing rests on the permissions seen here and on the
//! operating system holding to them.
use std::{
    fs, io,
    os::unix::fs::{FileTypeExt, MetadataExt},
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
    pub mode: u32,
    /// The user that owns it.
    pub owner: u32,
}

impl Kept {
    /// What is at `path`, itself and not what a link there names. None
    /// when nothing is: a file that is being replaced has a name for a
    /// moment only.
    fn at(path: &Path) -> Option<Self> {
        let metadata = match fs::symlink_metadata(path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return None,
            Err(error) => panic!("look at {}: {error}", path.display()),
        };
        let kind = metadata.file_type();
        let kind = if kind.is_file() {
            Kind::File
        } else if kind.is_dir() {
            Kind::Folder
        } else if kind.is_socket() {
            Kind::Socket
        } else {
            Kind::Other
        };
        Some(Self {
            path: path.to_owned(),
            kind,
            mode: metadata.mode() & 0o7777,
            owner: metadata.uid(),
        })
    }

    /// Why this is not `user`'s alone, in words. None when it is: a file,
    /// a folder or a socket that `user` owns, on which the group and
    /// everyone else have no permission.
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

/// Why each of `kept` that is not `user`'s alone is not.
#[must_use]
pub fn exposed(kept: &[Kept], user: u32) -> Vec<String> {
    kept.iter()
        .filter_map(|kept| kept.exposed_to_others_than(user))
        .collect()
}

#[cfg(test)]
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
