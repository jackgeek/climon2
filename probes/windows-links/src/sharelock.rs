//! Probe 4, the alternative: the home lock as an open with no sharing
//! (`CreateFileW`, share mode 0) instead of `LockFileEx`. Sharing belongs to
//! the file object, not to a process, so it should survive a hand-off.

use crate::util::{emit, last_error, now_ms, spawn_with_one_handle, wide, Args};
use serde_json::json;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{CloseHandle, GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0};
use windows_sys::Win32::Storage::FileSystem::{CreateFileW, FILE_ATTRIBUTE_NORMAL, OPEN_ALWAYS};
use windows_sys::Win32::System::Threading::{
    GetExitCodeProcess, OpenProcess, TerminateProcess, WaitForSingleObject, INFINITE,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
};

fn acquire(path: &str) -> Result<HANDLE, u32> {
    let w = wide(path);
    let h = unsafe {
        CreateFileW(w.as_ptr(), GENERIC_READ | GENERIC_WRITE, 0, std::ptr::null(), OPEN_ALWAYS, FILE_ATTRIBUTE_NORMAL, std::ptr::null_mut())
    };
    if h == INVALID_HANDLE_VALUE { Err(last_error()) } else { Ok(h) }
}

pub fn hold(a: &Args) {
    let path = a.s("path", "probe.lock");
    let r = acquire(&path);
    emit(json!({"probe": "slock", "path": path, "open_err": r.err()}));
    if a.s("end", "exit") == "spin" {
        loop { std::thread::sleep(Duration::from_secs(3600)) }
    }
    std::thread::sleep(Duration::from_millis(a.n("hold", 1000)));
}

pub fn try_lock(a: &Args) {
    let path = a.s("path", "probe.lock");
    let Some(p) = a.get("kill-pid").or_else(|| a.get("wait-pid")) else {
        let r = acquire(&path);
        emit(json!({"probe": "slock-try", "how": "once", "tag": a.s("tag", ""), "open_err": r.err()}));
        if let Ok(h) = r { unsafe { CloseHandle(h) }; }
        return;
    };
    let kill = a.get("kill-pid").is_some();
    let ph = unsafe { OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, 0, p.parse().unwrap()) };
    let before = match acquire(&path) {
        Ok(h) => {
            unsafe { CloseHandle(h) };
            emit(json!({"probe": "slock-try", "how": if kill { "kill" } else { "wait" }, "target_pid": p, "open_err_before": null, "free_while_target_alive": true}));
            unsafe { if kill { TerminateProcess(ph, 0xDEAD); } CloseHandle(ph) };
            return;
        }
        Err(e) => Some(e),
    };
    let t0 = now_ms();
    if kill { unsafe { TerminateProcess(ph, 0xDEAD) }; }
    let w = unsafe { WaitForSingleObject(ph, INFINITE) };
    let t_exit = now_ms();
    let start = if kill { t0 } else { t_exit };
    let deadline = Instant::now() + Duration::from_millis(a.n("timeout", 10000));
    let mut tries = 0u64;
    let mut r = acquire(&path);
    while r.is_err() && Instant::now() < deadline {
        tries += 1;
        std::thread::sleep(Duration::from_micros(100));
        r = acquire(&path);
    }
    emit(json!({
        "probe": "slock-try", "how": if kill { "kill" } else { "wait" }, "target_pid": p,
        "open_err_before": before, "wait_ok": w == WAIT_OBJECT_0, "open_err": r.as_ref().err(),
        "retries": tries, "ms_to_lock": now_ms() - start, "ms_kill_to_exit_signal": t_exit - t0,
    }));
    if let Ok(h) = r { unsafe { CloseHandle(h) }; }
    unsafe { CloseHandle(ph) };
}

pub fn handoff(a: &Args) {
    let path = a.s("path", "probe.lock");
    let h = acquire(&path).expect("acquire");
    let (ph, child) = spawn_with_one_handle(
        h,
        &["lock-child".into(), "--handle".into(), (h as usize).to_string(), "--hold".into(), a.n("hold", 5000).to_string(), "--keep".into(), "--no-relock".into()],
    );
    let close_ok = unsafe { CloseHandle(h) };
    emit(json!({"probe": "slock-handoff", "child_pid": child, "parent_close_ok": close_ok, "parent_waits": a.flag("wait")}));
    if a.flag("wait") {
        let w = unsafe { WaitForSingleObject(ph, INFINITE) };
        let mut code = 0u32;
        unsafe { GetExitCodeProcess(ph, &mut code) };
        emit(json!({"probe": "slock-handoff-waited", "wait": w == WAIT_OBJECT_0, "child_exit": code}));
    }
    unsafe { CloseHandle(ph) };
}
