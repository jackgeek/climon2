//! The plugin file check on real files on Windows (#2440): WPLG-02's owners,
//! access lists and links, the places plugins are installed in, and that
//! nothing is repaired. `seam_plugin_file.rs` holds the cases over supplied
//! facts, which every platform runs.
//!
//! Giving a file away and making a symbolic link need an administrator, as
//! CI's Windows jobs are.
#![cfg(windows)]

use climon2_platform::{
    plugin_file::{Check, Checked, Exposed, Exposure, File, Refusal},
    private, runtime,
};
use std::{
    ffi::OsStr,
    fs, io,
    os::windows::{
        ffi::OsStrExt,
        fs::{symlink_dir, symlink_file},
    },
    path::{Path, PathBuf},
    process::Command,
    ptr,
};
use windows_sys::{
    Wdk::Storage::FileSystem::{
        RtlQueryThreadPlaceholderCompatibilityMode, RtlSetThreadPlaceholderCompatibilityMode,
    },
    Win32::{
        Foundation::{ERROR_SUCCESS, FALSE, LocalFree, S_OK},
        Security::{
            Authorization::{
                ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
                SE_FILE_OBJECT, SetNamedSecurityInfoW,
            },
            DACL_SECURITY_INFORMATION, GetSecurityDescriptorDacl,
            PROTECTED_DACL_SECURITY_INFORMATION,
        },
        Storage::CloudFilters::{
            CF_CREATE_FLAG_STOP_ON_ERROR, CF_HYDRATION_POLICY, CF_HYDRATION_POLICY_FULL,
            CF_PLACEHOLDER_CREATE_FLAG_MARK_IN_SYNC, CF_PLACEHOLDER_CREATE_INFO,
            CF_POPULATION_POLICY, CF_POPULATION_POLICY_ALWAYS_FULL, CF_REGISTER_FLAG_NONE,
            CF_SYNC_POLICIES, CF_SYNC_REGISTRATION, CfCreatePlaceholders, CfRegisterSyncRoot,
            CfUnregisterSyncRoot,
        },
    },
    core::GUID,
};

const USERS: &str = "S-1-5-32-545";
const AUTHENTICATED_USERS: &str = "S-1-5-11";
const ADMINISTRATORS: &str = "S-1-5-32-544";
const SYSTEM: &str = "S-1-5-18";
const TRUSTED_INSTALLER: &str = "S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464";

/// The three parts of an installed plugin.
#[derive(Clone, Copy, Debug)]
enum Part {
    Executable,
    Metadata,
    Folder,
}

const PARTS: [Part; 3] = [Part::Executable, Part::Metadata, Part::Folder];

/// A plugin called `x`, made as its user makes one: nothing sets an owner
/// or an access list.
struct Installed {
    root: tempfile::TempDir,
}

impl Installed {
    fn new() -> Self {
        Self::under(&std::env::temp_dir())
    }

    fn under(folder: &Path) -> Self {
        let mut root = tempfile::Builder::new();
        let root = root.prefix("climon2-plugin-file-");
        let root = root.tempdir_in(folder).unwrap();
        let installed = Self { root };
        fs::create_dir(installed.plugins()).unwrap();
        fs::write(installed.path(Part::Executable), "never run").unwrap();
        fs::write(installed.path(Part::Metadata), "web = true").unwrap();
        installed
    }

    fn plugins(&self) -> PathBuf {
        self.root.path().join("plugins")
    }

    /// A name outside the plugin's folder, on the same volume.
    fn elsewhere(&self) -> PathBuf {
        self.root.path().join("elsewhere")
    }

    fn path(&self, part: Part) -> PathBuf {
        match part {
            Part::Executable => self.plugins().join("climon2-transport-x.exe"),
            Part::Metadata => self.plugins().join("climon2-transport-x.toml"),
            Part::Folder => self.plugins(),
        }
    }

    /// What the check says. It changes no owner and no access list.
    fn check(&self) -> Result<Checked, Refusal> {
        let before = PARTS.map(|part| listed(&self.path(part)));
        let executable = self.path(Part::Executable);
        let checked = Check::real().run(&executable, &self.path(Part::Metadata));
        assert_eq!(PARTS.map(|part| listed(&self.path(part))), before);
        checked
    }

    fn assert_passes(&self, case: &str) {
        let expected = Checked {
            executable: self.path(Part::Executable),
            metadata: self.path(Part::Metadata),
        };
        assert_eq!(self.check(), Ok(expected), "{case}");
    }

    fn assert_exposed(&self, part: Part, how: Exposure) {
        let path = self.path(part);
        assert_eq!(self.check(), Err(Refusal::Exposed(Exposed { path, how })));
    }
}

/// What `icacls` says of `path`, or that it cannot.
fn listed(path: &Path) -> Vec<u8> {
    let output = Command::new("icacls.exe").arg(path).output().unwrap();
    output.stdout
}

/// Runs `icacls` on `path` with `arguments`.
fn icacls(path: &Path, arguments: &[&str]) {
    let mut command = Command::new("icacls.exe");
    let output = command.arg(path).args(arguments).output().unwrap();
    assert!(output.status.success(), "{arguments:?}: {output:?}");
}

fn give_to(path: &Path, owner: &str) {
    icacls(path, &["/setowner", &format!("*{owner}")]);
}

/// The name Windows shows for the account `sid`, asked of .NET.
fn name(sid: &str) -> String {
    let script = format!(
        "[Console]::OutputEncoding = [Text.Encoding]::UTF8; \
         [Security.Principal.SecurityIdentifier]::new('{sid}')\
         .Translate([Security.Principal.NTAccount]).Value"
    );
    let mut command = Command::new("powershell.exe");
    let command = command.args(["-NoProfile", "-NonInteractive", "-Command", &script]);
    let output = command.output().unwrap();
    assert!(output.status.success(), "{output:?}");
    let name = String::from_utf8(output.stdout).unwrap();
    name.trim().to_owned()
}

fn wide(text: impl AsRef<OsStr>) -> Vec<u16> {
    text.as_ref().encode_wide().chain([0]).collect()
}

/// Gives `path` the access list `sddl` says alone, or none at all.
fn set_access_list(path: &Path, sddl: Option<&str>) {
    let (mut descriptor, mut list) = (ptr::null_mut(), ptr::null_mut());
    if let Some(sddl) = sddl {
        let (sddl, mut present, mut defaulted) = (wide(sddl), 0, 0);
        let converted = unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                sddl.as_ptr(),
                SDDL_REVISION_1,
                &mut descriptor,
                ptr::null_mut(),
            )
        };
        assert_ne!(converted, FALSE, "{}", io::Error::last_os_error());
        let read = unsafe {
            GetSecurityDescriptorDacl(descriptor, &mut present, &mut list, &mut defaulted)
        };
        assert_ne!(read, FALSE, "{}", io::Error::last_os_error());
    }
    let status = unsafe {
        SetNamedSecurityInfoW(
            wide(path).as_ptr(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            ptr::null_mut(),
            ptr::null_mut(),
            list,
            ptr::null(),
        )
    };
    assert_eq!(status, ERROR_SUCCESS);
    unsafe { LocalFree(descriptor) };
}

/// WPLG-02: what a user makes in the places climon2 uses passes with
/// nothing done to it: their profile, where the climon2 home is, and their
/// local application data, where climon2 is installed.
#[test]
fn wplg_02_the_default_places_pass_untouched() {
    for place in ["USERPROFILE", "LOCALAPPDATA"] {
        let folder = PathBuf::from(std::env::var_os(place).unwrap());
        Installed::under(&folder).assert_passes(place);
    }
    // And what climon2 itself makes for one user only.
    let installed = Installed::new();
    let executable = installed.path(Part::Executable);
    fs::remove_file(&executable).unwrap();
    drop(private::create_private_file(&executable).unwrap());
    installed.assert_passes("a private file");
}

/// WPLG-02: a folder made under the system drive's root, which every
/// signed-in user may change, fails, naming the file and the account.
#[test]
fn wplg_02_a_folder_every_user_may_change_is_refused() {
    let drive = format!("{}\\", std::env::var("SystemDrive").unwrap());
    let installed = Installed::under(Path::new(&drive));
    let account = name(AUTHENTICATED_USERS);
    installed.assert_exposed(Part::Executable, Exposure::ChangeableBy(account));
}

/// WPLG-02: each part may be owned by Administrators, SYSTEM and
/// TrustedInstaller as well as by the user, and by nobody else.
#[test]
fn wplg_02_only_the_four_accounts_may_own_a_part() {
    let everyone = name("S-1-1-0");
    let users = name(USERS);
    for part in PARTS {
        let installed = Installed::new();
        let path = installed.path(part);
        for owner in [ADMINISTRATORS, SYSTEM, TRUSTED_INSTALLER] {
            give_to(&path, owner);
            installed.assert_passes(owner);
        }
        give_to(&path, USERS);
        installed.assert_exposed(part, Exposure::OwnedBy(users.clone()));
        // A name of one word, with no domain before it.
        give_to(&path, "S-1-1-0");
        installed.assert_exposed(part, Exposure::OwnedBy(everyone.clone()));
        // An account that no longer exists has no name.
        let gone = "S-1-5-21-1-2-3-1001";
        give_to(&path, gone);
        installed.assert_exposed(part, Exposure::OwnedBy(gone.to_owned()));
    }
}

/// WPLG-02: an entry that gives Users or Authenticated Users modify fails,
/// and one that lets them read and execute passes.
#[test]
fn wplg_02_an_entry_that_lets_others_change_a_part_is_refused() {
    for account in [USERS, AUTHENTICATED_USERS] {
        let name = name(account);
        for part in PARTS {
            let installed = Installed::new();
            let path = installed.path(part);
            icacls(&path, &["/grant", &format!("*{account}:(RX)")]);
            installed.assert_passes(account);
            icacls(&path, &["/grant", &format!("*{account}:(M)")]);
            installed.assert_exposed(part, Exposure::ChangeableBy(name.clone()));
        }
    }
}

/// WPLG-02: entries that deny, and entries a folder only hands on, are
/// ignored. One with a condition is taken as if its condition were met.
#[test]
fn wplg_02_deny_and_inherit_only_entries_are_ignored() {
    for part in PARTS {
        let installed = Installed::new();
        let path = installed.path(part);
        icacls(&path, &["/deny", &format!("*{USERS}:(W)")]);
        installed.assert_passes("deny");
    }
    let installed = Installed::new();
    // Users, by its alias, and everything for Administrators.
    let list = "D:P(A;OICIIO;FA;;;BU)(A;;FA;;;BA)(A;;FA;;;SY)";
    set_access_list(&installed.path(Part::Folder), Some(list));
    installed.assert_passes("inherit only");

    let executable = installed.path(Part::Executable);
    let list = "D:P(A;;FA;;;BA)(XA;;FA;;;BU;(Member_of {SID(BA)}))";
    set_access_list(&executable, Some(list));
    let users = name(USERS);
    installed.assert_exposed(Part::Executable, Exposure::ChangeableBy(users));
}

/// WPLG-02: with no access list anyone may change a part, so it fails. An
/// empty list, which lets nobody but its owner in, does not.
#[test]
fn wplg_02_a_part_with_no_access_list_is_refused() {
    for part in PARTS {
        let installed = Installed::new();
        set_access_list(&installed.path(part), None);
        installed.assert_exposed(part, Exposure::NoAccessList);
    }
    let installed = Installed::new();
    set_access_list(&installed.path(Part::Metadata), Some("D:P"));
    installed.assert_passes("an empty list");
}

/// WPLG-02: a symbolic link, to what would pass or to nothing, and a
/// junction are refused and never resolved.
#[test]
fn wplg_02_a_link_is_refused_and_never_resolved() {
    for part in [Part::Executable, Part::Metadata] {
        let installed = Installed::new();
        let path = installed.path(part);
        fs::rename(&path, installed.elsewhere()).unwrap();
        symlink_file(installed.elsewhere(), &path).unwrap();
        installed.assert_exposed(part, Exposure::Link);
        fs::remove_file(installed.elsewhere()).unwrap();
        installed.assert_exposed(part, Exposure::Link);
    }
    for link in [junction, folder_link] {
        let installed = Installed::new();
        fs::rename(installed.plugins(), installed.elsewhere()).unwrap();
        link(&installed.elsewhere(), &installed.plugins());
        installed.assert_exposed(Part::Folder, Exposure::Link);
    }
}

fn junction(target: &Path, link: &Path) {
    let mut command = Command::new("cmd.exe");
    let command = command.args(["/D", "/C", "mklink", "/J"]);
    let output = command.args([link, target]).output().unwrap();
    assert!(output.status.success(), "{output:?}");
}

fn folder_link(target: &Path, link: &Path) {
    symlink_dir(target, link).unwrap();
}

/// WPLG-02: a reparse point that is no link is refused too: here a socket.
#[test]
fn wplg_02_a_reparse_point_of_another_kind_is_refused() {
    let installed = Installed::new();
    let path = installed.path(Part::Executable);
    fs::remove_file(&path).unwrap();
    let _listener = runtime::bind(&path).unwrap();
    installed.assert_exposed(Part::Executable, Exposure::Link);
}

/// A folder a cloud storage program keeps in step, until it is dropped.
struct SyncRoot(PathBuf);

impl SyncRoot {
    fn register(folder: &Path) -> Self {
        let (name, version) = (wide("climon2 test"), wide("1"));
        let registration = CF_SYNC_REGISTRATION {
            StructSize: size_of::<CF_SYNC_REGISTRATION>() as u32,
            ProviderName: name.as_ptr(),
            ProviderVersion: version.as_ptr(),
            ProviderId: GUID::from_u128(0x2440_0001_c2c2_4c2c_8c2c_0123_4567_89ab),
            ..Default::default()
        };
        let policies = CF_SYNC_POLICIES {
            StructSize: size_of::<CF_SYNC_POLICIES>() as u32,
            Hydration: CF_HYDRATION_POLICY {
                Primary: CF_HYDRATION_POLICY_FULL,
                Modifier: 0,
            },
            Population: CF_POPULATION_POLICY {
                Primary: CF_POPULATION_POLICY_ALWAYS_FULL,
                Modifier: 0,
            },
            ..Default::default()
        };
        let path = wide(folder);
        let registered = unsafe {
            CfRegisterSyncRoot(
                path.as_ptr(),
                &registration,
                &policies,
                CF_REGISTER_FLAG_NONE,
            )
        };
        assert_eq!(registered, S_OK, "register: {registered:#x}");
        Self(folder.to_owned())
    }

    /// A file that is kept online, with only its name and size here.
    fn placeholder(&self, file: &OsStr) {
        let (name, identity) = (wide(file), b"online");
        let mut placeholder = CF_PLACEHOLDER_CREATE_INFO {
            RelativeFileName: name.as_ptr(),
            FileIdentity: identity.as_ptr().cast(),
            FileIdentityLength: identity.len() as u32,
            Flags: CF_PLACEHOLDER_CREATE_FLAG_MARK_IN_SYNC,
            ..Default::default()
        };
        placeholder.FsMetadata.FileSize = 9;
        placeholder.FsMetadata.BasicInfo.FileAttributes = 0x80;
        let (folder, mut made) = (wide(&self.0), 0);
        let created = unsafe {
            CfCreatePlaceholders(
                folder.as_ptr(),
                &mut placeholder,
                1,
                CF_CREATE_FLAG_STOP_ON_ERROR,
                &mut made,
            )
        };
        assert_eq!((created, made), (S_OK, 1), "create: {created:#x}");
    }
}

impl Drop for SyncRoot {
    fn drop(&mut self) {
        unsafe { CfUnregisterSyncRoot(wide(&self.0).as_ptr()) };
    }
}

/// WPLG-02: a placeholder for a file kept online is refused, even to a
/// thread Windows would show it to as an ordinary file. The thread is shown
/// such files afterwards as it was before.
#[test]
fn wplg_02_a_cloud_placeholder_is_refused() {
    /// `PHCM_DISGUISE_PLACEHOLDER`.
    const DISGUISE: i8 = 1;
    for part in [Part::Executable, Part::Metadata] {
        let installed = Installed::new();
        let path = installed.path(part);
        fs::remove_file(&path).unwrap();
        let root = SyncRoot::register(&installed.plugins());
        root.placeholder(path.file_name().unwrap());
        unsafe { RtlSetThreadPlaceholderCompatibilityMode(DISGUISE) };
        let before = fs::symlink_metadata(&path).unwrap();
        println!("{part:?} disguised: {:?}", before.file_type());
        let executable = installed.path(Part::Executable);
        let checked = Check::real().run(&executable, &installed.path(Part::Metadata));
        println!("{part:?}: {checked:?}");
        let how = Exposure::Link;
        let expected = Err(Refusal::Exposed(Exposed { path, how }));
        assert_eq!(checked, expected);
        let mode = unsafe { RtlQueryThreadPlaceholderCompatibilityMode() };
        assert_eq!(mode, DISGUISE);
    }
}

/// WPLG-02: a missing file and a folder in a file's place.
#[test]
fn wplg_02_a_missing_file_or_a_folder_in_its_place_is_refused() {
    for (part, file) in [
        (Part::Executable, File::Executable),
        (Part::Metadata, File::Metadata),
    ] {
        let installed = Installed::new();
        fs::remove_file(installed.path(part)).unwrap();
        assert_eq!(installed.check(), Err(Refusal::Missing(file)));
        fs::create_dir(installed.path(part)).unwrap();
        assert_eq!(installed.check(), Err(Refusal::NotRegular(file)));
    }
}

/// WPLG-01: the file system opens a file whatever the case of its name, so
/// the check passes one named in another case.
#[test]
fn wplg_01_a_file_named_in_another_case_is_the_same_file() {
    let installed = Installed::new();
    let mixed = installed.plugins().join("Climon2-Transport-X.exe");
    fs::rename(installed.path(Part::Executable), &mixed).unwrap();
    installed.assert_passes("mixed case");
    let looked_up = Check::real()
        .looked_up_as("Climon2-Transport-X.EXE")
        .into_owned();
    assert_eq!(looked_up, "climon2-transport-x.exe");
}
