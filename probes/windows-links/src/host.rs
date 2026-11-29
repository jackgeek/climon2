//! Probe 6: what the Windows host-name calls return.

use crate::util::{emit, last_error};
use serde_json::json;
use windows_sys::Win32::Networking::WinSock::{gethostname, GetHostNameW, WSAStartup, WSADATA};
use windows_sys::Win32::System::SystemInformation::{
    ComputerNameDnsDomain, ComputerNameDnsFullyQualified, ComputerNameDnsHostname,
    ComputerNameNetBIOS, ComputerNamePhysicalDnsHostname, GetComputerNameExW, COMPUTER_NAME_FORMAT,
};

fn computer_name(f: COMPUTER_NAME_FORMAT) -> serde_json::Value {
    let mut buf = [0u16; 512];
    let mut len = buf.len() as u32;
    let ok = unsafe { GetComputerNameExW(f, buf.as_mut_ptr(), &mut len) };
    if ok == 0 {
        return json!({"error": last_error()});
    }
    json!(String::from_utf16_lossy(&buf[..len as usize]))
}

pub fn run() {
    let mut wsa: WSADATA = unsafe { std::mem::zeroed() };
    unsafe { WSAStartup(0x0202, &mut wsa) };
    let mut a = [0u8; 256];
    let ra = unsafe { gethostname(a.as_mut_ptr(), a.len() as i32) };
    let ansi = std::ffi::CStr::from_bytes_until_nul(&a)
        .map(|c| c.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut w = [0u16; 256];
    let rw = unsafe { GetHostNameW(w.as_mut_ptr(), w.len() as i32) };
    let wlen = w.iter().position(|c| *c == 0).unwrap_or(0);
    emit(json!({
        "probe": "host",
        "GetComputerNameExW": {
            "ComputerNameDnsHostname": computer_name(ComputerNameDnsHostname),
            "ComputerNamePhysicalDnsHostname": computer_name(ComputerNamePhysicalDnsHostname),
            "ComputerNameNetBIOS": computer_name(ComputerNameNetBIOS),
            "ComputerNameDnsDomain": computer_name(ComputerNameDnsDomain),
            "ComputerNameDnsFullyQualified": computer_name(ComputerNameDnsFullyQualified),
        },
        "winsock_gethostname": {"rc": ra, "value": ansi},
        "winsock_GetHostNameW": {"rc": rw, "value": String::from_utf16_lossy(&w[..wlen])},
        "env_COMPUTERNAME": std::env::var("COMPUTERNAME").ok(),
    }));
}
