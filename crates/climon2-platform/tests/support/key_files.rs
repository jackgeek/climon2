//! What the key storage suites need from a platform to set up and inspect
//! `links/`, so the suites themselves state one set of expectations for
//! every platform (ONE-03). "Owner-only" is a file mode on Unix and the
//! private descriptor on Windows (ADR 0003, ADR 0013).
#![allow(dead_code, unused_imports)]

use std::{fs, path::Path};

pub use native::*;
pub use unreadable::*;

/// Shared by `#[path]` here and by `include!` in a crate's own unit tests,
/// so the file has no inner attributes (#789).
#[path = "unreadable.rs"]
mod unreadable;

/// A way to make a key file reachable by someone other than its user, by name.
pub type Exposure = (&'static str, fn(&Path));

/// Writes `contents` to a new file at `path` that only its user can reach,
/// as climon2 itself creates one: a key file damaged in no other way.
pub fn owner_only_file(path: &Path, contents: &[u8]) {
    use std::io::Write;
    let mut file = climon2_platform::private::create_private_file(path).expect("a private file");
    file.write_all(contents).expect("its contents");
}

/// A folder at `path` that only its user can reach.
pub fn owner_only_folder(path: &Path) {
    climon2_platform::private::private_directory(path).expect("a private folder");
}

/// A temporary folder that only its user can reach, as a managed folder is.
/// The system's own way to make one gives it, on Windows, whatever access
/// the folder above passes on.
pub fn private_tempdir() -> tempfile::TempDir {
    let folder = tempfile::tempdir().expect("a temporary folder");
    fs::remove_dir(folder.path()).expect("an empty folder goes");
    owner_only_folder(folder.path());
    folder
}

/// The file at `path` holding `contents`, which only its user can reach,
/// whatever was there before.
pub fn owner_only_file_anew(path: impl AsRef<Path>, contents: impl AsRef<[u8]>) {
    let _ = fs::remove_file(&path);
    owner_only_file(path.as_ref(), contents.as_ref());
}

/// A file at `path`, written by hand with whatever access a new file in its
/// folder gets.
pub fn hand_made_file(path: &Path, contents: &[u8]) {
    fs::write(path, contents).expect("a file made by hand");
}

#[cfg(unix)]
mod native {
    use std::{
        fs,
        os::unix::fs::{PermissionsExt, symlink},
        path::Path,
    };

    /// What makes a key file reachable by others damaged, as its error says.
    pub const LOOSE: &str = "group or other permissions";

    /// Lets this process create files as permissively as a umask allows:
    /// every suite must hold whatever the umask.
    pub fn permissive() {
        // SAFETY: umask only swaps the process's file mode mask.
        unsafe { libc::umask(0) };
    }

    fn mode(path: &Path) -> u32 {
        fs::symlink_metadata(path)
            .expect("the path exists")
            .permissions()
            .mode()
            & 0o7777
    }

    /// Who may reach `path`, in a form that shows any change.
    pub fn access(path: &Path) -> String {
        format!("{:o}", mode(path))
    }

    pub fn assert_owner_only_folder(path: &Path) {
        assert_eq!(mode(path), 0o700, "{}", path.display());
    }

    pub fn assert_owner_only_file(path: &Path) {
        assert_eq!(mode(path), 0o600, "{}", path.display());
    }

    /// Lets the folder's group in.
    pub fn expose_folder(path: &Path) {
        fs::set_permissions(path, fs::Permissions::from_mode(0o750)).expect("group access");
    }

    /// Each way a key file can be reachable by someone other than its user.
    pub fn exposures() -> Vec<super::Exposure> {
        fn set(path: &Path, mode: u32) {
            fs::set_permissions(path, fs::Permissions::from_mode(mode)).expect("loose permissions");
        }
        vec![
            ("group read", |path| set(path, 0o640)),
            ("other read", |path| set(path, 0o604)),
            ("group write", |path| set(path, 0o620)),
            ("other write", |path| set(path, 0o602)),
            ("group execute", |path| set(path, 0o610)),
            ("other execute", |path| set(path, 0o601)),
        ]
    }

    /// A symbolic link at `link` to the file `target`, which may not exist.
    pub fn file_link(target: &Path, link: &Path) {
        symlink(target, link).expect("a link");
    }

    /// Writes `bytes` into a held lock file from outside the lock: possible
    /// on Unix, where the lock is advisory.
    pub fn write_behind_the_lock(path: &Path, bytes: &[u8]) -> bool {
        fs::write(path, bytes).expect("the lock file is written");
        true
    }
}

#[cfg(windows)]
mod native {
    use std::{ffi::OsStr, os::windows::fs::symlink_file, path::Path, process::Command};

    /// What makes a key file reachable by others damaged, as its error says.
    pub const LOOSE: &str = "not exactly the private owner and DACL";

    /// Windows has no umask: nothing to loosen.
    pub fn permissive() {}

    /// Who may reach `path`: its owner and DACL in SDDL.
    pub fn access(path: &Path) -> String {
        powershell(
            "(Get-Acl -LiteralPath $env:CLIMON2_ACL_PATH).GetSecurityDescriptorSddlForm('Owner, Access')",
            &[("CLIMON2_ACL_PATH", path.as_os_str())],
        )
    }

    /// The private descriptor with `ace_flags` on its one ACE, as `Get-Acl`
    /// spells it.
    fn private(ace_flags: &str) -> String {
        powershell(
            "$user = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value; \
             $sddl = \"O:${user}D:P(A;$env:CLIMON2_ACE_FLAGS;FA;;;$user)\"; \
             [Security.AccessControl.RawSecurityDescriptor]::new($sddl).GetSddlForm('Owner, Access')",
            &[("CLIMON2_ACE_FLAGS", OsStr::new(ace_flags))],
        )
    }

    pub fn assert_owner_only_folder(path: &Path) {
        assert_eq!(access(path), private("OICI"), "{}", path.display());
    }

    pub fn assert_owner_only_file(path: &Path) {
        assert_eq!(access(path), private(""), "{}", path.display());
    }

    /// Lets the Users group read the folder.
    pub fn expose_folder(path: &Path) {
        icacls(path, &["/grant", "*S-1-5-32-545:(OI)(CI)R"]);
    }

    /// Each way a key file can be reachable by someone other than its user,
    /// or owned by someone else.
    pub fn exposures() -> Vec<super::Exposure> {
        vec![
            ("Users may read", |path| {
                icacls(path, &["/grant", "*S-1-5-32-545:R"])
            }),
            ("Everyone may write", |path| {
                icacls(path, &["/grant", "*S-1-1-0:W"])
            }),
            ("inherited access", |path| icacls(path, &["/inheritance:e"])),
            ("owned by Administrators", |path| {
                icacls(path, &["/setowner", "*S-1-5-32-544"])
            }),
        ]
    }

    /// A symbolic link at `link` to the file `target`, which may not exist.
    pub fn file_link(target: &Path, link: &Path) {
        symlink_file(target, link).expect("a file link (needs an administrator or developer mode)");
    }

    /// Nothing outside the lock can write a held lock file on Windows: the
    /// lock is the holder's refusal to share write access.
    pub fn write_behind_the_lock(_path: &Path, _bytes: &[u8]) -> bool {
        false
    }

    fn icacls(path: &Path, arguments: &[&str]) {
        let output = Command::new("icacls.exe")
            .arg(path)
            .args(arguments)
            .output()
            .expect("icacls runs");
        assert!(output.status.success(), "icacls {arguments:?}: {output:?}");
    }

    fn powershell(script: &str, environment: &[(&str, &OsStr)]) -> String {
        let output = Command::new("powershell.exe")
            .args([
                "-NoLogo",
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                script,
            ])
            // A PowerShell 7 parent's module path would load its own modules here.
            .env_remove("PSModulePath")
            .envs(environment.iter().copied())
            .output()
            .expect("powershell runs");
        assert!(output.status.success(), "{output:?}");
        String::from_utf8(output.stdout)
            .expect("UTF-8")
            .trim()
            .to_string()
    }
}
