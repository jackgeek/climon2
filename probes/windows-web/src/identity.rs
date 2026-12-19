//! Probe 4: telling the process a state file names from another that reused
//! its number. climon2 already identifies a process by its PID together with
//! its creation time from `GetProcessTimes` (ADR 0003, "Windows lifecycle").
//! These steps check that for the web monitor's use: `id-self` and `id-of`
//! read one process's creation time from itself and from another process,
//! and `id-reuse` starts short-lived processes until Windows gives one PID
//! out twice, then compares the two creation times.

use crate::util::{emit, this_exe, Args};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::os::windows::io::AsRawHandle;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{CloseHandle, FILETIME, HANDLE, WAIT_OBJECT_0};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetProcessTimes, OpenProcess, WaitForSingleObject,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
};

/// The creation time of the process behind `handle`, in 100 ns intervals
/// since 1601, or the error.
fn created(handle: HANDLE) -> Result<u64, i32> {
    let mut times = [FILETIME {
        dwLowDateTime: 0,
        dwHighDateTime: 0,
    }; 4];
    let [creation, exit, kernel, user] = &mut times;
    if unsafe { GetProcessTimes(handle, creation, exit, kernel, user) } == 0 {
        return Err(std::io::Error::last_os_error().raw_os_error().unwrap_or(-1));
    }
    Ok(u64::from(times[0].dwHighDateTime) << 32 | u64::from(times[0].dwLowDateTime))
}

fn report(result: Result<u64, i32>) -> Value {
    match result {
        Ok(intervals) => json!({"created_100ns": intervals}),
        Err(code) => json!({"err": code}),
    }
}

/// This process's own PID and creation time, then `--hold` ms of waiting so
/// that another process can ask about it.
pub fn this(a: &Args) {
    let own = created(unsafe { GetCurrentProcess() });
    emit(json!({"probe": "id-self", "tag": a.s("tag", ""), "own": report(own)}));
    std::thread::sleep(Duration::from_millis(a.n("hold", 0)));
}

/// Another process's creation time, opened the way climon2 opens one: with
/// `PROCESS_QUERY_LIMITED_INFORMATION | SYNCHRONIZE`, then a wait that only
/// looks.
pub fn of(a: &Args) {
    let pid = a.n("target", 0) as u32;
    let tag = a.s("tag", "");
    let handle = unsafe {
        OpenProcess(
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
            0,
            pid,
        )
    };
    if handle.is_null() {
        let code = std::io::Error::last_os_error().raw_os_error();
        emit(json!({"probe": "id-of", "tag": tag, "target": pid, "open_err": code}));
        return;
    }
    let exited = unsafe { WaitForSingleObject(handle, 0) } == WAIT_OBJECT_0;
    emit(json!({
        "probe": "id-of", "tag": tag, "target": pid, "open_err": null,
        "exited": exited, "target_created": report(created(handle)),
    }));
    unsafe { CloseHandle(handle) };
}

/// Starts processes that end at once, one after another, and notes each time
/// Windows gives out a PID it gave out before, until that has happened
/// `--reuses` times or `--max` processes have run. Each child's creation time
/// is read from the handle its parent holds, so it is the child's and nobody
/// else's.
pub fn reuse(a: &Args) {
    let max = a.n("max", 200_000);
    let wanted = a.n("reuses", 20);
    let started = Instant::now();
    let mut seen: HashMap<u32, u64> = HashMap::new();
    let (mut reuses, mut same_time, mut closest_ms) = (0u64, 0u64, f64::INFINITY);
    let mut spawned = 0;
    while spawned < max && reuses < wanted {
        spawned += 1;
        let mut child = this_exe(&["id-exit".to_owned()]).spawn().expect("spawn");
        let pid = child.id();
        let time = created(child.as_raw_handle() as HANDLE);
        child.wait().expect("wait");
        drop(child);
        let Ok(time) = time else {
            emit(json!({"probe": "id-reuse-error", "spawned": spawned, "result": report(time)}));
            return;
        };
        if let Some(earlier) = seen.insert(pid, time) {
            let apart_ms = (time as f64 - earlier as f64) / 10_000.0;
            reuses += 1;
            same_time += u64::from(earlier == time);
            closest_ms = closest_ms.min(apart_ms);
            emit(json!({
                "probe": "id-reuse", "target": pid, "spawned": spawned,
                "first_created_100ns": earlier, "second_created_100ns": time, "apart_ms": apart_ms,
            }));
        }
    }
    emit(json!({
        "probe": "id-reuse-summary", "spawned": spawned, "reuses": reuses,
        "reuses_with_the_same_creation_time": same_time,
        "closest_ms": (reuses > 0).then_some(closest_ms),
        "seconds": started.elapsed().as_secs_f64(),
    }));
}
