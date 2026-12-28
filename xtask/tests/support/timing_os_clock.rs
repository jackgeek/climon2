//! The tests whose subject is the operating system's own clock
//! ([`OS_CLOCK_SUBJECTS`]): no clock a test moves can stand in for the one
//! they check, so their real time is no fault (owner, #1800 Q10). A test
//! that merely waits for something is not one of them: it moves a clock of
//! its own instead.

/// One function of test code whose subject is the operating system's clock.
pub struct OsClockSubject {
    /// The file, by its path in the repository.
    pub file: &'static str,
    /// The function's name; every function of that name in the file.
    pub function: &'static str,
    /// Why only the real clock shows what the function checks.
    pub reason: &'static str,
}

/// Every function of test code whose real time is the operating system's
/// clock under test. Adding one needs its reason, and `test_timing.rs`
/// checks that each still names a function that reads real time.
pub const OS_CLOCK_SUBJECTS: [OsClockSubject; 9] = [
    OsClockSubject {
        file: "crates/climon2-platform/tests/seam_clock.rs",
        function: "monotonic_time_advances_by_at_least_the_time_slept",
        reason: "the clock seam's contract: the system's monotonic clock counts a real pause",
    },
    OsClockSubject {
        file: "crates/climon2-platform/tests/seam_clock.rs",
        function: "monotonic_time_never_goes_back_across_threads",
        reason: "the clock seam's contract: the system's monotonic clock never goes back",
    },
    OsClockSubject {
        file: "crates/climon2-platform/tests/seam_clock.rs",
        function: "wall_time_counts_from_the_unix_epoch",
        reason: "the clock seam's contract: the system's wall clock counts from 1970",
    },
    OsClockSubject {
        file: "crates/climon2-platform/tests/seam_clock.rs",
        function: "wall_time_keeps_pace_with_monotonic_time",
        reason: "the clock seam's contract: the system's two clocks keep pace with each other",
    },
    OsClockSubject {
        file: "crates/climon2-platform/tests/process_linux.rs",
        function: "boot_clock_since_epoch",
        reason: "Linux dates a process on its boot clock, which only the kernel can read",
    },
    OsClockSubject {
        file: "crates/climon2-platform/tests/process_linux.rs",
        function: "linux_identity_handles_arbitrary_name_bytes_and_uses_epoch_microseconds",
        reason: "a process's start time is the kernel's boot clock, read around its start",
    },
    OsClockSubject {
        file: "crates/climon2-platform/tests/process_windows.rs",
        function: "a_live_process_has_its_creation_time_as_epoch_microseconds",
        reason: "a process's creation time is Windows' system clock, read around its start",
    },
    OsClockSubject {
        file: "crates/climon2-platform/src/key_storage.retry.rs",
        function: "a_retry_runs_on_the_processs_clock",
        reason: "outside tests a key store's retry rests and reads on the system clock",
    },
    OsClockSubject {
        file: "crates/climon2-platform/src/daemon.rs",
        function: "the_usual_pace_is_the_monotonic_clock",
        reason: "outside tests a daemon look's deadline is the system's monotonic clock",
    },
];

/// Whether the function named `function` in the file at `file` has the
/// operating system's clock as its subject.
pub fn subject(file: &str, function: &str) -> bool {
    OS_CLOCK_SUBJECTS
        .iter()
        .any(|entry| entry.file == file && entry.function == function)
}
