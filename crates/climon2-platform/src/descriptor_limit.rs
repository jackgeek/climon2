//! Raising this process's own soft limit on open descriptors (#1256), for
//! the monitor and the relay alone: a library never changes its host's
//! limit. Every program a process starts or becomes inherits its limit, and
//! one that uses `select()` breaks above 1,024, so a process that raised
//! its limit puts back the one it had, with [`restore`], before it starts or
//! becomes another program. Windows has no soft limit, so nothing is raised
//! there.
#[cfg(unix)]
pub use unix::{raise, restore};

/// Windows needs nothing: its limit is the handle table's size.
#[cfg(windows)]
pub fn raise(_needed: u64) {}

#[cfg(unix)]
mod unix {
    use crate::syscall::checked;
    use std::{io, sync::OnceLock};

    /// The soft limit this process had before it first raised it.
    static ORIGINAL: OnceLock<u64> = OnceLock::new();

    /// Raises this process's soft limit to `needed` descriptors, or as far
    /// as the hard limit and the kernel allow, and logs it. A limit already
    /// that high stays, and one that cannot be raised is logged and stays.
    pub fn raise(needed: u64) {
        logged(needed, raised(needed));
    }

    /// Logs how raising the limit to `needed` went.
    fn logged(needed: u64, outcome: io::Result<(u64, u64)>) {
        match outcome {
            Ok((from, to)) => tracing::info!(needed, from, to, "descriptor limit"),
            Err(error) => tracing::warn!(needed, %error, "descriptor limit not raised"),
        }
    }

    /// Puts back the soft limit this process had before it raised it, if it
    /// did, for the program it is about to start or become.
    pub fn restore() -> io::Result<()> {
        let Some(original) = ORIGINAL.get() else {
            return Ok(());
        };
        write(*original, read()?.rlim_max)
    }

    /// Raises the soft limit as [`raise`] says; what it was and is.
    fn raised(needed: u64) -> io::Result<(u64, u64)> {
        let limit = read()?;
        let from = limit.rlim_cur;
        let to = target(from, limit.rlim_max.min(kernel_most()), needed);
        if to > from {
            write(to, limit.rlim_max)?;
            ORIGINAL.get_or_init(|| from);
        }
        Ok((from, to))
    }

    /// The soft limit to have where `soft` is too low for `needed` and no
    /// more than `most` is allowed: never lower than `soft`.
    fn target(soft: u64, most: u64, needed: u64) -> u64 {
        needed.min(most).max(soft)
    }

    fn read() -> io::Result<libc::rlimit> {
        let mut limit = libc::rlimit {
            rlim_cur: u64::MIN,
            rlim_max: u64::MIN,
        };
        // SAFETY: getrlimit writes only `limit`.
        checked(unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &mut limit) })?;
        Ok(limit)
    }

    fn write(soft: u64, hard: u64) -> io::Result<()> {
        let limit = libc::rlimit {
            rlim_cur: soft,
            rlim_max: hard,
        };
        // SAFETY: setrlimit only reads `limit`.
        checked(unsafe { libc::setrlimit(libc::RLIMIT_NOFILE, &limit) }).map(|_| ())
    }

    /// Linux keeps the hard limit within what the kernel allows.
    #[cfg(target_os = "linux")]
    fn kernel_most() -> u64 {
        u64::MAX
    }

    /// macOS refuses a soft limit above `kern.maxfilesperproc`, though the
    /// hard limit may read as unlimited. Where that cannot be read, its
    /// `OPEN_MAX`, which setrlimit(2) says it always accepts.
    #[cfg(target_os = "macos")]
    fn kernel_most() -> u64 {
        const OPEN_MAX: u64 = 10_240;
        let mut most: libc::c_int = 0;
        let mut size = size_of_val(&most);
        // SAFETY: sysctlbyname writes at most `size` bytes, to `most`, and
        // `size`; it sets nothing.
        let read = checked(unsafe {
            libc::sysctlbyname(
                c"kern.maxfilesperproc".as_ptr(),
                (&raw mut most).cast(),
                &mut size,
                std::ptr::null_mut(),
                0,
            )
        });
        read.ok()
            .and_then(|_| u64::try_from(most).ok())
            .unwrap_or(OPEN_MAX)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// Only as far as needed, no further than allowed, and never lower.
        #[test]
        fn the_limit_rises_to_what_is_needed_within_what_is_allowed() {
            assert_eq!(target(256, u64::MAX, 1240), 1240);
            assert_eq!(target(256, 1240, 1240), 1240);
            assert_eq!(target(256, 1000, 1240), 1000);
            assert_eq!(target(256, 256, 1240), 256);
            assert_eq!(target(1240, u64::MAX, 1240), 1240);
            assert_eq!(target(4096, u64::MAX, 1240), 4096);
            // macOS: a soft limit that already reads as unlimited stays.
            assert_eq!(target(i64::MAX as u64, 10_240, 1240), i64::MAX as u64);
        }

        /// What logging `outcome` writes to a log.
        fn log_of(outcome: io::Result<(u64, u64)>) -> String {
            use climon2_core::diagnostics::{CappedWriter, Filter, dispatch};
            use std::sync::{Arc, Mutex};

            #[derive(Clone, Default)]
            struct Held(Arc<Mutex<Vec<u8>>>);

            impl io::Write for Held {
                fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
                    self.0.lock().unwrap().extend_from_slice(bytes);
                    Ok(bytes.len())
                }

                fn flush(&mut self) -> io::Result<()> {
                    Ok(())
                }
            }

            let held = Held::default();
            let log = dispatch(
                CappedWriter::new(held.clone()),
                Filter::parse("info").unwrap(),
            );
            tracing::dispatcher::with_default(&log, || logged(1240, outcome));
            let bytes = held.0.lock().unwrap().clone();
            String::from_utf8(bytes).unwrap()
        }

        /// A raise says what was needed, what the limit was and what it is;
        /// a failure is a warning that says why, and ends nothing.
        #[test]
        fn a_raise_and_a_failure_are_logged() {
            let raised = log_of(Ok((256, 1000)));
            assert!(
                raised.contains("descriptor limit needed=1240 from=256 to=1000"),
                "{raised}"
            );
            let failed = log_of(Err(io::Error::from_raw_os_error(libc::EPERM)));
            assert!(failed.contains("WARN"), "{failed}");
            assert!(
                failed.contains("descriptor limit not raised needed=1240 error="),
                "{failed}"
            );
        }

        /// The kernel always allows more than a shell's usual limit.
        #[test]
        fn the_kernel_allows_more_than_a_shells_usual_limit() {
            assert!(kernel_most() > 256);
        }
    }
}
