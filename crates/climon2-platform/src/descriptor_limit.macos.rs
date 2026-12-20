//! macOS bounds a raise by the most descriptors it lets a process have,
//! which only a macOS runner tests (#1256).
use crate::syscall::checked;
use std::io;

pub(super) fn raise(needed: u64) {
    super::unix::raise(needed, kernel_most());
}

pub(super) fn restore() -> io::Result<()> {
    super::unix::restore()
}

/// macOS refuses a soft limit above `kern.maxfilesperproc`, though the
/// hard limit may read as unlimited. Where that cannot be read, its
/// `OPEN_MAX`, which setrlimit(2) says it always accepts.
fn kernel_most() -> u64 {
    const OPEN_MAX: u64 = 10_240;
    // `c_int::default()`: sysctlbyname writes it before it is read, so any
    // start would do, an equivalent mutant.
    let mut most = libc::c_int::default();
    let mut size = size_of_val(&most);
    // SAFETY: sysctlbyname writes at most `size` bytes, to `most`, and
    // `size`; it sets nothing.
    let read = checked(unsafe {
        libc::sysctlbyname(
            c"kern.maxfilesperproc".as_ptr(),
            (&raw mut most).cast(),
            &mut size,
            std::ptr::null_mut(),
            // No new value, so no length of one.
            usize::default(),
        )
    });
    read.ok()
        .and_then(|_| u64::try_from(most).ok())
        .unwrap_or(OPEN_MAX)
}

#[cfg(test)]
mod tests {
    /// The most is the one `sysctl` reports for the same setting.
    #[test]
    fn the_most_is_what_sysctl_reports() {
        let output = std::process::Command::new("/usr/sbin/sysctl")
            .args(["-n", "kern.maxfilesperproc"])
            .output()
            .unwrap();
        let reported = String::from_utf8(output.stdout).unwrap();
        assert_eq!(super::kernel_most().to_string(), reported.trim());
    }

    /// The kernel always allows more than a shell's usual limit.
    #[test]
    fn the_kernel_allows_more_than_a_shells_usual_limit() {
        assert!(super::kernel_most() > 256);
    }
}
