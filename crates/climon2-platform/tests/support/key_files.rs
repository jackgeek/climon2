//! What the key storage suites need from a platform to set up and inspect
//! `links/`, so the suites themselves state one set of expectations for
//! every platform (ONE-03). "Owner-only" is a file mode on Unix and the
//! private descriptor on Windows (ADR 0003, ADR 0013).
#![allow(dead_code)]

use std::{fs, path::Path};

pub use native::*;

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

    /// A key file its user cannot read, for as long as this is kept.
    /// Dropped, it gives the file back its owner-only mode, so a test can
    /// read it again (#789).
    pub struct Unreadable(std::path::PathBuf);

    impl Drop for Unreadable {
        fn drop(&mut self) {
            let _ = fs::set_permissions(&self.0, fs::Permissions::from_mode(0o600));
        }
    }

    /// Makes a key file its user cannot read, or returns `None` where this
    /// process reads every file anyway.
    pub fn make_unreadable(path: &Path) -> Option<Unreadable> {
        // SAFETY: geteuid only reads the process's identity.
        if unsafe { libc::geteuid() } == 0 {
            return None;
        }
        fs::set_permissions(path, fs::Permissions::from_mode(0o000)).expect("no access");
        Some(Unreadable(path.to_owned()))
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
    use std::{
        ffi::OsStr,
        fs::{File, OpenOptions},
        os::windows::{
            fs::{OpenOptionsExt, symlink_file},
            io::AsRawHandle,
        },
        path::Path,
        process::Command,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        DELETE, FILE_DISPOSITION_INFO, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
        FileDispositionInfo, SetFileInformationByHandle,
    };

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

    /// A key file no open reaches, for as long as this is kept: the handle
    /// that marked it for deletion. Dropped, it takes the mark off, so the
    /// file stays and its test's folder can go.
    pub struct Unreadable(File);

    impl Drop for Unreadable {
        fn drop(&mut self) {
            mark_for_deletion(&self.0, false);
        }
    }

    /// Makes a key file nothing can open: marked for deletion on a handle
    /// that stays open, it refuses every new open with access denied,
    /// whatever the opener's privileges. Always possible.
    ///
    /// A deny entry in the file's access list does not do. The key store
    /// opens a key file with backup semantics, and Windows lets a process
    /// whose backup privilege is on open a file so past its access list: a
    /// service's is on, the quality gate's runner among them. There the
    /// store opens the file, finds the entry and calls the file damaged.
    pub fn make_unreadable(path: &Path) -> Option<Unreadable> {
        let file = OpenOptions::new()
            .access_mode(DELETE)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
            .open(path)
            .expect("the key file opens for deletion");
        mark_for_deletion(&file, true);
        Some(Unreadable(file))
    }

    /// Marks the file `file` holds for deletion when its last handle
    /// closes, or takes that mark off.
    fn mark_for_deletion(file: &File, delete: bool) {
        let info = FILE_DISPOSITION_INFO { DeleteFile: delete };
        // SAFETY: the handle is open with DELETE access, and `info` is the
        // structure this information class takes and outlives the call.
        let marked = unsafe {
            SetFileInformationByHandle(
                file.as_raw_handle(),
                FileDispositionInfo,
                (&raw const info).cast(),
                size_of::<FILE_DISPOSITION_INFO>() as u32,
            )
        };
        assert!(marked != 0, "{}", std::io::Error::last_os_error());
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
