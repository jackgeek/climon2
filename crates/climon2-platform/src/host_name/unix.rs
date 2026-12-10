//! The host name on Unix, from `gethostname`.

use std::io;

/// The longest host name read, terminator included.
const MOST: usize = 256;

pub(super) fn get() -> io::Result<String> {
    let mut buffer = [0u8; MOST];
    // SAFETY: `buffer` is writable for its whole length, which is passed.
    let status = unsafe { libc::gethostname(buffer.as_mut_ptr().cast(), buffer.len()) };
    if status != 0 {
        return Err(io::Error::last_os_error());
    }
    let length = buffer.iter().position(|byte| *byte == 0).unwrap_or(MOST);
    Ok(String::from_utf8_lossy(&buffer[..length]).into_owned())
}
