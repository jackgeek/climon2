//! The host name on Windows: the DNS host name, `GetComputerNameExW` with
//! `ComputerNameDnsHostname` (#545).

use std::io;
use windows_sys::Win32::{
    Foundation::FALSE,
    System::SystemInformation::{ComputerNameDnsHostname, GetComputerNameExW},
};

/// Longer than any DNS host name, terminator included.
const MOST: usize = 256;

pub(super) fn get() -> io::Result<String> {
    let mut buffer = [0u16; MOST];
    let mut length = MOST as u32;
    // The buffer is writable for the length passed, which the call then
    // overwrites with the name's length, terminator excluded.
    if unsafe { GetComputerNameExW(ComputerNameDnsHostname, buffer.as_mut_ptr(), &mut length) }
        == FALSE
    {
        return Err(io::Error::last_os_error());
    }
    Ok(String::from_utf16_lossy(&buffer[..length as usize]))
}
