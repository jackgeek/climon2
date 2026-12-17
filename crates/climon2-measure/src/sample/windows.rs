//! Process sampling on Windows (#388): processor time from
//! `GetProcessTimes`, resident memory as the working set, handles as the
//! descriptors, and threads and parents from a Toolhelp process snapshot,
//! shared by every sample taken within [`FRESH`] of it.

use super::{Components, Sample};
use std::{
    mem,
    sync::Mutex,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, FILETIME, HANDLE, INVALID_HANDLE_VALUE},
    System::{
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
            TH32CS_SNAPPROCESS,
        },
        ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
        Threading::{
            GetProcessHandleCount, GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
        },
    },
};

/// How long one process snapshot serves: a tick samples every measured
/// process at once.
const FRESH: Duration = Duration::from_millis(100);

/// One process in a snapshot.
#[derive(Clone, Copy)]
struct Entry {
    pid: i32,
    parent: i32,
    threads: u32,
}

static SNAPSHOT: Mutex<Option<(Instant, Vec<Entry>)>> = Mutex::new(None);

/// Every process now, from a snapshot no older than [`FRESH`].
fn entries() -> Vec<Entry> {
    let mut cached = SNAPSHOT
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some((taken, entries)) = cached.as_ref()
        && taken.elapsed() < FRESH
    {
        return entries.clone();
    }
    let entries = snapshot();
    *cached = Some((Instant::now(), entries.clone()));
    entries
}

fn snapshot() -> Vec<Entry> {
    // No preconditions; the handle is closed below.
    let handle = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if handle == INVALID_HANDLE_VALUE {
        return Vec::new();
    }
    let mut entries = Vec::new();
    // SAFETY: an all-zero PROCESSENTRY32W is valid once its size is set.
    let mut entry: PROCESSENTRY32W = unsafe { mem::zeroed() };
    entry.dwSize = mem::size_of::<PROCESSENTRY32W>() as u32;
    // SAFETY: `handle` is an open snapshot and `entry` is writable.
    let mut more = unsafe { Process32FirstW(handle, &mut entry) } != 0;
    while more {
        entries.push(Entry {
            pid: entry.th32ProcessID as i32,
            parent: entry.th32ParentProcessID as i32,
            threads: entry.cntThreads,
        });
        // SAFETY: as above.
        more = unsafe { Process32NextW(handle, &mut entry) } != 0;
    }
    // SAFETY: the snapshot is open and owned here.
    unsafe { CloseHandle(handle) };
    entries
}

/// A process opened to query, closed when dropped.
struct Process(HANDLE);

impl Process {
    fn open(pid: i32) -> Option<Self> {
        // Opening by PID has no preconditions.
        let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid as u32) };
        (!handle.is_null()).then_some(Self(handle))
    }

    fn times(&self) -> Option<Times> {
        let mut times = [FILETIME::default(); 4];
        let [created, exited, kernel, user] = &mut times;
        // SAFETY: the process is open to query; each time is writable.
        if unsafe { GetProcessTimes(self.0, created, exited, kernel, user) } == 0 {
            return None;
        }
        Some(Times {
            started: ticks(*created),
            cpu: Duration::from_nanos((ticks(*kernel) + ticks(*user)) * 100),
        })
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        // SAFETY: the handle is open and owned here.
        unsafe { CloseHandle(self.0) };
    }
}

/// When a process started and the processor time it has used.
struct Times {
    /// In 100 ns since 1601.
    started: u64,
    cpu: Duration,
}

/// Whether the process `parent` can have started `child`: it started no
/// later. Windows keeps a dead parent's ID on its children and gives the ID
/// to a new process, which is then younger than they are (#1213). A start
/// time that cannot be read, as of a parent that has gone, rules nothing
/// out.
pub(super) fn could_be_parent(parent: i32, child: i32) -> bool {
    let started = |pid| Some(Process::open(pid)?.times()?.started);
    match (started(parent), started(child)) {
        (Some(parent), Some(child)) => parent <= child,
        _ => true,
    }
}

/// `time` in its units of 100 ns.
fn ticks(time: FILETIME) -> u64 {
    (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime)
}

pub(super) fn sample(pid: i32) -> Option<Sample> {
    let threads = entries()
        .into_iter()
        .find(|entry| entry.pid == pid)?
        .threads;
    let process = Process::open(pid)?;
    let cpu = process.times()?.cpu;
    let mut memory = PROCESS_MEMORY_COUNTERS {
        cb: mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        ..Default::default()
    };
    // SAFETY: the process is open to query; `memory` is writable for its stated size.
    if unsafe { K32GetProcessMemoryInfo(process.0, &mut memory, memory.cb) } == 0 {
        return None;
    }
    let mut handles = 0;
    // SAFETY: as above.
    if unsafe { GetProcessHandleCount(process.0, &mut handles) } == 0 {
        return None;
    }
    Some(Sample {
        cpu,
        resident: memory.WorkingSetSize as u64,
        threads,
        descriptors: handles,
    })
}

/// Windows shows no per-mapping residency without inspecting the process.
pub(super) fn components(_pid: i32) -> Option<Components> {
    None
}

pub(super) fn parents() -> Vec<(i32, i32)> {
    entries()
        .into_iter()
        .map(|entry| (entry.pid, entry.parent))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::{Command, Stdio};

    /// This process can have started one that started after it, which
    /// cannot have started this one: a parent ID that says so is reused
    /// (#1213). A process that cannot be read rules nothing out.
    #[test]
    fn only_the_older_process_can_be_the_parent() {
        let own = std::process::id() as i32;
        // It reads commands until its input ends.
        let mut younger = Command::new("cmd")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let pid = younger.id() as i32;
        let answers = [(own, pid), (pid, own), (-1, own), (own, -1)]
            .map(|(parent, child)| could_be_parent(parent, child));
        drop(younger.stdin.take());
        younger.wait().unwrap();
        assert_eq!(answers, [true, false, true, true]);
    }
}
