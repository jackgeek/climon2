//! The PATH walk, reparse data and the plugin file check (measurements 1 and 2).

use crate::ffi::*;
use serde_json::{json, Value};
use std::ffi::c_void;
use std::path::Path;
use std::ptr::{null, null_mut};

const TRUSTED_INSTALLER: &str =
    "S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464";
/// FILE_GENERIC_READ | FILE_GENERIC_EXECUTE, plus the generic read and execute bits.
const READ_AND_EXECUTE: u32 = 0x0012_00A9 | 0x8000_0000 | 0x2000_0000;

fn open_no_follow(path: &str) -> Result<HANDLE, u32> {
    let name = wide(path);
    let handle = unsafe {
        CreateFileW(
            name.as_ptr(),
            READ_CONTROL | FILE_READ_ATTRIBUTES,
            7,
            null(),
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
            0,
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        Err(unsafe { GetLastError() })
    } else {
        Ok(handle)
    }
}

/// What an ordinary open (one that follows links) of the file does.
fn ordinary_open(path: &str) -> Value {
    let name = wide(path);
    let handle = unsafe { CreateFileW(name.as_ptr(), GENERIC_READ, 7, null(), OPEN_EXISTING, 0, 0) };
    if handle == INVALID_HANDLE_VALUE {
        json!({"ok": false, "error": unsafe { GetLastError() }})
    } else {
        unsafe { CloseHandle(handle) };
        json!({"ok": true})
    }
}

fn utf16_strings(data: &[u8]) -> Vec<String> {
    let units: Vec<u16> = data
        .chunks_exact(2)
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .collect();
    units
        .split(|&unit| unit == 0)
        .map(String::from_utf16_lossy)
        .collect()
}

fn reparse(handle: HANDLE) -> Value {
    let mut buffer = vec![0u8; 16 * 1024];
    let mut returned = 0u32;
    let ok = unsafe {
        DeviceIoControl(
            handle,
            FSCTL_GET_REPARSE_POINT,
            null(),
            0,
            buffer.as_mut_ptr() as *mut c_void,
            buffer.len() as u32,
            &mut returned,
            null_mut(),
        )
    };
    if ok == 0 {
        return json!({"error": unsafe { GetLastError() }});
    }
    let tag = u32::from_le_bytes(buffer[0..4].try_into().unwrap());
    let length = u16::from_le_bytes(buffer[4..6].try_into().unwrap()) as usize;
    let data = &buffer[8..8 + length];
    let mut out = json!({"tag": format!("0x{tag:08X}"), "data_length": length});
    match tag {
        0x8000_001B => {
            // IO_REPARSE_TAG_APPEXECLINK: a version, then NUL-separated strings.
            let version = u32::from_le_bytes(data[0..4].try_into().unwrap());
            let strings = utf16_strings(&data[4..]);
            out["kind"] = json!("APPEXECLINK");
            out["version"] = json!(version);
            out["package"] = json!(strings.first());
            out["entry_point"] = json!(strings.get(1));
            out["target"] = json!(strings.get(2));
            out["app_type"] = json!(strings.get(3));
        }
        0xA000_000C | 0xA000_0003 => {
            // Symlink or junction: offsets and lengths of the two names, then the names.
            let field = |at: usize| u16::from_le_bytes(data[at..at + 2].try_into().unwrap()) as usize;
            let names = if tag == 0xA000_000C { 12 } else { 8 };
            let substitute = &data[names + field(0)..names + field(0) + field(2)];
            let print = &data[names + field(4)..names + field(4) + field(6)];
            out["kind"] = json!(if tag == 0xA000_000C { "SYMLINK" } else { "JUNCTION" });
            out["substitute_name"] = json!(utf16_strings(substitute).concat());
            out["print_name"] = json!(utf16_strings(print).concat());
        }
        _ => {
            out["kind"] = json!("OTHER");
            out["hex"] = json!(crate::hex(data));
        }
    }
    out
}

fn sid_string(sid: *const c_void) -> String {
    let mut text = null_mut();
    if unsafe { ConvertSidToStringSidW(sid, &mut text) } == 0 {
        return String::from("?");
    }
    let out = unsafe { from_wide_ptr(text) };
    unsafe { LocalFree(text as *mut c_void) };
    out
}

fn account(sid: *const c_void) -> String {
    let mut name = [0u16; 256];
    let mut domain = [0u16; 256];
    let (mut name_len, mut domain_len, mut kind) = (256u32, 256u32, 0u32);
    let ok = unsafe {
        LookupAccountSidW(
            null(),
            sid,
            name.as_mut_ptr(),
            &mut name_len,
            domain.as_mut_ptr(),
            &mut domain_len,
            &mut kind,
        )
    };
    if ok == 0 {
        return String::from("(no name)");
    }
    format!("{}\\{}", from_wide(&domain), from_wide(&name))
}

pub fn current_user_sid() -> String {
    unsafe {
        let mut token = 0;
        if OpenProcessToken(GetCurrentProcess(), 0x8, &mut token) == 0 {
            return String::from("?");
        }
        let mut buffer = vec![0u8; 512];
        let mut returned = 0;
        // TokenUser = 1; the buffer starts with a pointer to the SID.
        let ok = GetTokenInformation(token, 1, buffer.as_mut_ptr() as *mut c_void, 512, &mut returned);
        CloseHandle(token);
        if ok == 0 {
            return String::from("?");
        }
        let sid = *(buffer.as_ptr() as *const *const c_void);
        sid_string(sid)
    }
}

fn trusted(sid: &str, user: &str) -> bool {
    sid == user || sid == "S-1-5-32-544" || sid == "S-1-5-18" || sid == TRUSTED_INSTALLER
}

/// Owner, access list and the verdict of items 6 and 7 of the Windows decision.
fn security(handle: HANDLE, user: &str) -> Value {
    let (mut owner, mut dacl, mut descriptor) = (null_mut(), null_mut(), null_mut());
    // SE_FILE_OBJECT = 1; OWNER | DACL = 1 | 4.
    let status = unsafe {
        GetSecurityInfo(handle, 1, 5, &mut owner, null_mut(), &mut dacl, null_mut(), &mut descriptor)
    };
    if status != 0 {
        return json!({"error": status});
    }
    let mut sddl = null_mut();
    let sddl_text = unsafe {
        if ConvertSecurityDescriptorToStringSecurityDescriptorW(descriptor, 1, 5, &mut sddl, null_mut()) != 0 {
            let text = from_wide_ptr(sddl);
            LocalFree(sddl as *mut c_void);
            text
        } else {
            String::from("?")
        }
    };
    let owner_sid = sid_string(owner);
    let owner_passes = trusted(&owner_sid, user);
    let mut aces = Vec::new();
    let mut too_much = Vec::new();
    let dacl_present = !dacl.is_null();
    if dacl_present {
        let mut info = ACL_SIZE_INFORMATION::default();
        unsafe { GetAclInformation(dacl, &mut info as *mut _ as *mut c_void, 12, 2) };
        for index in 0..info.AceCount {
            let mut ace = null_mut();
            if unsafe { GetAce(dacl, index, &mut ace) } == 0 {
                continue;
            }
            let bytes = ace as *const u8;
            let (kind, flags) = unsafe { (*bytes, *bytes.add(1)) };
            let mask = unsafe { *(bytes.add(4) as *const u32) };
            // The SID follows the mask in the allow and deny ACE types (0 and 1).
            let sid = unsafe { bytes.add(8) } as *const c_void;
            let (sid_text, name) = if kind <= 1 {
                (sid_string(sid), account(sid))
            } else {
                (String::from("(not an allow or deny entry)"), String::new())
            };
            let inherit_only = flags & 0x08 != 0;
            let counted = kind == 0 && !inherit_only;
            let excess = counted && !trusted(&sid_text, user) && mask & !READ_AND_EXECUTE != 0;
            if excess {
                too_much.push(format!("{name} ({sid_text}) mask 0x{mask:08X}"));
            }
            aces.push(json!({
                "type": kind, "flags": format!("0x{flags:02X}"), "mask": format!("0x{mask:08X}"),
                "sid": sid_text, "account": name, "inherit_only": inherit_only,
                "more_than_read_and_execute_for_an_outsider": excess,
            }));
        }
    }
    unsafe { LocalFree(descriptor) };
    json!({
        "sddl": sddl_text,
        "owner": owner_sid,
        "owner_account": account_of(&owner_sid, owner_passes),
        "item6_owner_passes": owner_passes,
        "dacl_present": dacl_present,
        "aces": aces,
        "item7_access_list_passes": dacl_present && too_much.is_empty(),
        "item7_too_much": too_much,
    })
}

fn account_of(sid: &str, trusted: bool) -> String {
    match sid {
        "S-1-5-32-544" => "BUILTIN\\Administrators".into(),
        "S-1-5-18" => "NT AUTHORITY\\SYSTEM".into(),
        TRUSTED_INSTALLER => "NT SERVICE\\TrustedInstaller".into(),
        _ if trusted => "the current user".into(),
        _ => "someone else".into(),
    }
}

/// Everything recorded about one path, read without following a link.
pub fn inspect(path: &str, user: &str) -> Value {
    let handle = match open_no_follow(path) {
        Ok(handle) => handle,
        Err(error) => return json!({"path": path, "open_error": error}),
    };
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    unsafe { GetFileInformationByHandle(handle, &mut info) };
    let attributes = info.dwFileAttributes;
    let is_reparse = attributes & 0x400 != 0;
    let mut out = json!({
        "path": path,
        "length": ((info.nFileSizeHigh as u64) << 32) | info.nFileSizeLow as u64,
        "attributes": format!("0x{attributes:08X}"),
        "is_directory": attributes & 0x10 != 0,
        "is_reparse_point": is_reparse,
        "security": security(handle, user),
    });
    if is_reparse {
        out["reparse"] = reparse(handle);
    }
    if attributes & 0x10 == 0 {
        out["ordinary_open"] = ordinary_open(path);
    }
    unsafe { CloseHandle(handle) };
    out
}

/// Measurement 1 and 2: every hit for each name in PATH order, with the file check
/// of the hit, of its folder and of the real executable behind an alias.
pub fn pathwalk(names: &[String]) -> Value {
    let user = current_user_sid();
    let path = std::env::var("PATH").unwrap_or_default();
    let folders: Vec<&str> = path.split(';').filter(|part| !part.is_empty()).collect();
    let mut found = Vec::new();
    for name in names {
        let mut hits = Vec::new();
        for (index, folder) in folders.iter().enumerate() {
            let candidate = Path::new(folder).join(name);
            let candidate = candidate.to_string_lossy().to_string();
            let attributes = unsafe { GetFileAttributesW(wide(&candidate).as_ptr()) };
            if attributes == u32::MAX {
                continue;
            }
            let mut hit = json!({
                "path_index": index,
                "file": inspect(&candidate, &user),
                "folder": inspect(folder.trim_end_matches('\\'), &user),
            });
            if let Some(target) = hit["file"]["reparse"]["target"].as_str().map(String::from) {
                hit["target"] = inspect(&target, &user);
                if let Some(parent) = Path::new(&target).parent() {
                    hit["target_folder"] = inspect(&parent.to_string_lossy(), &user);
                }
            }
            hits.push(hit);
        }
        found.push(json!({"name": name, "hits": hits}));
    }
    json!({"ev": "pathwalk", "user_sid": user, "path": folders, "names": found})
}
