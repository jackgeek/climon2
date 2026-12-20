//! Where this process runs (#133): its machine and, on Linux, its PID
//! namespace. A climon2 home's owner record holds its owner's (ADR 0014), and
//! a session daemon records its own as `daemon_origin` for diagnostics (ADR
//! 0005). Part of the process-identity seam (ADR 0003, the `process` seam), kept apart
//! from `process` so each body lives in its own platform file: Linux reads
//! `/etc/machine-id` and its PID namespace (`origin.linux.rs`), macOS the
//! hardware UUID (`origin.macos.rs`), Windows `MachineGuid`
//! (`origin.windows.rs`). Only Linux has PID namespaces.
use climon2_core::metadata::SessionOrigin;
use std::{io, sync::OnceLock};

/// This process's origin: on Linux, its machine ID when that ID is stable
/// and its PID namespace; on macOS and Windows, the machine's own ID and no
/// PID namespace. A process never changes machine or PID namespace,
/// so the first origin read is kept for the life of the process:
/// `gethostuuid` can be slow. A failed read is not kept, so a later call reads
/// again.
pub fn current() -> io::Result<SessionOrigin> {
    static HERE: OnceLock<SessionOrigin> = OnceLock::new();
    match HERE.get() {
        Some(here) => Ok(here.clone()),
        None => os::here().map(|here| HERE.get_or_init(|| here).clone()),
    }
}

/// The PID namespace this process's pid counts in, without reading the rest
/// of its origin; none where the system has no PID namespaces.
pub(crate) fn pid_namespace() -> io::Result<Option<u64>> {
    os::pid_namespace()
}

#[cfg(target_os = "linux")]
#[path = "origin.linux.rs"]
mod linux;
#[cfg(target_os = "linux")]
use linux as os;
#[cfg(target_os = "macos")]
#[path = "origin.macos.rs"]
mod macos;
#[cfg(target_os = "macos")]
use macos as os;
#[cfg(windows)]
#[path = "origin.windows.rs"]
mod windows;
#[cfg(windows)]
use windows as os;
