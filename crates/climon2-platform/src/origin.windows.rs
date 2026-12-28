use climon2_core::metadata::SessionOrigin;
use std::{io, ptr};
use windows_sys::{
    Win32::{
        Foundation::ERROR_SUCCESS,
        System::Registry::{
            HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RRF_SUBKEY_WOW6464KEY, RegGetValueW,
        },
    },
    w,
};

/// Room for `MachineGuid`: a 36-character GUID and its terminating NUL.
const MACHINE_GUID_UNITS: usize = 64;
/// The same room in bytes, as `RegGetValueW` measures it.
const MACHINE_GUID_BYTES: u32 = (MACHINE_GUID_UNITS * size_of::<u16>()) as u32;

/// The machine, by the `MachineGuid` Windows keeps under
/// `HKLM\SOFTWARE\Microsoft\Cryptography` across reboots. A climon2 home on a
/// network share can be read from another machine, whose PIDs say nothing
/// about this one's daemons. Windows has no PID namespaces.
pub(super) fn here() -> io::Result<SessionOrigin> {
    let machine = machine_guid()?.parse().map_err(io::Error::other)?;
    Ok(SessionOrigin {
        machine_id: Some(machine),
        pid_namespace: None,
    })
}

fn machine_guid() -> io::Result<String> {
    let mut units = [0u16; MACHINE_GUID_UNITS];
    let mut bytes = MACHINE_GUID_BYTES;
    // SAFETY: both names are NUL-terminated literals, and `bytes` is the size
    // of the writable `units`.
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!(r"SOFTWARE\Microsoft\Cryptography"),
            w!("MachineGuid"),
            // A 32-bit build reads the 64-bit view, where `MachineGuid` is.
            RRF_RT_REG_SZ | RRF_SUBKEY_WOW6464KEY,
            ptr::null_mut(),
            units.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    if status != ERROR_SUCCESS {
        return Err(io::Error::from_raw_os_error(status as i32));
    }
    // The value is NUL-terminated and the rest of `units` stays zero.
    let text = String::from_utf16_lossy(&units);
    Ok(text.trim_end_matches('\0').to_owned())
}

/// Windows has no PID namespaces.
pub(super) fn pid_namespace() -> io::Result<Option<u64>> {
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Windows has no PID namespaces, read alone or as part of the origin,
    /// and the origin names the machine. `tests/process_windows.rs` checks
    /// the machine against `reg query`.
    #[test]
    fn the_origin_is_the_machine_alone() {
        assert_eq!(pid_namespace().unwrap(), None);
        let origin = here().unwrap();
        assert!(origin.machine_id.is_some());
        assert_eq!(origin.pid_namespace, None);
    }
}
